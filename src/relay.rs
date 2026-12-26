//! Lets voice input use what the captions hear, so that both have the same text and the speech model is
//! loaded once.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::engine::{Engine, Event, SAMPLE_RATE};

/// A caption that began this shortly before the guest arrived is theirs: people start to speak while they
/// are still pressing the key. An older one ends there, and is not passed on.
const EARLY: usize = SAMPLE_RATE as usize;
/// Goes on listening for this long after the guest leaves, so that the last word is not cut off.
pub const TAIL: Duration = Duration::from_millis(300);

/// Where guests ask to join one session of the captions.
#[derive(Clone, Default)]
pub struct Relay {
    door: Arc<Mutex<Door>>,
    /// See `confidential`.
    confidential: Arc<AtomicBool>,
    /// See `dictated`.
    dictated: Arc<AtomicBool>,
}

#[derive(Default)]
struct Door {
    open: bool,
    waiting: Option<Guest>,
}

struct Guest {
    events: Sender<Event>,
    leave: Arc<AtomicBool>,
    /// What the guest hears must stay on this Mac, which can become so during the visit.
    confidential: Arc<AtomicBool>,
    stage: Stage,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    /// The caption from before is being finished.
    Joining,
    Listening,
    /// Has asked to leave, and stays for the last word.
    Tail(Instant),
    /// The last caption is being finished.
    Leaving,
}

impl Relay {
    /// Passes on what is said from now until `leave` is set, and then closes the channel. If it closes
    /// before that, the captions have stopped. Returns `None` if they cannot be shared right now.
    pub fn join(
        &self,
        leave: Arc<AtomicBool>,
        confidential: Arc<AtomicBool>,
    ) -> Option<Receiver<Event>> {
        let mut door = self.door.lock().unwrap();
        if !door.open {
            return None;
        }
        let (events, receiver) = mpsc::channel();
        door.waiting = Some(Guest {
            events,
            leave,
            confidential,
            stage: Stage::Joining,
        });
        Some(receiver)
    }

    /// Whether the caption that the session emits right now has what a guest said in confidence. Ask on
    /// the session's thread.
    pub fn confidential(&self) -> bool {
        self.confidential.load(Ordering::Relaxed)
    }

    /// The same for anything a guest said.
    pub fn dictated(&self) -> bool {
        self.dictated.load(Ordering::Relaxed)
    }
}

/// The session's end of the relay.
pub struct Host {
    relay: Relay,
    guest: Option<Guest>,
}

impl Host {
    pub fn new(relay: Relay) -> Self {
        Self { relay, guest: None }
    }

    /// Lets guests in, once the engine is listening.
    pub fn open(&self) {
        self.relay.door.lock().unwrap().open = true;
    }

    /// Call this before each poll of the engine.
    pub fn prepare(&mut self, engine: &mut dyn Engine) {
        if let Some(guest) = self.relay.door.lock().unwrap().waiting.take() {
            engine.cut(EARLY);
            self.guest = Some(guest);
        }
        let Some(guest) = &mut self.guest else {
            return;
        };
        if guest.stage == Stage::Listening && guest.leave.load(Ordering::Relaxed) {
            guest.stage = Stage::Tail(Instant::now());
        }
        if let Stage::Tail(since) = guest.stage
            && since.elapsed() >= TAIL
        {
            engine.cut(0);
            guest.stage = Stage::Leaving;
        }
    }

    /// Call this with each event before anyone else gets it.
    pub fn pass_on(&self, event: &Event) {
        let guest = self
            .guest
            .as_ref()
            .filter(|guest| guest.stage != Stage::Joining);
        let confidential = guest.is_some_and(|guest| guest.confidential.load(Ordering::Relaxed));
        self.relay
            .confidential
            .store(confidential, Ordering::Relaxed);
        self.relay
            .dictated
            .store(guest.is_some(), Ordering::Relaxed);
        if let Some(guest) = guest {
            let _ = guest.events.send(event.clone());
        }
    }

