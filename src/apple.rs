use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use crate::engine::{Emit, Engine, Event, SAMPLE_RATE};
use crate::language::t;
use crate::splitter::Splitter;

type Callback = extern "C" fn(*mut c_void, i32, *const c_char);

unsafe extern "C" {
    fn apple_speech_start(
        locale: *const c_char,
        context: *mut c_void,
        callback: Callback,
    ) -> *mut c_void;
    fn apple_speech_push(handle: *mut c_void, samples: *const i16, count: isize);
    fn apple_speech_finalize(handle: *mut c_void);
    fn apple_speech_stop(handle: *mut c_void);
    fn microphone_access() -> bool;
}

/// Silence that lets the recognizer finalize; without further audio it would wait forever. How much it
/// needs varies.
const FLUSH: [i16; SAMPLE_RATE as usize / 2] = [0; SAMPLE_RATE as usize / 2];

/// How long to wait for the recognizer to finalize before giving it more of `FLUSH`.
const NUDGE: Duration = Duration::from_millis(250);

/// Ends a caption in noise that the voice detector mistakes for speech.
const STALE: Duration = Duration::from_millis(1500);

/// Shows the macOS permission prompt if needed and waits for the answer.
pub fn request_microphone() -> bool {
    unsafe { microphone_access() }
}

enum Message {
    Partial(String),
    Final(String),
    Installing,
    Ready,
    Failed(String),
    Closed,
}

extern "C" fn on_event(context: *mut c_void, kind: i32, text: *const c_char) {
    let text = || {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
    };
    let message = match kind {
        0 => Message::Partial(text()),
        1 => Message::Final(text()),
        2 => Message::Installing,
        3 => Message::Ready,
        4 => Message::Failed(text()),
        _ => Message::Closed,
    };
    let sender = context.cast::<Sender<Message>>();
    if matches!(message, Message::Closed) {
        let _ = unsafe { Box::from_raw(sender) }.send(message);
    } else {
        let _ = unsafe { &*sender }.send(message);
    }
}

/// A finalize request the recognizer has not answered yet.
struct Request {
    split: usize,
    made: Instant,
    /// When it was last given `FLUSH`.
    flushed: Instant,
    /// Made for `Engine::cut`.
    cut: bool,
    /// Audio recorded since. The recognizer drops a word it is halfway through when it
    /// finalizes, so it hears `FLUSH` instead until the answer has arrived.
    held: Vec<i16>,
}

pub struct Apple {
    handle: *mut c_void,
    messages: Receiver<Message>,
    splitter: Splitter,
    ready: bool,
    finalized: String,
    volatile: String,
    changed: Instant,
    request: Option<Request>,
    /// End the caption once the current request has been answered.
    cut: bool,
}

impl Apple {
    pub fn new(locale: &str, splitter: Splitter) -> Self {
        let (sender, messages) = mpsc::channel();
        let locale = CString::new(locale).expect("locale has no NUL");
        let context = Box::into_raw(Box::new(sender)).cast();
        let handle = unsafe { apple_speech_start(locale.as_ptr(), context, on_event) };
        Self {
            handle,
            messages,
            splitter,
            ready: false,
            finalized: String::new(),
            volatile: String::new(),
            changed: Instant::now(),
            request: None,
            cut: false,
        }
    }

    /// Returns true once the recognizer has shut down.
    fn handle_message(&mut self, message: Message, emit: Emit) -> bool {
        match message {
            Message::Partial(text) => {
                if text != self.volatile {
                    self.volatile = text;
                    self.changed = Instant::now();
                    if let Some(caption) = self.caption() {
                        emit(Event::Partial(caption));
                    }
                }
            }
            Message::Final(text) => {
                self.finalized.push_str(&text);
                self.volatile.clear();
                self.changed = Instant::now();
                self.answer_request(emit);
            }
            Message::Installing => emit(Event::Installing),
            Message::Ready => {
                self.ready = true;
                emit(Event::Listening);
            }
            Message::Failed(reason) => emit(Event::Failed(reason.into())),
            Message::Closed => return true,
        }
        false
    }

    fn request_end(&mut self, cut: bool) {
        self.request = Some(Request {
            split: self.splitter.audio().len(),
            made: Instant::now(),
            flushed: Instant::now(),
            cut,
            held: Vec::new(),
        });
        self.send(&FLUSH);
        unsafe { apple_speech_finalize(self.handle) };
    }

    fn answer_request(&mut self, emit: Emit) {
        if let Some(request) = self.request.take() {
            self.close(request.split, emit);
            self.send(&request.held);
        }
    }

    fn send(&self, pcm: &[i16]) {
        // Without a handle, the recognizer has been told that there is no more.
        if !pcm.is_empty() && !self.handle.is_null() {
            unsafe { apple_speech_push(self.handle, pcm.as_ptr(), pcm.len() as isize) };
        }
    }

