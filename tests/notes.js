// Corrects every note in tests/notes the way "Correct note" does, and scores it:
//   node tests/notes.js path/to/model.gguf
// In those files {typed|right} is a mistake and what it should be. The notes in
// final.txt are for the score only: nothing was tuned on them.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { applyEdits, likely, scan } from '../ui/text.js';

const LONG = { "i'm": 'i am', "don't": 'do not', "doesn't": 'does not', "didn't": 'did not', "can't": 'can not', cannot: 'can not', "it's": 'it is', "let's": 'let us' };
const words = (t) => (t.toLowerCase().match(/[\p{L}\p{N}]+(?:['.,][\p{L}\p{N}]+)*/gu) || []).flatMap((w) => (LONG[w] || w).split(' '));

/** For each word of `a`, true if it is still there, in order, in `b`. */
function kept(a, b) {
  const best = Array.from({ length: a.length + 1 }, () => new Array(b.length + 1).fill(0));
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) best[i][j] = a[i] === b[j] ? best[i + 1][j + 1] + 1 : Math.max(best[i + 1][j], best[i][j + 1]);
  }
  const out = a.map(() => false);
  for (let i = 0, j = 0; i < a.length && j < b.length;) {
    if (a[i] === b[j]) {
      out[i++] = true;
      j++;
    } else if (best[i + 1][j] >= best[i][j + 1]) i++;
    else j++;
  }
  return out;
}

const none = new Set();
const dir = mkdtempSync(join(tmpdir(), 'notes-'));
let low = false;
for (const name of ['practice', 'final']) {
  const notes = readFileSync(new URL(`notes/${name}.txt`, import.meta.url), 'utf8').trim().split(/\r?\n/);
  const typed = notes.map((n) => n.replace(/\{([^|]*)\|[^}]*\}/g, '$1')).map((t) => {
    const clear = applyEdits(t, [], scan(t, 0, t.length, none), 0).text;
    return applyEdits(clear, [], likely(clear, none), 0).text;
  });
  const file = join(dir, name);
  writeFileSync(file, `${typed.join('\n')}\n`);
  const out = execFileSync('cargo', ['run', '-q', '--locked', '--release', '-p', 'engine', '--example', 'try_correct', '--', process.argv[2], file], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] });
  const fixed = out.split(/\r?\n/).filter((l) => l.startsWith('> ')).map((l) => l.slice(2).replace(/ \[[\d.]+s\]$/, ''));
  let mistakes = 0, right = 0, harmed = 0;
  const missed = [];
  notes.forEach((n, i) => {
    const want = [], spans = [];
    for (const [, from, to, plain] of n.matchAll(/\{([^|]*)\|([^}]*)\}|([^{]+)/g)) {
      const now = words(plain ?? to.split('/')[0]);
      if (plain === undefined && words(from).join(' ') !== now.join(' ')) spans.push([want.length, want.length + now.length, `${from} > ${to}`]);
      want.push(...now);
    }
    const ok = kept(want, words(fixed[i]));
    for (const [s, e, what] of spans) {
      mistakes++;
      if (ok.slice(s, e).every(Boolean)) right++;
      else missed.push(what);
    }
    harmed += ok.filter((k, at) => !k && !spans.some(([s, e]) => at >= s && at < e)).length;
  });
  const share = Math.round((100 * right) / mistakes);
  console.log(`${name}: ${right} of ${mistakes} mistakes fixed (${share}%), ${harmed} right words harmed\n  missed: ${missed.join(', ')}`);
  if (share < 75 || harmed > 3) low = true;
}
if (low) {
  console.error('Correct note has got worse.');
  process.exitCode = 1;
}
