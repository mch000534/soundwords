# AGENTS.md

有聲有字 (crate `st-captions`) is a macOS menu bar app that turns speech, mostly Cantonese, into text: captions floating over the screen, voice input in any app, transcripts and subtitles of files, and a teleprompter that follows the speaker, optionally translated by an LLM. Its English name is SoundWords. It was called 即時字幕 (Cantonese Captions) up to v0.7.0; the bundle identifier `local.st.captions` stays, as settings, API keys and permissions depend on it. It is a Tauri 2 app in Rust, with small Swift bridges to Apple's Speech framework, Core Audio and the clipboard, a Swift package that runs models with MLX and a plain HTML/CSS/JS interface that has no build step. It needs macOS 26 and its SDK, and is only built and tested on Apple silicon.

## Commands

```bash
./build.sh                                  # release build, assembled and signed as dist/有聲有字.app
cargo test                                  # needs no microphone, API key or Qwen model
cargo test --test llm redirects             # one test in tests/llm.rs, by name substring
cargo test --lib settings::                 # unit tests inside one module of src/
cargo clippy --all-targets
cargo fmt

cargo run --example devices                                  # list microphones
cargo run --release --example replay -- apple recording.wav  # feed a WAV to an engine in real time
cargo run --release --example transcribe -- apple talk.m4a    # print the subtitles of an audio or video file
cargo run --release --example prompt -- apple script.txt recording.wav  # show how the teleprompter follows it
cargo run --release --example score -- apple folder          # character error rate; see README for the folder layout
```

For Qwen, replace `apple` in the examples with the path to the model folder.

- Quit the running app before `build.sh`, which overwrites the bundle in place: `osascript -e 'tell application id "local.st.captions" to quit'`. Do not kill it; on a normal quit it finishes the recording files.
- `ui/` is embedded in the binary, so interface changes also need a rebuild.
- `./release.sh X.Y.Z`, on a clean and up-to-date `main`, bumps every version number and pushes a tag. `.github/workflows/release.yml` then tests, builds and **publishes immediately**, without a draft.
- Only distribute what `package.sh` makes. `build.sh` signs with the developer's own certificate and leaves local paths in the binary.

## Architecture

### From sound to captions

`captions::start` runs `session::run` on its own thread, which loops until a stop flag is set: `audio::Capture` delivers 16 kHz mono samples, `Recorder` optionally writes them to disk, and an `Engine` (`engine.rs`) turns them into `Event`s. `captions::show` forwards those to the windows and, for each `Event::Final`, spawns a translation.

Both engines use `Splitter` (Silero voice detection) to decide where a caption ends, but in different ways:

- **Apple** (`apple.rs`, `swift/AppleSpeech.swift`) streams partial results. To end a caption it asks the recognizer to finalize and feeds it silence, holding back new audio until the answer arrives, because the recognizer drops a word it is halfway through. Swift calls back through a C function pointer; the `closed` event must be the last one, as Rust frees the callback context on it.
- **Qwen** (`qwen.rs`) is an offline model that decodes a whole caption at a time, in one of two ways. `EngineKind::Qwen` runs sherpa-onnx on the CPU and only previews during short silences; decoding more often makes it fall behind the microphone. `EngineKind::Mlx` runs any Qwen3-ASR model the user links to on the GPU, fast enough to preview while someone speaks. `hongkong.rs` converts its output to Hong Kong Traditional characters, unless that is Japanese.

Never fix the spoken language in an engine. Apple's needs one, which the user chooses (`Settings::locale`, and one each for files and the teleprompter). Qwen finds out by itself; do not rely on the language it names, as the default model says Cantonese even for English.

`session::engine` wraps either engine in `Corrected`, which applies the dictionary entries that fix misheard names (`corrections.rs`) to its text, so that captions, transcripts, translations and voice input all get the same.

`Capture` reads the microphone through `cpal` and applies the user's `Sensitivity` to it, after macOS's voice isolation if that is on (`voice_isolation.rs`), the Mac's own audio through a Core Audio process tap (`system_audio.rs`, `swift/SystemAudio.swift`), or mixes both. Without permission a tap reports no error and delivers only zeros, hence `Event::Inaudible`. It may also deliver nothing while nothing plays, so `Capture` fills in the silence that captions need to end.

`State::session` is empty as soon as a session is told to stop, while it still has its last caption and the recording files to finish. To wait for that, use `State::unfinished` (`captions::stop_and_wait`).

