//! Voice input: types what the user says into whichever app they are in. Each time they pause,
//! what they have said so far is typed, while the recording goes on. In AI mode, an LLM works out
//! what they mean once they have said everything.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Error, Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};
use tauri::async_runtime::{self, JoinHandle};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::AbortHandle;

use crate::app::{self, Notice, State};
use crate::audio::{Capture, Source};
use crate::engine::{Engine, Event};
use crate::language::t;
use crate::llm::{self, Term};
use crate::session::{self, Config};
use crate::{apple, captions, shortcuts, tray, typing};

/// A shortcut held at least this long ends the recording when it is let go.
const HOLD: Duration = Duration::from_millis(500);
/// Recorded after the user ends it, as people let go during their last syllable.
const TAIL: Duration = Duration::from_millis(250);
/// Ends a recording that the user has forgotten about.
const SILENCE: Duration = Duration::from_secs(30);
/// How long the speech model may take to load, or to be downloaded by macOS.
const LOADING: Duration = Duration::from_secs(5 * 60);
/// How long to wait for the speech model once the user has finished.
const PREPARATION: Duration = Duration::from_secs(20);
/// How long the LLM may take.
const PATIENCE: Duration = Duration::from_secs(120);
const RECENT: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Types each phrase as recognized, without an LLM.
    Original,
    /// Types what the LLM makes of everything that was said, or has it change the selected text. Nothing can be typed earlier, as the
    /// user may still take it back or say how they want it written.
    Ai,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub enabled: bool,
    /// Whether to use `Mode::Ai`, once an LLM is set up.
    pub ai: bool,
    pub keep_recent: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: false,
            ai: true,
            keep_recent: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Listening,
    /// The recording is over, but not everything has been typed.
    Processing,
}

struct Active {
    id: u64,
    mode: Mode,
    phase: Phase,
    stop: Arc<AtomicBool>,
    /// When its shortcut went down, until it is let go.
    pressed: Option<Instant>,
    /// Phrases that have not been typed yet.
    said: VecDeque<String>,
    /// Whether text was selected at the start, for the LLM to change.
    selected: bool,
    /// The phrase being said.
    partial: String,
    /// A phrase is being pasted, which must not be interrupted.
    typing: bool,
    /// When the user last pressed a key or clicked, so that the cursor may have moved.
    touched: Option<Instant>,
    task: AbortHandle,
}

impl Active {
    fn text(&self) -> String {
        self.said
            .iter()
            .chain([&self.partial])
            .fold(String::new(), |all, one| join(&all, one))
    }

    fn watch(&mut self) {
        // From then on, the last key is the shortcut that ended the recording.
        if !self.stop.load(Ordering::Relaxed) {
            self.touched = Instant::now().checked_sub(typing::untouched());
        }
    }
}

/// What the user said between two pauses, and the app they were in.
struct Phrase {
    text: String,
    app: i32,
}

/// Something the user said, kept in memory only.
#[derive(Debug, Clone, Serialize)]
pub struct Recent {
    id: u64,
    mode: Mode,
    source: String,
    pub text: String,
}

#[derive(Default)]
pub struct Dictation {
    active: Mutex<Option<Active>>,
    recent: Mutex<VecDeque<Recent>>,
    next: AtomicU64,
    /// Set while the user dictates, so that the captions do not hear it.
    pub muted: Arc<AtomicBool>,
}

impl Dictation {
    pub fn busy(&self) -> bool {
        self.active.lock().unwrap().is_some()
    }

    pub fn recent(&self) -> Vec<Recent> {
        self.recent.lock().unwrap().iter().cloned().collect()
    }

    pub fn find(&self, id: u64) -> Option<Recent> {
        let recent = self.recent.lock().unwrap();
        recent.iter().find(|entry| entry.id == id).cloned()
    }

    /// Adds to the entry of the same dictation, if there is one.
    fn remember(&self, entry: Recent) {
        let mut recent = self.recent.lock().unwrap();
        if let Some(known) = recent.iter_mut().find(|known| known.id == entry.id) {
            known.source = join(&known.source, &entry.source);
            known.text = join(&known.text, &entry.text);
            return;
        }
        recent.push_front(entry);
        recent.truncate(RECENT);
    }

    /// Changes the dictation, unless the user has cancelled it.
    fn update<T>(&self, id: u64, change: impl FnOnce(&mut Active) -> T) -> Option<T> {
        let mut active = self.active.lock().unwrap();
        active.as_mut().filter(|active| active.id == id).map(change)
    }
}

