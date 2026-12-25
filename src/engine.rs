pub const SAMPLE_RATE: i32 = 16_000;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// macOS is downloading its own speech model.
    Installing,
    Listening,
    /// The Mac's own audio is being recorded, but has been silent so far.
    Inaudible,
    /// The caption being spoken right now; replaces the previous partial.
    Partial(String),
    /// When the caption that finishes next was spoken, in samples since the engine began to listen.
    Span(usize, usize),
    /// The finished caption.
    Final(String),
    /// The engine cannot continue.
    Failed(String),
}

pub type Emit<'a> = &'a mut dyn FnMut(Event);

/// Turns 16 kHz mono audio into captions.
pub trait Engine {
    fn push(&mut self, samples: &[f32]);
    fn poll(&mut self, emit: Emit);
    /// Ends the caption here instead of at a pause, in one of the next polls. One that began within the
    /// last `early` samples goes on.
    fn cut(&mut self, early: usize);
    /// Whether there is a cut that has not been made yet.
    fn cutting(&self) -> bool;
    /// Flushes whatever has been spoken so far.
    fn finish(self: Box<Self>, emit: Emit);
}
