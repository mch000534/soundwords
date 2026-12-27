//! Which way to translate when two people talk in different languages. It goes by the writing, as the speech
//! engines do not reliably say which language they heard. Where that does not tell, the LLM decides.

use std::ops::Range;

/// How the settings name it. Any other language than the presets is described in English as well.
pub const CANTONESE: &str = "spoken Cantonese in Traditional Chinese characters";

/// English words in a row that are more than a Cantonese speaker mixes in.
const SENTENCE: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Script {
    Chinese,
    Japanese,
    Korean,
    Latin,
}

/// What one of the preset languages is written in.
fn script(language: &str) -> Option<Script> {
    match language {
        "written" | "mandarin" | CANTONESE => Some(Script::Chinese),
        "ja" => Some(Script::Japanese),
        "ko" => Some(Script::Korean),
        "en" => Some(Script::Latin),
        _ => None,
    }
}

fn is_han(char: char) -> bool {
    matches!(char, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
}

fn is_asian(char: char) -> bool {
    is_han(char) || matches!(char, '\u{3041}'..='\u{30ff}' | '\u{ac00}'..='\u{d7af}')
}

/// What a caption is mainly written in, or `None` if that is not clear, as when two people are in it.
fn written_in(text: &str) -> Option<Script> {
    let (mut han, mut kana, mut hangul, mut words, mut row, mut longest) = (0, 0, 0, 0, 0, 0);
    let mut in_word = false;
    for char in text.chars() {
        let count = match char {
            _ if is_han(char) => &mut han,
            '\u{3041}'..='\u{30ff}' => &mut kana,
            '\u{ac00}'..='\u{d7af}' => &mut hangul,
            _ => {
                let letter = char.is_alphabetic() || in_word && "'’".contains(char);
                if letter && !in_word {
                    words += 1;
                    row += 1;
                    longest = longest.max(row);
                }
                in_word = letter;
                continue;
            }
        };
        *count += 1;
        in_word = false;
        row = 0;
    }
    let asian = han + kana + hangul;
    if asian == 0 {
        return (words > 0).then_some(Script::Latin);
    }
    if asian > 1 && longest >= SENTENCE || words > asian {
        // A name in an English sentence, or someone else.
        return (words >= asian * 3).then_some(Script::Latin);
    }
    match (kana, hangul) {
        (0, 0) => Some(Script::Chinese),
        (_, 0) => Some(Script::Japanese),
        (0, _) if hangul > han => Some(Script::Korean),
        _ => None,
    }
}

/// Whether two of the settings' languages are the same when spoken, so that nothing could be told apart.
pub fn same(one: &str, other: &str) -> bool {
    let cantonese = |language| matches!(language, "written" | CANTONESE);
    one == other || cantonese(one) && cantonese(other)
}

/// Which of the two spoken Chinese languages a caption is in, by the words that only one of them has.
fn cantonese(text: &str) -> Option<bool> {
    const CANTONESE_ONLY: &str = "嘅咗喺哋冇嚟啲唔佢睇嗰乜嘢咁噉俾畀啱攞搵揾係咩囉喎啫嘥諗谂";
    const MANDARIN_ONLY: &str = "的了是不他她们們在這这那没沒吗嗎吧什么麼谁誰哪给給";
    let count = |words: &str| text.chars().filter(|char| words.contains(*char)).count();
    let (cantonese, mandarin) = (count(CANTONESE_ONLY), count(MANDARIN_ONLY));
    (cantonese != mandarin).then_some(cantonese > mandarin)
}

/// The language to translate a caption into: `back` if it is in `target`, and otherwise `target`. `None` if
/// the writing does not tell.
fn towards<'a>(text: &str, target: &'a str, back: &'a str) -> Option<&'a str> {
    let (ours, theirs) = (script(target)?, script(back)?);
    let heard_ours = if ours == theirs {
        // Two languages with the same writing are only ever Cantonese and Mandarin.
        cantonese(text)? != (target == "mandarin")
    } else {
        let heard = written_in(text)?;
        let japanese = [ours, theirs].contains(&Script::Japanese);
        // Short Japanese can do without kana.
        if heard == Script::Chinese && japanese && text.chars().count() < 5 {
            return None;
        }
        heard == ours
    };
    Some(if heard_ours { back } else { target })
}

/// What a sentence is written in, if nobody could take it for the other language with some words mixed in.
fn clearly(sentence: &str) -> Option<Script> {
    let asian = sentence.chars().filter(|char| is_asian(*char)).count();
    let words = sentence
        .split(|char: char| !char.is_alphabetic() && !"'’".contains(char) || is_asian(char))
        .filter(|word| word.contains(char::is_alphabetic))
        .count();
    match (asian, words) {
        // Cantonese speakers say OK and thank you as well.
        (0, 3..) => Some(Script::Latin),
        (2.., _) if asian > words * 2 => written_in(sentence),
        _ => None,
    }
}

/// Divides a text where a sentence ends and the next is in another language. A sentence that could be in
/// either stays with the one before.
fn turns(text: &str) -> Vec<(&str, Script)> {
    let mut turns: Vec<(Range<usize>, Script)> = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, char)) = chars.next() {
        let next = chars.peek().map(|(_, next)| *next);
        let ends = match char {
            '。' | '！' | '？' => true,
            // Not in 3.5 or example.com.
            '.' | '!' | '?' => next.is_some_and(|next| next.is_whitespace() || is_asian(next)),
            _ => false,
        };
        if !ends && next.is_some() {
            continue;
        }
        let end = at + char.len_utf8();
        let spoken = clearly(&text[start..end]);
        match (turns.last_mut(), spoken) {
            (Some((range, last)), Some(spoken)) if *last != spoken => {
                range.end = start;
                turns.push((start..end, spoken));
            }
            (Some((range, _)), _) => range.end = end,
            // With whatever came before it.
            (None, Some(spoken)) => turns.push((0..end, spoken)),
            (None, None) => {}
        }
        start = end;
    }
    turns
        .into_iter()
        .map(|(range, spoken)| (text[range].trim(), spoken))
        .collect()
}

