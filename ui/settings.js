const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

const OTHER = 'other';
const SELF_HOSTED = {
  ollama: 'http://localhost:11434/v1',
  custom: '例如 http://192.168.1.20:8000/v1',
};
const ENGINE_NOTES = {
  apple: '逐字即時顯示，不用下載。',
  qwen: '自動分辨語言。字幕會遲一兩秒，也比較耗電。',
  mlx: '自動分辨語言，說話時字幕不斷更新；預設模型約需 3.5 GB 記憶體。',
};
const SOURCE_NOTES = {
  system: '收錄所有 App 播放的聲音。第一次使用要允許錄製系統聲音。',
  both: '請戴耳機，以免咪高峰再收到喇叭的聲音。第一次使用要允許錄製系統聲音。',
};
const AI_NOTES = {
  true: '停頓時，AI 會先理解你的意思再輸入：刪去贅字和重複，跟從你最後的決定。你也可以說「唔係，四點先啱」或「翻譯做英文」來修改剛輸入的文字；或者先選取一段文字，再說出要怎樣改。未設定 LLM 時會改用即時聽寫。',
  false: '即時聽寫：每次停頓，剛說的一句就會輸入，然後繼續聽。完全在這部 Mac 處理。',
};
/** The scenes to start with, in the interface language until the user first picks or changes one. */
const SCENES = [
  {
    id: 'meeting',
    name: '工作會議',
    prompt: '這是工作會議。用專業、簡潔的語氣。人名、日期、數字、金額和負責人必須準確，未決定的事不要寫成已決定。',
  },
  {
    id: 'lecture',
    name: '講座與課堂',
    prompt: '這是講座或課堂。用清楚易明的語氣，同一個術語前後用同一個譯法。專有名詞要準確，已有通用譯法的就用通用譯法。',
  },
  {
    id: 'chat',
    name: '日常閒談',
    prompt: '這是朋友之間的閒談。用自然、輕鬆的語氣，保留幽默和情緒。俗語和潮語譯出意思，不要逐字直譯。',
  },
  {
    id: 'email',
    name: '工作電郵',
    prompt: '文字會用於工作電郵。用有禮、得體的語氣和完整的句子；中文要用書面語，不用口語。不要自行加上沒有說過的稱呼、問候或署名。',
  },
  {
    id: 'technology',
    name: '科技與編程',
    prompt: '內容關於科技和編程。產品名稱、程式碼、指令和業界慣用的英文術語保留英文，並用正確的大小寫，例如 GitHub、API、JavaScript。',
  },
  {
    id: 'film',
    name: '影片與劇集',
    prompt: '這是影片或劇集的對白。用口語化、簡短的句子，配合角色的語氣和情緒。笑話和俗語用相近的說法表達。',
  },
];
const LISTENING_HINTS = {
  microphone: '對着咪高峰說話，字幕會即時出現。',
  system: '播放影片或聲音，字幕會即時出現。',
  both: '說話或播放聲音，字幕會即時出現。',
};
const UNITS = {
  size: (v) => `${v} px`,
  weight: (v) => v,
  outlineWidth: (v) => (v ? `${v} px` : t('沒有')),
  backgroundOpacity: (v) => (v ? `${Math.round(v * 100)}%` : t('全透明')),
  width: (v) => `${Math.round(v * 100)}%`,
  captions: (v) => `${v}${t(' 句')}`,
  sideWidth: (v) => `${Math.round(v * 100)}%`,
  sideCaptions: (v) => `${v}${t(' 句')}`,
  sideScale: (v) => `${Math.round(v * 100)}%`,
  clearAfter: (v) => (v ? `${v}${t(' 秒')}` : t('不清除')),
};
UNITS.translationSize = UNITS.size;
UNITS.translationWeight = UNITS.weight;
UNITS.translationOutlineWidth = UNITS.outlineWidth;

let settings;
let listening = false;
let unlocked = false;
let installing = false;
/** Whether the current provider has a saved key. */
let hasKey = false;
let models = [];
/** Imported terms that the dictionary translates differently, until the user decides. */
let conflicts = [];
let saveTimer;
let previewTimer;
/** What the last check for a new version found. */
let update;
/** The shortcut waiting for its new keys. */
let recording;

/** Shows the sample caption only briefly while the user is adjusting its style. */
function pulsePreview() {
  invoke('set_preview', { on: true });
  clearTimeout(previewTimer);
  previewTimer = setTimeout(() => invoke('set_preview', { on: false }), 4000);
}

function account() {
  return (settings.accounts[settings.provider] ??= { url: '', model: '' });
}

/**
 * Makes a button ask before it does something that cannot be undone: only a second click does it. Going
 * elsewhere takes the question back. That cannot be left to the button's `blur`: WebKit does not focus a
 * button that is clicked, and takes the focus from one that has it before the click arrives. Returns what takes
 * the question back, which also shows the label in the current language.
 */
function confirmFirst(button, [label, question], action, needed = () => true) {
  const elsewhere = (event) => {
    if (!button.contains(event.target)) ask(false);
  };
  const ask = (asking) => {
    button.classList.toggle('asking', asking);
    setText(button, asking ? question : label);
    for (const event of ['pointerdown', 'focusin']) {
      if (asking) document.addEventListener(event, elsewhere, true);
      else document.removeEventListener(event, elsewhere, true);
    }
  };
  ask(false);
  button.addEventListener('click', () => {
    if (needed() && !button.classList.contains('asking')) return ask(true);
    ask(false);
    action();
  });
  return () => ask(false);
}

