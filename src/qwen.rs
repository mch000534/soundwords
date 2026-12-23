use std::path::Path;

use anyhow::{Context, Result};
use sherpa_onnx::{OfflineQwen3ASRModelConfig, OfflineRecognizer, OfflineRecognizerConfig};

use crate::engine::{Emit, Engine, Event, SAMPLE_RATE};
use crate::hongkong::HongKong;
use crate::language::t;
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
/// Silence after which the speaker has probably finished, so decoding can start early.
const SETTLED: usize = SECOND / 5;

pub struct Qwen {
    recognizer: OfflineRecognizer,
    hongkong: HongKong,
    splitter: Splitter,
    /// How far into the caption's audio the latest decode reached, and what it heard.
    decoded: usize,
    text: String,
    announced: bool,
}

impl Qwen {
    pub fn load(model: &Path, splitter: Splitter) -> Result<Self> {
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
        Ok(Self {
            recognizer: OfflineRecognizer::create(&config).context(t(
                "無法載入 Qwen3-ASR 模型",
                "Could not load the Qwen3-ASR model",
            ))?,
            hongkong: HongKong::new()?,
            splitter,
            decoded: 0,
            text: String::new(),
            announced: false,
        })
    }

    fn decode(&self, end: usize) -> String {
        let stream = self.recognizer.create_stream();
        stream.accept_waveform(SAMPLE_RATE, &self.splitter.audio()[..end]);
        self.recognizer.decode(&stream);
        let text = stream
            .get_result()
            .map(|result| result.text)
            .unwrap_or_default();
        self.hongkong.convert(text.trim())
    }

    fn close(&mut self, end: usize, emit: Emit) {
        let covered = self.decoded >= self.splitter.voiced() && end == self.splitter.audio().len();
        let text = if covered {
            std::mem::take(&mut self.text)
        } else {
            self.decode(end)
        };
        self.splitter.split(end);
        self.decoded = 0;
        self.text.clear();
        if !text.is_empty() {
            emit(Event::Final(text));
        }
    }

    fn preview(&mut self, emit: Emit) {
        let end = self.splitter.audio().len();
        let text = self.decode(end);
        self.decoded = end;
        if !text.is_empty() && text != self.text {
            emit(Event::Partial(text.clone()));
        }
        self.text = text;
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
        if self.splitter.paused() {
            return self.close(self.splitter.audio().len(), emit);
        }
        if let Some(offset) = self.splitter.overrun() {
            return self.close(offset, emit);
        }
        // Continuous speech is decoded only once, at its boundary. Decoding previews as well
        // would make this CPU-only engine fall further and further behind the microphone.
        let unheard = self.splitter.voiced().saturating_sub(self.decoded);
        if unheard > 0 && self.splitter.silence() > SETTLED {
            self.preview(emit);
        }
    }

    fn finish(mut self: Box<Self>, emit: Emit) {
        if self.splitter.voiced() > 0 {
            self.close(self.splitter.audio().len(), emit);
        }
    }
}
