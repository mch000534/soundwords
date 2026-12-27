//! The files the user wants transcribed: a list that is worked through one after another.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::app::State;
use crate::digest::{self, Llm};
use crate::files::choose_folder;
use crate::language::t;
use crate::llm::Client;
use crate::model;
use crate::session::EngineKind;
use crate::settings::Settings;
use crate::subtitles::{Content, Line, Output, Translated, signed, srt, transcript};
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

/// What the user agreed to when they started a file: what is sent to an LLM, and to which. The settings can
/// change while it waits or is being transcribed, but that is for the files after it. What they turn off is
/// taken out of it for good, see `Jobs::withdraw`.
#[derive(Debug, Clone, Default, PartialEq)]
struct Consent {
    translate: bool,
    summarize: bool,
    /// See `Endpoint::receiver`.
    receiver: String,
}

impl Consent {
    fn of(settings: &Settings) -> Self {
        Self {
            translate: settings.files.translated != Translated::None,
            summarize: settings.files.summary,
            receiver: settings.endpoint(None).receiver(),
        }
    }

    /// What is left of it now. It can be taken back at any time, but not be extended.
    fn left(&self, now: &Self) -> Self {
        let same = self.receiver == now.receiver;
        Self {
            translate: same && self.translate && now.translate,
            summarize: same && self.summarize && now.summarize,
            receiver: self.receiver.clone(),
        }
    }

    /// Takes out what is turned off now. Choosing another LLM withdraws nothing from this one, but `left` is
    /// empty for as long as that is chosen.
    fn withdraw(&mut self, now: &Self) {
        self.translate &= now.translate;
        self.summarize &= now.summarize;
    }

    /// Whether something was not done only because the user has chosen another LLM since.
    fn moved(&self, now: &Self) -> bool {
        self.receiver != now.receiver
            && (self.translate && now.translate || self.summarize && now.summarize)
    }
}

struct Job {
    path: PathBuf,
    consent: Consent,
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
    pub lines: Vec<Line>,
    pub summary: String,
}

impl Jobs {
    /// Call this with every change of the settings: turning something on again is for files started after that.
    pub fn withdraw(&self, settings: &Settings) {
        let now = Consent::of(settings);
        for job in &mut self.0.lock().unwrap().jobs {
            job.consent.withdraw(&now);
        }
    }

