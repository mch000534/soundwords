//! What was said earlier in the conversation, so that the LLM understands what it is about.

use std::collections::VecDeque;
use std::sync::Mutex;

use crate::llm::Exchange;

/// How many captions the user can have sent along.
pub const MOST: usize = 30;

struct Entry {
    caption: u64,
    /// The `Endpoint::receiver` that translated it.
    receiver: String,
    exchange: Exchange,
}

/// The latest captions that have been translated, kept in memory only. Each is only sent again to where it
/// was translated, which tells that LLM nothing new about the user.
#[derive(Default)]
pub struct History(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    entries: VecDeque<Entry>,
    now: Era,
}

/// What a caption belongs to.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Era {
    /// Counts up with each session of the captions.
    conversation: u64,
    /// Counts up each time the instructions for translations change.
    wording: u64,
}

impl History {
    /// Clears it for a new conversation, and returns which one that is. The one before may still have its last
    /// caption to finish.
    pub fn begin(&self) -> u64 {
        let mut inner = self.0.lock().unwrap();
        inner.entries.clear();
        inner.now.conversation += 1;
        inner.now.conversation
    }

    /// Ask for it before looking at the settings that a caption is translated with. `conversation` is from
    /// `begin`.
    pub fn era(&self, conversation: u64) -> Era {
        Era {
            conversation,
            ..self.0.lock().unwrap().now
        }
    }

    pub fn is_current(&self, era: Era) -> bool {
        self.0.lock().unwrap().now == era
    }

    /// `caption` counts up with each caption. Translations can finish in another order. One of another era
    /// belongs to another conversation, or was made with other instructions.
    pub fn add(&self, era: Era, caption: u64, receiver: String, exchange: Exchange) {
        let Inner { entries, now } = &mut *self.0.lock().unwrap();
        if era != *now {
            return;
        }
        let place = entries.partition_point(|entry| entry.caption < caption);
        let entry = Entry {
            caption,
            receiver,
            exchange,
        };
        entries.insert(place, entry);
        if entries.len() > MOST {
            entries.pop_front();
        }
    }

    /// The last `count` captions before this one that the receiver knows, oldest first.
    pub fn before(&self, caption: u64, count: usize, receiver: &str) -> Vec<Exchange> {
        let inner = self.0.lock().unwrap();
        let mut found: Vec<Exchange> = inner
            .entries
            .iter()
            .rev()
            .filter(|entry| entry.caption < caption && entry.receiver == receiver)
            .take(count)
            .map(|entry| entry.exchange.clone())
            .collect();
        found.reverse();
        found
    }

    /// For when the instructions change.
    pub fn clear(&self) {
        let mut inner = self.0.lock().unwrap();
        inner.entries.clear();
        inner.now.wording += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_latest_captions_before_one_are_given_in_order() {
        let history = History::default();
        let add = |caption: u64| {
            history.add(
                history.era(0),
                caption,
                "a".into(),
                Exchange {
                    source: caption.to_string(),
                    translation: String::new(),
                },
            );
        };
        let before = |caption, count| -> Vec<String> {
            let exchanges = history.before(caption, count, "a");
            exchanges.into_iter().map(|one| one.source).collect()
        };
        [1, 3, 2, 5].into_iter().for_each(add);
        assert_eq!(before(5, 2), ["2", "3"]);
        assert_eq!(before(9, 9), ["1", "2", "3", "5"]);
        assert!(before(1, 3).is_empty() && before(9, 0).is_empty());
        (6..50).for_each(add);
        assert_eq!(before(99, 99).len(), MOST);
        history.clear();
        assert!(before(99, 99).is_empty());
    }

    #[test]
    fn a_late_translation_does_not_bring_back_the_last_conversation() {
        let history = History::default();
        let exchange = |source: &str| Exchange {
            source: source.into(),
            translation: String::new(),
        };
        let first = history.begin();
        let era = history.era(first);
        history.clear();
        history.add(era, 1, "a".into(), exchange("舊的指示"));
        let second = history.begin();
        // Heard before the first one was stopped, but only recognized now.
        let late = history.era(first);
        assert!(!history.is_current(late));
        history.add(late, 2, "a".into(), exchange("上一段"));
        assert!(history.before(9, 9, "a").is_empty());
        let era = history.era(second);
        assert!(history.is_current(era));
        history.add(era, 3, "a".into(), exchange("這一段"));
        assert_eq!(history.before(9, 9, "a")[0].source, "這一段");
    }

    #[test]
    fn captions_only_go_to_where_they_were_translated() {
        let history = History::default();
        for (caption, receiver) in [(1, "local"), (2, "cloud"), (3, "local")] {
            let exchange = Exchange {
                source: caption.to_string(),
                translation: String::new(),
            };
            history.add(Era::default(), caption, receiver.into(), exchange);
        }
        let known = |receiver| -> Vec<String> {
            let exchanges = history.before(9, 9, receiver);
            exchanges.into_iter().map(|one| one.source).collect()
        };
        assert_eq!(known("cloud"), ["2"]);
        assert_eq!(known("local"), ["1", "3"]);
        assert!(known("other").is_empty());
    }
}
