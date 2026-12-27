const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

/** How far the mouse has to move before it drags the guide rather than clicks a sentence, in pixels. */
const DRAG = 4;
/** How long after the last turn of the wheel the speaker is taken to have found their place, in ms. */
const SETTLED = 700;
/** How long the controls stay after the mouse has moved, in ms. */
const AWAKE = 2500;
/** About how quickly the text gets to a new place, in ms. */
const EASE = 260;
const FORMATS = { size: (v) => `${v} px`, margin: (v) => `${v}%` };

let options;
let sentences = [];
/** The element of each sentence. */
let elements = [];
/** What each says about how it was read, so that only changes are drawn. */
let drawn = [];
/** The element of what was added before each sentence, by its number. */
let additions = new Map();
let status = { phase: 'off', recording: false, film: 'off', view: null };
/** The next sentence to read. */
let current = 0;
/** Characters in the script, as `speed` counts them. */
let length = 0;

/** What is at the guide, in pixels from the first line, and where to go from there when following. */
let offset = 0;
let target = 0;
/** Whether the text scrolls at a fixed speed right now, and backwards. */
let rolling = false;
let reverse = false;
/** The user is looking for a place. */
let searching;
let counting;
let lastFrame;
let awakeTimer;
let optionTimer;
let scriptTimer;
/** What is being written to the script file; there may be more to come. */
let writing = Promise.resolve();

const following = () => options.follow;
const active = () => status.phase !== 'off';
const reading = () => rolling || status.phase === 'listening' || status.film === 'rolling';

function showMessage(text, isError = false) {
  setText($('message'), text);
  $('message').classList.toggle('error', isError);
  $('reveal').hidden = true;
}

/** Shows why something failed. Returns whether it worked. */
async function attempt(action) {
  try {
    await action();
    return true;
  } catch (error) {
    showMessage(error, true);
    return false;
  }
}

// The script

const lineHeight = () => options.size * 1.5;
/** Where an element's first line is, compared with that of the script. Not affected by mirroring. */
function line(element) {
  // The box of the words is lower than that of the line.
  const leading = (lineHeight() - element.getClientRects()[0].height) / 2;
  return element.offsetTop - leading - $('script').firstElementChild.offsetTop;
}
const end = () => Math.max(0, $('script').lastElementChild.offsetTop + $('script').lastElementChild.offsetHeight - $('script').firstElementChild.offsetTop);

