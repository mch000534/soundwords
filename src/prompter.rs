//! The teleprompter: shows a script and follows whoever reads it out. The window does the scrolling, and
//! scrolling at a fixed speed needs nothing from here.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Program, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Error, Result, ensure};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
use objc2_foundation::NSString;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::app::{self, State};
use crate::audio::{Capture, Source};
use crate::camera::{self, Camera};
use crate::corrections::Corrections;
use crate::digest::{self, Llm};
use crate::engine::{Engine, Event, SAMPLE_RATE};
use crate::files::create_private;
use crate::language::t;
use crate::llm::{Client, Guide};
use crate::recorder::{self, RecordOptions, Recorder};
use crate::session::{self, Config, EngineKind};
use crate::subtitles::{self, Content, Line, Word, spread, srt};
use crate::tracker::{Reading, Sentence, Tracker, View, sentences};
use crate::{apple, captions, tray};

const LABEL: &str = "prompter";
const METER_RETRY: Duration = Duration::from_millis(300);

/// Which subtitles to make of a recording.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Subtitles {
    /// What was really said.
    Spoken,
    /// The wording of the script, for the sentences that were read.
    Script,
    #[default]
    Both,
}

/// What the teleprompter is drawn in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Colors {
    /// The app's own dark green.
    #[default]
    Green,
    /// Black, white and gray only, for a beam splitter that would throw any color into the camera.
    Mono,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// Whether to follow the speaker, rather than scroll at `speed`.
    pub follow: bool,
    /// Characters a minute.
    pub speed: f64,
    pub countdown: bool,
    /// Of the text, in points.
    pub size: f64,
    /// At each side, as a percentage of the window's width.
    pub margin: f64,
    /// Whether the lines are centred, rather than start at the left.
    pub centered: bool,
    pub colors: Colors,
    /// Marks the line to read.
    pub guide: bool,
    /// How far down the window that line is, as a percentage of its height, before any mirroring.
    pub guide_at: f64,
    /// For the glass in front of a camera, which shows the screen in reverse.
    pub flip_vertical: bool,
    pub flip_horizontal: bool,
    /// Whether to show what is said but not in the script.
    pub show_added: bool,
    pub on_top: bool,
    pub record: bool,
    pub subtitles: Subtitles,
    /// Whether to film whoever reads, at a fixed speed as well.
    pub film: bool,
    /// The ID of the camera to do that with; empty for the default one.
    pub camera: String,
    /// Whether to show what it sees while it films.
    pub preview: bool,
    /// The language to listen for, which only Apple's engine has to know.
    pub locale: String,
    /// The other language that sentences may be said in; empty for none.
    pub other: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            follow: true,
            speed: 220.0,
            countdown: true,
            size: 56.0,
            margin: 10.0,
            centered: false,
            colors: Colors::default(),
            guide: true,
            guide_at: 35.0,
            flip_vertical: false,
            flip_horizontal: false,
            show_added: true,
            on_top: false,
            record: false,
            subtitles: Subtitles::default(),
            film: false,
            camera: String::new(),
            preview: true,
            locale: "zh-HK".into(),
            other: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Off,
    Loading,
    /// macOS is downloading its speech model.
    Installing,
    Paused,
    Listening,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Film {
    #[default]
    Off,
    Opening,
    /// The camera is on, but nothing is kept.
    Ready,
    Rolling,
}

/// What the window is told each time something changes.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    phase: Phase,
    recording: bool,
    film: Film,
    /// Stays after the end, to show what was skipped.
    view: Option<View>,
}

enum Order {
    Pause(bool),
    Seek(usize),
}

struct Running {
    stop: Arc<AtomicBool>,
    orders: Sender<Order>,
}

struct OpenCamera {
    camera: Camera,
    /// What the user chose, and which time a camera was turned on this is.
    id: String,
    /// The one its film is heard with.
    microphone: Option<String>,
    number: u64,
}

#[derive(Default)]
pub struct Prompter {
    running: Mutex<Option<Running>>,
    status: Mutex<Status>,
    /// The files of the last recording.
    saved: Mutex<Vec<PathBuf>>,
    translating: AtomicBool,
    /// Wait for it only on threads that nothing waits for, as a camera takes seconds to turn on.
    camera: Mutex<Option<OpenCamera>>,
    /// Whether a take needs the camera, rather than only the preview.
    filming: AtomicBool,
    /// Keeps the display on.
    awake: Mutex<Option<Child>>,
    /// Stop flag of the listening that only moves the level meter.
    meter: Mutex<Option<Arc<AtomicBool>>>,
}

impl Prompter {
    /// Whether it uses the microphone, or is about to.
    pub fn busy(&self) -> bool {
        self.running.lock().unwrap().is_some()
    }

    pub fn recording(&self) -> bool {
        let status = self.status.lock().unwrap();
        status.recording && status.phase != Phase::Off
    }

    /// Whether it films right now.
    pub fn filming(&self) -> bool {
        self.status.lock().unwrap().film == Film::Rolling
    }

    fn order(&self, order: Order) {
        if let Some(running) = &*self.running.lock().unwrap() {
            let _ = running.orders.send(order);
        }
    }
}

