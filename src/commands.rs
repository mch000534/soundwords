use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel, NSSavePanel};
use objc2_foundation::{NSString, NSURL};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::app::{self, State};
use crate::audio::{self, Microphone};
use crate::fonts::{self, Font};
use crate::glossary::{self, Import};
use crate::huggingface::{self, Repo};
use crate::jobs::{self, Outcome};
use crate::language::t;
use crate::llm::{Provider, Term};
use crate::model::Downloaded;
use crate::sensitivity::Level;
use crate::session::EngineKind;
use crate::settings::Settings;
use crate::subtitles::transcript;
use crate::tracker::{Sentence, sentences};
use crate::{
    camera, captions, dictation, login, model, overlay, prompter, recorder, records, shortcuts,
    tray, typing, updates,
};

type Reply<T> = Result<T, String>;

fn explain(error: anyhow::Error) -> String {
    format!("{error:#}")
}

#[derive(Serialize)]
pub struct Snapshot {
    settings: Settings,
    listening: bool,
    preview: bool,
    unlocked: bool,
    version: &'static str,
    update: updates::Shown,
}

#[tauri::command]
pub fn snapshot(app: AppHandle) -> Snapshot {
    let state = app.state::<State>();
    Snapshot {
        settings: state.settings(),
        listening: state.listening(),
        preview: state.preview(),
        unlocked: state.unlocked(),
        version: env!("CARGO_PKG_VERSION"),
        update: updates::shown(&state),
    }
}

#[tauri::command]
pub fn fonts() -> Vec<Font> {
    fonts::installed(MainThreadMarker::new().expect("synchronous commands run on the main thread"))
}

/// For the level meter, which asks for as long as it is showing.
#[tauri::command]
pub fn microphone_level(app: AppHandle) -> Level {
    app.state::<State>().sensitivity.level()
}

#[tauri::command(async)]
pub fn microphones() -> Vec<Microphone> {
    audio::microphones()
}

#[tauri::command]
pub fn save_settings(app: AppHandle, settings: Settings) -> Reply<()> {
    app::change_settings(&app, |current| {
        // The settings window does not know about captions dragged since it last looked. Moving them to
        // another edge undoes that.
        let position = current.position.filter(|_| current.place == settings.place);
        // Those belong to the teleprompter's own window.
        let prompter = current.prompter.clone();
        let key_moves = current.key_moves.clone();
        *current = Settings {
            position,
            prompter,
            key_moves,
            ..settings
        };
    })
    .map_err(explain)
}

#[tauri::command]
pub fn set_listening(app: AppHandle, on: bool) {
    if on {
        captions::start(&app)
    } else {
        captions::stop(&app)
    }
}

#[tauri::command(async)]
pub fn has_key(app: AppHandle, provider: Provider) -> bool {
    let state = app.state::<State>();
    state.key(&state.settings(), provider).is_some()
}

#[tauri::command(async)]
pub fn save_key(app: AppHandle, provider: Provider, key: String) -> Reply<()> {
    let key = key.trim().to_owned();
    app.state::<State>()
        .set_key(provider, (!key.is_empty()).then_some(key))
        .map_err(explain)
}

#[tauri::command]
pub async fn list_models(app: AppHandle) -> Reply<Vec<String>> {
    let state = app.state::<State>();
    let settings = state.settings();
    let endpoint = settings.endpoint(state.key(&settings, settings.provider));
    state.llm.models(&endpoint).await.map_err(explain)
}

#[derive(Serialize)]
pub struct Trial {
    source: &'static str,
    translation: String,
    seconds: f32,
}

#[tauri::command]
pub async fn try_translation(app: AppHandle) -> Reply<Trial> {
    let state = app.state::<State>();
    let settings = state.settings();
    let endpoint = settings.endpoint(state.key(&settings, settings.provider));
    let source = "佢哋話聽日先至得閒，不如我哋而家去食嘢先啦";
    let started = Instant::now();
    let translation = state
        .llm
        .translate(&endpoint, &settings.guide(), &[], source, |_| {})
        .await
        .map_err(explain)?;
    Ok(Trial {
        source,
        translation,
        seconds: started.elapsed().as_secs_f32(),
    })
}

