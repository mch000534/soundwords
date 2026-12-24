//! Opens the app when the user logs in. macOS keeps whether it does, as the user can change that in System
//! Settings as well.

use std::ffi::{CStr, c_char, c_void};
use std::ptr;

use anyhow::{Result, anyhow, bail};
use tauri::{AppHandle, Manager};

use crate::app::State;
use crate::language::t;

unsafe extern "C" {
    fn login_item() -> i32;
    fn set_login_item(on: bool, reason: *mut *mut c_char) -> i32;
    fn open_login_items();
    fn opened_at_login() -> bool;
    fn free(pointer: *mut c_void);
}

const ON: i32 = 1;
const REFUSED: i32 = 2;

pub fn enabled() -> bool {
    unsafe { login_item() == ON }
}

/// Whether the user has not opened the app themselves. Only known during setup.
pub fn opened_app() -> bool {
    unsafe { opened_at_login() }
}

pub fn set(on: bool) -> Result<()> {
    let mut reason = ptr::null_mut();
    let state = unsafe { set_login_item(on, &mut reason) };
    let summary = t(
        "無法更改登入時自動打開",
        "Could not change whether the app opens at login",
    );
    if !reason.is_null() {
        let cause = unsafe { CStr::from_ptr(reason) }
            .to_string_lossy()
            .into_owned();
        unsafe { free(reason.cast()) };
        return Err(anyhow!(cause).context(summary));
    }
    if on && state == REFUSED {
        unsafe { open_login_items() };
        bail!(t(
            "請在剛打開的「系統設定 › 一般 › 登入項目」允許有聲有字",
            "Allow SoundWords in System Settings › General › Login Items, which has just opened"
        ));
    }
    Ok(())
}

/// Turns it on the first time the app runs, and never again, so that it stays off once the user turns it
/// off.
pub fn turn_on_once(app: &AppHandle) {
    let state = app.state::<State>();
    if state.settings().login_item_set || !installed() {
        return;
    }
    // Without it the app works as well, so a failure is not worth a message. The switch shows it.
    let refused = unsafe { login_item() } == REFUSED;
    if refused || set(true).is_ok() {
        let _ = state.update(|settings| settings.login_item_set = true);
    }
}

/// Whether the app is where it will still be next time. macOS runs an app that has not been moved out of
/// the downloads folder from a temporary place.
fn installed() -> bool {
    std::env::current_exe().is_ok_and(|path| {
        let path = path.to_string_lossy();
        path.contains(".app/Contents/MacOS/") && !path.contains("/AppTranslocation/")
    })
}