/** Sends changes at most every 80 ms, so dragging a slider updates the captions smoothly. */
function save() {
  saveTimer ??= setTimeout(saveNow, 80);
}

async function saveNow() {
  clearTimeout(saveTimer);
  saveTimer = undefined;
  try {
    await invoke('save_settings', { settings });
  } catch (error) {
    showHint(error, true);
  }
}

function showHint(text, isError = false) {
  setText($('hint'), text);
  $('hint').classList.toggle('error', isError);
}

function fillSelect(select, options, value) {
  select.replaceChildren(...options);
  select.value = value;
}

function showListening() {
  setText($('status'), listening ? '正在收音' : '未開始');
  setText($('listen'), listening ? '停止收音' : '開始收音');
  $('listen').classList.toggle('active', listening);
}

function showRecording() {
  showRecordOptions();
  $('save-audio').checked = settings.save_audio;
  $('save-text').checked = settings.save_text;
  setText($('recordings-path'), settings.recordings_dir || '預設（應用程式資料夾）');
  $('recordings-path').title = settings.recordings_dir || '';
}

/** Shows each column's heading in the style set below it. */
function showSample(id, style) {
  const sample = $(id).style;
  const size = Math.min(style.size, 28);
  sample.fontFamily = `"${style.font}"`;
  sample.fontSize = `${size}px`;
  sample.fontWeight = style.weight;
  sample.color = style.color;
  // Scaled along with the text, and half of the stroke is hidden behind it.
  sample.webkitTextStroke = `${(style.outlineWidth * 2 * size) / style.size}px ${style.outlineColor}`;
  const opacity = Math.round(settings.style.backgroundOpacity * 100);
  sample.backgroundColor = `color-mix(in srgb, ${settings.style.backgroundColor} ${opacity}%, transparent)`;
}

function showStyle() {
  const { style } = settings;
  showSample('source-sample', style);
  showSample('translation-sample', {
    font: style.translationFont,
    size: style.translationSize,
    weight: style.translationWeight,
    color: style.translationColor,
    outlineColor: style.translationOutlineColor,
    outlineWidth: style.translationOutlineWidth,
  });
  for (const input of document.querySelectorAll('[data-style]')) {
    const name = input.dataset.style;
    input.value = settings.style[name];
    if (UNITS[name]) input.nextElementSibling.textContent = UNITS[name](settings.style[name]);
  }
}

async function showEngine() {
  setText($('engine-note'), ENGINE_NOTES[settings.engine]);
  const custom = settings.engine === 'mlx';
  $('mlx-settings').hidden = !custom;
  $('locale-row').hidden = settings.engine !== 'apple';
  $('locale').value = settings.locale;
  $('mlx-model').value = settings.mlx_model;
  setText($('engine-error'), '');
  if (!installing) setText($('model-install'), custom ? '下載模型' : '下載模型（約 880 MB）');
  try {
    const installed = await invoke('model_installed');
    $('model-download').hidden = installed && !installing;
  } catch (error) {
    // The link is not a model.
    $('model-download').hidden = !installing;
    setText($('engine-error'), error);
  }
  showDownloaded();
}

/** Lists the models on this Mac, to switch between them or delete them. */
async function showDownloaded() {
  const list = await invoke('downloaded_models');
  showFileEngines(list);
  $('downloaded').hidden = !list.length;
  // macOS keeps Apple's own model to itself.
  $('model-folder').hidden = settings.engine === 'apple' && !list.length;
  const focused = $('downloaded-list').contains(document.activeElement);
  $('downloaded-list').replaceChildren(...list.map(downloadedRow));
  if (focused) $('downloaded-list').querySelector('input:checked')?.focus();
}

function downloadedRow({ engine, link, name, size, chosen }) {
  const row = document.createElement('div');
  row.className = 'row';
  const label = document.createElement('label');
  const choice = document.createElement('input');
  choice.type = 'radio';
  choice.name = 'downloaded';
  choice.checked = chosen;
  choice.addEventListener('change', async () => {
    settings.engine = engine;
    if (engine === 'mlx') settings.mlx_model = link;
    await saveNow();
    showAll();
  });
  const title = document.createElement('span');
  title.textContent = name;
  title.title = name;
  const space = document.createElement('small');
  space.textContent = size < 1e9 ? `${Math.round(size / 1e6)} MB` : `${(size / 1e9).toFixed(1)} GB`;
  label.append(choice, title, space);
  const remove = document.createElement('button');
  remove.setAttribute('aria-description', name);
  // Downloading it again takes long.
  confirmFirst(remove, ['刪除', '確定刪除？'], async () => {
    try {
      await invoke('remove_model', { engine, link });
      showEngine();
    } catch (error) {
      setText($('engine-error'), error);
    }
  });
  row.append(label, remove);
  return row;
}