#[derive(Clone, Serialize)]
struct Status {
    /// `None` once it is over.
    phase: Option<Phase>,
    mode: Mode,
    selected: bool,
    text: String,
}

/// Call this while holding the lock on `active`, so that the windows hear of changes in order.
fn show(app: &AppHandle, active: &Active) {
    let status = Status {
        phase: Some(active.phase),
        mode: active.mode,
        selected: active.selected,
        text: active.text(),
    };
    let _ = app.emit("dictation", status);
}

pub fn clear_recent(app: &AppHandle) {
    let state = app.state::<State>();
    state.dictation.recent.lock().unwrap().clear();
    let _ = app.emit("recent", ());
}

/// Starts, or ends the recording that is running.
/// `key` tells that a key was pressed, for which `release` will be called.
pub fn press(app: &AppHandle, key: bool) {
    let state = app.state::<State>();
    if let Some(active) = &*state.dictation.active.lock().unwrap() {
        active.stop.store(true, Ordering::Relaxed);
        return;
    }
    if let Err(error) = start(app, key) {
        app::notify_error(app, &error);
    }
}

/// Ends the recording if its shortcut was held down, rather than pressed briefly.
pub fn release(app: &AppHandle) {
    let state = app.state::<State>();
    if let Some(active) = &mut *state.dictation.active.lock().unwrap()
        && active
            .pressed
            .take()
            .is_some_and(|pressed| pressed.elapsed() >= HOLD)
    {
        active.stop.store(true, Ordering::Relaxed);
    }
}

/// Ends the dictation and drops what has not been typed yet.
pub fn cancel(app: &AppHandle) {
    let state = app.state::<State>();
    let Some(active) = end(app, |_| true) else {
        return;
    };
    active.stop.store(true, Ordering::Relaxed);
    // A phrase that is being pasted has to be finished, or the clipboard would not be restored.
    if !active.typing {
        active.task.abort();
    }
    state.dictation.muted.store(false, Ordering::Relaxed);
    app::notify(
        app,
        Notice::Info,
        t("已取消語音輸入", "Voice input cancelled"),
    );
}

fn start(app: &AppHandle, key: bool) -> Result<()> {
    let state = app.state::<State>();
    let settings = state.settings();
    ensure!(
        settings.dictation.enabled,
        t(
            "請先在設定開啟語音輸入",
            "Turn on voice input in Settings first"
        )
    );
    ensure!(typing::allowed(true), typing::not_allowed());
    ensure!(!typing::secret(), typing::password_field());
    let mode = if settings.dictation.ai && state.endpoint(&settings).is_some() {
        Mode::Ai
    } else {
        Mode::Original
    };
    let config = Config {
        source: Source::Microphone,
        record: Default::default(),
        muted: Arc::default(),
        ..captions::config(&state, settings)?
    };

    let id = state.dictation.next.fetch_add(1, Ordering::Relaxed);
    let stop = Arc::new(AtomicBool::new(false));
    let (phrases, queue) = unbounded_channel();
    let typist = async_runtime::spawn(type_phrases(app.clone(), id, mode, Queue::new(queue)));
    let active = Active {
        id,
        mode,
        phase: Phase::Listening,
        stop: stop.clone(),
        pressed: key.then(Instant::now),
        said: VecDeque::new(),
        selected: false,
        partial: String::new(),
        typing: false,
        touched: None,
        task: typist.inner().abort_handle(),
    };
    state.dictation.muted.store(true, Ordering::Relaxed);
    {
        let mut current = state.dictation.active.lock().unwrap();
        show(app, &active);
        *current = Some(active);
    }
    shortcuts::set_escape(app, true);
    tray::sync(app);
    let app = app.clone();
    thread::spawn(move || record(&app, id, &config, &stop, phrases, typist));
    Ok(())
}

