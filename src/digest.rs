//! What an LLM makes of a transcript: translated subtitles and a summary.

use std::time::Duration;

use anyhow::{Result, bail};

use crate::direction;
use crate::language::{Language, t};
use crate::llm::{
    AS_DESCRIBED, Client, Endpoint, Exchange, Guide, add_own_instructions, dictionary, either_way,
    language_name,
};
use crate::subtitles::{Line, is_last};

/// Subtitles sent at once: enough to understand them, few enough that small models keep count.
const BATCH: usize = 20;
/// What comes right before a batch in the other language, to know what is being answered.
const BEFORE: usize = 2;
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

/// What is translated at once: a line, or what one of two people says in it.
struct Piece {
    line: usize,
    text: String,
    /// The language to translate it into, or `None` if the LLM has to find out.
    towards: Option<String>,
    /// Empty until it is translated.
    translation: String,
}

/// Everything that has no translation yet, in order.
fn pieces(guide: &Guide, lines: &[Line]) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut start = 0;
    while start < lines.len() {
        let rest = &lines[start..];
        let ends = rest.windows(2).position(|pair| is_last(&pair[0], &pair[1]));
        let end = ends.map_or(lines.len(), |last| start + last + 1);
        let texts: Vec<_> = rest[..end - start].iter().map(|line| &*line.text).collect();
        let sentence = texts.join(" ");
        for (line, text) in (start..end).zip(texts) {
            if text.trim().is_empty() || !lines[line].translation.trim().is_empty() {
                continue;
            }
            let parts = if guide.back.is_empty() {
                vec![(text, Some(guide.target.as_str()))]
            } else {
                direction::parts_within(text, &sentence, &guide.target, &guide.back)
            };
            pieces.extend(parts.into_iter().map(|(text, towards)| Piece {
                line,
                text: text.split_whitespace().collect::<Vec<_>>().join(" "),
                towards: towards.map(str::to_owned),
                translation: String::new(),
            }));
        }
        start = end;
    }
    pieces
}

/// The system prompt for the pieces that go into one language.
fn subtitles_prompt(guide: &Guide, towards: Option<&str>) -> String {
    let rules = include_str!("prompts/subtitles.md");
    let always = |target: &str| format!("The translation is always into {target}.");
    if guide.back.is_empty() {
        let target = language_name(&guide.target);
        let system = format!("{rules}\nTranslate into {target}.");
        return with_guide(system, guide, &always(target));
    }
    let (direction, first) = match towards.map(language_name) {
        Some(target) => (
            format!(
                "The speakers use two languages, and each subtitle is translated for those who use the other \
                 one. Translate the numbered subtitles into {target}."
            ),
            always(target),
        ),
        None => (either_way(guide, "subtitle"), AS_DESCRIBED.to_owned()),
    };
    let mut system = format!(
        "{rules}\n{direction}\n\nLines that start with `-|` instead of a number are what was said in between, and \
         are translated separately. Read them to understand the conversation, but leave them out of your reply."
    );
    if !guide.glossary.is_empty() {
        system.push_str(
            "\n\nThe dictionary below works both ways: when a subtitle contains a translation from it and you \
             translate into the language of its source, use the source.",
        );
    }
    with_guide(system, guide, &first)
}

/// Translates the lines that have text but no translation yet. Those that are done stay when a later one
/// fails. `report` gets how much is done, from 0 to 1.
pub async fn translate(
    llm: &impl Ask,
    guide: &Guide,
    lines: &mut [Line],
    mut report: impl FnMut(f64, &[Line]),
) -> Result<()> {
    let mut pieces = pieces(guide, lines);
    // Small models mix up two languages in one reply, so each has requests of its own.
    let mut ways: Vec<Option<String>> = Vec::new();
    for piece in &pieces {
        if !ways.contains(&piece.towards) {
            ways.push(piece.towards.clone());
        }
    }
    let prompts: Vec<_> = ways
        .iter()
        .map(|towards| subtitles_prompt(guide, towards.as_deref()))
        .collect();
    let mut histories: Vec<Vec<Exchange>> = vec![Vec::new(); ways.len()];
    let mut batches: Vec<(usize, Vec<usize>)> = Vec::new();
    for start in (0..pieces.len()).step_by(BATCH) {
        let chunk = start..pieces.len().min(start + BATCH);
        for (way, towards) in ways.iter().enumerate() {
            let same = |index: &usize| pieces[*index].towards == *towards;
            let batch: Vec<_> = chunk.clone().filter(same).collect();
            if !batch.is_empty() {
                batches.push((way, batch));
            }
        }
    }
    // Taken from the end.
    batches.reverse();
    let mut done = 0;
    while let Some((way, batch)) = batches.pop() {
        let source = message(&pieces, &batch, !guide.back.is_empty());
        let reply = llm.ask(&prompts[way], &histories[way], &source).await?;
        let Some(translations) = read_numbered(&reply, batch.len()) else {
            if batch.len() == 1 {
                bail!(t(
                    "LLM 沒有按格式回覆翻譯，請再試或換一個 model",
                    "The LLM did not reply in the expected format. Try again or use another model."
                ));
            }
            // Fewer lines are easier to keep apart.
            let (first, second) = batch.split_at(batch.len() / 2);
            batches.extend([(way, second.to_vec()), (way, first.to_vec())]);
            continue;
        };
        let translation = translations
            .iter()
            .enumerate()
            .map(|(number, text)| format!("{}|{text}", number + 1))
            .collect::<Vec<_>>()
            .join("\n");
        histories[way] = vec![Exchange {
            source,
            translation,
        }];
        for (&index, translation) in batch.iter().zip(translations) {
            pieces[index].translation = translation;
        }
        for &index in &batch {
            finish(&pieces, index, lines);
        }
        done += batch.len();
        report(done as f64 / pieces.len() as f64, lines);
    }
    Ok(())
}

