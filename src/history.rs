//! What was said earlier in the conversation, so that the LLM understands what it is about.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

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
pub struct History {
    entries: Mutex<VecDeque<Entry>>,
    /// Counts up each time it is cleared.
    era: AtomicU64,
}

impl History {
    /// Ask for it before looking at the settings that a caption is translated with.
    pub fn era(&self) -> u64 {
        self.era.load(Ordering::SeqCst)
    }

    /// `caption` counts up with each caption. Translations can finish in another order. One from before the
    /// history was cleared belongs to another conversation, or was made with other instructions.
    pub fn add(&self, era: u64, caption: u64, receiver: String, exchange: Exchange) {
        let mut entries = self.entries.lock().unwrap();
        if era != self.era() {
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
        let entries = self.entries.lock().unwrap();
        let mut found: Vec<Exchange> = entries
            .iter()
            .rev()
            .filter(|entry| entry.caption < caption && entry.receiver == receiver)
            .take(count)
            .map(|entry| entry.exchange.clone())
            .collect();
        found.reverse();
        found
    }

    pub fn clear(&self) {
        let mut entries = self.entries.lock().unwrap();
        self.era.fetch_add(1, Ordering::SeqCst);
        entries.clear();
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
                history.era(),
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
        let era = history.era();
        history.clear();
        history.add(era, 1, "a".into(), exchange("上一段"));
        assert!(history.before(9, 9, "a").is_empty());
        history.add(history.era(), 2, "a".into(), exchange("這一段"));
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
            history.add(0, caption, receiver.into(), exchange);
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