/// Whole sentences in Latin letters, as ranges of bytes.
fn latin_sentences(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let (mut start, mut words, mut in_word) = (0, 0, false);
    for (at, char) in text.char_indices().chain([(text.len(), '。')]) {
        if at == text.len() || is_asian(char) {
            if words >= SENTENCE {
                found.push(start..at);
            }
            (words, in_word) = (0, false);
            continue;
        }
        let letter = char.is_alphabetic() || in_word && "'’".contains(char);
        if letter && !in_word {
            if words == 0 {
                start = at;
            }
            words += 1;
        }
        in_word = letter;
    }
    found
}

/// Divides a caption in which both people speak into what each of them said, with the language to translate
/// that into; see `towards`. Nearly always, that is all of it.
pub fn parts<'a, 'b>(
    text: &'b str,
    target: &'a str,
    back: &'a str,
) -> Vec<(&'b str, Option<&'a str>)> {
    let whole = vec![(text, towards(text, target, back))];
    let (Some(ours), Some(theirs)) = (script(target), script(back)) else {
        return whole;
    };
    if ours == theirs || ![ours, theirs].contains(&Script::Latin) {
        return whole;
    }
    // Before the caption as a whole, in which a short answer would not count.
    let turns = turns(text);
    if turns.len() > 1
        && turns
            .iter()
            .all(|(_, spoken)| [ours, theirs].contains(spoken))
    {
        return turns
            .into_iter()
            .map(|(turn, spoken)| (turn, Some(if spoken == ours { back } else { target })))
            .collect();
    }
    if whole[0].1.is_some() {
        return whole;
    }
    let mut pieces = Vec::new();
    let mut from = 0;
    for range in latin_sentences(text) {
        pieces.extend([&text[from..range.start], &text[range.clone()]]);
        from = range.end;
    }
    pieces.push(&text[from..]);
    let parts: Vec<_> = pieces
        .into_iter()
        .map(|piece| {
            piece.trim_matches(|char: char| char.is_whitespace() || "，。、".contains(char))
        })
        .filter(|piece| piece.contains(char::is_alphanumeric))
        .map(|piece| (piece, towards(piece, target, back)))
        .collect();
    if parts.is_empty() { whole } else { parts }
}

