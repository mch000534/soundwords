use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Error, ErrorKind, SampleFormat};
use serde::Serialize;
use sherpa_onnx::LinearResampler;

use crate::engine::SAMPLE_RATE;
use crate::language::t;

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

/// Records one microphone as 16 kHz mono.
pub struct Capture {
    device: Option<String>,
    signals: Receiver<Signal>,
    resampler: Option<LinearResampler>,
    _stream: cpal::Stream,
}

impl Capture {
    pub fn open(device: Option<&str>) -> Result<Self> {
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

        let resampler = if rate == SAMPLE_RATE {
            None
        } else {
            Some(LinearResampler::create(rate, SAMPLE_RATE).context(t(
                "無法轉換咪高峰的取樣率",
                "Could not convert the microphone's sample rate",
            ))?)
        };
        Ok(Self {
            device: device.map(str::to_owned),
            signals,
            resampler,
            _stream: stream,
        })
    }

    /// Waits briefly for audio and returns everything recorded since the last call.
    pub fn read(&mut self) -> Result<Vec<f32>> {
        let mut samples = Vec::new();
        let mut next = self.signals.recv_timeout(Duration::from_millis(50)).ok();
        while let Some(signal) = next {
            match signal {
                Signal::Samples(more) => samples.extend(more),
                Signal::Invalidated => {
                    *self = Self::open(self.device.as_deref())?;
                    return Ok(Vec::new());
                }
                Signal::Gone => bail!(t("咪高峰已中斷連接", "The microphone was disconnected")),
            }
            next = self.signals.try_recv().ok();
        }
        Ok(match &self.resampler {
            Some(resampler) if !samples.is_empty() => resampler.resample(&samples, false),
            _ => samples,
        })
    }
}
