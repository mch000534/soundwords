//! Turns words and their times into subtitles and a transcript, and saves them.

use std::ffi::{CStr, CString, c_char, c_void};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::corrections::Corrections;
use crate::files::create_new_private;
use crate::language::t;

/// Times are in seconds from the start of the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

/// One subtitle.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Line {
    pub start: f64,
    pub end: f64,
    pub text: String,
    /// Empty if it has not been translated.
    pub translation: String,
}

/// How much fits on a subtitle, counting a Chinese character as two.
const WIDEST: usize = 40;
/// Sentences up to this wide share a subtitle with the next one.
const NARROW: usize = 8;
const LONGEST: f64 = 7.0;
const SHORTEST: f64 = 1.0;
/// How long a subtitle stays after its last word, if the next one does not start yet.
const LINGER: f64 = 0.2;
/// Silence that ends a subtitle.
const PAUSE: f64 = 0.6;
/// Silence that starts a new paragraph in the transcript.
const BREAK: f64 = 2.0;
/// Paragraphs longer than this end with the next sentence.
const PARAGRAPH: f64 = 60.0;

fn wide(char: char) -> bool {
    matches!(char, '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}'
        | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ff60}' | '\u{20000}'..='\u{323af}')
}

fn width(text: &str) -> usize {
    text.chars().map(|char| 1 + usize::from(wide(char))).sum()
}

fn ends_sentence(text: &str) -> bool {
    text.trim_end()
        .ends_with(['。', '！', '？', '!', '?', '.', '…'])
}

fn ends_clause(text: &str) -> bool {
    text.trim_end()
        .ends_with(['，', '、', '；', '：', ',', ';', ':'])
}

/// Whether a line ends a sentence, by its punctuation or the silence after it.
pub fn is_last(line: &Line, next: &Line) -> bool {
    ends_sentence(&line.text) || next.start - line.end >= PAUSE - LINGER
}

/// Divides a text whose words have no times of their own, and spreads the time over them.
pub fn spread(text: &str, start: f64, end: f64) -> Vec<Word> {
    let step = (end - start) / width(text).max(1) as f64;
    let mut at = start;
    let text = separate(text);
    text.split(SEPARATOR)
        .filter(|text| !text.is_empty())
        .map(|text| {
            let start = at;
            at += width(text) as f64 * step;
            Word {
                text: text.to_owned(),
                start,
                end: at,
            }
        })
        .collect()
}

const SEPARATOR: char = '\u{1f}';

/// Puts `SEPARATOR` between the words, according to macOS.
fn separate(text: &str) -> String {
    let Ok(text) = CString::new(text) else {
        return text.to_owned();
    };
    let separated = unsafe { separate_words(text.as_ptr()) };
    let copy = unsafe { CStr::from_ptr(separated) }
        .to_string_lossy()
        .into_owned();
    unsafe { free(separated.cast()) };
    copy
}

unsafe extern "C" {
    fn separate_words(text: *const c_char) -> *mut c_char;
    fn free(pointer: *mut c_void);
}

/// Applies the corrections across the borders of words. They never change how long a text is.
fn correct(words: &mut [Word], corrections: &Corrections) {
    let text: String = words.iter().map(|word| word.text.as_str()).collect();
    let corrected = corrections.apply(text.clone());
    if corrected == text || corrected.chars().count() != text.chars().count() {
        return;
    }
    let mut chars = corrected.chars();
    for word in words {
        let length = word.text.chars().count();
        word.text = chars.by_ref().take(length).collect();
    }
}

/// Divides what was said into subtitles that are short enough to read.
pub fn lines(words: Vec<Word>, corrections: &Corrections) -> Vec<Line> {
    let mut joined: Vec<Word> = Vec::new();
    for word in words {
        if word.text.chars().any(char::is_alphanumeric) {
            joined.push(word);
        } else if let Some(last) = joined.last_mut() {
            // Punctuation comes with the time of the word after it.
            last.text.push_str(&word.text);
        }
    }
    correct(&mut joined, corrections);

    let mut lines = Vec::new();
    let mut rest = joined.as_slice();
    while !rest.is_empty() {
        let mut taken = 0;
        let mut end = rest.len();
        for (index, pair) in rest.windows(2).enumerate() {
            taken += width(&pair[0].text);
            let pause = pair[1].start - pair[0].end >= PAUSE;
            if pause || ends_sentence(&pair[0].text) && taken > NARROW {
                end = index + 1;
                break;
            }
        }
        divide(&rest[..end], &mut lines);
        rest = &rest[end..];
    }
    let starts: Vec<f64> = lines.iter().skip(1).map(|line| line.start).collect();
    for (index, line) in lines.iter_mut().enumerate() {
        let next = starts.get(index).copied().unwrap_or(f64::INFINITY);
        line.end = (line.end + LINGER)
            .max(line.start + SHORTEST)
            .min(next.max(line.start));
    }
    lines
}

