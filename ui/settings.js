const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

const OTHER = 'other';
const SELF_HOSTED = {
  ollama: 'http://localhost:11434/v1',
  custom: '例如 http://192.168.1.20:8000/v1',
};
const ENGINE_NOTES = {
  apple: '逐字即時顯示，不用下載，聲音不會離開這部 Mac。',
  qwen: '開源模型，聲音不會離開這部 Mac。用處理器運算，字幕會遲一兩秒，也比較耗電。',
  mlx: '用你選的 Qwen3-ASR 模型，聲音不會離開這部 Mac。用圖像處理器運算，說話時字幕會不斷更新；預設模型約需 3.5 GB 記憶體。',
};
const SOURCE_NOTES = {
  system: '收錄這部 Mac 上所有 App 播放的聲音，例如影片和視像會議。第一次使用時，macOS 會要求允許錄製系統聲音。',
  both: '電腦播放的聲音和咪高峰會混合成同一組字幕。請戴耳機，否則咪高峰會再收到喇叭的聲音。第一次使用時，macOS 會要求允許錄製系統聲音。',
};
const MODE_NOTES = {
  original: '直接輸入辨識到的文字，完全在這部 Mac 處理。',
  correct: '改正聽錯的字、加標點、刪去口頭語和重複，不改變意思。',
  written: '把廣東話口語改成書面中文。',
  translate: '輸入譯文。',
  custom: '按你在下面寫的指示改寫整段文字，所以結束後才輸入。未寫指示時輸入原文。',
};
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
let saveTimer;
let previewTimer;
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
  $('mlx-model').value = settings.mlx_model;
  setText($('engine-error'), '');
  if (!installing) setText($('model-install'), custom ? '下載模型' : '下載模型（約 880 MB）');
  try {
    const installed = await invoke('model_installed');
    $('model-download').hidden = installed && !installing;
    $('mlx-remove-row').hidden = !custom || !installed || installing;
  } catch (error) {
    // The link is not a model.
    $('model-download').hidden = !installing;
    $('mlx-remove-row').hidden = true;
    setText($('engine-error'), error);
  }
}

/** Fills in a language list, or the text field next to it for any other language. */
function showLanguageChoice(id, value) {
  const preset = [...$(id).options].some((option) => option.value === value);
  $(id).value = preset ? value : OTHER;
  $(`${id}-other-row`).hidden = preset;
  if (!preset) $(`${id}-other`).value = value;
}

function showTarget() {
  showLanguageChoice('target', settings.target);
}

async function showDictation() {
  const { dictation } = settings;
  $('dictation-enabled').checked = dictation.enabled;
  $('dictation-settings').hidden = !dictation.enabled;
  $('dictation-mode').value = dictation.mode;
  setText($('dictation-mode-note'), MODE_NOTES[dictation.mode]);
  showLanguageChoice('dictation-target', dictation.target);
  $('dictation-prompt').value = dictation.prompt;
  $('keep-recent').checked = dictation.keep_recent;
  showTypingPermission();
}

async function showTypingPermission() {
  $('typing-permission').hidden = !settings.dictation.enabled || (await invoke('typing_allowed'));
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

/** Says where captions go when they are translated, and warns if they travel unencrypted. */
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
      : `${t('翻譯時，每句字幕的文字、之前最多三句、翻譯詞典和系統提示詞會經網絡傳送到：')}${receiver}${t('。錄音不會傳送。')}`,
  );
  setText(
    $('dictation-sharing'),
    `${t('除了「原文」，其他模式會把你說的文字和翻譯詞典傳送到：')}${local ? t('這部 Mac 上的伺服器') : receiver}${t('。供應商在「翻譯」分頁更改。錄音不會傳送。')}`,
  );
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
  models = [];
  hasKey = false;
  setText($('model-note'), '');
  showProvider();
  const found = await invoke('has_key', { provider });
  if (provider !== settings.provider) return;
  hasKey = found;
  showProvider();
  if (hasKey || (provider in SELF_HOSTED && (provider === 'ollama' || account().url))) await loadModels();
}

