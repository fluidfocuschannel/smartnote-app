// Drives the real SmartNote window on Linux through WebKitWebDriver:
//   xvfb-run node --test tests/app.e2e.js
// SMARTNOTE_APP is the built app. SMARTNOTE_MODEL is a SmolLM2 file; without
// it the tests that need the model are skipped.
import test, { after, before } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';

const app = resolve(process.env.SMARTNOTE_APP || 'target/debug/smartnote');
const model = process.env.SMARTNOTE_MODEL;
const shots = process.env.SMARTNOTE_SHOTS;
const home = mkdtempSync(join(tmpdir(), 'smartnote-'));
const data = join(home, 'io.github.fluidfocuschannel.smartnote');
const KEY = { ctrl: '\uE009', left: '\uE012', back: '\uE003', enter: '\uE007', esc: '\uE00C', tab: '\uE004' };
const ELEMENT = 'element-6066-11e4-a52e-4f735466cecf';
let driver, session;

async function wd(method, path, body) {
  const r = await fetch(`http://127.0.0.1:4455${path}`, { method, body: body && JSON.stringify(body) });
  const { value } = await r.json();
  if (!r.ok) throw new Error(`${method} ${path}: ${value.message}`);
  return value;
}
const s = (method, path, body) => wd(method, `/session/${session}${path}`, body);
const js = (script, ...args) => s('POST', '/execute/sync', { script, args });
const find = async (css) => (await s('POST', '/element', { using: 'css selector', value: css }))[ELEMENT];
const click = async (css) => s('POST', `/element/${await find(css)}/click`, {});
const keys = async (text) => s('POST', `/element/${await find('#text')}/value`, { text });
const chord = (...k) => s('POST', '/actions', { actions: [{ type: 'key', id: 'k', actions: [...k.map((value) => ({ type: 'keyDown', value })), ...k.reverse().map((value) => ({ type: 'keyUp', value }))] }] });
const note = () => js('return document.getElementById("text").value');
const says = (css) => js('return document.querySelector(arguments[0])?.textContent ?? ""', css);
const button = (label) => js('const b=[...document.querySelectorAll("button")].find(b=>b.textContent===arguments[0]&&b.offsetParent);if(!b)throw Error("no button "+arguments[0]);b.click()', label);
async function until(what, check, ms = 5000) {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    last = await check();
    if (last) return last;
    await wait(50);
  }
  assert.fail(`waited too long for ${what}`);
}
const becomes = async (want) => {
  await until(JSON.stringify(want), async () => (await note()) === want).catch(async (e) => assert.fail(`${e.message}, had ${JSON.stringify(await note())}`));
};
async function shot(name) {
  if (shots) writeFileSync(join(shots, `${name}.png`), Buffer.from(await s('GET', '/screenshot'), 'base64'));
}
async function open() {
  const caps = { alwaysMatch: { 'webkitgtk:browserOptions': { binary: app, args: [] } } };
  session = (await wd('POST', '/session', { capabilities: caps })).sessionId;
  await until('the window', () => js('return !!document.querySelector("#list button")'));
}
async function close() {
  await s('DELETE', '');
  await wait(500);
}
const fresh = async () => {
  await button('New note');
  assert.equal(await note(), '');
};

before(async () => {
  assert.ok(existsSync(app), `${app} is not built`);
  driver = spawn('WebKitWebDriver', ['--port=4455'], { env: { ...process.env, XDG_DATA_HOME: home, TAURI_AUTOMATION: 'true', TAURI_WEBVIEW_AUTOMATION: 'true' }, stdio: 'ignore' });
  await wait(700);
  await open();
});
after(async () => {
  await close().catch(() => {});
  driver?.kill();
  rmSync(home, { recursive: true, force: true });
});

test('the first start offers the model once, and typing works without it', async () => {
  await until('the offer', async () => (await says('#panel')).includes('Download and continue'));
  await button('Close');
  await wait(300);
  assert.equal(JSON.parse(readFileSync(join(data, 'settings.json'))).offered, true);
});

test('clear mistakes are fixed while typing', async () => {
  await keys('i recieved teh parcel tommorow ');
  await becomes('I received the parcel tomorrow ');
  assert.equal(await says('#fixed'), '4 fixed');
  await shot('typing');
});

test('Harper fixes typos the short list does not have', async () => {
  await fresh();
  await keys('The temperture was high ');
  await becomes('The temperature was high ');
});

test('names and Indian words stay as typed', async () => {
  await fresh();
  const t = 'Priya and Anil bought paneer and atta from Koramangala ';
  await keys(t);
  await wait(700);
  assert.equal(await note(), t);
  assert.equal(await js('return document.getElementById("unsure").hidden'), true);
});

