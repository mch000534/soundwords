# 即時字幕

**繁體中文** | [English](README.en.md)

> macOS 選單列 App：收錄麥克風或電腦播放的聲音，把粵語即時轉成浮在螢幕上的字幕，並可同時翻譯。

## 功能

- **聲音來源**：麥克風、電腦播放的聲音（例如影片和視像會議），或兩者一起。
- **本機語音辨識**：可選 Apple 內建辨識、Qwen3-ASR，或貼上 Hugging Face 連結使用自選的 Qwen3-ASR 模型，聲音不會離開這部 Mac。
- **即時翻譯（可選）**：用你自己的 LLM 帳戶或自架伺服器，譯成書面語、普通話、英文、日文、韓文或自行輸入的語言。
- **翻譯詞典（可選）**：指定人名、地名和術語的譯法，令譯文前後一致。
- **浮動字幕**：可只顯示原文、只顯示譯文或兩者；原文和譯文的字型、大小、顏色、描邊可分別調整。
- **全域快捷鍵**：在任何 App 都可開始收音、切換顯示內容或移動字幕，組合鍵可更改。
- **中英文介面**：可在設定切換繁體中文或英文介面。
- **保存原文（可選）**：每次收音可存成 WAV 錄音和附時間的 TXT，預設關閉。

## 系統需求

**執行**

- macOS 26 或以上
- 麥克風
- 使用 Qwen3-ASR 時：約 880 MB 的下載量，另需解壓空間
- 使用自選模型時：Apple silicon；預設模型約需 2.7 GB 磁碟空間和 3.5 GB 記憶體

**編譯**

- Rust（edition 2024；已用 1.100.1 測試）
- Xcode 或 Command Line Tools，需包含 macOS 26 或以上的 SDK（已用 Swift 6.4.4 測試）

目前只在 Apple silicon 上編譯和測試過。

## 下載