pub fn already_listening() -> &'static str {
    t(
        "提詞器正在使用咪高峰，請先結束提詞",
        "The teleprompter is using the microphone. Stop it first.",
    )
}

pub fn title() -> &'static str {
    t("提詞器", "Teleprompter")
}

pub fn open(app: &AppHandle) -> Result<()> {
    unsafe extern "C" {
        fn come_forward();
    }
    let window = match app.get_webview_window(LABEL) {
        Some(window) => window,
        None => WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("prompter.html".into()))
            .title(title())
            .inner_size(960.0, 640.0)
            .min_inner_size(760.0, 440.0)
            .center()
            .always_on_top(app.state::<State>().settings().prompter.on_top)
            .build()?,
    };
    camera::set_window(window.ns_window()?);
    window.show()?;
    window.set_focus()?;
    unsafe { come_forward() }
    Ok(())
}

/// The window has been closed.
pub fn closed(app: &AppHandle) {
    meter(app, false);
    stop(app);
    keep_awake(app, false);
    let state = app.state::<State>();
    // One that follows the speaker sees to its own film.
    if !state.prompter.busy() {
        let unfinished = state.unfinished.add();
        let app = app.clone();
        thread::spawn(move || {
            if let Err(error) = stop_film(&app) {
                app::notify_error(&app, &error);
            }
            drop(unfinished);
        });
    }
}

fn script_path(data: &Path) -> PathBuf {
    data.join("prompter.txt")
}

pub fn script(data: &Path) -> String {
    fs::read_to_string(script_path(data)).unwrap_or_default()
}

/// Writes a private file, of which a crash leaves either the old or the new version.
fn replace(path: &Path, content: &[u8]) -> Result<()> {
    let draft = path.with_extension("tmp");
    create_private(&draft)?.write_all(content)?;
    Ok(fs::rename(draft, path)?)
}

pub fn save_script(data: &Path, text: &str) -> Result<()> {
    replace(&script_path(data), text.as_bytes())
        .context(t("無法儲存講稿", "Could not save the script"))
}

/// Asks for a text file or a document. Returns `None` if the user thinks better of it.
pub fn import() -> Result<Option<String>> {
    let mtm = MainThreadMarker::new().expect("panels are only shown on the main thread");
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setPrompt(Some(&NSString::from_str(t("開啟", "Open"))));
    if panel.runModal() != NSModalResponseOK {
        return Ok(None);
    }
    let Some(path) = panel.URL().and_then(|url| url.to_file_path()) else {
        return Ok(None);
    };
    read_document(&path).map(Some)
}

fn read_document(path: &Path) -> Result<String> {
    let unreadable = || {
        t(
            "無法讀取這個檔案，請用 TXT（UTF-8）、DOCX、RTF 或 HTML",
            "Could not read this file. Use TXT (UTF-8), DOCX, RTF or HTML.",
        )
    };
    let extension = path.extension().unwrap_or_default().to_ascii_lowercase();
    let extension = extension.to_string_lossy();
    let text = match extension.as_ref() {
        "docx" | "doc" | "rtf" | "rtfd" | "odt" | "html" | "htm" => {
            let output = Program::new("/usr/bin/textutil")
                .args(["-convert", "txt", "-encoding", "UTF-8", "-stdout"])
                .arg(path)
                .output()
                .with_context(unreadable)?;
            ensure!(output.status.success(), unreadable());
            output.stdout
        }
        _ => fs::read(path).with_context(unreadable)?,
    };
    let text = String::from_utf8(text).with_context(unreadable)?;
    // Word separates lines within a paragraph, and pages, in its own way.
    Ok(text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace(['\r', '\u{2028}', '\u{2029}', '\u{b}', '\u{c}'], "\n")
        .trim()
        .to_owned())
}

/// Sentences of the script in the other language, by the original.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Translations {
    language: String,
    texts: HashMap<String, String>,
}

impl Translations {
    fn path(data: &Path) -> PathBuf {
        data.join("prompter-translation.json")
    }

    fn load(data: &Path, language: &str) -> Self {
        let known = fs::read(Self::path(data))
            .ok()
            .and_then(|json| serde_json::from_slice::<Self>(&json).ok())
            .filter(|known| known.language == language);
        known.unwrap_or_else(|| Self {
            language: language.to_owned(),
            texts: HashMap::new(),
        })
    }

    /// One text for each sentence, empty where there is none.
    fn of(&self, script: &[Sentence]) -> Vec<String> {
        let texts = script.iter();
        texts
            .map(|sentence| self.texts.get(&sentence.text).cloned().unwrap_or_default())
            .collect()
    }
}

/// How many sentences still have to be translated for the speaker to use the other language.
pub fn untranslated(data: &Path, options: &Options) -> usize {
    if options.other.is_empty() {
        return 0;
    }
    let script = sentences(&script(data));
    let texts = Translations::load(data, &options.other).of(&script);
    texts.iter().filter(|text| text.is_empty()).count()
}

