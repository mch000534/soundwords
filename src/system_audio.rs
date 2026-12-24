//! Records what the Mac is playing, through `swift/SystemAudio.swift`.

use std::ffi::c_void;
use std::slice;

use anyhow::{Result, bail};

use crate::language::t;

type Callback = extern "C" fn(*mut c_void, *const f32, isize);

unsafe extern "C" {
    fn system_audio_start(
        context: *mut c_void,
        callback: Callback,
        rate: *mut f64,
        status: *mut i32,
    ) -> *mut c_void;
    fn system_audio_stop(handle: *mut c_void);
}

/// Receives mono samples, or `None` when the recording has to be opened again.
type Listener = Box<dyn FnMut(Option<&[f32]>) + Send>;

extern "C" fn on_samples(context: *mut c_void, samples: *const f32, count: isize) {
    let listener = unsafe { &mut *context.cast::<Listener>() };
    match usize::try_from(count) {
        Ok(count) => listener(Some(unsafe { slice::from_raw_parts(samples, count) })),
        Err(_) => listener(None),
    }
}

pub struct SystemAudio {
    handle: *mut c_void,
    listener: *mut Listener,
    pub rate: i32,
}

impl SystemAudio {
    pub fn start(listener: impl FnMut(Option<&[f32]>) + Send + 'static) -> Result<Self> {
        let listener: *mut Listener = Box::into_raw(Box::new(Box::new(listener)));
        let (mut rate, mut status) = (0.0, 0);
        let handle =
            unsafe { system_audio_start(listener.cast(), on_samples, &mut rate, &mut status) };
        if handle.is_null() {
            drop(unsafe { Box::from_raw(listener) });
            bail!(
                "{}{status}",
                t(
                    "無法收錄電腦播放的聲音，錯誤代碼：",
                    "Could not capture this computer's audio, error code: "
                )
            );
        }
        Ok(Self {
            handle,
            listener,
            rate: rate as i32,
        })
    }
}

impl Drop for SystemAudio {
    fn drop(&mut self) {
        // The listener is not called any more once this returns.
        unsafe {
            system_audio_stop(self.handle);
            drop(Box::from_raw(self.listener));
        }
    }
}
