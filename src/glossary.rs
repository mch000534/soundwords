use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Serialize;

use crate::files::create_private;
use crate::language::t;
use crate::llm::Term;

/// Far more than any dictionary needs, as all of it is sent with every caption.
const LARGEST: u64 = 1024 * 1024;
const HEADERS: [[&str; 2]; 2] = [["原文", "譯法"], ["Original", "Translation"]];

/// The outcome of adding a file's terms to the dictionary.
#[derive(Debug, PartialEq, Serialize)]
pub struct Import {
    pub glossary: Vec<Term>,
    pub added: usize,
    /// Rows that were blank, unfinished or already there.
    pub skipped: usize,
    /// Everything the file has for the terms that the dictionary translates differently. Not added yet.
    pub conflicts: Vec<Term>,
}

pub fn export(terms: &[Term], path: &Path) -> Result<()> {
    ensure!(
        !terms.is_empty(),
        t(
            "詞典未有填好的詞語",
            "The dictionary has no completed terms yet"
        )
    );
    create_private(path)
        .and_then(|mut file| file.write_all(write(terms).as_bytes()))
        .context(t("無法寫入檔案", "Could not write the file"))
}

pub fn import(current: Vec<Term>, path: &Path) -> Result<Import> {
    let unreadable = || t("無法讀取檔案", "Could not read the file");
    ensure!(
        fs::metadata(path).with_context(unreadable)?.is_file(),
        unreadable()
    );
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(LARGEST + 1).read_to_end(&mut bytes))
        .with_context(unreadable)?;
    ensure!(
        bytes.len() as u64 <= LARGEST,
        t(
            "檔案太大，詞典最多 1 MB",
            "The file is too large: a dictionary can have up to 1 MB"
        )
    );
    let text = String::from_utf8(bytes).map_err(|_| {
        anyhow!(t(
            "檔案不是 UTF-8 文字。在 Excel 請另存為「CSV UTF-8」",
            "The file is not UTF-8 text. In Excel, save it as “CSV UTF-8”"
        ))
    })?;
    let (terms, blank) = read(&text)?;
    let mut import = merge(current, terms);
    import.skipped += blank;
    Ok(import)
}

/// Starts with a byte order mark, without which Excel garbles Chinese.
/// Whether a spreadsheet would run the field as a formula, not counting the marks that prevent it.
fn formula(field: &str) -> bool {
    field
        .trim_start_matches('\'')
        .starts_with(['=', '+', '-', '@', '\t', '\r'])
}

fn write(terms: &[Term]) -> String {
    let quote = |field: &str| {
        let mark = if formula(field) { "'" } else { "" };
        if field.contains([',', '"', '\n', '\r']) {
            format!("\"{mark}{}\"", field.replace('"', "\"\""))
        } else {
            format!("{mark}{field}")
        }
    };
    let header = t("原文,譯法", "Original,Translation");
    let mut text = format!("\u{feff}{header}\r\n");
    for term in terms {
        text += &format!("{},{}\r\n", quote(&term.source), quote(&term.translation));
    }
    text
}

/// The completed terms in the file, and how many rows were not.
fn read(text: &str) -> Result<(Vec<Term>, usize)> {
    let mut terms = Vec::new();
    let mut blank = 0;
    for (index, (line, row)) in rows(text)?.into_iter().enumerate() {
        // A term is one line of the prompt.
        let row: Vec<String> = row
            .iter()
            .map(|field| field.replace(['\r', '\n'], " ").trim().to_owned())
            .map(|field| match field.strip_prefix('\'') {
                Some(rest) if formula(rest) => rest.to_owned(),
                _ => field,
            })
            .collect();
        if index == 0
            && HEADERS
                .iter()
                .any(|header| row.starts_with(&header.map(String::from)))
        {
            continue;
        }
        if row.iter().all(String::is_empty) {
            blank += 1;
            continue;
        }
        if row.len() < 2 || row[2..].iter().any(|field| !field.is_empty()) {
            bail!(
                "{}{line}{}",
                t("第 ", "Line "),
                t(
                    " 行不是兩欄。每行要有原文和譯法，用逗號分隔",
                    " does not have two columns. Each line needs the original and its translation, separated by a comma"
                )
            );
        }
        if row[0].is_empty() || row[1].is_empty() {
            blank += 1;
            continue;
        }
        terms.push(Term {
            source: row[0].clone(),
            translation: row[1].clone(),
        });
    }
    ensure!(
        !terms.is_empty(),
        t("檔案沒有詞語", "The file has no terms")
    );
    Ok((terms, blank))
}

/// Splits CSV into rows, each with the line it starts on.
fn rows(text: &str) -> Result<Vec<(usize, Vec<String>)>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let (mut line, mut start) = (1, 1);
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(char) = chars.next() {
        match char {
            '"' if field.is_empty() => loop {
                match chars.next() {
                    Some('"') if chars.next_if_eq(&'"').is_some() => field.push('"'),
                    Some('"') => break,
                    Some(char) => {
                        line += usize::from(char == '\n');
                        field.push(char);
                    }
                    None => bail!(
                        "{}{start}{}",
                        t("第 ", "Line "),
                        t(
                            " 行的引號沒有結束",
                            " has a quotation mark that is never closed"
                        )
                    ),
                }
            },
            ',' => row.push(std::mem::take(&mut field)),
            '\r' | '\n' => {
                if char == '\r' {
                    chars.next_if_eq(&'\n');
                }
                row.push(std::mem::take(&mut field));
                rows.push((start, std::mem::take(&mut row)));
                line += 1;
                start = line;
            }
            _ => field.push(char),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push((start, row));
    }
    Ok(rows)
}

