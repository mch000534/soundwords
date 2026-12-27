# SoundWords (有聲有字)

[繁體中文](README.md) | **English**

> A speech-to-text app for macOS, made for Cantonese: live captions, voice input in any app, and transcripts and SRT subtitles of recordings and videos. All speech is recognized on your Mac, and your own LLM can translate and summarize it.

Up to v0.7.0 it was called 即時字幕 (Cantonese Captions). When updating, quit and delete the old 即時字幕.app first. Your settings, models and API keys are kept.

## Features

- **On-device speech recognition**: choose Apple's built-in recognition, Qwen3-ASR, or any Qwen3-ASR model you link to on Hugging Face. Audio never leaves your Mac.
- **Live translation (optional)**: use your own LLM account or self-hosted server to translate into written Chinese, Mandarin, English, Japanese, Korean or any language you type in.
- **File transcription**: turn a recording or video into a transcript and SRT subtitles, and have your LLM add translated subtitles and a summary.
- **Dictionary (optional)**: set how names, places and terms are translated, so translations stay consistent.
- **Live captions**: show the original, the translation or both, each with its own font, size, color and outline.
- **Choice of source**: the microphone, computer audio (such as videos and video calls), or both together.
- **Voice input (optional)**: tap the Control key in any app and speak, and the text is typed at the cursor. AI mode works out what you mean, leaves out filler words and anything you took back, and translates or rewrites it if you say so. It can also change text you have selected.
- **Global keyboard shortcuts**: start listening, switch what is shown, move the captions, or open the settings or teleprompter from any app, with keys you can change.
- **Chinese and English interface**: switch between Traditional Chinese and English in the settings.
- **Save the original (optional)**: keep each session as a WAV recording and a timestamped TXT. Off by default.
- **Teleprompter**: shows your script and scrolls along as you speak, even if you reword, add, skip or repeat something. It can record sound, film you with the camera (MP4) and write SRT subtitles at the same time.
- **History (optional)**: keep the text, translation and times of each session, to search, edit, summarize or export as TXT and SRT later. Off by default.

## Requirements

**To run**

- macOS 26 or later
- A microphone, unless you only caption computer audio
- For Qwen3-ASR: a download of about 880 MB, plus space to unpack it
- For a custom model: Apple silicon; the default model needs about 2.7 GB of disk space and 3.5 GB of memory

**To build**

- Rust (edition 2024; tested with 1.100.1)
- Xcode or the Command Line Tools with the macOS 26 SDK or later (tested with Swift 6.4.4)

So far it has only been built and tested on Apple silicon.

## Download

