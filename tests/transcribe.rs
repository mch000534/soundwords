use std::f32::consts::TAU;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use st_captions::corrections::Corrections;
use st_captions::media::Media;
use st_captions::session::EngineKind;
use st_captions::transcribe::{Control, Step, Task, transcribe};

fn workspace(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("st-transcribe-{}-{name}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    folder
}

/// Writes a 16-bit stereo recording at 44.1 kHz, with the tone only on the left.
fn recording(path: &Path, seconds: f32, volume: f32) {
    const RATE: u32 = 44_100;
    let frames = (seconds * RATE as f32) as u32;
    let bytes = frames * 4;
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 4).to_le_bytes());
    wav.extend(4u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    for frame in 0..frames {
        let tone = (frame as f32 / RATE as f32 * 440.0 * TAU).sin() * volume;
        wav.extend(((tone * 32767.0) as i16).to_le_bytes());
        wav.extend(0i16.to_le_bytes());
    }
    fs::write(path, wav).unwrap();
}

#[test]
fn files_are_read_as_16_khz_mono() {
    let folder = workspace("read");
    let path = folder.join("錄音 1.wav");
    recording(&path, 2.5, 0.5);
    let mut media = Media::open(&path).unwrap();
    assert!((media.duration - 2.5).abs() < 0.01);
    let (mut all, mut samples) = (Vec::new(), Vec::new());
    loop {
        media.read(&mut samples, 1600).unwrap();
        if samples.is_empty() {
            break;
        }
        assert!(samples.len() <= 1600);
        all.extend_from_slice(&samples);
    }
    assert!((all.len() as i32 - 40_000).abs() < 200, "{}", all.len());
    let loudest = all.iter().fold(0.0f32, |loudest, s| loudest.max(s.abs()));
    assert!((0.2..0.6).contains(&loudest), "{loudest}");
    // As many waves as there were.
    let crossings = all.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    assert!((1095..=1105).contains(&crossings), "{crossings}");
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn files_without_sound_are_explained() {
    let folder = workspace("refused");
    let path = folder.join("bad.mp4");
    fs::write(&path, "not a video").unwrap();
    let error = Media::open(&path).err().unwrap();
    assert!(error.to_string().starts_with("無法讀取這個檔案"), "{error}");
    assert!(Media::open(&folder.join("missing.wav")).is_err());
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_cancelled_file_waits_no_longer() {
    let folder = workspace("cancelled");
    let path = folder.join("tone.wav");
    recording(&path, 1.0, 0.1);
    let cancel = AtomicBool::new(false);
    let mut steps = Vec::new();
    let lines = transcribe(
        &Task {
            path: &path,
            engine: EngineKind::Apple,
            model: Path::new(""),
            voice_model: Path::new(""),
            locale: "zh-HK",
            corrections: &Corrections::default(),
        },
        &mut Control {
            cancel: &cancel,
            paused: &|| true,
            report: &mut |step| {
                steps.push(step);
                cancel.store(true, Ordering::Relaxed);
            },
        },
    );
    assert_eq!(lines.unwrap(), None);
    assert_eq!(steps, [Step::Paused]);
    fs::remove_dir_all(folder).unwrap();
}