/// Has the LLM translate the script. Nothing that is said later leaves this Mac.
pub async fn translate(app: &AppHandle) -> Result<()> {
    let state = app.state::<State>();
    let settings = state.settings();
    let other = settings.prompter.other.clone();
    ensure!(
        !other.is_empty(),
        t("請先選擇另一種語言", "Choose the other language first")
    );
    let endpoint = state.endpoint(&settings).context(t(
        "翻譯講稿需要 LLM，請先到設定的「AI 模型」分頁設定",
        "Translating the script needs an LLM. Set one up under AI Model in Settings first.",
    ))?;
    if state.prompter.translating.swap(true, Ordering::Relaxed) {
        return Ok(());
    }
    let result = async {
        let script = sentences(&script(&state.data));
        let mut known = Translations::load(&state.data, &other);
        let translated = known.of(&script).into_iter();
        let mut lines: Vec<Line> = translated
            .zip(&script)
            .map(|(translation, sentence)| Line {
                text: sentence.text.clone(),
                translation,
                ..Line::default()
            })
            .collect();
        let llm = Llm {
            client: {
                let (app, receiver) = (app.clone(), endpoint.receiver());
                Client::patient()?.only_while(move || app.state::<State>().still_uses(&receiver))
            },
            endpoint,
        };
        let guide = Guide {
            target: other,
            // The whole script is in one language.
            back: String::new(),
            ..settings.guide()
        };
        let result = digest::translate(&llm, &guide, &mut lines, |progress, _| {
            let _ = app.emit_to(LABEL, "prompter-translation", progress);
        })
        .await;
        // Without those of sentences that have been changed since. What was done before a failure stays.
        known.texts = lines
            .into_iter()
            .filter(|line| !line.translation.is_empty())
            .map(|line| (line.text, line.translation))
            .collect();
        replace(
            &Translations::path(&state.data),
            &serde_json::to_vec(&known)?,
        )?;
        result
    }
    .await;
    state.prompter.translating.store(false, Ordering::Relaxed);
    result
}

pub fn status(app: &AppHandle) -> Status {
    app.state::<State>().prompter.status.lock().unwrap().clone()
}

fn change(app: &AppHandle, change: impl FnOnce(&mut Status)) {
    let state = app.state::<State>();
    let (before, after) = {
        let mut status = state.prompter.status.lock().unwrap();
        let before = (status.phase, status.film);
        change(&mut status);
        // While holding the lock, so that the window hears of changes in order.
        let _ = app.emit_to(LABEL, "prompter", &*status);
        (before, (status.phase, status.film))
    };
    if before != after {
        // Without waiting for the main thread, which may be waiting for the recording to be finished.
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || tray::sync(&handle));
    }
}

fn set_film(app: &AppHandle, film: Film) {
    change(app, |status| status.film = film);
}

/// Listens to the chosen microphone while the panel with its level meter is open, so that the user can see
/// that it hears them before starting. Whatever else listens moves the meter itself.
pub fn meter(app: &AppHandle, on: bool) {
    let state = app.state::<State>();
    let stop = on.then(|| Arc::new(AtomicBool::new(false)));
    if let Some(before) =
        std::mem::replace(&mut *state.prompter.meter.lock().unwrap(), stop.clone())
    {
        before.store(true, Ordering::Relaxed);
    }
    let Some(stop) = stop else { return };
    let app = app.clone();
    thread::spawn(move || {
        if !apple::request_microphone() {
            return;
        }
        let state = app.state::<State>();
        let mut open: Option<(Option<String>, Capture)> = None;
        while !stop.load(Ordering::Relaxed) {
            if state.listening() || state.prompter.busy() || state.dictation.busy() {
                open = None;
                thread::sleep(METER_RETRY);
                continue;
            }
            let microphone = state.settings().microphone;
            if open
                .as_ref()
                .is_none_or(|(chosen, _)| *chosen != microphone)
            {
                open = Capture::open(
                    Source::Microphone,
                    microphone.as_deref(),
                    &state.sensitivity,
                )
                .ok()
                .map(|capture| (microphone, capture));
            }
            // A microphone that cannot be heard leaves the meter still, and is tried again.
            if !open
                .as_mut()
                .is_some_and(|(_, capture)| capture.read().is_ok())
            {
                open = None;
                thread::sleep(METER_RETRY);
            }
        }
    });
}

/// Turns the chosen camera on, unless it is. `take` is whether that is for a film.
fn open_camera(app: &AppHandle, take: bool) -> Result<()> {
    static OPENED: AtomicU64 = AtomicU64::new(0);
    let state = app.state::<State>();
    let mut open = state.prompter.camera.lock().unwrap();
    if take {
        // The end of the film before may have come in between.
        state.prompter.filming.store(true, Ordering::Relaxed);
    }
    let settings = state.settings();
    let id = settings.prompter.camera;
    if open.as_ref().is_some_and(|open| {
        open.camera.filming() || open.id == id && open.microphone == settings.microphone
    }) {
        return Ok(());
    }
    // Two at once could be more than the Mac can take.
    *open = None;
    set_film(app, Film::Opening);
    let number = OPENED.fetch_add(1, Ordering::Relaxed);
    let handle = app.clone();
    let camera = (|| {
        camera::ensure_allowed()?;
        ensure!(apple::request_microphone(), session::no_microphone());
        Camera::open(&id, settings.microphone.as_deref(), move |reason| {
            let app = handle.clone();
            thread::spawn(move || camera_failed(&app, number, reason));
        })
    })();
    set_film(
        app,
        if camera.is_ok() {
            Film::Ready
        } else {
            Film::Off
        },
    );
    *open = Some(OpenCamera {
        camera: camera?,
        id,
        microphone: settings.microphone,
        number,
    });
    Ok(())
}

