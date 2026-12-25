//! Follows someone through a script by what they say, for the teleprompter. It only deals with text.
//!
//! What was said last is aligned with the whole script. Going on from the current position takes little to
//! go by, jumping elsewhere a lot, and when in doubt the position stays: a prompter that stands still is less
//! of a problem than one that jumps to the wrong place.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;

use anyhow::Result;
use ferrous_opencc::{OpenCC, config::BuiltinConfig};
use serde::Serialize;

/// Tokens of speech that decide where the speaker is.
const TAIL: usize = 24;
/// Tokens at the end of it that need not match, as the latest words are often still wrong.
const LOOSE: usize = 3;
/// How far an alignment may fall below its best before it counts as broken off.
const DROP: f32 = 3.0;
/// What a wrong token and one too many or too few cost.
const WRONG: f32 = 0.7;
const GAP: f32 = 0.5;
/// How much of a sentence must have been heard for it not to count as skipped, and to count as read
/// as written.
const HEARD: f32 = 0.25;
const LITERAL: f32 = 0.6;
/// Tokens that are not in the script before they count as something added, and while it is still being
/// said, when they can also be the start of a jump.
const ADDED: usize = 5;
const ADDING: usize = 9;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sentence {
    pub text: String,
    /// Whether it begins a paragraph.
    pub first: bool,
}

/// Divides a script into sentences.
pub fn sentences(script: &str) -> Vec<Sentence> {
    let mut sentences = Vec::new();
    for paragraph in script.lines() {
        let mut first = true;
        let mut add = |text: &str| {
            let text = text.trim();
            if text.is_empty() {
                return;
            }
            // Punctuation on its own cannot be read out.
            if !text.contains(char::is_alphanumeric) && !first {
                let last: &mut Sentence = sentences.last_mut().expect("not the first");
                last.text.push_str(text);
                return;
            }
            sentences.push(Sentence {
                text: text.to_owned(),
                first,
            });
            first = false;
        };
        let mut start = 0;
        let mut chars = paragraph.char_indices().peekable();
        while let Some((at, char)) = chars.next() {
            let next = chars.peek().map(|(_, next)| *next);
            let ends = match char {
                '。' | '！' | '？' | '…' => true,
                // Not in 3.5 or example.com.
                '.' | '!' | '?' => next.is_none_or(char::is_whitespace),
                _ => false,
            };
            let more = next.is_some_and(|next| "。！？…!?.」』”’）)\"".contains(next));
            let closes = "」』”’）)\"".contains(char)
                && paragraph[start..at].ends_with(['。', '！', '？', '…', '.', '!', '?']);
            if (ends || closes) && !more {
                let end = at + char.len_utf8();
                add(&paragraph[start..end]);
                start = end;
            }
        }
        add(&paragraph[start..]);
    }
    sentences
}

/// A Chinese character, a digit or a word in another script, in a form that is the same for different ways
/// to write it.
#[derive(Debug, Clone, PartialEq)]
struct Token {
    word: String,
    /// How a Chinese character can be read in Cantonese; see `sounds`.
    sounds: &'static [u16],
    /// How much a match says.
    weight: f32,
    /// Where it is in the text, in characters.
    start: usize,
    end: usize,
}

impl Token {
    /// How alike two tokens are, from 0 to 1.
    fn like(&self, other: &Self) -> f32 {
        if self.word == other.word {
            return 1.0;
        }
        let alike = |same: fn(u16, u16) -> bool| {
            let mut sounds = self.sounds.iter();
            sounds.any(|a| other.sounds.iter().any(|b| same(*a, *b)))
        };
        if alike(|a, b| a == b) {
            return 0.8;
        }
        if alike(|a, b| a / TONES == b / TONES) {
            return 0.4;
        }
        // decide and decided
        let (a, b) = (self.word.as_bytes(), other.word.as_bytes());
        let same = a.iter().zip(b).take_while(|(a, b)| a == b).count();
        if a[0].is_ascii_alphabetic() && same >= 4 && same * 10 >= a.len().max(b.len()) * 6 {
            return 0.8;
        }
        0.0
    }

    fn score(&self, other: &Self) -> f32 {
        self.like(other) * (self.weight + other.weight) / 2.0
    }
}

