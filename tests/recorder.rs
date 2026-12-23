use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use st_captions::recorder::{RecordOptions, Recorder};
use st_captions::settings::Settings;

fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("st-recorder-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    path
}

#[test]
fn saving_audio_and_original_text_creates_a_wav_and_a_transcript() {
    let folder = folder("both");
    let mut recorder = Recorder::start(
        &folder,
        RecordOptions {
            audio: true,
            text: true,
        },
    )
    .unwrap();
    recorder.write_audio(&[0.0, 0.5, -0.5, 1.0]).unwrap();
    recorder
        .write_text(Duration::from_millis(1234), "我哋聽日再傾。")
        .unwrap();
    let wav = recorder.wav_path().unwrap().to_owned();
    let text = recorder.text_path().unwrap().to_owned();
    recorder.finish().unwrap();

    let bytes = fs::read(&wav).unwrap();
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    assert_eq!(
        u32::from_le_bytes(bytes[24..28].try_into().unwrap()),
        16_000
    );
    assert_eq!(u16::from_le_bytes(bytes[22..24].try_into().unwrap()), 1);
    assert_eq!(u16::from_le_bytes(bytes[34..36].try_into().unwrap()), 16);
    assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 8);
    assert_eq!(bytes.len(), 52);
    assert_eq!(
        i16::from_le_bytes(bytes[46..48].try_into().unwrap()),
        16_384
    );
    assert_eq!(
        i16::from_le_bytes(bytes[48..50].try_into().unwrap()),
        -16_384
    );

    let transcript = fs::read_to_string(&text).unwrap();
    assert!(transcript.contains("我哋聽日再傾。"));
    assert!(transcript.contains("00:01.234"), "{transcript}");
    assert!(!transcript.contains("我們明天再談"));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn dropping_a_recorder_still_writes_the_wav_lengths() {
    let folder = folder("drop");
    let wav = {
        let mut recorder = Recorder::start(
            &folder,
            RecordOptions {
                audio: true,
                text: false,
            },
        )
        .unwrap();
        recorder.write_audio(&[0.25; 800]).unwrap();
        recorder.wav_path().unwrap().to_owned()
    };
    let bytes = fs::read(&wav).unwrap();
    assert_eq!(
        u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize,
        bytes.len() - 8
    );
    assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 1600);
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn disabled_recording_does_not_create_files() {
    let folder = folder("disabled");
    let mut recorder = Recorder::start(&folder, RecordOptions::default()).unwrap();
    recorder.write_audio(&[1.0]).unwrap();
    recorder.write_text(Duration::ZERO, "不應保存").unwrap();
    recorder.finish().unwrap();
    assert!(!folder.exists());
    assert!(recorder.wav_path().is_none());
    assert!(recorder.text_path().is_none());
}

#[test]
fn recording_is_opt_in() {
    let settings = Settings::default();
    assert!(!settings.save_audio);
    assert!(!settings.save_text);
}

#[test]
fn wav_header_is_patched_during_recording_so_a_crash_leaves_a_playable_file() {
    let folder = folder("crash-header");
    let mut recorder = Recorder::start(
        &folder,
        RecordOptions {
            audio: true,
            text: false,
        },
    )
    .unwrap();
    recorder.write_audio(&vec![0.0; 16_000]).unwrap();
    let bytes = fs::read(recorder.wav_path().unwrap()).unwrap();
    assert_eq!(
        u32::from_le_bytes(bytes[40..44].try_into().unwrap()),
        32_000
    );
    assert_eq!(
        u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
        36 + 32_000
    );
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn original_text_is_flushed_after_each_caption() {
    let folder = folder("flush");
    let mut recorder = Recorder::start(
        &folder,
        RecordOptions {
            audio: false,
            text: true,
        },
    )
    .unwrap();
    recorder
        .write_text(Duration::from_millis(500), "我哋")
        .unwrap();
    let transcript = fs::read_to_string(recorder.text_path().unwrap()).unwrap();
    assert!(transcript.contains("我哋"), "{transcript}");
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn recordings_are_private_to_the_user() {
    use std::os::unix::fs::PermissionsExt;
    let directory = std::env::temp_dir().join(format!("st-private-{}", std::process::id()));
    let recorder = Recorder::start(
        &directory,
        RecordOptions {
            audio: true,
            text: true,
        },
    )
    .unwrap();
    for path in [recorder.wav_path(), recorder.text_path()] {
        let mode = std::fs::metadata(path.unwrap())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    drop(recorder);
    std::fs::remove_dir_all(directory).unwrap();
}