#[tauri::command]
pub fn model_installed(app: AppHandle) -> Reply<bool> {
    let state = app.state::<State>();
    let settings = state.settings();
    let folder = model::folder(&settings, &state.data).map_err(explain)?;
    Ok(model::installed(settings.engine, &folder))
}

#[tauri::command]
pub async fn install_model(app: AppHandle) -> Reply<()> {
    let state = app.state::<State>();
    let settings = state.settings();
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut download = state.download.lock().unwrap();
        if download.is_some() {
            return Err(t("已經在下載", "Already downloading").into());
        }
        *download = Some(cancel.clone());
    }
    let progress = |progress| {
        let _ = app.emit("model-progress", progress);
    };
    let result = match settings.engine {
        EngineKind::Mlx => match Repo::parse(&settings.mlx_model) {
            Ok(repo) => {
                huggingface::install(
                    huggingface::SITE,
                    &huggingface::METAL,
                    &repo,
                    &state.data,
                    &cancel,
                    progress,
                )
                .await
            }
            Err(error) => Err(error),
        },
        _ => {
            model::install(
                &model::QWEN,
                &model::qwen_dir(&state.data),
                &cancel,
                progress,
            )
            .await
        }
    };
    *state.download.lock().unwrap() = None;
    result.map_err(explain)
}

/// Shows the downloaded model in Finder, next to any others, or else where models are kept.
#[tauri::command(async)]
pub fn open_model_folder(app: AppHandle) -> Reply<()> {
    let state = app.state::<State>();
    let (folder, select) = model::shown_folder(&state.settings(), &state.data);
    let mut open = std::process::Command::new("open");
    if select {
        open.arg("-R");
    }
    match open.arg(folder).status() {
        Ok(status) if status.success() => Ok(()),
        _ => Err(t("無法打開模型資料夾", "Could not open the model folder").into()),
    }
}

#[tauri::command(async)]
pub fn downloaded_models(app: AppHandle) -> Vec<Downloaded> {
    let state = app.state::<State>();
    model::downloaded(&state.settings(), &state.data)
}

/// Deletes one of the downloaded models, as each takes gigabytes.
#[tauri::command(async)]
pub fn remove_model(app: AppHandle, engine: EngineKind, link: String) -> Reply<()> {
    let state = app.state::<State>();
    let in_use = model::downloaded(&state.settings(), &state.data)
        .iter()
        .any(|model| model.chosen && model.engine == engine && model.link == link);
    let transcribing =
        model::folder_of(engine, &link, &state.data).is_ok_and(|folder| state.jobs.using(&folder));
    let listening = state.listening() || state.dictation.busy() || state.prompter.busy();
    if transcribing || in_use && listening {
        return Err(t(
            "這個模型正在使用，請先停止收音或檔案轉錄",
            "This model is in use. Stop listening or transcribing first.",
        )
        .into());
    }
    model::remove(engine, &link, &state.data).map_err(explain)
}

