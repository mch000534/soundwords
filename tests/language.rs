use st_captions::language::{Language, set, t};

fn has_chinese(text: &str) -> bool {
    text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

#[test]
fn wording_follows_the_language() {
    assert_eq!(t("設定", "Settings"), "設定");
    set(Language::English);
    assert_eq!(t("設定", "Settings"), "Settings");
    set(Language::Chinese);
    assert_eq!(t("設定", "Settings"), "設定");
}

#[test]
fn every_text_in_the_windows_has_an_english_version() {
    let dictionary = include_str!("../ui/i18n.js");
    let mut texts: Vec<&str> = Vec::new();
    for page in [
        include_str!("../ui/settings.html"),
        include_str!("../ui/overlay.html"),
        include_str!("../ui/prompter.html"),
    ] {
        for piece in page.split('<') {
            let (tag, text) = piece.split_once('>').unwrap_or(("", piece));
            texts.push(text.trim());
            texts.extend(tag.split('"').skip(1).step_by(2));
        }
    }
    for script in [
        include_str!("../ui/settings.js"),
        include_str!("../ui/files.js"),
        include_str!("../ui/records.js"),
        include_str!("../ui/prompter.js"),
    ] {
        for line in script.lines() {
            texts.extend(line.split('\'').skip(1).step_by(2));
        }
    }
    let missing: Vec<&str> = texts
        .into_iter()
        .filter(|text| has_chinese(text) && !dictionary.contains(&format!("'{text}':")))
        .collect();
    assert!(missing.is_empty(), "missing from ui/i18n.js: {missing:?}");
}
