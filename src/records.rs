//! Keeps what the captions heard, if the user wants that, to read, search and export it later.
//!
//! Each session is a file to which every caption, translation and change is added as a line of JSON. What
//! was heard before a crash is therefore still there after it.

use std::collections::{BTreeMap, btree_map};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use time::{OffsetDateTime, UtcOffset, format_description};

use crate::app::{self, State};
use crate::digest::{self, Llm};
use crate::jobs::Outcome;
use crate::language::t;
use crate::llm::Client;
use crate::subtitles::{self, Content, Line, Output, srt, transcript};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub keep: bool,
    /// How long, or 0 for ever.
    pub days: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            keep: false,
            days: 30,
        }
    }
}

/// A line of the file. The `id` is that of the caption.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Entry {
    /// Times are in seconds since the session began to listen.
    Caption {
        id: u64,
        start: f64,
        end: f64,
        text: String,
    },
    Translation {
        id: u64,
        text: String,
    },
    /// The user has corrected the original.
    Correction {
        id: u64,
        text: String,
    },
    Summary {
        text: String,
    },
}

#[derive(Default)]
struct Record {
    ids: Vec<u64>,
    lines: Vec<Line>,
    summary: String,
    summarizing: bool,
    /// Why there is no summary.
    problem: Option<String>,
}

impl Record {
    fn apply(&mut self, entry: Entry) {
        match entry {
            Entry::Caption {
                id,
                start,
                end,
                text,
            } => {
                self.ids.push(id);
                self.lines.push(Line {
                    start,
                    end,
                    text,
                    translation: String::new(),
                });
            }
            Entry::Translation { id, text } => {
                if let Some(line) = self.line(id) {
                    line.translation = text;
                }
            }
            Entry::Correction { id, text } => {
                if let Some(line) = self.line(id) {
                    line.text = text;
                }
            }
            Entry::Summary { text } => self.summary = text,
        }
    }

    fn line(&mut self, id: u64) -> Option<&mut Line> {
        let index = self.ids.iter().rposition(|other| *other == id)?;
        self.lines.get_mut(index)
    }

    /// What to show of it in a search: the first text that has `query`, which is in lower case.
    fn find(&self, query: &str) -> Option<&str> {
        let lines = self.lines.iter();
        lines
            .flat_map(|line| [&line.text, &line.translation])
            .chain([&self.summary])
            .map(|text| text.trim())
            .find(|text| !text.is_empty() && text.to_lowercase().contains(query))
    }
}

/// What the settings window shows in its list.
#[derive(Debug, Serialize)]
pub struct Shown {
    /// When it began, in milliseconds since 1970.
    id: u64,
    /// In seconds.
    length: f64,
    text: String,
    live: bool,
    summarizing: bool,
    problem: Option<String>,
}

/// What to export.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Transcript,
    Original,
    Translation,
    Both,
    Summary,
}

#[derive(Default)]
struct List {
    records: BTreeMap<u64, Record>,
    /// The session that is being heard.
    live: Option<u64>,
}

pub struct Records {
    folder: PathBuf,
    list: Mutex<List>,
}

