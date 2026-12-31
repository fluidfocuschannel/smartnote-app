// Uses the installed Windows app the way a person does: types a note with
// mistakes, presses "Correct note" and then "Use this".
//   node tests/installed.js path/to/smartnote.exe path/to/model.gguf
import { spawn } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';

const [exe, model] = process.argv.slice(2);
const data = join(process.env.LOCALAPPDATA, 'io.github.fluidfocuschannel.smartnote');
mkdirSync(data, { recursive: true });
copyFileSync(model, join(data, 'smollm2-360m-instruct-q4_k_m.gguf'));
const app = spawn(exe, { env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=9333' }, stdio: 'ignore' });

async function until(what, check, ms) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const got = await check().catch(() => null);
    if (got) return got;
    await wait(200);
  }
  throw new Error(`waited too long for ${what}`);
}

try {
  const page = await until('the window', async () => (await (await fetch('http://127.0.0.1:9333/json')).json()).find((t) => t.type === 'page'), 60000);
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((done, fail) => {
    socket.onopen = done;
    socket.onerror = fail;
  });
  const waiting = new Map();
  let last = 0;
  socket.onmessage = ({ data: raw }) => {
    const m = JSON.parse(raw);
    waiting.get(m.id)?.(m);
    waiting.delete(m.id);
  };
  const cdp = (method, params) => new Promise((done, fail) => {
    waiting.set(++last, (m) => (m.error ? fail(new Error(m.error.message)) : done(m.result)));
    socket.send(JSON.stringify({ id: last, method, params }));
  });
  const js = async (expression) => {
    const { result, exceptionDetails } = await cdp('Runtime.evaluate', { expression, returnByValue: true });
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description);
    return result.value;
  };
  const press = async (label) => {
    const at = await js(`(() => { const b = [...document.querySelectorAll('button')].find((b) => b.textContent === ${JSON.stringify(label)}); if (!b) return null; b.scrollIntoView({ block: 'nearest' }); const r = b.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
    if (!at) throw new Error(`no button "${label}"`);
    for (const type of ['mousePressed', 'mouseReleased']) await cdp('Input.dispatchMouseEvent', { type, ...at, button: 'left', clickCount: 1 });
  };
  const type = async (text) => {
    for (const c of text) {
      await cdp('Input.insertText', { text: c });
      await wait(15);
    }
  };
  const note = () => js('document.getElementById("text").value');

  await until('the note', () => js('!!document.querySelector("#list button")'), 30000);
  await press('New note');
  await type('I am going outside to by some food and also tp pay rent for my flat to the owner. Let me know if yu need anything so that I can by you als food when iam coming home. I will buy milk, bread and eggs.');
  await wait(500);
  console.log(`Typed, with live fixes:\n  ${await note()}`);
  const start = Date.now();
  await press('Correct note');
  await until('an answer', () => js('!!document.querySelector("#panel") && !document.querySelector("#panel progress") && /Use this|SmartNote|SmolLM2/.test(document.querySelector("#panel").textContent)'), 180000);
  console.log(`Panel after ${((Date.now() - start) / 1000).toFixed(1)} s:\n  ${await js('document.getElementById("panel").textContent')}`);
  await press('Use this');
  await wait(500);
  const out = await note();
  console.log(`Note now:\n  ${out}`);
  for (const want of ['to buy some food', 'also to pay rent', 'if you need', 'can buy you', 'milk, bread and eggs']) {
    if (!out.includes(want)) throw new Error(`"${want}" is missing`);
  }
  if (/\b(tp|yu|als|iam)\b/.test(out)) throw new Error('a typo is still there');
  socket.close();
} finally {
  app.kill();
}