fn merge(current: Vec<Term>, terms: Vec<Term>) -> Import {
    let same = |a: &Term, b: &Term| {
        a.source.trim() == b.source.trim() && a.translation.trim() == b.translation.trim()
    };
    let mut unique: Vec<Term> = Vec::new();
    let mut skipped = 0;
    for term in terms {
        if unique.iter().any(|other| same(other, &term)) {
            skipped += 1;
        } else {
            unique.push(term);
        }
    }
    // Rows the user has not filled in would otherwise stay next to the imported term.
    let mut glossary = current;
    glossary.retain(|term| {
        let source = term.source.trim();
        !term.translation.trim().is_empty()
            || !source.is_empty() && unique.iter().all(|other| other.source != source)
    });

    let known = |term: &Term| glossary.iter().any(|other| same(other, term));
    let taken = |source: &str| glossary.iter().any(|other| other.source.trim() == source);
    let disputed: Vec<String> = unique
        .iter()
        .filter(|term| taken(&term.source) && !known(term))
        .map(|term| term.source.clone())
        .collect();
    let (conflicts, rest): (Vec<Term>, Vec<Term>) = unique
        .into_iter()
        .partition(|term| disputed.contains(&term.source));
    let (old, new): (Vec<Term>, Vec<Term>) = rest.into_iter().partition(known);
    skipped += old.len();
    let added = new.len();
    glossary.extend(new);
    Import {
        glossary,
        added,
        skipped,
        conflicts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms(pairs: &[(&str, &str)]) -> Vec<Term> {
        pairs
            .iter()
            .map(|(source, translation)| Term {
                source: (*source).into(),
                translation: (*translation).into(),
            })
            .collect()
    }

    #[test]
    fn exported_terms_come_back_unchanged() {
        let original = terms(&[
            ("港鐵", "MTR"),
            ("佢話\"好\"", "He said \"yes\", twice"),
            ("\"引號\"", "a,b,,c"),
            ("原文", "譯法"),
            ("一詞", "two"),
            ("一詞", "meanings"),
            ("=1+1", "2; 3\t4"),
            ("-5度", "@home, \"+1\""),
            ("'=1", "'quoted'"),
        ]);
        for row in write(&original).lines() {
            assert!(!row.starts_with(['=', '-', '@']), "{row}");
        }
        let path = std::env::temp_dir().join(format!("st-terms-{}.csv", std::process::id()));
        export(&original, &path).unwrap();
        let import = import(Vec::new(), &path).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(import.glossary, original);
        assert_eq!((import.added, import.skipped), (9, 0));
        assert!(import.conflicts.is_empty());
    }

    #[test]
    fn reads_files_from_other_programs() {
        for text in [
            "港鐵,MTR\n中環,Central",
            "港鐵,MTR,\r中環,Central,\r",
            "Original,Translation\r\n 港鐵 ,\"MTR\"\r\n\r\n,\r\n上環,\r\n中環,\"Central\"\r\n",
        ] {
            let (found, _) = read(text).unwrap();
            assert_eq!(
                found,
                terms(&[("港鐵", "MTR"), ("中環", "Central")]),
                "{text:?}"
            );
        }
        assert_eq!(read("a,b\n,\n\nc,\n").unwrap().1, 3);
        assert_eq!(read("\"a\nb\",c").unwrap().0, terms(&[("a b", "c")]));
    }

    #[test]
    fn says_what_is_wrong_with_a_file() {
        for (text, reason) in [
            ("a,b\n\"x\ny\",z\n只有一欄", "第 4 行不是兩欄"),
            ("a,b,c", "第 1 行不是兩欄"),
            ("a,b\nc,\"d\n", "第 2 行的引號沒有結束"),
            ("原文,譯法\n", "檔案沒有詞語"),
            ("", "檔案沒有詞語"),
        ] {
            let error = read(text).unwrap_err().to_string();
            assert!(error.starts_with(reason), "{error}");
        }
    }

    #[test]
    fn imported_terms_are_added_without_changing_the_others() {
        let current = terms(&[
            ("港鐵", "MTR"),
            ("阿Ken ", "Ken"),
            ("上環", ""),
            ("", ""),
            ("半", ""),
        ]);
        let file = terms(&[
            ("港鐵", "MTR"),
            ("阿Ken", "Kenneth"),
            ("上環", "Sheung Wan"),
            ("中環", "Central"),
            ("中環", "Central"),
        ]);
        assert_eq!(
            merge(current, file),
            Import {
                glossary: terms(&[
                    ("港鐵", "MTR"),
                    ("阿Ken ", "Ken"),
                    ("半", ""),
                    ("上環", "Sheung Wan"),
                    ("中環", "Central")
                ]),
                added: 2,
                skipped: 2,
                conflicts: terms(&[("阿Ken", "Kenneth")]),
            }
        );
    }

    #[test]
    fn a_conflict_brings_every_translation_the_file_has() {
        let file = terms(&[("行", "walk"), ("行", "OK")]);
        let import = merge(terms(&[("行", "walk")]), file.clone());
        assert_eq!((import.added, import.skipped), (0, 0));
        assert_eq!(import.conflicts, file);
    }
}