fn record(
    app: &AppHandle,
    id: u64,
    config: &Config,
    stop: &AtomicBool,
    phrases: UnboundedSender<Phrase>,
    typist: JoinHandle<Typed>,
) {
    let state = app.state::<State>();
    let mut heard = false;
    let listened = listen(config, stop, &mut |speech| {
        state.dictation.update(id, |active| {
            active.watch();
            match speech {
                Speech::Partial(text) => active.partial = text,
                Speech::Phrase(text) => {
                    heard = true;
                    active.partial.clear();
                    active.said.push_back(text.clone());
                    let app = typing::current_app();
                    let _ = phrases.send(Phrase { text, app });
                }
            }
            show(app, active);
        });
    });
    drop(phrases);
    state.dictation.update(id, |active| {
        active.phase = Phase::Processing;
        active.partial.clear();
        state.dictation.muted.store(false, Ordering::Relaxed);
        if !active.said.is_empty() {
            show(app, active);
        }
    });
    let typed = async_runtime::block_on(typist);
    if end(app, |active| active.id == id).is_none() {
        return;
    }
    let typed = typed.unwrap_or_else(|error| Typed {
        failure: Some(error.into()),
        ..Typed::default()
    });
    if let Some(error) = typed.failure {
        app::notify_error(app, &error);
        return;
    }
    match listened {
        Err(error) => app::notify_error(app, &error),
        Ok(_) if typed.unprocessed.is_some() => {
            let error = typed.unprocessed.unwrap().context(t(
                "AI 處理失敗，已輸入原文",
                "The AI step failed, so the original was typed",
            ));
            app::notify_error(app, &error);
        }
        Ok(_) if !heard => {
            app::notify(app, Notice::Info, t("聽不到說話", "No speech was heard"));
        }
        Ok(End::Silence) => app::notify(
            app,
            Notice::Info,
            t(
                "一段時間沒有說話，已結束語音輸入",
                "Voice input ended, as nothing was said for a while",
            ),
        ),
        Ok(End::Asked) => {}
    }
}

/// What `listen` hears.
pub enum Speech {
    /// The phrase being said, as it grows; or why there is none yet.
    Partial(String),
    /// Something the user said before a pause.
    Phrase(String),
}

/// Why a recording ended.
#[derive(Debug, PartialEq)]
pub enum End {
    Asked,
    Silence,
}

/// Records from the microphone until `stop` is set or nobody has spoken for a while.
pub fn listen(
    config: &Config,
    stop: &AtomicBool,
    on_speech: &mut dyn FnMut(Speech),
) -> Result<End> {
    ensure!(
        config.source == Source::System || apple::request_microphone(),
        session::no_microphone()
    );
    // Loading a model takes seconds, in which the user is already speaking.
    let mut capture = Some(Capture::open(config.source, config.microphone.as_deref())?);
    let started = Instant::now();
    let mut engine = session::engine(config)?;
    let mut waiting = Vec::new();
    let mut ended: Option<Instant> = None;
    let mut end = End::Asked;
    let mut ear = Ear::default();
    loop {
        match &mut capture {
            Some(open) => waiting.extend(open.read()?),
            None => thread::sleep(Duration::from_millis(20)),
        }
        if ended.is_none() {
            let silent = ear.last.is_some_and(|last| last.elapsed() > SILENCE);
            if stop.load(Ordering::Relaxed) || started.elapsed() > LOADING && ear.last.is_none() {
                ended = Some(Instant::now());
            } else if silent {
                ended = Some(Instant::now());
                end = End::Silence;
            }
        }
        if ended.is_some_and(|ended| ended.elapsed() > TAIL) {
            capture = None;
        }
        ear.poll(&mut *engine, on_speech)?;
        if ear.last.is_some() {
            // In small portions, as the engine looks for pauses each time it is polled.
            for portion in std::mem::take(&mut waiting).chunks(1600) {
                engine.push(portion);
                ear.poll(&mut *engine, on_speech)?;
            }
            if capture.is_none() {
                break;
            }
        } else if ended.is_some_and(|ended| ended.elapsed() > PREPARATION) {
            bail!(t(
                "語音模型未準備好，請稍後再試",
                "The speech model is not ready yet. Please try again later."
            ));
        }
    }
    let mut result = Ok(end);
    engine.finish(&mut |event| {
        if let Err(error) = ear.add(event, on_speech) {
            result = Err(error);
        }
    });
    result
}

/// Follows what an engine hears.
#[derive(Default)]
struct Ear {
    /// When the engine last heard something, or became ready. `None` while it is loading.
    last: Option<Instant>,
}

impl Ear {
    fn poll(&mut self, engine: &mut dyn Engine, on_speech: &mut dyn FnMut(Speech)) -> Result<()> {
        let mut result = Ok(());
        engine.poll(&mut |event| {
            if let Err(error) = self.add(event, on_speech) {
                result = Err(error);
            }
        });
        result
    }