/// Different ways to say the same thing, in Simplified characters: the first is what the others become.
/// Both the script and the speech go through this, so it need not be good Chinese.
const SAME: &[&[&str]] = &[
    &["所以", "因此", "于是", "故此", "因而"],
    &["但是", "不过", "可是", "然而", "但系", "但"],
    &["因为", "由于", "皆因"],
    &["如果", "假如", "若果", "倘若", "若是", "要是"],
    &["现在", "而家", "依家", "宜家", "目前", "如今", "现时"],
    &["什么", "乜嘢", "乜野", "甚么", "咩", "乜"],
    &["怎样", "点样", "怎么样", "怎么", "如何"],
    &["为什么", "点解", "为何", "为甚么"],
    &["今日", "今天"],
    &["明日", "明天", "听日"],
    &["昨日", "昨天", "寻日", "琴日"],
    &["日", "天"],
    &["这个", "呢个"],
    &["这些", "呢啲"],
    &["这里", "呢度", "这边"],
    &["那", "嗰"],
    &["那里", "嗰度", "那边"],
    &["那些", "嗰啲"],
    &["哪里", "边度"],
    &["谁", "边个"],
    &["这样", "咁样"],
    &["没有", "冇"],
    &["还", "仲"],
    &["给", "俾", "畀"],
    &["说", "讲"],
    &["喜欢", "钟意", "中意"],
    &["吃", "食"],
    &["喝", "饮"],
    &["看", "睇"],
    &["东西", "嘢"],
    &["漂亮", "靓"],
    &["一起", "一齐"],
    &["想", "谂"],
    &["找", "搵", "揾"],
    &["拿", "攞", "拎"],
    &["回", "返"],
    &["很", "好", "非常", "十分"],
    &["的", "嘅"],
    &["了", "咗"],
    &["系统"],
    &["关系"],
    &["联系"],
    &["是", "系", "係"],
    &["不", "唔"],
    &["他", "佢", "她", "它"],
    &["们", "哋"],
    &["在", "喺"],
    &["来", "嚟", "黎"],
    &["些", "啲"],
    &["大家", "各位"],
    &["谢谢", "多谢", "感谢"],
    &["再见", "拜拜"],
    &["可以", "能够"],
    &["着", "著"],
    &["1", "一"],
    &["2", "二", "两"],
    &["3", "三"],
    &["4", "四"],
    &["5", "五"],
    &["6", "六"],
    &["7", "七"],
    &["8", "八"],
    &["9", "九"],
    &["0", "零", "〇"],
];
/// Come and go without a change in meaning.
const PARTICLES: &str = "啊呀喇啦嘛啰咯噃喎嗯呃哦喔吖吓㗎";
/// So common that they say little about where in the script they are from.
const COMMON: &str = "的了是不我你他们在个有就这那很都";

/// Numbers for each sound, one for each of its tones.
const TONES: u16 = 10;

/// The readings of each character, as numbers. Sounds that many speakers do not tell apart have the same.
fn sounds(char: char) -> &'static [u16] {
    static TABLE: OnceLock<HashMap<char, Vec<u16>>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut numbers = HashMap::new();
        let mut table: HashMap<char, Vec<u16>> = HashMap::new();
        let lines = include_str!("../assets/jyutping.txt").lines();
        for line in lines.filter(|line| !line.starts_with('#')) {
            let Some((sound, chars)) = line.split_once(' ') else {
                continue;
            };
            let (sound, tone) = sound.split_at(sound.len() - 1);
            let next = numbers.len() as u16;
            let number = *numbers.entry(lazy(sound)).or_insert(next);
            let number = number * TONES + tone.parse::<u16>().unwrap_or(0);
            for char in chars.chars() {
                let sounds = table.entry(char).or_default();
                if !sounds.contains(&number) {
                    sounds.push(number);
                }
            }
        }
        table
    });
    table.get(&char).map_or(&[], Vec::as_slice)
}

/// 你 as lei, 我 as o, 國 as gok.
fn lazy(sound: &str) -> String {
    match sound {
        "ng" => "m".into(),
        _ if sound.starts_with("ng") => sound[2..].into(),
        _ if sound.starts_with('n') => format!("l{}", &sound[1..]),
        _ if sound.starts_with("gwo") || sound.starts_with("kwo") => {
            format!("{}{}", &sound[..1], &sound[2..])
        }
        _ => sound.into(),
    }
}

