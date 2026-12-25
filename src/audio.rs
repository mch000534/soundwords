use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Error, ErrorKind, SampleFormat};
use serde::{Deserialize, Serialize};
use sherpa_onnx::LinearResampler;

use crate::engine::SAMPLE_RATE;
use crate::language::t;
use crate::sensitivity::{Filter, Sensitivity};
use crate::system_audio::SystemAudio;

#[derive(Serialize)]
pub struct Microphone {
    id: String,
    name: String,
}

pub fn microphones() -> Vec<Microphone> {
    let Ok(devices) = cpal::default_host().input_devices() else {
        return Vec::new();
    };
    devices
        .filter_map(|device| {
            Some(Microphone {
                id: device.id().ok()?.to_string(),
                name: device.description().ok()?.name().to_owned(),
            })
        })
        .collect()
}

enum Signal {
    Samples(Vec<f32>),
    Invalidated,
    Gone,
}

/// Down-mixes interleaved frames to mono. Most devices offer f32, but virtual and
/// older devices can report an integer format instead.
pub fn mix_f32(data: &[f32], channels: usize) -> Vec<f32> {
    data.chunks(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect()
}

pub fn mix_i16(data: &[i16], channels: usize) -> Vec<f32> {
    data.chunks(channels)
        .map(|frame| {
            frame
                .iter()
                .map(|&sample| sample as f32 / i16::MAX as f32)
                .sum::<f32>()
                / channels as f32
        })
        .collect()
}

pub fn mix_u16(data: &[u16], channels: usize) -> Vec<f32> {
    data.chunks(channels)
        .map(|frame| {
            frame
                .iter()
                .map(|&sample| (sample as f32 - 32_768.0) / 32_768.0)
                .sum::<f32>()
                / channels as f32
        })
        .collect()
}

fn send(sender: &Sender<Signal>, mono: Vec<f32>) {
    if !mono.is_empty() {
        let _ = sender.send(Signal::Samples(mono));
    }
}

fn forward_error(sender: &Sender<Signal>, error: Error) {
    match error.kind() {
        ErrorKind::StreamInvalidated => _ = sender.send(Signal::Invalidated),
        ErrorKind::DeviceNotAvailable | ErrorKind::PermissionDenied => {
            _ = sender.send(Signal::Gone)
        }
        _ => eprintln!("audio: {error}"),
    }
}

/// What the captions are made from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    #[default]
    Microphone,
    /// Whatever this Mac is playing.
    System,
    Both,
}

