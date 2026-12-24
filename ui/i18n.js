/** English wording, keyed by the Chinese text used in the HTML and scripts. */
const ENGLISH = {
  // Settings window
  '即時字幕': 'Cantonese Captions',
  '未開始': 'Not listening',
  '正在收音': 'Listening',
  '開始收音': 'Start Listening',
  '停止收音': 'Stop Listening',
  '按「開始收音」，字幕會出現在螢幕頂部。': 'Press Start Listening and captions will appear at the top of the screen.',
  '對着咪高峰說話，字幕會即時出現。': 'Speak into the microphone and captions will appear live.',

  '設定': 'Settings',
  '一般': 'General',
  '版本': 'Version',
  '在瀏覽器打開 GitHub 頁面': 'Open the GitHub page in your browser',
  '介面語言（Language）': 'Language',
  '繁體中文': '繁體中文',

  '快捷鍵': 'Keyboard Shortcuts',
  '開始／停止收音': 'Start or stop listening',
  '切換顯示內容': 'Switch what is shown',
  '移動字幕／完成移動': 'Move captions, or finish moving',
  '未設定': 'Not set',
  '請按組合鍵…': 'Press keys…',
  '在任何 App 都可使用。按一下組合鍵再按新的組合，即可更改；按 Esc 取消。':
    'These work in any app. To change one, click it and press the new keys. Press Esc to cancel.',
  '請用最少兩個修飾鍵（⌃ ⌥ ⇧ ⌘）加一個字母、數字或方向鍵，或單獨用 F1 至 F20。':
    'Use at least two modifier keys (⌃ ⌥ ⇧ ⌘) with a letter, number or arrow key, or F1 to F20 on its own.',
  '這個組合已用於另一個快捷鍵。': 'Another shortcut already uses these keys.',

  '聲音': 'Sound',
  '咪高峰': 'Microphone',
  '聲音來源': 'Listen to',
  '電腦聲音': 'Computer audio',
  '收錄這部 Mac 上所有 App 播放的聲音，例如影片和視像會議。第一次使用時，macOS 會要求允許錄製系統聲音。':
    'Captures what every app on this Mac plays, such as videos and video calls. The first time, macOS asks for permission to record system audio.',
  '電腦播放的聲音和咪高峰會混合成同一組字幕。請戴耳機，否則咪高峰會再收到喇叭的聲音。第一次使用時，macOS 會要求允許錄製系統聲音。':
    'Computer audio and the microphone are mixed into one set of captions. Wear headphones, or the microphone also picks up the speakers. The first time, macOS asks for permission to record system audio.',
  '播放影片或聲音，字幕會即時出現。': 'Play a video or other audio and captions will appear live.',
  '說話或播放聲音，字幕會即時出現。': 'Speak or play audio and captions will appear live.',
  '語音引擎': 'Engine',
  '系統預設': 'System default',
  '語音辨識': 'Speech recognition',
  'Apple 內置': 'Apple built-in',
  '逐字即時顯示，不用下載，聲音不會離開這部 Mac。':
    'Shows words as you speak, with nothing to download. Audio never leaves this Mac.',
  '開源模型，聲音不會離開這部 Mac。用處理器運算，字幕會遲一兩秒，也比較耗電。':
    'Open-source model. Audio never leaves this Mac. Runs on the CPU, so captions lag by a second or two and use more power.',
  '自選模型': 'Custom model',
  '用你選的 Qwen3-ASR 模型，聲音不會離開這部 Mac。用圖像處理器運算，說話時字幕會不斷更新；預設模型約需 3.5 GB 記憶體。':
    'Uses a Qwen3-ASR model of your choice. Audio never leaves this Mac. Runs on the GPU and updates captions as you speak; the default model needs about 3.5 GB of memory.',
  '模型連結': 'Model link',
  '貼上 Hugging Face 模型頁的連結；留空就用預設的香港廣東話模型（約 2.5 GB）。只支援 Qwen3-ASR 的 MLX 或原版 safetensors 模型。首次下載另加約 80 MB 的 MLX 元件。':
    'Paste the link to a model page on Hugging Face, or leave empty for the default Hong Kong Cantonese model (about 2.5 GB). Only Qwen3-ASR models in MLX or the original safetensors format work. The first download adds about 80 MB for MLX itself.',
  '模型已下載': 'Model downloaded',
  '刪除模型': 'Delete Model',
  '下載進度': 'Download progress',
  '下載模型': 'Download model',
  '下載模型（約 880 MB）': 'Download model (about 880 MB)',
  '暫停下載': 'Pause download',
  '檢查檔案…': 'Verifying…',
  '解壓中…': 'Unpacking…',
  'Qwen3-ASR 已經可以使用。': 'Qwen3-ASR is ready to use.',

  '保存原文': 'Save Original',
  '保存原文錄音': 'Save audio recording',
  '保存原文字': 'Save transcript',
  '預設關閉。開啟後，每次開始收音會保存一個 16 kHz 單聲道 WAV 及／或一個 TXT；TXT 只有原文字同時間，不包括譯文。檔案只會留在本機，設定由下一次開始收音生效。':
    'Off by default. When on, each listening session saves a 16 kHz mono WAV and/or a TXT. The TXT holds only the original text and times, not translations. Files stay on this Mac. Changes apply from the next session.',
  '錄音或記錄其他人說話前，請先告訴對方並取得同意；有些地方的法律有這個要求。保存期間，選單列圖示旁會顯示「錄音中」或「記錄中」。':
    'Before recording or transcribing other people, tell them and get their consent; some places require it by law. While saving, the menu bar icon shows “Recording” or “Saving text”.',
  '保存位置': 'Save to',
  '選擇資料夾…': 'Choose Folder…',
  '打開資料夾': 'Open Folder',
  '預設（應用程式資料夾）': 'Default (app data folder)',

  '翻譯': 'Translation',
  '顯示': 'Show',
  '只有原文': 'Original',
  '只有譯文': 'Translation',
  '兩者': 'Both',
  '翻譯服務': 'Translation Service',
  '用詞和語氣': 'Wording and Tone',
  '翻譯成': 'Translate into',
  '書面語（繁體中文）': 'Written Chinese (Traditional)',
  '普通話（簡體中文）': 'Mandarin (Simplified Chinese)',
  '英文': 'English',
  '日文': 'Japanese',
  '韓文': 'Korean',
  '其他語言…': 'Other language…',
  '語言名稱': 'Language name',
  '例如：法文、台灣國語、正式公文': 'e.g. French, Taiwanese Mandarin',
  'LLM 供應商': 'LLM provider',
  '自訂（OpenAI 兼容）': 'Custom (OpenAI-compatible)',
  '你填寫的伺服器': 'the server you enter',
  '每句字幕的文字會交給這部 Mac 上的伺服器翻譯。如果它使用雲端 model，文字仍會離開這部 Mac。':
    'The text of each caption is translated by a server on this Mac. If it uses a cloud model, the text still leaves this Mac.',
  '翻譯時，每句字幕的文字、之前最多三句、翻譯詞典和系統提示詞會經網絡傳送到：':
    'When translating, the text of each caption, up to three earlier ones, your dictionary and your system prompt are sent over the network to: ',
  '。錄音不會傳送。': '. Audio is never sent.',
  '這個地址使用未加密的 http://，同一網絡的人可能看到你的 API key 和字幕。請只在信任的網絡使用，或改用 https://。':
    'This address uses unencrypted http://. Others on the network may see your API key and captions. Use it only on a network you trust, or switch to https://.',
  '伺服器地址': 'Server address',
  '例如 http://192.168.1.20:8000/v1': 'e.g. http://192.168.1.20:8000/v1',
  '已儲存在 macOS 鑰匙圈': 'Saved in the macOS Keychain',
  '沒有就留空': 'Leave empty if there is none',
  '貼上你的 API key': 'Paste your API key',
  '儲存': 'Save',
  '移除': 'Remove',
  '重新載入': 'Reload',
  '重新載入 model 清單': 'Reload the model list',
  'Model 名稱': 'Model name',
  '請選擇…': 'Choose…',
  '未載入清單': 'List not loaded',
  '自行輸入…': 'Enter manually…',
  '正在載入 model 清單…': 'Loading the model list…',
  '這個供應商沒有可用的 model。': 'This provider has no usable models.',
  '翻譯詞典': 'Dictionary',
  '加入詞語': 'Add Term',
  '原文': 'Original',
  '譯法': 'Translation',
  '指定人名、地名或術語的譯法，例如「港鐵 → MTR」。原文和譯法都填好才會使用，由下一句字幕開始生效；轉換翻譯語言後，記得檢查譯法是否仍然適用。':
    'Set how names, places or terms are translated, e.g. “港鐵 → MTR”. A term is used once both sides are filled in, starting with the next caption. After changing the translation language, check that your terms still fit.',
  '系統提示詞': 'System prompt',
  '例如：這是科技講座，語氣要輕鬆。': 'e.g. This is a tech talk. Keep the tone casual.',
  '可留空。內容會附加在內建翻譯規則之後，由下一句字幕開始生效；寫得愈長，翻譯可能愈慢。':
    'Optional. Added after the built-in translation rules, starting with the next caption. Longer prompts may slow translation down.',
  '選一個反應快的 model，字幕會跟得更貼。': 'A fast model keeps captions closer to the speech.',
  '字幕和譯文由電腦自動產生，可能聽錯或譯錯，即使看來通順。請勿單靠字幕作醫療、法律等重要決定。':
    'Captions and translations are generated automatically and can be wrong even when they read well. Do not rely on them alone for medical, legal or other important decisions.',
  '測試翻譯': 'Test Translation',
  '翻譯中…': 'Translating…',

  '語音輸入': 'Voice Input',
  '啟用語音輸入': 'Turn on voice input',
  '在任何 App 的文字欄按一下快捷鍵，然後說話。每次停頓，剛說的一句就會輸入到游標位置，然後繼續聽。再按一下或 30 秒沒有說話就結束。也可以按住快捷鍵來說，放開後才輸入。按 Esc 結束，並放棄未輸入的文字。': 'Press the shortcut once in any app’s text field and speak. Each time you pause, what you just said is typed at the cursor, and the app keeps listening. Press again to finish, or say nothing for 30 seconds. You can also hold the shortcut while you speak, and the text is typed when you let go. Press Esc to end and drop what has not been typed yet.',
  '需要「輔助使用」權限才能輸入文字': 'Typing needs the Accessibility permission',
  '打開系統設定': 'Open System Settings',
  '輸入模式': 'Modes',
  '預設模式': 'Default mode',
  'AI 修正': 'AI correction',
  '書面語': 'Written Chinese',
  '自訂': 'Custom',
  '翻譯模式的語言': 'Translate into',
  '自訂模式的指示': 'Custom instructions',
  '例如：改成禮貌的電郵。': 'e.g. Turn it into a polite email.',
  '每個模式可以有自己的快捷鍵。按一下組合鍵再按新的組合，即可更改；按 Esc 取消。': 'Each mode can have its own shortcut. To change one, click it and press the new keys. Press Esc to cancel.',
  '最近輸入': 'Recent',
  '保留最近輸入': 'Keep recent voice input',
  '只保留最近 20 次，結束 App 就會清除，不會寫入磁碟。關閉後，仍會保留未能輸入的文字，以免遺失。': 'Keeps the last 20 until you quit the app, and never writes them to disk. When off, text that could not be typed is still kept, so it is not lost.',
  '全部清除': 'Clear All',
  '複製': 'Copy',
  '已複製': 'Copied',
  '直接輸入辨識到的文字，完全在這部 Mac 處理。': 'Types what was recognized. Everything stays on this Mac.',
  '改正聽錯的字、加標點、刪去口頭語和重複，不改變意思。': 'Corrects misheard words, adds punctuation, and removes filler words and repetitions without changing the meaning.',
  '把廣東話口語改成書面中文。': 'Turns spoken Cantonese into written Chinese.',
  '輸入譯文。': 'Types a translation.',
  '按你在下面寫的指示改寫整段文字，所以結束後才輸入。未寫指示時輸入原文。': 'Rewrites everything you said as you ask below, so it is typed at the end. Types the original if there are no instructions.',
  '除了「原文」，其他模式會把你說的文字和翻譯詞典傳送到：': 'Every mode except Original sends the text you said and your dictionary to: ',
  '這部 Mac 上的伺服器': 'the server on this Mac',
  '。供應商在「翻譯」分頁更改。錄音不會傳送。': '. Change the provider under Translation. Audio is never sent.',

  '字幕樣式': 'Caption Style',
  '文字': 'Text',
  '譯文': 'Translation',
  '字型': 'Font',
  '支援廣東話字': 'Supports Cantonese characters',
  '其他字型（部分廣東話字會用另一款字型顯示）': 'Other fonts (some Cantonese characters will use a different font)',
  '文字大小': 'Size',
  '粗幼': 'Weight',
  '文字顏色': 'Text color',
  '文字邊顏色': 'Outline color',
  '文字邊粗幼': 'Outline width',
  '背景顏色': 'Background color',
  '背景不透明度': 'Background opacity',
  '沒有': 'None',
  '全透明': 'Clear',

  '背景和位置': 'Background and Position',
  '最大闊度': 'Maximum width',
  '同時顯示句數': 'Captions on screen',
  '停頓後清除': 'Clear after silence',
  ' 句': '',
  ' 秒': ' s',
  '不清除': 'Never',
  '字幕位置': 'Caption position',
  '回到螢幕頂部': 'Reset to Top',
  '移動字幕': 'Move Captions',
  '完成移動': 'Finish Moving',

  // Caption window
  '語音輸入：AI 修正': 'Voice input: AI correction',
  '語音輸入：書面語': 'Voice input: written Chinese',
  '語音輸入：翻譯': 'Voice input: translation',
  '語音輸入：自訂': 'Voice input: custom',
  '停頓時會自動輸入，再按快捷鍵結束': 'Types when you pause. Press the shortcut to finish.',
  '說完再按快捷鍵，Esc 取消': 'Press the shortcut when you are done. Esc cancels.',
  '處理中…Esc 取消': 'Working… Esc cancels.',
  '字幕': 'Captions',
  '拖曳字幕到想放的位置': 'Drag the captions to where you want them',
  '完成': 'Done',
};

let english = false;
/** What was last written to each element, in Chinese, so it can be redrawn in either language. */
const texts = new Map();
const attributes = [];

/** Texts without a translation, such as errors from the app, are shown as they are. */
const t = (text) => (english ? (ENGLISH[text] ?? text) : text);

function setText(element, text) {
  texts.set(element, text);
  element.textContent = t(text);
}

function setLanguage(language) {
  english = language === 'en';
  document.documentElement.lang = english ? 'en' : 'zh-HK';
  for (const [node, text] of texts) node.textContent = t(text);
  for (const [element, name, text] of attributes) element.setAttribute(name, t(text));
}

// Remember the page's fixed texts before any script changes them.
const walker = document.createTreeWalker(document.documentElement, NodeFilter.SHOW_TEXT);
while (walker.nextNode()) {
  const text = walker.currentNode.data.trim();
  if (text in ENGLISH) texts.set(walker.currentNode, text);
}
for (const name of ['placeholder', 'title', 'aria-label']) {
  for (const element of document.querySelectorAll(`[${name}]`)) {
    attributes.push([element, name, element.getAttribute(name)]);
  }
}