    fn add(&mut self, event: Event, on_speech: &mut dyn FnMut(Speech)) -> Result<()> {
        match event {
            Event::Listening => on_speech(Speech::Partial(String::new())),
            Event::Partial(text) => on_speech(Speech::Partial(text)),
            Event::Final(text) => on_speech(Speech::Phrase(text)),
            Event::Failed(reason) => bail!(reason),
            Event::Installing => {
                let reason = t(
                    "正在下載 Apple 的廣東話語音模型…",
                    "Downloading Apple's Cantonese speech model…",
                );
                on_speech(Speech::Partial(reason.into()));
                return Ok(());
            }
            Event::Inaudible => return Ok(()),
        }
        self.last = Some(Instant::now());
        Ok(())
    }
}

/// Puts two pieces of text together.
fn join(before: &str, after: &str) -> String {
    let (before, after) = (before.trim_end(), after.trim_start());
    format!("{before}{}{after}", link(before, after))
}

/// What belongs between two pieces of text. English words need a space. Chinese needs none, but the
/// engines leave out the punctuation at the end of a phrase.
fn link(before: &str, after: &str) -> &'static str {
    let (Some(last), Some(first)) = (before.chars().next_back(), after.chars().next()) else {
        return "";
    };
    if !first.is_alphanumeric() {
        ""
    } else if first.is_ascii() && (last.is_ascii_alphanumeric() || ".,!?;:".contains(last)) {
        " "
    } else if last.is_alphanumeric() {
        "，"
    } else {
        ""
    }
}

/// Phrases on their way to be typed.
struct Queue {
    phrases: UnboundedReceiver<Phrase>,
    /// Taken from `phrases` already.
    first: Option<Phrase>,
}

impl Queue {
    fn new(phrases: UnboundedReceiver<Phrase>) -> Self {
        Self {
            phrases,
            first: None,
        }
    }

    /// Waits for the next phrase. Returns false if there will be none.
    async fn wait(&mut self) -> bool {
        if self.first.is_none() {
            self.first = self.phrases.recv().await;
        }
        self.first.is_some()
    }

    /// Takes the phrases that have come in for the same app or, if `whole`, all until the recording
    /// ends. Returns how many there are, their text and the app.
    async fn take(&mut self, whole: bool) -> (usize, String, i32) {
        let (mut count, mut text, mut app) = (0, String::new(), 0);
        while let Some(phrase) = match self.first.take() {
            Some(phrase) => Some(phrase),
            None if whole => self.phrases.recv().await,
            None => self.phrases.try_recv().ok(),
        } {
            if count > 0 && phrase.app != app && !whole {
                self.first = Some(phrase);
                break;
            }
            count += 1;
            text = join(&text, &phrase.text);
            app = phrase.app;
        }
        (count, text, app)
    }
}

/// How the typing went.
#[derive(Default)]
struct Typed {
    /// Why something could not be typed.
    failure: Option<Error>,
    /// Why something was typed as it was said, without the LLM.
    unprocessed: Option<Error>,
}

