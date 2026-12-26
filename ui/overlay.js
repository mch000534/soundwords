const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

/** How many sample captions show what a column looks like. */
const SAMPLES = 3;
const SAMPLE = '這裡是字幕樣式預覽。';
const SAMPLE_TRANSLATIONS = {
  written: '這裡是字幕樣式預覽。',
  mandarin: '这是字幕样式预览。',
  en: 'This is a preview of the caption style.',
  ja: 'これは字幕スタイルのプレビューです。',
  ko: '이것은 자막 스타일 미리보기입니다.',
};
/** How long a finished caption stays before a newer one may push it out. */
const LINGER = 1500;
/** Captions still waiting for a slow translation may exceed the limit by this many. */
const OVERFLOW = 2;
/** Seconds to keep captions up while a translation is still on its way. */
const PATIENCE = 30;

const stage = document.getElementById('captions');
const notice = document.getElementById('notice');
const mover = document.getElementById('mover');

const captions = new Map();
let settings;
let preview = false;
let unlocked = false;
let listening = false;
let trimTimer;
let clearTimer;
let noticeTimer;

/** Whether the captions are a column at a side of the screen, which keeps what was said before. */
const isColumn = () => settings.place === 'left' || settings.place === 'right';

function applyStyle() {
  const { style, display, place } = settings;
  const scale = isColumn() ? style.sideScale : 1;
  const alpha = Math.round(style.backgroundOpacity * 255).toString(16).padStart(2, '0');
  const root = document.documentElement.style;
  root.setProperty('--font', JSON.stringify(style.font));
  root.setProperty('--size', `${style.size * scale}px`);
  root.setProperty('--weight', style.weight);
  root.setProperty('--color', style.color);
  root.setProperty('--outline', `${style.outlineWidth * scale}px`);
  root.setProperty('--outline-color', style.outlineColor);
  root.setProperty('--translation-font', JSON.stringify(style.translationFont));
  root.setProperty('--translation-size', `${style.translationSize * scale}px`);
  root.setProperty('--translation-weight', style.translationWeight);
  root.setProperty('--translation-color', style.translationColor);
  root.setProperty('--translation-outline', `${style.translationOutlineWidth * scale}px`);
  root.setProperty('--translation-outline-color', style.translationOutlineColor);
  root.setProperty('--background', style.backgroundColor + alpha);
  stage.dataset.display = display;
  document.body.dataset.place = place;
}

function addCaption(id) {
  const element = document.createElement('div');
  const source = document.createElement('div');
  const translation = document.createElement('div');
  element.className = 'caption';
  source.className = 'source';
  translation.className = 'translation';
  element.append(source, translation);
  stage.append(element);
  const caption = { element, source, translation, settled: 0 };
  captions.set(id, caption);
  return caption;
}

function clearCaptions() {
  clearTimeout(trimTimer);
  clearTimeout(clearTimer);
  captions.clear();
  stage.replaceChildren();
  stage.classList.remove('leaving');
  showSample();
}

function showSample() {
  if (captions.size || !settings) return;
  stage.replaceChildren();
  if (!preview && !unlocked) return;
  for (let count = isColumn() ? SAMPLES : 1; count > 0; count--) {
    const { source, translation } = addCaption('sample');
    captions.delete('sample');
    source.textContent = SAMPLE;
    translation.textContent = settings.display === 'source' ? '' : (SAMPLE_TRANSLATIONS[settings.target] ?? SAMPLE);
    if (translation.textContent) source.parentElement.classList.add('has-translation');
  }
}

const isVisible = ({ element }) => element.offsetHeight > 0;

/** Drops the oldest captions of a column that is higher than the screen. */
function fit() {
  if (!isColumn()) return;
  for (const [id, caption] of [...captions].slice(0, -1)) {
    if (stage.parentElement.offsetHeight <= innerHeight) return;
    caption.element.remove();
    captions.delete(id);
  }
}

/** Drops the oldest captions beyond the limit once they have been readable for a moment. */
function trim() {
  if (!settings) return;
  clearTimeout(trimTimer);
  fit();
  const limit = isColumn() ? settings.style.sideCaptions : settings.style.captions;
  const shown = [...captions].filter(([, caption]) => isVisible(caption));
  for (const [index, [id, caption]] of shown.entries()) {
    const surplus = shown.length - index - limit;
    if (surplus <= 0) return;
    const age = performance.now() - caption.settled;
    if (surplus <= OVERFLOW && (!caption.settled || age < LINGER)) {
      if (caption.settled) trimTimer = setTimeout(trim, LINGER - age);
      return;
    }
    caption.element.remove();
    captions.delete(id);
  }
}

function touched() {
  if (!settings) return;
  stage.classList.remove('leaving');
  clearTimeout(clearTimer);
  const { clearAfter } = settings.style;
  // A column stays for as long as the conversation may go on.
  if (clearAfter > 0 && !(listening && isColumn())) {
    const waiting = [...captions.values()].some((caption) => !caption.settled);
    clearTimer = setTimeout(
      () => {
        stage.classList.add('leaving');
        clearTimer = setTimeout(clearCaptions, 400);
      },
      (waiting ? Math.max(clearAfter, PATIENCE) : clearAfter) * 1000,
    );
  }
  trim();
}

function onCaption({ id, text, finished, translating }) {
  if (!captions.size) stage.replaceChildren();
  const caption = captions.get(id) ?? addCaption(id);
  caption.source.textContent = text;
  if (finished && !translating) {
    caption.element.classList.add('untranslated');
    caption.settled = performance.now();
  }
  touched();
}

function onTranslation({ id, text, finished }) {
  const caption = captions.get(id);
  if (!caption) return;
  if (text) {
    caption.translation.textContent = text;
    caption.element.classList.add('has-translation');
  } else if (finished) {
    // It has failed, perhaps halfway. The original is all there is, and must not stay hidden.
    caption.translation.textContent = '';
    caption.element.classList.remove('has-translation');
    caption.element.classList.add('untranslated');
  }
  if (finished) caption.settled = performance.now();
  touched();
}

function onNotice({ kind, text }) {
  clearTimeout(noticeTimer);
  notice.dataset.kind = kind;
  notice.textContent = text;
  notice.hidden = false;
  if (kind !== 'busy') {
    noticeTimer = setTimeout(() => (notice.hidden = true), kind === 'error' ? 8000 : 2500);
  }
}

function setUnlocked(on) {
  unlocked = on;
  document.body.classList.toggle('moving', on);
  mover.hidden = !on;
  showSample();
}

document.getElementById('done').addEventListener('click', () => invoke('set_unlocked', { on: false }));
document.addEventListener('mousedown', (event) => {
  if (unlocked && event.button === 0 && !event.target.closest('button')) invoke('begin_overlay_drag');
});

listen('settings', ({ payload }) => {
  settings = payload;
  setLanguage(settings.language);
  applyStyle();
  showSample();
  if (captions.size) touched();
});
listen('caption', ({ payload }) => onCaption(payload));
listen('translation', ({ payload }) => onTranslation(payload));
listen('notice', ({ payload }) => onNotice(payload));
listen('listening', ({ payload }) => {
  listening = payload;
  if (payload) return clearCaptions();
  if (notice.dataset.kind === 'busy') notice.hidden = true;
  if (captions.size) touched();
});
listen('preview', ({ payload }) => {
  preview = payload;
  showSample();
});
listen('unlocked', ({ payload }) => setUnlocked(payload));

invoke('snapshot').then((state) => {
  settings = state.settings;
  setLanguage(settings.language);
  preview = state.preview;
  listening = state.listening;
  applyStyle();
  setUnlocked(state.unlocked);
});