async function loadModels() {
  const { provider } = settings;
  const note = $('model-note');
  note.classList.remove('error');
  setText(note, '正在載入 model 清單…');
  try {
    const found = await invoke('list_models');
    if (provider !== settings.provider) return;
    models = found;
    setText(note, models.length ? '' : '這個供應商沒有可用的 model。');
  } catch (error) {
    if (provider !== settings.provider) return;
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

/** Shows the error next to the shortcut it is about. */
function showShortcutError(text, name = 'listen') {
  for (const note of document.querySelectorAll('.shortcut-error')) setText(note, '');
  setText(document.querySelector(`[data-shortcut="${name}"]`).closest('section').querySelector('.shortcut-error'), text);
}

/** The app's own shortcuts are off while recording, or their keys would never arrive here. */
async function pauseShortcuts(on) {
  try {
    await invoke('pause_shortcuts', { on });
  } catch (error) {
    showShortcutError(error);
  }
}

function startRecording(name) {
  recording = name;
  showShortcutError('');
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
    showShortcutError('請用最少兩個修飾鍵（⌃ ⌥ ⇧ ⌘）加一個字母、數字或方向鍵，或單獨用 F1 至 F20。', recording);
    return;
  }
  const keys = [...held, event.code].join('+');
  if (Object.entries(settings.shortcuts).some(([name, other]) => name !== recording && other === keys)) {
    showShortcutError('這個組合已用於另一個快捷鍵。', recording);
    return;
  }
  settings.shortcuts[recording] = keys;
  showShortcutError('');
  stopRecording();
}

function showAll() {
  for (const group of document.querySelectorAll('.segments')) {
    const value = settings[group.dataset.setting];
    group.querySelector(`[value="${value}"]`).checked = true;
  }
  $('translation-settings').hidden = settings.display === 'source';
  $('microphone').value = settings.microphone ?? '';
  $('microphone-row').hidden = settings.source === 'system';
  $('source-note').hidden = settings.source === 'microphone';
  setText($('source-note'), SOURCE_NOTES[settings.source] ?? '');
  showShortcuts();
  showTarget();
  showDictation();
  showGlossary();
  $('prompt').value = settings.prompt;
  showRecording();
  showStyle();
  showEngine();
}

/** Redraws the texts that `setLanguage` cannot reach because they are not fixed. */
function showLanguage() {
  setLanguage(settings.language);
  showProvider();
  showRecent();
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
    showShortcutError('');
    showShortcuts();
    save();
  });
}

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
  save();
});

$('mlx-model').addEventListener('change', async (event) => {
  settings.mlx_model = event.target.value.trim();
  await saveNow();
  showEngine();
});
$('mlx-remove').addEventListener('click', async () => {
  try {
    await invoke('remove_model');
    showEngine();
  } catch (error) {
    setText($('engine-error'), error);
  }
});

for (const [id, choose] of [
  ['target', (language) => (settings.target = language)],
  ['dictation-target', (language) => (settings.dictation.target = language)],
]) {
  $(id).addEventListener('change', (event) => {
    if (event.target.value === OTHER) {
      $(`${id}-other-row`).hidden = false;
      $(`${id}-other`).focus();
      return;
    }
    choose(event.target.value);
    showLanguageChoice(id, event.target.value);
    save();
  });
  $(`${id}-other`).addEventListener('change', (event) => {
    const language = event.target.value.trim();
    if (!language) return;
    choose(language);
    save();
  });
}

$('dictation-enabled').addEventListener('change', async (event) => {
  settings.dictation.enabled = event.target.checked;
  await saveNow();
  showDictation();
});
$('dictation-mode').addEventListener('change', (event) => {
  settings.dictation.mode = event.target.value;
  setText($('dictation-mode-note'), MODE_NOTES[event.target.value]);
  save();
});
$('dictation-prompt').addEventListener('input', (event) => {
  settings.dictation.prompt = event.target.value;
  save();
});
$('keep-recent').addEventListener('change', (event) => {
  settings.dictation.keep_recent = event.target.checked;
  save();
});
$('recent-clear').addEventListener('click', () => invoke('clear_dictations'));
$('typing-open').addEventListener('click', () => invoke('open_typing_permission'));
// The user comes back from System Settings.
window.addEventListener('focus', () => settings && showTypingPermission());

$('term-add').addEventListener('click', addTerm);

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
  showSharing();
  await saveNow();
  loadModels();
});

async function saveKey() {
  const key = hasKey ? '' : $('key').value.trim();
  if (!hasKey && !key) return;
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
  save();
});
$('model-other').addEventListener('change', (event) => {
  account().model = event.target.value.trim();
  $('model-other-row').hidden = true;
  showModels();
  save();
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
  showHint(listening ? LISTENING_HINTS[settings.source] : '按「開始收音」，字幕會出現在螢幕頂部。');
});
listen('notice', ({ payload }) => {
  if (payload.kind !== 'info') showHint(payload.detail ?? payload.text, payload.kind === 'error');
});
listen('settings', ({ payload }) => {
  // The menu bar can change the display mode; everything else is edited here.
  if (settings.display === payload.display) return;
  settings.display = payload.display;
  showAll();
});
listen('recent', showRecent);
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

invoke('snapshot').then(async (state) => {
  settings = state.settings;
  setLanguage(settings.language);
  listening = state.listening;
  unlocked = state.unlocked;
  $('version').textContent = state.version;
  $('website').textContent = state.website.replace('https://', '');
  showListening();
  showUnlocked();
  showAll();
  pauseShortcuts(false);
  await Promise.all([showRecent(), loadMicrophones(), loadFonts(), loadProvider()]);
});
