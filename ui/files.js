/** Transcribing files. Loaded after settings.js, and uses what is defined there. */

const STAGES = {
  added: '未開始',
  queued: '輪候中',
  loading: '準備中…',
  installing: '正在下載 Apple 的語音模型…',
  working: '轉錄中',
  paused: '暫停：正在收音',
  translating: '翻譯中',
  summarizing: '總結中',
  done: '完成',
  failed: '無法轉錄',
};
const RESTING = ['added', 'done', 'failed'];

let files = [];
/** The file whose result is showing. */
let opened;
/** What the result showed when it was last drawn, to tell when there is more. */
let drawn = '';
/** Whether the list has changed since it was drawn. */
let outdated = false;

function button(text, action) {
  const element = document.createElement('button');
  element.textContent = t(text);
  element.addEventListener('click', action);
  return element;
}

function showFileMessage(text, isError = false) {
  setText($('file-message'), text);
  $('file-message').hidden = !text;
  $('file-message').classList.toggle('error', isError);
}

/** Whether the user wants something of a finished file that it does not have yet. */
function lacks(file) {
  const { translated, summary } = settings.files;
  return file.stage === 'done' && ((translated !== 'none' && !file.translated) || (summary && !file.summarized));
}

function fileRow(file) {
  const row = document.createElement('div');
  row.className = 'file';
  row.classList.toggle('opened', file.id === opened);
  const text = document.createElement('div');
  const name = document.createElement('strong');
  name.textContent = file.name;
  name.title = file.name;
  const state = document.createElement('small');
  const percent = ['working', 'translating', 'summarizing'].includes(file.stage) ? ` ${Math.floor(file.progress * 100)}%` : '';
  state.textContent = file.saved ? t('已儲存') : t(STAGES[file.stage]) + percent;
  text.append(name, state);
  if (file.problem) {
    const problem = document.createElement('small');
    problem.className = 'error';
    problem.textContent = file.problem;
    text.append(problem);
  }
  const actions = document.createElement('div');
  actions.className = 'group';
  const start = async () => {
    await saveNow();
    invoke('start_files', { id: file.id });
  };
  if (file.stage === 'failed') actions.append(button('重試', start));
  if (lacks(file)) actions.append(button(file.problem ? '重試' : '加上翻譯／總結', start));
  if (file.stage === 'done' && file.id !== opened) actions.append(button('查看', () => openFile(file.id)));
  if (RESTING.includes(file.stage)) {
    const remove = document.createElement('button');
    // What has not been saved cannot be brought back.
    const unsaved = () => file.stage === 'done' && !file.saved;
    confirmFirst(remove, ['移除', '未儲存，確定移除？'], () => invoke('remove_file', { id: file.id }), unsaved);
    actions.append(remove);
  } else {
    actions.append(button('取消', () => invoke('cancel_file', { id: file.id })));
  }
  // Tells the buttons of one file from those of another.
  name.id = `file-${file.id}`;
  for (const action of actions.children) action.setAttribute('aria-describedby', name.id);
  row.append(text, actions);
  if (file.stage !== 'queued' && !RESTING.includes(file.stage)) {
    const progress = document.createElement('progress');
    if (percent) progress.value = file.progress;
    progress.setAttribute('aria-label', file.name);
    row.append(progress);
  }
  return row;
}

function showFiles() {
  $('file-empty').hidden = files.length > 0;
  // Redrawing would take back a question that the user is about to answer.
  outdated = $('file-list').querySelector('.asking') !== null;
  if (!outdated) $('file-list').replaceChildren(...files.map(fileRow));
  $('file-start').disabled = !files.some((file) => file.stage === 'added');
  $('file-save').disabled = !files.some((file) => file.stage === 'done' && !file.saved);
  const file = files.find((file) => file.id === opened);
  if (!file) {
    opened = undefined;
    $('file-result').hidden = true;
  }
}

/** `command` saves what the user changes. */
function lineCell(command, id, index, original, text) {
  const cell = document.createElement('textarea');
  cell.rows = 1;
  cell.value = text;
  cell.spellcheck = false;
  cell.setAttribute('aria-label', t(original ? '原文' : '譯文'));
  cell.addEventListener('change', () => invoke(command, { id, index, original, text: cell.value }));
  return cell;
}

const clock = (seconds) =>
  [seconds / 3600, (seconds / 60) % 60, seconds % 60].map((part) => String(Math.floor(part)).padStart(2, '0')).join(':');

function lineRow(command, id, index, line, translated) {
  const row = document.createElement('div');
  row.className = 'line';
  const time = document.createElement('time');
  time.textContent = clock(line.start);
  const cells = document.createElement('div');
  cells.append(lineCell(command, id, index, true, line.text));
  if (translated) cells.append(lineCell(command, id, index, false, line.translation));
  row.append(time, cells);
  return row;
}

