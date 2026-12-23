use st_captions::settings::{Settings, Style};

#[test]
fn translation_style_can_be_changed_independently_and_saved() {
    let path = std::env::temp_dir().join(format!("st-style-{}.json", std::process::id()));
    let mut settings = Settings::default();
    settings.style.translation_font = "Arial".into();
    settings.style.translation_size = 28.0;
    settings.style.translation_weight = 400;
    settings.style.translation_color = "#ffd54a".into();
    settings.style.translation_outline_color = "#123456".into();
    settings.style.translation_outline_width = 1.5;

    settings.save(&path).unwrap();
    let loaded = Settings::load(&path);
    assert_eq!(loaded.style.translation_font, "Arial");
    assert_eq!(loaded.style.translation_size, 28.0);
    assert_eq!(loaded.style.translation_weight, 400);
    assert_eq!(loaded.style.translation_color, "#ffd54a");
    assert_eq!(loaded.style.translation_outline_color, "#123456");
    assert_eq!(loaded.style.translation_outline_width, 1.5);
    assert_eq!(loaded.style.font, Settings::default().style.font);
    assert_eq!(loaded.style.size, Settings::default().style.size);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn older_settings_receive_translation_defaults() {
    let settings: Settings =
        serde_json::from_str(r##"{"style":{"size":64,"color":"#abcdef"}}"##).unwrap();
    assert_eq!(settings.style.size, 64.0);
    assert_eq!(settings.style.color, "#abcdef");
    assert_eq!(
        settings.style.translation_font,
        Style::default().translation_font
    );
    assert_eq!(
        settings.style.translation_size,
        Style::default().translation_size
    );
    assert_eq!(
        settings.style.translation_weight,
        Style::default().translation_weight
    );
    assert_eq!(
        settings.style.translation_color,
        Style::default().translation_color
    );
    assert_eq!(
        settings.style.translation_outline_color,
        Style::default().translation_outline_color
    );
    assert_eq!(
        settings.style.translation_outline_width,
        Style::default().translation_outline_width
    );
}
