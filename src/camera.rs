//! Films with a camera and a microphone, through `swift/Camera.swift`.

use std::ffi::{CStr, CString, c_char, c_void};
use std::fs::{self, Permissions};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::ptr;

use anyhow::{Context, Error, Result, bail, ensure};
use serde::Serialize;

use crate::language::t;

type Failed = extern "C" fn(*mut c_void, *const c_char);

unsafe extern "C" {
    fn camera_access() -> bool;
    fn camera_list(
        context: *mut c_void,
        found: extern "C" fn(*mut c_void, *const c_char, *const c_char),
    );
    fn camera_open(
        id: *const c_char,
        microphone: *const c_char,
        context: *mut c_void,
        failed: Failed,
        refusal: *mut i32,
    ) -> *mut c_void;
    fn camera_window(window: *mut c_void);
    fn camera_show(handle: *mut c_void, on: bool);
    fn camera_start(handle: *mut c_void, path: *const c_char) -> bool;
    fn camera_roll(handle: *mut c_void, on: bool);
    fn camera_finish(handle: *mut c_void) -> bool;
    fn camera_close(handle: *mut c_void);
}

#[derive(Debug, Serialize)]
pub struct Device {
    id: String,
    name: String,
}

fn text(pointer: *const c_char) -> String {
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned()
}

/// The cameras of this Mac, and iPhones nearby.
pub fn devices() -> Vec<Device> {
    extern "C" fn found(context: *mut c_void, id: *const c_char, name: *const c_char) {
        let devices = unsafe { &mut *context.cast::<Vec<Device>>() };
        devices.push(Device {
            id: text(id),
            name: text(name),
        });
    }
    let mut devices: Vec<Device> = Vec::new();
    unsafe { camera_list((&raw mut devices).cast(), found) };
    devices
}

/// Shows the macOS permission prompt if needed and waits for the answer.
pub fn request() -> bool {
    unsafe { camera_access() }
}

/// The window that previews belong in, an `NSWindow`.
pub fn set_window(window: *mut c_void) {
    unsafe { camera_window(window) }
}

/// Is told why the camera stopped, on a thread that must not wait for the camera.
type Listener = Box<dyn FnMut(String) + Send>;

extern "C" fn on_failure(context: *mut c_void, reason: *const c_char) {
    let listener = unsafe { &mut *context.cast::<Listener>() };
    listener(text(reason));
}

/// A camera that is on.
pub struct Camera {
    handle: *mut c_void,
    listener: *mut Listener,
    film: Option<PathBuf>,
}

// The Swift side has a queue of its own for everything that changes.
unsafe impl Send for Camera {}

impl Camera {
    /// Turns a camera on, or the default one, and waits for a picture. `microphone` is the ID that `cpal`
    /// has for it.
    pub fn open(
        id: &str,
        microphone: Option<&str>,
        failed: impl FnMut(String) + Send + 'static,
    ) -> Result<Self> {
        let id = (!id.is_empty()).then(|| CString::new(id)).transpose()?;
        // Both use the one of Core Audio, before which `cpal` puts the name of that.
        let microphone = microphone
            .map(|id| CString::new(id.split_once(':').map_or(id, |(_, id)| id)))
            .transpose()?;
        let pointer = |text: &Option<CString>| text.as_ref().map_or(ptr::null(), |id| id.as_ptr());
        let listener: *mut Listener = Box::into_raw(Box::new(Box::new(failed)));
        let mut refusal = 0;
        let handle = unsafe {
            camera_open(
                pointer(&id),
                pointer(&microphone),
                listener.cast(),
                on_failure,
                &mut refusal,
            )
        };
        if handle.is_null() {
            drop(unsafe { Box::from_raw(listener) });
            bail!(match refusal {
                1 => t(
                    "找不到所選的鏡頭，請在「顯示與錄製」選另一個",
                    "The camera was not found. Choose another one under Display & Recording.",
                ),
                3 => t(
                    "錄影用不到所選的咪高峰，請在設定的「聲音與辨識」選另一個",
                    "The microphone cannot be used for the video. Choose another one under Sound & Recognition in Settings.",
                ),
                4 => t(
                    "鏡頭沒有畫面，請檢查鏡頭或換另一個",
                    "The camera gives no picture. Check it or choose another one.",
                ),
                _ => t(
                    "無法使用這個鏡頭，請換另一個",
                    "This camera cannot be used. Choose another one.",
                ),
            });
        }
        Ok(Self {
            handle,
            listener,
            film: None,
        })
    }

    /// Shows what it sees in the window, or stops doing so.
    pub fn show(&self, on: bool) {
        unsafe { camera_show(self.handle, on) }
    }

    pub fn filming(&self) -> bool {
        self.film.is_some()
    }

    /// Goes on filming, to this file if it is the first time, or pauses.
    pub fn roll(&mut self, on: bool, path: &Path) -> Result<()> {
        if on && self.film.is_none() {
            let name = CString::new(path.as_os_str().as_bytes())?;
            ensure!(
                unsafe { camera_start(self.handle, name.as_ptr()) },
                t("無法建立影片檔案", "Could not create the video file")
            );
            keep_private(path);
            self.film = Some(path.to_owned());
        }
        unsafe { camera_roll(self.handle, on) }
        Ok(())
    }

    /// Finishes the film. Returns where it is, if anything was filmed, and whether all of it is there.
    pub fn finish(&mut self) -> (Option<PathBuf>, Result<()>) {
        let Some(film) = self.film.take() else {
            return (None, Ok(()));
        };
        let whole = unsafe { camera_finish(self.handle) };
        keep_private(&film);
        // It is gone if there was nothing in it, and still good up to a few seconds ago after a failure.
        let size = fs::metadata(&film).map_or(0, |file| file.len());
        match (whole, size) {
            (true, _) => (Some(film), Ok(())),
            (false, 0) => (None, Ok(())),
            (false, _) => {
                let problem = Error::msg(incomplete(&film));
                (Some(film), Err(problem))
            }
        }
    }
}

fn incomplete(film: &Path) -> String {
    let name = film.file_name().unwrap_or_default().to_string_lossy();
    format!(
        "{}{name}",
        t(
            "影片未能完整儲存，最後幾秒可能遺失：",
            "The video could not be saved completely, and may lack the last seconds: "
        )
    )
}

/// Only for this user. Some external disks have no permissions at all.
fn keep_private(path: &Path) {
    let _ = fs::set_permissions(path, Permissions::from_mode(0o600));
}

impl Drop for Camera {
    fn drop(&mut self) {
        let _ = self.finish();
        // The listener is not called any more once this returns.
        unsafe {
            camera_close(self.handle);
            drop(Box::from_raw(self.listener));
        }
    }
}

/// Asks for what filming needs.
pub fn ensure_allowed() -> Result<()> {
    request().then_some(()).context(t(
        "未獲准使用鏡頭，請到「系統設定 › 私隱與保安 › 相機」開啟",
        "Camera access is off. Turn it on in System Settings › Privacy & Security › Camera.",
    ))
}