/// Numbers the pieces of a batch. `conversation` adds what was said in between in the other language.
fn message(pieces: &[Piece], batch: &[usize], conversation: bool) -> String {
    let (first, last) = (batch[0], batch[batch.len() - 1]);
    let from = first.saturating_sub(if conversation { BEFORE } else { 0 });
    let mut number = 0;
    let mut texts = Vec::new();
    for (index, piece) in pieces.iter().enumerate().take(last + 1).skip(from) {
        if batch.contains(&index) {
            number += 1;
            texts.push(format!("{number}|{}", piece.text));
        } else if conversation {
            texts.push(format!("-|{}", piece.text));
        }
    }
    texts.join("\n")
}

/// Fills in the line that a piece belongs to, once all of it is translated.
fn finish(pieces: &[Piece], index: usize, lines: &mut [Line]) {
    let line = pieces[index].line;
    let start = pieces[..index]
        .iter()
        .rposition(|piece| piece.line != line)
        .map_or(0, |before| before + 1);
    let parts: Vec<_> = pieces[start..]
        .iter()
        .take_while(|piece| piece.line == line)
        .map(|piece| piece.translation.as_str())
        .collect();
    if parts.iter().all(|part| !part.is_empty()) {
        lines[line].translation = parts.join(" ");
    }
}

/// Reads `number|text` lines, or returns `None` unless there is exactly one with text for each number. A text can
/// go on in the next line. What comes before the first or, after a blank line, the last is a remark.
fn read_numbered(reply: &str, count: usize) -> Option<Vec<String>> {
    let mut texts = vec![String::new(); count];
    // Which one the next line would belong to.
    let mut open: Option<usize> = None;
    let mut begun = false;
    let mut stray = false;
    for line in reply.lines().map(str::trim) {
        if line.is_empty() || line.starts_with("```") {
            open = None;
            continue;
        }
        let (mark, text) = line.split_once(['|', '｜']).unwrap_or(("", line));
        let mark = mark.trim();
        if mark == "-" {
            // What was only there to be read, see `message`.
            open = None;
        } else if let Ok(number) = mark.parse::<usize>() {
            let index = number.checked_sub(1)?;
            let slot = texts.get_mut(index)?;
            if stray || !slot.is_empty() {
                return None;
            }
            *slot = text.trim().to_owned();
            open = Some(index);
            begun = true;
        } else if let Some(index) = open {
            let text = &mut texts[index];
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(line);
        } else {
            // Part of a text, if there are more of them.
            stray = begun;
        }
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
        for reply in [
            "Here you are:\n1|One\n2|Two\n| 2",
            "1|One\n2|\nTwo | 2\n\nNote: 2 is a guess.",
            "-|Before\n1|One\n-|Between\n2|Two | 2",
        ] {
            let texts = read(reply).unwrap();
            assert_eq!(texts[0], "One", "{reply}");
            assert!(texts[1].starts_with("Two"), "{reply}");
        }
        assert_eq!(read("1|One\nmore\n2|Two").unwrap()[0], "One more");
        assert_eq!(read("1|One\n\nmore\n2|Two"), None);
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
    async fn two_languages_are_translated_both_ways() {
        let llm = fake(|system, text| {
            let mark = match system {
                _ if system.contains("numbered subtitles into natural English") => "EN",
                _ if system.contains("numbered subtitles into standard written Chinese") => "ZH",
                _ => "??",
            };
            let numbered = text.lines().filter(|line| !line.starts_with("-|"));
            let replies = numbered.map(|line| line.replace('|', &format!("|{mark} ")));
            Ok(replies.collect::<Vec<_>>().join("\n"))
        });
        let mut lines: Vec<Line> = [
            "你聽日得唔得閒？",
            "Yes, I am free tomorrow.",
            "你好。Hello, nice to meet you.",
            "我哋嗰個",
            "project manager",
            "話聽日先開會。",
            "123",
        ]
        .into_iter()
        .map(|text| Line {
            text: text.into(),
            ..Line::default()
        })
        .collect();
        let guide = Guide {
            target: "written".into(),
            back: "en".into(),
            ..Guide::default()
        };
        translate(&llm, &guide, &mut lines, |_, _| {})
            .await
            .unwrap();
        let translations: Vec<_> = lines.iter().map(|line| &*line.translation).collect();
        assert_eq!(
            translations,
            [
                "EN 你聽日得唔得閒？",
                "ZH Yes, I am free tomorrow.",
                "EN 你好。 ZH Hello, nice to meet you.",
                "EN 我哋嗰個",
                "EN project manager",
                "EN 話聽日先開會。",
                "?? 123",
            ]
        );
        let asked = llm.asked.borrow();
        assert_eq!(asked.len(), 3);
        assert_eq!(
            asked[1],
            "-|你聽日得唔得閒？\n1|Yes, I am free tomorrow.\n-|你好。\n2|Hello, nice to meet you."
        );
    }

    #[tokio::test]
    async fn half_a_line_is_not_a_translation() {
        let llm = fake(|system, _| {
            if system.contains("subtitles into natural English") {
                return Ok("1|Hello.".into());
            }
            bail!("busy")
        });
        let mut lines = some_lines(1);
        lines[0].text = "你好。Hello, nice to meet you.".into();
        let guide = Guide {
            target: "written".into(),
            back: "en".into(),
            ..Guide::default()
        };
        let result = translate(&llm, &guide, &mut lines, |_, _| {}).await;
        assert!(result.is_err());
        assert_eq!(lines[0].translation, "");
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
