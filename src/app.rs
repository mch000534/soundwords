use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use serde::Serialize;
use tauri::{
    ActivationPolicy, AppHandle, DragDropEvent, Emitter, Manager, RunEvent, WebviewUrl,
    WebviewWindowBuilder, WindowEvent,
};
use tokio::sync::Semaphore;

use crate::corrections::Corrections;
use crate::dictation::Dictation;
use crate::history::History;
use crate::jobs::{self, Jobs};
use crate::language::t;
use crate::llm::{Client, Endpoint, Provider};
use crate::prompter::{self, Prompter};
use crate::recorder::RecordOptions;
use crate::records::{self, Records};
use crate::relay::Relay;
use crate::sensitivity::Sensitivity;
use crate::session::{EngineKind, Unfinished};
use crate::settings::{self, Settings};
use crate::{
    captions, commands, dictation, language, login, model, overlay, quit, shortcuts, tray, typing,
    updates,
};

/// Translations in progress at the same time; later captions wait their turn.
const TRANSLATIONS: usize = 3;

pub struct State {
    pub data: PathBuf,
    pub llm: Client,
    /// Stop flag of the running session.
    pub session: Mutex<Option<captions::Session>>,
    /// Sessions that have not finished yet, which includes one that was told to stop.
    pub unfinished: Unfinished,
    pub history: History,
    /// Cancel flag of the running model download.
    pub download: Mutex<Option<Arc<AtomicBool>>>,
    /// What the running session saves to disk.
    pub record: Mutex<RecordOptions>,
    /// Limits how many captions are translated at once.
    pub translating: Semaphore,
    /// Whether the user has been told that the LLM cannot keep up with the running session.
    pub fell_behind: AtomicBool,
    pub dictation: Dictation,
    pub update: Mutex<updates::Found>,
    pub jobs: Jobs,
    pub records: Records,
    pub prompter: Prompter,
    pub corrections: Corrections,
    pub sensitivity: Sensitivity,
    /// Where to join the captions that were started last.
    pub relay: Mutex<Relay>,
    settings: Mutex<Settings>,
    /// By `Settings::key_name`.
    keys: Mutex<HashMap<String, Option<String>>>,
    /// See `sharing`.
    sharing: AtomicU64,
    next_caption: AtomicU64,
    preview: AtomicBool,
    unlocked: AtomicBool,
}