function showTarget() {
  const preset = [...$('target').options].some((option) => option.value === settings.target);
  $('target').value = preset ? settings.target : OTHER;
  $('target-other-row').hidden = preset;
  if (!preset) $('target-other').value = settings.target;
  // Written Chinese is what Cantonese is translated into, so the two are no pair.
  const cantonese = ['written', 'spoken Cantonese in Traditional Chinese characters'];
  const same = (language) => language === settings.target || [language, settings.target].every((one) => cantonese.includes(one));
  for (const option of $('back').options) option.disabled = same(option.value);
  if (same(settings.back)) settings.back = '';
  $('back').value = settings.back;
  $('back-engine').hidden = !settings.back || settings.engine !== 'apple';
  showFileBack();
}

async function showDictation() {
  const { dictation } = settings;
  $('dictation-enabled').checked = dictation.enabled;
  $('dictation-settings').hidden = !dictation.enabled;
  $('dictation-ai').checked = dictation.ai;
  setText($('dictation-ai-note'), AI_NOTES[dictation.ai]);
  $('dictation-send').hidden = !dictation.ai;
  $('dictation-local').hidden = dictation.ai;
  $('show-status').checked = dictation.show_status;
  $('keep-recent').checked = dictation.keep_recent;
  showTypingPermission();
}

async function showTypingPermission() {
  $('typing-permission').hidden = !settings.dictation.enabled || (await invoke('typing_allowed'));
}

async function showLogin() {
  $('login').checked = await invoke('opens_at_login');
}

function showUpdate() {
  const { version, skipped, checked } = update;
  const news = `${t('有新版本')} ${version}`;
  $('check-updates').checked = settings.check_updates;
  $('update').hidden = !version || skipped;
  $('update').textContent = news;
  $('update-skip').hidden = !version || skipped;
  $('update-open').hidden = !version;
  setText($('update-status'), version ? news : checked ? '已是最新版本' : '未檢查');
}

async function showRecent() {
  const entries = await invoke('recent_dictations');
  $('recent').hidden = !entries.length;
  $('recent-clear-row').hidden = !entries.length;
  $('recent').replaceChildren(
    ...entries.map(({ id, source, text }) => {
      const row = document.createElement('div');
      row.className = 'entry';
      const words = document.createElement('p');
      words.textContent = text;
      if (source !== text) words.title = source;
      const copy = document.createElement('button');
      copy.textContent = t('複製');
      copy.addEventListener('click', async () => {
        await invoke('copy_dictation', { id });
        copy.textContent = t('已複製');
        setTimeout(() => (copy.textContent = t('複製')), 1500);
      });
      row.append(words, copy);
      return row;
    }),
  );
}

function showModels() {
  const { model } = account();
  const ids = model && !models.includes(model) ? [model, ...models] : models;
  const options = ids.map((id) => new Option(id, id));
  if (!model) options.unshift(new Option(t(models.length ? '請選擇…' : '未載入清單'), ''));
  options.push(new Option(t('自行輸入…'), OTHER));
  fillSelect($('model'), options, model);
}

const LOCAL_HOSTS = ['localhost', '127.0.0.1', '[::1]'];

/** Says where text goes in each panel that uses the LLM, and warns if it travels unencrypted. */
function showSharing() {
  const { provider } = settings;
  const selfHosted = provider in SELF_HOSTED;
  let url;
  try {
    url = new URL(account().url || (provider === 'ollama' ? SELF_HOSTED.ollama : ''));
  } catch {
    // Not filled in yet, or not an address.
  }
  const local = selfHosted && LOCAL_HOSTS.includes(url?.hostname);
  const receiver = selfHosted ? url?.host || t('你填寫的伺服器') : $('provider').selectedOptions[0].text;
  setText(
    $('sharing-note'),
    local
      ? '每句字幕的文字會交給這部 Mac 上的伺服器翻譯。如果它使用雲端 model，文字仍會離開這部 Mac。'
      : `${t('翻譯時，每句字幕的文字、參考的歷史對話、翻譯詞典和系統提示詞會經網絡傳送到：')}${receiver}${t('。供應商在「AI 模型」分頁更改。錄音不會傳送。')}`,
  );
  setText(
    $('llm-note'),
    local
      ? '字幕翻譯和語音輸入的 AI 模式都使用這部 Mac 上的伺服器。如果它使用雲端 model，文字仍會離開這部 Mac。'
      : `${t('字幕翻譯和語音輸入的 AI 模式都使用這個 LLM，文字會經網絡傳送到：')}${receiver}${t('。錄音不會傳送。')}`,
  );
  setText(
    $('dictation-sharing'),
    `${t('AI 模式會把你說的文字、選取或剛輸入的文字、參考的歷史對話、翻譯詞典和系統提示詞傳送到：')}${local ? t('這部 Mac 上的伺服器') : receiver}${t('。供應商在「AI 模型」分頁更改。錄音不會傳送。')}`,
  );
  const to = `${local ? t('這部 Mac 上的伺服器') : receiver}`;
  for (const [id, text] of [
    ['sharing-note-tag', local ? t('文字交給這部 Mac 上的伺服器（雲端 model 仍會傳出）') : `${t('會把文字傳送到')} ${to}　·　${t('處理別人的說話前，先取得同意')}`],
    ['dictation-sharing-tag', local ? t('文字交給這部 Mac 上的伺服器（雲端 model 仍會傳出）') : `${t('AI 模式會把文字傳送到')} ${to}`],
    ['llm-note-tag', local ? t('文字交給這部 Mac 上的伺服器（雲端 model 仍會傳出）') : `${t('翻譯、AI 模式和總結會把文字傳送到')} ${to}`],
  ]) {
    $(id).textContent = text;
    $(id).parentElement.classList.toggle('send', !local);
    $(id).parentElement.classList.toggle('local', local);
  }
  $('url-warning').hidden = !selfHosted || local || url?.protocol !== 'http:';
}