impl Records {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            list: Mutex::default(),
        }
    }

    fn path(&self, record: u64) -> PathBuf {
        self.folder.join(format!("{record}.jsonl"))
    }

    /// Reads the records from earlier. A new one may have begun meanwhile.
    fn load(&self) {
        let Ok(folder) = fs::read_dir(&self.folder) else {
            return;
        };
        for path in folder.flatten().map(|entry| entry.path()) {
            let id = path
                .file_stem()
                .and_then(|name| name.to_str()?.parse().ok());
            let (Some(id), Some("jsonl")) = (id, path.extension().and_then(|kind| kind.to_str()))
            else {
                continue;
            };
            // Before reading, or a record that is deleted meanwhile would come back.
            let mut list = self.list.lock().unwrap();
            let Ok(data) = fs::read(&path) else {
                continue;
            };
            let mut record = Record::default();
            // The app or the Mac may have stopped in the middle of a line.
            for line in data.split(|byte| *byte == b'\n') {
                if let Ok(entry) = serde_json::from_slice(line) {
                    record.apply(entry);
                }
            }
            if let btree_map::Entry::Vacant(place) = list.records.entry(id) {
                if data.last().is_some_and(|byte| *byte != b'\n') {
                    // Or the next entry would be lost with that line.
                    let _ = append(&path, b"\n");
                }
                place.insert(record);
            }
        }
    }

    /// Begins a session, which only gets a file once something is said.
    pub fn begin(&self) -> u64 {
        let mut list = self.list.lock().unwrap();
        let last = list.records.keys().next_back().copied();
        let id = now().max(last.unwrap_or(0) + 1);
        list.live = Some(id);
        id
    }

    pub fn end(&self, record: u64) {
        let mut list = self.list.lock().unwrap();
        if list.live == Some(record) {
            list.live = None;
        }
    }

    fn write(&self, list: &mut List, record: u64, entry: Entry) -> Result<()> {
        let mut line = serde_json::to_vec(&entry)?;
        line.push(b'\n');
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.folder)
            .and_then(|()| append(&self.path(record), &line))
            .context(t("無法保存收音紀錄", "Could not save the record"))?;
        list.records.entry(record).or_default().apply(entry);
        Ok(())
    }

    pub fn add(&self, record: u64, id: u64, span: (f64, f64), text: &str) -> Result<()> {
        let mut list = self.list.lock().unwrap();
        let lines = list.records.get(&record).map(|record| &record.lines);
        let previous = lines
            .and_then(|lines| lines.last())
            .map_or(0.0, |line| line.end);
        // The recognizer can hear words that the voice detector has missed.
        let start = span.0.max(previous);
        let entry = Entry::Caption {
            id,
            start,
            end: span.1.max(start + 0.5),
            text: text.to_owned(),
        };
        self.write(&mut list, record, entry)
    }

    /// Does nothing if there is no such caption, as when the user has deleted the record.
    pub fn translated(&self, record: u64, id: u64, text: &str) -> Result<()> {
        let mut list = self.list.lock().unwrap();
        let found = list
            .records
            .get_mut(&record)
            .and_then(|found| found.line(id));
        if found.is_none() {
            return Ok(());
        }
        let text = text.to_owned();
        self.write(&mut list, record, Entry::Translation { id, text })
    }

    /// Changes the original or the translation of a line, or without `index`, the summary.
    fn edit(&self, record: u64, index: Option<usize>, original: bool, text: String) -> Result<()> {
        let mut list = self.list.lock().unwrap();
        let Some(found) = list.records.get(&record) else {
            return Ok(());
        };
        let entry = match index {
            None => Entry::Summary { text },
            Some(index) => match found.ids.get(index) {
                Some(&id) if original => Entry::Correction { id, text },
                Some(&id) => Entry::Translation { id, text },
                None => return Ok(()),
            },
        };
        self.write(&mut list, record, entry)
    }

    /// The latest first; with a query, only those that contain it.
    pub fn list(&self, query: &str) -> Vec<Shown> {
        let query = query.trim().to_lowercase();
        let list = self.list.lock().unwrap();
        let records = list.records.iter().rev();
        records
            .filter_map(|(&id, record)| {
                Some(Shown {
                    id,
                    length: record.lines.last().map_or(0.0, |line| line.end),
                    text: record.find(&query)?.chars().take(120).collect(),
                    live: list.live == Some(id),
                    summarizing: record.summarizing,
                    problem: record.problem.clone(),
                })
            })
            .collect()
    }

    pub fn outcome(&self, record: u64) -> Option<Outcome> {
        let list = self.list.lock().unwrap();
        let record = list.records.get(&record)?;
        Some(Outcome {
            lines: record.lines.clone(),
            summary: record.summary.clone(),
        })
    }

    /// Deletes one record, or all of them. What is heard later in the current session is kept again.
    fn delete(&self, record: Option<u64>) -> Result<()> {
        let mut list = self.list.lock().unwrap();
        self.remove(&mut list, |id| record.is_none_or(|record| id == record))
    }

    /// Deletes what the user no longer wants to keep.
    fn expire(&self, days: u32, now: u64) -> Result<()> {
        if days == 0 {
            return Ok(());
        }
        let limit = now.saturating_sub(u64::from(days) * 24 * 60 * 60 * 1000);
        let mut list = self.list.lock().unwrap();
        let live = list.live;
        self.remove(&mut list, |id| id < limit && Some(id) != live)
    }

    fn remove(&self, list: &mut List, wanted: impl Fn(u64) -> bool) -> Result<()> {
        let ids: Vec<u64> = list
            .records
            .keys()
            .copied()
            .filter(|id| wanted(*id))
            .collect();
        for id in ids {
            match fs::remove_file(self.path(id)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(error)
                        .context(t("無法刪除收音紀錄", "Could not delete the record"));
                }
                _ => list.records.remove(&id),
            };
        }
        Ok(())
    }

    fn output(&self, record: u64, format: Format) -> Option<Output> {
        let Outcome { lines, summary } = self.outcome(record)?;
        let (label, extension, content) = match format {
            Format::Transcript => ("", "txt", transcript(&lines)),
            Format::Original => ("", "srt", srt(&lines, Content::Original)),
            Format::Translation => (
                t(" 譯文", " translation"),
                "srt",
                srt(&lines, Content::Translation),
            ),
            Format::Both => (t(" 雙語", " bilingual"), "srt", srt(&lines, Content::Both)),
            Format::Summary => (t(" 總結", " summary"), "md", subtitles::signed(&summary)),
        };
        let empty = match format {
            Format::Summary => summary.trim().is_empty(),
            _ => content.trim().is_empty(),
        };
        (!empty).then(|| Output {
            files: vec![(label, extension, content)],
        })
    }
}

