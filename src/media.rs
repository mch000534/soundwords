//! Reads the sound of audio and video files, through `swift/MediaFile.swift`.

use std::ffi::{CStr, CString, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

use anyhow::{Result, anyhow};

use crate::language::t;

unsafe extern "C" {
    fn media_open(
        path: *const c_char,
        duration: *mut f64,
        problem: *mut i32,
        reason: *mut *mut c_char,
    ) -> *mut c_void;
    fn media_read(
        handle: *mut c_void,
        samples: *mut f32,
        capacity: isize,
        reason: *mut *mut c_char,
    ) -> isize;
    fn media_close(handle: *mut c_void);
    fn free(pointer: *mut c_void);
}

fn explain(summary: &'static str, reason: *mut c_char) -> anyhow::Error {
    if reason.is_null() {
        return anyhow!(summary);
    }
    let cause = unsafe { CStr::from_ptr(reason) }
        .to_string_lossy()
        .into_owned();
    unsafe { free(reason.cast()) };
    if cause.is_empty() {
        anyhow!(summary)
    } else {
        anyhow!(cause).context(summary)
    }
}

pub struct Media {
    handle: *mut c_void,
    /// In seconds.
    pub duration: f64,
}

impl Media {
    /// Blocks, so never call it on the main thread.
    pub fn open(path: &Path) -> Result<Self> {
        let path = CString::new(path.as_os_str().as_bytes())?;
        let (mut duration, mut problem, mut reason) = (0.0, 0, ptr::null_mut());
        let handle = unsafe { media_open(path.as_ptr(), &mut duration, &mut problem, &mut reason) };
        if handle.is_null() {
            let summary = match problem {
                2 => t("這個檔案沒有聲音", "This file has no sound"),
                3 => t(
                    "這個檔案有版權保護，無法讀取",
                    "This file is copy-protected and cannot be read",
                ),
                _ => t(
                    "無法讀取這個檔案。支援 WAV、MP3、M4A、MP4、MOV 等 macOS 能播放的格式",
                    "Could not read this file. Formats that macOS can play are supported, such as WAV, MP3, M4A, MP4 and MOV",
                ),
            };
            return Err(explain(summary, reason));
        }
        Ok(Self { handle, duration })
    }

    /// Replaces `samples` with the next ones, at most `count`, in 16 kHz mono. None are left at the end.
    pub fn read(&mut self, samples: &mut Vec<f32>, count: usize) -> Result<()> {
        samples.resize(count, 0.0);
        let mut reason = ptr::null_mut();
        let read = unsafe {
            media_read(
                self.handle,
                samples.as_mut_ptr(),
                count as isize,
                &mut reason,
            )
        };
        match usize::try_from(read) {
            Ok(read) => samples.truncate(read),
            Err(_) => {
                return Err(explain(
                    t(
                        "檔案已損壞，無法讀完",
                        "The file is damaged and could not be read to the end",
                    ),
                    reason,
                ));
            }
        }
        Ok(())
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        unsafe { media_close(self.handle) }
    }
}