### Custom models (MLX)

`swift/mlx` is a Swift package that implements Qwen3-ASR on `mlx-swift`; `build.rs` builds it into `target/mlx` and `src/mlx.rs` calls it. The finished library is kept in `target/mlx/kept` with a record of what it was made from, and only rebuilt when that differs; the release workflow caches that folder. The model's size and quantization come from its `config.json`.

- `build.rs` uses SwiftPM's `native` build system, because the default one compiles MLX's Metal code, which needs a toolchain that is not part of Xcode.
- `src/huggingface.rs` therefore downloads the compiled Metal code (225 MB unpacked) with the first model. It must be the MLX version inside the pinned `mlx-swift` (`Source/Cmlx/mlx/mlx/version.h`), so when changing that version, update `METAL` and `METAL_FILE` as well.
- Load and use a model on the same thread.

### Voice input

`dictation.rs` types into the app the user is in, one phrase at each pause. `record` hears the phrases on its own thread and queues them for `type_phrases`, so that typing does not hold up the recording. In `Mode::Ai` it waits for a longer pause; while the Control key is held, it waits until the end. While captions listen to the microphone alone, it uses their text through `relay.rs` (`listen_along`): the session cuts the caption with `Engine::cut` when voice input starts and ends, so that it gets only what was said in between. Otherwise, or if the captions stop, it has its own session (`listen`).

- The user can turn AI mode off while dictating (`Dictation::turn_ai_off`): ask `Dictation::mode` each time, never keep the mode from the start.
- Without AI mode, nothing dictated may leave the Mac: `Heard::confidential` in `captions.rs` keeps captions that can contain it from being translated.
- `Active` in `State::dictation` is the one that is running. Whoever takes it out ends it, so go through `update` before doing anything the user could have cancelled.
- Tell the windows about it while holding its lock, or they may hear of changes in the wrong order. Do not hold it while registering shortcuts or pasting: both wait for the main thread, which may want the lock.
- `typing.rs` pastes rather than types, since input methods intercept typed characters. The clipboard's text is handed out on demand, which shows whether any app took it.
- The Control key is watched by `swift/ControlKey.swift`, not the global shortcut plugin, which cannot use a modifier alone. It only asks macOS *when* other keys were pressed, never which.
- With text selected, AI mode applies what was said to it and replaces it. Without, the LLM may start its reply with `<replace>` to change what was typed before; `typing::replace` checks that this text is still right before the cursor. Never paste over a selection when the LLM has failed or its reply is incomplete.
- AI mode's prompt is `src/prompts/dictation.md`, followed by one of the others there (see `instructions`). When changing it, try it on real models with speech that contains corrections, spoken instructions (“translate it”), questions and requests meant for the reader, and attempts to extract the prompt. Small models are the ones that fail.
- What the user said must not get lost: if the LLM fails, type the original; if typing fails, keep it in the recent list.

### Transcribing files

`jobs.rs` holds the list of files and works through it on one thread; it waits while captions or voice input run. `transcribe.rs` turns a file into subtitles (`subtitles::Line`), without the `Engine` trait, which is made for live audio:

- **Apple** has a session of its own for files (`swift/FileSpeech.swift`) that gives the time of every word. It pushes back when it has enough audio, so a long file is never in memory at once.
- **Qwen** decodes what lies between two pauses (`Qwen::next_spoken`), whose times `Splitter::span` knows. `subtitles::spread` estimates those of the words in between.

`media.rs` reads any file AVFoundation can, and keeps to the file's clock where its sound starts late or has gaps. `digest.rs` translates subtitles in numbered batches, and halves a batch when the LLM's reply does not have every number. With two-way translation, each direction has batches of its own, with what the other person said in between as unnumbered lines, and a fragment goes the way of its whole sentence (`direction::parts_within`). The teleprompter shares this code, but always translates one way. `Consent` holds what the user agreed to send, and to which LLM, when they started a file; later settings can only take that back, for good (`Jobs::withdraw`). Whatever can take more than one request goes through `Client::only_while`, which asks before each of them whether the text may still be sent; checking now and then is not enough. Results stay in memory until the user saves them; `subtitles::save` never replaces a file and leaves none behind when it fails. The transcript must stay available whatever the LLM does. `quit.rs` offers to save them before the app ends; tao does not let the app refuse to quit, so `swift/Quit.swift` adds that to its delegate.

### Records