function showProvider() {
  const { provider } = settings;
  const selfHosted = provider in SELF_HOSTED;
  $('provider').value = provider;
  $('url-row').hidden = !selfHosted;
  $('url').placeholder = t(SELF_HOSTED[provider] ?? '');
  $('url').value = account().url;
  showSharing();
  $('key').value = '';
  $('key').placeholder = t(hasKey ? '已儲存在 macOS 鑰匙圈' : selfHosted ? '沒有就留空' : '貼上你的 API key');
  setText($('key-save'), hasKey ? '移除' : '儲存');
  $('model-other-row').hidden = true;
  showModels();
}

/** Loads what depends on the provider: whether it has a key, and its models. */
async function loadProvider() {
  const { provider } = settings;
  const { url } = account();
  const elsewhere = () => provider !== settings.provider || url !== account().url;
  models = [];
  hasKey = false;
  setText($('model-note'), '');
  showProvider();
  const found = await invoke('has_key', { provider });
  if (elsewhere()) return;
  hasKey = found;
  showProvider();
  if (hasKey || (provider in SELF_HOSTED && (provider === 'ollama' || account().url))) await loadModels();
}

async function loadModels() {
  const { provider } = settings;
  const { url } = account();
  const elsewhere = () => provider !== settings.provider || url !== account().url;
  const note = $('model-note');
  note.classList.remove('error');
  setText(note, '正在載入 model 清單…');
  try {
    const found = await invoke('list_models');
    if (elsewhere()) return;
    models = found;
    setText(note, models.length ? '' : '這個供應商沒有可用的 model。');
  } catch (error) {
    if (elsewhere()) return;
    note.classList.add('error');
    setText(note, error);
  }
  showModels();
}

function termInput(term, key, label) {
  const input = document.createElement('input');
  input.type = 'text';
  input.spellcheck = false;
  input.autocomplete = 'off';
  input.placeholder = t(label);
  input.setAttribute('aria-label', t(label));
  input.value = term[key];
  input.addEventListener('input', () => {
    term[key] = input.value;
    save();
  });
  input.addEventListener('keydown', (event) => {
    // 229 is the Enter that confirms a word in a Chinese input method.
    if (event.key === 'Enter' && !event.isComposing && event.keyCode !== 229) addTerm();
  });
  return input;
}

function termRow(term) {
  const row = document.createElement('div');
  row.className = 'term';
  const arrow = document.createElement('span');
  arrow.textContent = '→';
  const remove = document.createElement('button');
  remove.textContent = t('移除');
  remove.addEventListener('click', () => {
    settings.glossary = settings.glossary.filter((other) => other !== term);
    showGlossary();
    save();
  });
  const nameButton = () => remove.setAttribute('aria-label', `${t('移除')} ${term.source}`.trim());
  row.addEventListener('input', nameButton);
  nameButton();
  row.append(termInput(term, 'source', '原文'), arrow, termInput(term, 'translation', '譯法'), remove);
  return row;
}

function showGlossary() {
  $('glossary').hidden = !settings.glossary.length;
  $('glossary').replaceChildren(...settings.glossary.map(termRow));
}

function showGlossaryNote(text, isError = false) {
  setText($('glossary-note'), text);
  $('glossary-note').classList.toggle('error', isError);
}

function showConflicts() {
  const sources = [...new Set(conflicts.map(({ source }) => source))];
  $('glossary-conflicts').hidden = !sources.length;
  const names = sources.slice(0, 3).join(t('、')) + (sources.length > 3 ? '…' : '');
  $('glossary-question').textContent = `${t('譯法與現有的不同：')}${sources.length}${t('（')}${names}${t('）')}`;
}

async function importGlossary() {
  const result = await invoke('import_glossary', { current: settings.glossary });
  if (!result) return;
  settings.glossary = result.glossary;
  conflicts = result.conflicts;
  showGlossary();
  showConflicts();
  showGlossaryNote(`${t('已加入詞語：')}${result.added}${t('。略過空白或重複：')}${result.skipped}${t('。')}`);
  await saveNow();
}

/** Puts the imported translations where the old ones were. */
function replaceConflicts() {
  const imported = Map.groupBy(conflicts, ({ source }) => source);
  const glossary = settings.glossary.flatMap((term) => {
    const source = term.source.trim();
    if (!conflicts.some((other) => other.source === source)) return [term];
    const terms = imported.get(source) ?? [];
    imported.delete(source);
    return terms;
  });
  settings.glossary = [...glossary, ...[...imported.values()].flat()];
  showGlossary();
  save();
}

function endConflicts(text) {
  conflicts = [];
  showConflicts();
  showGlossaryNote(text);
}

function scenes() {
  return settings.scenes ?? SCENES.map(({ id, name, prompt }) => ({ id, name: t(name), prompt: t(prompt) }));
}