fn camera_failed(app: &AppHandle, number: u64, reason: String) {
    let state = app.state::<State>();
    let whole = {
        let mut open = state.prompter.camera.lock().unwrap();
        let Some(failed) = open.take_if(|open| open.number == number) else {
            return;
        };
        end_film(app, Some(failed))
    };
    let error = Error::msg(reason).context(t(
        "鏡頭停止了，錄影已結束。已拍攝的部分會保留。",
        "The camera stopped, which ended the video. What was filmed is kept.",
    ));
    app::notify_error(app, &error);
    if let Err(error) = whole {
        app::notify_error(app, &error);
    }
}

/// Turns a camera off, and adds its film to the files that were saved, also if the end is missing. Hold the lock
/// of `Prompter::camera` until this is done, or it may be the next film that is said to be over.
fn end_film(app: &AppHandle, open: Option<OpenCamera>) -> Result<()> {
    let state = app.state::<State>();
    let (film, whole) = open.map_or((None, Ok(())), |mut open| open.camera.finish());
    state.prompter.saved.lock().unwrap().extend(film);
    state.prompter.filming.store(false, Ordering::Relaxed);
    if status(app).film != Film::Off {
        set_film(app, Film::Off);
    }
    whole
}

/// Films, or pauses the film. Without a camera, as after a failure, it does nothing.
fn roll(app: &AppHandle, on: bool, base: &Path) -> Result<()> {
    let state = app.state::<State>();
    let mut open = state.prompter.camera.lock().unwrap();
    let Some(open) = &mut *open else {
        return Ok(());
    };
    // Not `with_extension`, which would take part of a name with a dot in it.
    let mut path = base.as_os_str().to_owned();
    path.push(".mp4");
    open.camera.roll(on, Path::new(&path))?;
    set_film(app, if on { Film::Rolling } else { Film::Ready });
    Ok(())
}

/// Turns the camera off, which ends the film.
pub fn stop_film(app: &AppHandle) -> Result<()> {
    let state = app.state::<State>();
    let mut open = state.prompter.camera.lock().unwrap();
    let closing = open.take();
    end_film(app, closing)
}

/// Shows what the camera sees while the user sets it up. A take keeps it on for itself.
pub fn preview(app: &AppHandle, on: bool) -> Result<()> {
    let state = app.state::<State>();
    if on || state.prompter.filming.load(Ordering::Relaxed) {
        open_camera(app, false)?;
        show_preview(app, on);
        return Ok(());
    }
    stop_film(app)
}

fn show_preview(app: &AppHandle, always: bool) {
    let state = app.state::<State>();
    let options = state.settings().prompter;
    // The camera picture is in color, so in black and white it is only there to set the camera up.
    let on = always || options.preview && options.colors != Colors::Mono;
    if let Some(open) = &*state.prompter.camera.lock().unwrap() {
        open.camera.show(on);
    }
}

/// Gets the camera ready to film while the window scrolls at a fixed speed.
pub fn ready_film(app: &AppHandle) -> Result<()> {
    let state = app.state::<State>();
    state.prompter.saved.lock().unwrap().clear();
    state.prompter.filming.store(true, Ordering::Relaxed);
    open_camera(app, true)
        .inspect_err(|_| state.prompter.filming.store(false, Ordering::Relaxed))?;
    show_preview(app, false);
    Ok(())
}

/// Films while the window scrolls at a fixed speed, or pauses.
pub fn film(app: &AppHandle, on: bool) -> Result<()> {
    let state = app.state::<State>();
    let settings = state.settings();
    let folder = recorder::directory(&state.data, settings.recordings_dir.as_deref());
    roll(app, on, &recorder::base(&folder)?)
}

