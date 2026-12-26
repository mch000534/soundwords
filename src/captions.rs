use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, ensure};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::app::{self, Notice, State};
use crate::audio::Source;
use crate::engine::{Event, SAMPLE_RATE};
use crate::history::Era;
use crate::language::t;
use crate::llm::{Endpoint, Exchange, Guide};
use crate::model;
use crate::prompter;
use crate::recorder::{self, RecordOptions};
use crate::records;
use crate::relay::Relay;
use crate::session::{self, Config, EngineKind};
use crate::settings::{Display, Settings};

/// A session that has not been told to stop.
pub struct Session {
    stop: Arc<AtomicBool>,
    /// What `State::sharing` was when it was told to.
    stopped: Arc<OnceLock<u64>>,
}

#[derive(Clone, Serialize)]
struct Caption<'a> {
    id: u64,
    text: &'a str,
    finished: bool,
    translating: bool,
}

#[derive(Clone, Serialize)]
struct Translation<'a> {
    id: u64,
    text: &'a str,
    finished: bool,
}

/// How to listen, according to the settings. Fails if the speech model has not been downloaded.
pub fn config(state: &State, settings: Settings) -> Result<Config> {
    let model = model::folder(&settings, &state.data)?;
    ensure!(
        model::installed(settings.engine, &model),
        t(
            "請先在設定下載語音模型",
            "Download the speech model in Settings first"
        )
    );
    Ok(Config {
        engine: settings.engine,
        source: settings.source,
        microphone: settings.microphone,
        model,
        voice_model: state.data.join(model::VOICE_DETECTOR_FILE),
        locale: settings.locale,
        record: RecordOptions {
            audio: settings.save_audio,
            text: settings.save_text,
        },
        recordings_dir: recorder::directory(&state.data, settings.recordings_dir.as_deref()),
        corrections: state.corrections.clone(),
        sensitivity: state.sensitivity.clone(),
        relay: Relay::default(),
    })
}

pub fn start(app: &AppHandle) {
    let state = app.state::<State>();
    if state.prompter.busy() {
        return app::notify_error(app, &anyhow!(prompter::already_listening()));
    }
    let settings = state.settings();
    let engine = settings.engine;
    let config = match config(&state, settings) {
        Ok(config) => config,
        Err(error) => return app::notify_error(app, &error),
    };
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = Arc::new(OnceLock::new());
    let conversation = {
        let mut session = state.session.lock().unwrap();
        if session.is_some() {
            return;
        }
        *session = Some(Session {
            stop: stop.clone(),
            stopped: stopped.clone(),
        });
        // The last conversation may have been about something else.
        state.history.begin()
    };
    let unfinished = state.unfinished.add();
    state.fell_behind.store(false, Ordering::Relaxed);
    *state.record.lock().unwrap() = config.record;
    *state.relay.lock().unwrap() = config.relay.clone();
    app::listening_changed(app);
    if engine != EngineKind::Apple {
        app::notify(
            app,
            Notice::Busy,
            t("正在載入 Qwen3-ASR…", "Loading Qwen3-ASR…"),
        );
    }

    let app = app.clone();
    thread::spawn(move || {
        let state = app.state::<State>();
        let record = state.records.begin();
        let mut heard = Heard {
            record,
            conversation,
            stopped,
            span: (0, 0),
            unrecorded: false,
            id: state.next_caption(),
            since: Instant::now(),
            relay: config.relay.clone(),
            microphone: config.source != Source::System,
        };
        let result = session::run(&config, &stop, &mut |event| show(&app, &mut heard, event));
        if let Err(error) = result {
            app::notify_error(&app, &error);
        }
        state.records.end(record);
        records::changed(&app);
        // Before anything that needs the main thread, which may be waiting for this.
        drop(unfinished);
        let mut session = state.session.lock().unwrap();
        if session
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(&current.stop, &stop))
        {
            *session = None;
            drop(session);
            app::listening_changed(&app);
        }
    });
}

/// Stops the microphone and waits for the last caption and the recording files to be written.
pub fn stop_and_wait(app: &AppHandle, timeout: Duration) {
    stop(app);
    app.state::<State>().unfinished.wait(timeout);
}

pub fn stop(app: &AppHandle) {
    stop_as_of(app, app.state::<State>().sharing());
}

/// `sharing` is what `State::sharing` was before any change of the settings that this is for.
pub fn stop_as_of(app: &AppHandle, sharing: u64) {
    let session = app.state::<State>().session.lock().unwrap().take();
    if let Some(session) = session {
        let _ = session.stopped.set(sharing);
        session.stop.store(true, Ordering::Relaxed);
        app::listening_changed(app);
    }
}