fn chinese(char: char) -> bool {
    matches!(char, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
}

/// Turns text into tokens.
struct Reader {
    simplify: OpenCC,
    /// What each phrase of `SAME` becomes, by its first character, the longest first.
    same: HashMap<char, Vec<(Vec<char>, &'static str)>>,
}

impl Reader {
    fn new() -> Result<Self> {
        let mut same: HashMap<char, Vec<(Vec<char>, &str)>> = HashMap::new();
        for group in SAME {
            for phrase in *group {
                let phrase: Vec<char> = phrase.chars().collect();
                same.entry(phrase[0]).or_default().push((phrase, group[0]));
            }
        }
        for phrases in same.values_mut() {
            phrases.sort_by_key(|(phrase, _)| std::cmp::Reverse(phrase.len()));
        }
        Ok(Self {
            simplify: OpenCC::from_config(BuiltinConfig::T2s)?,
            same,
        })
    }

    fn simplify(&self, text: &str) -> Vec<char> {
        let count = text.chars().count();
        let simple: Vec<char> = self.simplify.convert(text).chars().collect();
        if simple.len() == count {
            return simple;
        }
        // Each character has to stay where it is.
        text.chars()
            .map(|char| {
                let simple = self.simplify.convert(&char.to_string());
                simple.chars().next().unwrap_or(char)
            })
            .collect()
    }

    fn read(&self, text: &str) -> Vec<Token> {
        let chars: Vec<char> = self
            .simplify(text)
            .into_iter()
            .map(|char| match char {
                '\u{ff01}'..='\u{ff5e}' => char::from_u32(char as u32 - 0xfee0).unwrap_or(char),
                _ => char,
            })
            .collect();
        let mut tokens = Vec::new();
        let mut at = 0;
        while at < chars.len() {
            let char = chars[at];
            let known = self.same.get(&char).and_then(|phrases| {
                let mut phrases = phrases.iter();
                phrases.find(|(phrase, _)| chars[at..].starts_with(phrase))
            });
            if let Some((phrase, meaning)) = known {
                let end = at + phrase.len();
                let count = meaning.chars().count();
                for (index, char) in meaning.chars().enumerate() {
                    // As far as the characters of the phrase go around.
                    let start = at + index * phrase.len() / count;
                    let stop = (at + (index + 1) * phrase.len() / count).clamp(start, end);
                    tokens.push(single(char, start, stop));
                }
                at = end;
            } else if chinese(char) || char.is_numeric() {
                if !PARTICLES.contains(char) {
                    tokens.push(single(char, at, at + 1));
                }
                at += 1;
            } else if char.is_alphabetic() {
                let word = |char: &char| char.is_alphabetic() && !chinese(*char);
                let length = chars[at..].iter().take_while(|char| word(char)).count();
                let word: String = chars[at..at + length].iter().collect();
                tokens.push(Token {
                    word: word.to_lowercase(),
                    sounds: &[],
                    weight: if length < 4 { 0.6 } else { 1.6 },
                    start: at,
                    end: at + length,
                });
                at += length;
            } else {
                at += 1;
            }
        }
        tokens
    }
}

fn single(char: char, start: usize, end: usize) -> Token {
    Token {
        word: char.to_string(),
        sounds: sounds(char),
        weight: if COMMON.contains(char) { 0.6 } else { 1.0 },
        start,
        end,
    }
}

/// The script in one language.
struct Version {
    tokens: Vec<Token>,
    /// Where the tokens of each sentence begin, and the end of the last.
    starts: Vec<usize>,
}

impl Version {
    fn new<'a>(reader: &Reader, sentences: impl Iterator<Item = &'a str>) -> Self {
        let mut tokens = Vec::new();
        let mut starts = vec![0];
        for sentence in sentences {
            tokens.extend(reader.read(sentence));
            starts.push(tokens.len());
        }
        Self { tokens, starts }
    }

    fn range(&self, sentence: usize) -> Range<usize> {
        self.starts[sentence]..self.starts[sentence + 1]
    }

    /// The sentence that a token is in. At the end of the script, that is the last one.
    fn sentence(&self, token: usize) -> usize {
        let count = self.starts.len() - 1;
        self.starts
            .partition_point(|start| *start <= token)
            .saturating_sub(1)
            .min(count.saturating_sub(1))
    }

    /// The position in `other` that corresponds to one here.
    fn translate(&self, position: usize, other: &Self) -> usize {
        if position >= self.tokens.len() {
            return other.tokens.len();
        }
        let sentence = self.sentence(position);
        let (here, there) = (self.range(sentence), other.range(sentence));
        there.start + (position - here.start) * there.len() / here.len().max(1)
    }
}

/// An alignment that ends at one place in the speech and one in the script.
#[derive(Debug, Clone, Copy, Default)]
struct Cell {
    score: f32,
    peak: f32,
    /// Where it begins in the script and in the speech.
    start: usize,
    from: usize,
    /// How many tokens match right at its end.
    run: u8,
}

impl Cell {
    /// Goes on with something that does not match.
    fn worse(self, cost: f32) -> Self {
        let score = self.score - cost;
        if score <= 0.0 || score < self.peak - DROP {
            return Self::default();
        }
        Self {
            score,
            run: 0,
            ..self
        }
    }

    /// Goes on with something that does, at `at` in the script and `from` in the speech.
    fn better(self, gain: f32, at: usize, from: usize) -> Self {
        let score = self.score + gain;
        let (start, from) = if self.score > 0.0 {
            (self.start, self.from)
        } else {
            (at, from)
        };
        Self {
            score,
            peak: self.peak.max(score),
            start,
            from,
            run: self.run.saturating_add(1),
        }
    }
}

/// Goes through every alignment of `said` with `script`. `visit` gets the places in both and the cell.
fn align(said: &[Token], script: &[Token], mut visit: impl FnMut(usize, usize, &Cell)) {
    let mut above = vec![Cell::default(); script.len() + 1];
    let mut row = above.clone();
    for (i, heard) in said.iter().enumerate() {
        for (j, token) in script.iter().enumerate() {
            let gain = heard.score(token);
            let cell = if gain > 0.0 {
                above[j].better(gain, j, i)
            } else {
                above[j].worse(WRONG)
            };
            let gap = if above[j + 1].score > row[j].score {
                above[j + 1]
            } else {
                row[j]
            };
            let gap = gap.worse(GAP);
            row[j + 1] = if gap.score > cell.score { gap } else { cell };
            visit(i, j, &row[j + 1]);
        }
        std::mem::swap(&mut above, &mut row);
        row[0] = Cell::default();
    }
}

/// Finds which token of the script each token of the speech stands for, and adds `from` to it.
fn explain(said: &[Token], script: &[Token], from: usize, found: &mut [Option<usize>]) {
    const LEAST: f32 = 1.5;
    if said.is_empty() || script.is_empty() {
        return;
    }
    let width = script.len();
    let mut scores = vec![0.0; said.len() * width];
    let mut best = (LEAST, 0, 0);
    align(said, script, |i, j, cell| {
        scores[i * width + j] = cell.score;
        if cell.run > 0 && cell.score > best.0 {
            best = (cell.score, i, j);
        }
    });
    let (score, last_said, last_script) = best;
    if score == LEAST {
        return;
    }
    let (mut i, mut j) = (last_said, last_script);
    let at = |i: usize, j: usize| scores[i * width + j];
    loop {
        let gain = said[i].score(&script[j]);
        let before = if i > 0 && j > 0 {
            at(i - 1, j - 1)
        } else {
            0.0
        };
        let diagonal = if gain > 0.0 {
            before + gain
        } else {
            before - WRONG
        };
        if (diagonal - at(i, j)).abs() < 1e-3 {
            if gain > 0.0 {
                found[i] = Some(from + j);
            }
            if before <= 0.0 {
                break;
            }
            (i, j) = (i - 1, j - 1);
        } else if i > 0 && (at(i - 1, j) - GAP - at(i, j)).abs() < 1e-3 {
            i -= 1;
        } else if j > 0 {
            j -= 1;
        } else {
            break;
        }
    }
    explain(&said[..i], &script[..j], from, &mut found[..i]);
    explain(
        &said[last_said + 1..],
        &script[last_script + 1..],
        from + last_script + 1,
        &mut found[last_said + 1..],
    );
}

/// How a sentence was read.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mark {
    /// Not yet.
    Unread,
    Read,
    /// In other words, or in another language.
    Reworded,
    Skipped,
}

