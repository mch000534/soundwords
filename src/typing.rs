//! Puts text at the cursor of whichever app the user is in, through `swift/TextInput.swift`,
//! `swift/ControlKey.swift` and `swift/CursorBadge.swift`.

use std::ffi::{CStr, CString, c_char};
use std::ptr;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Result, bail};
use tauri::AppHandle;

use crate::language::t;

unsafe extern "C" {
    fn text_input_allowed(ask: bool) -> bool;
    fn text_input_secret() -> bool;
    fn text_input_app() -> i32;
    fn text_input_untouched() -> f64;
    fn text_input_selection(app: i32, copy: bool) -> *mut c_char;
    fn text_input_free(text: *mut c_char);
    fn text_input_copy(text: *const c_char);
    fn text_input_precedes(text: *const c_char, app: i32) -> bool;
    fn text_input_paste(text: *const c_char, app: i32, old: *const c_char) -> i32;
    fn control_key_watch(on: bool, report: extern "C" fn(i32));
    fn cursor_badge_show(
        state: i32,
        title: *const c_char,
        hint: *const c_char,
        text: *const c_char,
    );
}

/// Held while the clipboard is borrowed. Otherwise, a second borrower would take the first one's text for
/// the user's.
static CLIPBOARD: Mutex<()> = Mutex::new(());

/// Whether macOS lets the app type into others; can show the user where to turn that on.
pub fn allowed(ask: bool) -> bool {
    unsafe { text_input_allowed(ask) }
}

/// Whether the cursor is in a password field.
pub fn secret() -> bool {
    unsafe { text_input_secret() }
}

/// Process of the app the user is in.
pub fn current_app() -> i32 {
    unsafe { text_input_app() }
}

/// How long ago the user last pressed a key or clicked.
pub fn untouched() -> Duration {
    Duration::try_from_secs_f64(unsafe { text_input_untouched() }).unwrap_or(Duration::MAX)
}

/// The text that is selected in the app the user is in. With `copy`, has the app copy it if that is the
/// only way to get it, and restores the clipboard; the main thread has to be free meanwhile.
pub fn selection(app: i32, copy: bool) -> Option<String> {
    let _guard = CLIPBOARD.lock().unwrap();
    let text = unsafe { text_input_selection(app, copy) };
    if text.is_null() {
        return None;
    }
    let selection = unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned();
    unsafe { text_input_free(text) };
    Some(selection).filter(|text| !text.trim().is_empty())
}

fn c_string(text: &str) -> CString {
    CString::new(text.replace('\0', "")).expect("has no NUL")
}

pub fn copy(text: &str) {
    unsafe { text_input_copy(c_string(text).as_ptr()) }
}

pub fn not_allowed() -> &'static str {
    t(
        "語音輸入需要權限，請到「系統設定 › 私隱與保安 › 輔助使用」開啟有聲有字",
        "Voice input needs permission. Turn this app on in System Settings › Privacy & Security › Accessibility.",
    )
}

pub fn password_field() -> &'static str {
    t(
        "密碼欄不能使用語音輸入",
        "Voice input does not work in password fields",
    )
}

/// What the user does with the Control key alone, in any app.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Control {
    Tapped,
    Held,
    LetGo,
    /// Another key followed while it was held, so that it was a shortcut after all.
    Abandoned,
}

type Report = fn(&AppHandle, Control);

/// Calls `report` on the main thread each time the user uses the Control key alone, until turned off. It
/// starts as soon as macOS lets the app type into others.
pub fn watch_control(app: &AppHandle, on: bool, report: Report) {
    static REPORT: OnceLock<(AppHandle, Report)> = OnceLock::new();
    extern "C" fn forward(gesture: i32) {
        let gesture = match gesture {
            0 => Control::Tapped,
            1 => Control::Held,
            2 => Control::LetGo,
            _ => Control::Abandoned,
        };
        if let Some((app, report)) = REPORT.get() {
            report(app, gesture);
        }
    }
    REPORT.get_or_init(|| (app.clone(), report));
    unsafe { control_key_watch(on, forward) }
}

/// The icon next to the text cursor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Badge {
    Hidden,
    Listening,
    Thinking,
}

/// Shows the icon followed by the status, and `text` below that. Without a title, shows just the icon.
pub fn show_badge(badge: Badge, title: &str, hint: &str, text: &str) {
    let [title, hint, text] = [title, hint, text].map(c_string);
    unsafe { cursor_badge_show(badge as i32, title.as_ptr(), hint.as_ptr(), text.as_ptr()) }
}

pub fn hide_badge() {
    show_badge(Badge::Hidden, "", "", "");
}

/// Whether the text is right before the cursor, where `replace` can change it.
pub fn precedes(text: &str, app: i32) -> bool {
    unsafe { text_input_precedes(c_string(text).as_ptr(), app) }
}

/// Pastes the text and restores the clipboard. Takes up to a few seconds, during which the main
/// thread has to be free.
pub fn insert(text: &str, app: i32) -> Result<()> {
    paste(text, app, None)
}

/// Like `insert`, but in place of `old`, which has to be right before the cursor.
pub fn replace(old: &str, text: &str, app: i32) -> Result<()> {
    paste(text, app, Some(old))
}

fn paste(text: &str, app: i32, old: Option<&str>) -> Result<()> {
    let _guard = CLIPBOARD.lock().unwrap();
    let (text, old) = (c_string(text), old.map(c_string));
    let old = old.as_ref().map_or(ptr::null(), |old| old.as_ptr());
    match unsafe { text_input_paste(text.as_ptr(), app, old) } {
        0 => Ok(()),
        1 => bail!(not_allowed()),
        2 => bail!(password_field()),
        3 => bail!(t(
            "你已轉到另一個 App，文字未有輸入，可在設定的「最近輸入」複製",
            "You switched to another app, so nothing was typed. Copy the text from Recent in Settings."
        )),
        4 => bail!(t(
            "macOS 不允許讀取剪貼簿，文字未有輸入，可在設定的「最近輸入」複製",
            "macOS does not allow reading the clipboard, so nothing was typed. Copy the text from Recent in Settings."
        )),
        6 => bail!(t(
            "游標前的文字已改變，修改未有輸入，可在設定的「最近輸入」複製",
            "The text before the cursor has changed, so the new version was not typed. Copy it from Recent in Settings."
        )),
        _ => bail!(t(
            "游標不在文字欄，文字未有輸入，可在設定的「最近輸入」複製",
            "The cursor is not in a text field, so nothing was typed. Copy the text from Recent in Settings."
        )),
    }
}
