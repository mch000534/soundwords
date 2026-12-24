//! The files the user wants transcribed: a list that is worked through one after another.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, ensure};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
use objc2_foundation::{NSString, NSURL};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::app::State;
use crate::digest::{self, Llm};
use crate::language::t;
use crate::llm::Client;
use crate::model;
use crate::session::EngineKind;
use crate::settings::Settings;
use crate::subtitles::{Content, Line, Output, Translated, srt, transcript};
use crate::transcribe::{Control, Step, Task, transcribe};

/// What the user wants from their files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// `None` for the one that captions use.
    pub engine: Option<EngineKind>,
    /// Like `Settings::mlx_model`, if `engine` is `EngineKind::Mlx`.
    pub mlx_model: String,
    /// What is spoken, for Apple's engine.
    pub locale: String,
    pub transcript: bool,
    pub subtitles: bool,
    pub translated: Translated,
    pub summary: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            engine: None,
            mlx_model: String::new(),
            locale: "zh-HK".into(),
            transcript: true,
            subtitles: true,
            translated: Translated::default(),
            summary: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    /// Until the user starts it.
    Added,
    Queued,
    Loading,
    /// macOS is downloading its own speech model.
    Installing,
    Working,
    /// Making way for captions or voice input.
    Paused,
    Translating,
    Summarizing,
    /// There is text to look at and save.
    Done,
    Failed,
}

impl Stage {
    fn running(self) -> bool {
        !matches!(self, Self::Added | Self::Queued | Self::Done | Self::Failed)
    }
}

/// What the settings window shows in its list.
#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    id: u64,
    name: String,
    stage: Stage,
    /// Of the current stage, from 0 to 1.
    progress: f64,
    /// Why it failed, or why the translation or summary did.
    problem: Option<String>,
    /// Whether everything has been translated, and summarized.
    translated: bool,
    summarized: bool,
    saved: bool,
}

struct Job {
    path: PathBuf,
    lines: Vec<Line>,
    summary: String,
    cancel: Arc<AtomicBool>,
    /// The model it is being done with.
    model: Option<PathBuf>,
    shown: Summary,
}

#[derive(Default)]
struct List {
    jobs: Vec<Job>,
    next: u64,
    /// Whether there is a thread working through the list.
    working: bool,
}

#[derive(Default)]
pub struct Jobs(Mutex<List>);

/// What came out of a file, for the user to check and change.
#[derive(Serialize)]
pub struct Outcome {
    lines: Vec<Line>,
    summary: String,
}

impl Jobs {
    pub fn list(&self) -> Vec<Summary> {
        let list = self.0.lock().unwrap();
        list.jobs.iter().map(|job| job.shown.clone()).collect()
    }

    pub fn outcome(&self, id: u64) -> Option<Outcome> {
        let mut list = self.0.lock().unwrap();
        let job = list.find(id)?;
        Some(Outcome {
            lines: job.lines.clone(),
            summary: job.summary.clone(),
        })
    }

    /// Whether a file is being transcribed with the model in this folder.
    pub fn using(&self, model: &Path) -> bool {
        let list = self.0.lock().unwrap();
        list.jobs
            .iter()
            .any(|job| job.shown.stage.running() && job.model.as_deref() == Some(model))
    }

    pub fn stop_and_wait(&self, timeout: Duration) {
        for job in &mut self.0.lock().unwrap().jobs {
            job.cancel.store(true, Ordering::Relaxed);
            if job.shown.stage == Stage::Queued {
                job.rest();
            }
        }
        let deadline = Instant::now() + timeout;
        while self.0.lock().unwrap().working && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Whether there are results that only exist here, finished or not.
    pub fn would_lose(&self) -> bool {
        let list = self.0.lock().unwrap();
        list.jobs
            .iter()
            .any(|job| !job.lines.is_empty() && !job.shown.saved)
    }

    /// The first file, for where to save by default, and whether there is anything to save.
    pub fn unsaved(&self) -> Option<PathBuf> {
        let list = self.0.lock().unwrap();
        let mut jobs = list.jobs.iter();
        jobs.find(|job| job.savable()).map(|job| job.path.clone())
    }
}

impl List {
    fn find(&mut self, id: u64) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|job| job.shown.id == id)
    }
}