可在 [Releases](https://github.com/mch000534/subtitle/releases/latest) 下載編譯好的 App（只支援 Apple silicon）。App 未經 Apple 公證，第一次打開要到「系統設定 › 私隱與保安」按「強制打開」。

## 自行編譯

```bash
./build.sh
open dist/即時字幕.app
```

`build.sh` 會編譯 release 版、組成 `dist/即時字幕.app` 並簽署。首次編譯需要網絡來下載相依套件，並要幾分鐘編譯 MLX。

簽署時會開啟 Hardened Runtime，防止其他程式把程式碼載入 App；咪高峰權限寫在 `entitlements.plist`。

腳本會用鑰匙圈裡第一個程式碼簽署身分；沒有的話就用 ad hoc 簽署。macOS 把麥克風權限和已儲存的 API key 綁定到簽署身分，所以 ad hoc 簽署的版本重新編譯後，可能要重新授權。

## 使用方法

1. 打開 App，設定視窗會自動出現。App 不會顯示在 Dock，之後可從選單列圖示操作。設定視窗左下角有版本號和 GitHub 連結。
2. 按「開始收音」，並允許使用麥克風。要為影片或會議加字幕，先在設定的「聲音 › 聲音來源」選「電腦聲音」或「兩者」，並允許錄製系統聲音。
3. 說話，字幕會出現在螢幕頂部。

首次使用 Apple 引擎時，macOS 可能會先下載廣東話語音模型。

選單列圖示提供：開始／停止收音、切換顯示內容、移動字幕、字幕回到螢幕頂部、設定、結束。

### 快捷鍵

| 動作 | 預設 |
|------|------|
| 開始／停止收音 | ⌃⌥⌘L |
| 切換顯示內容（原文 → 譯文 → 兩者） | ⌃⌥⌘D |
| 移動字幕／完成移動 | ⌃⌥⌘M |

在任何 App 都可使用，不需要「輔助使用」權限。要更改，在設定的「一般」按一下組合鍵，再按新的組合；不想用就按「移除」。如果組合和其他 App 或 macOS 的相同，可能沒有反應，換另一個即可。

### 切換介面語言

在設定的「一般 › 介面語言（Language）」選「繁體中文」或「English」，立即生效。這只影響 App 的介面、選單和提示，不影響語音辨識和翻譯語言。

App 名稱和 macOS 的權限提示不會隨這個設定改變。

### 選擇語音引擎

| 引擎 | 特點 |
|------|------|
| Apple 內置（預設） | 逐字即時顯示，不用另外在 App 下載模型 |
| Qwen3-ASR 0.6B | 用處理器運算，字幕會遲一兩秒，也較耗電；要先在設定下載模型 |
| 自選模型 | 用圖像處理器運算，說話時字幕會不斷更新；預設是針對香港廣東話和中英夾雜微調的 1.7B 模型 |

下載中斷後再按一次，會由中斷處繼續；安裝前會核對 SHA-256。

### 更換語音模型

1. 在「語音辨識」選「自選模型」。
2. 在「模型連結」貼上 Hugging Face 模型頁的連結，例如 `https://huggingface.co/mlx-community/Qwen3-ASR-0.6B-4bit`。留空就用預設的 [Qwen3-ASR-1.7B-Cantonese-HK-MLX-8bit](https://huggingface.co/AFewWordsFromLeo/Qwen3-ASR-1.7B-Cantonese-HK-MLX-8bit)。
3. 按「下載模型」。首次使用會另外下載約 80 MB 的 MLX 元件。

只支援公開的 Qwen3-ASR 模型，格式要是 MLX 或原版 safetensors，不支援 GGUF、ONNX 或 Whisper 等其他模型；App 會在下載權重前先檢查。模型愈大愈準，但需要更多記憶體。

每個模型會分開保存。不再使用的，可選回該模型再按「刪除模型」，釋放磁碟空間。

### 設定翻譯

1. 在設定的「翻譯 › 顯示」選「只有譯文」或「兩者」。
2. 選「翻譯成」的語言和 LLM 供應商。
3. 填入 API key 並按「儲存」。Ollama 和自訂伺服器不一定需要 key。
4. 選擇 model。
5. 可在「翻譯詞典」按「加入詞語」，指定人名、地名或術語的譯法，例如「港鐵 → MTR」。所有語言共用同一份詞典。
6. 可在「系統提示詞」加入自己的要求，例如場合或語氣。內容會附加在內建翻譯規則之後，留空則只用內建規則。
7. 按「測試翻譯」確認結果和所需時間。

| 供應商 | 地址 |
|--------|------|
| OpenAI、Anthropic、Google Gemini、DeepSeek、OpenRouter | 固定 |
| Ollama | 預設 `http://localhost:11434/v1`，可更改 |
| 自訂（OpenAI 兼容） | 自行填寫，例如 `http://192.168.1.20:8000/v1` |

未完成設定時，App 只會顯示原文。

## 資料與私隱

| 資料 | 位置 |
|------|------|
| 設定 | `~/Library/Application Support/local.st.captions/settings.json` |
| Qwen3-ASR 模型 | 同一資料夾的 `qwen3-asr/` |
| 自選模型 | 同一資料夾的 `mlx/` |
| 錄音和文字檔 | 預設為同一資料夾的 `recordings/`，可在設定更改 |
| API key | macOS 鑰匙圈，服務名稱 `local.st.captions` |

- 語音辨識在本機進行，錄音不會上傳。只有下載模型時才會連接 GitHub、Hugging Face 或 PyPI。
- 錄音、TXT 和設定檔只有你的 macOS 帳戶可以讀取（檔案權限 `0600`）；部分外置磁碟不支援權限。
- 保存期間，選單列圖示旁會顯示「錄音中」或「記錄中」。記錄其他人說話前，請先取得對方同意。
- App 不會跟隨 LLM 伺服器的重新導向，以免把 API key 和字幕送到其他地址。
- 自訂地址使用 `http://` 時，內容不會加密，請只在信任的網絡使用。
- 開啟翻譯後，每句字幕的**文字**，連同最多三句之前的原文和譯文，以及你填寫的翻譯詞典和系統提示詞，會傳送到你選的 LLM 供應商。想完全留在本機，可選「只有原文」，或使用在這部 Mac 上運行的 Ollama 和本機模型。
- TXT 只保存原文，不包括譯文。

設定檔無法讀取時，會改名為 `settings.corrupt.json`，然後使用預設值。

## 開發

```bash
cargo test
```

測試不需要麥克風、API key 或已下載的 Qwen 模型。

### 運作流程

```text
麥克風及／或電腦聲音 → 16 kHz 單聲道 → Silero 偵測停頓 → 語音引擎 → 字幕視窗
           └→ WAV（可選）                       ├→ TXT（可選）
                                                └→ LLM 翻譯 → 字幕視窗
```

### 專案結構

| 路徑 | 用途 |
|------|------|
| `src/app.rs`、`commands.rs`、`tray.rs`、`overlay.rs` | App 狀態、介面指令、選單列、字幕視窗 |
| `src/session.rs`、`captions.rs` | 收音流程；把辨識結果送往字幕和翻譯 |
| `src/audio.rs`、`splitter.rs` | 聲音輸入和混音、斷句 |
| `src/system_audio.rs`、`swift/SystemAudio.swift` | 用 Core Audio 收錄電腦播放的聲音 |
| `src/engine.rs`、`apple.rs`、`qwen.rs` | 引擎介面和兩個實作 |
| `src/mlx.rs`、`swift/mlx/` | 用 Apple 的 MLX 在圖像處理器執行 Qwen3-ASR |
| `src/huggingface.rs` | 由連結下載、檢查和安裝自選模型 |
| `src/hongkong.rs` | 把 Qwen 的輸出轉成香港繁體，並還原「係」 |
| `src/shortcuts.rs` | 全域快捷鍵 |
| `src/language.rs`、`ui/i18n.js` | 介面語言和英文對照 |
| `src/llm.rs` | 翻譯提示詞和各供應商的串流 API |
| `src/model.rs` | 下載、核對和安裝 Qwen 模型 |
| `src/recorder.rs`、`settings.rs`、`fonts.rs` | 保存原文、設定和鑰匙圈、字型清單 |
| `swift/AppleSpeech.swift` | Apple Speech 框架的橋接，由 `build.rs` 編譯 |
| `ui/` | 設定和字幕視窗（HTML、CSS、JavaScript，不需另外建置） |
| `tests/`、`examples/` | 整合測試、開發工具 |

### 開發工具

```bash
# 列出麥克風
cargo run --example devices

# 以實時速度把 WAV 送進引擎，查看字幕何時出現
cargo run --release --example replay -- apple 錄音.wav

# 計算字元錯誤率
cargo run --release --example score -- apple 測試資料夾
```

要測試 Qwen，把 `apple` 換成模型資料夾的路徑，例如 `"$HOME/Library/Application Support/local.st.captions/qwen3-asr"`。

`score` 的資料夾要有 16 kHz 的 WAV 和一個 `ref.tsv`，每行是「檔名、Tab、正確文字」。

### 發佈新版本

```bash
./release.sh 0.2.0
```

腳本會更新版本號、commit、加上標籤並 push。之後 GitHub Actions（`.github/workflows/release.yml`）會測試、編譯，全部通過才公開 Release；更新內容取自 commit 標題。

`package.sh` 製作發佈用的 zip：使用 ad hoc 簽署，並移除編譯路徑，不會包含開發者的個人資料。

## 常見問題

**沒有反應，或顯示「未獲准使用咪高峰」**
到「系統設定 › 私隱與保安 › 咪高峰」開啟權限，然後重新開始收音。

**選了「電腦聲音」但沒有字幕，或顯示「未收到電腦播放的聲音」**
到「系統設定 › 私隱與保安 › 螢幕與系統錄音」允許即時字幕收錄系統聲音，然後重新開始收音。未獲允許時，macOS 不會報錯，只會給 App 一段靜音。

**選了「兩者」，同一句話出現兩次或混亂**
請戴耳機。用喇叭播放時，咪高峰會再收到同一段聲音。

**只有原文，沒有譯文**
檢查「顯示」是否選了「只有原文」，以及供應商的 API key 和 model 是否已設定。

**譯文出得慢**
換一個反應較快的 model，用「測試翻譯」比較時間。

**連不上區域網絡裡的 LLM 伺服器**
檢查伺服器地址，並到「系統設定 › 私隱與保安 › 本地網絡」確認已允許這個 App。

**字幕擋住畫面**
在選單列選「移動字幕」後拖曳；要還原就選「字幕回到螢幕頂部」。

## 限制

字幕和譯文自動產生，可能聽錯或譯錯。請勿單靠字幕作醫療、法律等重要決定。

## 授權

本專案採用 [MIT 授權](LICENSE)。

內附的 Silero 語音偵測模型（`assets/silero_vad.onnx`）同樣採用 MIT 授權。相依套件、MLX（MIT）和另外下載的模型，各自依照其原有授權。