async function openFile(id) {
  const outcome = await invoke('file_outcome', { id });
  const file = files.find((file) => file.id === id);
  if (!outcome || !file) return;
  opened = id;
  drawn = `${id} ${file.translated} ${file.summarized}`;
  $('file-name').textContent = file.name;
  $('file-summary-row').hidden = !outcome.summary;
  $('file-summary').value = outcome.summary;
  const translated = outcome.lines.some((line) => line.translation);
  $('file-lines').replaceChildren(
    ...outcome.lines.map((line, index) => lineRow('edit_file', id, index, line, translated)),
  );
  $('file-result').hidden = false;
  showFiles();
}

function updateFiles(list) {
  const before = new Map(files.map((file) => [file.id, file.stage]));
  files = list;
  showFiles();
  const file =
    files.find((file) => file.id === opened) ??
    // The first result opens by itself.
    files.find((file) => file.stage === 'done' && before.has(file.id) && before.get(file.id) !== 'done');
  if (file?.stage !== 'done') return;
  const finished = before.get(file.id) !== 'done';
  if (file.id !== opened || (finished && drawn !== `${file.id} ${file.translated} ${file.summarized}`)) openFile(file.id);
}

async function loadFiles() {
  updateFiles(await invoke('files'));
}

/** Offers the models on this Mac. */
function showFileEngines(downloaded) {
  const { engine, mlx_model } = settings.files;
  const options = [new Option(t('和字幕一樣'), 'same'), new Option(t('Apple 內置'), 'apple')];
  for (const model of downloaded) options.push(new Option(model.name, `${model.engine} ${model.link}`.trim()));
  const value = engine ? `${engine} ${engine === 'mlx' ? mlx_model : ''}`.trim() : 'same';
  // The model may have been deleted.
  if (!options.some((option) => option.value === value)) options.push(new Option(t('（已刪除的模型）'), value));
  fillSelect($('file-engine'), options, value);
}

/** Two-way translation is set with the captions, but also changes what comes out here. */
function showFileBack() {
  const apple = (settings.files.engine ?? settings.engine) === 'apple';
  setText(
    $('file-back'),
    apple
      ? '雙向翻譯已開啟，但 Apple 內置引擎只聽得懂一種語言。要聽到雙方說話，請在下面改用 Qwen3-ASR 或自選模型。'
      : '雙向翻譯已開啟：每句會譯成對方的語言。可在「即時字幕」更改。',
  );
  $('file-back').hidden = !settings.back || settings.files.translated === 'none';
}

function showFileOptions() {
  for (const input of document.querySelectorAll('[data-file]')) {
    const value = settings.files[input.dataset.file];
    if (input.type === 'checkbox') input.checked = value;
    else input.value = value;
  }
  const apple = (settings.files.engine ?? settings.engine) === 'apple';
  $('file-locale-row').hidden = !apple;
  setText(
    $('file-engine-note'),
    apple
      ? 'Apple 內置的速度最快，時間最準確，但標點較少。第一次使用其他語言時，macOS 會先下載該語言的模型。'
      : 'Qwen3-ASR 會自動分辨語言。每句的時間準確，句子中間分成兩條字幕時，分界的時間是估算的。',
  );
  showFileBack();
  showFiles();
}

for (const input of document.querySelectorAll('[data-file]')) {
  input.addEventListener('change', () => {
    settings.files[input.dataset.file] = input.type === 'checkbox' ? input.checked : input.value;
    showFileOptions();
    // At once: turning a summary off also counts if it is turned on again right after.
    saveNow();
  });
}
$('file-engine').addEventListener('change', (event) => {
  const [engine, link = ''] = event.target.value.split(' ');
  settings.files.engine = engine === 'same' ? null : engine;
  settings.files.mlx_model = link;
  showFileOptions();
  save();
});
$('file-summary').addEventListener('change', (event) => {
  invoke('edit_file', { id: opened, index: null, original: false, text: event.target.value });
});
$('file-add').addEventListener('click', () => invoke('choose_files'));
$('file-start').addEventListener('click', async () => {
  showFileMessage('');
  await saveNow();
  invoke('start_files', { id: null });
});
$('file-save').addEventListener('click', async () => {
  showFileMessage('');
  try {
    // The options decide which files are written.
    await saveNow();
    if (await invoke('save_files')) showFileMessage('已儲存到所選的資料夾。同名的檔案不會被覆寫，新檔案會加上編號。');
  } catch (error) {
    showFileMessage(error, true);
  }
});

document.addEventListener('click', () => {
  if (outdated) showFiles();
});

listen('files', ({ payload }) => updateFiles(payload));
// The app itself takes the dropped files; the page only shows where they go.
listen('tauri://drag-enter', () => {
  openTab($('tab-files'));
  $('file-section').classList.add('dropping');
});
for (const event of ['tauri://drag-leave', 'tauri://drag-drop']) {
  listen(event, () => $('file-section').classList.remove('dropping'));
}
