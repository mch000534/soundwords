//! Turns the sound of a file into subtitles, as fast as the engine can.

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};

use crate::corrections::Corrections;
use crate::engine::{Engine, SAMPLE_RATE};
use crate::language::t;
use crate::media::Media;
use crate::qwen::Qwen;
use crate::session::EngineKind;
use crate::splitter::Splitter;
use crate::subtitles::{Line, Word, lines, spread};

const SECOND: usize = SAMPLE_RATE as usize;

pub struct Task<'a> {
    pub path: &'a Path,
    pub engine: EngineKind,
    /// Folder of the Qwen model; unused by Apple's engine.
    pub model: &'a Path,
    pub voice_model: &'a Path,
    /// What is spoken, for Apple's engine; the Qwen models find out by themselves.
    pub locale: &'a str,
    pub corrections: &'a Corrections,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// macOS is downloading its own speech model.
    Installing,
    /// How much of the file has been heard, from 0 to 1.
    Working(f64),
    /// Making way for something else that listens.
    Paused,
}

/// How the caller keeps control over the work, which blocks.
pub struct Control<'a> {
    pub cancel: &'a AtomicBool,
    /// Whether to wait for now.
    pub paused: &'a dyn Fn() -> bool,
    pub report: &'a mut dyn FnMut(Step),
}

impl Control<'_> {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn wait(&mut self) {
        while (self.paused)() && !self.cancelled() {
            (self.report)(Step::Paused);
            sleep(Duration::from_millis(200));
        }
    }
}

/// Returns `None` if it was cancelled.
pub fn transcribe(task: &Task, control: &mut Control) -> Result<Option<Vec<Line>>> {
    let mut media = Media::open(task.path)?;
    let words = match task.engine {
        EngineKind::Apple => with_apple(task, &mut media, control)?,
        EngineKind::Qwen | EngineKind::Mlx => with_qwen(task, &mut media, control)?,
    };
    if control.cancelled() {
        return Ok(None);
    }
    let lines = lines(words, task.corrections);
    if lines.is_empty() {
        bail!(t("聽不到有人說話", "No speech was found"));
    }
    Ok(Some(lines))
}

fn progress(position: usize, media: &Media) -> Step {
    let position = position as f64 / SECOND as f64;
    Step::Working((position / media.duration.max(0.1)).clamp(0.0, 1.0))
}

fn with_qwen(task: &Task, media: &mut Media, control: &mut Control) -> Result<Vec<Word>> {
    control.wait();
    let mut qwen = Qwen::load(task.model, Splitter::new(task.voice_model)?)?;
    let mut words = Vec::new();
    let mut samples = Vec::new();
    let mut position = 0;
    loop {
        control.wait();
        if control.cancelled() {
            return Ok(words);
        }
        media.read(&mut samples, SECOND / 10)?;
        let last = samples.is_empty();
        if last {
            // The splitter works in blocks, the last of which may not be full.
            samples.resize(SECOND / 10, 0.0);
        }
        qwen.push(&samples);
        position += samples.len();
        while let Some(spoken) = qwen.next_spoken(last)? {
            let seconds = |samples: usize| samples as f64 / SECOND as f64;
            words.extend(spread(
                &spoken.text,
                seconds(spoken.start),
                seconds(spoken.end),
            ));
            control.wait();
            if control.cancelled() {
                return Ok(words);
            }
        }
        (control.report)(progress(position, media));
        if last {
            return Ok(words);
        }
    }
}

type Callback = extern "C" fn(*mut c_void, i32, *const c_char, f64, f64);

unsafe extern "C" {
    fn file_speech_start(
        locale: *const c_char,
        context: *mut c_void,
        callback: Callback,
    ) -> *mut c_void;
    fn file_speech_push(handle: *mut c_void, samples: *const i16, count: isize) -> bool;
    fn file_speech_finish(handle: *mut c_void);
    fn file_speech_free(handle: *mut c_void);
}

