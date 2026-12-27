/** English wording, keyed by the Chinese text used in the HTML and scripts. */
const ENGLISH = {
  // Settings window
  '有聲有字': 'SoundWords',
  '未開始': 'Not listening',
  '正在收音': 'Listening',
  '開始收音': 'Start Listening',
  '停止收音': 'Stop Listening',
  '按「開始收音」，字幕會浮在螢幕上。': 'Press Start Listening and captions will float over the screen.',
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
  '打開設定': 'Open the settings',
  '更新': 'Updates',
  '自動檢查新版本': 'Check for new versions automatically',
  '有新版本': 'New version available:',
  '已是最新版本': 'This is the latest version',
  '未檢查': 'Not checked yet',
  '檢查中…': 'Checking…',
  '略過這個版本': 'Skip This Version',
  '下載…': 'Download…',
  '立即檢查': 'Check Now',
  '打開下載頁': 'Open the download page',
  '每天向 GitHub 查詢一次最新的版本號碼，不會傳送你的設定或內容，但 GitHub 會看到你的 IP 地址。App 不會自行下載或安裝。':
    'Asks GitHub once a day which version is the latest. None of your settings or content are sent, but GitHub sees your IP address. The app does not download or install anything by itself.',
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
  '語音隔離': 'Voice isolation',
  '咪高峰敏感度': 'Microphone sensitivity',
  '標準': 'Normal',
  '音量': 'Level',
  '電腦聲音': 'Computer audio',
  '播放影片或聲音，字幕會即時出現。': 'Play a video or other audio and captions will appear live.',
  '說話或播放聲音，字幕會即時出現。': 'Speak or play audio and captions will appear live.',
  '語音引擎': 'Engine',
  '系統預設': 'System default',
  '語音辨識': 'Speech recognition',
  'Apple 內置': 'Apple built-in',
  '登入 Mac 時自動打開': 'Open when I log in to this Mac',
  '自選模型': 'Custom model',
  '模型連結': 'Model link',
  '貼上 Hugging Face 模型頁的連結；留空就用預設的香港廣東話模型（約 2.5 GB）。只支援 Qwen3-ASR 的 MLX 或原版 safetensors 模型。首次下載另加約 80 MB 的 MLX 元件。':
    'Paste the link to a model page on Hugging Face, or leave empty for the default Hong Kong Cantonese model (about 2.5 GB). Only Qwen3-ASR models in MLX or the original safetensors format work. The first download adds about 80 MB for MLX itself.',
  '模型資料夾': 'Model folder',
  '在 Finder 打開': 'Show in Finder',
  '已下載的模型': 'Downloaded models',
  '刪除': 'Delete',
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
  '保存位置': 'Save to',
  '選擇資料夾…': 'Choose Folder…',
  '打開資料夾': 'Open Folder',
  '預設（應用程式資料夾）': 'Default (app data folder)',

  '翻譯': 'Translation',
  '顯示': 'Show',
  '只有原文': 'Original',
  '只有譯文': 'Translation',
  '兩者': 'Both',
  '翻譯語言': 'Translation Language',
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
  '雙向翻譯': 'Two-way translation',
  '關閉': 'Off',
  '聽到上面的語言，就譯成這種': 'Speech already in that language is translated into this one',
  '適合兩個人用不同語言對話，例如上面選「書面語」、這裡選「英文」：廣東話會譯成英文，英文會譯成書面語。兩人接話很快時，兩句可能會在同一條字幕。檔案的翻譯字幕也會跟從這個設定，語音輸入不會。':
    'For two people who speak different languages. For example, with written Chinese above and English here, Cantonese is translated into English, and English into written Chinese. When they reply quickly, both may end up in one caption. Translated subtitles of files follow this setting too, but voice input does not.',
  'Apple 內置引擎只聽得懂一種語言。要聽到雙方說話，請在「聲音與辨識」改用 Qwen3-ASR 或自選模型。':
    'The built-in Apple engine only understands one language. To hear both sides, choose Qwen3-ASR or a custom model under Sound & Recognition.',
  '雙向翻譯已開啟：每句會譯成對方的語言。可在「即時字幕」更改。':
    'Two-way translation is on: everything is translated into the language of the other person. You can change this under Captions.',
  '雙向翻譯已開啟，但 Apple 內置引擎只聽得懂一種語言。要聽到雙方說話，請在下面改用 Qwen3-ASR 或自選模型。':
    'Two-way translation is on, but the built-in Apple engine only understands one language. To hear both sides, choose Qwen3-ASR or a custom model below.',
  'LLM 供應商': 'LLM provider',
  '自訂（OpenAI 兼容）': 'Custom (OpenAI-compatible)',
  '你填寫的伺服器': 'the server you enter',
  '每句字幕的文字會交給這部 Mac 上的伺服器翻譯。如果它使用雲端 model，文字仍會離開這部 Mac。':
    'The text of each caption is translated by a server on this Mac. If it uses a cloud model, the text still leaves this Mac.',
  '翻譯時，每句字幕的文字、參考的歷史對話、翻譯詞典和系統提示詞會經網絡傳送到：':
    'When translating, the text of each caption, the earlier ones it refers to, your dictionary and your system prompt are sent over the network to: ',
  'LLM': 'LLM',
  '字幕翻譯和語音輸入的 AI 模式都使用這部 Mac 上的伺服器。如果它使用雲端 model，文字仍會離開這部 Mac。':
    'Caption translation and voice input’s AI mode both use a server on this Mac. If it uses a cloud model, the text still leaves this Mac.',
  '字幕翻譯和語音輸入的 AI 模式都使用這個 LLM，文字會經網絡傳送到：':
    'Caption translation and voice input’s AI mode both use this LLM. Text is sent over the network to: ',
  '。錄音不會傳送。': '. Audio is never sent.',
  '這個地址使用未加密的 http://，同一網絡的人可能看到你的 API key 和傳送的文字。請只在信任的網絡使用，或改用 https://。':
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
  '也可以更正聽錯的中文名，例如「陳志明 → 陳智明」。兩邊字數相同，而且有相同的字，原文字幕和語音輸入也會一併更正。':
    'You can also correct Chinese names that are misheard, e.g. “陳志明 → 陳智明”. If both sides have the same number of characters and share at least one, the original captions and voice input are corrected too.',
  '匯入…': 'Import…',
  '匯出…': 'Export…',
  '保留現有的': 'Keep Mine',
  '用匯入的取代': 'Use Imported',
  '匯出的 CSV 檔案只包含填好的詞語，可用 Numbers 或 Excel 編輯。匯入會加到現有詞典，不會清空原有詞語。': 'The exported CSV file contains only completed terms and can be edited in Numbers or Excel. Importing adds to your dictionary without clearing it.',
  '、': ', ',
  '（': ' (',
  '）': ')',
  '。': '.',
  '譯法與現有的不同：': 'Translated differently: ',
  '已加入詞語：': 'Terms added: ',
  '。略過空白或重複：': '. Blank or duplicate, skipped: ',
  '已匯出詞典。': 'Dictionary exported.',
  '已保留現有的譯法。': 'Your translations were kept.',
  '已改用匯入的譯法。': 'The imported translations are now used.',
  '原文': 'Original',
  '譯法': 'Translation',
  '指定人名、地名或術語的譯法，例如「港鐵 → MTR」。原文和譯法都填好才會使用，由下一句字幕開始生效；轉換翻譯語言後，記得檢查譯法是否仍然適用。':
    'Set how names, places or terms are translated, e.g. “港鐵 → MTR”. A term is used once both sides are filled in, starting with the next caption. After changing the translation language, check that your terms still fit.',
  '翻譯其他人的說話前，請先告訴對方並取得同意，因為內容會傳送給 LLM 供應商。':
    'Before translating what other people say, tell them and get their consent, as it is sent to the LLM provider.',
  '開着字幕時，你口述的內容也會顯示在字幕，分享螢幕時請留意；開啟了保存錄音或文字的話，也會一併保存。關閉 AI 模式後，口述期間的字幕只顯示原文，不會傳送去翻譯。':
    'While captions are on, what you dictate also appears in them, so take care when sharing your screen. If you save recordings or text, it is saved too. With AI mode off, captions show only the original while you dictate, and are not sent for translation.',
  '翻譯追不上時': 'When Translation Falls Behind',
  '只翻譯最新的': 'Only translate the latest captions',
  '系統提示詞': 'System Prompt',
  '歷史對話': 'Conversation History',
  '參考之前的字幕': 'Refer to earlier captions',
  ' 句': '',
  '不參考': 'None',
  '句數愈多，愈能理解前文，但反應可能較慢，用量也較多。只會參考已翻譯的字幕，重新開始收音、更改翻譯語言、提示詞或詞典後會清空。':
    'More captions give more context, but replies may be slower and cost more. Only translated captions are used. They are cleared when you start listening again or change the translation language, a prompt or the dictionary.',
  '情景': 'Scenes',
  '目前情景': 'Current scene',
  '新增情景': 'New Scene',
  '名稱': 'Name',
  '這個情景的提示詞': 'Prompt for this scene',
  '例如：這是產品發佈會，觀眾是一般市民，用詞要淺白。': 'e.g. This is a product launch for the general public. Use plain words.',
  '加回預設情景': 'Restore Built-in Scenes',
  '刪除這個情景': 'Delete Scene',
  '確定刪除？': 'Really Delete?',
  '不使用': 'None',
  '未命名情景': 'Untitled scene',
  '通用指示': 'General Instructions',
  '所有情景都適用': 'Used in every scene',
  '例如：我從事建築業，數字用阿拉伯數字。': 'e.g. I work in construction. Write numbers as digits.',
  '工作會議': 'Work meeting',
  '這是工作會議。用專業、簡潔的語氣。人名、日期、數字、金額和負責人必須準確，未決定的事不要寫成已決定。': 'This is a work meeting. Use a professional, concise tone. Names, dates, figures, amounts and who is responsible must be accurate. Do not present open questions as decided.',
  '講座與課堂': 'Lecture or class',
  '這是講座或課堂。用清楚易明的語氣，同一個術語前後用同一個譯法。專有名詞要準確，已有通用譯法的就用通用譯法。': 'This is a lecture or class. Be clear and easy to follow, and translate a term the same way every time. Be accurate with proper nouns, and use their established translation if there is one.',
  '日常閒談': 'Casual chat',
  '這是朋友之間的閒談。用自然、輕鬆的語氣，保留幽默和情緒。俗語和潮語譯出意思，不要逐字直譯。': 'This is a chat between friends. Use a natural, relaxed tone and keep the humour and emotion. Translate the meaning of idioms and slang, not the words.',
  '工作電郵': 'Work email',
  '文字會用於工作電郵。用有禮、得體的語氣和完整的句子；中文要用書面語，不用口語。不要自行加上沒有說過的稱呼、問候或署名。': 'The text is for work emails. Use a polite, appropriate tone and full sentences without slang. Write Chinese in standard written Chinese, not colloquial Cantonese. Do not add a salutation, greeting or signature that was not said.',
  '科技與編程': 'Technology and coding',
  '內容關於科技和編程。產品名稱、程式碼、指令和業界慣用的英文術語保留英文，並用正確的大小寫，例如 GitHub、API、JavaScript。': 'This is about technology and programming. Keep product names, code, commands and common industry terms in English with the right capitals, such as GitHub, API and JavaScript.',
  '影片與劇集': 'Film and TV',
  '這是影片或劇集的對白。用口語化、簡短的句子，配合角色的語氣和情緒。笑話和俗語用相近的說法表達。': 'This is dialogue from a film or series. Use short, colloquial sentences that fit the character’s tone and emotion. Find equivalents for jokes and idioms.',
  '選一個反應快的 model，字幕會跟得更貼。': 'A fast model keeps captions closer to the speech.',
  '測試翻譯': 'Test Translation',
  '翻譯中…': 'Translating…',

  '語音輸入': 'Voice Input',
  '啟用語音輸入': 'Turn on voice input',
  '需要「輔助使用」權限才能輸入文字': 'Typing needs the Accessibility permission',
  '打開系統設定': 'Open System Settings',
  '模式': 'Mode',
  '即時聽寫：每次停頓，剛說的一句就會輸入，然後繼續聽。完全在這部 Mac 處理。': 'Live dictation: each time you pause, what you just said is typed, and the app keeps listening. Everything stays on this Mac.',
  'AI 模式': 'AI mode',
  '停頓時，AI 會先理解你的意思再輸入：刪去贅字和重複，跟從你最後的決定。你也可以說「唔係，四點先啱」或「翻譯做英文」來修改剛輸入的文字；或者先選取一段文字，再說出要怎樣改。未設定 LLM 時會改用即時聽寫。': 'When you pause, AI works out what you mean before it types, without filler words, repetitions or anything you took back. Say “no, make it four” or “translate it into English” to change what was just typed, or select text first and say how to change it. Without an LLM set up, live dictation is used instead.',
  '游標旁的圖示': 'Icon at the Cursor',
  '顯示狀態': 'Show status',
  '最近輸入': 'Recent',
  '保留最近輸入': 'Keep recent voice input',
  '全部清除': 'Clear All',
  '複製': 'Copy',
  '已複製': 'Copied',
  'AI 模式會把你說的文字、選取或剛輸入的文字、參考的歷史對話、翻譯詞典和系統提示詞傳送到：': 'AI mode sends the text you said, the text you selected or just typed, the earlier captions it refers to, your dictionary and your system prompt to: ',
  '這部 Mac 上的伺服器': 'the server on this Mac',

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

  '最大闊度': 'Maximum width',
  '同時顯示句數': 'Captions on screen',
  '停頓後清除': 'Clear after silence',
  ' 句': '',
  ' 秒': ' s',
  '不清除': 'Never',
  '字幕位置': 'Caption position',
  '頂部': 'Top',
  '底部': 'Bottom',
  '左邊': 'Left',
  '右邊': 'Right',
  '自行拖曳': 'Drag them yourself',
  '還原位置': 'Reset Position',
  '在螢幕一邊直排顯示之前的字幕，最新一句在最底。收音期間不會因停頓而清除；停止收音後，才按「停頓後清除」的時間消失。':
    'Shows earlier captions in a column at the side of the screen, with the latest at the bottom. Silence does not clear them while listening. Once you stop, they disappear after the time set for Clear after silence.',
  '闊度': 'Width',
  '歷史句數': 'Captions kept',
  '文字比例': 'Text scale',
  '移動字幕': 'Move Captions',
  '完成移動': 'Finish Moving',

  // Files
  '檔案轉錄': 'Transcribe Files',
  '把語音或影片檔拖到這裡，或按「加入檔案…」。': 'Drop audio or video files here, or press Add Files…',
  '加入檔案…': 'Add Files…',
  '開始轉錄': 'Transcribe',
  '儲存…': 'Save…',
  '總結': 'Summary',
  '按一下文字就可以修改，修改後要再儲存。': 'Click any text to change it, then save again.',
  '輸出項目': 'What to Save',
  '逐字稿（.txt）': 'Transcript (.txt)',
  '原文字幕（.srt）': 'Original subtitles (.srt)',
  '翻譯字幕（.srt）': 'Translated subtitles (.srt)',
  '不需要': 'None',
  '原文和譯文': 'Original and translation',
  '總結（.md）': 'Summary (.md)',
  '檔案語言': 'Spoken language',
  '廣東話': 'Cantonese',
  '國語（繁體）': 'Mandarin (Traditional)',
  '普通話（簡體）': 'Mandarin (Simplified)',
  '輪候中': 'Waiting',
  '準備中…': 'Preparing…',
  '正在下載 Apple 的語音模型…': 'Downloading Apple’s speech model…',
  '轉錄中': 'Transcribing',
  '暫停：正在收音': 'Paused while listening',
  '翻譯中': 'Translating',
  '總結中': 'Summarizing',
  '無法轉錄': 'Could not transcribe',
  '已儲存': 'Saved',
  '重試': 'Try Again',
  '加上翻譯／總結': 'Add Translation/Summary',
  '查看': 'View',
  '未儲存，確定移除？': 'Not saved. Remove?',
  '取消': 'Cancel',
  '和字幕一樣': 'Same as captions',
  '（已刪除的模型）': '(deleted model)',
  'Apple 內置的速度最快，時間最準確，但標點較少。第一次使用其他語言時，macOS 會先下載該語言的模型。':
    'Apple’s own is the fastest with the most accurate times, but has little punctuation. The first time you use another language, macOS downloads its model.',
  'Qwen3-ASR 會自動分辨語言。每句的時間準確，句子中間分成兩條字幕時，分界的時間是估算的。':
    'Qwen3-ASR detects the language by itself. The times of sentences are accurate; where one is divided into two subtitles, the time in between is an estimate.',
  '已儲存到所選的資料夾。同名的檔案不會被覆寫，新檔案會加上編號。':
    'Saved to the folder you chose. Existing files are never replaced; new ones get a number instead.',

  // Records
  '收音紀錄': 'History',
  '保存收音紀錄': 'Keep a history of captions',
  '自動刪除': 'Delete automatically',
  '7 天後': 'After 7 days',
  '30 天後': 'After 30 days',
  '90 天後': 'After 90 days',
  '一年後': 'After a year',
  '不自動刪除': 'Never',
  '搜尋': 'Search',
  '原文、譯文或總結': 'Original, translation or summary',
  '還未有紀錄。開啟「保存收音紀錄」後，每次收音的文字會在這裡出現。':
    'Nothing yet. Turn on Keep a history of captions, and the text of each session appears here.',
  '找不到相符的紀錄。': 'No matching records.',
  '全部刪除': 'Delete All',
  '確定刪除所有紀錄？': 'Delete all records?',
  '複製文字': 'Copy Text',
  '已複製': 'Copied',
  '產生總結': 'Summarize',
  '重新總結': 'Summarize Again',
  '匯出格式': 'Export format',
  '譯文字幕（.srt）': 'Translated subtitles (.srt)',
  '雙語字幕（.srt）': 'Bilingual subtitles (.srt)',
  '匯出…': 'Export…',

  // Teleprompter
  '提詞器': 'Teleprompter',
  '打開提詞器': 'Open the Teleprompter',
  '提詞器的按鍵': 'Teleprompter Keys',
  '開始／暫停': 'Start / pause',
  '上一句／下一句': 'Previous / next sentence',
  '上一句／下一句（跟隨說話時）': 'Previous / next sentence (following my voice)',
  '加快／減慢（固定速度時）': 'Faster / slower (fixed speed)',
  '倒播／向前（固定速度時）': 'Reverse / forward (fixed speed)',
  '離開全螢幕，或結束': 'Leave full screen, or stop',
  '只在提詞器視窗使用時有效，不能更改。簡報遙控器一般用 Page Up 和 Page Down，可以直接換句。MacBook 可按 fn 加方向鍵：↑ 是 Page Up，↓ 是 Page Down，← 是 Home。':
    'These only work in the teleprompter window and cannot be changed. Presentation remotes usually send Page Up and Page Down, so they work right away. On a MacBook, hold fn with an arrow key: ↑ is Page Up, ↓ is Page Down and ← is Home.',
  '貼上或開啟講稿，就可以開始提詞。': 'Paste or open a script to begin.',
  '輸入講稿': 'Enter a Script',
  '在 Finder 顯示': 'Show in Finder',
  '編輯講稿': 'Edit Script',
  '捲動方式': 'Scrolling',
  '跟隨說話': 'Follow my voice',
  '固定速度': 'Fixed speed',
  '空白鍵': 'Space bar',
  '開始': 'Start',
  '暫停': 'Pause',
  '繼續': 'Continue',
  '結束': 'Stop',
  '取消倒數': 'Cancel Countdown',
  '重頭開始': 'Back to Start',
  '回到講稿開頭，並清除標示': 'Go back to the start of the script and clear the marks',
  '倒播': 'Reverse',
  '速度': 'Speed',
  ' 字／分鐘': '/min',
  '顯示與錄製': 'Display & Recording',
  '全螢幕': 'Full Screen',
  '離開全螢幕': 'Leave Full Screen',
  '字體大小': 'Text size',
  '左右邊距': 'Side margins',
  '文字靠中對齊': 'Center the text',
  '視線引導線': 'Reading guide',
  '引導線高度': 'Height of the guide',
  '上下拖曳引導線，就可以調整它的高度。': 'Drag the guide up or down to change its height.',
  '開始前倒數 3 秒': 'Count down 3 seconds',
  '上下反轉': 'Flip vertically',
  '左右反轉': 'Flip horizontally',
  '配色': 'Colors',
  '墨綠': 'Dark green',
  '黑白灰': 'Black, white and gray',
  '「黑白灰」不使用任何彩色，避免分光鏡把顏色反射入鏡頭。朗讀時亦不顯示鏡頭畫面。':
    'Black, white and gray uses no color at all, so that a beam splitter throws none into the camera. The camera picture is also hidden while you read.',
  '保持在其他視窗上面': 'Keep on top of other windows',
  '顯示加插的內容': 'Show what I add',
  '已講': 'Read',
  '正在講': 'Reading now',
  '跳過': 'Skipped',
  '用其他字詞或語言講': 'Reworded or in another language',
  '加插的內容': 'Added',
  '朗讀語言': 'Language I read in',
  '可能轉用的語言': 'Language I may switch to',
  '普通話': 'Mandarin',
  '翻譯講稿': 'Translate Script',
  '講稿有句子未翻譯': 'Some sentences are not translated yet',
  '講稿已翻譯': 'The script is translated',
  '錄音': 'Recording',
  '錄音中': 'Recording',
  '錄影中': 'Filming',
  '錄影和錄音中': 'Filming and recording',
  '已暫停錄音': 'Recording paused',
  '已暫停錄影': 'Filming paused',
  '已暫停錄影和錄音': 'Filming and recording paused',
  '準備錄音': 'Ready to record',
  '準備錄影': 'Ready to film',
  '準備錄影和錄音': 'Ready to film and record',
  '正在開啟鏡頭…': 'Turning on the camera…',
  '正在儲存影片…': 'Saving the video…',
  '講稿已完，仍在錄影。按「結束」儲存影片。': 'The script has ended, but you are still being filmed. Press Stop to save the video.',
  '錄影': 'Video',
  '提詞時錄影': 'Film me while I read',
  '鏡頭': 'Camera',
  '預設鏡頭': 'Default camera',
  '找不到之前所選的鏡頭': 'The chosen camera was not found',
  '錄影時顯示鏡頭畫面': 'Show the camera picture while filming',
  '跟隨說話時同時錄音': 'Record while following my voice',
  'SRT 字幕': 'SRT subtitles',
  '實際說的話': 'What I really said',
  '講稿原文': 'Wording of the script',
  '講稿': 'Script',
  '開啟檔案…': 'Open File…',
  '清除': 'Clear',
  '確定清除？': 'Clear it?',
  '在這裡輸入或貼上講稿': 'Type or paste your script here',
  '自動儲存在這部 Mac。支援 TXT、DOCX、RTF 和 HTML 檔案，只會讀取文字。':
    'Saved automatically on this Mac. Opens TXT, DOCX, RTF and HTML files, of which only the text is used.',
  ' 字': ' characters',
  '正在載入語音模型…': 'Loading the speech model…',
  '已儲存 ': 'Saved ',
  ' 個檔案': ' files',

  // Caption window
  '字幕': 'Captions',
  '拖曳字幕到想放的位置': 'Drag the captions to where you want them',
  '完成': 'Done',

  // Settings by category
  '更多樣式':
    'More styles',
  '即時字幕':
    'Captions',
  '字幕外觀':
    'Caption Look',
  '工具':
    'Tools',
  '紀錄與錄音':
    'History & Recordings',
  '聲音與辨識':
    'Sound & Recognition',
  'AI 模型':
    'AI Model',
  '詞典與提示詞':
    'Dictionary & Prompts',
  '說明':
    'Explain',
  '清走雜音和回音':
    'Removes noise and echo',
  '由 macOS 處理，並減弱較遠的人聲。它不會分辨是誰在說話；要略過背景的人，請同時調低敏感度。':
    'Done by macOS, which also weakens voices further away. It cannot tell who is speaking; to leave out people in the background, lower the sensitivity as well.',
  '聽不到細聲或較遠的說話，可以調高；會誤收背景人聲，就調低。調低時，音量超過直線才會辨識，所以把直線放在背景人聲和你的音量之間。即時生效，保存的錄音和語音輸入也適用。':
    'Turn it up if quiet or distant speech is missed, and down if voices in the background are picked up. When turned down, only sound louder than the line is recognized, so put the line between the background voices and yours. Takes effect at once, and applies to saved recordings and voice input too.',
  '開始收音後顯示':
    'Shown while listening',
  '聲音只在這部 Mac 處理，不會傳送':
    'Sound is processed on this Mac only and is never sent',
  '只顯示原文，不會傳送任何內容':
    'Only the original is shown, and nothing is sent',
  '進階':
    'Advanced',
  'AI 跟不上時略過舊字幕':
    'Skip old captions when the AI falls behind',
  '較舊而又未開始翻譯的字幕只會顯示原文，讓譯文追上說話。句數愈少，譯文愈跟得上；愈多，漏譯愈少，但可能較遲出現。':
    'Older captions that are not translated yet only show the original, so that translations catch up. Fewer keeps them closer to the speech; more misses fewer, but they may appear later.',
  '字幕和譯文由電腦自動產生，可能出錯，重要決定請勿單靠字幕。':
    'Captions and translations are made by a computer and can be wrong. Do not rely on them alone for important decisions.',
  '直排字幕':
    'Column of captions',
  '按一下 Control 鍵（⌃）開始說話':
    'Press the Control key (⌃) to start speaking',
  '在任何 App 的文字欄按一下 Control 鍵，游標旁出現圖示就可以說話。每次停頓，文字就會輸入，然後繼續聽。再按一下 Control 鍵，或 30 秒沒有說話就結束。也可以按住 Control 鍵來說，放開才輸入。按 Esc 結束，並放棄未輸入的文字。':
    'Press the Control key once in a text field of any app, and speak when an icon appears by the cursor. Each time you pause, the text is typed and it keeps listening. It ends when you press Control again or say nothing for 30 seconds. You can also hold Control while you speak, to type when you let go. Esc ends it and drops what has not been typed.',
  '刪走口頭語，照你說的翻譯或改寫':
    'Drops filler words, and translates or rewrites as you ask',
  '即時聽寫完全在這部 Mac 處理':
    'Plain dictation is processed on this Mac only',
  '游標旁顯示文字':
    'Show text by the cursor',
  '下次語音輸入時生效':
    'Applies from the next voice input',
  '在圖示後面顯示模式、操作提示和聽到的文字。關閉後只顯示圖示。':
    'Shows the mode, hints and what was heard after the icon. When off, only the icon is shown.',
  '最近 20 次，結束 App 就清除':
    'The last 20, cleared when the app quits',
  '不會寫入磁碟。關閉後，仍會保留未能輸入的文字，以免遺失。':
    'Nothing is written to disk. When off, text that could not be typed is still kept, so that it is not lost.',
  '轉錄在這部 Mac 進行':
    'Transcribed on this Mac',
  '支援 WAV、MP3、M4A、MP4、MOV 等 macOS 能播放的格式，不支援 MKV 和 WebM。收音或語音輸入期間會暫停。結果在儲存前只留在記憶體，結束 App 就會消失。':
    'Opens what macOS can play, such as WAV, MP3, M4A, MP4 and MOV, but not MKV or WebM. It pauses while you use captions or voice input. Until you save them, results are only in memory and are lost when the app quits.',
  '翻譯和總結會傳送逐字稿文字':
    'Translation and summaries send the transcript\'s text',
  '翻譯和總結會把逐字稿的文字、翻譯詞典和系統提示詞傳送到你在「AI 模型」所選的供應商，聲音不會傳送。處理其他人的說話前，請先取得對方同意。譯文語言和雙向翻譯跟「即時字幕」的設定，總結用介面語言。':
    'Translation and summaries send the transcript\'s text, your dictionary and system prompt to the provider chosen under AI Model; sound is not sent. Get consent before processing what other people said. The translation language and two-way translation follow Captions, and summaries use the interface language.',
  '跟隨你說話自動捲動':
    'Scrolls along as you speak',
  '在螢幕上顯示講稿。說錯、改用字詞、加插、跳過或重講都可以；沒有把握時會停在原位。':
    'Shows your script on screen. You can misspeak, reword, add, skip or repeat; when unsure it stays where it is.',
  '使用咪高峰和「聲音與辨識」所選的語音引擎。提詞期間，字幕、語音輸入和檔案轉錄會停止或等候。鏡頭、咪高峰和錄製在提詞器視窗的「顯示與錄製」設定。':
    'Uses the microphone and the speech engine chosen under Sound & Recognition. While prompting, captions, voice input and transcription stop or wait. The camera, microphone and recording are set under Display & Recording in the teleprompter window.',
  '講稿、聲音和文字都留在這部 Mac':
    'Your script, voice and words stay on this Mac',
  '只有在提詞器按「翻譯講稿」時，講稿才會傳送到你在「AI 模型」所選的供應商。':
    'The script is only sent to the provider chosen under AI Model when you press Translate Script in the teleprompter.',
  '鍵盤和簡報遙控器':
    'Keyboard and presentation remote',
  '記錄別人說話前，先告訴對方並取得同意':
    'Tell people and get their consent before recording what they say',
  '有些地方的法律有這個要求。保存期間，選單列圖示旁會顯示「錄音中」或「記錄中」。':
    'Some places require this by law. While saving, “Recording” or “Saving text” shows next to the menu bar icon.',
  '紀錄':
    'History',
  '原文、譯文和時間，預設關閉':
    'Original, translation and times; off by default',
  '每次收音的文字都會留在這部 Mac，不包括聲音，也不包括語音輸入的內容。每小時會檢查並刪除過期的紀錄；關閉後，已有的紀錄仍會保留到期滿或你刪除為止。':
    'The text of every session is kept on this Mac, without the sound and without what you say for voice input. Records that are too old are deleted within the hour. When you turn this off, earlier records stay until they are too old or you delete them.',
  '錄音和文字檔':
    'Sound and text files',
  '16 kHz 單聲道 WAV':
    '16 kHz mono WAV',
  '只有原文和時間的 TXT':
    'A TXT with only the original and times',
  '每次開始收音各保存一個檔案。預設關閉，設定由下一次開始收音生效。檔案只會留在本機。':
    'One file of each is saved every time you start listening. Off by default, and a change applies from the next start. The files stay on this Mac.',
  '過往紀錄':
    'Past records',
  '按一下文字就可以修改，修改會自動保存。按「產生總結」時，才會把這個紀錄的原文、翻譯詞典和系統提示詞傳送到你在「AI 模型」所選的供應商。':
    'Click any text to change it; changes are saved as you go. Only when you press Summarize are this record\'s original text, your dictionary and system prompt sent to the provider chosen under AI Model.',
  '詞典':
    'Dictionary',
  '人名、地名、術語的譯法':
    'How names, places and terms are translated',
  '提示詞':
    'Prompts',
  '字幕翻譯和語音輸入的 AI 模式都會跟從通用指示和目前情景，情景選擇後立即使用，每次只用一個，修改會自動儲存。兩者會附加在內建規則之後，可留空；寫得愈長，反應可能愈慢。':
    'Caption translation and voice input\'s AI mode follow the general instructions and the current occasion. An occasion applies as soon as you choose it, one at a time, and changes are saved as you go. Both are added after the built-in rules and can be left empty; the longer they are, the slower the replies may be.',
  '字幕譯文的語言仍以「即時字幕」分頁為準。語音輸入時，你說出的要求優先。':
    'The language of caption translations still follows the Captions tab. What you ask for while dictating comes first.',
  '令人名和語氣前後一致':
    'Keeps names and tone consistent',
  'AI 會把之前的字幕當作同一段對話來理解，例如「佢」是指誰、聽錯了哪個字。字幕翻譯和語音輸入的 AI 模式都適用。句數愈多，愈能理解前文，但反應可能較慢，用量也較多。只會參考已翻譯的字幕，重新開始收音、更改翻譯語言、提示詞或詞典後會清空。':
    'The AI reads earlier captions as part of the same conversation, to tell who “he” is or what was misheard. Applies to caption translation and voice input\'s AI mode. More helps it understand, but may be slower and use more. Only translated captions are used, and they are cleared when you start listening again or change the language, prompt or dictionary.',
  '只出現在選單列，不會自動收音':
    'Only appears in the menu bar, and does not listen by itself',
  '轉用語言時先翻譯講稿':
    'The script is translated before you switch languages',
  '用另一種語言講同一句時，App 會用預先翻譯好的講稿尋找位置。按「翻譯講稿」時，講稿、翻譯詞典和系統提示詞會傳送到你在「AI 模型」所選的供應商；你說的話只在這部 Mac 處理，不會傳送。':
    'To find the same sentence said in another language, the app uses a translation of the script made beforehand. When you press Translate Script, the script, your dictionary and system prompt are sent to the provider chosen under AI Model; what you say is processed on this Mac only and is not sent.',
  'Apple 內置引擎只聽得懂所選的朗讀語言。要中途轉用另一種語言，請在設定的「聲音與辨識」改用 Qwen3-ASR 或自選模型。':
    'Apple\'s engine only understands the reading language. To switch languages halfway, choose Qwen3-ASR or your own model under Sound & Recognition in Settings.',
  '字幕和語音輸入亦會使用這個咪高峰。':
    'Captions and voice input use this microphone too.',
  '預設關閉，存成 MP4':
    'Off by default; saved as MP4',
  '兩種捲動方式都可以錄影，連同上面所選咪高峰的聲音存成 MP4，存放位置和錄音相同。暫停期間不會錄影。鏡頭畫面可以拖到其他位置；打開這個面板時會先開啟鏡頭，方便你調整位置，不會儲存。':
    'Works with either way of scrolling, and saves an MP4 with sound from the microphone chosen above, in the same place as recordings. Nothing is filmed during a pause. You can drag the camera picture elsewhere. While this panel is open the camera is on so that you can set it up, but nothing is saved.',
  '預設關閉，存成 WAV 和 SRT':
    'Off by default; saved as WAV and SRT',
  '錄音和字幕會存到設定的「紀錄與錄音」所選的資料夾。跟隨說話時錄音或錄影，都會有字幕。「講稿原文」只包括有講的句子。暫停期間不會錄音，重講的句子會保留。':
    'The recording and subtitles go to the folder chosen under History & Recordings. There are subtitles whenever you record or film while it follows your voice. Wording of the script only has the sentences you read. Nothing is recorded during a pause, and sentences you say again are kept.',
  '逐字即時顯示，不用下載。':
    'Words appear as you speak, with nothing to download.',
  '說話語言': 'Spoken language',
  '字幕和語音輸入只聽這種語言': 'The only one captions and voice input listen for',
  '自動分辨語言。字幕會遲一兩秒，也比較耗電。':
    'Tells languages apart by itself. Captions are a second or two behind, and it uses more power.',
  '自動分辨語言，說話時字幕不斷更新；預設模型約需 3.5 GB 記憶體。':
    'Tells languages apart by itself. Captions keep updating as you speak; the default model needs about 3.5 GB of memory.',
  '收錄所有 App 播放的聲音。第一次使用要允許錄製系統聲音。':
    'Records what every app plays. The first time, you have to allow recording system audio.',
  '請戴耳機，以免咪高峰再收到喇叭的聲音。第一次使用要允許錄製系統聲音。':
    'Use headphones, or the microphone picks up the speakers again. The first time, you have to allow recording system audio.',
  '。供應商在「AI 模型」分頁更改。錄音不會傳送。':
    '. Change the provider under AI Model. Recordings are not sent.',
  '文字交給這部 Mac 上的伺服器（雲端 model 仍會傳出）':
    'Text goes to the server on this Mac (a cloud model still sends it on)',
  '會把文字傳送到':
    'Text is sent to ',
  '處理別人的說話前，先取得同意':
    'get consent before processing what others say',
  'AI 模式會把文字傳送到':
    'AI mode sends text to ',
  '翻譯、AI 模式和總結會把文字傳送到':
    'Translation, AI mode and summaries send text to ',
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
