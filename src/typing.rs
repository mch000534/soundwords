//! Puts text at the cursor of whichever app the user is in, through `swift/TextInput.swift`.

use std::ffi::{CStr, CString, c_char};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Result, bail};

use crate::language::t;

unsafe extern "C" {
    fn text_input_allowed(ask: bool) -> bool;
    fn text_input_secret() -> bool;
    fn text_input_app() -> i32;
    fn text_input_untouched() -> f64;
    fn text_input_selection(app: i32, copy: bool) -> *mut c_char;
    fn text_input_free(text: *mut c_char);
    fn text_input_copy(text: *const c_char);
    fn text_input_paste(text: *const c_char, app: i32) -> i32;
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
        "語音輸入需要權限，請到「系統設定 › 私隱與保安 › 輔助使用」開啟即時字幕",
        "Voice input needs permission. Turn this app on in System Settings › Privacy & Security › Accessibility.",
    )
}

pub fn password_field() -> &'static str {
    t(
        "密碼欄不能使用語音輸入",
        "Voice input does not work in password fields",
    )
}

/// Pastes the text and restores the clipboard. Takes up to a few seconds, during which the main
/// thread has to be free.
pub fn insert(text: &str, app: i32) -> Result<()> {
    let _guard = CLIPBOARD.lock().unwrap();
    match unsafe { text_input_paste(c_string(text).as_ptr(), app) } {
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
        _ => bail!(t(
            "游標不在文字欄，文字未有輸入，可在設定的「最近輸入」複製",
            "The cursor is not in a text field, so nothing was typed. Copy the text from Recent in Settings."
        )),
    }
}