enum Message {
    Word(Word),
    Installing,
    Ready,
    Failed(String),
}

extern "C" fn on_event(context: *mut c_void, kind: i32, text: *const c_char, start: f64, end: f64) {
    let sender = context.cast::<Sender<Message>>();
    let text = || {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
    };
    let message = match kind {
        0 => Message::Word(Word {
            text: text(),
            start,
            end,
        }),
        1 => Message::Installing,
        2 => Message::Ready,
        3 => Message::Failed(text()),
        _ => {
            // The last event. Without its sender, the channel ends.
            drop(unsafe { Box::from_raw(sender) });
            return;
        }
    };
    let _ = unsafe { &*sender }.send(message);
}

/// Apple's recognizer, which runs in the background.
struct FileSpeech {
    handle: *mut c_void,
    messages: Receiver<Message>,
    ready: bool,
    closed: bool,
    words: Vec<Word>,
}

impl FileSpeech {
    fn start(locale: &str) -> Result<Self> {
        let (sender, messages) = mpsc::channel();
        let locale = CString::new(locale)?;
        let context = Box::into_raw(Box::new(sender)).cast();
        Ok(Self {
            handle: unsafe { file_speech_start(locale.as_ptr(), context, on_event) },
            messages,
            ready: false,
            closed: false,
            words: Vec::new(),
        })
    }

    /// Takes in what has arrived, waiting a moment if nothing has.
    fn receive(&mut self, control: &mut Control) -> Result<()> {
        let mut message = self.messages.recv_timeout(Duration::from_millis(20));
        loop {
            match message {
                Ok(Message::Word(word)) => self.words.push(word),
                Ok(Message::Installing) => (control.report)(Step::Installing),
                Ok(Message::Ready) => self.ready = true,
                Ok(Message::Failed(reason)) => {
                    return Err(anyhow!(reason).context(t(
                        "Apple 的語音辨識無法繼續",
                        "Apple's speech recognition could not continue",
                    )));
                }
                Err(RecvTimeoutError::Timeout) => return Ok(()),
                Err(RecvTimeoutError::Disconnected) => {
                    self.closed = true;
                    return Ok(());
                }
            }
            message = self.messages.try_recv().map_err(|error| match error {
                mpsc::TryRecvError::Empty => RecvTimeoutError::Timeout,
                mpsc::TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
            });
        }
    }

    fn expect_open(&self) -> Result<()> {
        if self.closed {
            bail!(t(
                "語音辨識意外停止，請重新開始",
                "Speech recognition stopped unexpectedly. Please start again.",
            ));
        }
        Ok(())
    }
}

impl Drop for FileSpeech {
    fn drop(&mut self) {
        unsafe { file_speech_free(self.handle) }
    }
}

fn with_apple(task: &Task, media: &mut Media, control: &mut Control) -> Result<Vec<Word>> {
    control.wait();
    let mut speech = FileSpeech::start(task.locale)?;
    while !speech.ready {
        speech.receive(control)?;
        speech.expect_open()?;
        if control.cancelled() {
            return Ok(Vec::new());
        }
    }
    let mut samples = Vec::new();
    let mut position = 0;
    loop {
        media.read(&mut samples, SECOND)?;
        if samples.is_empty() {
            break;
        }
        let pcm: Vec<i16> = samples.iter().map(|s| (s * 32767.0) as i16).collect();
        loop {
            control.wait();
            if control.cancelled() {
                return Ok(Vec::new());
            }
            if unsafe { file_speech_push(speech.handle, pcm.as_ptr(), pcm.len() as isize) } {
                break;
            }
            speech.receive(control)?;
            speech.expect_open()?;
        }
        position += samples.len();
        (control.report)(progress(position, media));
    }
    unsafe { file_speech_finish(speech.handle) };
    while !speech.closed && !control.cancelled() {
        speech.receive(control)?;
    }
    Ok(std::mem::take(&mut speech.words))
}