test('Ctrl+Z puts back what was typed, and it stays', async () => {
  await fresh();
  await keys('See teh ');
  await becomes('See the ');
  await chord(KEY.ctrl, 'z');
  await becomes('See teh ');
  await keys('cat ');
  await wait(700);
  assert.equal(await note(), 'See teh cat ');
  await chord(KEY.ctrl, 'z');
  await chord(KEY.ctrl, 'z');
  await chord(KEY.ctrl, 'y');
  assert.match(await note(), /^See teh/);
});

test('unsure words are asked about, and the answer is used', async () => {
  await fresh();
  await keys('We can go to there office. He have two books. ');
  await until('two questions', async () => (await says('#unsure')) === '2 to check');
  assert.match(await note(), /there office/);
  await click('#changes');
  await shot('changes');
  await button('Change');
  await until('one question', async () => (await says('#unsure')) === '1 to check');
  assert.match(await note(), /their office/);
  await click('#changes');
});

test('clicking a fixed word offers to put it back', async () => {
  await fresh();
  await keys('Teh plan ');
  await becomes('The plan ');
  await js('const t=document.getElementById("text");t.focus();t.setSelectionRange(1,1);t.dispatchEvent(new MouseEvent("click",{bubbles:true}))');
  assert.match(await says('.pop'), /You typed “Teh”/);
  await shot('word');
  await button('Never change this word');
  await becomes('Teh plan ');
  await click('#settings');
  assert.match(await says('#panel'), /My words.*Teh/);
  await shot('settings');
  await button('Remove');
  await click('#settings');
});

test('text that looks like code stays text', async () => {
  await fresh();
  const t = '<img src=x onerror="document.title=1"> <script>alert(1)</script> ';
  await js('const t=document.getElementById("text");t.value=arguments[0];t.dispatchEvent(new Event("input"))', t);
  await wait(500);
  assert.equal(await js('return document.querySelectorAll("#mirror img,#mirror script,#list img").length'), 0);
  assert.equal(await js('return document.title'), 'SmartNote');
});

test('the window cannot reach the internet or anything it was not given', async () => {
  const blocked = await s('POST', '/execute/async', { script: 'const d=arguments[0];fetch("https://example.com").then(()=>d("reached"),()=>d("blocked"))', args: [] });
  assert.equal(blocked, 'blocked');
  const refused = await s('POST', '/execute/async', { script: 'const d=arguments[0];window.__TAURI__.core.invoke("plugin:window|set_title",{value:"x"}).then(()=>d("allowed"),()=>d("refused"))', args: [] });
  assert.equal(refused, 'refused');
});

test('search, delete and bring back', async () => {
  await fresh();
  await keys('Dentist on Friday ');
  await js('const q=document.getElementById("search");q.value="dentist";q.dispatchEvent(new Event("input"))');
  assert.equal(await js('return document.querySelectorAll("#list button").length'), 1);
  await js('const q=document.getElementById("search");q.value="";q.dispatchEvent(new Event("input"))');
  await button('Delete');
  await until('the note to go', async () => !(await says('#list')).includes('Dentist'));
  await button('Bring it back');
  await until('the note to return', async () => (await says('#list')).includes('Dentist'));
});

test('a note deleted straight after a typo stays deleted, and the next note is safe', async () => {
  await fresh();
  await keys('The temperture is fine ');
  await fresh();
  await keys('Old temperture note');
  await js('const b=document.getElementById("delete");b.click();b.click()');
  await wait(900);
  assert.equal((await says('#list')).includes('Old'), false);
  assert.match(await says('#list'), /is fine/);
  assert.equal(readdirSync(join(data, 'notes')).filter((f) => readFileSync(join(data, 'notes', f), 'utf8').includes('Old')).length, 0);
});

test('opening another note does not carry a fix over to it', async () => {
  await fresh();
  await js('const t=document.getElementById("text");t.value="Old temperture note";t.dispatchEvent(new Event("input"));document.getElementById("new").click()');
  await keys('Plan ');
  await js('document.querySelectorAll("#list button")[1].click()');
  await wait(700);
  assert.equal(await note(), 'Old temperture note');
});

test('without the model, correcting a note offers the download', async () => {
  await fresh();
  await keys('Call the plumber on Monday about the kitchen tap and pay him 500 rupees. ');
  await button('Correct note');
  await until('the offer', async () => (await says('#panel')).includes('Download and continue'));
  await shot('setup');
});

test('notes and settings survive a restart', async () => {
  await click('#settings');
  await js('const c=document.querySelectorAll("#panel input[type=checkbox]")[1];if(!c.checked)c.click()');
  await wait(600);
  await close();
  assert.ok(readdirSync(join(data, 'notes')).length > 3);
  assert.equal(JSON.parse(readFileSync(join(data, 'settings.json'))).dark, true);
  if (model) {
    mkdirSync(data, { recursive: true });
    symlinkSync(resolve(model), join(data, 'smollm2-360m-instruct-q4_k_m.gguf'));
  }
  await open();
  assert.match(await note(), /plumber/);
  assert.equal(await js('return document.documentElement.hasAttribute("data-dark")'), true);
  await shot('dark');
});