Get the built app from [Releases](https://github.com/mch000534/soundwords/releases/latest) (Apple silicon only). It is not notarized by Apple, so the first time you open it, go to System Settings › Privacy & Security and click Open Anyway.

The interface starts in Traditional Chinese. To change it, open 「一般」, the last item on the left of the settings window, and choose **English** under 「介面語言（Language）」.

## Build it yourself

```bash
./build.sh
open dist/有聲有字.app
```

`build.sh` compiles a release build, assembles `dist/有聲有字.app` and signs it. The first build needs a network connection to download dependencies, and a few minutes to compile MLX.

The app is signed with the hardened runtime, which keeps other programs from loading code into it. Its microphone entitlement is in `entitlements.plist`.

The script uses the first code signing identity in your keychain, or signs ad hoc if there is none. macOS ties the microphone permission and saved API keys to the signing identity, so you may have to grant access again after rebuilding an ad hoc signed version.

## Usage

1. Open the app. The settings window appears by itself. The app does not show in the Dock; use its menu bar icon from then on. The version and a GitHub link are at the bottom left of the settings window.

   By default the app opens when you log in to your Mac. It then only appears in the menu bar and does not start listening. To turn that off, use **General › Open when I log in to this Mac** in the settings.
2. Press **Start Listening** and allow access to the microphone. To caption a video or a call, first set **Sound & Recognition › Listen to** to **Computer audio** or **Both** in the settings, and allow system audio recording.
3. Speak, and captions appear at the top of the screen. You can [move them](#caption-position).

The first time you use the Apple engine, macOS may download the speech model of the language you chose.

From the menu bar icon you can start or stop listening, choose what to show and move or reset the captions; use voice input, transcribe files, open the teleprompter or the history and recordings; open the settings and quit.

### Caption position

Under **Caption Look › Caption position**, choose:

- **Top** (default) or **Bottom**: shows the last few captions, and clears them after a silence.
- **Left** or **Right**: a column of earlier captions with the latest at the bottom, for meetings and lectures. You can set its width, the number of captions (2 to 40) and the text scale. When the screen is full, the oldest go first. Silence does not clear them while listening, so when sharing your screen, keep in mind that earlier captions stay visible.

**Move Captions** lets you drag them anywhere, and **Reset Position** puts them back at the side you chose.

### Keyboard shortcuts

| Action | Default |
|--------|---------|
| Start or stop listening | ⌃⌥⌘L |
| Switch what is shown (original → translation → both) | ⌃⌥⌘D |
| Move captions, or finish moving | ⌃⌥⌘M |
| Open the settings | ⌃⌥⌘S |
| Open the teleprompter | ⌃⌥⌘P |
| Voice input (once turned on) | Tap or hold the Control key (⌃); cannot be changed |

These work in any app. Only voice input needs the Accessibility permission. To change one, click it under **General** in the settings and press the new keys. Press **Remove** to turn it off. If macOS or another app uses the same keys, the shortcut may not respond; choose a different one.

### Interface language

Choose 繁體中文 or English under **General › Language** in the settings. It takes effect at once, and only changes the app's own windows, menu and messages, not speech recognition or the translation language.

The app's name and the macOS permission prompts stay in Chinese.

### Microphone sensitivity

Adjust it under **Sound & Recognition › Microphone sensitivity**. Changes apply at once:

- **Higher** makes the sound louder, for quiet voices or ones far from the microphone.
- **Lower** ignores sound under a certain level, for places where others are talking in the background.

While listening, the microphone's level is shown below. When lowered, only sound that passes the line is recognized, so put the line between the voices in the background and your own. It also affects saved recordings and voice input, but not computer audio.

**Voice isolation** on the same page (off by default) has macOS remove noise and echo and make distant voices quieter, on your Mac. It does not tell people apart: on its own, others in the background are still recognized. Lower the sensitivity as well to leave them out.

### Speech engines

| Engine | Notes |
|--------|-------|
| Apple built-in (default) | Shows words as you speak; no model to download in the app |
| Qwen3-ASR 0.6B | Runs on the CPU, so captions lag by a second or two and use more power; download the model in the settings first |
| Custom model | Runs on the GPU and updates captions as you speak; the default is a 1.7B model tuned for Hong Kong Cantonese mixed with English |

The Apple engine listens for one language at a time. That is Cantonese unless you change **Spoken language**; files and the teleprompter have a language setting of their own. Qwen3-ASR and custom models tell languages apart by themselves, even when people take turns in two of them.

If the download is interrupted, press the button again to resume. The file's SHA-256 is checked before it is installed.

### Using another speech model

1. Under **Speech recognition**, choose **Custom model**.
2. In **Model link**, paste the link to a model page on Hugging Face, such as `https://huggingface.co/mlx-community/Qwen3-ASR-0.6B-4bit`. Leave it empty for the default, [Qwen3-ASR-1.7B-Cantonese-HK-MLX-8bit](https://huggingface.co/AFewWordsFromLeo/Qwen3-ASR-1.7B-Cantonese-HK-MLX-8bit).
3. Press **Download model**. The first time, this also downloads about 80 MB for MLX itself.

Only public Qwen3-ASR models work, in MLX or the original safetensors format, not GGUF, ONNX or other models such as Whisper. The app checks this before it downloads the weights. Larger models are more accurate but need more memory.

**Downloaded models** lists every model on this Mac with its size, both Qwen3-ASR and custom ones. Click one to switch to it. To free the space of one you no longer use, press **Delete** next to it, and again to confirm. The model in use cannot be deleted while listening. Press **Show in Finder** to see the files. Apple's own model is managed by macOS and not listed.

### Setting up the LLM

Caption translation and voice input's AI mode share one LLM, which you set up under **AI Model** in the settings:

1. Choose an **LLM provider**.
2. Enter your API key and press **Save**. Ollama and custom servers may not need one.
3. Choose a model.
4. Press **Test Translation** to check the result and how long it takes.

| Provider | Address |
|----------|---------|
| OpenAI, Anthropic, Google Gemini, DeepSeek, OpenRouter | Fixed |
| Ollama | `http://localhost:11434/v1` by default; can be changed |
| Custom (OpenAI-compatible) | Your own, such as `http://192.168.1.20:8000/v1` |

Until this is set up, the app only shows the original.

### Setting up translation

1. Set up the LLM first.
2. In the settings, set **Captions › Show** to **Translation** or **Both**.
3. Choose a language under **Translate into**.
   - **Two-way translation** (off by default) is for two people who speak different languages: choose the other one there. With written Chinese under **Translate into** and English under **Two-way translation**, Cantonese is translated into English and English into written Chinese, without switching. Use Qwen3-ASR or a custom model for this, as the Apple engine listens for one language at a time. When people reply quickly, both may end up in one caption, which the app translates in parts where it can. The translated subtitles of files follow this setting too, but voice input does not.
4. Optionally, press **Add Term** under **Dictionary** to set how a name, place or term is translated, such as “港鐵 → MTR”. All languages share one dictionary.
   - You can also correct Chinese names that are misheard, such as “陳志明 → 陳智明”. If both sides are Chinese, equally long and share at least one character, the original captions, saved text and voice input are corrected too, without an LLM. Other terms are used only for translations and AI mode.
   - **Export…** saves the dictionary as a CSV file, to back it up, move it to another Mac or share it. The file contains only completed terms, not your API key or other settings.
   - **Import…** adds the terms of a CSV file (UTF-8, two columns: original and translation) without clearing your dictionary. Blank and duplicate terms are skipped. When a term is already there with another translation, you are asked whether to keep yours or use the imported one.
5. Optionally, set your own instructions for the AI under **Dictionary & Prompts**. Both caption translation and voice input's AI mode follow them:
   - **Scenes**: work meeting, lecture or class, casual chat, work email, technology and coding, and film and TV are built in. Pick one at a time. You can edit or delete them and add your own. Deleted built-in scenes can be restored; your own cannot.
   - **Conversation History**: the AI reads the last 0 to 30 translated captions (3 by default) as one conversation, to tell who “he” is, correct misheard words and keep wording consistent. More captions may make replies slower and cost more. They are kept in memory only, and cleared when you start listening again or change the translation language, a prompt or the dictionary. Each caption is only sent again to the server and model that translated it, so switching does not pass old ones on.
   - **General instructions**: used in every scene, for example your line of work. With these empty and no scene picked, only the built-in rules apply.

### Voice input

1. In the settings, turn on **Voice Input › Turn on voice input**, and allow the app under System Settings › Privacy & Security › Accessibility when asked.
2. Click a text field in any app and tap the Control key (⌃). Speak when an animated icon and the status appear at the cursor. What is heard is shown live below the status. To see only the icon, turn off **Show status** in the settings.
3. Each time you pause, the text is typed, and the app keeps listening. The icon turns purple while the AI is at work.
4. Tap Control again when you are done. It also ends after 30 seconds without speech.

While captions are listening to the microphone, voice input uses what they recognize, so the original text is the same in both; AI mode still rewrites it. If you press Control more than about a second into a sentence, it is split there and only the rest is typed. When captions are off, or their source includes computer audio, voice input listens to the microphone itself.

You can also hold Control while you speak, and the text is typed when you let go. Shortcuts such as ⌃C work as usual and do not start voice input.

It works in two ways, which you choose with **AI mode** in the settings:

| AI mode | What is typed |
|------|------|
| On (default) | After a pause of about 1.6 seconds, what an LLM makes of what you said. Without an LLM set up, live dictation is used instead |
| Off | Live dictation: after a pause of about 0.6 seconds, the text as recognized. No LLM is used |

AI mode does not write down every word. It leaves out filler words and repetitions, corrects misheard words, and goes by what you decided last. You can also say how you want it:

| You say | It types |
|------|------|
| “嗯聽日個會改咗去三點啦，唔係，四點先啱，記得帶份 report 呀，記得帶” | 聽日個會改咗去四點，記得帶份 report。 |
| “同阿 Ken 講聲我今日唔返公司，我唔舒服，翻譯做英文” | Hi Ken, I won't be coming into the office today. I'm not feeling well. |

**Changing what was just typed**: say “no, make it four”, “drop that last sentence” or “translate it into English”, and the AI rewrites what it has just typed (up to 1,000 characters). This works if the app shares the text before the cursor and you have not pressed other keys or moved the cursor. Otherwise, the new text is added after it.

**Changing selected text**: select text in any app, then use AI mode to say what to do with it, such as “translate it into English”, “make it a table, cheapest first”, “change the second item to bread” or “reply that I'll be late”. The result replaces the selection. Press ⌘Z to undo it.

- The result is plain text, without bold, colors and other formatting.
- If the AI fails, or you press a key or click meanwhile, the selected text is left as it was.
- Some apps, such as VS Code and Google Docs, do not share their selection, so it is copied through the clipboard, which is then put back. Clipboard managers may record it.

**Standing instructions**: write them under **Dictionary & Prompts**. They are used every time, and for caption translation too, but what you ask for while speaking comes first.

Good to know:

- The AI only writes text. It does not answer questions or do anything else: “book me a table” is typed as it is, since it is meant for whoever reads it.
- How well it works depends on the model chosen under **AI Model**. Smaller ones can get your changes of mind wrong, so check what was typed. If the LLM fails or takes too long, the original is typed instead.
- Esc ends voice input at once and drops what has not been typed yet. Text already typed stays.
- It uses the same speech engine and microphone as the captions. The two can run at the same time. What you dictate then also appears in the captions, and in their recording or transcript if you save those, so take care when sharing your screen. If the source includes computer audio and you use Qwen3-ASR, the model is loaded twice and needs twice the memory.
- The text is pasted through the clipboard, which is then put back as it was.
- It does not work in password fields. If you switch to another app before a phrase has been typed, or the cursor is not in a text field, voice input ends and you can copy the rest from **Recent**.

### Transcribing files

1. Add recordings or videos under **Transcribe Files** in the settings, or drop them on the settings window. You can add several at once.
2. Choose what to save: a transcript (`.txt`), original subtitles (`.srt`), translated subtitles (`.srt`, on their own or with the original) and a summary (`.md`). The last two need [an LLM](#setting-up-the-llm).
3. Press **Transcribe**. Files are done one after another, and you can cancel at any time.
4. When one is done, look through the text and change it if needed, then press **Save…** and choose a folder. Existing files are never replaced; new ones get a number instead.

Formats that macOS can play are supported, such as WAV, MP3, M4A, MP4 and MOV. MKV, WebM and copy-protected files are not. If a video has several audio tracks, only the first is used.

- **Speed**: with Apple's engine on an M-series Mac, an hour of audio takes about one or two minutes. Qwen3-ASR is slower but writes more punctuation.
- **Language**: with Apple's engine, choose what is spoken in the file. Qwen3-ASR detects it.
- **Translation**: the language is the one set for captions. With **Two-way translation** on, each line of a conversation in two languages, such as an interview or a meeting, is translated into the other one. Use Qwen3-ASR or a custom model, or only one side is understood. The two directions are sent separately, along with what the other person said in between, so this takes more requests.
- **While listening**: transcription pauses during captions and voice input, then goes on by itself.
- **Unsaved results** are only kept in memory. The app asks whether to save them before it quits, and they are lost if you do not.
- If the translation or summary fails, you can still save the transcript and subtitles, or press **Try Again** to do only what is missing.
- It does not tell speakers apart.

### History

1. Under **History & Recordings** in the settings, turn on **Keep a history of captions** and choose when records are deleted. Get people's consent before you keep what they say.
2. Every session then becomes a record. Each sentence is written as soon as it ends, so an unexpected quit does not lose the earlier ones.
3. Search originals, translations and summaries. Press **View** to open a record, and click any text to change it.
4. Copy the text, have it summarized, or export a transcript (TXT), original, translated or bilingual subtitles (SRT) or the summary. Exporting never replaces a file.

This is separate from **Save the original**, which puts recordings and TXT files in a folder of your choice, for you to manage.

### Teleprompter

1. Choose **Teleprompter…** from the menu bar icon, or press **Open the Teleprompter** under **Teleprompter** in Settings.
2. Press **Edit Script** to type or paste your script, or open a TXT, DOCX, RTF or HTML file, and then press **Done**.
3. Choose how it scrolls and press **Start**:
   - **Follow my voice** listens to you, and keeps the sentence you are reading at the guide.
   - **Fixed speed** scrolls by a number of characters a minute, also backwards, and does not use the microphone.
4. To read higher or lower on the screen, drag the guide up or down. Its place is remembered. The colors, text size, side margins and centered text are under **Display & Recording**.

While following your voice, it deals with differences from the script like this:

| You | It |
|-----|----|
| Say colloquial Cantonese for written Chinese (嘅 for 的), or a similar word (所以 for 因此), or are misheard as a homophone | Goes on |
| Add something that is not in the script | Stays where it is, and shows what you added in italics, which you can turn off |
| Skip sentences or whole parts | Moves there once a few words make the place clear, and marks what you skipped |
| Say an earlier sentence again | Goes back to it |
| Say the same sentence in another language | Finds that sentence; see below |

When it is unsure, it does not move. You can scroll or click a sentence at any time, and it goes on from there. The marks only change how the script is shown, never the script itself; **Back to Start** clears them.

**Switching languages halfway**: under **Display & Recording**, choose the **Language I may switch to** and press **Translate Script**. The LLM translates the script beforehand, and everything after that happens on your Mac. After you change the script, only the changed sentences need to be translated again. Apple's engine only understands one language, so this needs Qwen3-ASR or a custom model.

**Recording and subtitles** (off by default): turn this on under **Display & Recording** to record (WAV) while it follows your voice, and to get SRT subtitles. They can have what you really said, the wording of the script (more accurate, with only the sentences you read) or both, and go to the folder chosen under **History & Recordings**. Nothing is recorded during a pause. Sentences you say again are kept, to choose from when editing.

**Filming** (off by default): turn on **Film me while I read** under **Display & Recording** and choose a camera. It works with either way of scrolling. The video is an MP4 of up to 1080p, with sound from the chosen microphone, in the same folder as recordings. While it follows your voice there are SRT subtitles of the same name as well.

- While sound or video is being recorded, the window has a red border, and says so at the top together with the time. During a pause the border goes away and it says that it is paused.
- Nothing is filmed during a pause, and the video goes straight on after it. At a fixed speed, filming goes on after the script has ended, so that you can say the last words. Press **Stop** to save.
- The camera picture is reversed like a mirror. You can drag it elsewhere, or hide it while filming. The video itself is not reversed.
- The sound of the video comes straight from the microphone, without microphone sensitivity or voice isolation.
- If the app ends unexpectedly, the video lacks a few seconds at most.

**Beam splitters**: the text can be flipped vertically and horizontally. Choose **Black, white and gray** under Colors to use no color at all, so that none is reflected into the camera. The camera picture is then hidden while you read (filming goes on). The buttons in the window’s title bar keep their colors; full screen hides them.

| Key | Action |
|-----|--------|
| Space | Start or pause |
| Page Up, Page Down (presentation remotes) | Previous or next sentence |
| Arrow keys | Previous or next sentence while following your voice; at a fixed speed, ↑ ↓ change the speed and ← → the direction |
| Home | Back to the start |
| F | Full screen |
| Esc | Leave full screen, or stop |

These keys only work in the teleprompter window and cannot be changed. The **Teleprompter** tab in settings lists them too.

It uses the microphone and engine chosen under **Sound & Recognition**. You can choose the microphone under **Display & Recording** too; captions and voice input use the same one. While that panel is open, the microphone is on to show its level, and nothing is recorded or sent. While it follows your voice, captions stop, voice input is not available and files wait. Qwen3-ASR on the CPU only updates when you pause, so it scrolls later; Apple's engine or a custom model works better.

## Data and privacy

| Data | Location |
|------|----------|
| Settings | `~/Library/Application Support/local.st.captions/settings.json` |
| Qwen3-ASR model | `qwen3-asr/` in the same folder |
| Custom models | `mlx/` in the same folder |
| Recordings and transcripts | `recordings/` in the same folder by default; can be changed in the settings |
| API keys | macOS Keychain, under the service name `local.st.captions`. Custom servers and Ollama have one key for each address, so enter it again after changing the address; it comes back if you change the address back |

- Speech is recognized on your Mac. Recordings are never uploaded. The app only contacts GitHub, Hugging Face or PyPI to download models, and asks GitHub once a day whether there is a new version.
- Checking for a new version only reads public release information. Your settings, content and app version are not sent, but GitHub sees your IP address. Turn it off under **General › Updates** in the settings. The app never downloads or installs a new version by itself.
- Recordings, videos, transcripts and settings can only be read by your macOS account (file mode `0600`). Some external disks do not support permissions.
- While a session is being saved, “Filming”, “Recording” or “Saving text” appears next to the menu bar icon. Get people's consent before recording or transcribing them.
- The app does not follow redirects from LLM servers, so your API key and captions are not sent on to another address.
- With a custom `http://` address, nothing is encrypted. Use one only on a network you trust.
- With translation on, the **text** of each caption is sent to the LLM provider you chose, along with as many earlier captions and their translations as you chose under **Conversation History** (3 by default), your dictionary and your system prompt. To keep everything on your Mac, set **Show** to **Original**, or use Ollama on this Mac with a local model.
- Voice input in AI mode sends the **text** you said, the text you selected, the text just typed in the same session, the original text of as many translated captions as you chose under **Conversation History**, your dictionary and your system prompt to the LLM provider you chose. If you turn it off while speaking, nothing more is sent, and what the AI was working on is dropped and typed as you said it. With AI mode off, everything stays on your Mac: even with caption translation on, captions show only the original while you dictate and are not sent. What others say in that time is not translated either.
- Files are transcribed on your Mac. Only if you choose translated subtitles or a summary is the **text** of the transcript sent to the LLM provider you chose, with your dictionary and your system prompt. The file and its sound are never sent. What you chose when you started a file counts for that file: a translation or summary turned on later, or another provider or model, is not used for it, while turning one off stops sending at once, and turning it on again does not resume that: start the file again.
- The teleprompter's script and its translation are kept in `~/Library/Application Support/local.st.captions/`, which only your macOS account can read. While it follows your voice, neither the sound nor the text leaves your Mac, and no sound is saved unless you turn on recording or filming. The camera is only used while filming, or while **Film me while I read** is on and **Display & Recording** is open; videos are only saved in your folder and never uploaded. Only when you press **Translate Script** are the script, your dictionary and your system prompt sent to your LLM provider.
- Get people's consent before translating or summarizing what they say, as it is sent to the LLM provider.
- **Recent** keeps the last 20 voice inputs in memory only, until you quit the app.
- **History** is off by default. When on, the text, translation and times of every caption are kept in unencrypted text files in `~/Library/Application Support/local.st.captions/records/`, which only your macOS account can read. Neither the sound nor what you dictate with voice input is kept. Records are deleted after 30 days (you can choose from 7 days to a year, or never), and you can delete one or all of them at any time. Only when you press **Summarize** are the original text of that record, your dictionary and your system prompt sent to your LLM provider.
- Transcripts hold only the original text, not translations.

If the settings file cannot be read, it is renamed to `settings.corrupt.json` and the defaults are used.

## Development

```bash
cargo test
```

The tests need no microphone, API key or downloaded Qwen model.

### How it works

```text
Microphone and/or computer audio → 16 kHz mono → Silero finds pauses → Speech engine → Caption window
               └→ WAV (optional)                   ├→ TXT (optional)
                                                   └→ LLM translation → Caption window
```

### Project structure

| Path | Purpose |
|------|---------|
| `src/app.rs`, `commands.rs`, `tray.rs`, `overlay.rs` | App state, interface commands, menu bar, caption window |
| `src/session.rs`, `captions.rs` | Listening sessions; passes recognized text to the captions and translation |
| `src/audio.rs`, `splitter.rs` | Audio input and mixing, splitting speech into captions |
| `src/system_audio.rs`, `swift/SystemAudio.swift` | Captures what the Mac is playing with Core Audio |
| `src/engine.rs`, `apple.rs`, `qwen.rs` | The engine interface and its two implementations |
| `src/mlx.rs`, `swift/mlx/` | Runs Qwen3-ASR on the GPU with Apple's MLX |
| `src/huggingface.rs` | Downloads, checks and installs a linked model |
| `src/dictation.rs`, `src/prompts/` | Voice input, and the instructions for the LLM |
| `src/jobs.rs`, `transcribe.rs`, `media.rs` | The list of files to transcribe, recognizing them, reading audio and video |
| `src/subtitles.rs`, `digest.rs` | Dividing and saving subtitles, translating and summarizing them |
| `src/typing.rs`, `swift/TextInput.swift` | Reads the selection, pastes text into other apps and restores the clipboard |
| `swift/ControlKey.swift`, `swift/CursorBadge.swift` | Notices the Control key pressed alone, and the icon at the cursor |
| `src/hongkong.rs` | Converts Qwen's output to Hong Kong Traditional characters and restores 「係」 |
| `src/shortcuts.rs` | Global keyboard shortcuts |
| `src/language.rs`, `ui/i18n.js` | Interface language and English wording |
| `src/llm.rs` | Translation prompt and the providers' streaming APIs |
| `src/model.rs` | Downloads, verifies and installs the Qwen model |
| `src/direction.rs` | Which language to translate each caption into, for two-way translation |
| `src/prompter.rs`, `tracker.rs` | The teleprompter: listening, recording and subtitles; comparing speech with the script |
| `src/camera.rs`, `swift/Camera.swift` | The teleprompter's camera: filming, the camera picture and writing the MP4 |
| `src/records.rs` | The history of captions: keeping, searching, editing, exporting and expiry |
| `src/recorder.rs`, `settings.rs`, `fonts.rs` | Saving the original, settings and Keychain, font list |
| `swift/AppleSpeech.swift`, `FileSpeech.swift`, `MediaFile.swift` | Bridges to Apple's Speech framework and AVFoundation, compiled by `build.rs` |
| `ui/` | Settings and caption windows (HTML, CSS and JavaScript, with no build step) |
| `tests/`, `examples/` | Integration tests, developer tools |

### Developer tools

```bash
# List microphones
cargo run --example devices

# Feed a WAV to an engine in real time and see when captions appear
cargo run --release --example replay -- apple recording.wav

# Transcribe a file and print its SRT
cargo run --release --example transcribe -- apple recording.m4a

# Read out WAV files to the teleprompter, and see how it follows the script
cargo run --release --example prompt -- apple script.txt recording.wav

# Measure the character error rate
cargo run --release --example score -- apple test-folder
```

To test Qwen, replace `apple` with the path to the model folder, such as `"$HOME/Library/Application Support/local.st.captions/qwen3-asr"`.

The folder for `score` needs 16 kHz WAV files and a `ref.tsv`, where each line is a file name, a tab and the correct text.

### Releasing a new version

```bash
./release.sh 0.2.0
```

The script updates the version number, commits, tags and pushes. GitHub Actions (`.github/workflows/release.yml`) then tests and builds, and publishes the release only if everything passes. The list of changes comes from the commit titles.

`package.sh` makes the zip for a release. It signs ad hoc and removes build paths, so the zip holds none of the developer's personal details.

## Troubleshooting

**Nothing happens, or it says “Microphone access is off”**
Turn on access in System Settings › Privacy & Security › Microphone, then start listening again.

**Computer audio gives no captions, or it says “No audio from this computer yet”**
Allow the app to record system audio in System Settings › Privacy & Security › Screen & System Audio Recording, then start listening again. Without permission, macOS reports no error and only gives the app silence.

**With “Both”, sentences appear twice or garbled**
Wear headphones. With speakers, the microphone picks up the same sound again.

**The Control key does nothing, or voice input types nothing**
Check that the app is turned on in System Settings › Privacy & Security › Accessibility. If it is on and still does nothing, for example after updating the app, remove it there with “−” and add it again.

**Only the original appears, with no translation**
Check that **Show** is not set to **Original**, and that the provider has an API key and a model.

**Translations are slow**
Switch to a faster model, and compare times with **Test Translation**. If the LLM cannot keep up with the speech, the app only translates the latest 3 captions and shows just the original of older ones still waiting. Change the number (1 to 20) under **Translation › When Translation Falls Behind**.

**Cannot reach an LLM server on the local network**
Check the server address, and make sure the app is allowed in System Settings › Privacy & Security › Local Network.

**The captions cover something**
Choose another side under **Caption Look › Caption position**, or choose **Caption Position › Move Captions** from the menu bar icon and drag them. To undo that, choose **Reset Caption Position**.

## Limitations

Captions, translations and summaries are generated automatically and can be wrong. Do not rely on them alone for medical, legal or other important decisions.

## License

This project is under the [MIT License](LICENSE).

The bundled Silero voice detection model (`assets/silero_vad.onnx`) is also under the MIT License. The Cantonese readings (`assets/jyutping.txt`) are from the Unicode Consortium's Unihan database, under the Unicode License in that file. Dependencies, MLX (MIT) and the separately downloaded models are under their own licenses.
