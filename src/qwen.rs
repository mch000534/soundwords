use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use sherpa_onnx::{OfflineQwen3ASRModelConfig, OfflineRecognizer, OfflineRecognizerConfig};

use crate::engine::{Emit, Engine, Event, SAMPLE_RATE};
use crate::hongkong::HongKong;
use crate::huggingface;
use crate::language::t;
use crate::mlx::Mlx;
use crate::splitter::Splitter;

const SECOND: usize = SAMPLE_RATE as usize;
/// The decoder is compute-bound; past a few threads the model gets no faster and
/// steals the whole machine from the rest of the app.
const MAX_THREADS: usize = 6;

/// Threads the Qwen3-ASR decoder should use, bounded by what the machine actually has.
pub fn worker_threads() -> i32 {
    std::thread::available_parallelism()
        .map_or(1, |count| count.get())
        .clamp(1, MAX_THREADS) as i32
}

/// What was said between two moments, in samples since the start.
pub struct Spoken {
    pub text: String,
    pub start: usize,
    pub end: usize,
}

/// Silence after which the speaker has probably finished, so decoding can start early.
const SETTLED: usize = SECOND / 5;
/// New speech that makes a preview worthwhile.
const PREVIEW: usize = SECOND * 6 / 10;

enum Decoder {
    Cpu(OfflineRecognizer),
    Gpu(Mlx),
}

impl Decoder {
    fn load(model: &Path) -> Result<Self> {
        let failed = || {
            t(
                "無法載入 Qwen3-ASR 模型",
                "Could not load the Qwen3-ASR model",
            )
        };
        // Only models from Hugging Face have this file.
        if model.join("config.json").exists() {
            let model = Mlx::load(model, &huggingface::metal_library(model));
            return Ok(Self::Gpu(model.with_context(failed)?));
        }
        let file = |name: &str| Some(model.join(name).to_string_lossy().into_owned());
        let mut config = OfflineRecognizerConfig::default();
        config.model_config.qwen3_asr = OfflineQwen3ASRModelConfig {
            conv_frontend: file("conv_frontend.onnx"),
            encoder: file("encoder.int8.onnx"),
            decoder: file("decoder.int8.onnx"),
            tokenizer: file("tokenizer"),
            ..Default::default()
        };
        config.model_config.tokens = Some(String::new());
        config.model_config.num_threads = worker_threads();
        OfflineRecognizer::create(&config)
            .map(Self::Cpu)
            .with_context(failed)
    }

    fn decode(&self, audio: &[f32]) -> Result<String> {
        match self {
            Self::Cpu(recognizer) => {
                let stream = recognizer.create_stream();
                stream.accept_waveform(SAMPLE_RATE, audio);
                recognizer.decode(&stream);
                Ok(stream
                    .get_result()
                    .map(|result| result.text)
                    .unwrap_or_default())
            }
            Self::Gpu(model) => model.transcribe(audio).context(t(
                "Qwen3-ASR 模型無法繼續辨識",
                "The Qwen3-ASR model stopped working",
            )),
        }
    }
}

/// Once in a while, the model answers with a broken character instead of the words. It does so each time
/// it hears the same audio, but not when that is slightly longer.
fn legible(text: String, again: impl FnOnce() -> Result<String>) -> Result<String> {
    const BROKEN: char = char::REPLACEMENT_CHARACTER;
    if !text.contains(BROKEN) {
        return Ok(text);
    }
    Ok(again()?.replace(BROKEN, ""))
}

pub struct Qwen {
    decoder: Decoder,
    hongkong: HongKong,
    splitter: Splitter,
    /// How far into the caption's audio the latest decode reached, and what it heard.
    decoded: usize,
    text: String,
    announced: bool,
    /// End the caption at the next poll.
    cut: bool,
    /// How long the latest decode took.
    cost: Duration,
}

impl Qwen {
    /// Loads the sherpa-onnx model for the CPU, or a Hugging Face model for the GPU.
    pub fn load(model: &Path, splitter: Splitter) -> Result<Self> {
        Ok(Self {
            decoder: Decoder::load(model)?,
            hongkong: HongKong::new()?,
            splitter,
            decoded: 0,
            text: String::new(),
            announced: false,
            cut: false,
            cost: Duration::ZERO,
        })
    }

