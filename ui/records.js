/** What the captions heard earlier. Loaded after files.js, and uses what is defined there and in settings.js. */

let records = [];
/** The record that is showing. */
let shownRecord;
/** Whether the list has changed since it was drawn. */
let recordsOutdated = false;
let recordsTimer;

function showRecordMessage(text, isError = false) {
  setText($('record-message'), text);
  $('record-message').hidden = !text;
  $('record-message').classList.toggle('error', isError);
}

/** Shows why something failed, instead of what an earlier attempt said. */
async function tryRecord(action) {
  showRecordMessage('');
  try {
    await action();
  } catch (error) {
    showRecordMessage(error, true);
  }
}

const recordDate = (id) =>
  new Date(id).toLocaleString(english ? 'en' : 'zh-HK', { dateStyle: 'medium', timeStyle: 'short' });

function recordRow(record) {
  const row = document.createElement('div');
  row.className = 'file';
  row.classList.toggle('opened', record.id === shownRecord);
  const text = document.createElement('div');
  const name = document.createElement('strong');
  name.id = `record-${record.id}`;
  name.textContent = recordDate(record.id);
  const words = document.createElement('small');
  words.className = 'words';
  words.textContent = `${record.live ? t('正在收音') : clock(record.length)} · ${record.text}`;
  text.append(name, words);
  const actions = document.createElement('div');
  actions.className = 'group';
  if (record.id !== shownRecord) actions.append(button('查看', () => viewRecord(record.id)));
  const remove = document.createElement('button');
  confirmFirst(remove, ['刪除', '確定刪除？'], () => tryRecord(() => invoke('delete_records', { id: record.id })));
  actions.append(remove);
  for (const action of actions.children) action.setAttribute('aria-describedby', name.id);
  row.append(text, actions);
  return row;
}

function showRecords() {
  const searching = $('record-search').value.trim() !== '';
  $('record-empty').hidden = records.length > 0;
  setText($('record-empty'), searching ? '找不到相符的紀錄。' : '還未有紀錄。開啟「保存收音紀錄」後，每次收音的文字會在這裡出現。');
  // Redrawing would take back a question that the user is about to answer.
  recordsOutdated = $('record-list').querySelector('.asking') !== null;
  if (!recordsOutdated) $('record-list').replaceChildren(...records.map(recordRow));
  $('record-delete-all').disabled = !searching && records.length === 0;
  if (shownRecord) $('record-name').textContent = recordDate(shownRecord);
}

/** Puts the text in a cell, unless the user is changing it. */
function fillCell(cell, text) {
  if (document.activeElement !== cell && cell.value !== text) cell.value = text;
}

/** Adds what is new to the lines that are there, as someone may be reading or changing them. */
function showRecordLines(id, lines) {
  const list = $('record-lines');
  const atEnd = list.scrollTop > 0 && list.scrollHeight - list.scrollTop - list.clientHeight < 40;
  for (const [index, line] of lines.entries()) {
    let row = list.children[index];
    if (!row) {
      row = lineRow('edit_record', id, index, line, false);
      list.append(row);
    }
    const [original, translation] = row.querySelectorAll('textarea');
    fillCell(original, line.text);
    if (translation) fillCell(translation, line.translation);
    else if (line.translation) original.after(lineCell('edit_record', id, index, false, line.translation));
  }
  if (atEnd) list.scrollTop = list.scrollHeight;
}

async function refreshRecord() {
  const id = shownRecord;
  if (!id) return;
  const outcome = await invoke('record_outcome', { id });
  if (id !== shownRecord) return;
  $('record-result').hidden = !outcome;
  if (!outcome) {
    shownRecord = undefined;
    return showRecords();
  }
  showRecordLines(id, outcome.lines);
  $('record-summary-row').hidden = !outcome.summary;
  fillCell($('record-summary'), outcome.summary);
  const translated = outcome.lines.some((line) => line.translation);
  for (const option of $('record-format').options) {
    if (option.value === 'translation' || option.value === 'both') option.disabled = !translated;
    if (option.value === 'summary') option.disabled = !outcome.summary;
  }
  if ($('record-format').selectedOptions[0]?.disabled) $('record-format').value = 'transcript';
  // A search may have left it out of the list.
  const record = records.find((record) => record.id === id);
  $('record-summarize').disabled = !record || record.live || record.summarizing;
  setText($('record-summarize'), record?.summarizing ? '總結中' : outcome.summary ? '重新總結' : '產生總結');
  $('record-problem').hidden = !record?.problem;
  $('record-problem').textContent = record?.problem ?? '';
}

function openRecord(id) {
  shownRecord = id;
  showRecordMessage('');
  $('record-lines').replaceChildren();
  $('record-format').value = 'transcript';
  // Whatever was being typed there belongs to another record.
  $('record-summary').value = '';
  showRecords();
  return refreshRecord();
}

async function viewRecord(id) {
  await openRecord(id);
  $('record-result').scrollIntoView({ block: 'start' });
}

async function loadRecords() {
  const query = $('record-search').value;
  const list = await invoke('records', { query });
  if (query !== $('record-search').value) return;
  records = list;
  showRecords();
  await refreshRecord();
}

function showRecordOptions() {
  $('record-keep').checked = settings.records.keep;
  $('record-days').value = settings.records.days;
}

$('record-keep').addEventListener('change', (event) => {
  settings.records.keep = event.target.checked;
  save();
});
$('record-days').addEventListener('change', (event) => {
  settings.records.days = Number(event.target.value);
  save();
});
$('record-search').addEventListener('input', loadRecords);
$('record-summary').addEventListener('change', (event) => {
  const change = { id: shownRecord, index: null, original: false, text: event.target.value };
  tryRecord(() => invoke('edit_record', change));
});
$('record-copy').addEventListener('click', () =>
  tryRecord(async () => {
    await invoke('copy_record', { id: shownRecord });
    showRecordMessage('已複製');
  }),
);
$('record-export').addEventListener('click', () =>
  tryRecord(async () => {
    const format = $('record-format').value;
    if (await invoke('export_record', { id: shownRecord, format })) {
      showRecordMessage('已儲存到所選的資料夾。同名的檔案不會被覆寫，新檔案會加上編號。');
    }
  }),
);
$('record-summarize').addEventListener('click', () =>
  tryRecord(async () => {
    await saveNow();
    await invoke('summarize_record', { id: shownRecord });
  }),
);
const resetRecordDelete = confirmFirst($('record-delete-all'), ['全部刪除', '確定刪除所有紀錄？'], () =>
  tryRecord(() => invoke('delete_records', { id: null })),
);

document.addEventListener('click', () => {
  if (recordsOutdated) showRecords();
});

/** Many captions and translations can arrive together. */
listen('records', () => {
  recordsTimer ??= setTimeout(() => {
    recordsTimer = undefined;
    loadRecords();
  }, 200);
});