impl State {
    fn new(data: PathBuf) -> Result<Self> {
        let path = data.join("settings.json");
        let mut settings = Settings::load(&path);
        settings.file_keys_by_address(&path);
        language::set(settings.language);
        let corrections = Corrections::default();
        corrections.set(&settings.guide().glossary);
        let sensitivity = Sensitivity::default();
        sensitivity.set(settings.sensitivity, settings.isolate_voice);
        Ok(Self {
            corrections,
            sensitivity,
            relay: Mutex::default(),
            settings: Mutex::new(settings),
            records: Records::new(data.join("records")),
            data,
            llm: Client::new()?,
            session: Mutex::default(),
            unfinished: Unfinished::default(),
            history: History::default(),
            record: Mutex::default(),
            translating: Semaphore::new(TRANSLATIONS),
            fell_behind: AtomicBool::default(),
            download: Mutex::default(),
            dictation: Dictation::default(),
            update: Mutex::default(),
            jobs: Jobs::default(),
            prompter: Prompter::default(),
            keys: Mutex::default(),
            sharing: AtomicU64::default(),
            next_caption: AtomicU64::new(1),
            preview: AtomicBool::new(false),
            unlocked: AtomicBool::new(false),
        })
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    /// Changes and saves the settings. They apply from now on even if this fails.
    pub fn update(&self, change: impl FnOnce(&mut Settings)) -> Result<()> {
        let mut settings = self.settings.lock().unwrap();
        let before = settings.clone();
        change(&mut settings);
        // Even if they cannot be saved, as they apply from now on.
        if before.captions_go_to() != settings.captions_go_to() {
            self.sharing.fetch_add(1, Ordering::SeqCst);
        }
        language::set(settings.language);
        settings.save(&self.data.join("settings.json"))
    }

    /// The key of a provider, for the address that is in these settings.
    pub fn key(&self, settings: &Settings, provider: Provider) -> Option<String> {
        let name = settings.key_name(provider);
        let mut keys = self.keys.lock().unwrap();
        keys.entry(name)
            .or_insert_with_key(|name| settings::load_key(name))
            .clone()
    }

    /// The LLM to use, or `None` if the user has not finished setting one up.
    pub fn endpoint(&self, settings: &Settings) -> Option<Endpoint> {
        let endpoint = settings.endpoint(self.key(settings, settings.provider));
        let ready = !endpoint.model.is_empty()
            && !endpoint.url.is_empty()
            && (endpoint.key.is_some() || settings.provider.self_hosted());
        ready.then_some(endpoint)
    }

    /// Whether this is still the LLM that is set up, so that what the user agreed to send there may go on.
    pub fn still_uses(&self, receiver: &str) -> bool {
        self.endpoint(&self.settings())
            .is_some_and(|endpoint| endpoint.receiver() == receiver)
    }

    pub fn set_key(&self, provider: Provider, key: Option<String>) -> Result<()> {
        let name = self.settings().key_name(provider);
        match &key {
            Some(key) => settings::store_key(&name, key)?,
            None => settings::delete_key(&name)?,
        }
        self.keys.lock().unwrap().insert(name, key);
        Ok(())
    }

    /// Counts up each time the user changes which LLM gets the captions, or whether any does. A caption is only
    /// sent while this is what it was when it was finished.
    pub fn sharing(&self) -> u64 {
        self.sharing.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub fn for_test(name: &str, settings: Settings) -> Self {
        let data = std::env::temp_dir().join(format!("st-state-{name}-{}", std::process::id()));
        let state = Self::new(data).unwrap();
        // So that nothing looks into the Keychain.
        let key = settings.key_name(settings.provider);
        state.keys.lock().unwrap().insert(key, None);
        *state.settings.lock().unwrap() = settings;
        state
    }

    pub fn next_caption(&self) -> u64 {
        self.next_caption.fetch_add(1, Ordering::Relaxed)
    }

    /// The caption that is being heard, or the next one if there is none.
    pub fn current_caption(&self) -> u64 {
        self.next_caption.load(Ordering::Relaxed).saturating_sub(1)
    }

    pub fn listening(&self) -> bool {
        self.session.lock().unwrap().is_some()
    }

    pub fn preview(&self) -> bool {
        self.preview.load(Ordering::Relaxed)
    }

    pub fn unlocked(&self) -> bool {
        self.unlocked.load(Ordering::Relaxed)
    }

    pub fn set_unlocked(&self, unlocked: bool) {
        self.unlocked.store(unlocked, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Notice {
    Info,
    /// Stays up until the next notice.
    Busy,
    Error,
}

pub fn notify(app: &AppHandle, kind: Notice, text: &str) {
    let _ = app.emit("notice", serde_json::json!({ "kind": kind, "text": text }));
}

/// The captions show only a summary, as other people may see the screen. The settings window
/// also shows the cause, which can quote the server.
pub fn notify_error(app: &AppHandle, error: &anyhow::Error) {
    let _ = app.emit("notice", full_notice(error));
}

/// For an error that another window shows a summary of.
pub fn explain_in_settings(app: &AppHandle, error: &anyhow::Error) {
    let _ = app.emit_to("settings", "notice", full_notice(error));
}

fn full_notice(error: &anyhow::Error) -> serde_json::Value {
    serde_json::json!({
        "kind": Notice::Error,
        "text": error.to_string(),
        "detail": format!("{error:#}"),
    })
}

pub fn listening_changed(app: &AppHandle) {
    let _ = app.emit("listening", app.state::<State>().listening());
    tray::sync(app);
}

/// Changes the settings and brings everything that depends on them up to date.
pub fn change_settings(app: &AppHandle, change: impl FnOnce(&mut Settings)) -> Result<()> {
    let state = app.state::<State>();
    let sharing = state.sharing();
    let mut changed = None;
    let saved = state.update(|settings| {
        let before = settings.clone();
        change(settings);
        changed = Some((before, settings.clone()));
    });
    let (before, after) = changed.expect("the settings were changed");
    // All of this even if they could not be saved, as they apply from now on.
    state.jobs.withdraw(&after);
    if !after.dictation.ai {
        state.dictation.turn_ai_off();
    }
    let applied = apply_settings(app, &before, sharing);
    saved.and(applied)
}

/// Brings everything up to date with the settings, which were these `before`.
fn apply_settings(app: &AppHandle, before: &Settings, sharing: u64) -> Result<()> {
    let state = app.state::<State>();
    let after = state.settings();
    app.emit("settings", &after)?;
    tray::sync(app);
    if before.language != after.language
        && let Some(window) = app.get_webview_window("settings")
    {
        window.set_title(title())?;
    }
    if before.language != after.language
        && let Some(window) = app.get_webview_window("prompter")
    {
        window.set_title(prompter::title())?;
    }
    if before.place != after.place
        || before.style.width != after.style.width
        || before.style.side_width != after.style.side_width
    {
        overlay::place(app)?;
    }
    state
        .sensitivity
        .set(after.sensitivity, after.isolate_voice);
    // Earlier translations would keep steering the model towards the old instructions.
    if before.guide() != after.guide() {
        state.history.clear();
        state.corrections.set(&after.guide().glossary);
    }
    let locale_changed = after.engine == EngineKind::Apple && before.locale != after.locale;
    let model_changed = after.engine == EngineKind::Mlx && before.mlx_model != after.mlx_model;
    if state.listening()
        && (before.engine != after.engine
            || before.source != after.source
            || before.microphone != after.microphone
            || locale_changed
            || model_changed)
    {
        // What was heard until now was heard with the settings from before.
        captions::stop_as_of(app, sharing);
        captions::start(app);
    }
    if !after.dictation.keep_recent && before.dictation.keep_recent {
        dictation::clear_recent(app);
    }
    let dictation_changed = before.dictation.enabled != after.dictation.enabled;
    if dictation_changed {
        if after.dictation.enabled {
            typing::allowed(true);
        } else {
            dictation::cancel(app);
        }
    }
    if before.shortcuts != after.shortcuts || dictation_changed {
        shortcuts::apply(app, &after)?;
    }
    Ok(())
}

/// Shows sample captions while the settings window is open.
pub fn set_preview(app: &AppHandle, preview: bool) {
    app.state::<State>()
        .preview
        .store(preview, Ordering::Relaxed);
    let _ = app.emit("preview", preview);
}

fn title() -> &'static str {
    t("有聲有字", "SoundWords")
}

pub fn open_settings(app: &AppHandle) -> Result<()> {
    open_settings_at(app, None)
}

/// Opens the settings, at this panel if there is one.
pub fn open_settings_at(app: &AppHandle, panel: Option<&str>) -> Result<()> {
    let window = match app.get_webview_window("settings") {
        Some(window) => {
            if let Some(panel) = panel {
                window.emit_to("settings", "open-tab", panel)?;
            }
            window
        }
        // A page that is still loading would miss the event.
        None => {
            let page = match panel {
                Some(panel) => format!("settings.html#{panel}"),
                None => "settings.html".into(),
            };
            WebviewWindowBuilder::new(app, "settings", WebviewUrl::App(page.into()))
                .title(title())
                .inner_size(820.0, 640.0)
                .min_inner_size(700.0, 440.0)
                .center()
                .build()?
        }
    };
    window.center()?;
    window.show()?;
    window.set_focus()?;
    set_preview(app, false);
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::snapshot,
            commands::fonts,
            commands::microphones,
            commands::microphone_level,
            commands::save_settings,
            commands::set_listening,
            commands::has_key,
            commands::save_key,
            commands::list_models,
            commands::try_translation,
            commands::model_installed,
            commands::install_model,
            commands::downloaded_models,
            commands::remove_model,
            commands::open_model_folder,
            commands::cancel_install,
            commands::set_unlocked,
            commands::pause_shortcuts,
            commands::reset_position,
            commands::open_recordings,
            commands::open_website,
            commands::check_updates,
            commands::skip_update,
            commands::open_update,
            commands::opens_at_login,
            commands::set_opens_at_login,
            commands::typing_allowed,
            commands::open_typing_permission,
            commands::recent_dictations,
            commands::copy_dictation,
            commands::clear_dictations,
            commands::begin_overlay_drag,
            commands::set_preview,
            commands::choose_recordings_directory,
            commands::export_glossary,
            commands::import_glossary,
            commands::files,
            commands::choose_files,
            commands::start_files,
            commands::cancel_file,
            commands::remove_file,
            commands::file_outcome,
            commands::edit_file,
            commands::save_files,
            commands::records,
            commands::record_outcome,
            commands::edit_record,
            commands::delete_records,
            commands::copy_record,
            commands::export_record,
            commands::summarize_record,
            commands::open_prompter,
            commands::prompter,
            commands::save_prompter,
            commands::save_script,
            commands::import_script,
            commands::translate_script,
            commands::start_prompter,
            commands::pause_prompter,
            commands::seek_prompter,
            commands::stop_prompter,
            commands::cameras,
            commands::preview_camera,
            commands::set_microphone,
            commands::meter_microphone,
            commands::ready_film,
            commands::film,
            commands::stop_film,
            commands::keep_awake,
            commands::set_full_screen,
            commands::show_prompter_files,
        ])
        .setup(|app| {
            app.set_activation_policy(ActivationPolicy::Accessory);
            let data = app.path().app_data_dir()?;
            fs::create_dir_all(&data)?;
            model::write_voice_detector(&data)?;
            app.manage(State::new(data)?);
            overlay::create(app.handle())?;
            tray::create(app.handle())?;
            login::turn_on_once(app.handle());
            // Someone who has just logged in did not ask for it.
            if !login::opened_app() {
                open_settings(app.handle())?;
            }
            quit::watch(app.handle());
            updates::watch(app.handle());
            records::watch(app.handle());
            // The settings window applies them again once it can show an error.
            let _ = shortcuts::apply(app.handle(), &app.state::<State>().settings());
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "prompter" && matches!(event, WindowEvent::Destroyed) {
                prompter::closed(window.app_handle());
            }
            if window.label() != "settings" {
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    let _ = window.hide();
                    set_preview(window.app_handle(), false);
                }
                WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                    jobs::add(window.app_handle(), paths.clone());
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to start")
        .run(|app, event| match event {
            RunEvent::Reopen { .. } => {
                let _ = open_settings(app);
            }
            // The menu bar item causes the first and then the second, macOS (Cmd-Q, logging out) only the
            // second.
            RunEvent::ExitRequested { .. } | RunEvent::Exit => quit::finish(app),
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_apply_even_if_they_cannot_be_saved() {
        let state = State::for_test("unsaved", Settings::default());
        // Where the folder would be.
        std::fs::write(&state.data, "").unwrap();
        let sharing = state.sharing();
        let account = |settings: &mut Settings| {
            let account = settings.accounts.entry(settings.provider).or_default();
            account.model = "other".into();
        };
        assert!(state.update(account).is_err());
        std::fs::remove_file(&state.data).unwrap();
        assert_eq!(state.settings().endpoint(None).model, "other");
        assert_ne!(state.sharing(), sharing);
    }

    #[test]
    fn an_llm_whose_key_is_gone_is_not_used_any_more() {
        let mut settings = Settings::default();
        let account = settings.accounts.entry(settings.provider).or_default();
        account.model = "m".into();
        let state = State::for_test("key", settings.clone());
        let receiver = settings.endpoint(None).receiver();
        let name = settings.key_name(settings.provider);
        let set = |key: Option<&str>| {
            let key = key.map(str::to_owned);
            state.keys.lock().unwrap().insert(name.clone(), key);
        };
        assert!(!state.still_uses(&receiver));
        set(Some("k"));
        assert!(state.still_uses(&receiver) && !state.still_uses("another"));
        set(None);
        assert!(!state.still_uses(&receiver));
    }
}
