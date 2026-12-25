//! Reads out recordings to the teleprompter in real time, and prints how it follows the script.
//! cargo run --release --example prompt -- apple script.txt recording.wav

use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use st_captions::prompter::Take;
use st_captions::tracker::{Tracker, sentences};
use st_captions::{apple::Apple, engine::Engine, qwen::Qwen, splitter::Splitter};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let voice_model = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/silero_vad.onnx");
    let splitter = Splitter::new(Path::new(voice_model)).unwrap();
    let engine: Box<dyn Engine> = match args[0].as_str() {
        "apple" => Box::new(Apple::new("zh-HK", splitter)),
        model => Box::new(Qwen::load(Path::new(model), splitter).unwrap()),
    };
    let script = sentences(&std::fs::read_to_string(&args[1]).unwrap());
    for (index, sentence) in script.iter().enumerate() {
        println!("{index}: {}", sentence.text);
    }
    // One line for each sentence in another language.
    let translations: Vec<Vec<String>> = std::env::var("ST_TRANSLATION")
        .map(|path| std::fs::read_to_string(path).unwrap())
        .map(|text| vec![text.lines().map(str::to_owned).collect()])
        .unwrap_or_default();
    let tracker = Tracker::new(&script, &translations).unwrap();
    let mut take = Take::new(engine, tracker, script, None);
    let mut samples = Vec::new();
    for path in &args[2..] {
        println!("{path} at {:.1}s", samples.len() as f32 / 16000.0);
        samples.extend_from_slice(sherpa_onnx::Wave::read(path).unwrap().samples());
        samples.extend(vec![0.0; 16000]);
    }
    while !take.ready() {
        take.poll().unwrap();
        sleep(Duration::from_millis(20));
    }
    take.pause(false);
    let start = Instant::now();
    let mut shown = None;
    let mut slowest = Duration::ZERO;
    for (index, chunk) in samples.chunks(800).enumerate() {
        let began = Instant::now();
        take.push(chunk).unwrap();
        take.poll().unwrap();
        let view = take.tracker.view();
        slowest = slowest.max(began.elapsed());
        let state = (view.current, view.said, view.added.len());
        if shown != Some(state) {
            shown = Some(state);
            let added = view.added.last().map_or("", |added| added.text.as_str());
            println!(
                "{:5.1}s  {}:{} {added}",
                start.elapsed().as_secs_f32(),
                view.current,
                view.said
            );
        }
        let next = start + Duration::from_millis(50 * (index as u64 + 1));
        sleep(next.saturating_duration_since(Instant::now()));
    }
    take.finish(|take| println!("{:#?}", take.tracker.view()))
        .unwrap();
    println!("slowest step: {slowest:?}");
}
