use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use ferrous_opencc::{OpenCC, config::BuiltinConfig};
use st_captions::{apple::Apple, engine::Engine, engine::Event, qwen::Qwen, splitter::Splitter};

fn distance(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let cost = diagonal + (x != y) as usize;
            diagonal = row[j + 1];
            row[j + 1] = cost.min(row[j] + 1).min(diagonal + 1);
        }
    }
    row[b.len()]
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (which, dir) = (&args[0], &args[1]);
    let simplify = OpenCC::from_config(BuiltinConfig::Hk2s).unwrap();
    let normalize = |text: &str| -> Vec<char> {
        let text = simplify
            .convert(
                &text
                    .replace('係', "系")
                    .replace('搵', "揾")
                    .replace('畀', "俾"),
            )
            .to_lowercase();
        text.chars().filter(|c| c.is_alphanumeric()).collect()
    };
    let (mut errors, mut total) = (0, 0);
    for line in std::fs::read_to_string(format!("{dir}/ref.tsv"))
        .unwrap()
        .lines()
    {
        let (name, truth) = line.split_once('\t').unwrap();
        let splitter = Splitter::new(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/silero_vad.onnx"
        )))
        .unwrap();
        let mut engine: Box<dyn Engine> = if which == "apple" {
            Box::new(Apple::new("zh-HK", splitter))
        } else {
            Box::new(Qwen::load(Path::new(which), splitter).unwrap())
        };
        let mut ready = false;
        while !ready {
            engine.poll(&mut |e| ready |= e == Event::Listening);
            sleep(Duration::from_millis(20));
        }
        let wave = sherpa_onnx::Wave::read(&format!("{dir}/{name}")).unwrap();
        let length = wave.samples().len() as f32 / 16000.0;
        let mut samples = wave.samples().to_vec();
        samples.extend(vec![0.0; 40000]);
        let (start, mut captions, mut last) = (Instant::now(), Vec::new(), 0.0);
        let mut collect = |e: Event| {
            if let Event::Final(t) = e {
                captions.push(t);
                last = start.elapsed().as_secs_f32();
            }
        };
        for (i, chunk) in samples.chunks(800).enumerate() {
            engine.push(chunk);
            engine.poll(&mut collect);
            sleep(
                (start + Duration::from_millis(50 * (i as u64 + 1)))
                    .saturating_duration_since(Instant::now()),
            );
        }
        engine.finish(&mut collect);
        let (reference, heard) = (normalize(truth), normalize(&captions.concat()));
        let wrong = distance(&reference, &heard);
        errors += wrong;
        total += reference.len();
        println!(
            "{name} {length:.1}s wrong {wrong}/{} last caption {:+.1}s after end\n   ref {truth}\n   got {}",
            reference.len(),
            last - length,
            captions.join(" | ")
        );
    }
    println!(
        "TOTAL character error rate {:.1}% ({errors}/{total})",
        100.0 * errors as f32 / total as f32
    );
}
