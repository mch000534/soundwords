use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, ensure};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::app::{self, Notice, State};
use crate::audio::Source;
use crate::engine::Event;
use crate::language::t;
use crate::llm::{Endpoint, Exchange, Guide};
use crate::recorder::{self, RecordOptions};
use crate::relay::Relay;
use crate::session::{self, Config, EngineKind};
use crate::settings::{Display, Settings};
use crate::{dictation, model};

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
    let settings = state.settings();
    let engine = settings.engine;
    let config = match config(&state, settings) {
        Ok(config) => config,
        Err(error) => return app::notify_error(app, &error),
    };
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut session = state.session.lock().unwrap();
        if session.is_some() {
            return;
        }
        *session = Some(stop.clone());
    }
    // The last conversation may have been about something else.
    state.history.clear();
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
        let mut heard = Heard {
            id: state.next_caption(),
            since: Instant::now(),
            relay: config.relay.clone(),
            microphone: config.source != Source::System,
        };
        let result = session::run(&config, &stop, &mut |event| show(&app, &mut heard, event));
        if let Err(error) = result {
            app::notify_error(&app, &error);
        }
        let mut session = state.session.lock().unwrap();
        if session
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &stop))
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
    let state = app.state::<State>();
    let deadline = Instant::now() + timeout;
    while state.listening() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
}

/// Exits only after the session has finished, so recordings and transcripts are complete.
pub fn quit(app: &AppHandle) {
    dictation::cancel(app);
    stop_and_wait(app, Duration::from_secs(4));
    app.exit(0);
}

pub fn stop(app: &AppHandle) {
    let session = app.state::<State>().session.lock().unwrap().take();
    if let Some(stop) = session {
        stop.store(true, Ordering::Relaxed);
        app::listening_changed(app);
    }
}

/// The caption that is being heard.
struct Heard {
    id: u64,
    /// When the one before it ended.
    since: Instant,
    relay: Relay,
    microphone: bool,
}

impl Heard {
    /// Whether it can have something that was dictated without AI mode, which must stay on this Mac.
    fn confidential(&self, state: &State) -> bool {
        self.relay.confidential() || self.microphone && state.dictation.overheard(self.since)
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
                "正在下載 Apple 的廣東話語音模型…",
                "Downloading Apple's Cantonese speech model…",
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
        Event::Final(text) => {
            let translator = translator(&state).filter(|_| !heard.confidential(&state));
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
            if let Some((endpoint, guide)) = translator {
                tauri::async_runtime::spawn(translate(app.clone(), id, endpoint, guide, text));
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

async fn translate(app: AppHandle, id: u64, endpoint: Endpoint, guide: Guide, source: String) {
    let state = app.state::<State>();
    // Fast speech and a slow model must not pile up requests, each of which costs money.
    let _turn = state.translating.acquire().await;
    let receiver = endpoint.receiver();
    let history = state
        .history
        .before(id, state.settings().history, &receiver);
    let result = state
        .llm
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
            let exchange = Exchange {
                source,
                translation,
            };
            state.history.add(id, receiver, exchange);
        }
        Err(error) => {
            let _ = app.emit(
                "translation",
                Translation {
                    id,
                    text: "",
                    finished: true,
                },
            );
            app::notify_error(&app, &error);
        }
    }
}