/// Something that was said but is not in the script.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Added {
    /// How many sentences are before it.
    pub at: usize,
    pub text: String,
}

/// What the window shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct View {
    /// The sentence being read, or to be read next. The number of sentences once all have been read.
    pub current: usize,
    /// How many characters of it have been read.
    pub said: usize,
    pub marks: Vec<Mark>,
    pub added: Vec<Added>,
}

/// A place in one version of the script.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    version: usize,
    token: usize,
}

/// A sentence that was read, or a part of it, by the share of the caption at which it began and ended.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub sentence: usize,
    pub start: f64,
    pub end: f64,
    /// Whether it goes on from where the sentence was left in the caption before.
    pub goes_on: bool,
    /// Too little to be sure that it was read, unless it goes on.
    pub scrap: bool,
}

/// Where the speaker may be.
#[derive(Clone)]
struct Candidate {
    value: f32,
    /// Whether that is somewhere else than right after the current position.
    jump: bool,
    range: Range<usize>,
    version: usize,
}

pub struct Tracker {
    reader: Reader,
    /// The script, and then its translations.
    versions: Vec<Version>,
    /// The next token of the script to be read.
    position: usize,
    /// The end of what was said in earlier captions.
    before: Vec<Token>,
    /// The caption being spoken.
    text: Vec<char>,
    now: Vec<Token>,
    /// Which part of the script each token of it is from.
    found: Vec<Option<Place>>,
    /// Tokens of it from before the user moved to another place, which say nothing about where they are now.
    settled: usize,
    /// The parts of the script that this caption went through, by version.
    visited: Vec<(usize, Range<usize>)>,
    /// What has been read in earlier captions, by version.
    heard: Vec<Vec<bool>>,
    added: Vec<Added>,
    /// The last token that was read in an earlier caption.
    last: Option<Place>,
}

impl Tracker {
    /// `translations` have one text for each of the sentences, which can be empty.
    pub fn new(sentences: &[Sentence], translations: &[Vec<String>]) -> Result<Self> {
        let reader = Reader::new()?;
        let original = sentences.iter().map(|sentence| sentence.text.as_str());
        let mut versions = vec![Version::new(&reader, original)];
        for translation in translations {
            if translation.len() == sentences.len() {
                let texts = translation.iter().map(String::as_str);
                versions.push(Version::new(&reader, texts));
            }
        }
        let heard = versions
            .iter()
            .map(|version| vec![false; version.tokens.len()])
            .collect();
        let mut tracker = Self {
            reader,
            versions,
            position: 0,
            before: Vec::new(),
            text: Vec::new(),
            now: Vec::new(),
            found: Vec::new(),
            settled: 0,
            visited: Vec::new(),
            heard,
            added: Vec::new(),
            last: None,
        };
        tracker.begin_caption();
        Ok(tracker)
    }

    fn begin_caption(&mut self) {
        self.text.clear();
        self.now.clear();
        self.found.clear();
        self.settled = 0;
        self.begin_visit();
    }

    fn begin_visit(&mut self) {
        self.visited = vec![(0, self.position..self.position)];
    }

    /// Goes on from the start of a sentence, which the user has chosen.
    pub fn seek(&mut self, sentence: usize) {
        let script = &self.versions[0];
        self.position = script.starts[sentence.min(script.starts.len() - 1)];
        self.before.clear();
        self.settled = self.now.len();
        self.begin_visit();
    }

    /// Takes in the caption being spoken, all of it each time.
    pub fn hear(&mut self, text: &str) {
        self.text = text.chars().collect();
        self.now = self.reader.read(text);
        self.settled = self.settled.min(self.now.len());
        self.found.resize(self.now.len(), None);
        self.follow();
        self.found[self.settled..].fill(None);
        // Twice, as the words of a sentence that was said again can be from an earlier visit.
        for (version, range) in self.visited.iter().chain(&self.visited) {
            let script = &self.versions[*version].tokens[range.clone()];
            let mut from = self.settled;
            while from < self.now.len() {
                let rest = self.found[from..].iter();
                let length = rest.take_while(|place| place.is_none()).count();
                let mut found = vec![None; length];
                let said = &self.now[from..from + length];
                explain(said, script, range.start, &mut found);
                for (place, token) in self.found[from..].iter_mut().zip(found) {
                    *place = token.map(|token| Place {
                        version: *version,
                        token,
                    });
                }
                from += length + 1;
            }
        }
    }

