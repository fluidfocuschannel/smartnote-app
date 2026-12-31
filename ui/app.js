import { applyEdits, betterWords, difference, likely, linesAbout, notInNote, overlap, scan, sentences, shift, title, toAsk, when, wordEdits } from './text.js';

const { invoke, Channel } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);
const ta = $('text');

/** Builds an element. Text always goes in as text, never as HTML. */
function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k in node) node[k] = v;
    else node.setAttribute(k, v);
  }
  node.append(...children.filter((c) => c !== null && c !== undefined && c !== false));
  return node;
}

let notes = [];
let note = null; // the open note
let settings = { auto: true, suggest: true, english: 'in', dark: matchMedia('(prefers-color-scheme: dark)').matches, words: [] };
let findings = []; // what the engine found in the open note
let open = null; // the mark whose options are showing
let panel = null; // 'changes', 'settings', 'answer' or nothing
let answer = null;
let removed = null;
const history = new Map(); // note id -> { undo, redo }
let lastKind = '';

// ---- Saving ----

const unsaved = new Set();
let saveTimer = 0;

function changed(n) {
  n.updated = Date.now();
  unsaved.add(n);
  clearTimeout(saveTimer);
  saveTimer = setTimeout(save, 300);
}

// One write at a time, so that closing and deleting can wait for the last one.
let writing = Promise.resolve(true);
function save() {
  clearTimeout(saveTimer);
  writing = writing.then(writeAll);
  return writing;
}

async function writeAll() {
  const batch = [...unsaved];
  unsaved.clear();
  let failed = false;
  for (const n of batch) {
    try {
      await invoke('save_note', { note: n });
    } catch {
      unsaved.add(n);
      failed = true;
    }
  }
  $('problem').textContent = failed ? 'This note could not be saved. Check that the disk is not full.' : '';
  if (failed) {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(save, 5000);
  }
  return !failed;
}

function saveSettings() {
  invoke('save_settings', { settings }).catch(() => {
    $('problem').textContent = 'Your settings could not be saved.';
  });
}

// ---- Correcting ----

const skip = () => new Set([...settings.words, ...note.kept].map((w) => w.toLowerCase()));
const asks = () => toAsk(note.text, findings, skip());

let modelReady = false;
// Nothing else may touch the note while it is being corrected as a whole.
const correcting = () => answer?.state === 'working' && answer.kind === 'correct';

let checkTimer = 0;
function checkSoon(typed) {
  clearTimeout(checkTimer);
  checkTimer = setTimeout(() => check(typed), 250);
}

async function check(typed) {
  if (deleting) return;
  const n = note, text = n.text;
  let found;
  try {
    found = await invoke('check', { text, english: settings.english, words: [...skip()] });
  } catch {
    return;
  }
  if (deleting || correcting() || note !== n || n.text !== text) return; // Typed on since; another check is coming.
  const ideas = findings.filter((f) => f.idea);
  findings = ideas.concat(found.filter((f) => !typing(f) && !ideas.some((x) => overlap(x, f))));
  if (typed) putSure();
  render();
  if (typed) {
    await settle();
    suggest(false);
  }
}

/** True while the caret is still in the word. */
function typing(f) {
  const at = ta.selectionStart;
  return document.activeElement === ta && at > f.s && at <= f.e;
}

/** Puts in the fixes that need no asking. */
function putSure() {
  const at = ta.selectionStart;
  if (!settings.auto || composing || ta.selectionEnd !== at) return;
  const sure = findings.filter((f) => f.sure);
  if (!sure.length) return;
  remember(sure);
  put(applyEdits(note.text, note.fixes, sure, at));
  findings = findings.filter((f) => !f.sure);
  for (const f of [...sure].reverse()) findings = shift(findings, f.s, f.e - f.s, f.to.length);
  checkSoon(false);
}

