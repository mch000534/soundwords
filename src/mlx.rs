//! Runs Qwen3-ASR models on the GPU with Apple's MLX, through the Swift package in `swift/mlx`.

use std::ffi::{CStr, CString, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

use anyhow::{Result, anyhow};

unsafe extern "C" {
    fn qwen_mlx_load(
        folder: *const c_char,
        metal: *const c_char,
        failure: *mut *mut c_char,
    ) -> *mut c_void;
    fn qwen_mlx_transcribe(
        handle: *mut c_void,
        samples: *const f32,
        count: isize,
        failure: *mut *mut c_char,
    ) -> *mut c_char;
    fn qwen_mlx_free(handle: *mut c_void);
    fn free(pointer: *mut c_void);
}

/// Takes ownership of a string made by Swift.
fn take(text: *mut c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    let copy = unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned();
    unsafe { free(text.cast()) };
    copy
}

/// A loaded model. MLX ties its work to a thread, so load and use it on the same one.
pub struct Mlx(*mut c_void);

impl Mlx {
    pub fn load(folder: &Path, metal: &Path) -> Result<Self> {
        let folder = CString::new(folder.as_os_str().as_bytes())?;
        let metal = CString::new(metal.as_os_str().as_bytes())?;
        let mut failure = ptr::null_mut();
        let handle = unsafe { qwen_mlx_load(folder.as_ptr(), metal.as_ptr(), &mut failure) };
        if handle.is_null() {
            return Err(anyhow!(take(failure)));
        }
        Ok(Self(handle))
    }

    /// Returns what was said in 16 kHz mono audio.
    pub fn transcribe(&self, samples: &[f32]) -> Result<String> {
        let mut failure = ptr::null_mut();
        let text = unsafe {
            qwen_mlx_transcribe(
                self.0,
                samples.as_ptr(),
                samples.len() as isize,
                &mut failure,
            )
        };
        if text.is_null() {
            return Err(anyhow!(take(failure)));
        }
        Ok(take(text))
    }
}

impl Drop for Mlx {
    fn drop(&mut self) {
        unsafe { qwen_mlx_free(self.0) }
    }
}