const currentScene = () => scenes().find(({ id }) => id === settings.scene);

function sceneOption({ id, name }) {
  return new Option(name.trim() || t('未命名情景'), id);
}

function showScenes() {
  const list = scenes();
  const scene = currentScene();
  fillSelect($('scene'), [new Option(t('不使用'), ''), ...list.map(sceneOption)], scene?.id ?? '');
  $('scene-settings').hidden = !scene;
  $('scene-name').value = scene?.name ?? '';
  $('scene-prompt').value = scene?.prompt ?? '';
  $('scene-remove').hidden = !scene;
  $('scene-restore').hidden = SCENES.every(({ id }) => list.some((other) => other.id === id));
  $('scene-actions').hidden = $('scene-remove').hidden && $('scene-restore').hidden;
  resetSceneRemove();
}

function changeScenes(list, id) {
  settings.scenes = list;
  settings.scene = id;
  showScenes();
  save();
}

function editScene(property, value) {
  settings.scenes = scenes();
  const scene = currentScene();
  scene[property] = value;
  $('scene').selectedOptions[0].textContent = sceneOption(scene).textContent;
  save();
}

/** Moves to the unused last row if there is one, instead of piling up empty rows. */
function addTerm() {
  const last = settings.glossary.at(-1);
  if (!last || last.source.trim() || last.translation.trim()) {
    settings.glossary.push({ source: '', translation: '' });
    showGlossary();
  }
  $('glossary').lastElementChild.querySelector('input').focus();
}

const MODIFIERS = [
  ['ctrlKey', 'Control', '⌃'],
  ['altKey', 'Alt', '⌥'],
  ['shiftKey', 'Shift', '⇧'],
  ['metaKey', 'Super', '⌘'],
];
const ARROWS = { ArrowUp: '↑', ArrowDown: '↓', ArrowLeft: '←', ArrowRight: '→' };

/** Turns `Control+Alt+KeyL` into `⌃⌥L`. */
function keysText(keys) {
  return keys
    .split('+')
    .map((key) => MODIFIERS.find(([, name]) => name === key)?.[2] ?? ARROWS[key] ?? key.replace(/^(Key|Digit)/, ''))
    .join('');
}

function showShortcuts() {
  for (const button of document.querySelectorAll('[data-shortcut]')) {
    const name = button.dataset.shortcut;
    const keys = settings.shortcuts[name];
    const label = button.closest('.row').firstElementChild.textContent;
    const text = recording === name ? t('請按組合鍵…') : keys ? keysText(keys) : t('未設定');
    button.textContent = text;
    button.setAttribute('aria-label', `${label} ${text}`);
    const remove = button.nextElementSibling;
    remove.disabled = !keys;
    remove.setAttribute('aria-label', `${t('移除')} ${label}`);
  }
}

/** The app's own shortcuts are off while recording, or their keys would never arrive here. */
async function pauseShortcuts(on) {
  try {
    await invoke('pause_shortcuts', { on });
  } catch (error) {
    setText($('shortcut-error'), error);
  }
}

function startRecording(name) {
  recording = name;
  setText($('shortcut-error'), '');
  showShortcuts();
  pauseShortcuts(true);
}

async function stopRecording() {
  if (!recording) return;
  recording = undefined;
  showShortcuts();
  await saveNow();
  // Clicking another shortcut has already started recording that one.
  if (!recording) pauseShortcuts(false);
}

function recordKeys(event) {
  if (!recording || event.key === 'Tab') return;
  event.preventDefault();
  if (event.key === 'Escape') {
    stopRecording();
    return;
  }
  if (event.repeat || ['Control', 'Alt', 'Shift', 'Meta'].includes(event.key)) return;
  const held = MODIFIERS.filter(([property]) => event[property]).map(([, name]) => name);
  const alone = /^F([1-9]|1\d|20)$/.test(event.code);
  if (!alone && (held.length < 2 || !/^(Key[A-Z]|Digit\d|Arrow\w+)$/.test(event.code))) {
    setText($('shortcut-error'), '請用最少兩個修飾鍵（⌃ ⌥ ⇧ ⌘）加一個字母、數字或方向鍵，或單獨用 F1 至 F20。');
    return;
  }
  const keys = [...held, event.code].join('+');
  if (Object.entries(settings.shortcuts).some(([name, other]) => name !== recording && other === keys)) {
    setText($('shortcut-error'), '這個組合已用於另一個快捷鍵。');
    return;
  }
  settings.shortcuts[recording] = keys;
  setText($('shortcut-error'), '');
  stopRecording();
}

function showSensitivity() {
  const { sensitivity } = settings;
  setText($('sensitivity-value'), sensitivity ? `${sensitivity > 0 ? '+' : '−'}${Math.abs(sensitivity)}` : '標準');
}

function showHistory() {
  const { history } = settings;
  setText($('history-value'), history ? `${history}${t(' 句')}` : '不參考');
}

function showBacklog() {
  setText($('backlog-value'), `${settings.backlog}${t(' 句')}`);
}

/** Keeps the level meter up to date while it is showing. */
async function showLevel() {
  if (!document.hidden && $('level').offsetParent) {
    const { level, floor } = await invoke('microphone_level');
    $('level').firstElementChild.style.transform = `scaleX(${level})`;
    $('level').classList.toggle('ignored', floor !== null && level < floor);
    const mark = $('level').lastElementChild;
    mark.hidden = floor === null;
    mark.style.left = `${floor * 100}%`;
  }
  setTimeout(showLevel, 100);
}