/// Halves a phrase until its parts fit, preferably at a comma or where the speaker took a breath.
fn divide(words: &[Word], lines: &mut Vec<Line>) {
    let (first, last) = (&words[0], &words[words.len() - 1]);
    let text: String = words.iter().map(|word| word.text.as_str()).collect();
    let total = width(text.trim());
    if words.len() == 1 || total <= WIDEST && last.end - first.start <= LONGEST {
        lines.push(Line {
            start: first.start,
            end: last.end,
            text: text.trim().to_owned(),
            translation: String::new(),
        });
        return;
    }
    let mut left = 0;
    let mut best = (f64::INFINITY, 1);
    for (index, pair) in words.windows(2).enumerate() {
        left += width(&pair[0].text);
        let mut cost = (2.0 * left as f64 / total as f64 - 1.0).abs();
        if ends_clause(&pair[0].text) || ends_sentence(&pair[0].text) {
            cost -= 0.6;
        }
        cost -= (pair[1].start - pair[0].end).clamp(0.0, 0.5);
        if cost < best.0 {
            best = (cost, index + 1);
        }
    }
    let (left, right) = words.split_at(best.1);
    divide(left, lines);
    divide(right, lines);
}

/// A timestamp with the given sign before the milliseconds.
fn stamp(seconds: f64, sign: char) -> String {
    let millis = (seconds.max(0.0) * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}:{:02}{sign}{:03}",
        millis / 3_600_000,
        millis / 60_000 % 60,
        millis / 1000 % 60,
        millis % 1000
    )
}

/// What a subtitle file shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Content {
    Original,
    Translation,
    Both,
}

pub fn srt(lines: &[Line], content: Content) -> String {
    let mut file = String::new();
    let mut number = 0;
    for line in lines {
        // An empty line would end the subtitle early.
        let one = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let (original, translation) = (one(&line.text), one(&line.translation));
        let text = match content {
            Content::Original => original,
            Content::Translation => translation,
            Content::Both => format!("{original}\n{translation}").trim().to_owned(),
        };
        if text.is_empty() {
            continue;
        }
        number += 1;
        file.push_str(&format!(
            "{number}\n{} --> {}\n{text}\n\n",
            stamp(line.start, ','),
            stamp(line.end, ',')
        ));
    }
    file
}

/// What was said, in paragraphs that begin with their time.
pub fn transcript(lines: &[Line]) -> String {
    let mut file = String::new();
    let mut began = 0.0;
    let mut previous: Option<&Line> = None;
    for line in lines.iter().filter(|line| !line.text.trim().is_empty()) {
        let text = line.text.trim();
        let fresh = previous.is_none_or(|previous| {
            line.start - previous.end >= BREAK
                || line.start - began > PARAGRAPH && ends_sentence(&previous.text)
                || line.start - began > 2.0 * PARAGRAPH
        });
        if fresh {
            if previous.is_some() {
                file.push_str("\n\n");
            }
            began = line.start;
            file.push_str(&format!("[{}] ", &stamp(line.start, '.')[..8]));
        } else if !file.ends_with(wide) || !text.starts_with(wide) {
            file.push(' ');
        } else if !previous.is_some_and(|line| ends_sentence(&line.text) || ends_clause(&line.text))
        {
            // Chinese has no spaces to show where one subtitle's words end.
            file.push('，');
        }
        file.push_str(text);
        previous = Some(line);
    }
    if !file.is_empty() {
        file.push('\n');
    }
    file
}

/// A summary to save, which says where it comes from, as others may get to read it without knowing.
pub fn signed(summary: &str) -> String {
    let origin = t(
        "由 AI 根據自動轉錄產生，可能有錯。",
        "Written by AI from an automatic transcript. It may contain mistakes.",
    );
    format!("{}\n\n---\n\n{origin}\n", summary.trim_end())
}

/// The files to save for one recording.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Output {
    /// What to put between the recording's name and the extension, the extension, and the content.
    pub files: Vec<(&'static str, &'static str, String)>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Translated {
    #[default]
    None,
    /// Subtitles with the translation only.
    Only,
    Both,
}