    fn decode(&mut self, end: usize) -> Result<String> {
        let started = Instant::now();
        let audio = &self.splitter.audio()[..end];
        let text = legible(self.decoder.decode(audio)?, || {
            self.decoder.decode(&[audio, &[0.0; SECOND / 10]].concat())
        })?;
        self.cost = started.elapsed();
        Ok(self.hongkong.convert(text.trim()))
    }

    fn close(&mut self, end: usize, emit: Emit) -> Result<()> {
        let covered = self.decoded >= self.splitter.voiced() && end == self.splitter.audio().len();
        let text = if covered {
            std::mem::take(&mut self.text)
        } else {
            self.decode(end)?
        };
        let (start, stop) = self.splitter.span(end);
        self.splitter.split(end);
        self.decoded = 0;
        self.text.clear();
        if !text.is_empty() {
            emit(Event::Span(start, stop));
            emit(Event::Final(text));
        }
        Ok(())
    }

    /// For recordings: the next caption that has ended in the audio so far, without previews. With `last`,
    /// there is no more audio to come.
    pub fn next_spoken(&mut self, last: bool) -> Result<Option<Spoken>> {
        while self.splitter.voiced() > 0 {
            let end = match self.splitter.overrun() {
                Some(offset) => offset,
                None if last || self.splitter.paused() => self.splitter.audio().len(),
                None => break,
            };
            let (start, stop) = self.splitter.span(end);
            let text = self.decode(end)?;
            self.splitter.split(end);
            if !text.is_empty() {
                return Ok(Some(Spoken {
                    text,
                    start,
                    end: stop,
                }));
            }
        }
        Ok(None)
    }

    fn preview(&mut self, emit: Emit) -> Result<()> {
        let end = self.splitter.audio().len();
        let text = self.decode(end)?;
        self.decoded = end;
        if !text.is_empty() && text != self.text {
            emit(Event::Partial(text.clone()));
        }
        self.text = text;
        Ok(())
    }

    /// Whether there is enough new speech to update the caption while the speaker goes on.
    fn due(&self, unheard: usize) -> bool {
        // Decoding on the CPU before the caption's boundary as well would make it fall further
        // and further behind the microphone.
        let Decoder::Gpu(_) = self.decoder else {
            return false;
        };
        // On a slower Mac, spend at most a third of the time on previews.
        let cost = (self.cost.as_secs_f32() * SAMPLE_RATE as f32) as usize;
        unheard > PREVIEW.max(cost * 3)
    }

    fn advance(&mut self, emit: Emit) -> Result<()> {
        if std::mem::take(&mut self.cut) || self.splitter.paused() {
            return self.close(self.splitter.audio().len(), emit);
        }
        if let Some(offset) = self.splitter.overrun() {
            return self.close(offset, emit);
        }
        let unheard = self.splitter.voiced().saturating_sub(self.decoded);
        if (unheard > 0 && self.splitter.silence() > SETTLED) || self.due(unheard) {
            return self.preview(emit);
        }
        Ok(())
    }
}

impl Engine for Qwen {
    fn push(&mut self, samples: &[f32]) {
        self.splitter.push(samples);
    }

    fn poll(&mut self, emit: Emit) {
        if !self.announced {
            self.announced = true;
            emit(Event::Listening);
        }
        if let Err(error) = self.advance(emit) {
            emit(Event::Failed(format!("{error:#}")));
        }
    }

    fn cut(&mut self, early: usize) {
        self.cut = self.splitter.under_way(early);
    }

    fn cutting(&self) -> bool {
        self.cut
    }

    fn finish(mut self: Box<Self>, emit: Emit) {
        if self.splitter.voiced() > 0
            && let Err(error) = self.close(self.splitter.audio().len(), emit)
        {
            emit(Event::Failed(format!("{error:#}")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_text_is_decoded_again() {
        let read = |text: &str, again: &str| legible(text.into(), || Ok(again.into())).unwrap();
        assert_eq!(read("聽日得閒", "不應使用"), "聽日得閒");
        assert_eq!(read("\u{fffd}", "聽日得閒"), "聽日得閒");
        assert_eq!(read("\u{fffd}", "\u{fffd}"), "");
    }
}