/// Like `parts`, for a subtitle that can be a fragment of a sentence. That tells more than the fragment, which
/// may be nothing but a borrowed name, unless the fragment clearly is in the other language.
pub fn parts_within<'a, 'b>(
    text: &'b str,
    sentence: &str,
    target: &'a str,
    back: &'a str,
) -> Vec<(&'b str, Option<&'a str>)> {
    let own = parts(text, target, back);
    let clear = script(target) != script(back) && clearly(text).is_some();
    if own.len() > 1 || clear && own[0].1.is_some() {
        return own;
    }
    match parts(sentence, target, back)[..] {
        [(_, Some(towards))] => vec![(text, Some(towards))],
        _ => own,
    }
}

/// How to tell the LLM which language a caption may be in, when the other one is `than`.
pub fn spoken<'a>(language: &'a str, than: &str) -> &'a str {
    let both_chinese = script(than) == Some(Script::Chinese);
    match language {
        "written" | CANTONESE if both_chinese => "Cantonese",
        "mandarin" if both_chinese => "Mandarin",
        "written" | "mandarin" | CANTONESE => "Chinese, which includes Cantonese",
        "en" => "English",
        "ja" => "Japanese",
        "ko" => "Korean",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_side_gets_the_language_of_the_other() {
        for text in [
            "你好，我想問下最近嘅地鐵站喺邊度？",
            "你send個email俾我，我check完就覆你",
            "check咗email未",
            "好呀",
            "今次尋尋覓覓終於揾到 my princess肯借個場畀我哋玩",
        ] {
            assert_eq!(towards(text, "written", "en"), Some("en"), "{text}");
            assert_eq!(towards(text, "en", CANTONESE), Some("en"), "{text}");
        }
        for text in [
            "Yes,",
            "I don't think that's a problem",
            "Please ask Mr 陳 to call me back before the end of the day",
        ] {
            assert_eq!(towards(text, "written", "en"), Some("written"), "{text}");
            assert_eq!(towards(text, "en", CANTONESE), Some(CANTONESE), "{text}");
        }
        assert_eq!(towards("明日は休みです", "ja", "ko"), Some("ko"));
        assert_eq!(towards("내일 만나요", "ja", "ko"), Some("ja"));
        assert_eq!(towards("明日は休みです", "written", "ja"), Some("written"));
        // Someone who speaks neither is translated as without a second language.
        assert_eq!(towards("내일 만나요", "written", "en"), Some("written"));
    }

    #[test]
    fn the_llm_decides_when_the_writing_does_not_tell() {
        for text in [
            "請問去中環點行呀？Go straight and then turn left.",
            "你好。Hello, nice to meet you.",
            "123",
            "",
        ] {
            assert_eq!(towards(text, "written", "en"), None, "{text}");
        }
        assert_eq!(towards("你好", "mandarin", CANTONESE), None);
        assert_eq!(towards("Bonjour", "French", "en"), None);
        assert_eq!(towards("了解", "ja", "written"), None);
    }

    #[test]
    fn cantonese_and_mandarin_are_told_apart_by_their_words() {
        for (text, mandarin) in [
            ("唔該請問洗手間喺邊度", false),
            ("你哋幾點收工", false),
            ("洗手间在二楼，电梯旁边", true),
            ("我們明天不上班", true),
        ] {
            let (first, second) = if mandarin {
                (CANTONESE, "written")
            } else {
                ("mandarin", "mandarin")
            };
            assert_eq!(towards(text, "mandarin", CANTONESE), Some(first), "{text}");
            assert_eq!(towards(text, "written", "mandarin"), Some(second), "{text}");
        }
    }

    #[test]
    fn two_people_in_one_caption_are_translated_separately() {
        let divided = |text| parts(text, "written", "en");
        assert_eq!(
            divided("呢個價錢可唔可以平少少呀？I'm sorry, this is our final price. 咁好啦"),
            [
                ("呢個價錢可唔可以平少少呀？", Some("en")),
                ("I'm sorry, this is our final price.", Some("written")),
                ("咁好啦", Some("en")),
            ]
        );
        // The recognizer does not always write punctuation.
        assert_eq!(
            divided("你好Hello, nice to meet you"),
            [
                ("你好", Some("en")),
                ("Hello, nice to meet you", Some("written"))
            ]
        );
        for whole in [
            "你send個email俾我",
            "Please ask Mr 陳 to call me back tomorrow",
            "123",
            "",
        ] {
            assert_eq!(divided(whole).len(), 1, "{whole}");
        }
        assert_eq!(
            parts("你好 bonjour et bienvenue à tous", "French", "written").len(),
            1
        );
    }

    #[test]
    fn how_long_an_answer_is_does_not_change_who_it_is_for() {
        for (text, first, second) in [
            (
                "你好。Hello, nice to meet you.",
                "你好。",
                "Hello, nice to meet you.",
            ),
            (
                "你好。Hello, nice to meet you today.",
                "你好。",
                "Hello, nice to meet you today.",
            ),
            (
                "你聽日得唔得閒？Yes, I am.",
                "你聽日得唔得閒？",
                "Yes, I am.",
            ),
        ] {
            assert_eq!(
                parts(text, "written", "en"),
                [(first, Some("en")), (second, Some("written"))]
            );
        }
        assert_eq!(
            parts("Are you free now? 得呀，冇問題。", "en", CANTONESE),
            [
                ("Are you free now?", Some(CANTONESE)),
                ("得呀，冇問題。", Some("en"))
            ]
        );
        // One speaker, who borrows words or mentions a name.
        for text in [
            "OK！我哋走啦。",
            "多謝晒。Thank you!",
            "你send個email俾我。我check完就覆你。",
            "I love 點心. It is very good. I eat it all the time.",
            "Please ask Mr. 陳 to call me back. It is about version 3.5.",
        ] {
            assert_eq!(parts(text, "written", "en").len(), 1, "{text}");
        }
    }

    #[test]
    fn a_fragment_goes_the_way_of_its_sentence() {
        let sentence = "我哋嗰個 project manager 話聽日先開會";
        let within = |text, sentence| parts_within(text, sentence, "written", "en");
        assert_eq!(
            within("project manager", sentence),
            [("project manager", Some("en"))]
        );
        // On its own, it is English.
        assert_eq!(
            within("project manager", "project manager"),
            [("project manager", Some("written"))]
        );
        // The other person, without a full stop in between.
        let both = "你好 Hello nice to meet you today my friend";
        assert_eq!(within("你好", both), [("你好", Some("en"))]);
        assert_eq!(within("你好。Hello, nice to meet you.", both).len(), 2);
        // Only the rest of the sentence has words that tell.
        let sentence = "今日下午三點 我哋喺樓下等";
        assert_eq!(
            parts_within("今日下午三點", sentence, "mandarin", CANTONESE),
            [("今日下午三點", Some("mandarin"))]
        );
    }

    #[test]
    fn written_chinese_is_what_cantonese_speakers_write() {
        assert!(same("written", CANTONESE) && same("en", "en"));
        assert!(!same("written", "mandarin") && !same("en", "ja"));
    }
}
