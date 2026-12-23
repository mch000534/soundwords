use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use st_captions::{apple::Apple, engine::Engine, engine::Event, qwen::Qwen, splitter::Splitter};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let splitter = Splitter::new(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/silero_vad.onnx"
    )))
    .unwrap();
    let mut engine: Box<dyn Engine> = match args[0].as_str() {
        "apple" => Box::new(Apple::new("zh-HK", splitter)),
        model => {
            let t = Instant::now();
            let engine = Qwen::load(Path::new(model), splitter).unwrap();
            println!("model loaded in {:.1}s", t.elapsed().as_secs_f32());
            Box::new(engine)
        }
    };
    let mut samples = Vec::new();
    for path in &args[1..] {
        let wave = sherpa_onnx::Wave::read(path).unwrap();
        let resampled = if wave.sample_rate() == 16000 {
            wave.samples().to_vec()
        } else {
            sherpa_onnx::LinearResampler::create(wave.sample_rate(), 16000)
                .unwrap()
                .resample(wave.samples(), true)
        };
        println!(
            "{path}: {:.1}s ending at {:.1}s",
            resampled.len() as f32 / 16000.0,
            (samples.len() + resampled.len()) as f32 / 16000.0
        );
        samples.extend(resampled);
        samples.extend(vec![0.0; 24000]);
    }
    let mut ready = false;
    while !ready {
        engine.push(&[]);
        engine.poll(&mut |e| ready |= e == Event::Listening);
        sleep(Duration::from_millis(20));
    }
    let start = Instant::now();
    let mut partials = 0;
    let mut print = |e: Event| match e {
        Event::Partial(t) => {
            partials += 1;
            if std::env::var("ST_TRACE").is_ok() || partials % 6 == 1 {
                println!("  {:5.1}s   … {t}", start.elapsed().as_secs_f32());
            }
        }
        e => println!("  {:5.1}s {e:?}", start.elapsed().as_secs_f32()),
    };
    for (i, chunk) in samples.chunks(1600).enumerate() {
        engine.push(chunk);
        engine.poll(&mut print);
        sleep(
            (start + Duration::from_millis(100 * (i as u64 + 1)))
                .saturating_duration_since(Instant::now()),
        );
    }
    engine.finish(&mut print);
    println!(
        "  finished at {:.1}s for {:.1}s of audio, {partials} partials",
        start.elapsed().as_secs_f32(),
        samples.len() as f32 / 16000.0
    );
}