    /// Call this after each poll of the engine.
    pub fn settle(&mut self, engine: &dyn Engine) {
        let Some(guest) = &mut self.guest else {
            return;
        };
        if engine.cutting() {
            return;
        }
        match guest.stage {
            Stage::Joining => guest.stage = Stage::Listening,
            Stage::Leaving => self.guest = None,
            Stage::Listening | Stage::Tail(_) => {}
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        *self.relay.door.lock().unwrap() = Door::default();
        self.relay.confidential.store(false, Ordering::Relaxed);
        self.relay.dictated.store(false, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Emit;

    /// Finishes a cut at the second poll after it, as Apple's recognizer needs time to answer.
    #[derive(Default)]
    struct Fake {
        text: String,
        cuts: Vec<usize>,
        left: usize,
    }

    impl Engine for Fake {
        fn push(&mut self, _: &[f32]) {}
        fn poll(&mut self, emit: Emit) {
            if self.left > 0 {
                self.left -= 1;
                if self.left == 0 {
                    emit(Event::Final(std::mem::take(&mut self.text)));
                    return;
                }
            }
            emit(Event::Partial(self.text.clone()));
        }
        fn cut(&mut self, early: usize) {
            self.cuts.push(early);
            self.left = 2;
        }
        fn cutting(&self) -> bool {
            self.left > 0
        }
        fn finish(self: Box<Self>, _: Emit) {}
    }

    fn secret(on: bool) -> Arc<AtomicBool> {
        Arc::new(AtomicBool::new(on))
    }

    #[test]
    fn a_visit_can_become_confidential() {
        let relay = Relay::default();
        let confidential = secret(false);
        let mut host = Host::new(relay.clone());
        host.open();
        let _events = relay.join(Arc::default(), confidential.clone()).unwrap();
        let mut engine = Fake::default();
        for _ in 0..3 {
            step(&mut host, &mut engine);
        }
        assert!(relay.dictated() && !relay.confidential());
        confidential.store(true, Ordering::Relaxed);
        step(&mut host, &mut engine);
        assert!(relay.confidential());
    }

    fn step(host: &mut Host, engine: &mut Fake) {
        host.prepare(engine);
        engine.poll(&mut |event| host.pass_on(&event));
        host.settle(engine);
    }

    #[test]
    fn a_guest_hears_only_what_is_said_during_the_visit() {
        let relay = Relay::default();
        let leave = Arc::new(AtomicBool::new(false));
        assert!(
            relay.join(leave.clone(), secret(true)).is_none(),
            "not listening yet"
        );

        let mut host = Host::new(relay.clone());
        host.open();
        let mut engine = Fake {
            text: "之前".into(),
            ..Fake::default()
        };
        step(&mut host, &mut engine);
        let events = relay.join(leave.clone(), secret(true)).unwrap();
        step(&mut host, &mut engine);
        step(&mut host, &mut engine);
        assert!(events.try_recv().is_err(), "the caption from before");
        assert!(!relay.confidential() && !relay.dictated());

        engine.text = "我說".into();
        step(&mut host, &mut engine);
        leave.store(true, Ordering::Relaxed);
        step(&mut host, &mut engine);
        assert_eq!(engine.cuts, [EARLY], "waits for the last word");
        std::thread::sleep(TAIL);
        engine.text = "我說完".into();
        step(&mut host, &mut engine);
        step(&mut host, &mut engine);
        assert!(relay.confidential(), "the last caption of the guest");
        assert!(relay.dictated());
        engine.text = "之後".into();
        step(&mut host, &mut engine);
        assert!(!relay.confidential() && !relay.dictated());
        assert_eq!(engine.cuts, [EARLY, 0]);
        let heard: Vec<Event> = events.iter().collect();
        assert_eq!(heard.first(), Some(&Event::Partial("我說".into())));
        assert_eq!(heard.last(), Some(&Event::Final("我說完".into())));
    }

    #[test]
    fn the_guest_is_told_when_the_captions_stop() {
        let relay = Relay::default();
        let host = Host::new(relay.clone());
        host.open();
        let events = relay.join(Arc::default(), secret(false)).unwrap();
        drop(host);
        assert!(events.recv().is_err());
        assert!(relay.join(Arc::default(), secret(false)).is_none());
    }
}
