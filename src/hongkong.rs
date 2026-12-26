use anyhow::Result;
use ferrous_opencc::{OpenCC, config::BuiltinConfig};

/// Rewrites Simplified Cantonese in Hong Kong Traditional characters.
pub struct HongKong(OpenCC);

impl HongKong {
    pub fn new() -> Result<Self> {
        Ok(Self(OpenCC::from_config(BuiltinConfig::S2hk)?))
    }

    pub fn convert(&self, text: &str) -> String {
        // Japanese has characters of its own that look like Simplified ones.
        if text.contains(|char| matches!(char, '\u{3040}'..='\u{30ff}')) {
            return text.to_owned();
        }
        self.0.convert(&restore_copula(text))
    }
}

/// Simplified 系 stands for 係 ("is"), 系 ("system") and 繫 ("tie"). Dictionaries built for
/// written Chinese never pick 係, but in spoken Cantonese it is nearly always the one meant.
fn restore_copula(text: &str) -> String {
    // The Traditional forms are for models that already write them.
    const BEFORE: [&str; 25] = [
        "关", "联", "维", "体", "派", "语", "谱", "院", "科", "学", "星", "色", "母", "父", "银河",
        "太阳", "關", "聯", "維", "體", "語", "譜", "學", "銀河", "太陽",
    ];
    const AFTER: [&str; 14] = [
        "统",
        "列",
        "数",
        "别",
        "主任",
        "鞋带",
        "安全带",
        "好安全带",
        "統",
        "數",
        "別",
        "鞋帶",
        "安全帶",
        "好安全帶",
    ];
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('系') {
        let (before, after) = (&rest[..at], &rest[at + '系'.len_utf8()..]);
        result.push_str(before);
        let keep = BEFORE.iter().any(|word| before.ends_with(word))
            || AFTER.iter().any(|word| after.starts_with(word));
        result.push(if keep { '系' } else { '係' });
        rest = after;
    }
    result + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_other_languages_alone() {
        let hk = HongKong::new().unwrap();
        for text in [
            "学校の会議は来週です。",
            "We will meet at 3.",
            "내일 만나요.",
        ] {
            assert_eq!(hk.convert(text), text);
        }
    }

    #[test]
    fn converts_spoken_cantonese() {
        let hk = HongKong::new().unwrap();
        for (simplified, expected) in [
            (
                "系非常之难嘅，再一次多谢你哋",
                "係非常之難嘅，再一次多謝你哋",
            ),
            (
                "嗰套戏真系好好睇，我谂住下个礼拜再去",
                "嗰套戲真係好好睇，我諗住下個禮拜再去",
            ),
            (
                "呢个系统唔系咁用，同我哋冇关系",
                "呢個系統唔係咁用，同我哋冇關係",
            ),
            ("今日个meeting改咗去下昼三点", "今日個meeting改咗去下晝三點"),
            (
                "坐车要系好安全带，佢哋保持联系",
                "坐車要繫好安全帶，佢哋保持聯繫",
            ),
        ] {
            assert_eq!(hk.convert(simplified), expected);
            assert_eq!(hk.convert(expected), expected);
        }
    }
}