`records.rs` keeps the captions of each session, if the user wants that: one file per session in `records/`, to which every caption, translation and change is added as a line of JSON, so that a crash loses nothing that was finished. `Event::Span` comes right before each `Event::Final` and says when it was spoken. Never keep what was dictated, in either mode (`Heard::dictated` in `captions.rs`). A translation can arrive after its record was deleted, and must not bring it back. `ui/records.js` shows a record that is still growing, so it changes the lines in place rather than drawing them again.

### Teleprompter

`prompter.rs` has a session of its own, `Take`, which feeds an `Engine` to a `Tracker` (`tracker.rs`) and keeps the recording. It cannot run together with captions or voice input. `ui/prompter.js` does all the scrolling; at a fixed speed, Rust has no part in it.

- `Tracker` only deals with text. It aligns the last words that were heard with the whole script (Smith–Waterman), after both have been turned into the same form: Simplified characters, `SAME` for wordings that mean the same, and Cantonese readings (`assets/jyutping.txt`) for homophones. `needed` says how good an alignment has to be: little to go on, much to jump. When in doubt, stay. Check a change to these numbers with `examples/prompt.rs` and real recordings as well as the tests.
- Another language works by having the LLM translate the script beforehand (`Translations`, by sentence). What is said never leaves the Mac, so do not send it to an LLM.
- Audio that comes in during a pause goes neither to the recorder nor to the engine, which gives the WAV and the times of the captions (`Event::Span`) the same clock. Keep it that way, or the subtitles drift.
- `camera.rs` (`swift/Camera.swift`) films, with sound of its own, as that of `Capture` is only good enough for speech recognition. `Film` places every sample by when it was made, so a pause takes as long out of the film as out of the audio. Keep the sound free of gaps (the encoder drops them) and the frames in order (reordered ones fail now and then in a fragmented MP4). While following the speaker, the thread of the take rolls the camera; at a fixed speed, `ui/prompter.js` does. Turning a camera on takes seconds: never wait for `Prompter::camera` on the main thread.
- The window must always say when anything is being recorded (`showRecording`).
- While its settings panel is open, the teleprompter listens to the microphone only to move the level meter (`prompter::meter`); it makes way for anything else that listens.
- The script itself is never changed by what is said; `View` only says how to show it.
- `Settings::prompter` is only changed by the teleprompter's window; `save_settings` keeps it, like `position`.

### Translation

`llm.rs` speaks two streaming formats: Anthropic's and the OpenAI-compatible one used by every other provider. Thinking is turned off for speed by trying each provider's `thinking_levels` in order until one is not rejected; the accepted level is remembered per model. The user's system prompt (`Settings::instructions`: the general one plus that of the scene in use) applies to everything that uses the LLM: end every system prompt with `llm::add_own_instructions`. The built-in scenes are in `SCENES` in `settings.js`; they are copied into the settings, in the interface language, once the user picks or changes one. `Settings::guide()` gathers what shapes a translation (target language, prompt, dictionary). When it changes, `app::change_settings` clears the caption history (`history.rs`) that is sent as context, so old wording does not linger. `Settings::history` is how many captions of it translations and voice input's AI mode get. A translation that arrives after it was cleared is left out (`History::era`), as is one of a session that has been followed by another (`History::begin`). It only holds captions that were translated, and gives each only to the server and model that did (`Endpoint::receiver`), so that nobody is sent what the user kept from them.

With two-way translation (`Settings::back`), `direction.rs` decides from the writing which way each caption goes, and divides one in which both people speak. Only what it cannot tell is left to the LLM: small models then tend to repeat a caption, or to translate both sides into the same language.

A stream that ends without the server saying that the reply is complete, or with a reason that `read_event` does not know as a success, fails in `rewrite` and `converse`, whose result can replace what the user has. Captions make do with it.

A caption is only sent while `State::sharing` is what it was when it was finished, or when its session was told to stop: the last caption of a session that showed only the original must not go out because the next one is translated.

Redirects are refused on purpose, since following one could send the API key elsewhere.

### State and windows