    /// Ends the caption. Returns the sentences that were read in it, in order.
    pub fn finish(&mut self, text: &str) -> Vec<Reading> {
        self.hear(text);
        for place in self.found.iter().flatten() {
            self.heard[place.version][place.token] = true;
        }
        for added in self.additions(ADDED) {
            match self.added.last_mut() {
                Some(last) if last.at == added.at => {
                    last.text = format!("{}，{}", last.text, added.text);
                }
                _ => self.added.push(added),
            }
        }
        let readings = self.readings();
        // Someone who stops here has finished the sentence, but the end of it was misheard.
        let script = &self.versions[0];
        if self.position < script.tokens.len() {
            let sentence = script.range(script.sentence(self.position));
            if sentence.end - self.position <= 2 && self.position - sentence.start >= 4 {
                self.position = sentence.end;
            }
        }
        self.last = self.found.iter().flatten().last().copied().or(self.last);
        self.before.extend(self.now.drain(self.settled..));
        let excess = self.before.len().saturating_sub(TAIL);
        self.before.drain(..excess);
        self.begin_caption();
        readings
    }

    /// Moves to where the speaker is now, if that is clear.
    fn follow(&mut self) {
        let fresh = &self.now[self.settled..];
        if fresh.is_empty() {
            return;
        }
        let said: Vec<Token> = self.before.iter().chain(fresh).cloned().collect();
        let said = &said[said.len().saturating_sub(TAIL)..];
        let earlier = said.len().saturating_sub(fresh.len());
        // Whether this caption has not been found in the script so far.
        let lost = self.visited.iter().all(|(_, range)| range.is_empty());
        let mut candidates: Vec<Candidate> = Vec::new();
        for (index, version) in self.versions.iter().enumerate() {
            let here = self.versions[0].translate(self.position, version);
            align(said, &version.tokens, |i, j, cell| {
                let loose = said.len() - 1 - i;
                // After a few wrong words, it takes as many right ones to be back on track.
                if cell.run == 0 || loose > LOOSE || cell.score < cell.peak - 0.5 {
                    return;
                }
                let end = j + 1;
                let (mut needed, mut cost) = needed(cell.start, end, here);
                // The words before `here` again, which had been read when this caption began.
                let again = lost && cell.from >= earlier && cell.start < here && end <= here;
                if again && cost == 0.0 && cell.score >= NEARBY.0 {
                    (needed, cost) = NEARBY;
                }
                if cell.score < needed || cell.run < 2 && said[i].weight < 1.5 && cost == 0.0 {
                    return;
                }
                candidates.push(Candidate {
                    value: cell.score - cost - loose as f32 * 0.3,
                    jump: cost > 0.0,
                    range: cell.start..end,
                    version: index,
                });
            });
        }
        let best = candidates.iter().max_by(|a, b| a.value.total_cmp(&b.value));
        let Some(best) = best.cloned() else {
            return;
        };
        let index = best.version;
        let version = &self.versions[index];
        let here = self.versions[0].translate(self.position, version);
        let end = best.range.end;
        // The recognizer takes back a word or two now and then.
        if !best.jump && end <= here {
            return;
        }
        if best.jump {
            // The same words elsewhere, unless they are a different version of the same sentence.
            let sentence = version.sentence(end - 1);
            let doubtful = candidates.iter().any(|other| {
                let version = &self.versions[other.version];
                let there = version.sentence(other.range.end - 1);
                best.value - other.value < 1.0 && there.abs_diff(sentence) > 1
            });
            if doubtful {
                return;
            }
        }
        let (range, jump) = (best.range, best.jump);
        match self.visited.last_mut() {
            Some((last, visited)) if *last == index && !jump => visited.end = visited.end.max(end),
            _ if !jump => self.visited.push((index, here.min(end)..end)),
            _ => self.visited.push((index, range)),
        }
        self.position = version.translate(end, &self.versions[0]);
        // The first word of a sentence in another language can be at the end of the one before.
        if index > 0 && end < version.tokens.len() && version.starts.contains(&end) {
            self.position = self.versions[0].starts[version.sentence(end)];
        }
    }

    /// How many sentences are before what is said next.
    fn sentence_before(&self, token: usize) -> usize {
        match token {
            0 => 0,
            _ => self.versions[0].sentence(token - 1) + 1,
        }
    }

    /// What of this caption is not in the script, if it is at least `least` tokens long at the end of the
    /// caption, and otherwise `ADDED`.
    fn additions(&self, least: usize) -> Vec<Added> {
        let mut added = Vec::new();
        let mut at = match self.last {
            Some(place) => self.versions[place.version].sentence(place.token) + 1,
            None => self.sentence_before(self.visited[0].1.start),
        };
        if self.settled > 0 {
            at = self.sentence_before(self.position);
        }
        let mut from = 0;
        while from < self.found.len() {
            if let Some(place) = self.found[from] {
                at = self.versions[place.version].sentence(place.token) + 1;
                from += 1;
                continue;
            }
            let length = self.found[from..]
                .iter()
                .take_while(|place| place.is_none())
                .count();
            let end = from + length;
            let least = if end == self.found.len() {
                least
            } else {
                ADDED
            };
            if length >= least {
                // With the particles and punctuation up to the next word.
                let start = if from == 0 { 0 } else { self.now[from].start };
                let stop = self.now.get(end).map_or(self.text.len(), |next| next.start);
                let text: String = self.text[start..stop.max(start)].iter().collect();
                let text = text.trim_matches(|char: char| {
                    char.is_whitespace() || "，。、,.；;".contains(char)
                });
                added.push(Added {
                    at,
                    text: text.to_owned(),
                });
            }
            from = end;
        }
        added
    }