function drawScript() {
  const paragraphs = [];
  elements = sentences.map(({ text, first }, index) => {
    if (first || !paragraphs.length) paragraphs.push(document.createElement('p'));
    const element = document.createElement('span');
    element.className = 'sentence';
    element.classList.toggle('spaced', /[\w.,!?;:'")]$/.test(text));
    element.dataset.index = index;
    element.textContent = text;
    paragraphs.at(-1).append(element);
    return element;
  });
  $('script').replaceChildren(...paragraphs);
  drawn = sentences.map(() => 'unread');
  additions = new Map();
  $('empty').hidden = sentences.length > 0;
  // As someone reads: a character of Chinese, or a word of English for about two.
  const words = sentences.map(({ text }) => text.match(/[\u3040-\u30ff\u3400-\u9fff\uac00-\ud7af]|[^\W_]+/g) ?? []);
  length = words.flat().reduce((sum, word) => sum + (/^\w{2,}$/.test(word) ? 2 : 1), 0);
}

/** Draws a sentence the way it was read. */
function drawSentence(index, mark, said) {
  const state = said === undefined ? mark : `current ${said}`;
  if (drawn[index] === state) return;
  drawn[index] = state;
  const element = elements[index];
  element.classList.remove('read', 'reworded', 'skipped', 'current');
  const { text } = sentences[index];
  if (said === undefined) {
    if (mark !== 'unread') element.classList.add(mark);
    element.textContent = text;
    return;
  }
  element.classList.add('current');
  const characters = [...text];
  const parts = [characters.slice(0, said), characters.slice(said)].map((part, last) => {
    const span = document.createElement('span');
    span.className = last ? 'rest' : 'said';
    span.textContent = part.join('');
    return span;
  });
  element.replaceChildren(...parts);
}

function drawAdditions(added) {
  const texts = new Map();
  for (const { at, text } of options.show_added ? added : []) {
    texts.set(at, texts.has(at) ? `${texts.get(at)}，${text}` : text);
  }
  for (const [at, element] of additions) {
    if (texts.has(at)) continue;
    element.remove();
    additions.delete(at);
  }
  for (const [at, text] of texts) {
    let element = additions.get(at);
    if (!element) {
      element = document.createElement('span');
      element.className = 'added';
      if (at > 0) elements[at - 1].after(element);
      else elements[0].before(element);
      additions.set(at, element);
    }
    if (element.textContent !== text) element.textContent = text;
  }
}

/** The element whose first line belongs at the guide. */
function anchor() {
  if (current >= elements.length) return undefined;
  const rest = elements[current].querySelector('.rest');
  return rest?.textContent ? rest : elements[current];
}

const place = () => {
  const element = anchor();
  return element ? line(element) : end();
};

function drawView() {
  const { view } = status;
  if (!elements.length) return;
  // Something added further up must not move the line that is being read.
  const before = elements[Math.min(current, elements.length - 1)];
  const was = line(before);
  if (view) {
    current = view.current;
    for (const [index, mark] of view.marks.entries()) {
      drawSentence(index, mark, index === current ? view.said : undefined);
    }
    drawAdditions(view.added);
  } else {
    for (const index of sentences.keys()) drawSentence(index, 'unread', following() && index === current ? 0 : undefined);
    drawAdditions([]);
  }
  offset += line(before) - was;
  if (!searching && following()) target = place();
}

// Scrolling

function render() {
  $('script').style.transform = `translateY(${-offset}px)`;
}

function frame(now) {
  requestAnimationFrame(frame);
  const elapsed = Math.min(100, now - (lastFrame ?? now));
  lastFrame = now;
  if (!elements.length) return;
  if (rolling && !searching) {
    const perSecond = ((options.speed / 60) * end()) / Math.max(1, length);
    offset += ((reverse ? -1 : 1) * perSecond * elapsed) / 1000;
    if (offset <= 0 && reverse) setRolling(false);
    if (offset >= end() && !reverse) {
      setRolling(false);
      // The last words may still have to be said.
      if (armed) showMessage('講稿已完，仍在錄影。按「結束」儲存影片。');
    }
    offset = Math.min(Math.max(offset, 0), end());
  } else if (following() && !searching && Math.abs(target - offset) > 0.1) {
    offset += (target - offset) * (1 - Math.exp(-elapsed / EASE));
  }
  render();
}

/** The sentence at the guide. */
function sentenceThere() {
  const limit = offset + lineHeight() / 2;
  const next = elements.findIndex((element) => line(element) > limit);
  return Math.max(0, (next < 0 ? elements.length : next) - 1);
}

/** Goes on from a sentence that the user has chosen. */
function moveTo(index) {
  current = Math.min(Math.max(index, 0), elements.length - 1);
  if (active()) invoke('seek_prompter', { sentence: current });
  // The app answers with the same.
  if (status.view) status.view = { ...status.view, current, said: 0 };
  drawView();
  target = place();
  if (!following()) offset = target;
}

$('stage').addEventListener(
  'wheel',
  (event) => {
    if (!elements.length) return;
    event.preventDefault();
    offset = Math.min(Math.max(offset + event.deltaY, 0), end());
    clearTimeout(searching);
    searching = setTimeout(() => {
      searching = undefined;
      if (!following()) return;
      // Still in the sentence being read.
      if (sentenceThere() === current) target = offset;
      else moveTo(sentenceThere());
    }, SETTLED);
  },
  { passive: false },
);
$('script').addEventListener('click', (event) => {
  const sentence = event.target.closest('.sentence');
  if (sentence && !dragging?.moved) moveTo(Number(sentence.dataset.index));
});

// The guide

/** The last time the mouse was pressed on the guide: where, and whether it has dragged it since. */
let dragging;

/** Puts the guide where the user wants it, but on the screen and clear of the controls. */
function placeGuide() {
  const room = Math.max(0, innerHeight - lineHeight());
  const bar = Math.min(room, innerHeight - $('bar').offsetTop);
  // The controls are not mirrored.
  const [least, most] = options.flip_vertical ? [bar, room] : [0, room - bar];
  const top = Math.min(Math.max((options.guide_at / 100) * innerHeight, least), most);
  document.documentElement.style.setProperty('--guide', `${top}px`);
  $('guide').setAttribute('aria-valuenow', Math.round((top / innerHeight) * 100));
  return top;
}

/** Moves the guide to a distance from the top, before any mirroring. */
function moveGuide(top) {
  options.guide_at = (top / innerHeight) * 100;
  // Not past the end, or it would have to be dragged back from there.
  options.guide_at = (placeGuide() / innerHeight) * 100;
}

function onGuide({ clientY }) {
  if (!options.guide || !elements.length) return false;
  const { top, bottom } = $('guide').getBoundingClientRect();
  return clientY >= top && clientY <= bottom;
}

$('stage').addEventListener('pointerdown', (event) => {
  dragging = event.button === 0 && onGuide(event) ? { from: event.clientY, top: placeGuide(), held: true } : undefined;
});
// Everywhere, as a quick move can leave the stage at once.
document.addEventListener('pointermove', (event) => {
  $('stage').classList.toggle('on-guide', dragging?.held || ($('stage').contains(event.target) && onGuide(event)));
  if (!dragging?.held) return;
  const by = event.clientY - dragging.from;
  if (!dragging.moved && Math.abs(by) < DRAG) return;
  if (!dragging.moved) $('stage').setPointerCapture(event.pointerId);
  dragging.moved = true;
  moveGuide(dragging.top + (options.flip_vertical ? -by : by));
});
for (const type of ['pointerup', 'pointercancel']) {
  document.addEventListener(type, () => {
    if (!dragging?.held) return;
    dragging.held = false;
    if (dragging.moved) saveOptions();
  });
}
$('guide').addEventListener('keydown', (event) => {
  const by = { ArrowUp: -1, ArrowDown: 1 }[event.key];
  if (!by || event.metaKey || event.ctrlKey || event.altKey) return;
  // Otherwise it would go to another sentence as well.
  event.stopPropagation();
  event.preventDefault();
  moveGuide(placeGuide() + ((options.flip_vertical ? -by : by) * innerHeight) / 100);
  saveOptions();
});

// Starting and stopping

function setRolling(on) {
  rolling = on;
  invoke('keep_awake', { on: on || active() || armed });
  showControls();
}

// Filming at a fixed speed. While it follows the speaker, the app does that by itself.

/** The camera is on for a film, from the first start until the user ends it. */
let armed = false;
/** The camera is being turned on for that; false once the user has changed their mind. */
let arming = false;

/** Turns the camera on. Returns whether to go on. */
async function arm() {
  arming = true;
  showMessage('正在開啟鏡頭…');
  showControls();
  await saveOptionsNow();
  armed = await attempt(() => invoke('ready_film'));
  const wanted = arming;
  arming = false;
  if (armed) showMessage('');
  if (armed && !wanted) endFilm();
  showControls();
  return armed && wanted;
}

async function endFilm() {
  if (!armed) return;
  armed = false;
  showMessage('正在儲存影片…');
  showControls();
  if (await attempt(() => invoke('stop_film'))) {
    showMessage('');
    await showSaved();
  }
  invoke('keep_awake', { on: rolling || active() });
  showCamera();
}

async function showSaved() {
  const { saved } = await invoke('prompter');
  if (!saved.length) return;
  showMessage(`${t('已儲存 ')}${saved.length > 1 ? `${saved.length}${t(' 個檔案')}` : saved[0]}`);
  $('reveal').hidden = false;
}

function stopCounting() {
  clearInterval(counting);
  counting = undefined;
  $('countdown').hidden = true;
}

/** Counts down, if the user wants that, and then does something. */
function countDown(action) {
  stopCounting();
  if (!options.countdown) return action();
  let left = 3;
  $('countdown').textContent = left;
  $('countdown').hidden = false;
  counting = setInterval(() => {
    left -= 1;
    $('countdown').textContent = left;
    if (left > 0) return;
    stopCounting();
    showControls();
    action();
  }, 1000);
  showControls();
}

function play() {
  if (!elements.length) return openEditor();
  if (counting) {
    stopCounting();
    return showControls();
  }
  if (!following()) {
    if (reading()) {
      turn += 1;
      setRolling(false);
      if (armed) attempt(() => invoke('film', { on: false }));
      return;
    }
    if (!reverse && offset >= end()) offset = 0;
    showMessage('');
    return scroll();
  }
  if (status.phase === 'listening') return invoke('pause_prompter', { on: true });
  if (status.phase === 'paused') return countDown(() => invoke('pause_prompter', { on: false }));
  if (!active()) begin();
}

/** Counts up when the user stops or pauses, so that what was still starting then does not go on. */
let turn = 0;

async function scroll() {
  if (options.film && !armed && !(await arm())) return;
  countDown(async () => {
    const mine = turn;
    if (armed && !(await attempt(() => invoke('film', { on: true })))) return;
    if (mine === turn) setRolling(true);
  });
}

async function begin() {
  showMessage('');
  await saved();
  if (current >= elements.length) current = 0;
  if (await attempt(() => invoke('start_prompter', { from: current }))) invoke('keep_awake', { on: true });
}

function stop() {
  stopCounting();
  turn += 1;
  setRolling(false);
  arming = false;
  endFilm();
  if (active()) invoke('stop_prompter');
}

function restart() {
  current = 0;
  target = 0;
  reverse = false;
  // A new start is the only thing that clears what the app knows about how the script was read.
  if (active()) {
    showMessage('');
    invoke('stop_prompter');
  }
  stopCounting();
  turn += 1;
  setRolling(false);
  arming = false;
  endFilm();
  forget = true;
  if (!active()) clearMarks();
}

/** Whether to clear the marks once the app has stopped listening. */
let forget = false;
function clearMarks() {
  forget = false;
  status.view = null;
  current = 0;
  drawView();
  target = 0;
}

async function onStatus(next) {
  const before = status;
  status = next;
  if (next.phase === 'off' && before.phase !== 'off') {
    stopCounting();
    invoke('keep_awake', { on: rolling });
    if (forget) clearMarks();
    showSaved();
    showCamera();
  }
  // It has failed, which the app has said.
  if (armed && next.film === 'off') armed = false;
  if (next.phase === 'paused' && ['loading', 'installing'].includes(before.phase)) {
    countDown(() => invoke('pause_prompter', { on: false }));
  }
  if (next.phase !== before.phase) {
    if (next.phase === 'loading') showMessage('正在載入語音模型…');
    else if (next.phase === 'installing') showMessage('正在下載 Apple 的語音模型…');
    else if (active()) showMessage('');
  }
  if (next.phase !== before.phase || next.film !== before.film) showControls();
  drawView();
}

/** How long the recording is, in ms, up to when it went on; and that moment, while it goes on. */
let taped = 0;
let tapedFrom;

/** Says whether anything is being recorded, which has to be clear at any moment. */
function showRecording() {
  const films = armed || arming || (active() && status.film !== 'off');
  const records = active() && status.recording;
  const taping = status.film === 'rolling' || (records && status.phase === 'listening');
  if (taping && tapedFrom === undefined) tapedFrom = performance.now();
  if (!taping && tapedFrom !== undefined) {
    taped += performance.now() - tapedFrom;
    tapedFrom = undefined;
  }
  if (!films && !records) taped = 0;
  $('recording').hidden = !films && !records;
  $('recording').classList.toggle('waiting', !taping);
  $('recording').classList.toggle('ready', !taping && !taped);
  document.body.classList.toggle('taping', taping);
  const [now, paused, ready] =
    films && records
      ? ['錄影和錄音中', '已暫停錄影和錄音', '準備錄影和錄音']
      : films
        ? ['錄影中', '已暫停錄影', '準備錄影']
        : ['錄音中', '已暫停錄音', '準備錄音'];
  setText($('recording-kind'), taping ? now : taped ? paused : ready);
  showTime();
}

function showTime() {
  const seconds = Math.floor((taped + (tapedFrom === undefined ? 0 : performance.now() - tapedFrom)) / 1000);
  const two = (number) => String(number).padStart(2, '0');
  const hours = Math.floor(seconds / 3600);
  $('recording-time').textContent = `${hours ? `${hours}:` : ''}${two(Math.floor(seconds / 60) % 60)}:${two(seconds % 60)}`;
}
setInterval(() => {
  if (tapedFrom !== undefined) showTime();
}, 250);

function showControls() {
  document.body.classList.toggle('reading', reading() && $('panel').hidden);
  showRecording();
  const busy = arming || status.phase === 'loading' || status.phase === 'installing';
  setText($('play'), counting ? '取消倒數' : reading() ? '暫停' : status.phase === 'paused' || (armed && taped) ? '繼續' : '開始');
  $('play').disabled = busy;
  $('stop').hidden = !active() && !armed && !arming;
  $('speed-controls').hidden = following();
  $('reverse').setAttribute('aria-pressed', reverse);
  $('speed').value = options.speed;
  $('speed-value').textContent = `${options.speed}${t(' 字／分鐘')}`;
  for (const input of document.getElementsByName('follow')) {
    input.checked = (input.value === 'voice') === following();
    input.disabled = active() || rolling || armed || arming;
  }
  // They only count from the next start.
  for (const name of ['record', 'subtitles', 'locale', 'other']) {
    document.querySelector(`[data-option="${name}"]`).disabled = active();
  }
  for (const name of ['film', 'camera']) {
    document.querySelector(`[data-option="${name}"]`).disabled = active() || armed || arming;
  }
  $('translate').disabled = active() || translating;
  $('microphone').disabled = active() || armed || arming;
}

function wake() {
  document.body.classList.add('awake');
  clearTimeout(awakeTimer);
  awakeTimer = setTimeout(() => document.body.classList.remove('awake'), AWAKE);
}
document.addEventListener('pointermove', wake);

$('play').addEventListener('click', play);
$('stop').addEventListener('click', stop);
$('restart').addEventListener('click', restart);
$('reveal').addEventListener('click', () => attempt(() => invoke('show_prompter_files')));

// Options

function setSpeed(speed) {
  options.speed = Math.min(Math.max(speed, 40), 600);
  showControls();
  saveOptions();
}

function setReverse(on) {
  reverse = on;
  showControls();
}

function showOptions() {
  const root = document.documentElement.style;
  root.setProperty('--size', `${options.size}px`);
  root.setProperty('--margin', `${options.margin}%`);
  document.body.dataset.colors = options.colors;
  $('script').classList.toggle('centered', options.centered);
  $('guide').hidden = !options.guide;
  placeGuide();
  $('mirror').classList.toggle('vertical', options.flip_vertical);
  $('mirror').classList.toggle('horizontal', options.flip_horizontal);
  for (const input of document.querySelectorAll('[data-option]')) {
    const value = options[input.dataset.option];
    if (input.type === 'checkbox') input.checked = value;
    else input.value = value;
    const format = FORMATS[input.dataset.option];
    if (format) input.nextElementSibling.textContent = format(value);
  }
  $('subtitles-row').hidden = !options.record && !options.film;
  $('camera-row').hidden = !options.film;
  $('preview-row').hidden = !options.film;
  showControls();
}

function saveOptions() {
  optionTimer ??= setTimeout(saveOptionsNow, 80);
}

async function saveOptionsNow() {
  clearTimeout(optionTimer);
  optionTimer = undefined;
  await attempt(() => invoke('save_prompter', { options }));
}

/** Writes what has been changed, for something that needs it. */
async function saved() {
  if (optionTimer) await saveOptionsNow();
  await saveScriptNow();
}

/** Changes the layout, and keeps the same words at the guide. */
function relayout(change) {
  if (!elements.length) return change();
  const element = following() ? anchor() : elements[sentenceThere()];
  const height = lineHeight();
  const within = element ? (offset - line(element)) / height : 0;
  change();
  offset = element ? line(element) + within * lineHeight() : end();
  target = following() ? place() : offset;
}

for (const input of document.querySelectorAll('[data-option]')) {
  input.addEventListener(input.type === 'range' ? 'input' : 'change', async () => {
    const name = input.dataset.option;
    options[name] = input.type === 'checkbox' ? input.checked : input.type === 'range' ? Number(input.value) : input.value;
    relayout(showOptions);
    if (name === 'show_added') drawView();
    saveOptions();
    if (name === 'film' && options.film) listCameras();
    if (['film', 'camera', 'preview'].includes(name)) showCamera();
    if (name === 'other') {
      await saveOptionsNow();
      showTranslation();
    }
  });
}
for (const input of document.getElementsByName('follow')) {
  input.addEventListener('change', () => {
    if (!following()) current = sentenceThere();
    options.follow = input.value === 'voice';
    if (following()) current = elements.length ? sentenceThere() : 0;
    if (status.view) status.view = { ...status.view, current, said: 0 };
    drawView();
    showOptions();
    saveOptions();
  });
}
$('speed').addEventListener('input', () => setSpeed(Number($('speed').value)));
$('reverse').addEventListener('click', () => setReverse(!reverse));

function setPanel(open) {
  $('panel').hidden = !open;
  $('options').setAttribute('aria-expanded', open);
  if (open) {
    showTranslation();
    listMicrophones();
    if (options.film) listCameras();
    showLevel();
  }
  invoke('meter_microphone', { on: open });
  showCamera();
  showControls();
}
$('options').addEventListener('click', () => setPanel($('panel').hidden));

/** The microphone chosen in the settings; empty for the system's. */
let microphone = '';
/** Whether something keeps the level meter up to date. */
let showingLevel = false;

async function listMicrophones() {
  const select = $('microphone');
  const found = await invoke('microphones');
  select.replaceChildren(new Option(t('系統預設'), ''), ...found.map(({ id, name }) => new Option(name, id)));
  select.value = microphone;
}

async function showLevel() {
  if (showingLevel) return;
  showingLevel = true;
  while (!$('panel').hidden) {
    const { level } = await invoke('microphone_level');
    $('level').firstElementChild.style.transform = `scaleX(${level})`;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  showingLevel = false;
}

$('microphone').addEventListener('change', async (event) => {
  await attempt(() => invoke('set_microphone', { id: event.target.value }));
  // A camera that is on hears with the microphone it was opened with.
  showCamera();
});

/** The last change to the camera, as they have to be made one after another. */
let changingCamera = Promise.resolve();
let shownCamera = false;

/** Shows what the camera sees while the user sets it up. */
function showCamera() {
  changingCamera = changingCamera.then(async () => {
    const on = options.film && !$('panel').hidden;
    if (!on && !shownCamera) return;
    shownCamera = on;
    await saveOptionsNow();
    await attempt(() => invoke('preview_camera', { on }));
  });
}

async function listCameras() {
  const select = document.querySelector('[data-option="camera"]');
  const cameras = await invoke('cameras');
  const choices = [['', '預設鏡頭'], ...cameras.map(({ id, name }) => [id, name])];
  if (!choices.some(([id]) => id === options.camera)) choices.push([options.camera, '找不到之前所選的鏡頭']);
  select.replaceChildren(
    ...choices.map(([id, name]) => {
      const choice = document.createElement('option');
      choice.value = id;
      setText(choice, name);
      return choice;
    }),
  );
  select.value = options.camera;
}

let fullScreen = false;
async function setFullScreen(on) {
  if (!(await attempt(() => invoke('set_full_screen', { on })))) return;
  fullScreen = on;
  setText($('full-screen'), on ? '離開全螢幕' : '全螢幕');
}
$('full-screen').addEventListener('click', () => setFullScreen(!fullScreen));

// The other language

let translating = false;

async function showTranslation() {
  const { untranslated, hears_others } = await invoke('prompter');
  $('locale-row').hidden = hears_others;
  $('engine-note').hidden = hears_others || !options.other;
  $('translate-row').hidden = !options.other;
  if (translating) return;
  $('translate').hidden = untranslated === 0;
  setText($('translate-status'), untranslated ? '講稿有句子未翻譯' : '講稿已翻譯');
}

$('translate').addEventListener('click', async () => {
  translating = true;
  showControls();
  setText($('translate-status'), '翻譯中…');
  await saved();
  await attempt(() => invoke('translate_script'));
  translating = false;
  showControls();
  showTranslation();
});
listen('prompter-translation', ({ payload }) => {
  if (translating) $('translate-status').textContent = `${t('翻譯中…')} ${Math.round(payload * 100)}%`;
});

// The editor

function showCount() {
  const count = [...$('text').value].filter((character) => /\S/.test(character)).length;
  $('count').textContent = `${count}${t(' 字')}`;
}

function openEditor() {
  stop();
  setPanel(false);
  $('editor').hidden = false;
  showClear();
  showCount();
  $('text').focus();
}

/** Writes the script if it has been changed, after anything that is still being written. */
function saveScriptNow() {
  if (!scriptTimer) return writing;
  clearTimeout(scriptTimer);
  scriptTimer = undefined;
  const text = $('text').value;
  writing = writing.then(() => attempt(() => invoke('save_script', { text })));
  return writing;
}

function onScript() {
  showCount();
  clearTimeout(scriptTimer);
  scriptTimer = setTimeout(saveScriptNow, 400);
}

let edited = false;
function changeScript() {
  edited = true;
  onScript();
}

async function closeEditor() {
  await saveScriptNow();
  $('editor').hidden = true;
  if (!edited) return;
  edited = false;
  const state = await invoke('prompter');
  sentences = state.sentences;
  status.view = null;
  current = 0;
  offset = 0;
  target = 0;
  drawScript();
  drawView();
}

/** Clearing asks first, and is only done by a second click. */
let asking = false;
function showClear() {
  $('clear').classList.toggle('asking', asking);
  setText($('clear'), asking ? '確定清除？' : '清除');
}
$('clear').addEventListener('click', () => {
  if (!asking && $('text').value.trim()) {
    asking = true;
    return showClear();
  }
  asking = false;
  showClear();
  $('text').value = '';
  changeScript();
  $('text').focus();
});
document.addEventListener(
  'pointerdown',
  (event) => {
    if (!asking || event.target === $('clear')) return;
    asking = false;
    showClear();
  },
  true,
);

$('text').addEventListener('input', changeScript);
$('edit').addEventListener('click', openEditor);
$('empty-edit').addEventListener('click', openEditor);
$('done').addEventListener('click', closeEditor);
$('import').addEventListener('click', () =>
  attempt(async () => {
    const text = await invoke('import_script');
    if (text === null) return;
    // In place of the text, but so that ⌘Z brings that back.
    $('text').focus();
    $('text').select();
    document.execCommand('insertText', false, text);
  }),
);

// Keys, which are also what remote controls for presentations send

document.addEventListener('keydown', (event) => {
  if (event.metaKey || event.ctrlKey || event.altKey) return;
  if (!$('editor').hidden) {
    if (event.key === 'Escape' && !event.isComposing) closeEditor();
    return;
  }
  // Those of the control that has the focus come first.
  if (event.target.closest('input, select, #panel') || (event.key === ' ' && event.target.closest('button'))) {
    if (event.key === 'Escape') setPanel(false);
    return;
  }
  const actions = following()
    ? {
        ArrowUp: () => moveTo(current - 1),
        ArrowLeft: () => moveTo(current - 1),
        ArrowDown: () => moveTo(current + 1),
        ArrowRight: () => moveTo(current + 1),
      }
    : {
        ArrowUp: () => setSpeed(options.speed + 10),
        ArrowDown: () => setSpeed(options.speed - 10),
        ArrowLeft: () => setReverse(true),
        ArrowRight: () => setReverse(false),
      };
  Object.assign(actions, {
    ' ': play,
    PageUp: () => moveTo((following() ? current : sentenceThere()) - 1),
    PageDown: () => moveTo((following() ? current : sentenceThere()) + 1),
    Home: restart,
    f: () => setFullScreen(!fullScreen),
    Escape: () => {
      if (!$('panel').hidden) setPanel(false);
      else if (fullScreen) setFullScreen(false);
      else stop();
    },
  });
  // Caps Lock turns f into F.
  const action = actions[event.key.length === 1 ? event.key.toLowerCase() : event.key];
  if (!action || !elements.length) return;
  event.preventDefault();
  action();
});

addEventListener('resize', () => relayout(placeGuide));

listen('prompter', ({ payload }) => onStatus(payload));
listen('notice', ({ payload }) => {
  // Only the summary, as an audience may see this window. The settings have the rest.
  if (payload.kind === 'error') showMessage(payload.text, true);
});
listen('settings', ({ payload }) => {
  microphone = payload.microphone ?? '';
  $('microphone').value = microphone;
  setLanguage(payload.language);
  showControls();
  if (!$('panel').hidden) showTranslation();
});

invoke('prompter').then((state) => {
  options = state.settings.prompter;
  microphone = state.settings.microphone ?? '';
  sentences = state.sentences;
  status = state.status;
  setLanguage(state.settings.language);
  $('text').value = state.script;
  drawScript();
  showOptions();
  showClear();
  drawView();
  offset = target;
  wake();
  requestAnimationFrame(frame);
});
