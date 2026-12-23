fn main() {
    println!(
        "{}",
        serde_json::to_string_pretty(&st_captions::audio::microphones()).unwrap()
    );
}