/// Types each phrase as it comes in. Those said while an earlier one is processed go together.
async fn type_phrases(app: AppHandle, id: u64, mode: Mode, mut queue: Queue) -> Typed {
    let state = app.state::<State>();
    let dictation = &state.dictation;
    let mut typed = Typed::default();
    let mut before = String::new();
    let mut place = 0;
    let mut finished = Instant::now();
    if mode == Mode::Ai {
        let selected = async_runtime::spawn_blocking(|| {
            typing::selection(typing::current_app(), false).is_some()
        });
        let selected = selected.await.unwrap_or_default();
        dictation.update(id, |active| {
            active.selected = selected;
            show(&app, active);
        });
    }
    while queue.wait().await {
        // Pasting does not work while the user holds down other keys.
        let held = dictation.update(id, |active| active.pressed.is_some());
        let (count, source, target) = queue.take(mode == Mode::Ai || held == Some(true)).await;
        let touched = dictation.update(id, |active| {
            active.watch();
            active.touched
        });
        if target != place || touched.flatten() > Some(finished) {
            before.clear();
            place = target;
        }
        let selection = match mode {
            Mode::Original => None,
            Mode::Ai => async_runtime::spawn_blocking(move || typing::selection(target, true))
                .await
                .unwrap_or_default(),
        };
        let read = Instant::now();
        let rewritten = match mode {
            Mode::Original => Ok(source.clone()),
            Mode::Ai => rewrite(&app, &source, selection.as_deref()).await,
        };
        let (text, blocked) = match rewritten {
            // The user may have selected something else, which must not be replaced.
            Ok(text) if selection.is_some() && typing::untouched() < read.elapsed() => {
                let error = anyhow!(t(
                    "處理期間你按過鍵或滑鼠，為免蓋掉其他內容，結果未有輸入，可在設定的「最近輸入」複製",
                    "You pressed a key or clicked meanwhile, so the result was not typed, as it could have replaced something else. Copy it from Recent in Settings."
                ));
                (text, Some(error))
            }
            Ok(text) => (text, None),
            // What was said is an instruction, and must not replace the text it is about.
            Err(error) if selection.is_some() => {
                let error = error.context(t(
                    "AI 處理失敗，選取的文字沒有改變",
                    "The AI step failed, so the selected text was left as it was",
                ));
                (source.clone(), Some(error))
            }
            Err(error) => {
                typed.unprocessed = Some(error);
                (source.clone(), None)
            }
        };
        if dictation
            .update(id, |active| active.typing = true)
            .is_none()
        {
            return typed;
        }
        let failure = match blocked {
            Some(error) => Some(error),
            None => {
                let text = format!("{}{text}", link(&before, &text));
                async_runtime::spawn_blocking(move || typing::insert(&text, target))
                    .await
                    .map_err(Error::from)
                    .flatten()
                    .err()
            }
        };
        // What could not be typed must not be lost, whatever the setting.
        let remember = |source, text| {
            dictation.remember(Recent {
                id,
                mode,
                source,
                text,
            });
            let _ = app.emit("recent", ());
        };
        if state.settings().dictation.keep_recent || failure.is_some() {
            remember(source, text.clone());
        }
        let going = dictation.update(id, |active| {
            active.typing = false;
            active.said.drain(..count);
            if failure.is_some() {
                active.stop.store(true, Ordering::Relaxed);
            }
            show(&app, active);
        });
        if failure.is_some() {
            typed.failure = failure;
            // The next phrases would fail as well.
            if going.is_some() && queue.wait().await {
                let (_, rest, _) = queue.take(true).await;
                remember(rest.clone(), rest);
            }
            return typed;
        }
        if going.is_none() {
            return typed;
        }
        before = join(&before, &text);
        finished = Instant::now();
    }
    typed
}

/// Has the LLM write what the user wants, to go in place of the selection if there is one.
async fn rewrite(app: &AppHandle, source: &str, selection: Option<&str>) -> Result<String> {
    let state = app.state::<State>();
    let settings = state.settings();
    let system = instructions(&settings.guide().glossary, selection.is_some());
    let endpoint = state.endpoint(&settings).context(t(
        "未設定 LLM，請在設定的「翻譯」填寫",
        "No LLM is set up. Add one under Translation in Settings.",
    ))?;
    let message = match selection {
        Some(selection) => format!(
            "<selected_text>\n{selection}\n</selected_text>\n\n<speech>\n{source}\n</speech>"
        ),
        None => source.to_owned(),
    };
    let reply = state.llm.rewrite(&endpoint, &system, &message, |_| {});
    let text = tokio::time::timeout(PATIENCE, reply).await.map_err(|_| {
        anyhow!(t(
            "LLM 伺服器太久沒有回應",
            "The LLM server took too long to respond"
        ))
    })??;
    Ok(match selection {
        Some(selection) => framed(&text, selection),
        None => text,
    })
}

/// Puts back the spaces and line breaks around a selection, which the LLM's reply comes without.
fn framed(text: &str, selection: &str) -> String {
    let start = &selection[..selection.len() - selection.trim_start().len()];
    let end = &selection[selection.trim_end().len()..];
    format!("{start}{}{end}", text.trim())
}

/// The system prompt for AI mode.
fn instructions(glossary: &[Term], selected: bool) -> String {
    let mut system = include_str!("dictation.md").trim_end().to_owned();
    if selected {
        system.push_str("\n\n");
        system.push_str(include_str!("selection.md").trim_end());
    }
    if !glossary.is_empty() {
        system.push_str(
            "\n\nThe user's dictionary, one `source → translation` per line. It shows how names and terms \
             that may have been misheard are spelled. Use the translation only where the text is in its \
             language. Never mention terms that were not said.\n",
        );
        system.push_str(&llm::dictionary(glossary));
    }
    system
}