    fn close(&mut self, split: usize, emit: Emit) {
        let caption = self.caption();
        self.finalized.clear();
        self.volatile.clear();
        // At the end, `split` is 0 as there is no next caption.
        let end = if split == 0 { usize::MAX } else { split };
        let (start, stop) = self.splitter.span(end);
        self.splitter.split(split);
        if let Some(caption) = caption {
            emit(Event::Span(start, stop));
            emit(Event::Final(caption));
        }
    }

    /// Punctuation belonging to the previous caption sometimes arrives late, at the start of this one.
    fn caption(&self) -> Option<String> {
        let text = format!("{}{}", self.finalized, self.volatile);
        let text = text
            .trim_start_matches(|c: char| !c.is_alphanumeric())
            .trim_end();
        (!text.is_empty()).then(|| text.to_owned())
    }
}

impl Drop for Apple {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { apple_speech_stop(self.handle) };
            self.handle = std::ptr::null_mut();
        }
    }
}

impl Engine for Apple {
    fn push(&mut self, samples: &[f32]) {
        if !self.ready || samples.is_empty() {
            return;
        }
        self.splitter.push(samples);
        let pcm: Vec<i16> = samples.iter().map(|s| (s * 32767.0) as i16).collect();
        match &mut self.request {
            Some(request) => request.held.extend(pcm),
            None => self.send(&pcm),
        }
    }

    fn poll(&mut self, emit: Emit) {
        while let Ok(message) = self.messages.try_recv() {
            if self.handle_message(message, emit) {
                emit(Event::Failed(
                    t(
                        "語音辨識意外停止，請重新開始",
                        "Speech recognition stopped unexpectedly. Please start again.",
                    )
                    .into(),
                ));
                return;
            }
        }
        if let Some(request) = &mut self.request {
            if request.made.elapsed() > STALE {
                self.answer_request(emit);
            } else if request.flushed.elapsed() > NUDGE {
                request.flushed = Instant::now();
                self.send(&FLUSH);
            }
            return;
        }
        if std::mem::take(&mut self.cut) {
            // The recognizer may not have said anything yet about what it has just heard.
            self.request_end(true);
            return;
        }
        if self.finalized.is_empty() && self.volatile.is_empty() {
            self.splitter.discard_noise();
            return;
        }
        if self.splitter.paused() || self.splitter.lull() || self.changed.elapsed() > STALE {
            let split = self.splitter.audio().len();
            if self.volatile.is_empty() {
                self.close(split, emit);
            } else {
                self.request_end(false);
            }
        }
    }

    fn cut(&mut self, early: usize) {
        if let Some(request) = &mut self.request {
            // A caption is ending already. What came after it may need a cut of its own.
            request.cut = true;
            let since = self.splitter.audio().len() - request.split;
            self.cut = self.splitter.voiced() > request.split && since > early;
        } else {
            // The recognizer can hear words that the voice detector has missed.
            self.cut = self.splitter.under_way(early) || early == 0 && self.caption().is_some();
        }
    }

    fn cutting(&self) -> bool {
        self.cut || self.request.as_ref().is_some_and(|request| request.cut)
    }

    fn finish(mut self: Box<Self>, emit: Emit) {
        // The request itself stays, as its answer says where the caption ends.
        if let Some(request) = &mut self.request {
            let held = std::mem::take(&mut request.held);
            self.send(&held);
        }
        if !self.handle.is_null() {
            unsafe { apple_speech_stop(self.handle) };
            self.handle = std::ptr::null_mut();
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        while let Ok(message) = self
            .messages
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            if self.handle_message(message, emit) {
                break;
            }
        }
        self.close(0, emit);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn an_answer_after_the_end_sends_no_more_audio() {
        let voice_model = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/silero_vad.onnx");
        let (sender, messages) = mpsc::channel();
        let now = Instant::now();
        let engine = Box::new(Apple {
            // As after `apple_speech_stop`: Swift would crash on it.
            handle: std::ptr::null_mut(),
            messages,
            splitter: Splitter::new(Path::new(voice_model)).unwrap(),
            ready: true,
            finalized: String::new(),
            volatile: "聽日".into(),
            changed: now,
            request: Some(Request {
                split: 0,
                made: now,
                flushed: now,
                cut: false,
                held: vec![1; 800],
            }),
            cut: false,
        });
        for message in [
            Message::Final("聽日見".into()),
            Message::Final("拜拜".into()),
            Message::Closed,
        ] {
            sender.send(message).ok().unwrap();
        }
        let mut captions = Vec::new();
        engine.finish(&mut |event| {
            if let Event::Final(text) = event {
                captions.push(text);
            }
        });
        assert_eq!(captions, ["聽日見", "拜拜"]);
    }
}