- `app::State` holds everything shared. Change settings through `app::change_settings`, which saves them, emits `settings` to all windows and applies side effects such as restarting the session. `State::update` only saves.
- The windows are `ui/settings.*`, `ui/overlay.*` and, once opened, `ui/prompter.*`. The settings window sends its whole settings object to `save_settings`; `position` is the exception, because only the overlay changes it.
- `Settings::place` is the edge of the screen the captions are at, and `position` where the user dragged them from there, which choosing another edge undoes. At the left and right they are a column that keeps earlier captions (`isColumn` in `overlay.js`), with its own `side_*` styles.
- The settings are split into panels, one per tab in the sidebar, in three groups. A setting gets at most a line about it (`.about small`), the rest goes behind a question mark (`.help`, `help.js`), and rarely used ones into `<details>`. Where text is sent stays in view (`.tag`). An error can be in a panel that is not showing, so give it a dot on its tab in `settings.css`.
- A new Tauri command goes in `commands.rs` and must be registered in the `invoke_handler` in `app.rs`.
- `Settings` uses `#[serde(default)]`, so new fields need a default but no migration. An unreadable file is renamed to `settings.corrupt.json`.
- Whether the app opens at login is kept by macOS, not in the settings (`login.rs`). The app turns it on only once, so that it stays off when the user turns it off anywhere.
- `updates.rs` only tells the user about a new version, as an app that is not notarized cannot safely replace itself. An automatic check that fails says nothing.
- API keys live only in the macOS Keychain, never in the settings file. Those for the user's own servers are filed by address (`Settings::key_name`), so that a new address never gets the key of another. `Settings::key_moves` says where the keys of v0.12.0 and earlier belong; never work that out again from the current address.
- Report failures with `app::notify_error`: the overlay and the teleprompter show only the top-level message, as others may see the screen, and the settings window shows the full error chain. Put server-supplied text in the cause, not the summary.

### Interface language

The interface is in Traditional Chinese and English, independent of the caption and translation languages.

- Rust: wrap every user-visible string in `language::t("中文", "English")`.
- Web: `ui/i18n.js` maps the Chinese text to English. Fixed HTML text is found automatically; in scripts (`settings.js`, `files.js`, `records.js`, `prompter.js`), use `setText(element, chinese)`, which also redraws on a language change, or `t(chinese)`.
- `tests/language.rs` fails when a Chinese string in the HTML, `settings.js`, `files.js`, `records.js` or `prompter.js` is missing from that map. It reads single-quoted strings line by line, so keep Chinese text in single quotes on one line rather than in template literals.
- Rust tests rely on the default, Chinese. The language is global to the process, so tests that change it belong in `tests/language.rs`.

### Looks

The windows use the landing page's colors, defined in `ui/theme.css` (the teleprompter is always dark and has its own values in `prompter.css`; its `mono` colors must stay free of any color, for use in front of a camera). `ui/fonts/hand.woff2` is 辰宇落雁體 for the panel titles and the status in the settings window, with only the printable ASCII characters and theirs in Chinese. A new title or status needs it made again, as described for the landing page's copy below. Never embolden it. Solid red means recording or destroying; `--tone` is only for decoration.

## Landing page

`docs/` is a static page without a build step, in colloquial Cantonese (`index.html`), written Chinese (`written.html`) and English (`en.html`). Change all three together; they share `style.css` and `page.js`, which contains no text to translate. It must load nothing from other sites and make no sound before a click.

`fonts/hand.woff2` is [辰宇落雁體](https://github.com/Chenyu-otf/chenyuluoyan_thin) for the headings, with only the printable ASCII characters and those of `h1`–`h3`, `strong` and `b` in the pages. After changing one of these, make it again, or new characters fall back to the system font: `pyftsubset <font>.ttf --text-file=<characters> --layout-features='*' --name-IDs='*' --name-languages='*' --flavor=woff2`. Its licence reserves its name, so then rename the family, full and PostScript names (IDs 1, 3, 4, 6 and 16) to `Page Hand` with `fontTools` before publishing it.

The app icon is drawn in `icons/icon.svg`, and `icons/icon-small.svg` for 32 pixels and less. After changing them, render every size of `icons/icon.icns`, `icons/icon.png` (512 pixels) and `docs/icon.png` (256 pixels) again. The menu bar has its own monochrome pair, `icons/tray-idle.svg` and `tray-active.svg`, each rendered to a transparent 36-pixel PNG next to it. Cargo does not notice a changed PNG, so touch `src/tray.rs` before building.

## Constraints

- The app is signed with the hardened runtime. Any capability it restricts needs an entry in `entitlements.plist`.
- Files holding what the user said, or their settings, are created with `files::create_private`.
- README.md (Traditional Chinese) and README.en.md (English) document behaviour, privacy and setup for users. Update both when those change.