function showAll() {
  for (const group of document.querySelectorAll('.segments')) {
    const value = settings[group.dataset.setting];
    group.querySelector(`[value="${value}"]`).checked = true;
  }
  $('translation-settings').hidden = settings.display === 'source';
  $('translation-send').hidden = settings.display === 'source';
  $('source-only').hidden = settings.display !== 'source';
  const column = settings.place === 'left' || settings.place === 'right';
  $('column-settings').hidden = !column;
  $('edge-settings').hidden = column;
  $('microphone').value = settings.microphone ?? '';
  $('microphone-row').hidden = settings.source === 'system';
  $('sensitivity-settings').hidden = settings.source === 'system';
  $('sensitivity').value = settings.sensitivity;
  $('isolate-voice').checked = settings.isolate_voice;
  showSensitivity();
  $('source-note').hidden = settings.source === 'microphone';
  setText($('source-note'), SOURCE_NOTES[settings.source] ?? '');
  showShortcuts();
  showTarget();
  showDictation();
  showGlossary();
  $('prompt').value = settings.prompt;
  $('history').value = settings.history;
  showHistory();
  $('backlog').value = settings.backlog;
  showBacklog();
  showUpdate();
  showScenes();
  showRecording();
  showStyle();
  showEngine();
  showFileOptions();
}

/** Redraws the texts that `setLanguage` cannot reach because they are not fixed. */
function showLanguage() {
  setLanguage(settings.language);
  showProvider();
  showScenes();
  showConflicts();
  showRecent();
  showFiles();
  resetRecordDelete();
  loadRecords();
  loadMicrophones();
  loadFonts();
}

function showUnlocked() {
  setText($('move'), unlocked ? '完成移動' : '移動字幕');
}

const tabs = [...document.querySelectorAll('[role="tab"]')];

function openTab(tab) {
  for (const other of tabs) {
    const selected = other === tab;
    other.setAttribute('aria-selected', selected);
    other.tabIndex = selected ? 0 : -1;
    $(other.getAttribute('aria-controls')).hidden = !selected;
  }
  document.querySelector('main').scrollTop = 0;
  stopRecording();
}

for (const [index, tab] of tabs.entries()) {
  tab.addEventListener('click', () => openTab(tab));
  tab.addEventListener('keydown', (event) => {
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (!step) return;
    event.preventDefault();
    const next = tabs.at((index + step) % tabs.length);
    openTab(next);
    next.focus();
  });
}

$('website').addEventListener('click', async () => {
  try {
    await invoke('open_website');
  } catch (error) {
    showHint(error, true);
  }
});

$('listen').addEventListener('click', async () => {
  await saveNow();
  invoke('set_listening', { on: !listening });
});

for (const group of document.querySelectorAll('.segments')) {
  group.addEventListener('change', async (event) => {
    settings[group.dataset.setting] = event.target.value;
    if (group.dataset.setting === 'language') showLanguage();
    if (group.dataset.setting === 'place') pulsePreview();
    // The app has to know the engine before it can tell whether its model is there.
    await saveNow();
    showAll();
  });
}

for (const button of document.querySelectorAll('[data-shortcut]')) {
  button.addEventListener('click', () => {
    // WebKit does not focus a button that is clicked.
    button.focus();
    startRecording(button.dataset.shortcut);
  });
  button.addEventListener('keydown', recordKeys);
  button.addEventListener('blur', stopRecording);
}
for (const button of document.querySelectorAll('[data-remove]')) {
  button.addEventListener('click', () => {
    settings.shortcuts[button.dataset.remove] = null;
    setText($('shortcut-error'), '');
    showShortcuts();
    save();
  });
}

$('locale').addEventListener('change', (event) => {
  settings.locale = event.target.value;
  save();
});
for (const [id, key] of [['save-audio', 'save_audio'], ['save-text', 'save_text']]) {
  $(id).addEventListener('change', (event) => {
    settings[key] = event.target.checked;
    save();
  });
}
$('choose-recordings').addEventListener('click', async () => {
  try {
    const selected = await invoke('choose_recordings_directory');
    if (selected) {
      settings.recordings_dir = selected;
      showRecording();
    }
  } catch (error) {
    showHint(error, true);
  }
});

$('open-recordings').addEventListener('click', async () => {
  try {
    await invoke('open_recordings');
  } catch (error) {
    showHint(error, true);
  }
});

$('microphone').addEventListener('change', (event) => {
  settings.microphone = event.target.value || null;
  // At once, so that nothing that waits to be saved has a newer one than the app.
  saveNow();
});

$('mlx-model').addEventListener('change', async (event) => {
  settings.mlx_model = event.target.value.trim();
  await saveNow();
  showEngine();
});
$('model-open').addEventListener('click', async () => {
  try {
    await saveNow();
    await invoke('open_model_folder');
  } catch (error) {
    setText($('engine-error'), error);
  }
});
$('target').addEventListener('change', (event) => {
  if (event.target.value === OTHER) {
    $('target-other-row').hidden = false;
    $('target-other').focus();
    return;
  }
  settings.target = event.target.value;
  showTarget();
  save();
});
$('target-other').addEventListener('change', (event) => {
  const language = event.target.value.trim();
  if (!language) return;
  settings.target = language;
  showTarget();
  save();
});
$('back').addEventListener('change', (event) => {
  settings.back = event.target.value;
  showTarget();
  save();
});