impl Job {
    fn savable(&self) -> bool {
        self.shown.stage == Stage::Done && !self.shown.saved
    }

    /// Back to where the user can start it again, with what there is.
    fn rest(&mut self) {
        self.shown.stage = if self.lines.is_empty() {
            Stage::Added
        } else {
            Stage::Done
        };
    }

    fn review(&mut self) {
        self.shown.translated = !self.lines.is_empty()
            && self
                .lines
                .iter()
                .all(|line| line.text.trim().is_empty() || !line.translation.trim().is_empty());
        self.shown.summarized = !self.summary.trim().is_empty();
    }

    fn output(&self, options: &Options) -> Output {
        let mut files = Vec::new();
        if options.transcript {
            files.push(("", "txt", transcript(&self.lines)));
        }
        if options.subtitles {
            files.push(("", "srt", srt(&self.lines, Content::Original)));
        }
        let translated = match options.translated {
            Translated::None => None,
            Translated::Only => Some((t(" 譯文", " translation"), Content::Translation)),
            Translated::Both => Some((t(" 雙語", " bilingual"), Content::Both)),
        };
        // Half a translation is better kept for when it is complete.
        if let Some((label, content)) = translated.filter(|_| self.shown.translated) {
            files.push((label, "srt", srt(&self.lines, content)));
        }
        if options.summary && self.shown.summarized {
            // Others may get to read it without knowing where it comes from.
            let origin = t(
                "由 AI 根據自動轉錄產生，可能有錯。",
                "Written by AI from an automatic transcript. It may contain mistakes.",
            );
            let text = format!("{}\n\n---\n\n{origin}\n", self.summary.trim_end());
            files.push((t(" 總結", " summary"), "md", text));
        }
        Output { files }
    }
}

fn changed(app: &AppHandle) {
    let _ = app.emit("files", app.state::<State>().jobs.list());
}

/// Adds files to the list, except those that are in it.
pub fn add(app: &AppHandle, paths: Vec<PathBuf>) {
    {
        let state = app.state::<State>();
        let mut list = state.jobs.0.lock().unwrap();
        for path in paths {
            if path.is_dir() || list.jobs.iter().any(|job| job.path == path) {
                continue;
            }
            list.next += 1;
            let shown = Summary {
                id: list.next,
                name: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                stage: Stage::Added,
                progress: 0.0,
                problem: None,
                translated: false,
                summarized: false,
                saved: false,
            };
            list.jobs.push(Job {
                path,
                lines: Vec::new(),
                summary: String::new(),
                cancel: Arc::default(),
                model: None,
                shown,
            });
        }
    }
    changed(app);
}

/// Starts one file, or all that are waiting for it.
pub fn start(app: &AppHandle, id: Option<u64>) {
    let state = app.state::<State>();
    let idle = {
        let mut list = state.jobs.0.lock().unwrap();
        for job in &mut list.jobs {
            let stage = job.shown.stage;
            let wanted = match id {
                Some(id) => job.shown.id == id && !stage.running(),
                None => stage == Stage::Added,
            };
            if wanted {
                job.shown.stage = Stage::Queued;
                job.shown.problem = None;
                job.cancel = Arc::default();
            }
        }
        !std::mem::replace(&mut list.working, true)
    };
    changed(app);
    if idle {
        let app = app.clone();
        thread::spawn(move || work(&app));
    }
}

pub fn cancel(app: &AppHandle, id: u64) {
    if let Some(job) = app.state::<State>().jobs.0.lock().unwrap().find(id) {
        job.cancel.store(true, Ordering::Relaxed);
        if job.shown.stage == Stage::Queued {
            job.rest();
        }
    }
    changed(app);
}