#[tauri::command]
pub fn cancel_install(app: AppHandle) {
    if let Some(cancel) = &*app.state::<State>().download.lock().unwrap() {
        cancel.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
pub fn set_unlocked(app: AppHandle, on: bool) -> Reply<()> {
    overlay::set_unlocked(&app, on).map_err(explain)?;
    tray::sync(&app);
    Ok(())
}

#[tauri::command]
pub fn pause_shortcuts(app: AppHandle, on: bool) -> Reply<()> {
    if on {
        shortcuts::pause(&app)
    } else {
        shortcuts::apply(&app, &app.state::<State>().settings())
    }
    .map_err(explain)
}

#[tauri::command]
pub fn reset_position(app: AppHandle) -> Reply<()> {
    overlay::reset_position(&app).map_err(explain)
}

#[tauri::command(async)]
pub fn opens_at_login() -> bool {
    login::enabled()
}

#[tauri::command(async)]
pub fn set_opens_at_login(on: bool) -> Reply<()> {
    login::set(on).map_err(explain)
}

#[tauri::command]
pub fn typing_allowed() -> bool {
    typing::allowed(false)
}

#[tauri::command(async)]
pub fn open_typing_permission() {
    // Adds the app to the list there, if it is not in it yet.
    typing::allowed(true);
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .status();
}

#[tauri::command]
pub fn recent_dictations(app: AppHandle) -> Vec<dictation::Recent> {
    app.state::<State>().dictation.recent()
}

#[tauri::command]
pub fn copy_dictation(app: AppHandle, id: u64) {
    if let Some(entry) = app.state::<State>().dictation.find(id) {
        typing::copy(&entry.text);
    }
}

#[tauri::command]
pub fn clear_dictations(app: AppHandle) {
    dictation::clear_recent(&app);
}

/// Takes no address, so that the page cannot make the app open anything else.
#[tauri::command(async)]
pub fn open_website() -> Reply<()> {
    updates::browse(updates::WEBSITE).map_err(explain)
}

#[tauri::command]
pub async fn check_updates(app: AppHandle) -> Reply<()> {
    updates::check(&app).await.map_err(explain)
}

#[tauri::command]
pub fn skip_update(app: AppHandle) -> Reply<()> {
    updates::skip(&app).map_err(explain)
}

#[tauri::command(async)]
pub fn open_update(app: AppHandle) -> Reply<()> {
    updates::open(&app).map_err(explain)
}

#[tauri::command(async)]
pub fn open_recordings(app: AppHandle) -> Reply<()> {
    let state = app.state::<State>();
    let settings = state.settings();
    let directory = recorder::directory(&state.data, settings.recordings_dir.as_deref());
    std::fs::create_dir_all(&directory).map_err(|error| {
        format!(
            "{}{error}",
            t(
                "無法建立保存資料夾：",
                "Could not create the recordings folder: "
            )
        )
    })?;
    let status = std::process::Command::new("open")
        .arg(&directory)
        .status()
        .map_err(|error| {
            format!(
                "{}{error}",
                t(
                    "無法打開保存資料夾：",
                    "Could not open the recordings folder: "
                )
            )
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(t("無法打開保存資料夾", "Could not open the recordings folder").into())
    }
}

#[tauri::command]
pub fn begin_overlay_drag(app: AppHandle) -> Reply<()> {
    overlay::begin_drag(&app).map_err(explain)
}

#[tauri::command]
pub fn set_preview(app: AppHandle, on: bool) {
    app::set_preview(&app, on);
}

/// Asks where to save the dictionary. Returns whether the user went ahead.
#[tauri::command]
pub fn export_glossary(app: AppHandle) -> Reply<bool> {
    let terms = app.state::<State>().settings().guide().glossary;
    let mtm = MainThreadMarker::new().expect("synchronous commands run on the main thread");
    let panel = NSSavePanel::savePanel(mtm);
    let name = t("翻譯詞典.csv", "Dictionary.csv");
    panel.setNameFieldStringValue(&NSString::from_str(name));
    if panel.runModal() != NSModalResponseOK {
        return Ok(false);
    }
    let Some(path) = panel.URL().and_then(|url| url.to_file_path()) else {
        return Ok(false);
    };
    glossary::export(&terms, &path).map_err(explain)?;
    Ok(true)
}

/// Asks for a file and adds its terms to `current`, for the settings window to save.
#[tauri::command]
pub fn import_glossary(current: Vec<Term>) -> Reply<Option<Import>> {
    let mtm = MainThreadMarker::new().expect("synchronous commands run on the main thread");
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setPrompt(Some(&NSString::from_str(t("匯入", "Import"))));
    if panel.runModal() != NSModalResponseOK {
        return Ok(None);
    }
    let Some(path) = panel.URL().and_then(|url| url.to_file_path()) else {
        return Ok(None);
    };
    glossary::import(current, &path).map(Some).map_err(explain)
}

#[tauri::command]
pub fn choose_recordings_directory(app: AppHandle) -> Reply<Option<String>> {
    let state = app.state::<State>();
    let settings = state.settings();
    let current = settings.recordings_dir.unwrap_or_else(|| {
        recorder::directory(&state.data, None)
            .to_string_lossy()
            .into_owned()
    });
    let mtm = MainThreadMarker::new().ok_or_else(|| {
        t(
            "只能在主線程選擇資料夾",
            "Folders can only be chosen on the main thread",
        )
        .to_owned()
    })?;
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(false);
    panel.setCanChooseDirectories(true);
    panel.setAllowsMultipleSelection(false);
    panel.setPrompt(Some(&NSString::from_str(t("選擇", "Choose"))));
    panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(&current))));
    if panel.runModal() != NSModalResponseOK {
        return Ok(None);
    }
    let Some(path) = panel
        .URL()
        .and_then(|url| url.path())
        .map(|path| path.to_string())
    else {
        return Ok(None);
    };
    app::change_settings(&app, |settings| {
        settings.recordings_dir = Some(path.clone())
    })
    .map_err(explain)?;
    Ok(Some(path))
}