fn append(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(data)
}

/// In milliseconds since 1970.
fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| now.as_millis() as u64)
}

pub fn changed(app: &AppHandle) {
    let _ = app.emit("records", ());
}

/// Reads the records and deletes old ones, now and every hour.
pub fn watch(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<State>();
        state.records.load();
        loop {
            let days = state.settings().records.days;
            if let Err(error) = state.records.expire(days, now()) {
                eprintln!("records: {error:#}");
            }
            changed(&app);
            std::thread::sleep(Duration::from_secs(60 * 60));
        }
    });
}

pub fn edit(
    app: &AppHandle,
    record: u64,
    index: Option<usize>,
    original: bool,
    text: String,
) -> Result<()> {
    let result = app
        .state::<State>()
        .records
        .edit(record, index, original, text);
    changed(app);
    result
}

pub fn delete(app: &AppHandle, record: Option<u64>) -> Result<()> {
    let result = app.state::<State>().records.delete(record);
    changed(app);
    result
}

/// What to call the files of a record: when it began.
fn name(record: u64) -> String {
    let format = format_description::parse_borrowed::<3>("[year]-[month]-[day] [hour].[minute]");
    let began = OffsetDateTime::from_unix_timestamp((record / 1000) as i64);
    let stamp = began.ok().zip(format.ok()).and_then(|(began, format)| {
        let offset = UtcOffset::local_offset_at(began).unwrap_or(UtcOffset::UTC);
        began.to_offset(offset).format(&format).ok()
    });
    format!(
        "{} {}",
        t("收音紀錄", "Captions"),
        stamp.unwrap_or_else(|| record.to_string())
    )
}

/// Saves a record in the folder the user chooses. Returns whether they did. Only on the main thread.
pub fn export(app: &AppHandle, record: u64, format: Format) -> Result<bool> {
    let Some(output) = app.state::<State>().records.output(record, format) else {
        bail!(match format {
            Format::Summary => t("還未有總結", "There is no summary yet"),
            Format::Translation => t("這個紀錄沒有譯文", "This record has no translation"),
            _ => t("這個紀錄沒有文字", "This record has no text"),
        });
    };
    let Some(folder) = crate::files::choose_folder(None) else {
        return Ok(false);
    };
    subtitles::save(&output, &folder, &name(record))?;
    Ok(true)
}

/// Has the LLM summarize a record. The list shows how that goes.
pub fn summarize(app: &AppHandle, record: u64) -> Result<()> {
    let state = app.state::<State>();
    let settings = state.settings();
    let endpoint = state.endpoint(&settings).ok_or_else(|| {
        anyhow!(t(
            "總結需要 LLM，請先在「AI 模型」設定",
            "A summary needs an LLM. Set one up under AI Model first."
        ))
    })?;
    let llm = {
        let (app, receiver) = (app.clone(), endpoint.receiver());
        // Unless the user has deleted it, or changed which LLM is used.
        let wanted = move || {
            let state = app.state::<State>();
            let kept = state
                .records
                .list
                .lock()
                .unwrap()
                .records
                .contains_key(&record);
            kept && state.still_uses(&receiver)
        };
        Llm {
            client: Client::patient()?.only_while(wanted),
            endpoint,
        }
    };
    let text = {
        let mut list = state.records.list.lock().unwrap();
        let live = list.live == Some(record);
        let Some(found) = list.records.get_mut(&record) else {
            return Ok(());
        };
        ensure!(
            !live,
            t("請先停止收音", "Stop listening before you summarize")
        );
        if std::mem::replace(&mut found.summarizing, true) {
            return Ok(());
        }
        found.problem = None;
        transcript(&found.lines)
    };
    changed(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let guide = settings.guide();
        let written = digest::summarize(&llm, &guide, settings.language, &text, |_| {}).await;
        let state = app.state::<State>();
        let mut list = state.records.list.lock().unwrap();
        // The user may have deleted it.
        if let Some(found) = list.records.get_mut(&record) {
            found.summarizing = false;
            let result = written.and_then(|text| {
                let text = text.trim().to_owned();
                state
                    .records
                    .write(&mut list, record, Entry::Summary { text })
            });
            if let (Err(error), Some(found)) = (result, list.records.get_mut(&record)) {
                found.problem = Some(format!("{error:#}"));
            }
        }
        drop(list);
        changed(&app);
    });
    Ok(())
}

