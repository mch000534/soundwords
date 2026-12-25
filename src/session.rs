use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

use crate::apple::{self, Apple};
use crate::audio::{Capture, Source};
use crate::corrections::{Corrected, Corrections};
use crate::engine::{Emit, Engine, Event};
use crate::language::t;
use crate::qwen::Qwen;
use crate::recorder::{RecordOptions, Recorder};
use crate::relay::{Host, Relay};
use crate::sensitivity::Sensitivity;
use crate::splitter::Splitter;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineKind {
    #[default]
    Apple,
    Qwen,
    /// A Qwen3-ASR model of the user's choice, on the GPU.
    Mlx,
}

pub struct Config {
    pub engine: EngineKind,
    pub source: Source,
    pub microphone: Option<String>,
    /// Folder of the Qwen model; unused by Apple's engine.
    pub model: PathBuf,
    pub voice_model: PathBuf,
    /// The language to listen for, which only Apple's engine has to know.
    pub locale: String,
    pub record: RecordOptions,
    pub recordings_dir: PathBuf,
    pub corrections: Corrections,
    pub sensitivity: Sensitivity,
    pub relay: Relay,
}

/// How long the Mac may play nothing before the user is told what could be wrong.
const PATIENCE: Duration = Duration::from_secs(10);

pub fn no_microphone() -> &'static str {
    t(
        "未獲准使用咪高峰，請到「系統設定 › 私隱與保安 › 咪高峰」開啟",
        "Microphone access is off. Turn it on in System Settings › Privacy & Security › Microphone.",
    )
}

pub fn engine(config: &Config) -> Result<Box<dyn Engine>> {
    let splitter = Splitter::new(&config.voice_model)?;
    let engine: Box<dyn Engine> = match config.engine {
        EngineKind::Apple => Box::new(Apple::new(&config.locale, splitter)),
        EngineKind::Qwen | EngineKind::Mlx => Box::new(Qwen::load(&config.model, splitter)?),
    };
    Ok(Box::new(Corrected {
        engine,
        corrections: config.corrections.clone(),
    }))
}

/// Counts the sessions that still have captions or files to finish.
#[derive(Clone, Default)]
pub struct Unfinished(Arc<(Mutex<usize>, Condvar)>);

/// One of them, until it is dropped.
pub struct Running(Unfinished);

impl Unfinished {
    pub fn add(&self) -> Running {
        *self.0.0.lock().unwrap() += 1;
        Running(self.clone())
    }

    /// Returns whether all of them finished in time.
    pub fn wait(&self, timeout: Duration) -> bool {
        let count = self.0.0.lock().unwrap();
        let waited = self
            .0
            .1
            .wait_timeout_while(count, timeout, |count| *count > 0);
        !waited.unwrap().1.timed_out()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        *self.0.0.0.lock().unwrap() -= 1;
        self.0.0.1.notify_all();
    }
}

/// Listens until `stop` is set. Blocks, so run it on its own thread.
pub fn run(config: &Config, stop: &AtomicBool, emit: Emit) -> Result<()> {
    ensure!(
        config.source == Source::System || apple::request_microphone(),
        no_microphone()
    );
    let mut engine = engine(config)?;
    let mut capture = Capture::open(
        config.source,
        config.microphone.as_deref(),
        &config.sensitivity,
    )?;
    let mut recorder = Recorder::start(&config.recordings_dir, config.record)?;
    let mut host = Host::new(config.relay.clone());
    let started = Instant::now();
    let mut warned = false;
    while !stop.load(Ordering::Relaxed) {
        let samples = capture.read()?;
        if !warned && started.elapsed() > PATIENCE {
            warned = true;
            if capture.inaudible() {
                emit(Event::Inaudible);
            }
        }
        recorder.write_audio(&samples)?;
        engine.push(&samples);
        host.prepare(&mut *engine);
        let mut failure = None;
        engine.poll(&mut |event| {
            // Voice input is not for what the Mac plays.
            if event == Event::Listening && config.source == Source::Microphone {
                host.open();
            }
            host.pass_on(&event);
            if let Err(error) = forward(&mut recorder, event, started, emit) {
                failure = Some(error);
            }
        });
        if let Some(error) = failure {
            let _ = recorder.finish();
            return Err(error);
        }
        host.settle(&*engine);
    }
    drop(capture);
    let mut failure = None;
    engine.finish(&mut |event| {
        host.pass_on(&event);
        if let Err(error) = forward(&mut recorder, event, started, emit) {
            failure = Some(error);
        }
    });
    recorder.finish()?;
    failure.map_or(Ok(()), Err)
}

/// Saves a finished caption's original text, then forwards the event to the overlay.
fn forward(recorder: &mut Recorder, event: Event, started: Instant, emit: Emit) -> Result<()> {
    match &event {
        Event::Failed(reason) => return Err(anyhow::anyhow!(reason.clone())),
        Event::Final(text) => recorder.write_text(started.elapsed(), text)?,
        _ => {}
    }
    emit(event);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    #[test]
    fn waits_until_every_session_has_finished() {
        let unfinished = Unfinished::default();
        assert!(unfinished.wait(Duration::ZERO));
        let first = unfinished.add();
        let second = unfinished.add();
        drop(first);
        assert!(!unfinished.wait(Duration::from_millis(20)));
        let began = Instant::now();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            drop(second);
        });
        assert!(unfinished.wait(Duration::from_secs(10)));
        assert!(began.elapsed() >= Duration::from_millis(100));
    }
}