#[tauri::command]
pub fn files(app: AppHandle) -> Vec<jobs::Summary> {
    app.state::<State>().jobs.list()
}

/// Asks for audio and video files to add to the list. Those dropped on the window arrive in `app.rs`.
#[tauri::command]
pub fn choose_files(app: AppHandle) {
    let mtm = MainThreadMarker::new().expect("synchronous commands run on the main thread");
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setAllowsMultipleSelection(true);
    panel.setPrompt(Some(&NSString::from_str(t("加入", "Add"))));
    if panel.runModal() == NSModalResponseOK {
        let urls = panel.URLs();
        let paths = urls.iter().filter_map(|url| url.to_file_path());
        jobs::add(&app, paths.collect());
    }
}

/// Starts one file, or all that have not been started.
#[tauri::command]
pub fn start_files(app: AppHandle, id: Option<u64>) {
    jobs::start(&app, id);
}

#[tauri::command]
pub fn cancel_file(app: AppHandle, id: u64) {
    jobs::cancel(&app, id);
}

#[tauri::command]
pub fn remove_file(app: AppHandle, id: u64) {
    jobs::remove(&app, id);
}

#[tauri::command]
pub fn file_outcome(app: AppHandle, id: u64) -> Option<Outcome> {
    app.state::<State>().jobs.outcome(id)
}

/// Changes the original or the translation of a line, or without `index`, the summary.
#[tauri::command]
pub fn edit_file(app: AppHandle, id: u64, index: Option<usize>, original: bool, text: String) {
    jobs::edit(&app, id, index, original, text);
}

#[tauri::command]
pub fn save_files(app: AppHandle) -> Reply<usize> {
    jobs::choose_and_save(&app).map_err(explain)
}

/// The records that contain `query`, or all if it is empty.
#[tauri::command(async)]
pub fn records(app: AppHandle, query: String) -> Vec<records::Shown> {
    app.state::<State>().records.list(&query)
}

#[tauri::command(async)]
pub fn record_outcome(app: AppHandle, id: u64) -> Option<Outcome> {
    app.state::<State>().records.outcome(id)
}

/// Changes the original or the translation of a line, or without `index`, the summary.
#[tauri::command]
pub fn edit_record(
    app: AppHandle,
    id: u64,
    index: Option<usize>,
    original: bool,
    text: String,
) -> Reply<()> {
    records::edit(&app, id, index, original, text).map_err(explain)
}

/// Deletes one record, or without `id`, all of them.
#[tauri::command]
pub fn delete_records(app: AppHandle, id: Option<u64>) -> Reply<()> {
    records::delete(&app, id).map_err(explain)
}

#[tauri::command]
pub fn copy_record(app: AppHandle, id: u64) {
    if let Some(outcome) = app.state::<State>().records.outcome(id) {
        typing::copy(&transcript(&outcome.lines));
    }
}

/// Returns whether the user went ahead.
#[tauri::command]
pub fn export_record(app: AppHandle, id: u64, format: records::Format) -> Reply<bool> {
    records::export(&app, id, format).map_err(explain)
}

#[tauri::command(async)]
pub fn summarize_record(app: AppHandle, id: u64) -> Reply<()> {
    records::summarize(&app, id).map_err(explain)
}

#[tauri::command]
pub fn open_prompter(app: AppHandle) -> Reply<()> {
    prompter::open(&app).map_err(explain)
}

