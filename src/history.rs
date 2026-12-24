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
pub struct History(Mutex<VecDeque<Entry>>);

impl History {
    /// `caption` counts up with each caption. Translations can finish in another order.
    pub fn add(&self, caption: u64, receiver: String, exchange: Exchange) {
        let mut entries = self.0.lock().unwrap();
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
        let entries = self.0.lock().unwrap();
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
        self.0.lock().unwrap().clear();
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
    fn captions_only_go_to_where_they_were_translated() {
        let history = History::default();
        for (caption, receiver) in [(1, "local"), (2, "cloud"), (3, "local")] {
            let exchange = Exchange {
                source: caption.to_string(),
                translation: String::new(),
            };
            history.add(caption, receiver.into(), exchange);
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