    fn readings(&self) -> Vec<Reading> {
        let mut readings: Vec<(Reading, usize)> = Vec::new();
        let mut last = self.last;
        let count = self.now.len() as f64;
        for (index, place) in self.found.iter().enumerate() {
            let Some(place) = *place else {
                continue;
            };
            let version = &self.versions[place.version];
            let sentence = version.sentence(place.token);
            let goes_on = last.is_some_and(|last| {
                last.version == place.version
                    && version.sentence(last.token) == sentence
                    && last.token < place.token
            });
            last = Some(place);
            let end = (index + 1) as f64 / count;
            match readings.last_mut() {
                Some((reading, tokens)) if goes_on => {
                    reading.end = end;
                    *tokens += 1;
                }
                _ => readings.push((
                    Reading {
                        sentence,
                        start: index as f64 / count,
                        end,
                        goes_on,
                        scrap: false,
                    },
                    1,
                )),
            }
        }
        readings
            .into_iter()
            .map(|(reading, tokens)| Reading {
                scrap: tokens < 3 && tokens * 2 < self.versions[0].range(reading.sentence).len(),
                ..reading
            })
            .collect()
    }

    /// How much of a sentence has been heard, in the version of which that is the most, and whether that
    /// is the script itself.
    fn share(&self, sentence: usize) -> (f32, bool) {
        let mut best = (0.0, true);
        for (index, version) in self.versions.iter().enumerate() {
            let range = version.range(sentence);
            let now = self.found.iter().flatten();
            let mut heard = self.heard[index][range.clone()].to_vec();
            for place in now.filter(|place| place.version == index) {
                if range.contains(&place.token) {
                    heard[place.token - range.start] = true;
                }
            }
            let count = heard.iter().filter(|heard| **heard).count();
            let share = count as f32 / range.len().max(1) as f32;
            if share > best.0 {
                best = (share, index == 0);
            }
        }
        best
    }

    pub fn view(&self) -> View {
        let script = &self.versions[0];
        let count = script.starts.len() - 1;
        let done = self.position >= script.tokens.len();
        let current = if done {
            count
        } else {
            script.sentence(self.position)
        };
        let said = if done || self.position == script.starts[current] {
            0
        } else {
            script.tokens[self.position - 1].end
        };
        let marks = (0..count)
            .map(|sentence| {
                let (share, literal) = self.share(sentence);
                match share {
                    _ if script.range(sentence).is_empty() => Mark::Read,
                    share if share < HEARD && sentence < current => Mark::Skipped,
                    share if share < HEARD => Mark::Unread,
                    share if share >= LITERAL && literal || sentence == current => Mark::Read,
                    _ => Mark::Reworded,
                }
            })
            .collect();
        let mut added = self.added.clone();
        added.extend(self.additions(ADDING));
        View {
            current,
            said,
            marks,
            added,
        }
    }
}

/// What `needed` returns for a jump that is not far.
const NEARBY: (f32, f32) = (4.5, 1.0);