pub fn remove(app: &AppHandle, id: u64) {
    app.state::<State>()
        .jobs
        .0
        .lock()
        .unwrap()
        .jobs
        .retain(|job| {
            if job.shown.id == id {
                job.cancel.store(true, Ordering::Relaxed);
            }
            job.shown.id != id
        });
    changed(app);
}

/// Takes over what the user has changed in a line, or in the summary.
pub fn edit(app: &AppHandle, id: u64, index: Option<usize>, original: bool, text: String) {
    if let Some(job) = app.state::<State>().jobs.0.lock().unwrap().find(id) {
        match index {
            None => job.summary = text,
            Some(index) => match job.lines.get_mut(index) {
                Some(line) if original => line.text = text,
                Some(line) => line.translation = text,
                None => {}
            },
        }
        job.shown.saved = false;
        job.review();
    }
    changed(app);
}

/// Asks for a folder and saves everything that is new there. Returns how many recordings that were.
/// Only on the main thread.
pub fn choose_and_save(app: &AppHandle) -> Result<usize> {
    let Some(first) = app.state::<State>().jobs.unsaved() else {
        return Ok(0);
    };
    let mtm = MainThreadMarker::new().expect("panels are only shown on the main thread");
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(false);
    panel.setCanChooseDirectories(true);
    panel.setCanCreateDirectories(true);
    panel.setPrompt(Some(&NSString::from_str(t("儲存到這裡", "Save Here"))));
    if let Some(folder) = first.parent() {
        let folder = NSString::from_str(&folder.to_string_lossy());
        panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&folder)));
    }
    if panel.runModal() != NSModalResponseOK {
        return Ok(0);
    }
    match panel.URL().and_then(|url| url.to_file_path()) {
        Some(folder) => save(app, &folder),
        None => Ok(0),
    }
}

/// Saves everything that is new, and returns how many recordings that were.
fn save(app: &AppHandle, folder: &Path) -> Result<usize> {
    let state = app.state::<State>();
    let options = state.settings().files;
    let mut count = 0;
    let result = (|| {
        for job in &mut state.jobs.0.lock().unwrap().jobs {
            if !job.savable() {
                continue;
            }
            let output = job.output(&options);
            ensure!(
                !output.files.is_empty(),
                t("請先選擇要輸出的項目", "Choose what to save first")
            );
            let name = job.path.file_stem().unwrap_or_default().to_string_lossy();
            crate::subtitles::save(&output, folder, &name)?;
            job.shown.saved = true;
            count += 1;
        }
        Ok(count)
    })();
    changed(app);
    result
}

/// Changes a job that is still in the list, and tells the settings window.
fn update(app: &AppHandle, id: u64, change: impl FnOnce(&mut Job)) {
    if let Some(job) = app.state::<State>().jobs.0.lock().unwrap().find(id) {
        change(job);
    }
    changed(app);
}

fn work(app: &AppHandle) {
    let state = app.state::<State>();
    loop {
        let (id, path, cancel, mut lines, summary) = {
            let mut list = state.jobs.0.lock().unwrap();
            let mut jobs = list.jobs.iter_mut();
            let Some(job) = jobs.find(|job| job.shown.stage == Stage::Queued) else {
                list.working = false;
                return;
            };
            job.shown.stage = Stage::Loading;
            job.shown.progress = 0.0;
            (
                job.shown.id,
                job.path.clone(),
                job.cancel.clone(),
                job.lines.clone(),
                job.summary.clone(),
            )
        };
        changed(app);
        if lines.is_empty() {
            match hear(app, id, &path, &cancel) {
                Ok(Some(heard)) => {
                    lines = heard;
                    update(app, id, |job| {
                        job.lines = lines.clone();
                        job.shown.saved = false;
                    });
                }
                Ok(None) => {
                    update(app, id, Job::rest);
                    continue;
                }
                Err(error) => {
                    update(app, id, |job| {
                        job.shown.stage = Stage::Failed;
                        job.shown.problem = Some(format!("{error:#}"));
                    });
                    continue;
                }
            }
        }
        // The transcript is there, whatever happens to the rest.
        let result = tauri::async_runtime::block_on(async {
            tokio::select! {
                result = enrich(app, id, &mut lines, &summary) => result,
                () = until_set(&cancel) => Ok(()),
            }
        });
        update(app, id, |job| {
            job.shown.problem = result.err().map(|error| format!("{error:#}"));
            job.review();
            job.rest();
        });
    }
}