/// Takes the dictation out if it is the right one, which ends it.
fn end(app: &AppHandle, right: impl FnOnce(&Active) -> bool) -> Option<Active> {
    let state = app.state::<State>();
    let ended = {
        let mut active = state.dictation.active.lock().unwrap();
        let ended = active.take_if(|active| right(active))?;
        let status = Status {
            phase: None,
            mode: ended.mode,
            selected: false,
            text: String::new(),
        };
        let _ = app.emit("dictation", status);
        ended
    };
    shortcuts::set_escape(app, false);
    tray::sync(app);
    Some(ended)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrases_are_joined_as_each_language_needs() {
        for (before, after, joined) in [
            ("", "你好", "你好"),
            ("你好", "", "你好"),
            ("你好，", "我係阿Ken", "你好，我係阿Ken"),
            ("你好", "我係阿Ken", "你好，我係阿Ken"),
            ("send the email", "to Ken", "send the email to Ken"),
            ("Done.", "Next one", "Done. Next one"),
            ("開個 app", "然後", "開個 app，然後"),
        ] {
            assert_eq!(join(before, after), joined);
        }
    }

    #[test]
    fn each_pause_ends_a_phrase() {
        let mut ear = Ear::default();
        let mut shown = Vec::new();
        let mut add = |event| {
            let result = ear.add(event, &mut |speech| {
                shown.push(match speech {
                    Speech::Partial(text) => format!("{text}…"),
                    Speech::Phrase(text) => text,
                })
            });
            (result.is_ok(), ear.last.is_some())
        };
        assert_eq!(add(Event::Installing), (true, false), "not ready yet");
        for event in [
            Event::Listening,
            Event::Partial("今日".into()),
            Event::Final("今日好熱。".into()),
            Event::Partial("不如".into()),
        ] {
            assert_eq!(add(event), (true, true));
        }
        assert!(!add(Event::Failed("x".into())).0);
        assert_eq!(shown[1..], ["…", "今日…", "今日好熱。", "不如…"]);
    }

    #[tokio::test]
    async fn waiting_phrases_go_together_within_an_app() {
        let (sender, receiver) = unbounded_channel();
        let mut queue = Queue::new(receiver);
        let say = |text: &str, app| {
            let text = text.into();
            sender.send(Phrase { text, app }).ok().unwrap();
        };
        say("一", 1);
        say("二", 1);
        say("三", 2);
        assert!(queue.wait().await);
        assert_eq!(queue.take(false).await, (2, "一，二".into(), 1));
        assert!(queue.wait().await);
        assert_eq!(queue.take(false).await, (1, "三".into(), 2));
        say("四", 1);
        say("五", 2);
        drop(sender);
        assert!(queue.wait().await);
        assert_eq!(queue.take(true).await, (2, "四，五".into(), 2));
        assert!(!queue.wait().await);
    }

    #[test]
    fn the_llm_gets_the_dictionary() {
        assert!(!instructions(&[], false).contains("dictionary, one"));
        let term = Term {
            source: "港鐵".into(),
            translation: "MTR".into(),
        };
        assert!(instructions(&[term], true).ends_with("\n\n港鐵 → MTR"));
    }

    #[test]
    fn a_changed_selection_keeps_the_space_around_it() {
        assert_eq!(framed("Hello", "  你好\n\n"), "  Hello\n\n");
        assert_eq!(framed("Hello\n", "你好"), "Hello");
    }

    #[test]
    fn phrases_of_a_dictation_share_an_entry() {
        let dictation = Dictation::default();
        for (id, text) in [(1, "今日"), (2, "Hello"), (1, "好熱"), (2, "Ken")] {
            dictation.remember(Recent {
                id,
                mode: Mode::Original,
                source: text.into(),
                text: text.into(),
            });
        }
        let texts: Vec<_> = dictation.recent().into_iter().map(|it| it.text).collect();
        assert_eq!(texts, ["Hello Ken", "今日，好熱"]);
    }

    #[test]
    fn only_the_latest_are_kept() {
        let dictation = Dictation::default();
        for id in 0..RECENT as u64 + 5 {
            dictation.remember(Recent {
                id,
                mode: Mode::Original,
                source: String::new(),
                text: id.to_string(),
            });
        }
        assert_eq!(dictation.recent().len(), RECENT);
        assert_eq!(dictation.recent()[0].text, (RECENT + 4).to_string());
        assert!(dictation.find(0).is_none());
    }
}