/// How good an alignment has to be to go to its end from `here`, and what it is worth less than going on
/// from there. That is 0 for going on.
fn needed(start: usize, end: usize, here: usize) -> (f32, f32) {
    const NEXT: usize = 2;
    const SOON: usize = 8;
    const NEAR: usize = 60;
    if end + LOOSE + 1 >= here && start <= here + NEXT {
        (2.0, 0.0)
    } else if end >= here && start <= here + SOON {
        (3.0, 0.0)
    } else if start.abs_diff(here) <= NEAR {
        NEARBY
    } else {
        (6.5, 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &str = "大家好，今日好高興可以在這裡和大家分享我們的新產品。這部機器比上一代輕了一半，電池可以用兩天。\n\n因此我們決定將價錢減低兩成。首先講一講設計。外殼用了再造鋁，拿上手很舒服。\n\n然後是軟件。新系統會學習你的習慣，自動調節亮度和聲音。最後，產品下個月會在全港分店發售。多謝大家。";

    fn tracker(script: &str) -> Tracker {
        Tracker::new(&sentences(script), &[]).unwrap()
    }

    /// Says something bit by bit, as a recognizer that streams would report it.
    fn say(tracker: &mut Tracker, text: &str) -> Vec<Reading> {
        let chars: Vec<char> = text.chars().collect();
        for end in 1..chars.len() {
            tracker.hear(&chars[..end].iter().collect::<String>());
        }
        tracker.finish(text)
    }

    fn texts(sentences: &[Sentence]) -> Vec<&str> {
        sentences.iter().map(|one| one.text.as_str()).collect()
    }

    use Mark::*;

    #[test]
    fn scripts_are_divided_into_sentences() {
        let parts = sentences(
            "「好。」佢話。去 example.com 睇 3.5 版！？\n\n  \nHello there. It works…… OK\n——\n1. 開始",
        );
        assert_eq!(
            texts(&parts),
            [
                "「好。」",
                "佢話。",
                "去 example.com 睇 3.5 版！？",
                "Hello there.",
                "It works……",
                "OK",
                "——",
                "1.",
                "開始"
            ]
        );
        let first: Vec<bool> = parts.iter().map(|part| part.first).collect();
        assert_eq!(
            first,
            [true, false, false, true, false, false, true, true, false]
        );
        assert!(sentences(" \n").is_empty());
    }

    #[test]
    fn different_ways_to_write_the_same_are_the_same() {
        let reader = Reader::new().unwrap();
        let words = |text: &str| -> Vec<String> {
            let tokens = reader.read(text);
            tokens.into_iter().map(|token| token.word).collect()
        };
        for (spoken, written) in [
            ("因此佢哋嘅嘢", "所以他們的東西"),
            ("而家喺呢度睇緊啦", "現在在這裡看緊"),
            ("二零二六年", "２０２６年"),
            ("GitHub", "github"),
            ("聽日冇嚟", "明天沒有來"),
        ] {
            assert_eq!(words(spoken), words(written), "{spoken}");
        }
        let tokens = reader.read("我 因此OK。");
        let places: Vec<_> = tokens.iter().map(|one| (one.start, one.end)).collect();
        assert_eq!(places, [(0, 1), (2, 3), (3, 4), (4, 6)]);
    }

    #[test]
    fn follows_someone_who_reads_as_written() {
        let mut tracker = tracker(SCRIPT);
        let script = sentences(SCRIPT);
        for (index, sentence) in script.iter().enumerate() {
            let readings = say(&mut tracker, &sentence.text);
            assert_eq!(tracker.view().current, index + 1);
            assert_eq!(readings.len(), 1);
            assert_eq!((readings[0].sentence, readings[0].goes_on), (index, false));
            assert!(readings[0].start < 0.1 && readings[0].end > 0.9);
        }
        let view = tracker.view();
        assert!(view.marks.iter().all(|mark| *mark == Read), "{view:?}");
        assert!(view.added.is_empty());
    }

    #[test]
    fn moves_with_every_word() {
        let mut tracker = tracker(SCRIPT);
        tracker.hear("大家好，今日");
        let view = tracker.view();
        assert_eq!((view.current, view.said), (0, 6));
        // Taken back by the recognizer.
        tracker.hear("大家好，今");
        assert_eq!(tracker.view().said, 6);
    }

    #[test]
    fn spoken_cantonese_and_other_words_go_ahead() {
        let mut tracker = tracker(SCRIPT);
        say(
            &mut tracker,
            "各位好，今日好開心可以喺呢度同大家分享我哋嘅新產品",
        );
        assert_eq!(tracker.view().current, 1);
        say(&mut tracker, "呢部機比上一代輕咗一半，電池可以用兩個鐘");
        assert_eq!(tracker.view().current, 2);
        say(&mut tracker, "所以我哋決定將價錢減低兩成");
        let view = tracker.view();
        assert_eq!(view.current, 3);
        assert_eq!(view.marks[..4], [Read, Read, Read, Unread]);
        assert!(view.added.is_empty(), "{view:?}");
    }

    #[test]
    fn misheard_words_go_ahead() {
        let mut tracker = tracker(SCRIPT);
        // Read the same or nearly: 係高興, 再者里, 份香, 心產品.
        say(
            &mut tracker,
            "大家好，今日好高慶可以再這里和大家份香我們的身產品",
        );
        assert_eq!(tracker.view().current, 1);
    }

    #[test]
    fn added_words_do_not_move_it() {
        let mut tracker = tracker(SCRIPT);
        say(
            &mut tracker,
            "大家好，今日好高興可以在這裡和大家分享我們的新產品",
        );
        say(
            &mut tracker,
            "講開又講，尋晚落大雨，我差啲趕唔切過嚟，好彩搭到的士",
        );
        let view = tracker.view();
        assert_eq!((view.current, view.said), (1, 0));
        assert_eq!(
            view.added,
            [Added {
                at: 1,
                text: "講開又講，尋晚落大雨，我差啲趕唔切過嚟，好彩搭到的士".into()
            }]
        );
        say(&mut tracker, "這部機器比上一代輕了一半");
        let view = tracker.view();
        assert_eq!(view.current, 1);
        assert_eq!(view.said, 12);
        assert_eq!(view.added.len(), 1);
    }

    #[test]
    fn words_added_in_the_same_breath_are_told_apart() {
        let mut tracker = tracker(SCRIPT);
        let readings = say(
            &mut tracker,
            "大家好，今日好高興可以在這裡和大家分享我們的新產品，準備咗成兩年先至搞掂，這部機器比上一代輕了一半",
        );
        let view = tracker.view();
        assert_eq!((view.current, view.said), (1, 12));
        assert_eq!(view.added.len(), 1);
        assert_eq!(view.added[0].at, 1);
        assert_eq!(view.added[0].text, "準備咗成兩年先至搞掂");
        let read: Vec<usize> = readings.iter().map(|one| one.sentence).collect();
        assert_eq!(read, [0, 1]);
        assert!(readings[1].start - readings[0].end > 0.15, "{readings:?}");
    }

    #[test]
    fn skipped_sentences_are_marked() {
        let mut tracker = tracker(SCRIPT);
        say(
            &mut tracker,
            "大家好，今日好高興可以在這裡和大家分享我們的新產品",
        );
        say(&mut tracker, "首先講一講設計");
        assert_eq!(tracker.view().current, 4);
        say(&mut tracker, "最後，產品下個月會在全港分店發售");
        let view = tracker.view();
        assert_eq!(view.current, 8);
        assert_eq!(
            view.marks,
            [
                Read, Skipped, Skipped, Read, Skipped, Skipped, Skipped, Read, Unread
            ]
        );
        // Catching up on one of them.
        say(&mut tracker, "因此我們決定將價錢減低兩成");
        let view = tracker.view();
        assert_eq!((view.current, view.marks[2]), (3, Read));
    }

    #[test]
    fn goes_back_when_something_is_said_again() {
        let mut tracker = tracker(SCRIPT);
        say(
            &mut tracker,
            "大家好，今日好高興可以在這裡和大家分享我們的新產品",
        );
        say(&mut tracker, "這部機器比上一代輕了一半，電池可以用兩天");
        let again = say(&mut tracker, "這部機器比上一代輕了一半");
        let view = tracker.view();
        assert_eq!((view.current, view.said), (1, 12));
        assert!(!again[0].goes_on);
        let rest = say(&mut tracker, "電池可以用兩天");
        assert_eq!(tracker.view().current, 2);
        assert!(rest[0].goes_on);
        // Without a pause.
        let both = say(
            &mut tracker,
            "因此我們決定將價錢減低，因此我們決定將價錢減低兩成",
        );
        let view = tracker.view();
        assert_eq!(view.current, 3);
        assert!(view.added.is_empty(), "{view:?}");
        assert_eq!(both.len(), 2, "{both:?}");
    }

    #[test]
    fn a_few_words_are_not_enough_to_jump() {
        let mut tracker = tracker(SCRIPT);
        say(&mut tracker, "大家好，今日好高興可以");
        let before = tracker.view();
        for aside in ["新系統", "多謝大家", "產品", "你好"] {
            say(&mut tracker, aside);
            let view = tracker.view();
            assert_eq!(
                (view.current, view.said),
                (before.current, before.said),
                "{aside}"
            );
        }
    }

    #[test]
    fn a_passage_that_occurs_twice_is_no_reason_to_jump() {
        let chorus = "讓我們一起努力建設更好的社區。";
        let filler = "第一點是關於交通的安排和改善。第二點是關於公園的綠化工程。第三點是關於圖書館延長開放時間。第四點是關於長者服務的新計劃。第五點是關於學校附近的行人過路設施。";
        let script = format!("各位街坊早晨。{filler}{chorus}{filler}{chorus}");
        let mut tracker = tracker(&script);
        say(&mut tracker, "各位街坊早晨");
        say(&mut tracker, "讓我們一起努力建設更好的社區");
        assert_eq!(tracker.view().current, 1);
        // What comes right after it is clear.
        tracker.seek(6);
        say(&mut tracker, "讓我們一起努力建設更好的社區");
        assert_eq!(tracker.view().current, 7);
    }

    #[test]
    fn the_user_can_move_it() {
        let mut tracker = tracker(SCRIPT);
        tracker.hear("大家好，今日好高興可以");
        tracker.seek(5);
        assert_eq!((tracker.view().current, tracker.view().said), (5, 0));
        // The caption that was being spoken goes on.
        tracker.hear("大家好，今日好高興可以然後是");
        assert_eq!(tracker.view().current, 5);
        tracker.finish("大家好，今日好高興可以然後是軟件");
        let view = tracker.view();
        assert_eq!(view.current, 6);
        assert_eq!(view.marks[1], Skipped);
        tracker.seek(0);
        assert_eq!(tracker.view().current, 0);
        tracker.seek(100);
        assert_eq!(tracker.view().current, 9);
    }

    #[test]
    fn another_language_finds_the_same_sentence() {
        let script = sentences("大家好，歡迎來到發佈會。我們決定將價錢減低一半。多謝大家的支持。");
        let english = [
            "Hello everyone, welcome to the launch.",
            "We have decided to cut the price by half.",
            "Thank you all for your support.",
        ];
        let english = english.map(String::from).to_vec();
        let mut tracker = Tracker::new(&script, &[english]).unwrap();
        say(&mut tracker, "大家好，歡迎來到發佈會");
        let readings = say(&mut tracker, "We decided to cut the price by half");
        let view = tracker.view();
        assert_eq!(view.current, 2);
        assert_eq!(view.marks, [Read, Reworded, Unread]);
        assert!(view.added.is_empty());
        assert_eq!(readings[0].sentence, 1);
        say(&mut tracker, "多謝大家嘅支持");
        assert_eq!(tracker.view().marks, [Read, Reworded, Read]);
    }

    #[test]
    fn english_scripts_work_as_well() {
        let mut tracker = tracker(
            "Good morning everyone. Today I want to talk about our new product. It weighs half as much as the old one. The battery lasts for two days. Let me show you the design first.",
        );
        say(
            &mut tracker,
            "good morning everyone today I would like to talk about our new product",
        );
        assert_eq!(tracker.view().current, 2);
        say(&mut tracker, "let me show you the design first");
        let view = tracker.view();
        assert_eq!(view.current, 5);
        assert_eq!(view.marks[2..], [Skipped, Skipped, Read]);
    }

    #[test]
    fn an_empty_script_does_no_harm() {
        for script in ["", "……"] {
            let mut tracker = tracker(script);
            assert!(say(&mut tracker, "大家好").is_empty());
            tracker.seek(3);
            tracker.view();
        }
    }

    #[test]
    fn long_scripts_are_followed_in_time() {
        let script: String = (0..2000)
            .map(|index| format!("第{index}段講的是關於香港各區的交通安排。"))
            .collect();
        let mut tracker = tracker(&script);
        let began = std::time::Instant::now();
        for _ in 0..5 {
            tracker.hear("講開又講，尋晚落大雨，我差啲趕唔切過嚟，好彩搭到的士");
            tracker.view();
        }
        // Without optimization. A recognizer reports about ten times a second.
        assert!(began.elapsed().as_secs_f32() < 5.0, "{:?}", began.elapsed());
    }
}