$('dictation-enabled').addEventListener('change', async (event) => {
  settings.dictation.enabled = event.target.checked;
  await saveNow();
  showDictation();
});
$('dictation-ai').addEventListener('change', async (event) => {
  settings.dictation.ai = event.target.checked;
  // Only then is it true that nothing is sent.
  await saveNow();
  showDictation();
});
$('show-status').addEventListener('change', (event) => {
  settings.dictation.show_status = event.target.checked;
  save();
});
$('keep-recent').addEventListener('change', (event) => {
  settings.dictation.keep_recent = event.target.checked;
  save();
});
$('recent-clear').addEventListener('click', () => invoke('clear_dictations'));
$('typing-open').addEventListener('click', () => invoke('open_typing_permission'));
// The user comes back from System Settings.
window.addEventListener('focus', () => {
  if (!settings) return;
  showTypingPermission();
  showLogin();
});
for (const id of ['update', 'update-open']) {
  $(id).addEventListener('click', async () => {
    try {
      await invoke('open_update');
    } catch (error) {
      showHint(error, true);
    }
  });
}
$('update-skip').addEventListener('click', () => invoke('skip_update'));
$('update-check').addEventListener('click', async ({ target }) => {
  setText($('update-error'), '');
  setText($('update-status'), '檢查中…');
  target.disabled = true;
  try {
    await invoke('check_updates');
  } catch (error) {
    setText($('update-error'), error);
  }
  target.disabled = false;
  showUpdate();
});
$('check-updates').addEventListener('change', (event) => {
  settings.check_updates = event.target.checked;
  save();
});
listen('update', ({ payload }) => {
  update = payload;
  showUpdate();
});
$('login').addEventListener('change', async (event) => {
  setText($('login-error'), '');
  try {
    await invoke('set_opens_at_login', { on: event.target.checked });
  } catch (error) {
    setText($('login-error'), error);
  }
  showLogin();
});

$('isolate-voice').addEventListener('change', (event) => {
  settings.isolate_voice = event.target.checked;
  save();
});
$('sensitivity').addEventListener('input', (event) => {
  settings.sensitivity = Number(event.target.value);
  showSensitivity();
  save();
});

$('term-add').addEventListener('click', addTerm);
$('glossary-import').addEventListener('click', async () => {
  try {
    await importGlossary();
  } catch (error) {
    showGlossaryNote(error, true);
  }
});
$('glossary-export').addEventListener('click', async () => {
  await saveNow();
  try {
    if (await invoke('export_glossary')) showGlossaryNote('已匯出詞典。');
  } catch (error) {
    showGlossaryNote(error, true);
  }
});
$('glossary-keep').addEventListener('click', () => endConflicts('已保留現有的譯法。'));
$('glossary-replace').addEventListener('click', () => {
  replaceConflicts();
  endConflicts('已改用匯入的譯法。');
});

$('scene').addEventListener('change', (event) => changeScenes(scenes(), event.target.value));
$('scene-add').addEventListener('click', () => {
  const id = crypto.randomUUID();
  changeScenes([...scenes(), { id, name: '', prompt: '' }], id);
  $('scene-name').focus();
});
$('scene-name').addEventListener('input', (event) => editScene('name', event.target.value));
$('scene-prompt').addEventListener('input', (event) => editScene('prompt', event.target.value));
const resetSceneRemove = confirmFirst($('scene-remove'), ['刪除這個情景', '確定刪除？'], () => {
  changeScenes(scenes().filter(({ id }) => id !== settings.scene), '');
  $('scene').focus();
});
$('scene-restore').addEventListener('click', () => {
  const list = scenes();
  const missing = SCENES.filter(({ id }) => !list.some((other) => other.id === id));
  changeScenes([...list, ...missing.map(({ id, name, prompt }) => ({ id, name: t(name), prompt: t(prompt) }))], settings.scene);
});

$('history').addEventListener('input', (event) => {
  settings.history = Number(event.target.value);
  showHistory();
  save();
});
$('backlog').addEventListener('input', (event) => {
  settings.backlog = Number(event.target.value);
  showBacklog();
  save();
});
$('prompt').addEventListener('input', (event) => {
  settings.prompt = event.target.value;
  save();
});

$('provider').addEventListener('change', async (event) => {
  settings.provider = event.target.value;
  await saveNow();
  loadProvider();
});
$('url').addEventListener('change', async (event) => {
  account().url = event.target.value.trim();
  await saveNow();
  // Each address has a key of its own.
  loadProvider();
});

async function saveKey() {
  const key = hasKey ? '' : $('key').value.trim();
  if (!hasKey && !key) return;
  // The app files the key under the address it knows.
  await saveNow();
  try {
    await invoke('save_key', { provider: settings.provider, key });
    await loadProvider();
  } catch (error) {
    $('model-note').classList.add('error');
    setText($('model-note'), error);
  }
}
$('key-save').addEventListener('click', saveKey);
$('key').addEventListener('keydown', (event) => {
  if (event.key === 'Enter') saveKey();
});
$('key').addEventListener('input', () => {
  // Typing over a saved key replaces it.
  if (hasKey && $('key').value) hasKey = false;
  setText($('key-save'), hasKey ? '移除' : '儲存');
});

