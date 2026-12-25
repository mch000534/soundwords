//! Ends the app without losing anything the user has not saved.

use std::ffi::{CString, c_char};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::app::{self, State};
use crate::language::t;
use crate::{captions, dictation, jobs, prompter};

unsafe extern "C" {
    fn watch_quit(allowed: extern "C" fn() -> bool);
    fn ask_to_save(
        question: *const c_char,
        explanation: *const c_char,
        save: *const c_char,
        discard: *const c_char,
        cancel: *const c_char,
    ) -> i32;
}

static APP: OnceLock<AppHandle> = OnceLock::new();

/// Has macOS ask before it ends the app.
pub fn watch(app: &AppHandle) {
    extern "C" fn answer() -> bool {
        APP.get().is_none_or(allowed)
    }
    if APP.set(app.clone()).is_ok() {
        unsafe { watch_quit(answer) }
    }
}

/// For the menu bar item, which macOS does not ask about.
pub fn quit(app: &AppHandle) {
    if allowed(app) {
        app.exit(0);
    }
}

/// Waits for the last caption, the recording files and the transcription to come to an end.
pub fn finish(app: &AppHandle) {
    const PATIENCE: Duration = Duration::from_secs(4);
    dictation::cancel(app);
    prompter::closed(app);
    captions::stop_and_wait(app, PATIENCE);
    app.state::<State>().jobs.stop_and_wait(PATIENCE);
}

/// Offers to save the transcripts that would be lost. Returns false if the user would rather stay.
fn allowed(app: &AppHandle) -> bool {
    static ASKING: AtomicBool = AtomicBool::new(false);
    let state = app.state::<State>();
    if !state.jobs.would_lose() {
        return true;
    }
    if ASKING.swap(true, Ordering::Relaxed) {
        return false;
    }
    let texts = [
        t(
            "有轉錄結果未儲存，要先儲存嗎？",
            "Save your transcripts before quitting?",
        ),
        t(
            "轉錄結果只留在記憶體，不儲存就會消失。",
            "They are only kept in memory, and are lost if you do not save them.",
        ),
        t("儲存…", "Save…"),
        t("不儲存", "Don’t Save"),
        t("取消", "Cancel"),
    ]
    .map(|text| CString::new(text).unwrap_or_default());
    let [question, explanation, save, discard, cancel] = texts.each_ref().map(|text| text.as_ptr());
    let quit = match unsafe { ask_to_save(question, explanation, save, discard, cancel) } {
        0 => {
            // What is still being translated can be saved as it is.
            state.jobs.stop_and_wait(Duration::from_secs(4));
            match jobs::choose_and_save(app) {
                Ok(_) => !state.jobs.would_lose(),
                Err(error) => {
                    app::notify_error(app, &error);
                    let _ = app::open_settings(app);
                    false
                }
            }
        }
        1 => true,
        _ => false,
    };
    ASKING.store(false, Ordering::Relaxed);
    quit
}
