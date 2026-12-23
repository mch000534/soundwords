use std::fs;

use st_captions::audio::{mix_f32, mix_i16, mix_u16};
use st_captions::qwen::worker_threads;
use st_captions::settings::Settings;

#[test]
fn corrupt_settings_are_backed_up_instead_of_silently_discarded() {
    let path =
        std::env::temp_dir().join(format!("st-corrupt-settings-{}.json", std::process::id()));
    let backup = path.with_extension("corrupt.json");
    let _ = fs::remove_file(&path);
    let _ = fs::remove_file(&backup);
    fs::write(&path, b"{ not valid json").unwrap();

    let settings = Settings::load(&path);
    assert_eq!(settings, Settings::default());
    assert_eq!(fs::read(&backup).unwrap(), b"{ not valid json");
    let _ = fs::remove_file(path);
    fs::remove_file(backup).unwrap();
}

#[test]
fn worker_threads_are_bounded_by_the_machine() {
    let threads = worker_threads();
    assert!((1..=6).contains(&threads));
}

#[test]
fn all_supported_input_formats_are_mixed_down_to_mono() {
    assert_eq!(mix_f32(&[0.5, -0.5, 0.25, 0.75], 2), vec![0.0, 0.5]);
    assert_eq!(mix_i16(&[i16::MAX, -i16::MAX, 0, 0], 2), vec![0.0, 0.0]);
    let u16 = mix_u16(&[u16::MAX, 0, u16::MAX, u16::MAX], 2);
    assert!(u16[0].abs() < 0.001, "{u16:?}");
    assert!((u16[1] - 1.0).abs() < 0.001, "{u16:?}");
}