/// Saves the files under the recording's name, with a number added if any of them exists already.
/// Leaves none behind if one fails.
pub fn save(output: &Output, folder: &Path, name: &str) -> Result<Vec<PathBuf>> {
    let paths = |number: usize| -> Vec<PathBuf> {
        let number = match number {
            1 => String::new(),
            number => format!(" {number}"),
        };
        let files = output.files.iter();
        files
            .map(|(label, extension, _)| folder.join(format!("{name}{label}{number}.{extension}")))
            .collect()
    };
    let paths = (1..)
        .map(paths)
        .find(|paths| !paths.iter().any(|path| path.exists()))
        .unwrap_or_default();
    let mut written = Vec::new();
    for (path, (_, _, content)) in paths.iter().zip(&output.files) {
        let result = create_new_private(path).and_then(|mut file| {
            // Only from here on is the file ours to delete.
            written.push(path.clone());
            file.write_all(content.as_bytes())?;
            file.sync_all()
        });
        if let Err(error) = result {
            for path in &written {
                let _ = fs::remove_file(path);
            }
            return Err(error).with_context(|| {
                format!(
                    "{}{}",
                    t("無法儲存 ", "Could not save "),
                    path.file_name().unwrap_or_default().to_string_lossy()
                )
            });
        }
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::Term;

    fn word(text: &str, start: f64, end: f64) -> Word {
        Word {
            text: text.into(),
            start,
            end,
        }
    }

    fn line(start: f64, end: f64, text: &str, translation: &str) -> Line {
        Line {
            start,
            end,
            text: text.into(),
            translation: translation.into(),
        }
    }

    fn texts(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|line| line.text.as_str()).collect()
    }

    #[test]
    fn time_is_spread_over_the_words() {
        let words = spread("聽日下晝用 GitHub，好。", 1.0, 3.3);
        let parts: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
        assert_eq!(parts, ["聽日", "下晝", "用 ", "GitHub，", "好。"]);
        assert_eq!(words[0].start, 1.0);
        assert!((words[3].start - 2.1).abs() < 1e-9, "{words:?}");
        assert!((words[4].end - 3.3).abs() < 1e-9);
        assert!(spread("", 0.0, 1.0).is_empty());
    }

    #[test]
    fn subtitles_end_at_pauses_and_sentences() {
        let words = vec![
            word("今日", 1.0, 1.5),
            word("開會", 1.5, 2.0),
            word("。", 4.0, 4.0),
            word("好", 4.0, 4.2),
            word("。", 4.3, 4.3),
            word("大家準備好未", 4.3, 6.0),
            word("？", 6.1, 6.1),
            word("開始", 6.1, 6.6),
        ];
        let lines = lines(words, &Corrections::default());
        assert_eq!(
            lines,
            [
                line(1.0, 2.2, "今日開會。", ""),
                line(4.0, 6.1, "好。大家準備好未？", ""),
                line(6.1, 7.1, "開始", ""),
            ]
        );
    }

    #[test]
    fn long_subtitles_are_divided_at_a_comma() {
        let text = "如果你哋今日得閒嘅話，不如一齊去食飯，之後再返嚟繼續討論下一步應該點樣做";
        let lines = lines(spread(text, 0.0, 9.0), &Corrections::default());
        assert_eq!(texts(&lines).concat(), text);
        assert!(texts(&lines)[0].ends_with('，'), "{lines:?}");
        for (line, next) in lines.iter().zip(&lines[1..]) {
            assert!(width(&line.text) <= WIDEST);
            assert!(line.end <= next.start && line.start < line.end);
        }
    }

    #[test]
    fn corrections_reach_across_words() {
        let corrections = Corrections::default();
        corrections.set(&[Term {
            source: "陳志明".into(),
            translation: "陳智明".into(),
        }]);
        let words = vec![word("搵陳", 0.0, 0.5), word("志明", 0.5, 1.0)];
        assert_eq!(texts(&lines(words, &corrections)), ["搵陳智明"]);
    }

    #[test]
    fn subtitle_files_leave_out_empty_lines() {
        let lines = [
            line(0.5, 2.0, "早晨\n大家", "Good morning"),
            line(2.0, 3.0, " ", ""),
            line(3661.0, 3662.25, "再見", ""),
        ];
        assert_eq!(
            srt(&lines, Content::Both),
            "1\n00:00:00,500 --> 00:00:02,000\n早晨 大家\nGood morning\n\n\
             2\n01:01:01,000 --> 01:01:02,250\n再見\n\n"
        );
        assert_eq!(
            srt(&lines, Content::Translation),
            "1\n00:00:00,500 --> 00:00:02,000\nGood morning\n\n"
        );
    }

    #[test]
    fn transcripts_have_paragraphs() {
        let lines = [
            line(1.0, 2.0, "今日開會。", ""),
            line(2.0, 3.0, "第一", ""),
            line(3.0, 4.0, "講下 app", ""),
            line(4.0, 5.0, "update", ""),
            line(65.0, 66.0, "多謝", ""),
        ];
        assert_eq!(
            transcript(&lines),
            "[00:00:01] 今日開會。第一，講下 app update\n\n[00:01:05] 多謝\n"
        );
        assert_eq!(transcript(&[]), "");
    }

    #[test]
    fn saving_never_replaces_a_file() {
        let folder = std::env::temp_dir().join(format!("st-subtitles-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("片.srt"), "mine").unwrap();
        let output = Output {
            files: vec![("", "txt", "a".into()), ("", "srt", "b".into())],
        };
        let saved = save(&output, &folder, "片").unwrap();
        assert_eq!(saved, [folder.join("片 2.txt"), folder.join("片 2.srt")]);
        assert_eq!(fs::read_to_string(folder.join("片.srt")).unwrap(), "mine");
        assert_eq!(fs::read_to_string(&saved[1]).unwrap(), "b");
        // Too long a name for the last file: the first must not stay either.
        let label: &'static str = Box::leak("長".repeat(300).into_boxed_str());
        let output = Output {
            files: vec![("", "md", "a".into()), (label, "md", "b".into())],
        };
        assert!(save(&output, &folder, "片").is_err());
        assert!(!folder.join("片.md").exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
