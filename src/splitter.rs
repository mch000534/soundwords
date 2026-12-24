use std::path::Path;

use anyhow::{Context, Result};
use sherpa_onnx::{VadModelConfig, VoiceActivityDetector};

use crate::engine::SAMPLE_RATE;
use crate::language::t;

const SECOND: usize = SAMPLE_RATE as usize;
const WINDOW: usize = 512;
/// Audio kept from before speech is detected, so first syllables are not clipped.
const PRE_ROLL: usize = SECOND / 2;
/// How long the detector takes to notice a voice.
const DELAY: usize = SECOND * 15 / 100;
/// Silence that ends a caption.
const PAUSE: usize = SECOND * 6 / 10;
/// Nonstop speech is split once it runs this long.
const LONGEST: usize = SECOND * 8;

/// Listens for where one caption should end and the next begin.
pub struct Splitter {
    vad: VoiceActivityDetector,
    pending: Vec<f32>,
    audio: Vec<f32>,
    /// End of the last voice heard in `audio`; 0 before anyone speaks.
    voiced: usize,
    /// Where in `audio` that voice began, about.
    began: usize,
    /// Samples that came before `audio`.
    passed: usize,
}

impl Splitter {
    pub fn new(model: &Path) -> Result<Self> {
        let mut config = VadModelConfig {
            sample_rate: SAMPLE_RATE,
            ..Default::default()
        };
        config.silero_vad.model = Some(model.to_string_lossy().into_owned());
        config.silero_vad.threshold = 0.5;
        config.silero_vad.min_silence_duration = 0.1;
        config.silero_vad.min_speech_duration = 0.1;
        config.silero_vad.max_speech_duration = 60.0;
        config.silero_vad.window_size = WINDOW as i32;
        let vad = VoiceActivityDetector::create(&config, 60.0).context(t(
            "無法載入語音偵測模型",
            "Could not load the voice detection model",
        ))?;
        Ok(Self {
            vad,
            pending: Vec::new(),
            audio: Vec::new(),
            voiced: 0,
            began: 0,
            passed: 0,
        })
    }

    pub fn push(&mut self, samples: &[f32]) {
        self.pending.extend_from_slice(samples);
        while self.pending.len() >= WINDOW {
            let window: Vec<f32> = self.pending.drain(..WINDOW).collect();
            self.vad.accept_waveform(&window);
            while !self.vad.is_empty() {
                self.vad.pop();
            }
            self.audio.extend_from_slice(&window);
            if self.vad.detected() {
                if self.voiced == 0 {
                    self.began = self.audio.len().saturating_sub(DELAY);
                }
                self.voiced = self.audio.len();
            } else if self.voiced == 0 && self.audio.len() > PRE_ROLL {
                self.drop_audio(self.audio.len() - PRE_ROLL);
            }
        }
    }

    /// The speaker has stopped.
    pub fn paused(&self) -> bool {
        self.voiced > 0 && self.silence() >= PAUSE
    }

    /// The speaker has gone on for too long; returns the best place to split `audio`.
    pub fn overrun(&self) -> Option<usize> {
        (self.voiced > 0 && self.audio.len() > LONGEST).then(|| quietest(&self.audio))
    }

    /// The speaker is between two words right now, in a caption long enough to end there.
    /// The longer the caption, the shorter the gap it settles for.
    pub fn lull(&self) -> bool {
        let gap = match self.audio.len() / SECOND {
            0..5 => return false,
            5..8 => SECOND * 3 / 10,
            8..11 => SECOND * 16 / 100,
            11..14 => SECOND / 10,
            _ => SECOND * 6 / 100,
        };
        let latest = |length: usize| &self.audio[self.audio.len() - length..];
        self.voiced > 0 && power(latest(gap)) < power(latest(3 * SECOND)) * 0.2
    }

    pub fn audio(&self) -> &[f32] {
        &self.audio
    }

    pub fn voiced(&self) -> usize {
        self.voiced
    }

    pub fn silence(&self) -> usize {
        self.audio.len() - self.voiced
    }

    /// Whether someone has been speaking since more than this many samples ago.
    pub fn under_way(&self, early: usize) -> bool {
        self.voiced > 0 && self.audio.len() > PRE_ROLL + early
    }

    /// Starts the next caption at this offset into `audio`.
    pub fn split(&mut self, offset: usize) {
        self.voiced = self.voiced.saturating_sub(offset);
        self.began = self.began.saturating_sub(offset);
        self.drop_audio(offset);
    }

    fn drop_audio(&mut self, count: usize) {
        self.audio.drain(..count);
        self.passed += count;
    }

    /// When the voice in `audio` up to `end` began and ended, in samples since the start.
    pub fn span(&self, end: usize) -> (usize, usize) {
        let voiced = self.voiced.min(end);
        (self.passed + self.began.min(voiced), self.passed + voiced)
    }

    /// Forgets sounds that turned out not to contain any words.
    pub fn discard_noise(&mut self) {
        if self.voiced > 0 && (self.silence() > SECOND || self.audio.len() > LONGEST) {
            self.voiced = 0;
            self.drop_audio(self.audio.len() - PRE_ROLL);
        }
    }
}

fn power(audio: &[f32]) -> f32 {
    audio.iter().map(|sample| sample * sample).sum::<f32>() / audio.len() as f32
}

/// Finds the middle of the quietest fifth of a second, away from both ends.
fn quietest(audio: &[f32]) -> usize {
    const HOP: usize = SECOND / 50;
    const HOPS: usize = 10;
    let energy: Vec<f32> = audio
        .as_chunks::<HOP>()
        .0
        .iter()
        .map(|hop| power(hop))
        .collect();
    let (first, last) = (3 * SECOND / HOP, energy.len() - SECOND / HOP - HOPS);
    let loudness = |at: &usize| energy[*at..at + HOPS].iter().sum::<f32>();
    let best = (first..last)
        .min_by(|a, b| loudness(a).total_cmp(&loudness(b)))
        .unwrap_or(first);
    (best + HOPS / 2) * HOP
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonstop_speech_splits_at_its_quietest_moment() {
        let mut audio: Vec<f32> = (0..9 * SECOND)
            .map(|i| (i as f32 * 0.3).sin() * 0.5)
            .collect();
        audio[5 * SECOND..5 * SECOND + SECOND / 4].fill(0.01);
        let cut = quietest(&audio) as f32 / SECOND as f32;
        assert!((5.0..5.25).contains(&cut), "cut at {cut}");
    }

    #[test]
    fn silence_at_the_edges_is_not_a_split_point() {
        let mut audio: Vec<f32> = (0..9 * SECOND)
            .map(|i| (i as f32 * 0.3).sin() * 0.5)
            .collect();
        audio[..SECOND].fill(0.0);
        audio[17 * SECOND / 2..].fill(0.0);
        let cut = quietest(&audio) as f32 / SECOND as f32;
        assert!((3.0..8.0).contains(&cut), "cut at {cut}");
    }
}