enum Stream {
    Microphone(#[allow(dead_code)] cpal::Stream),
    System(#[allow(dead_code)] SystemAudio),
}

/// One source, as 16 kHz mono.
struct Input {
    signals: Receiver<Signal>,
    resampler: Option<LinearResampler>,
    _stream: Stream,
}

impl Input {
    fn new(signals: Receiver<Signal>, rate: i32, stream: Stream) -> Result<Self> {
        let resampler = if rate == SAMPLE_RATE {
            None
        } else {
            Some(LinearResampler::create(rate, SAMPLE_RATE).context(t(
                "無法轉換聲音的取樣率",
                "Could not convert the audio's sample rate",
            ))?)
        };
        Ok(Self {
            signals,
            resampler,
            _stream: stream,
        })
    }

    fn microphone(device: Option<&str>) -> Result<Self> {
        let host = cpal::default_host();
        let input = match device {
            Some(id) => id.parse().ok().and_then(|id| host.device_by_id(&id)),
            None => host.default_input_device(),
        }
        .context(t(
            "找不到咪高峰，請在設定重新選擇",
            "Microphone not found. Choose another one in Settings.",
        ))?;

        let supported = input.default_input_config()?;
        let config = supported.config();
        let channels = config.channels as usize;
        let rate = config.sample_rate as i32;

        let (sender, signals) = mpsc::channel();
        let errors = sender.clone();
        let stream = match supported.sample_format() {
            SampleFormat::F32 => input.build_input_stream(
                config,
                move |data: &[f32], _| send(&sender, mix_f32(data, channels)),
                move |error| forward_error(&errors, error),
                None,
            )?,
            SampleFormat::I16 => input.build_input_stream(
                config,
                move |data: &[i16], _| send(&sender, mix_i16(data, channels)),
                move |error| forward_error(&errors, error),
                None,
            )?,
            SampleFormat::U16 => input.build_input_stream(
                config,
                move |data: &[u16], _| send(&sender, mix_u16(data, channels)),
                move |error| forward_error(&errors, error),
                None,
            )?,
            format => bail!(
                "{}{format:?}",
                t(
                    "咪高峰使用了不支援的音效格式：",
                    "The microphone uses an unsupported audio format: "
                )
            ),
        };
        stream.play()?;

        Self::new(signals, rate, Stream::Microphone(stream))
    }

    fn system() -> Result<Self> {
        let (sender, signals) = mpsc::channel();
        let audio = SystemAudio::start(move |samples| match samples {
            Some(samples) => send(&sender, samples.to_vec()),
            None => _ = sender.send(Signal::Invalidated),
        })?;
        Self::new(signals, audio.rate, Stream::System(audio))
    }

    /// Returns everything recorded since the last call, waiting this long for the first of it,
    /// or `None` if the source has to be opened again.
    fn read(&mut self, wait: Duration) -> Result<Option<Vec<f32>>> {
        let mut samples = Vec::new();
        let mut next = self.signals.recv_timeout(wait).ok();
        while let Some(signal) = next {
            match signal {
                Signal::Samples(more) => samples.extend(more),
                Signal::Invalidated => return Ok(None),
                Signal::Gone => bail!(t("咪高峰已中斷連接", "The microphone was disconnected")),
            }
            next = self.signals.try_recv().ok();
        }
        Ok(Some(match &self.resampler {
            Some(resampler) if !samples.is_empty() => resampler.resample(&samples, false),
            _ => samples,
        }))
    }
}

/// How often `Capture::read` returns.
const INTERVAL: Duration = Duration::from_millis(50);
/// Time without any audio after which the Mac is taken to be playing nothing.
const GAP: Duration = Duration::from_millis(150);

/// Computer audio waiting to be mixed into the microphone's, which arrives in other portions.
#[derive(Default)]
struct Backlog {
    samples: VecDeque<f32>,
    playing: bool,
}

impl Backlog {
    /// Collected before playing, so that uneven delivery does not cut holes in the sound.
    const START: usize = SAMPLE_RATE as usize / 10;
    /// The two clocks drift apart; beyond this, some is skipped to catch up.
    const LONGEST: usize = SAMPLE_RATE as usize / 2;

    fn mix_into(&mut self, audio: &mut [f32]) {
        if self.samples.len() > audio.len() + Self::LONGEST {
            self.samples
                .drain(..self.samples.len() - audio.len() - Self::START);
        }
        self.playing |= self.samples.len() >= Self::START;
        if !self.playing {
            return;
        }
        for sample in audio {
            let Some(more) = self.samples.pop_front() else {
                self.playing = false;
                return;
            };
            *sample = (*sample + more).clamp(-1.0, 1.0);
        }
    }
}

/// Records the chosen source as 16 kHz mono.
pub struct Capture {
    device: Option<String>,
    microphone: Option<Input>,
    filter: Filter,
    system: Option<Input>,
    backlog: Backlog,
    /// When the Mac last played something, or silence was made up for it.
    heard: Instant,
    /// Whether anything but silence has come from the Mac.
    audible: bool,
}

impl Capture {
    /// The sensitivity is only that of the microphone.
    pub fn open(source: Source, device: Option<&str>, sensitivity: &Sensitivity) -> Result<Self> {
        Ok(Self {
            device: device.map(str::to_owned),
            microphone: (source != Source::System)
                .then(|| Input::microphone(device))
                .transpose()?,
            filter: Filter::new(sensitivity.clone()),
            system: (source != Source::Microphone)
                .then(Input::system)
                .transpose()?,
            backlog: Backlog::default(),
            heard: Instant::now(),
            audible: false,
        })
    }

    /// Whether the Mac's audio is being recorded but has been silent so far. macOS does not say
    /// when the user has refused permission; it records silence.
    pub fn inaudible(&self) -> bool {
        self.system.is_some() && !self.audible
    }

    /// Waits briefly for audio and returns everything recorded since the last call.
    pub fn read(&mut self) -> Result<Vec<f32>> {
        let Some(microphone) = &mut self.microphone else {
            let samples = self.read_system(INTERVAL)?;
            return Ok(self.fill_gap(samples));
        };
        let Some(samples) = microphone.read(INTERVAL)? else {
            self.microphone = Some(Input::microphone(self.device.as_deref())?);
            return Ok(Vec::new());
        };
        let mut samples = self.filter.apply(samples)?;
        let more = self.read_system(Duration::ZERO)?;
        self.backlog.samples.extend(more);
        self.backlog.mix_into(&mut samples);
        Ok(samples)
    }

    /// How late the microphone's sound is in what `read` returns, in samples.
    pub fn delay(&self) -> usize {
        self.filter.delay()
    }

    fn read_system(&mut self, wait: Duration) -> Result<Vec<f32>> {
        let Some(system) = &mut self.system else {
            return Ok(Vec::new());
        };
        let Some(samples) = system.read(wait)? else {
            // The old recording has to end before the new one starts.
            self.system = None;
            self.system = Some(Input::system()?);
            return Ok(Vec::new());
        };
        self.audible |= samples.iter().any(|&sample| sample != 0.0);
        Ok(samples)
    }

    /// Nothing may arrive while nothing plays, but captions end on silence.
    fn fill_gap(&mut self, samples: Vec<f32>) -> Vec<f32> {
        let gap = self.heard.elapsed();
        if samples.is_empty() && gap < GAP {
            return samples;
        }
        self.heard = Instant::now();
        if samples.is_empty() {
            return vec![0.0; (gap.as_secs_f32() * SAMPLE_RATE as f32) as usize];
        }
        samples
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computer_audio_is_added_to_the_microphone() {
        let mut backlog = Backlog::default();
        backlog.samples.extend(vec![0.25; Backlog::START - 1]);
        let mut audio = vec![0.5; 800];
        backlog.mix_into(&mut audio);
        assert_eq!(audio, vec![0.5; 800], "waits until enough has arrived");

        backlog.samples.push_back(0.25);
        backlog.mix_into(&mut audio);
        assert_eq!(audio, vec![0.75; 800]);
        let mut loud = vec![0.9; Backlog::START];
        backlog.mix_into(&mut loud);
        assert_eq!((loud[0], loud[Backlog::START - 1]), (1.0, 0.9));
        assert!(!backlog.playing, "runs out, so it waits again");
    }

    #[test]
    fn computer_audio_does_not_fall_behind() {
        let mut backlog = Backlog::default();
        backlog.samples.extend(vec![0.0; Backlog::LONGEST + 801]);
        backlog.mix_into(&mut [0.0; 800]);
        assert_eq!(backlog.samples.len(), Backlog::START);
    }
}