/// Gets ready to follow the speaker from a sentence on, and then waits in `Phase::Paused`.
pub fn start(app: &AppHandle, from: usize) -> Result<()> {
    let state = app.state::<State>();
    let settings = state.settings();
    let options = settings.prompter.clone();
    let script = sentences(&script(&state.data));
    ensure!(
        !script.is_empty(),
        t("請先輸入講稿", "Enter a script first")
    );
    ensure!(
        !state.dictation.busy(),
        t("請先完成語音輸入", "Finish voice input first")
    );
    let config = Config {
        source: Source::Microphone,
        locale: options.locale.clone(),
        record: RecordOptions {
            audio: options.record,
            text: false,
        },
        ..captions::config(&state, settings)?
    };
    let translations = match options.other.as_str() {
        "" => Vec::new(),
        other => vec![Translations::load(&state.data, other).of(&script)],
    };
    let stop = Arc::new(AtomicBool::new(false));
    let (orders, inbox) = mpsc::channel();
    {
        let mut running = state.prompter.running.lock().unwrap();
        if running.is_some() {
            return Ok(());
        }
        *running = Some(Running {
            stop: stop.clone(),
            orders,
        });
    }
    // Both would write down the same words, and two models at once can be too much.
    captions::stop(app);
    state.prompter.saved.lock().unwrap().clear();
    state
        .prompter
        .filming
        .store(options.film, Ordering::Relaxed);
    change(app, |status| {
        *status = Status {
            phase: Phase::Loading,
            recording: options.record,
            film: status.film,
            view: None,
        };
    });
    let unfinished = state.unfinished.add();
    let app = app.clone();
    thread::spawn(move || {
        let state = app.state::<State>();
        let result = (|| {
            let mut tracker = Tracker::new(&script, &translations)?;
            tracker.seek(from);
            ensure!(apple::request_microphone(), session::no_microphone());
            let stopped = || stop.load(Ordering::Relaxed);
            // Each of these can take a while, and there is nothing to keep yet.
            if stopped() {
                return Ok(Vec::new());
            }
            if options.film {
                open_camera(&app, true)?;
                show_preview(&app, false);
            }
            if stopped() {
                return Ok(Vec::new());
            }
            let mut take = Take::new(
                session::engine(&config)?,
                tracker,
                script,
                (options.record || options.film).then(|| Keep {
                    folder: config.recordings_dir.clone(),
                    audio: options.record,
                    subtitles: options.subtitles,
                }),
            );
            let mut capture = Capture::open(
                config.source,
                config.microphone.as_deref(),
                &config.sensitivity,
            )?;
            let mut result = Ok(());
            let mut rolling = false;
            // Samples still to come from before the film.
            let mut early = 0;
            while !stop.load(Ordering::Relaxed) && result.is_ok() {
                for order in inbox.try_iter() {
                    match order {
                        Order::Pause(on) => take.pause(on),
                        Order::Seek(sentence) => take.seek(sentence),
                    }
                }
                result = (|| {
                    let listening = options.film && take.phase == Phase::Listening;
                    if listening != rolling {
                        rolling = listening;
                        let first = take.recorder.is_none();
                        roll(&app, rolling, take.begin()?)?;
                        if first {
                            // The film begins only now, and what was heard until then is not in it.
                            capture.read()?;
                            early = capture.delay();
                        }
                    }
                    let samples = capture.read()?;
                    let skipped = early.min(samples.len());
                    early -= skipped;
                    take.push(&samples[skipped..])?;
                    take.poll()
                })();
                if take.changed() {
                    show(&app, &take);
                }
            }
            drop(capture);
            if let Err(error) = stop_film(&app) {
                app::notify_error(&app, &error);
            }
            // Even after a failure, to keep what has been recorded.
            let files = take.finish(|take| show(&app, take));
            result.and(files)
        })();
        // If it did not get that far.
        let _ = stop_film(&app);
        // Before anything that needs the main thread, which may be waiting for this.
        drop(unfinished);
        // Until the window knows, or the next take could be said to be over.
        let mut running = state.prompter.running.lock().unwrap();
        *running = None;
        match result {
            Ok(files) => state.prompter.saved.lock().unwrap().extend(files),
            Err(error) => app::notify_error(&app, &error),
        }
        change(&app, |status| {
            status.phase = Phase::Off;
            status.film = Film::Off;
        });
    });
    Ok(())
}

fn show(app: &AppHandle, take: &Take) {
    change(app, |status| {
        status.phase = take.phase;
        status.view = Some(take.tracker.view());
    });
}

pub fn stop(app: &AppHandle) {
    let state = app.state::<State>();
    if let Some(running) = &*state.prompter.running.lock().unwrap() {
        running.stop.store(true, Ordering::Relaxed);
    }
}

pub fn pause(app: &AppHandle, on: bool) {
    app.state::<State>().prompter.order(Order::Pause(on));
}

pub fn seek(app: &AppHandle, sentence: usize) {
    app.state::<State>().prompter.order(Order::Seek(sentence));
}

/// The names of the files that the last recording left.
pub fn saved(app: &AppHandle) -> Vec<String> {
    let state = app.state::<State>();
    let saved = state.prompter.saved.lock().unwrap();
    let names = saved.iter().filter_map(|path| path.file_name());
    names.map(|name| name.to_string_lossy().into()).collect()
}

/// Shows them in Finder.
pub fn reveal(app: &AppHandle) -> Result<()> {
    let state = app.state::<State>();
    let Some(path) = state.prompter.saved.lock().unwrap().first().cloned() else {
        return Ok(());
    };
    let status = Program::new("open").arg("-R").arg(path).status()?;
    ensure!(
        status.success(),
        t(
            "無法在 Finder 顯示檔案",
            "Could not show the files in Finder"
        )
    );
    Ok(())
}

