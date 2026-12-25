//! macOS's own voice isolation, through `swift/VoiceIsolation.swift`.

use std::ffi::c_void;

use anyhow::{Result, ensure};

use crate::engine::SAMPLE_RATE;
use crate::language::t;

unsafe extern "C" {
    fn voice_isolation_open(rate: f64, status: *mut i32) -> *mut c_void;
    fn voice_isolation_process(
        handle: *mut c_void,
        samples: *const f32,
        result: *mut f32,
        count: isize,
    ) -> i32;
    fn voice_isolation_close(handle: *mut c_void);
}

/// How late the result is, in samples.
pub const DELAY: usize = SAMPLE_RATE as usize * 60 / 1000;

/// Takes noise and reverberation out of 16 kHz mono audio. It cannot tell people apart: someone further
/// away only gets quieter.
pub struct VoiceIsolation(*mut c_void);

fn check(status: i32) -> Result<()> {
    ensure!(
        status == 0,
        "{}{status}",
        t(
            "語音隔離無法運作，請在設定關閉它。錯誤代碼：",
            "Voice isolation does not work. Turn it off in Settings. Error code: "
        )
    );
    Ok(())
}

impl VoiceIsolation {
    pub fn open() -> Result<Self> {
        let mut status = 0;
        let handle = unsafe { voice_isolation_open(SAMPLE_RATE.into(), &mut status) };
        if handle.is_null() {
            check(if status == 0 { -1 } else { status })?;
        }
        Ok(Self(handle))
    }

    /// Returns as many samples as it is given, but late by about `DELAY`.
    pub fn apply(&mut self, samples: &[f32]) -> Result<Vec<f32>> {
        let mut result = vec![0.0; samples.len()];
        check(unsafe {
            voice_isolation_process(
                self.0,
                samples.as_ptr(),
                result.as_mut_ptr(),
                samples.len() as isize,
            )
        })?;
        Ok(result)
    }
}

impl Drop for VoiceIsolation {
    fn drop(&mut self) {
        unsafe { voice_isolation_close(self.0) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_taken_out() {
        let mut isolation = VoiceIsolation::open().unwrap();
        // A xorshift generator, for noise that is the same every time.
        let mut state = 1u32;
        let noise: Vec<f32> = (0..2 * SAMPLE_RATE)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                (state as f32 / u32::MAX as f32 - 0.5) * 0.1
            })
            .collect();
        // In uneven portions, including one that is larger than macOS takes at once.
        let mut heard = isolation.apply(&noise[..5000]).unwrap();
        for portion in noise[5000..].chunks(777) {
            heard.extend(isolation.apply(portion).unwrap());
        }
        assert!(isolation.apply(&[]).unwrap().is_empty());
        assert_eq!(heard.len(), noise.len());
        let power = |samples: &[f32]| samples.iter().map(|sample| sample * sample).sum::<f32>();
        let second = SAMPLE_RATE as usize;
        assert!(power(&heard[second..]) < power(&noise[second..]) / 100.0);
    }
}