/// Tells the user once per session that nothing is being kept.
pub fn report(app: &AppHandle, failed: &mut bool, result: Result<()>) {
    if let Err(error) = result
        && !std::mem::replace(failed, true)
    {
        app::notify_error(app, &error);
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn records(name: &str) -> Records {
        let folder = std::env::temp_dir().join(format!("st-records-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        Records::new(folder)
    }

    fn reopen(records: &Records) -> Records {
        let again = Records::new(records.folder.clone());
        again.load();
        again
    }

    #[test]
    fn what_was_heard_is_there_after_a_restart() {
        let records = records("restart");
        let id = records.begin();
        assert!(!records.folder.exists(), "nothing has been said yet");
        records.add(id, 7, (1.0, 2.5), "今日開會").unwrap();
        records.add(id, 8, (2.0, 2.1), "下星期三").unwrap();
        records.translated(id, 8, "Next Wednesday").unwrap();
        records
            .edit(id, Some(0), true, "今日開會。".into())
            .unwrap();
        records.edit(id, None, false, "## 重點".into()).unwrap();
        // As if the app had stopped in the middle of a line.
        append(&records.path(id), br#"{"kind":"caption","id":9,"te"#).unwrap();

        let again = reopen(&records);
        let outcome = again.outcome(id).unwrap();
        assert_eq!(outcome.summary, "## 重點");
        assert_eq!(outcome.lines.len(), 2);
        assert_eq!(outcome.lines[0].text, "今日開會。");
        assert_eq!(outcome.lines[1].translation, "Next Wednesday");
        // Subtitles must not overlap, nor be too short to see.
        assert_eq!((outcome.lines[1].start, outcome.lines[1].end), (2.5, 3.0));

        again.add(id, 10, (5.0, 6.0), "再見").unwrap();
        assert_eq!(reopen(&again).outcome(id).unwrap().lines.len(), 3);
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            (mode(&records.path(id)), mode(&records.folder)),
            (0o600, 0o700)
        );
        fs::remove_dir_all(&records.folder).unwrap();
    }

    #[test]
    fn originals_translations_and_summaries_can_be_searched() {
        let records = records("search");
        let first = records.begin();
        records.add(first, 1, (0.0, 1.0), "今日開會").unwrap();
        records.translated(first, 1, "Meeting today").unwrap();
        records.end(first);
        let second = records.begin();
        assert!(second > first);
        records.add(second, 2, (0.0, 1.0), "去飲茶").unwrap();
        let found = |query: &str| -> Vec<(u64, String)> {
            let list = records.list(query).into_iter();
            list.map(|shown| (shown.id, shown.text)).collect()
        };
        assert_eq!(found("").len(), 2);
        assert_eq!(found("")[0].0, second, "the latest first");
        assert_eq!(found(" MEETING "), [(first, "Meeting today".to_owned())]);
        assert_eq!(found("飲茶"), [(second, "去飲茶".to_owned())]);
        assert!(found("聽日").is_empty());
        assert!(records.list("")[0].live && !records.list("")[1].live);
        fs::remove_dir_all(&records.folder).unwrap();
    }

    #[test]
    fn old_records_are_deleted_unless_still_being_heard() {
        const DAY: u64 = 24 * 60 * 60 * 1000;
        let records = records("expire");
        for id in [DAY, 20 * DAY, 40 * DAY] {
            records.add(id, 1, (0.0, 1.0), "字").unwrap();
        }
        let left = |records: &Records| -> Vec<u64> {
            records
                .list("")
                .iter()
                .map(|shown| shown.id / DAY)
                .collect()
        };
        records.expire(0, 41 * DAY).unwrap();
        assert_eq!(left(&records), [40, 20, 1]);
        records.list.lock().unwrap().live = Some(DAY);
        records.expire(7, 41 * DAY).unwrap();
        assert_eq!(left(&records), [40, 1]);
        records.delete(Some(40 * DAY)).unwrap();
        assert_eq!(left(&reopen(&records)), [1], "the files are gone as well");
        records.delete(None).unwrap();
        assert_eq!(fs::read_dir(&records.folder).unwrap().count(), 0);
        // A translation that arrives late must not bring it back.
        records.translated(DAY, 1, "word").unwrap();
        assert_eq!(fs::read_dir(&records.folder).unwrap().count(), 0);
        fs::remove_dir_all(&records.folder).unwrap();
    }

    #[test]
    fn only_what_is_there_can_be_exported() {
        let records = records("export");
        let id = records.begin();
        records.add(id, 1, (1.0, 2.0), "今日開會").unwrap();
        let output = |format| records.output(id, format).map(|output| output.files);
        assert_eq!(output(Format::Translation), None);
        assert_eq!(output(Format::Summary), None);
        assert_eq!(
            output(Format::Original).unwrap()[0].2,
            "1\n00:00:01,000 --> 00:00:02,000\n今日開會\n\n"
        );
        assert!(!name(id).contains(['/', ':']));
        fs::remove_dir_all(&records.folder).unwrap();
    }
}