/// The caption that is being heard.
struct Heard {
    /// Where to keep it, if the user wants that.
    record: u64,
    /// From `History::begin`. Another session can have begun by the time of the last caption.
    conversation: u64,
    /// See `Session::stopped`.
    stopped: Arc<OnceLock<u64>>,
    /// See `Event::Span`.
    span: (usize, usize),
    /// Whether keeping it has failed.
    unrecorded: bool,
    id: u64,
    /// When the one before it ended.
    since: Instant,
    relay: Relay,
    microphone: bool,
}

impl Heard {
    /// Where to translate what has just been heard and how, if it may be sent, and what `State::sharing` has to
    /// stay for that. The last caption can arrive after the user has stopped, and turned translation on for the
    /// next session.
    fn translator(&self, state: &State) -> Option<(Endpoint, Guide, u64)> {
        // First, so that a change from here on counts as one.
        let sharing = state.sharing();
        if self.stopped.get().is_some_and(|then| *then != sharing) || self.confidential(state) {
            return None;
        }
        let (endpoint, guide) = translator(state)?;
        Some((endpoint, guide, sharing))
    }

    /// Whether it can have something that was dictated without AI mode, which must stay on this Mac.
    fn confidential(&self, state: &State) -> bool {
        self.relay.confidential() || self.microphone && state.dictation.overheard(self.since)
    }

    /// Whether it can have something that was dictated, which is not part of the conversation.
    fn dictated(&self, state: &State) -> bool {
        self.relay.dictated() || self.microphone && state.dictation.dictated(self.since)
    }
}

fn show(app: &AppHandle, heard: &mut Heard, event: Event) {
    let state = app.state::<State>();
    let id = heard.id;
    match event {
        Event::Installing => app::notify(
            app,
            Notice::Busy,
            t(
                "正在下載 Apple 的語音模型…",
                "Downloading Apple's speech model…",
            ),
        ),
        Event::Listening => {
            if state.settings().display != Display::Source && translator(&state).is_none() {
                app::notify(
                    app,
                    Notice::Info,
                    t(
                        "正在聽…（未設定翻譯用的 LLM，只顯示原文）",
                        "Listening… (no translation LLM set up, showing the original only)",
                    ),
                );
            } else {
                app::notify(app, Notice::Info, t("正在聽…", "Listening…"));
            }
        }
        Event::Inaudible => app::notify_error(
            app,
            &anyhow!(t(
                "如果電腦正在播放聲音，請到「系統設定 › 私隱與保安 › 螢幕與系統錄音」允許有聲有字，然後重新開始收音",
                "If your Mac is playing sound, allow this app in System Settings › Privacy & Security › Screen & System Audio Recording, then start listening again"
            ))
            .context(t("未收到電腦播放的聲音", "No audio from this computer yet")),
        ),
        Event::Partial(text) => {
            let _ = app.emit(
                "caption",
                Caption {
                    id,
                    text: &text,
                    finished: false,
                    translating: false,
                },
            );
        }
        Event::Span(start, end) => heard.span = (start, end),
        Event::Final(text) => {
            // Before the settings, so that a change in between counts as one.
            let era = state.history.era(heard.conversation);
            let translator = heard.translator(&state);
            let translating = translator.is_some();
            let _ = app.emit(
                "caption",
                Caption {
                    id,
                    text: &text,
                    finished: true,
                    translating,
                },
            );
            let keep = state.settings().records.keep && !heard.dictated(&state);
            let record = keep.then_some(heard.record);
            if let Some(record) = record {
                let seconds = |samples: usize| samples as f64 / f64::from(SAMPLE_RATE);
                let span = (seconds(heard.span.0), seconds(heard.span.1));
                let added = state.records.add(record, id, span, &text);
                records::report(app, &mut heard.unrecorded, added);
                records::changed(app);
            }
            if let Some((endpoint, guide, sharing)) = translator {
                let caption = (id, record, era);
                let to = (endpoint, sharing);
                tauri::async_runtime::spawn(translate(app.clone(), caption, to, guide, text));
            }
            heard.id = state.next_caption();
            heard.since = Instant::now();
        }
        Event::Failed(reason) => app::notify(app, Notice::Error, &reason),
    }
}

/// Where to translate and how, or `None` if the user only wants, or can only get, the original.
fn translator(state: &State) -> Option<(Endpoint, Guide)> {
    let settings = state.settings();
    if settings.display == Display::Source {
        return None;
    }
    Some((state.endpoint(&settings)?, settings.guide()))
}

/// Whether a caption had to wait for its translation until `latest` others were finished after it. Those are
/// what the user wants to read by now. `current` is the one being heard.
fn outdated(id: u64, current: u64, latest: usize) -> bool {
    current.saturating_sub(id) > latest as u64
}