    /// Nothing for a file that was cancelled or is not in the list anymore.
    fn consent(&self, id: u64) -> Consent {
        let mut list = self.0.lock().unwrap();
        list.find(id)
            .filter(|job| !job.cancel.load(Ordering::Relaxed))
            .map(|job| job.consent.clone())
            .unwrap_or_default()
    }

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
            let text = signed(&self.summary);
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
                consent: Consent::default(),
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
        // While holding the lock, so that `withdraw` comes after it if they change right now.
        let consent = Consent::of(&state.settings());
        for job in &mut list.jobs {
            let stage = job.shown.stage;
            let wanted = match id {
                Some(id) => job.shown.id == id && !stage.running(),
                None => stage == Stage::Added,
            };
            if wanted {
                job.shown.stage = Stage::Queued;
                job.consent = consent.clone();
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
    match choose_folder(first.parent()) {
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
            "請先在「聲音與辨識」下載語音模型",
            "Download the speech model under Sound & Recognition first"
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
            paused: &|| state.listening() || state.dictation.busy() || state.prompter.busy(),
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

/// Whether a part of what the user agreed to still holds.
fn permits(app: &AppHandle, id: u64, part: fn(&Consent) -> bool) -> bool {
    let state = app.state::<State>();
    let consent = state.jobs.consent(id);
    // Not either once the key was removed.
    part(&consent.left(&Consent::of(&state.settings()))) && state.still_uses(&consent.receiver)
}

/// Does what is sent to the LLM for a part, with a client that asks `permits`. Returns `None` if the user took
/// that back in the meantime, which also ends a request that is under way.
async fn unless_withdrawn<T>(
    app: &AppHandle,
    id: u64,
    part: fn(&Consent) -> bool,
    work: impl Future<Output = Result<T>>,
) -> Result<Option<T>> {
    let withdrawn = async {
        while permits(app, id, part) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::select! {
        biased;
        () = withdrawn => Ok(None),
        // It can notice before `withdrawn` does.
        result = work => match result {
            Err(_) if !permits(app, id, part) => Ok(None),
            result => result.map(Some),
        },
    }
}

/// What may be sent now. Fails if the user has chosen another LLM, which they have not agreed to for this file.
fn allowed(consent: &Consent, settings: &Settings) -> Result<Consent> {
    let now = Consent::of(settings);
    ensure!(
        !consent.moved(&now),
        t(
            "開始之後更改了 AI 供應商或 model，所以沒有傳送這個檔案的文字。要用新的設定，請再開始一次",
            "The AI provider or model was changed after this file was started, so its text was not sent. To use the new one, start it again."
        )
    );
    Ok(consent.left(&now))
}

/// Adds the translation and the summary, if the user wants them and they are not there yet.
async fn enrich(app: &AppHandle, id: u64, lines: &mut [Line], summary: &str) -> Result<()> {
    let state = app.state::<State>();
    let settings = state.settings();
    let left = allowed(&state.jobs.consent(id), &settings)?;
    let translate = left.translate;
    let summarize = left.summarize && summary.trim().is_empty();
    if !translate && !summarize {
        return Ok(());
    }
    let endpoint = state.endpoint(&settings).ok_or_else(|| {
        anyhow!(t(
            "翻譯和總結需要 LLM，請先在「AI 模型」設定",
            "Translation and summary need an LLM. Set one up under AI Model first."
        ))
    })?;
    let client = Client::patient()?;
    let llm = |part| {
        let app = app.clone();
        Llm {
            client: client.only_while(move || permits(&app, id, part)),
            endpoint: endpoint.clone(),
        }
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
        let part = |left: &Consent| left.translate;
        let llm = llm(part);
        let work = digest::translate(&llm, &guide, lines, |progress, lines| {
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
        });
        result = unless_withdrawn(app, id, part, work).await.map(|_| ());
    }
    let left = allowed(&state.jobs.consent(id), &state.settings())?;
    if summarize && left.summarize {
        stage(Stage::Summarizing);
        let text = transcript(lines);
        let part = |left: &Consent| left.summarize;
        let llm = llm(part);
        let work = digest::summarize(&llm, &guide, settings.language, &text, |progress| {
            update(app, id, |job| job.shown.progress = progress);
        });
        let Some(written) = unless_withdrawn(app, id, part, work).await? else {
            return allowed(&state.jobs.consent(id), &state.settings()).and(result);
        };
        update(app, id, |job| {
            job.summary = written.trim().to_owned();
            job.shown.saved = false;
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_only_sent_as_agreed_when_it_was_started() {
        let consent = |translate, summarize, receiver: &str| Consent {
            translate,
            summarize,
            receiver: receiver.into(),
        };
        let local = consent(false, false, "a");
        let both = consent(true, true, "a");
        // Turned on for the next file.
        assert_eq!(local.left(&both), local);
        assert!(!local.moved(&consent(true, true, "b")));
        // Taken back, all or a part.
        assert_eq!(both.left(&local), local);
        assert_eq!(
            both.left(&consent(false, true, "a")),
            consent(false, true, "a")
        );
        assert!(!both.moved(&consent(false, false, "b")));
        // Another LLM.
        assert_eq!(both.left(&consent(true, true, "b")), local);
        assert!(both.moved(&consent(true, true, "b")) && !both.moved(&both));
    }

    #[test]
    fn turning_something_on_again_does_not_bring_back_consent() {
        let settings = |summary, model: &str| {
            let mut settings = Settings::default();
            settings.files.translated = Translated::Both;
            settings.files.summary = summary;
            let account = settings.accounts.entry(settings.provider).or_default();
            account.model = model.into();
            settings
        };
        let on = settings(true, "m");
        let jobs = Jobs::default();
        jobs.0.lock().unwrap().jobs.push(Job {
            path: "a.wav".into(),
            consent: Consent::of(&on),
            lines: Vec::new(),
            summary: String::new(),
            cancel: Arc::default(),
            model: None,
            shown: Summary {
                id: 1,
                name: "a".into(),
                stage: Stage::Queued,
                progress: 0.0,
                problem: None,
                translated: false,
                summarized: false,
                saved: false,
            },
        });
        // Looking at another LLM and coming back is not a withdrawal.
        jobs.withdraw(&settings(true, "other"));
        assert!(allowed(&jobs.consent(1), &settings(true, "other")).is_err());
        jobs.withdraw(&on);
        assert_eq!(allowed(&jobs.consent(1), &on).unwrap(), Consent::of(&on));

        jobs.withdraw(&settings(false, "m"));
        jobs.withdraw(&on);
        let left = allowed(&jobs.consent(1), &on).unwrap();
        assert!(left.translate && !left.summarize);
        assert_eq!(jobs.consent(2), Consent::default(), "removed");
        jobs.0.lock().unwrap().jobs[0]
            .cancel
            .store(true, Ordering::Relaxed);
        assert_eq!(jobs.consent(1), Consent::default(), "cancelled");
    }
}