let settling = false;
/** Has SmolLM2 choose between words that only the sentence can decide. */
async function settle() {
  if (!modelReady || settling || !settings.auto) return;
  settling = true;
  const n = note, text = n.text;
  let found = [];
  try {
    found = await invoke('settle', { text, english: settings.english, words: [...skip()] });
  } catch {
    // Without the model these stay questions.
  }
  settling = false;
  if (deleting || correcting() || note !== n) return;
  // The person may have typed on in the meantime.
  const d = difference(text, n.text, ta.selectionStart);
  const known = skip();
  for (const f of shift(found, d.at, d.gone, d.added.length)) {
    if (n.text.slice(f.s, f.e) !== f.from || known.has(f.from.toLowerCase()) || typing(f)) continue;
    const same = findings.find((x) => x.s === f.s && x.e === f.e);
    if (same) Object.assign(same, { to: f.to, sure: f.sure });
    // One that only the sentence shows to be a mistake.
    else if (f.sure && !findings.some((x) => overlap(x, f))) findings.push(f);
  }
  putSure();
  render();
  if (n.text !== text) checkSoon(true);
}

// Sentences SmolLM2 has been through, or that were there when the note was
// opened. Only what the person types is worth its time.
const read = new Set();
const readAll = () => sentences(note.text).forEach((x) => read.add(x.text));
let suggesting = false;
let pauseTimer = 0;

/**
 * Has SmolLM2 look for a better version of a sentence that was just finished,
 * or after a pause, of the one being written.
 */
async function suggest(paused) {
  if (!modelReady || suggesting || !settings.suggest || deleting || composing || answer?.state === 'working') return;
  const n = note, text = n.text, at = ta.selectionStart;
  const away = (x) => (x.s > at ? x.s - at + 1000 : Math.max(0, at - x.e));
  const next = sentences(text)
    .filter((x) => !read.has(x.text) && x.text.length <= 600 && x.text.split(/\s+/).length > 3)
    .filter((x) => paused || (x.done && !(at > x.s && at < x.e)))
    .sort((a, b) => away(a) - away(b))[0];
  if (!next) return;
  suggesting = true;
  let better = null;
  try {
    const before = text.slice(text.lastIndexOf('\n', next.s - 1) + 1, next.s);
    better = await invoke('suggest', { before, sentence: next.text, english: settings.english, words: [...skip()] });
    // A sentence still being written gets no full stop.
    if (!/[.!?]$/.test(next.text) && !next.done) better = better.replace(/[.?]$/, '');
  } catch (e) {
    // The model is busy with something else. Try again later.
    if (e === 'busy') {
      suggesting = false;
      return pauseSoon();
    }
    better = next.text;
  }
  suggesting = false;
  read.add(next.text);
  if (deleting || correcting() || note !== n || !settings.suggest) return;
  const d = difference(text, n.text, ta.selectionStart);
  const [now] = shift([{ s: next.s, e: next.e }], d.at, d.gone, d.added.length);
  // The sentence itself was changed in the meantime.
  if (now && n.text.slice(now.s, now.e) === next.text) {
    const ideas = betterWords(next.text, better).map((x) => ({ ...x, s: x.s + now.s, e: x.e + now.s, idea: true }));
    findings = ideas.concat(findings.filter((f) => !(f.idea && overlap(f, now)) && !ideas.some((x) => overlap(x, f))));
    render();
  }
  suggest(paused && n.text === text);
}

function pauseSoon() {
  clearTimeout(pauseTimer);
  pauseTimer = setTimeout(() => suggest(true), 1500);
}

/** The sentence with a better version waiting that is nearest the caret. */
function suggestion(waiting) {
  const ideas = waiting.filter((f) => f.idea);
  if (!ideas.length) return null;
  const at = ta.selectionStart;
  const last = ideas.filter((f) => f.s <= at).pop() || ideas[0];
  const home = sentences(note.text).find((x) => overlap(x, last));
  return home && { ...home, edits: ideas.filter((f) => overlap(home, f)) };
}

function useSuggestion() {
  const now = suggestion(asks());
  if (!now) return;
  remember();
  const caret = ta.selectionStart;
  put(applyEdits(note.text, note.fixes, now.edits, caret));
  dropIdeas(now, true);
}

function ignoreSuggestion() {
  const now = suggestion(asks());
  if (now) dropIdeas(now, false);
}

function dropIdeas({ edits }, used) {
  const mine = (f) => f.idea && edits.some((x) => x.s === f.s);
  findings = findings.filter((f) => !mine(f));
  if (used) for (const x of [...edits].reverse()) findings = shift(findings, x.s, x.e - x.s, x.to.length);
  readAll();
  after();
}

