/** English wording, keyed by the Chinese text used in the HTML and scripts. */
const ENGLISH = {
  // Settings window
  '即時字幕': 'Live Captions',
  '未開始': 'Not listening',
  '正在收音': 'Listening',
  '開始收音': 'Start Listening',
  '停止收音': 'Stop Listening',
  '按「開始收音」，字幕會出現在螢幕頂部。': 'Press Start Listening and captions will appear at the top of the screen.',
  '對着咪高峰說話，字幕會即時出現。': 'Speak into the microphone and captions will appear live.',

  '介面': 'Interface',
  '介面語言（Language）': 'Language',
  '繁體中文': '繁體中文',

  '聲音': 'Sound',
  '咪高峰': 'Microphone',
  '系統預設': 'System default',
  '語音辨識': 'Speech recognition',
  'Apple 內置': 'Apple built-in',
  '逐字即時顯示，不用下載，聲音不會離開這部 Mac。':
    'Shows words as you speak, with nothing to download. Audio never leaves this Mac.',
  '開源模型，聲音不會離開這部 Mac。用處理器運算，字幕會遲一兩秒，也比較耗電；真人錄音測試中較 Apple 準確。':
    'Open-source model. Audio never leaves this Mac. Runs on the CPU, so captions lag by a second or two and use more power; more accurate than Apple in tests with real recordings.',
  '下載模型（約 880 MB）': 'Download model (about 880 MB)',
  '暫停下載': 'Pause download',
  '繼續下載': 'Resume download',
  '檢查檔案…': 'Verifying…',
  '解壓中…': 'Unpacking…',
  'Qwen3-ASR 已經可以使用。': 'Qwen3-ASR is ready to use.',

  '保存原文': 'Save Original',
  '保存原文錄音': 'Save audio recording',
  '保存原文字': 'Save transcript',
  '預設關閉。開啟後，每次開始收音會保存一個 16 kHz 單聲道 WAV 及／或一個 TXT；TXT 只有原文字同時間，唔包括譯文。檔案只會留在本機，設定由下一次開始收音生效。':
    'Off by default. When on, each listening session saves a 16 kHz mono WAV and/or a TXT. The TXT holds only the original text and times, not translations. Files stay on this Mac. Changes apply from the next session.',
  '保存位置': 'Save to',
  '選擇資料夾…': 'Choose Folder…',
  '打開資料夾': 'Open Folder',
  '預設（應用程式資料夾）': 'Default (app data folder)',

  '翻譯': 'Translation',
  '顯示': 'Show',
  '只有原文': 'Original',
  '只有譯文': 'Translation',
  '兩者': 'Both',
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
  '例如：這是醫學講座。「阿Ken」譯成 Ken，語氣要正式。': 'e.g. This is a medical lecture. Use a formal tone.',
  '可留空。內容會附加在內建翻譯規則之後，由下一句字幕開始生效；寫得愈長，翻譯可能愈慢。':
    'Optional. Added after the built-in translation rules, starting with the next caption. Longer prompts may slow translation down.',
  '選一個反應快的 model，字幕會跟得更貼。': 'A fast model keeps captions closer to the speech.',
  '測試翻譯': 'Test Translation',
  '翻譯中…': 'Translating…',

  '原文字樣式': 'Original Text Style',
  '譯文字樣式': 'Translation Text Style',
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

  '位置': 'Position',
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
for (const name of ['placeholder', 'title']) {
  for (const element of document.querySelectorAll(`[${name}]`)) {
    attributes.push([element, name, element.getAttribute(name)]);
  }
}