/// Reading takes no keys or mouse, after which macOS would turn off the display.
pub fn keep_awake(app: &AppHandle, on: bool) {
    let state = app.state::<State>();
    let mut awake = state.prompter.awake.lock().unwrap();
    if !on {
        if let Some(mut child) = awake.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    } else if awake.is_none() {
        *awake = Program::new("/usr/bin/caffeinate")
            // Ends with the app, whatever happens to it.
            .args(["-d", "-w", &std::process::id().to_string()])
            .stdin(Stdio::null())
            .spawn()
            .ok();
    }
}

/// What to keep of a take. The film is not its concern, apart from the name.
pub struct Keep {
    folder: PathBuf,
    audio: bool,
    subtitles: Subtitles,
}

/// One time that the script is read, from start to stop.
pub struct Take {
    engine: Box<dyn Engine>,
    pub tracker: Tracker,
    script: Vec<Sentence>,
    keep: Option<Keep>,
    /// The path of its files, without an extension.
    base: PathBuf,
    recorder: Option<Recorder>,
    phase: Phase,
    changed: bool,
    heard: Heard,
}

/// What was said when, in seconds of the recording. What comes in during a pause is neither recorded nor
/// heard, so that both have the same clock.
#[derive(Default)]
struct Heard {
    span: (f64, f64),
    words: Vec<Word>,
    readings: Vec<Reading>,
}

impl Heard {
    fn add(&mut self, text: &str, readings: Vec<Reading>) {
        let (start, end) = self.span;
        self.words.extend(spread(text, start, end));
        let at = |share: f64| start + share * (end - start);
        for reading in readings {
            let reading = Reading {
                start: at(reading.start),
                end: at(reading.end),
                ..reading
            };
            match self.readings.last_mut() {
                Some(last) if reading.goes_on && last.sentence == reading.sentence => {
                    last.end = reading.end;
                    last.scrap = false;
                }
                _ => self.readings.push(reading),
            }
        }
    }

    fn spoken(&self) -> Vec<Line> {
        subtitles::lines(self.words.clone(), &Corrections::default())
    }

    fn script(&self, script: &[Sentence]) -> Vec<Line> {
        let mut lines: Vec<Line> = Vec::new();
        for reading in self.readings.iter().filter(|reading| !reading.scrap) {
            let text = &script[reading.sentence].text;
            let words = spread(text, reading.start, reading.end);
            let part = subtitles::lines(words, &Corrections::default());
            if let (Some(last), Some(next)) = (lines.last_mut(), part.first()) {
                last.end = last.end.min(next.start.max(last.start));
            }
            lines.extend(part);
        }
        lines
    }
}

impl Take {
    pub fn new(
        engine: Box<dyn Engine>,
        tracker: Tracker,
        script: Vec<Sentence>,
        keep: Option<Keep>,
    ) -> Self {
        Self {
            engine,
            tracker,
            script,
            keep,
            base: PathBuf::new(),
            recorder: None,
            phase: Phase::Loading,
            changed: false,
            heard: Heard::default(),
        }
    }

    /// Whether there is something new to show since the last call.
    fn changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    pub fn ready(&self) -> bool {
        matches!(self.phase, Phase::Paused | Phase::Listening)
    }

    pub fn pause(&mut self, on: bool) {
        if !self.ready() || on == (self.phase == Phase::Paused) {
            return;
        }
        self.phase = if on { Phase::Paused } else { Phase::Listening };
        self.changed = true;
        if on {
            // What follows can be from somewhere else in the script.
            self.engine.cut(0);
        }
    }

    pub fn seek(&mut self, sentence: usize) {
        self.tracker.seek(sentence);
        self.changed = true;
    }

    /// Starts the files, unless there are none to keep, and returns their path without an extension.
    fn begin(&mut self) -> Result<&Path> {
        if let (None, Some(keep)) = (&self.recorder, &self.keep) {
            self.base = recorder::base(&keep.folder)?;
            let options = RecordOptions {
                audio: keep.audio,
                text: false,
            };
            self.recorder = Some(Recorder::start_at(&self.base, options)?);
        }
        Ok(&self.base)
    }

    /// Takes in 16 kHz mono audio.
    pub fn push(&mut self, samples: &[f32]) -> Result<()> {
        if self.phase != Phase::Listening {
            return Ok(());
        }
        self.begin()?;
        if let Some(recorder) = &mut self.recorder {
            recorder.write_audio(samples)?;
        }
        self.engine.push(samples);
        Ok(())
    }

    pub fn poll(&mut self) -> Result<()> {
        let mut events = Vec::new();
        self.engine.poll(&mut |event| events.push(event));
        events.into_iter().try_for_each(|event| self.take_in(event))
    }

    fn take_in(&mut self, event: Event) -> Result<()> {
        self.changed = true;
        match event {
            Event::Installing => self.phase = Phase::Installing,
            // The user starts it, after a countdown.
            Event::Listening => self.phase = Phase::Paused,
            Event::Partial(text) => self.tracker.hear(&text),
            Event::Span(start, end) => {
                let seconds = |samples: usize| samples as f64 / f64::from(SAMPLE_RATE);
                self.heard.span = (seconds(start), seconds(end));
            }
            Event::Final(text) => {
                let readings = self.tracker.finish(&text);
                if self.keep.is_some() {
                    self.heard.add(&text, readings);
                    // Each time, so that a crash does not lose them.
                    self.write_subtitles()?;
                }
            }
            Event::Failed(reason) => return Err(reason.into()),
            Event::Inaudible => {}
        }
        Ok(())
    }