$('model').addEventListener('change', (event) => {
  if (event.target.value === OTHER) {
    $('model-other-row').hidden = false;
    $('model-other').value = account().model;
    $('model-other').focus();
    return;
  }
  $('model-other-row').hidden = true;
  account().model = event.target.value;
  showModels();
  saveNow();
});
$('model-other').addEventListener('change', (event) => {
  account().model = event.target.value.trim();
  $('model-other-row').hidden = true;
  showModels();
  saveNow();
});
$('model-refresh').addEventListener('click', loadModels);

$('try').addEventListener('click', async () => {
  const trial = $('trial');
  await saveNow();
  $('try').disabled = true;
  trial.className = '';
  setText(trial, '翻譯中…');
  try {
    const { source, translation, seconds } = await invoke('try_translation');
    trial.className = 'done';
    setText(trial, `${source} → ${translation} (${seconds.toFixed(1)} s)`);
  } catch (error) {
    trial.className = 'error';
    setText(trial, error);
  }
  $('try').disabled = false;
});

for (const input of document.querySelectorAll('[data-style]')) {
  input.addEventListener('input', () => {
    const name = input.dataset.style;
    settings.style[name] = input.type === 'range' ? Number(input.value) : input.value;
    showStyle();
    pulsePreview();
    save();
  });
}

$('open-prompter').addEventListener('click', () => invoke('open_prompter').catch((error) => showHint(error, true)));
$('reset').addEventListener('click', () => invoke('reset_position'));
$('move').addEventListener('click', () => invoke('set_unlocked', { on: !unlocked }));

$('model-install').addEventListener('click', async () => {
  if (installing) {
    invoke('cancel_install');
    return;
  }
  await saveNow();
  installing = true;
  $('mlx-model').disabled = true;
  setText($('model-install'), '暫停下載');
  try {
    await invoke('install_model');
    showHint('Qwen3-ASR 已經可以使用。');
  } catch (error) {
    showHint(error, true);
  }
  installing = false;
  $('mlx-model').disabled = false;
  $('model-install').disabled = false;
  $('model-progress').value = 0;
  showEngine();
});

listen('model-progress', ({ payload }) => {
  if (payload.phase === 'downloading') {
    $('model-progress').value = payload.received / payload.total;
    return;
  }
  $('model-progress').removeAttribute('value');
  $('model-install').disabled = true;
  setText($('model-install'), payload.phase === 'verifying' ? '檢查檔案…' : '解壓中…');
});
listen('listening', ({ payload }) => {
  listening = payload;
  showListening();
  showHint(listening ? LISTENING_HINTS[settings.source] : '按「開始收音」，字幕會浮在螢幕上。');
});
listen('notice', ({ payload }) => {
  if (payload.kind !== 'info') showHint(payload.detail ?? payload.text, payload.kind === 'error');
});
listen('settings', ({ payload }) => {
  // The teleprompter can choose the microphone as well, also while something else is about to be saved.
  if (settings.microphone !== payload.microphone) {
    settings.microphone = payload.microphone;
    $('microphone').value = settings.microphone ?? '';
  }
  // The menu bar can change the display mode; everything else is edited here.
  if (settings.display === payload.display) return;
  settings.display = payload.display;
  showAll();
});
listen('recent', showRecent);
// The menu bar opens some panels directly.
listen('open-tab', ({ payload }) => openTab($(`tab-${payload}`)));
if (location.hash) openTab($(`tab-${location.hash.slice(1)}`));
listen('unlocked', ({ payload }) => {
  unlocked = payload;
  showUnlocked();
});

async function loadMicrophones() {
  const options = (await invoke('microphones')).map(({ id, name }) => new Option(name, id));
  fillSelect($('microphone'), [new Option(t('系統預設'), ''), ...options], settings.microphone ?? '');
}

function fontGroups(fonts) {
  return [
    ['支援廣東話字', fonts.filter((font) => font.cantonese)],
    ['其他字型（部分廣東話字會用另一款字型顯示）', fonts.filter((font) => !font.cantonese)],
  ].map(([label, list]) => {
    const group = document.createElement('optgroup');
    group.label = t(label);
    group.append(...list.map(({ family, name }) => new Option(name, family)));
    return group;
  });
}

async function loadFonts() {
  const fonts = await invoke('fonts');
  fillSelect($('font'), fontGroups(fonts), settings.style.font);
  fillSelect($('translation-font'), fontGroups(fonts), settings.style.translationFont);
}

// Not before the other scripts are there as well.
addEventListener('DOMContentLoaded', async () => {
  const state = await invoke('snapshot');
  settings = state.settings;
  update = state.update;
  setLanguage(settings.language);
  listening = state.listening;
  unlocked = state.unlocked;
  showLogin();
  $('version').textContent = state.version;
  showListening();
  showUnlocked();
  showAll();
  pauseShortcuts(false);
  showLevel();
  await Promise.all([showRecent(), loadFiles(), loadRecords(), loadMicrophones(), loadFonts(), loadProvider()]);
});
