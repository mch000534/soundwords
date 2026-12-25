use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

use anyhow::Result;
use serde::Serialize;

use crate::engine::SAMPLE_RATE;
use crate::voice_isolation::{self, VoiceIsolation};

/// Each step above 0 makes the microphone this much louder, in dB.
const BOOST: f32 = 4.0;
/// At -1, anything quieter than this is ignored, in dB below full scale. Each further step adds `RISE`.
const FLOOR: f32 = -50.0;
const RISE: f32 = 5.0;
/// The lowest leaves only a voice right at the microphone: others in the room easily reach -25 dB when the
/// Mac's input volume is high.
const LOWEST: i32 = -10;
const HIGHEST: i32 = 5;

/// The quietest sound that the level meter shows, in dB.
const QUIETEST: f32 = -60.0;

const BLOCK: usize = SAMPLE_RATE as usize / 100;
/// Kept from before the sound got loud enough, as words start softly.
const BEFORE: usize = 15 * BLOCK;
/// Kept after it was last loud enough. Shorter than the pause that ends a caption.
const AFTER: usize = 40 * BLOCK;

/// How sensitive the microphone is, whether macOS isolates the voice in it, and how loud it is right now. Clones share all of it, so that changes
/// reach recordings that are already running.
///
/// Speech recognition copes well with quiet voices, so making them quieter would not keep out those in the
/// background. Below 0, sounds under a certain level are silenced instead.
#[derive(Clone, Default)]
pub struct Sensitivity(Arc<Shared>);

#[derive(Default)]
struct Shared {
    step: AtomicI32,
    isolate: AtomicBool,
    /// The bits of the loudest sample since the last time someone asked.
    peak: AtomicU32,
}

/// Positions on the level meter, from 0 to 1.
#[derive(Serialize)]
pub struct Level {
    level: f32,
    /// Below this, sounds are ignored.
    floor: Option<f32>,
}

impl Sensitivity {
    pub fn set(&self, step: i32, isolate: bool) {
        self.0.isolate.store(isolate, Ordering::Relaxed);
        self.0
            .step
            .store(step.clamp(LOWEST, HIGHEST), Ordering::Relaxed);
    }

    /// The loudest it has been since the last call.
    pub fn level(&self) -> Level {
        let peak = f32::from_bits(self.0.peak.swap(0, Ordering::Relaxed));
        let position = |decibels: f32| (1.0 - decibels / QUIETEST).clamp(0.0, 1.0);
        Level {
            level: position(20.0 * peak.log10()),
            floor: self.floor().map(position),
        }
    }

    fn gain(&self) -> f32 {
        amplitude(BOOST * self.0.step.load(Ordering::Relaxed).max(0) as f32)
    }

    fn floor(&self) -> Option<f32> {
        let step = self.0.step.load(Ordering::Relaxed);
        (step < 0).then(|| FLOOR + RISE * (-step - 1) as f32)
    }
}

fn amplitude(decibels: f32) -> f32 {
    10f32.powf(decibels / 20.0)
}

/// Applies the sensitivity to one recording.
pub struct Filter {
    sensitivity: Sensitivity,
    isolation: Option<VoiceIsolation>,
    /// Not decided about yet, because what follows may be loud enough. Only used below 0.
    waiting: VecDeque<f32>,
    /// How much more to let through.
    open: usize,
}

impl Filter {
    pub fn new(sensitivity: Sensitivity) -> Self {
        Self {
            sensitivity,
            isolation: None,
            waiting: VecDeque::new(),
            open: 0,
        }
    }

    pub fn apply(&mut self, mut samples: Vec<f32>) -> Result<Vec<f32>> {
        // First, as it makes the difference between near and distant voices larger.
        if self.sensitivity.0.isolate.load(Ordering::Relaxed) {
            let isolation = match &mut self.isolation {
                Some(isolation) => isolation,
                none => none.insert(VoiceIsolation::open()?),
            };
            samples = isolation.apply(&samples)?;
        } else {
            self.isolation = None;
        }
        Ok(self.adjust(samples))
    }

    /// How late sounds come out right now, in samples.
    pub fn delay(&self) -> usize {
        let isolation = self
            .isolation
            .as_ref()
            .map_or(0, |_| voice_isolation::DELAY);
        isolation + self.waiting.len()
    }