    /// Writes the subtitles next to the recording or film, and returns where.
    fn write_subtitles(&self) -> Result<Vec<PathBuf>> {
        let (Some(_), Some(Keep { subtitles, .. })) = (&self.recorder, &self.keep) else {
            return Ok(Vec::new());
        };
        let name = self.base.file_name().unwrap_or_default().to_string_lossy();
        let mut files = Vec::new();
        if *subtitles != Subtitles::Script {
            files.push((format!("{name}.srt"), self.heard.spoken()));
        }
        if *subtitles != Subtitles::Spoken {
            let label = t("講稿", "script");
            let lines = self.heard.script(&self.script);
            files.push((format!("{name}-{label}.srt"), lines));
        }
        let write = |(name, lines): (String, Vec<Line>)| {
            let path = self.base.with_file_name(name);
            replace(&path, srt(&lines, Content::Original).as_bytes())
                .context(t("無法儲存字幕", "Could not save the subtitles"))?;
            Ok(path)
        };
        files.into_iter().map(write).collect()
    }

    /// Takes in the last words, and returns the files of the recording. `show` is called before the end.
    pub fn finish(mut self, show: impl FnOnce(&Self)) -> Result<Vec<PathBuf>> {
        /// Has nothing more to say.
        struct Done;
        impl Engine for Done {
            fn push(&mut self, _: &[f32]) {}
            fn poll(&mut self, _: crate::engine::Emit) {}
            fn cut(&mut self, _: usize) {}
            fn cutting(&self) -> bool {
                false
            }
            fn finish(self: Box<Self>, _: crate::engine::Emit) {}
        }
        let mut events = Vec::new();
        let engine = std::mem::replace(&mut self.engine, Box::new(Done));
        engine.finish(&mut |event| events.push(event));
        let mut result = events.into_iter().try_for_each(|event| self.take_in(event));
        show(&self);
        if let Some(recorder) = &mut self.recorder {
            result = result.and(recorder.finish());
        }
        result?;
        let audio = self.recorder.as_ref().and_then(Recorder::wav_path);
        let mut files: Vec<PathBuf> = audio.map(Path::to_owned).into_iter().collect();
        files.extend(self.write_subtitles()?);
        Ok(files)
    }
}