test('SmolLM2 writes bullets, which go in only when added', { skip: !model }, async () => {
  const was = await note();
  await button('Make bullets');
  await until('bullets', async () => (await says('.answer')).startsWith('- '), 60000);
  assert.equal(await note(), was);
  await shot('bullets');
  await button('Add to note');
  assert.match(await note(), /rupees\.\n\n- /);
});

test('SmolLM2 answers a question and shows the line it came from', { skip: !model }, async () => {
  await js('document.getElementById("question").value="When should I call the plumber?"');
  await button('Ask');
  await until('an answer', async () => (await says('#panel')).includes('From your note'), 60000);
  assert.match(await says('.quote'), /plumber on Monday/);
  await shot('question');
});

test('SmolLM2 picks the right word from the sentence while typing', { skip: !model }, async () => {
  await fresh();
  await keys('As I am playin cricket I am thursty and need water to drinc. ');
  await until('the fixes', async () => (await note()) === 'As I am playing cricket I am thirsty and need water to drink. ', 30000).catch(async () => assert.fail(await note()));
  await shot('context');
  await chord(KEY.ctrl, 'z');
  assert.match(await note(), /playin |thursty|drinc/);
});

test('Correct note keeps everything, and goes in only when used', { skip: !model }, async () => {
  await fresh();
  const typed = 'He have to pay the rnt for 2 room by 5 pm on Friday as the owner are asking for it early. We needs to buy some grosseries\n1. Bread\nMilk\nEggs';
  await js('const t=document.getElementById("text");t.value=arguments[0];t.dispatchEvent(new Event("input"))', typed);
  await button('Correct note');
  await until('the corrected note', async () => (await says('#panel')).includes('Use this'), 60000);
  const want = 'He has to pay the rent for 2 rooms by 5 pm on Friday as the owner is asking for it early. We need to buy some groceries.\n1. Bread\nMilk\nEggs';
  assert.equal(await says('.answer'), want);
  const before = await note();
  assert.match(before, /He have to/);
  await shot('correct');
  await button('Use this');
  await becomes(want);
  await shot('corrected');
  await chord(KEY.ctrl, 'z');
  await becomes(before);
});

test('short typos, joined words and wrong real words are corrected', { skip: !model }, async () => {
  await fresh();
  await keys('I am going outside to by some food and also tp pay rent for my flat. Let me know if yu need anything so that I can by you als food when iam coming home. ');
  await button('Correct note');
  await until('the corrected note', async () => (await says('#panel')).includes('Use this'), 60000);
  await button('Use this');
  const out = await note();
  assert.match(out, /to buy some food and also to pay rent for my flat\. Let me know if you need anything,? so that I can buy you al(?:so|l) food when I(?: a|')m coming home\./);
});

test('Correct note says so when it finds nothing', { skip: !model }, async () => {
  await fresh();
  await keys('The bank opens at ten and closes at four. ');
  await button('Correct note');
  await until('the message', async () => (await says('#panel')).includes('did not find any mistakes'), 60000);
});

const idea = () => says('#suggestion p');
const suggested = (want) => until(`the suggestion ${want}`, async () => (await idea()) === want, 30000).catch(async (e) => assert.fail(`${e.message}, had ${await idea()} for ${await note()}`));

test('a finished sentence gets a better version, and Tab uses it', { skip: !model }, async () => {
  await fresh();
  await keys('I have to go to the railway station to catch a tran. ');
  await suggested('I have to go to the railway station to catch a train.');
  await shot('suggestion');
  assert.match(await note(), /a tran\. $/);
  // Typing on leaves it there, and Tab changes only that sentence.
  await keys('It leaves at six');
  await keys(KEY.tab);
  await becomes('I have to go to the railway station to catch a train. It leaves at six');
  assert.equal(await js('return document.getElementById("suggestion").hidden'), true);
  assert.equal(await js('return document.activeElement.id'), 'text');
  await keys(' pm');
  assert.match(await note(), /six pm$/);
});

test('Esc ignores a suggestion for good, and a pause is enough to get one', { skip: !model }, async () => {
  await fresh();
  await keys('She have to pay the rent for my flat');
  await suggested('She has to pay the rent for my flat');
  await keys(KEY.esc);
  assert.equal(await js('return document.getElementById("suggestion").hidden'), true);
  await wait(4000);
  assert.equal(await js('return document.getElementById("suggestion").hidden'), true);
  assert.equal(await note(), 'She have to pay the rent for my flat');
});

test('correct sentences get no suggestion, and Tab moves on as usual', { skip: !model }, async () => {
  await fresh();
  await keys('The doctor said she could go home tomorrow. Buy milk, eggs and bread on the way. ');
  await wait(9000);
  assert.equal(await idea(), '');
  await keys(KEY.tab);
  assert.notEqual(await js('return document.activeElement.id'), 'text');
});
