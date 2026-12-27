use anyhow::Error;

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
    Failed(Failure),
}

/// Why an engine cannot continue, followed by what caused that. Others may see the first, but not the rest.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure(Vec<String>);

impl From<&str> for Failure {
    fn from(reason: &str) -> Self {
        Self(vec![reason.to_owned()])
    }
}

impl From<String> for Failure {
    fn from(reason: String) -> Self {
        Self(vec![reason])
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self(error.chain().map(ToString::to_string).collect())
    }
}

impl From<Failure> for Error {
    fn from(failure: Failure) -> Self {
        let mut reasons = failure.0.into_iter().rev();
        let cause = Error::msg(reasons.next().unwrap_or_default());
        reasons.fold(cause, |error, reason| error.context(reason))
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_keeps_its_cause_apart() {
        let error = Error::msg("/Users/me/model.onnx").context("cannot load");
        let error = Error::from(Failure::from(error));
        assert_eq!(error.to_string(), "cannot load");
        assert_eq!(format!("{error:#}"), "cannot load: /Users/me/model.onnx");
    }
}
