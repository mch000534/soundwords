//! What was said earlier in the conversation, so that the LLM understands what it is about.

use std::collections::VecDeque;
use std::sync::Mutex;

use crate::llm::Exchange;

/// How many captions the user can have sent along.
pub const MOST: usize = 30;

/// The latest captions that have been translated, kept in memory only. As the LLM has already been sent
/// all of them, sending them again tells it nothing new about the user.
#[derive(Default)]
pub struct History(Mutex<VecDeque<(u64, Exchange)>>);

impl History {
    /// `caption` counts up with each caption. Translations can finish in another order.
    pub fn add(&self, caption: u64, exchange: Exchange) {
        let mut exchanges = self.0.lock().unwrap();
        let place = exchanges.partition_point(|(other, _)| *other < caption);
        exchanges.insert(place, (caption, exchange));
        if exchanges.len() > MOST {
            exchanges.pop_front();
        }
    }

    /// The last `count` captions before this one, oldest first.
    pub fn before(&self, caption: u64, count: usize) -> Vec<Exchange> {
        let exchanges = self.0.lock().unwrap();
        let end = exchanges.partition_point(|(other, _)| *other < caption);
        exchanges
            .range(end.saturating_sub(count)..end)
            .map(|(_, exchange)| exchange.clone())
            .collect()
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
                Exchange {
                    source: caption.to_string(),
                    translation: String::new(),
                },
            );
        };
        let before = |caption, count| -> Vec<String> {
            let exchanges = history.before(caption, count);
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
}