/** Keeps the current state for Ctrl+Z. `edits` are automatic fixes about to go in. */
function remember(edits = [], caret = ta.selectionStart, before = note) {
  const h = past();
  h.undo.push({ text: before.text, fixes: before.fixes, caret, froms: edits.map((d) => d.from.toLowerCase()) });
  if (h.undo.length > 300) h.undo.shift();
  h.redo.length = 0;
}

function past() {
  if (!history.has(note.id)) history.set(note.id, { undo: [], redo: [] });
  return history.get(note.id);
}

function travel(from, to) {
  const was = past()[from].pop();
  if (!was) return;
  past()[to].push({ text: note.text, fixes: note.fixes, caret: ta.selectionStart, froms: [] });
  // Undoing a fix means the word was meant that way.
  if (from === 'undo') note.kept.push(...was.froms.filter((w) => !note.kept.includes(w)));
  findings = [];
  lastKind = '';
  put(was);
  render();
  checkSoon(false);
}

function put({ text, fixes, caret }) {
  note.text = text;
  note.fixes = fixes;
  changed(note);
  if (ta.value !== text) ta.value = text;
  if (caret !== undefined && caret !== null) ta.setSelectionRange(caret, caret);
}

let composing = false;
function typed() {
  const old = note.text, now = ta.value, caret = ta.selectionStart;
  if (old === now) return;
  const d = difference(old, now, caret);
  const kind = d.gone ? 'delete' : /^[\p{L}\p{N}']+$/u.test(d.added) ? 'letters' : 'gap';
  if (kind === 'gap' || kind !== lastKind) remember([], d.at + d.gone);
  lastKind = kind;
  let fixes = shift(note.fixes, d.at, d.gone, d.added.length);
  if (/^[A-Za-z']/.test(d.added)) fixes = fixes.filter((f) => f.e !== d.at); // typing on into a fixed word
  findings = shift(findings, d.at, d.gone, d.added.length);
  let next = { text: now, fixes, caret };
  if (settings.auto && !composing && /[^A-Za-z']/.test(d.added)) {
    const edits = scan(now, d.at, d.at + d.added.length, skip());
    if (edits.length) {
      remember(edits, caret, next);
      for (const e of [...edits].reverse()) findings = shift(findings, e.s, e.e - e.s, e.to.length);
      next = applyEdits(now, fixes, edits, caret);
    }
  }
  open = null;
  removed = null;
  put(next);
  render();
  checkSoon(true);
  pauseSoon();
}

function takeAsk(c) {
  remember();
  findings = shift(findings, c.s, c.e - c.s, c.to.length);
  put({ ...applyEdits(note.text, note.fixes, [c], ta.selectionStart) });
  after();
}

function keepAsk(c) {
  note.kept.push(c.from.toLowerCase());
  changed(note);
  after();
}

function putBack(f, never) {
  remember();
  const back = applyEdits(note.text, note.fixes.filter((x) => x.id !== f.id), [{ s: f.s, e: f.e, from: f.to, to: f.from }], ta.selectionStart);
  back.fixes = back.fixes.filter((x) => !(x.s === f.s && x.to === f.from));
  findings = shift(findings, f.s, f.e - f.s, f.from.length);
  const word = f.from.toLowerCase();
  if (never) {
    if (!settings.words.some((w) => w.toLowerCase() === word)) settings.words.push(f.from);
    saveSettings();
  } else if (!note.kept.includes(word)) {
    note.kept.push(word);
  }
  put(back);
  after();
}

function after() {
  open = null;
  lastKind = '';
  render();
  checkSoon(false);
}

// ---- Notes ----

function openNote(n) {
  clearTimeout(checkTimer);
  if (note && !note.text && !unsaved.has(note) && note !== n) notes = notes.filter((x) => x !== note);
  if (answer) stopAnswer();
  note = n;
  findings = [];
  open = null;
  lastKind = '';
  if (panel === 'answer') panel = null;
  readAll();
  ta.value = n.text;
  ta.setSelectionRange(n.text.length, n.text.length);
  $('scroll').scrollTop = 0;
  render();
  check(false);
}

function newNote() {
  const blank = notes.find((n) => !n.text);
  const id = Date.now().toString(36) + Math.random().toString(36).slice(2, 8);
  const n = blank || { id, updated: Date.now(), text: '', fixes: [], kept: [] };
  if (!blank) notes.unshift(n);
  $('search').value = '';
  removed = null;
  openNote(n);
  ta.focus();
}

let deleting = false;
async function deleteNote(e) {
  // The second click of a double-click would delete the next note too.
  if (deleting || e.detail > 1) return;
  deleting = true;
  ta.readOnly = true;
  clearTimeout(checkTimer);
  const n = note;
  try {
    await save();
    await invoke('delete_note', { id: n.id });
  } catch {
    $('problem').textContent = 'This note could not be deleted.';
    return;
  } finally {
    deleting = false;
    ta.readOnly = false;
  }
  unsaved.delete(n);
  const at = notes.indexOf(n);
  notes = notes.filter((x) => x !== n);
  if (notes.length) openNote(notes[Math.min(at, notes.length - 1)]);
  else newNote();
  removed = n.text ? n : null;
  render();
}

async function bringBack() {
  const n = removed;
  try {
    await invoke('restore_note', { id: n.id });
  } catch {
    $('problem').textContent = 'This note could not be brought back.';
    return;
  }
  removed = null;
  notes.push(n);
  notes.sort((a, b) => b.updated - a.updated);
  openNote(n);
}

// ---- Answers from SmolLM2 ----

// The model on its way: { done, total }. It keeps coming with the panel closed.
let coming = null;

function stopAnswer() {
  if (answer?.state === 'working') invoke('stop_answer').catch(() => {});
  answer = null;
}

function stopDownload() {
  invoke('stop_download').catch(() => {});
  closePanel();
}

async function startAnswer(kind, question = '', tries = 0) {
  if (answer?.state === 'working') stopAnswer();
  const mine = answer = { kind, question, tries, note, state: 'working', text: '' };
  panel = 'answer';
  open = null;
  render();
  const model = await invoke('model_state');
  modelReady = model.supported && model.ready;
  if (answer !== mine) return;
  if (!model.supported) return failAnswer(mine, "This computer's processor is too old to run the language model. Spelling fixes still work.");
  if (!model.ready) {
    mine.state = coming ? 'downloading' : 'setup';
    return render();
  }
  if (kind === 'setup') return closePanel();
  if (kind === 'correct') return correctNote(mine);
  const text = note.text;
  try {
    const out = await invoke('ask', { kind, note: text, question, tries });
    if (answer !== mine) return;
    mine.text = out;
    mine.odd = notInNote(out, `${text}\n${question}`);
    mine.lines = kind === 'ask' ? linesAbout(question, text) : [];
    mine.state = out ? 'done' : 'failed';
    mine.message = 'SmolLM2 had no answer for this note.';
    render();
  } catch (e) {
    if (answer !== mine || e === 'stopped') return;
    failAnswer(mine, why(e));
  }
}

const why = (e) => (e === 'damaged' ? 'The SmolLM2 file was damaged, so it was removed. Try again to download a fresh copy.' : e === 'too long' ? 'This note is too long for SmolLM2. It reads about four pages at most.' : 'SmolLM2 could not run on this computer. Close some other apps and try again.');

/** Works out a corrected note, to be looked at before it is used. */
async function correctNote(mine) {
  const text = mine.before = note.text, known = skip();
  // The clear mistakes first, so that SmolLM2 reads a better note.
  let start = applyEdits(text, [], scan(text, 0, text.length, known), 0).text;
  start = applyEdits(start, [], likely(start, known), 0).text;
  const progress = new Channel();
  progress.onmessage = ([done, total]) => {
    if (answer !== mine) return;
    mine.at = [done, total];
    showProgress();
  };
  try {
    const out = await invoke('correct', { note: start, english: settings.english, words: [...known], progress });
    if (answer !== mine) return;
    mine.text = out;
    mine.edits = wordEdits(text, out);
    mine.state = 'done';
    render();
  } catch (e) {
    if (answer === mine && e !== 'stopped') failAnswer(mine, why(e));
  }
}

function useCorrected() {
  const { before, edits, note: of } = answer;
  if (of !== note) return;
  if (note.text !== before) return startAnswer('correct');
  remember(edits);
  answer = null;
  panel = null;
  put(applyEdits(before, note.fixes, edits, ta.selectionStart));
  findings = [];
  readAll();
  after();
  ta.focus();
}

function failAnswer(mine, message) {
  mine.state = 'failed';
  mine.message = message;
  render();
}

async function download() {
  answer.state = 'downloading';
  coming = { done: 0, total: null };
  const progress = new Channel();
  progress.onmessage = ([done, total]) => {
    coming = { done, total };
    showProgress();
  };
  render();
  try {
    await invoke('download_model', { progress });
    coming = null;
    modelReady = true;
    if (answer?.state === 'downloading') startAnswer(answer.kind, answer.question);
    checkSoon(true);
  } catch (e) {
    coming = null;
    if (answer?.state !== 'downloading') return;
    const mine = answer;
    const reason = String(e);
    failAnswer(mine, reason.startsWith('fingerprint') || reason.startsWith('file is') ? 'The download was not the file we expected, so it was thrown away. Please try again.'
      : reason.startsWith('disk') ? 'There is not enough space on the disk for the download.'
        : reason.startsWith('already') ? 'The download is still stopping. Try again in a moment.'
          : 'The download stopped. Check your internet connection and try again. It carries on from where it was.');
  }
}

function showProgress() {
  const mb = (n) => Math.round(n / 1e6);
  const bar = $('got'), label = $('gotText');
  if (bar && answer?.at) {
    const [done, total] = answer.at;
    bar.value = done / total;
    label.textContent = `Sentence ${Math.min(done + 1, total)} of ${total}`;
  }
  if (!bar || !coming || answer?.state !== 'downloading') return;
  const { done, total } = coming;
  if (total) bar.value = done / total;
  label.textContent = total ? `${mb(done)} of ${mb(total)} MB` : `${mb(done)} MB`;
}

function addAnswer() {
  if (answer.note !== note) return;
  remember();
  const text = `${note.text.replace(/\s+$/, '')}\n\n${answer.text}\n`;
  answer = null;
  panel = null;
  put({ text, fixes: note.fixes.filter((f) => f.e <= text.length), caret: text.length });
  after();
  ta.focus();
  $('scroll').scrollTop = $('scroll').scrollHeight;
}

// ---- Drawing ----

let seen = new Set(); // fixes already drawn, so only new ones flash

function render() {
  renderList();
  renderText();
  const waiting = asks();
  $('fixed').textContent = `${note.fixes.length} fixed`;
  $('unsure').textContent = waiting.length ? `${waiting.length} to check` : '';
  $('unsure').hidden = !waiting.length;
  $('bar').hidden = note.text.trim().split(/\s+/).length < 6;
  renderSuggestion(waiting);
  $('deleted').replaceChildren(...(removed ? ['Note deleted ', el('button', { className: 'main', onclick: bringBack }, 'Bring it back')] : []));
  renderPanel(waiting);
}

function renderList() {
  const q = $('search').value.trim().toLowerCase();
  const shown = notes.filter((n) => n.text.toLowerCase().includes(q));
  $('list').replaceChildren(...shown.map((n) => el('button', { 'aria-current': String(n === note), onclick: () => n !== note && openNote(n) },
    el('b', {}, title(n.text)), el('span', { className: 'soft' }, when(n.updated)))));
  if (!shown.length) $('list').append(el('p', { className: 'soft' }, 'No notes match your search.'));
}

function renderText() {
  const waiting = asks();
  const marks = waiting.map((c) => ({ ...c, ask: true }))
    .concat(note.fixes.filter((f) => !f.quiet && !waiting.some((c) => overlap(c, f))))
    .sort((a, b) => a.s - b.s);
  const parts = [];
  let at = 0;
  for (const m of marks) {
    if (m.s < at) continue;
    parts.push(note.text.slice(at, m.s));
    const fresh = !m.ask && !seen.has(m.id);
    const span = el('span', { className: `mark${m.ask ? ' ask' : ''}${fresh ? ' fresh' : ''}` }, note.text.slice(m.s, m.e));
    if (open?.id === m.id) span.append(options(m));
    if (fresh) setTimeout(() => seen.add(m.id), 1600);
    parts.push(span);
    at = m.e;
  }
  // The last line needs something in it to have a height.
  parts.push(`${note.text.slice(at)}\u200b`);
  $('mirror').replaceChildren(...parts);
  $('hint').hidden = !!note.text;
}

let shownIdea = '';
function renderSuggestion(waiting) {
  const now = panel === 'answer' && answer?.kind === 'correct' ? null : suggestion(waiting);
  const key = now ? JSON.stringify([now.text, now.edits]) : '';
  if (key === shownIdea) return;
  shownIdea = key;
  $('suggestion').hidden = !now;
  if (!now) return $('suggestion').replaceChildren();
  $('suggestion').replaceChildren(
    el('p', { role: 'status' }, ...marked(now.text, now.edits.map((x) => ({ ...x, s: x.s - now.s, e: x.e - now.s })))),
    el('div', { className: 'buttons' },
      el('button', { className: 'main', onclick: () => { useSuggestion(); ta.focus(); } }, 'Use this ', el('kbd', {}, 'Tab')),
      el('button', { onclick: () => { ignoreSuggestion(); ta.focus(); } }, 'Ignore ', el('kbd', {}, 'Esc'))));
}

/** The text with its edits made, and each one marked. */
function marked(text, edits) {
  const out = [];
  let at = 0;
  for (const { s, e, to } of edits) {
    out.push(text.slice(at, s), el('mark', {}, to));
    at = e;
  }
  return [...out, text.slice(at)];
}

function options(m) {
  const [say, main, other] = m.ask
    ? [`Did you mean “${m.to}”?`, [`Change to “${m.to}”`, () => takeAsk(m)], [`Keep “${m.from}”`, () => keepAsk(m)]]
    : [`You typed “${m.from}”.`, ['Put it back', () => putBack(m, false)], ['Never change this word', () => putBack(m, true)]];
  const button = ([label, act], className) => el('button', { className, onclick: () => { act(); ta.focus(); } }, label);
  return el('span', { className: `pop${open.flip ? ' flip' : ''}`, role: 'group', 'aria-label': 'Word options' },
    el('span', {}, say), button(main, 'main'), button(other, ''));
}

function heading(text) {
  return el('div', { className: 'row' }, el('h2', {}, text), el('button', { className: 'link', onclick: closePanel }, 'Close'));
}

function closePanel() {
  if (panel === 'answer') stopAnswer();
  panel = null;
  render();
}

let drawn = '';
function renderPanel(waiting) {
  $('changes').setAttribute('aria-expanded', panel === 'changes');
  $('settings').setAttribute('aria-expanded', panel === 'settings');
  $('panel').hidden = !panel;
  $('panel').setAttribute('aria-label', { changes: 'Changes in this note', settings: 'Settings', answer: 'Answer' }[panel] || '');
  // Settings hold a half-typed word, so redraw them only when they change.
  const key = panel === 'settings' ? JSON.stringify(settings) : '';
  if (key && key === drawn) return;
  drawn = key;
  $('panel').replaceChildren(...(panel === 'changes' ? changesPanel(waiting) : panel === 'settings' ? settingsPanel() : panel === 'answer' && answer ? answerPanel() : []));
  if (answer) showProgress();
}

function changesPanel(waiting) {
  const item = (from, to, label, about, act) => el('div', { className: 'item' },
    el('div', {}, el('div', { className: 'soft' }, `You typed “${from}”`), el('b', {}, to)),
    el('button', { 'aria-label': about, onclick: act }, label));
  const items = [
    ...waiting.map((c) => item(c.from, `Did you mean “${c.to}”?`, 'Change', `Change ${c.from} to ${c.to}`, () => takeAsk(c))),
    ...note.fixes.map((f) => item(f.from, f.to, 'Put back', `Put back ${f.from}`, () => putBack(f, false))),
  ];
  return [heading('Changes'), ...(items.length ? items : [el('p', { className: 'soft' }, 'Nothing has been changed yet.')])];
}

function settingsPanel() {
  const set = (patch) => {
    Object.assign(settings, patch);
    if (!settings.suggest) findings = findings.filter((f) => !f.idea);
    dress();
    saveSettings();
    render();
    checkSoon(false);
  };
  const toggle = (label, key) => el('label', { className: 'switch' }, label,
    el('input', { type: 'checkbox', checked: settings[key], onchange: (e) => set({ [key]: e.target.checked }) }));
  const english = el('select', { onchange: (e) => set({ english: e.target.value }) },
    ...[['in', 'Indian (colour)'], ['gb', 'British (colour)'], ['us', 'American (color)']].map(([value, name]) => el('option', { value, selected: settings.english === value }, name)));
  const draft = el('input', { 'aria-label': 'Add a word', placeholder: 'Add a word', maxLength: 60 });
  const add = () => {
    const w = draft.value.trim();
    if (!w) return;
    set({ words: settings.words.some((x) => x.toLowerCase() === w.toLowerCase()) ? settings.words : [...settings.words, w] });
    $('panel').querySelector('[placeholder="Add a word"]').focus();
  };
  draft.onkeydown = (e) => e.key === 'Enter' && add();
  draft.className = 'grow';
  return [
    heading('Settings'),
    toggle('Fix mistakes as I type', 'auto'),
    modelReady && toggle('Suggest better sentences', 'suggest'),
    toggle('Dark screen', 'dark'),
    el('label', { className: 'pick' }, 'English', english),
    el('div', { className: 'words' }, el('h3', {}, 'My words'),
      el('p', { className: 'soft' }, 'Names and words SmartNote should never change.'),
      el('div', { className: 'row' }, draft, el('button', { onclick: add }, 'Add')),
      ...settings.words.map((w) => el('div', { className: 'item' }, el('div', {}, w),
        el('button', { className: 'link', 'aria-label': `Remove ${w}`, onclick: () => set({ words: settings.words.filter((x) => x !== w) }) }, 'Remove')))),
  ].filter(Boolean);
}

function answerPanel() {
  const a = answer;
  const p = (text, className = '', more = {}) => el('p', { className, ...more }, text);
  const again = el('button', { onclick: () => startAnswer(a.kind, a.question, a.tries + 1) }, 'Try again');
  const top = heading({ correct: 'Corrected note', bullets: 'Bullets', setup: 'One more thing' }[a.kind] || a.question);
  if (a.state === 'setup') {
    return [top,
      p('SmartNote uses a small language model to choose the right word from the sentence, correct whole notes and make bullets. It downloads once, then works without internet. Your notes stay on this computer.'),
      p('SmolLM2, about 271 MB', 'soft'),
      el('button', { className: 'main', onclick: download }, 'Download and continue'),
      p('Clear spelling mistakes are fixed without it.', 'soft')];
  }
  if (a.state === 'downloading') {
    return [top, p('Downloading SmolLM2. You can close this and keep typing.', '', { role: 'status' }), el('progress', { id: 'got', max: 1 }), el('p', { id: 'gotText', className: 'soft' }),
      el('button', { onclick: stopDownload }, 'Stop')];
  }
  if (a.state === 'working' && a.kind === 'correct') {
    return [top, p('Reading your note, one sentence at a time.', '', { role: 'status' }), el('progress', { id: 'got', max: 1 }), el('p', { id: 'gotText', className: 'soft' }),
      el('button', { onclick: closePanel }, 'Stop')];
  }
  if (a.state === 'working') {
    return [top, p('Reading your note. This can take a few seconds.', 'soft', { role: 'status' }), el('button', { onclick: closePanel }, 'Stop')];
  }
  if (a.state === 'failed') return [top, p(a.message, 'warn', { role: 'status' }), again];
  if (a.kind === 'correct') return [top, ...correctedPanel(a, p)];
  const found = a.lines.length ? [el('h3', {}, 'From your note'), ...a.lines.map((l) => p(l, 'quote'))] : [];
  const odd = a.odd.map((w) => `“${w}”`).join(', ');
  // An answer with made-up details is worse than none.
  if (a.kind === 'ask' && odd) {
    return [top, p(`SmolLM2's answer had ${odd}, which is not in your note, so it is not shown.`, 'warn', { role: 'status' }), ...found, again];
  }
  return [top, ...found,
    a.kind === 'ask' && el('h3', {}, "SmolLM2's answer"),
    el('div', { className: 'answer', role: 'status' }, a.text),
    odd && p(`Not in your note: ${odd}. Check this before you use it.`, 'warn'),
    el('div', { className: 'buttons' }, el('button', { className: 'main', onclick: addAnswer }, 'Add to note'), again),
    p('SmolLM2 is small and can get things wrong. Check names, dates and amounts.', 'soft')].filter(Boolean);
}

function correctedPanel(a, p) {
  if (!a.edits.length) {
    const left = asks().length;
    return [p(left ? `SmartNote was not sure enough to change anything. ${left === 1 ? 'One word is' : `${left} words are`} still underlined in orange. Click a word to choose.`
      : 'SmartNote did not find any mistakes. It can miss some, so read the note through yourself too.', '', { role: 'status' })];
  }
  return [
    el('div', { className: 'answer' }, ...marked(a.before, a.edits)),
    el('div', { className: 'buttons' }, el('button', { className: 'main', onclick: useCorrected }, 'Use this'), el('button', { onclick: closePanel }, 'Keep mine')),
    p('Changed words are marked. Read them through, as some mistakes can be missed. Ctrl+Z puts your own words back.', 'soft', { role: 'status' })];
}

function dress() {
  document.documentElement.toggleAttribute('data-dark', !!settings.dark);
}

// ---- Listening ----

ta.addEventListener('compositionstart', () => { composing = true; });
ta.addEventListener('compositionend', () => { composing = false; typed(); });
ta.addEventListener('input', typed);
ta.addEventListener('keydown', (e) => {
  const key = e.key.toLowerCase();
  if ((e.ctrlKey || e.metaKey) && !e.altKey && (key === 'z' || key === 'y')) {
    e.preventDefault();
    if (key === 'y' || e.shiftKey) travel('redo', 'undo');
    else travel('undo', 'redo');
  } else if (key === 'tab' && !e.shiftKey && !e.ctrlKey && !e.altKey && !e.metaKey && shownIdea) {
    // With nothing suggested, Tab moves on to the next button as usual.
    e.preventDefault();
    useSuggestion();
  }
});
ta.addEventListener('click', (e) => {
  const at = ta.selectionStart;
  if (ta.selectionEnd !== at) return;
  const waiting = asks();
  const hit = waiting.concat(note.fixes.filter((f) => !f.quiet)).find((f) => at >= f.s && at <= f.e);
  const box = ta.getBoundingClientRect();
  open = hit ? { id: hit.id, flip: e.clientX - box.left > box.width - 290 } : null;
  renderText();
});
document.addEventListener('keydown', (e) => {
  if (e.key !== 'Escape') return;
  if (open) {
    open = null;
    renderText();
  } else if (shownIdea) ignoreSuggestion();
  else if (panel) closePanel();
});
const toggle = (name) => () => {
  if (panel === 'answer') stopAnswer();
  panel = panel === name ? null : name;
  open = null;
  render();
};
$('changes').onclick = toggle('changes');
$('settings').onclick = toggle('settings');
$('new').onclick = newNote;
$('delete').onclick = deleteNote;
$('search').oninput = renderList;
$('copy').onclick = async () => {
  let ok = true;
  try {
    await navigator.clipboard.writeText(note.text);
  } catch {
    ok = false;
  }
  $('copy').textContent = ok ? 'Copied' : 'Press Ctrl+C';
  if (!ok) {
    ta.focus();
    ta.select();
  }
  setTimeout(() => { $('copy').textContent = 'Copy text'; }, 1800);
};
for (const b of document.querySelectorAll('[data-ask]')) b.onclick = () => startAnswer(b.dataset.ask);
const askNow = () => $('question').value.trim() && startAnswer('ask', $('question').value.trim());
$('ask').onclick = askNow;
$('question').onkeydown = (e) => e.key === 'Enter' && askNow();
window.addEventListener('blur', save);
// The last word is finished too, once the person moves on.
ta.addEventListener('blur', () => note?.text && checkSoon(true));

// ---- Starting ----

// Hears when the window is about to close, and saves the last words first.
function onClose(last) {
  const channel = new Channel();
  channel.onmessage = async () => {
    if ((await save()) || last) return invoke('close_now');
    $('problem').textContent = 'This note could not be saved. Copy the text first, or close again to leave without saving it.';
    return onClose(true);
  };
  return invoke('on_close', { channel });
}

async function start() {
  const kept = await invoke('settings');
  if (kept && typeof kept === 'object') settings = { ...settings, ...kept };
  if (!Array.isArray(settings.words)) settings.words = [];
  dress();
  notes = (await invoke('notes')).map((n) => ({ ...n, fixes: Array.isArray(n.fixes) ? n.fixes : [] }));
  seen = new Set(notes.flatMap((n) => n.fixes.map((f) => f.id)));
  await onClose(false);
  if (notes.length) openNote(notes[0]);
  else newNote();
  ta.focus();
  const model = await invoke('model_state');
  modelReady = model.supported && model.ready;
  if (model.supported && !model.ready && !settings.offered) {
    settings.offered = true;
    saveSettings();
    startAnswer('setup');
  }
}
start().catch(() => { $('problem').textContent = 'Your notes could not be opened. Close SmartNote and start it again.'; });
