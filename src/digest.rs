//! What an LLM makes of a transcript: translated subtitles and a summary.

use std::time::Duration;

use anyhow::{Result, bail};

use crate::language::{Language, t};
use crate::llm::{
    Client, Endpoint, Exchange, Guide, add_own_instructions, dictionary, language_name,
};
use crate::subtitles::Line;

/// Subtitles sent at once: enough to understand them, few enough that small models keep count.
const BATCH: usize = 20;
/// Characters of transcript that a model with a small context window can take.
const PART: usize = 6000;
/// Waits before trying again, as a long file should not fail because of one busy moment.
const RETRIES: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(10)];

/// Sends a system prompt, earlier messages and a message to an LLM, and returns its reply.
pub trait Ask {
    fn ask(
        &self,
        system: &str,
        history: &[Exchange],
        text: &str,
    ) -> impl Future<Output = Result<String>>;
}

pub struct Llm {
    pub client: Client,
    pub endpoint: Endpoint,
}

impl Ask for Llm {
    async fn ask(&self, system: &str, history: &[Exchange], text: &str) -> Result<String> {
        let mut retries = RETRIES.iter();
        loop {
            let reply = self
                .client
                .converse(&self.endpoint, system, history, text)
                .await;
            match (reply, retries.next()) {
                (reply, _) if !self.client.is_allowed() => return reply,
                (Err(_), Some(wait)) => tokio::time::sleep(*wait).await,
                (reply, _) => return reply,
            }
        }
    }
}

fn with_guide(mut system: String, guide: &Guide, first: &str) -> String {
    if !guide.glossary.is_empty() {
        system.push_str(
            "\n\nThe user's dictionary, one `source → translation` per line. Where the recording has a source \
             term, or an obvious mishearing of one, use the given wording. Never mention terms that were not \
             said.\n",
        );
        system.push_str(&dictionary(&guide.glossary));
    }
    add_own_instructions(&mut system, &guide.prompt, first);
    system
}