#[derive(Serialize)]
pub struct Prompter {
    settings: Settings,
    script: String,
    sentences: Vec<Sentence>,
    status: prompter::Status,
    /// How many sentences the other language still lacks.
    untranslated: usize,
    /// Whether the engine can hear that language at all.
    hears_others: bool,
    /// The names of the files that the last recording left.
    saved: Vec<String>,
}

/// Everything the teleprompter's window shows.
#[tauri::command(async)]
pub fn prompter(app: AppHandle) -> Prompter {
    let state = app.state::<State>();
    let settings = state.settings();
    let script = prompter::script(&state.data);
    Prompter {
        sentences: sentences(&script),
        script,
        status: prompter::status(&app),
        untranslated: prompter::untranslated(&state.data, &settings.prompter),
        hears_others: prompter::hears_others(settings.engine),
        saved: prompter::saved(&app),
        settings,
    }
}

#[tauri::command]
pub fn save_prompter(app: AppHandle, options: prompter::Options) -> Reply<()> {
    if let Some(window) = app.get_webview_window("prompter") {
        let _ = window.set_always_on_top(options.on_top);
    }
    app::change_settings(&app, |settings| settings.prompter = options).map_err(explain)
}

/// The teleprompter's window chooses the microphone as well, without sending all the settings.
#[tauri::command]
pub fn set_microphone(app: AppHandle, id: String) -> Reply<()> {
    app::change_settings(&app, |settings| {
        settings.microphone = (!id.is_empty()).then_some(id)
    })
    .map_err(explain)
}

#[tauri::command]
pub fn meter_microphone(app: AppHandle, on: bool) {
    prompter::meter(&app, on);
}

#[tauri::command(async)]
pub fn save_script(app: AppHandle, text: String) -> Reply<()> {
    prompter::save_script(&app.state::<State>().data, &text).map_err(explain)
}

#[tauri::command]
pub fn import_script() -> Reply<Option<String>> {
    prompter::import().map_err(explain)
}

#[tauri::command]
pub async fn translate_script(app: AppHandle) -> Reply<()> {
    // An audience may see this window, so what the server said is only for the settings.
    prompter::translate(&app).await.map_err(|error| {
        app::explain_in_settings(&app, &error);
        error.to_string()
    })
}

#[tauri::command]
pub fn start_prompter(app: AppHandle, from: usize) -> Reply<()> {
    prompter::start(&app, from).map_err(explain)
}

#[tauri::command]
pub fn pause_prompter(app: AppHandle, on: bool) {
    prompter::pause(&app, on);
}

#[tauri::command]
pub fn seek_prompter(app: AppHandle, sentence: usize) {
    prompter::seek(&app, sentence);
}

#[tauri::command]
pub fn stop_prompter(app: AppHandle) {
    prompter::stop(&app);
}

#[tauri::command(async)]
pub fn cameras() -> Vec<camera::Device> {
    camera::devices()
}

/// Whether to show what the camera sees while the user sets it up.
#[tauri::command(async)]
pub fn preview_camera(app: AppHandle, on: bool) -> Reply<()> {
    prompter::preview(&app, on).map_err(explain)
}

#[tauri::command(async)]
pub fn ready_film(app: AppHandle) -> Reply<()> {
    prompter::ready_film(&app).map_err(explain)
}

#[tauri::command(async)]
pub fn film(app: AppHandle, on: bool) -> Reply<()> {
    prompter::film(&app, on).map_err(explain)
}

#[tauri::command(async)]
pub fn stop_film(app: AppHandle) -> Reply<()> {
    prompter::stop_film(&app).map_err(explain)
}

#[tauri::command(async)]
pub fn keep_awake(app: AppHandle, on: bool) {
    prompter::keep_awake(&app, on);
}

#[tauri::command]
pub fn set_full_screen(window: tauri::WebviewWindow, on: bool) -> Reply<()> {
    window
        .set_simple_fullscreen(on)
        .map_err(|error| error.to_string())
}

#[tauri::command(async)]
pub fn show_prompter_files(app: AppHandle) -> Reply<()> {
    prompter::reveal(&app).map_err(explain)
}
