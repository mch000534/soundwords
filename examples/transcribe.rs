//! Transcribes an audio or video file and prints its subtitles.
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use st_captions::corrections::Corrections;
use st_captions::session::EngineKind;
use st_captions::subtitles::{Content, srt};
use st_captions::transcribe::{Control, Step, Task, transcribe};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let task = Task {
        path: Path::new(&args[1]),
        engine: if args[0] == "apple" {
            EngineKind::Apple
        } else {
            EngineKind::Qwen
        },
        model: Path::new(&args[0]),
        voice_model: Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/silero_vad.onnx"
        )),
        locale: args.get(2).map_or("zh-HK", |locale| locale),
        corrections: &Corrections::default(),
    };
    let started = Instant::now();
    let mut shown = 0;
    let lines = transcribe(
        &task,
        &mut Control {
            cancel: &AtomicBool::new(false),
            paused: &|| false,
            report: &mut |step| match step {
                Step::Working(progress) if (progress * 10.0) as i32 > shown => {
                    shown = (progress * 10.0) as i32;
                    eprintln!("{shown}0% after {:.1}s", started.elapsed().as_secs_f32());
                }
                Step::Installing => eprintln!("installing Apple's model"),
                _ => {}
            },
        },
    )?;
    print!("{}", srt(&lines.unwrap_or_default(), Content::Original));
    eprintln!("took {:.1}s", started.elapsed().as_secs_f32());
    Ok(())
}