    fn adjust(&mut self, mut samples: Vec<f32>) -> Vec<f32> {
        let gain = self.sensitivity.gain();
        if gain != 1.0 {
            for sample in &mut samples {
                *sample = (*sample * gain).clamp(-1.0, 1.0);
            }
        }
        // Positive floats are in the same order as their bits.
        self.sensitivity
            .0
            .peak
            .fetch_max(peak(&samples).to_bits(), Ordering::Relaxed);

        let Some(floor) = self.sensitivity.floor().map(amplitude) else {
            self.open = 0;
            if self.waiting.is_empty() {
                return samples;
            }
            let mut all: Vec<f32> = self.waiting.drain(..).collect();
            all.extend(samples);
            return all;
        };
        let mut result = Vec::with_capacity(samples.len());
        for block in samples.chunks(BLOCK) {
            self.waiting.extend(block);
            if peak(block) >= floor {
                self.open = self.waiting.len() + AFTER;
            }
            while self.waiting.len() > BEFORE {
                let sample = self.waiting.pop_front().unwrap_or_default();
                result.push(if self.open > 0 { sample } else { 0.0 });
                self.open = self.open.saturating_sub(1);
            }
        }
        result
    }
}

fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0, |peak, sample| sample.abs().max(peak))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(step: i32) -> Filter {
        let sensitivity = Sensitivity::default();
        sensitivity.set(step, false);
        Filter::new(sensitivity)
    }

    /// In the uneven portions that a microphone delivers.
    fn run(filter: &mut Filter, samples: &[f32]) -> Vec<f32> {
        samples
            .chunks(777)
            .flat_map(|chunk| filter.adjust(chunk.to_vec()))
            .collect()
    }

    #[test]
    fn nothing_changes_by_default() {
        let samples = vec![0.0001, -0.5, 1.0, 0.0];
        assert_eq!(filter(0).adjust(samples.clone()), samples);
    }

    #[test]
    fn higher_is_louder_without_overflowing() {
        let loud = filter(5).adjust(vec![0.01, -0.01, 0.9]);
        assert!((loud[0] - 0.1).abs() < 1e-4 && (loud[1] + 0.1).abs() < 1e-4);
        assert_eq!(loud[2], 1.0);
        assert_eq!(filter(99).adjust(vec![0.01]), filter(5).adjust(vec![0.01]));
    }

    #[test]
    fn lower_ignores_quiet_sounds_but_keeps_whole_words() {
        let second = SAMPLE_RATE as usize;
        let mut samples = vec![0.005; second];
        samples.extend(vec![0.3; second / 2]);
        samples.extend(vec![0.005; 2 * second]);
        let heard = run(&mut filter(-3), &samples);
        // What comes out is late by `BEFORE`, at most.
        assert!(samples.len() - heard.len() <= BEFORE);
        let first = heard.iter().position(|&sample| sample != 0.0).unwrap();
        let last = heard.iter().rposition(|&sample| sample != 0.0).unwrap();
        assert!(first.abs_diff(second - BEFORE) <= BLOCK, "{first}");
        assert!(last.abs_diff(second * 3 / 2 + AFTER) <= 2 * BLOCK, "{last}");
        assert_eq!(heard[first..last], samples[first..last]);
        assert!(
            run(&mut filter(-1), &samples)[..second / 2]
                .iter()
                .all(|&s| s == 0.005)
        );
    }

    #[test]
    fn the_lowest_leaves_only_a_voice_at_the_microphone() {
        let (background, voice) = (vec![0.3; 8000], vec![0.7; 8000]);
        let heard = |step, samples: &[f32]| {
            run(&mut filter(step), samples)
                .iter()
                .any(|&sample| sample != 0.0)
        };
        assert!(heard(-5, &background));
        assert!(!heard(-10, &background) && heard(-10, &voice));
        assert!(!heard(-99, &background) && heard(-99, &voice));
    }

    #[test]
    fn changes_reach_a_running_recording_without_losing_sound() {
        let mut filter = filter(-5);
        assert!(filter.adjust(vec![0.9; 800]).is_empty());
        assert_eq!(filter.delay(), 800);
        filter.sensitivity.set(0, false);
        assert_eq!(filter.adjust(vec![0.5; 800]).len(), 1600);
        assert_eq!(filter.adjust(vec![0.5; 800]).len(), 800);
    }

    #[test]
    fn the_meter_shows_the_loudest_sound_since_last_time() {
        let mut filter = filter(-1);
        filter.adjust(vec![0.1, -1.0]);
        filter.adjust(vec![0.2]);
        let level = filter.sensitivity.level();
        assert_eq!(level.level, 1.0);
        assert!((level.floor.unwrap() - 1.0 / 6.0).abs() < 1e-4);
        assert_eq!(filter.sensitivity.level().level, 0.0);
    }

    #[test]
    fn voice_isolation_can_be_switched_while_recording() {
        let mut filter = filter(0);
        let samples = vec![0.25; 800];
        assert_eq!(filter.apply(samples.clone()).unwrap(), samples);
        filter.sensitivity.set(0, true);
        let isolated = filter.apply(samples.clone()).unwrap();
        assert_eq!(isolated.len(), 800);
        assert_ne!(isolated, samples);
        assert_eq!(filter.delay(), voice_isolation::DELAY);
        filter.sensitivity.set(0, false);
        assert_eq!(filter.apply(samples.clone()).unwrap(), samples);
    }
}