/// Also keeps the translation if the caption is in a record. `era` is that of the history when it was heard.
/// `sharing` is from `Heard::translator`.
async fn translate(
    app: AppHandle,
    (id, record, era): (u64, Option<u64>, Era),
    (endpoint, sharing): (Endpoint, u64),
    guide: Guide,
    source: String,
) {
    let state = app.state::<State>();
    // Fast speech and a slow model must not pile up requests, each of which costs money.
    let _turn = state.translating.acquire().await;
    let give_up = || {
        let _ = app.emit(
            "translation",
            Translation {
                id,
                text: "",
                finished: true,
            },
        );
    };
    let llm = {
        let app = app.clone();
        state
            .llm
            .only_while(move || app.state::<State>().sharing() == sharing)
    };
    if !llm.is_allowed() {
        return give_up();
    }
    if outdated(id, state.current_caption(), state.settings().backlog.max(1)) {
        give_up();
        if !state.fell_behind.swap(true, Ordering::Relaxed) {
            app::notify(
                &app,
                Notice::Info,
                t(
                    "LLM 太慢，部分字幕只顯示原文",
                    "The LLM is too slow, so some captions only show the original",
                ),
            );
        }
        return;
    }
    let receiver = endpoint.receiver();
    let history = if state.history.is_current(era) {
        state
            .history
            .before(id, state.settings().history, &receiver)
    } else {
        Vec::new()
    };
    let result = llm
        .translate(&endpoint, &guide, &history, &source, |text| {
            let _ = app.emit(
                "translation",
                Translation {
                    id,
                    text,
                    finished: false,
                },
            );
        })
        .await;
    match result {
        Ok(translation) => {
            let _ = app.emit(
                "translation",
                Translation {
                    id,
                    text: &translation,
                    finished: true,
                },
            );
            if let Some(record) = record {
                // If that fails, keeping the captions does as well, which is reported.
                let _ = state.records.translated(record, id, &translation);
                records::changed(&app);
            }
            let exchange = Exchange {
                source,
                translation,
            };
            state.history.add(era, id, receiver, exchange);
        }
        Err(error) => {
            give_up();
            // What the user has turned off is not a failure.
            if llm.is_allowed() {
                app::notify_error(&app, &error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::Provider;

    #[test]
    fn the_last_caption_only_goes_where_its_own_session_did() {
        let settings = |display, model: &str| {
            let mut settings = Settings {
                display,
                provider: Provider::Custom,
                ..Settings::default()
            };
            let account = settings.accounts.entry(Provider::Custom).or_default();
            account.url = "http://127.0.0.1:9/v1".into();
            account.model = model.into();
            settings
        };
        // Before and after the session was told to stop, and whether its last caption may be sent.
        for (before, after, sent) in [
            ((Display::Source, "m"), (Display::Source, "m"), false),
            ((Display::Source, "m"), (Display::Both, "m"), false),
            ((Display::Both, "m"), (Display::Both, "other"), false),
            ((Display::Both, "m"), (Display::Source, "m"), false),
            ((Display::Both, "m"), (Display::Translation, "m"), true),
        ] {
            let state = State::for_test("sharing", settings(before.0, before.1));
            let heard = Heard {
                record: 0,
                conversation: 0,
                stopped: Arc::default(),
                span: (0, 0),
                unrecorded: false,
                id: 1,
                since: Instant::now(),
                relay: Relay::default(),
                microphone: true,
            };
            let running = heard.translator(&state).is_some();
            assert_eq!(running, before.0 != Display::Source);
            heard.stopped.set(state.sharing()).unwrap();
            let _ = state.update(|now| *now = settings(after.0, after.1));
            let late = heard.translator(&state);
            assert_eq!(late.is_some(), sent, "{before:?} {after:?}");
            if let Some((.., sharing)) = late {
                // Turned off and on again while it waits for its turn.
                let _ = state.update(|now| now.display = Display::Source);
                let _ = state.update(|now| now.display = Display::Both);
                assert_ne!(state.sharing(), sharing);
                assert!(heard.translator(&state).is_none());
            }
        }
    }

    #[test]
    fn only_the_latest_captions_are_worth_the_wait() {
        // Caption 9 is being heard, so 8, 7 and 6 are the latest that are finished.
        let kept: Vec<u64> = (1..9).filter(|id| !outdated(*id, 9, 3)).collect();
        assert_eq!(kept, [6, 7, 8]);
        assert!(!outdated(8, 9, 1) && outdated(7, 9, 1));
        // A caption may only get its turn after a new session has begun, or be the first one.
        assert!(!outdated(1, 1, 1));
    }
}