/// Whether the engine can hear another language than the one it is set to.
pub fn hears_others(engine: EngineKind) -> bool {
    engine != EngineKind::Apple
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;
    use crate::engine::Emit;

    /// Says what the test puts in, and counts the audio.
    #[derive(Clone, Default)]
    struct Fake {
        events: Rc<RefCell<Vec<Event>>>,
        pushed: Rc<RefCell<usize>>,
        cuts: Rc<RefCell<usize>>,
    }

    impl Engine for Fake {
        fn push(&mut self, samples: &[f32]) {
            *self.pushed.borrow_mut() += samples.len();
        }
        fn poll(&mut self, emit: Emit) {
            self.events.borrow_mut().drain(..).for_each(emit);
        }
        fn cut(&mut self, _: usize) {
            *self.cuts.borrow_mut() += 1;
        }
        fn cutting(&self) -> bool {
            false
        }
        fn finish(mut self: Box<Self>, emit: Emit) {
            self.poll(emit);
        }
    }

    const SCRIPT: &str = "大家好，歡迎來到發佈會。我們決定將價錢減低一半。多謝大家的支持。";
    const SECOND: usize = SAMPLE_RATE as usize;

    fn take(fake: &Fake, keep: Option<Keep>) -> Take {
        let script = sentences(SCRIPT);
        let tracker = Tracker::new(&script, &[]).unwrap();
        Take::new(Box::new(fake.clone()), tracker, script, keep)
    }

    fn keep(folder: &Path, audio: bool) -> Keep {
        Keep {
            folder: folder.to_owned(),
            audio,
            subtitles: Subtitles::Both,
        }
    }

    fn folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("st-prompter-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Has the engine finish a caption that was spoken between two moments, in seconds.
    fn say(take: &mut Take, fake: &Fake, start: usize, end: usize, text: &str) {
        fake.events.borrow_mut().extend([
            Event::Span(start * SECOND, end * SECOND),
            Event::Final(text.into()),
        ]);
        take.poll().unwrap();
    }

    #[test]
    fn the_recording_and_the_subtitles_share_a_clock() {
        let folder = folder("clock");
        let fake = Fake::default();
        let mut take = take(&fake, Some(keep(&folder, true)));
        let second = vec![0.1; SECOND];
        // While it loads, and during the countdown.
        take.push(&second).unwrap();
        fake.events.borrow_mut().push(Event::Listening);
        take.poll().unwrap();
        take.push(&second).unwrap();
        assert_eq!(*fake.pushed.borrow(), 0);

        take.pause(false);
        for _ in 0..4 {
            take.push(&second).unwrap();
        }
        say(&mut take, &fake, 1, 3, "大家好，歡迎來到發佈會");
        take.pause(true);
        assert_eq!(*fake.cuts.borrow(), 1);
        take.push(&second).unwrap();
        take.pause(false);
        for _ in 0..8 {
            take.push(&second).unwrap();
        }
        say(&mut take, &fake, 4, 5, "講開又講今日好大雨呀");
        say(&mut take, &fake, 6, 8, "多謝大家嘅支持");
        say(&mut take, &fake, 9, 11, "多謝大家嘅支持");
        assert_eq!(*fake.pushed.borrow(), 12 * SECOND);

        let files = take.finish(|_| {}).unwrap();
        let [audio, spoken, script] = &files[..] else {
            panic!("{files:?}");
        };
        let seconds = |path: &Path| (fs::metadata(path).unwrap().len() - 44) / 32_000;
        assert_eq!(seconds(audio), 12, "without the pause");
        let spoken = fs::read_to_string(spoken).unwrap();
        assert!(spoken.starts_with("1\n00:00:01,000 --> 00:00:03,200\n大家好，歡迎來到發佈會"));
        assert!(spoken.contains("講開又講今日好大雨呀"));
        let script = fs::read_to_string(script).unwrap();
        // Without what was added and skipped, and with what was said twice.
        assert_eq!(
            script,
            "1\n00:00:01,000 --> 00:00:03,200\n大家好，歡迎來到發佈會。\n\n\
             2\n00:00:06,000 --> 00:00:08,200\n多謝大家的支持。\n\n\
             3\n00:00:09,000 --> 00:00:11,200\n多謝大家的支持。\n\n"
        );
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_film_alone_has_subtitles_of_the_same_name() {
        let folder = folder("film");
        let fake = Fake::default();
        let mut take = take(&fake, Some(keep(&folder, false)));
        fake.events.borrow_mut().push(Event::Listening);
        take.poll().unwrap();
        take.pause(false);
        let base = take.begin().unwrap().to_owned();
        take.push(&vec![0.1; SECOND]).unwrap();
        say(&mut take, &fake, 0, 1, "大家好，歡迎來到發佈會");
        let files = take.finish(|_| {}).unwrap();
        assert_eq!(files.len(), 2, "without a WAV: {files:?}");
        assert_eq!(files[0], base.with_extension("srt"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn nothing_is_kept_without_a_recording() {
        let fake = Fake::default();
        let mut take = take(&fake, None);
        fake.events.borrow_mut().push(Event::Listening);
        take.poll().unwrap();
        take.pause(false);
        take.push(&vec![0.1; SECOND]).unwrap();
        say(&mut take, &fake, 0, 1, "大家好，歡迎來到發佈會");
        assert_eq!(take.tracker.view().current, 1);
        assert!(take.recorder.is_none() && take.heard.words.is_empty());
        assert!(take.finish(|_| {}).unwrap().is_empty());
    }

    #[test]
    fn a_sentence_with_a_pause_in_it_is_one_subtitle() {
        let mut heard = Heard::default();
        let script = sentences(SCRIPT);
        let mut tracker = Tracker::new(&script, &[]).unwrap();
        for (start, end, text) in [(1.0, 2.0, "大家好"), (3.0, 4.0, "歡迎來到發佈會")] {
            heard.span = (start, end);
            heard.add(text, tracker.finish(text));
        }
        let lines = heard.script(&script);
        assert_eq!(lines.len(), 1);
        assert_eq!((lines[0].start, lines[0].end), (1.0, 4.2));
    }

    #[test]
    fn a_failure_keeps_the_translations_of_the_script() {
        let folder = folder("translation");
        let mut known = Translations::load(&folder, "en");
        known
            .texts
            .insert("多謝大家的支持。".into(), "Thank you.".into());
        replace(
            &Translations::path(&folder),
            &serde_json::to_vec(&known).unwrap(),
        )
        .unwrap();
        save_script(&folder, SCRIPT).unwrap();
        assert_eq!(script(&folder), SCRIPT);
        let texts = |language: &str| Translations::load(&folder, language).of(&sentences(SCRIPT));
        assert_eq!(texts("en"), ["", "", "Thank you."]);
        assert_eq!(texts("ja"), ["", "", ""]);
        let options = |other: &str| Options {
            other: other.into(),
            ..Options::default()
        };
        assert_eq!(untranslated(&folder, &options("en")), 2);
        assert_eq!(untranslated(&folder, &options("")), 0);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn documents_are_read_as_text() {
        let folder = folder("documents");
        let write = |name: &str, content: &[u8]| {
            let path = folder.join(name);
            fs::write(&path, content).unwrap();
            read_document(&path)
        };
        assert_eq!(
            write("a.txt", "\u{feff}第一句。\r\n第二句。\n".as_bytes()).unwrap(),
            "第一句。\n第二句。"
        );
        let page = "<meta charset=utf-8><p>第一句。</p><p><b>第二句。</b></p>";
        assert_eq!(
            write("b.html", page.as_bytes()).unwrap(),
            "第一句。\n第二句。"
        );
        assert!(write("c.txt", &[0xa4, 0xa4, 0xff]).is_err());
        fs::remove_dir_all(folder).unwrap();
    }
}