async fn until_set(flag: &AtomicBool) {
    while !flag.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn hear(app: &AppHandle, id: u64, path: &Path, cancel: &AtomicBool) -> Result<Option<Vec<Line>>> {
    let state = app.state::<State>();
    let settings = state.settings();
    let options = settings.files.clone();
    // As if captions used the same engine.
    let settings = match options.engine {
        Some(engine) => Settings {
            engine,
            mlx_model: options.mlx_model,
            ..settings
        },
        None => settings,
    };
    let folder = model::folder(&settings, &state.data)?;
    ensure!(
        model::installed(settings.engine, &folder),
        t(
            "請先在「聲音」下載語音模型",
            "Download the speech model under Sound first"
        )
    );
    if settings.engine != EngineKind::Apple {
        update(app, id, |job| job.model = Some(folder.clone()));
    }
    let mut shown = (Stage::Loading, 0);
    transcribe(
        &Task {
            path,
            engine: settings.engine,
            model: &folder,
            voice_model: &state.data.join(model::VOICE_DETECTOR_FILE),
            locale: &options.locale,
            corrections: &state.corrections,
        },
        &mut Control {
            cancel,
            // Two of these at once would make captions fall behind.
            paused: &|| state.listening() || state.dictation.busy(),
            report: &mut |step| {
                let (stage, progress) = match step {
                    Step::Installing => (Stage::Installing, 0.0),
                    Step::Working(progress) => (Stage::Working, progress),
                    Step::Paused => (Stage::Paused, 0.0),
                };
                let now = (stage, (progress * 100.0) as u8);
                if now != shown {
                    shown = now;
                    update(app, id, |job| {
                        job.shown.stage = stage;
                        if stage == Stage::Working {
                            job.shown.progress = progress;
                        }
                    });
                }
            },
        },
    )
}

/// Adds the translation and the summary, if the user wants them and they are not there yet.
async fn enrich(app: &AppHandle, id: u64, lines: &mut [Line], summary: &str) -> Result<()> {
    let state = app.state::<State>();
    let settings = state.settings();
    let translate = settings.files.translated != Translated::None;
    let summarize = settings.files.summary && summary.trim().is_empty();
    if !translate && !summarize {
        return Ok(());
    }
    let endpoint = state.endpoint(&settings).ok_or_else(|| {
        anyhow!(t(
            "翻譯和總結需要 LLM，請先在「LLM」設定",
            "Translation and summary need an LLM. Set one up under LLM first."
        ))
    })?;
    let llm = Llm {
        client: Client::patient()?,
        endpoint,
    };
    let guide = settings.guide();
    let stage = |stage| {
        update(app, id, |job| {
            job.shown.stage = stage;
            job.shown.progress = 0.0;
        });
    };
    let mut result = Ok(());
    if translate {
        stage(Stage::Translating);
        result = digest::translate(&llm, &guide, lines, |progress, lines| {
            update(app, id, |job| {
                // Only what is new, as the user may be changing the rest.
                for (line, done) in job.lines.iter_mut().zip(lines) {
                    if line.translation.trim().is_empty() {
                        line.translation.clone_from(&done.translation);
                    }
                }
                job.shown.progress = progress;
                job.shown.saved = false;
            });
        })
        .await;
    }
    if summarize {
        stage(Stage::Summarizing);
        let text = transcript(lines);
        let written = digest::summarize(&llm, &guide, settings.language, &text, |progress| {
            update(app, id, |job| job.shown.progress = progress);
        })
        .await?;
        update(app, id, |job| {
            job.summary = written.trim().to_owned();
            job.shown.saved = false;
        });
    }
    result
}