/// Translates the lines that have text but no translation yet. Those that are done stay when a later one
/// fails. `report` gets how much is done, from 0 to 1.
pub async fn translate(
    llm: &impl Ask,
    guide: &Guide,
    lines: &mut [Line],
    mut report: impl FnMut(f64, &[Line]),
) -> Result<()> {
    let target = language_name(&guide.target);
    let system = with_guide(
        format!(
            "{}\nTranslate into {target}.",
            include_str!("prompts/subtitles.md")
        ),
        guide,
        &format!("The translation is always into {target}."),
    );
    let open: Vec<usize> = (0..lines.len())
        .filter(|&index| {
            !lines[index].text.trim().is_empty() && lines[index].translation.trim().is_empty()
        })
        .collect();
    let mut history: Vec<Exchange> = Vec::new();
    // Taken from the end, so in reverse.
    let mut batches: Vec<&[usize]> = open.chunks(BATCH).rev().collect();
    let mut done = 0;
    while let Some(batch) = batches.pop() {
        let numbered = |text: fn(&Line) -> &str| {
            batch
                .iter()
                .enumerate()
                .map(|(number, &index)| {
                    let text = text(&lines[index]).split_whitespace();
                    format!("{}|{}", number + 1, text.collect::<Vec<_>>().join(" "))
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let source = numbered(|line| &line.text);
        let reply = llm.ask(&system, &history, &source).await?;
        let Some(translations) = read_numbered(&reply, batch.len()) else {
            if batch.len() == 1 {
                bail!(t(
                    "LLM 沒有按格式回覆翻譯，請再試或換一個 model",
                    "The LLM did not reply in the expected format. Try again or use another model."
                ));
            }
            // Fewer lines are easier to keep apart.
            let (first, second) = batch.split_at(batch.len() / 2);
            batches.extend([second, first]);
            continue;
        };
        for (&index, translation) in batch.iter().zip(translations) {
            lines[index].translation = translation;
        }
        let translation = numbered_translations(batch, lines);
        history = vec![Exchange {
            source,
            translation,
        }];
        done += batch.len();
        report(done as f64 / open.len() as f64, lines);
    }
    Ok(())
}

fn numbered_translations(batch: &[usize], lines: &[Line]) -> String {
    let texts = batch.iter().enumerate();
    texts
        .map(|(number, &index)| format!("{}|{}", number + 1, lines[index].translation))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Reads `number|text` lines, or returns `None` unless there is exactly one with text for each number.
fn read_numbered(reply: &str, count: usize) -> Option<Vec<String>> {
    let mut texts = vec![String::new(); count];
    for line in reply.lines() {
        let Some((number, text)) = line.split_once(['|', '｜']) else {
            continue;
        };
        let Ok(number) = number.trim().parse::<usize>() else {
            continue;
        };
        let slot = texts.get_mut(number.checked_sub(1)?)?;
        if !slot.is_empty() {
            return None;
        }
        *slot = text.trim().to_owned();
    }
    texts.iter().all(|text| !text.is_empty()).then_some(texts)
}

/// Summarizes a transcript in the given language, one part after another if it is long.
pub async fn summarize(
    llm: &impl Ask,
    guide: &Guide,
    language: Language,
    transcript: &str,
    mut report: impl FnMut(f64),
) -> Result<String> {
    let (sections, target) = match language {
        Language::Chinese => (
            "## 重點\n## 決定\n## 待辦事項",
            "standard written Chinese (書面語) in Traditional characters as used in Hong Kong",
        ),
        Language::English => (
            "## Key points\n## Decisions\n## Action items",
            "natural English",
        ),
    };
    let prompt = include_str!("prompts/summary.md").replace("{sections}", sections);
    let system = |extra: &str| {
        with_guide(
            format!("{prompt}\nWrite in {target}.{extra}"),
            guide,
            &format!("The summary is always in {target}."),
        )
    };
    let whole = system("");
    let partial = system(
        "\n\nThe transcript is one part of a longer recording. Your summary of it will be combined with those of \
         the other parts, so keep every fact that matters for the whole.",
    );
    let combined = system(
        "\n\nThe recording was too long to read at once: <transcript> holds the summaries of its parts, in order. \
         Combine them into one, without mentioning the parts, and leave out what a later part has overtaken.",
    );
    let wrap = |text: &str| format!("<transcript>\n{text}\n</transcript>");
    let mut text = transcript.to_owned();
    let mut last = &whole;
    loop {
        let parts = split(&text, PART);
        if parts.len() < 2 {
            break;
        }
        let mut summaries = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            summaries.push(llm.ask(&partial, &[], &wrap(part)).await?);
            report((index + 1) as f64 / (parts.len() + 1) as f64);
        }
        let shorter = summaries.join("\n\n");
        last = &combined;
        // A model that does not get briefer would keep this going forever.
        let stuck = shorter.chars().count() * 4 > text.chars().count() * 3;
        text = shorter;
        if stuck {
            break;
        }
    }
    llm.ask(last, &[], &wrap(&text)).await
}

/// Cuts a text into parts of at most `limit` characters, between lines or else sentences where it can.
fn split(text: &str, limit: usize) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = text.trim();
    while let Some((most, _)) = rest.char_indices().nth(limit) {
        let window = &rest[..most];
        let after = |char: char| window.rfind(char).map(|at| at + char.len_utf8());
        // Not so early that there would be many small parts.
        let cut = ['\n', '。', '？', '，', ' ']
            .into_iter()
            .filter_map(after)
            .find(|&at| at > most / 2)
            .unwrap_or(most);
        parts.push(rest[..cut].trim());
        rest = rest[cut..].trim_start();
    }
    if !rest.is_empty() {
        parts.push(rest);
    }
    parts
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// Answers with a function, and remembers what it was asked.
    struct Fake<F> {
        answer: F,
        asked: RefCell<Vec<String>>,
    }

    impl<F: Fn(&str, &str) -> Result<String>> Ask for Fake<F> {
        async fn ask(&self, system: &str, _: &[Exchange], text: &str) -> Result<String> {
            self.asked.borrow_mut().push(text.to_owned());
            (self.answer)(system, text)
        }
    }

    fn fake<F: Fn(&str, &str) -> Result<String>>(answer: F) -> Fake<F> {
        Fake {
            answer,
            asked: RefCell::default(),
        }
    }

    fn some_lines(count: usize) -> Vec<Line> {
        (0..count)
            .map(|index| Line {
                text: format!("第{index}句"),
                ..Line::default()
            })
            .collect()
    }

    #[test]
    fn numbered_replies_must_be_complete() {
        let read = |reply| read_numbered(reply, 2);
        let both = Some(vec!["One".to_owned(), "Two | 2".to_owned()]);
        assert_eq!(read("1|One\n2|Two | 2"), both);
        assert_eq!(read("```\n1 | One\n\n2｜Two | 2\n```"), both);
        for reply in ["1|One", "1|One\n2|", "1|One\n1|Two", "1|a\n2|b\n3|c", "0|a"] {
            assert_eq!(read(reply), None, "{reply}");
        }
    }

    #[tokio::test]
    async fn lines_that_get_mixed_up_are_sent_in_smaller_batches() {
        let llm = fake(|_, text| {
            if text.lines().count() > 6 {
                return Ok("1|all in one".into());
            }
            Ok(text.replace('第', "No. "))
        });
        let mut lines = some_lines(25);
        lines[3].translation = "Mine".into();
        lines[4].text = " ".into();
        let mut progress = Vec::new();
        translate(&llm, &Guide::default(), &mut lines, |done, _| {
            progress.push(done)
        })
        .await
        .unwrap();
        assert_eq!(lines[3].translation, "Mine");
        assert_eq!(lines[4].translation, "");
        for index in [0, 5, 19, 24] {
            assert_eq!(lines[index].translation, format!("No. {index}句"));
        }
        assert_eq!(progress.last(), Some(&1.0));
    }

    #[tokio::test]
    async fn translations_survive_a_later_failure() {
        let llm = fake(|_, text| {
            if text.contains("第20句") {
                bail!("busy");
            }
            Ok(text.to_owned())
        });
        let mut lines = some_lines(30);
        let result = translate(&llm, &Guide::default(), &mut lines, |_, _| {}).await;
        assert!(result.is_err());
        assert_eq!(lines[19].translation, "第19句");
        assert_eq!(lines[20].translation, "");
    }

    #[tokio::test]
    async fn long_transcripts_are_summarized_in_parts() {
        let llm = fake(|system, _| {
            Ok(if system.contains("one part of a longer recording") {
                "part"
            } else {
                "whole"
            }
            .into())
        });
        let transcript = "今日開會。\n".repeat(2500);
        let guide = Guide::default();
        let summary = summarize(&llm, &guide, Language::Chinese, &transcript, |_| {})
            .await
            .unwrap();
        assert_eq!(summary, "whole");
        let asked = llm.asked.borrow();
        assert_eq!(asked.len(), 4);
        assert!(asked.iter().all(|text| text.chars().count() < PART + 100));
        assert_eq!(
            asked[3],
            "<transcript>\npart\n\npart\n\npart\n</transcript>"
        );
    }

    #[tokio::test]
    async fn a_model_that_repeats_everything_does_not_go_on_forever() {
        let llm = fake(|_, text| Ok(text.to_owned()));
        let transcript = "今日開會。".repeat(3000);
        let guide = Guide::default();
        summarize(&llm, &guide, Language::English, &transcript, |_| {})
            .await
            .unwrap();
        assert!(llm.asked.borrow().len() < 10);
    }

    #[test]
    fn splitting_loses_nothing() {
        let text = "字".repeat(25);
        assert_eq!(split(&text, 10).concat(), text);
        assert_eq!(split("一二三四。五六七八", 6), ["一二三四。", "五六七八"]);
        assert_eq!(split("  ", 6), Vec::<&str>::new());
    }
}
