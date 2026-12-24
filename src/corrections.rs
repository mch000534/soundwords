use std::sync::{Arc, RwLock};

use ferrous_opencc::{OpenCC, config::BuiltinConfig};

use crate::engine::{Emit, Engine, Event};
use crate::llm::Term;

/// The dictionary's entries that correct what the engine mishears, such as 陳志明 → 陳智明.
/// Clones share them, so that changes reach engines that are already running.
#[derive(Clone, Default)]
pub struct Corrections(Arc<RwLock<Vec<Term>>>);

impl Corrections {
    /// Takes the entries that are corrections out of the whole dictionary.
    pub fn set(&self, glossary: &[Term]) {
        let mut terms: Vec<Term> = glossary
            .iter()
            .filter(|term| looks_misheard(term))
            .cloned()
            .collect();
        if !terms.is_empty()
            && let Ok(simplify) = OpenCC::from_config(BuiltinConfig::T2s)
        {
            // 中環 → 中环 is for translations into Simplified Chinese.
            terms.retain(|term| simplify.convert(&term.source) != term.translation);
        }
        // So that a name is not cut up by an entry for a part of it.
        terms.sort_by_key(|term| std::cmp::Reverse(term.source.len()));
        *self.0.write().unwrap() = terms;
    }

    /// Goes through the text once, so that corrections do not apply to each other.
    pub fn apply(&self, text: String) -> String {
        let terms = self.0.read().unwrap();
        if !terms.iter().any(|term| text.contains(&term.source)) {
            return text;
        }
        let mut corrected = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(char) = rest.chars().next() {
            if let Some(term) = terms.iter().find(|term| rest.starts_with(&term.source)) {
                corrected.push_str(&term.translation);
                rest = &rest[term.source.len()..];
            } else {
                corrected.push(char);
                rest = &rest[char.len_utf8()..];
            }
        }
        corrected
    }
}

/// Whether both sides are Chinese, equally long and partly the same.
fn looks_misheard(term: &Term) -> bool {
    let chinese = |text: &str| {
        text.chars().all(|char| {
            matches!(char, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
        })
    };
    let (source, right) = (&term.source, &term.translation);
    source != right
        && chinese(source)
        && chinese(right)
        && source.chars().count() == right.chars().count()
        && source.chars().zip(right.chars()).any(|(a, b)| a == b)
}

/// An engine whose text has been corrected.
pub struct Corrected {
    pub engine: Box<dyn Engine>,
    pub corrections: Corrections,
}

impl Engine for Corrected {
    fn push(&mut self, samples: &[f32]) {
        self.engine.push(samples);
    }

    fn poll(&mut self, emit: Emit) {
        let Self {
            engine,
            corrections,
        } = self;
        engine.poll(&mut |event| emit(correct(corrections, event)));
    }

    fn cut(&mut self, early: usize) {
        self.engine.cut(early);
    }

    fn cutting(&self) -> bool {
        self.engine.cutting()
    }

    fn finish(self: Box<Self>, emit: Emit) {
        let Self {
            engine,
            corrections,
        } = *self;
        engine.finish(&mut |event| emit(correct(&corrections, event)));
    }
}

fn correct(corrections: &Corrections, event: Event) -> Event {
    match event {
        Event::Partial(text) => Event::Partial(corrections.apply(text)),
        Event::Final(text) => Event::Final(corrections.apply(text)),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corrections(pairs: &[(&str, &str)]) -> Corrections {
        let terms: Vec<Term> = pairs
            .iter()
            .map(|(source, translation)| Term {
                source: (*source).into(),
                translation: (*translation).into(),
            })
            .collect();
        let corrections = Corrections::default();
        corrections.set(&terms);
        corrections
    }

    #[test]
    fn misheard_names_are_corrected() {
        let corrections =
            corrections(&[("陳志明", "陳智明"), ("陳志峰", "陳志峯"), ("黃生", "王生")]);
        for (heard, right) in [
            ("我搵陳志明，陳志明唔喺度", "我搵陳智明，陳智明唔喺度"),
            ("陳志峰同黃生", "陳志峯同王生"),
            ("陳智明 call 咗我", "陳智明 call 咗我"),
            ("", ""),
        ] {
            assert_eq!(corrections.apply(heard.into()), right);
        }
    }

    #[test]
    fn translations_leave_the_original_alone() {
        let text = "佢哋喺中環搭港鐵，阿Ken話啲質素好";
        let corrections = corrections(&[
            ("港鐵", "MTR"),
            ("中環", "中环"),
            ("質素", "质量"),
            ("佢哋", "他們"),
            ("阿Ken", "Ken"),
            ("搭", "乘"),
        ]);
        assert_eq!(corrections.apply(text.into()), text);
    }

    #[test]
    fn corrections_do_not_apply_to_each_other() {
        let corrections = corrections(&[("志明", "智明"), ("智明", "志明"), ("陳志明", "陳子明")]);
        assert_eq!(corrections.apply("志明智明陳志明".into()), "智明志明陳子明");
    }

    #[test]
    fn changes_reach_a_running_engine() {
        struct Fake;
        impl Engine for Fake {
            fn push(&mut self, _: &[f32]) {}
            fn poll(&mut self, emit: Emit) {
                emit(Event::Partial("陳志明".into()));
            }
            fn cut(&mut self, _: usize) {}
            fn cutting(&self) -> bool {
                false
            }
            fn finish(self: Box<Self>, emit: Emit) {
                emit(Event::Final("陳志明".into()));
            }
        }
        let corrections = Corrections::default();
        let mut engine = Box::new(Corrected {
            engine: Box::new(Fake),
            corrections: corrections.clone(),
        });
        let mut events = Vec::new();
        engine.poll(&mut |event| events.push(event));
        corrections.set(&[Term {
            source: "陳志明".into(),
            translation: "陳智明".into(),
        }]);
        engine.poll(&mut |event| events.push(event));
        engine.finish(&mut |event| events.push(event));
        assert_eq!(
            events,
            [
                Event::Partial("陳志明".into()),
                Event::Partial("陳智明".into()),
                Event::Final("陳智明".into()),
            ]
        );
    }
}
