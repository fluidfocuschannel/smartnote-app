// Everything that works on the words alone, with no window or files involved,
// so that `node --test` can run it.

// Typos with only one sensible reading. "@" stands for a space.
const PAIRS = `
teh the,hte the,adn and,nad and,recieved received,recieve receive,
recieving receiving,tommorow tomorrow,tommorrow tomorrow,tomorow tomorrow,
definately definitely,definitly definitely,suplier supplier,supplyer supplier,
befor before,beleive believe,adress address,addres address,seperate separate,
seperately separately,occured occurred,untill until,wich which,becuase because,
becasue because,beacuse because,thier their,freind friend,freinds friends,
wierd weird,calender calendar,goverment government,neccessary necessary,
necesary necessary,accomodation accommodation,acommodation accommodation,
buisness business,bussiness business,documets documents,docment document,
meetting meeting,meting meeting,remeber remember,rember remember,reminde remind,
shedule schedule,schedual schedule,realy really,basicly basically,finaly finally,
usefull useful,sucess success,succesful successful,successfull successful,
quantitiy quantity,quanity quantity,recipt receipt,reciept receipt,
grocerys groceries,vegtables vegetables,vegitables vegetables,tomatos tomatoes,
potatos potatoes,medecine medicine,medcine medicine,apointment appointment,
appoinment appointment,restaraunt restaurant,resturant restaurant,
enviroment environment,knowlege knowledge,langauge language,grammer grammar,
speling spelling,mispell misspell,writting writing,comming coming,begining beginning,
diffrent different,intresting interesting,intrested interested,probaly probably,
actualy actually,problme problem,peopel people,alot a@lot,thankyou thank@you,
dont don't,doesnt doesn't,didnt didn't,cant can't,wont won't,isnt isn't,wasnt wasn't,
arent aren't,havent haven't,hasnt hasn't,couldnt couldn't,shouldnt shouldn't,
wouldnt wouldn't,im I'm,ive I've,i I,i'm I'm,i'll I'll,i've I've,i'd I'd,
nigths nights,nite night,delivary delivery,delivry delivery,payement payment,
pyment payment,ammount amount,amout amount,numbr number,mesage message,
messsage message,emial email,tody today,yestarday yesterday,wensday Wednesday,
wednsday Wednesday,febuary February,noticable noticeable,maintainance maintenance,
maintenence maintenance,independant independent,arguement argument,
existance existence,posible possible,imposible impossible,importent important,
importnat important,guarentee guarantee,garantee guarantee,lisence licence,
tranfer transfer,trasnfer transfer,transfered transferred,refered referred,
prefered preferred,explaination explanation,pronounciation pronunciation,
discription description,recomend recommend,reccomend recommend,comittee committee,
embarass embarrass,happend happened,happended happened,forword forward,
foward forward,abotu about,aboout about,waht what,taht that,thsi this,whcih which,
wiht with,thats that's,shes she's,hes he's,theyre they're,youre you're,whats what's,theyll they'll,youll you'll,weve we've,youve you've,theyve they've,itll it'll,
informations information,equipments equipment,furnitures furniture,
luggages luggage,childrens children,
woud would,wud would,wuld would,shoud should,shuld should,coud could,cud could,
wher where,becase because,becaus because,somthing something,evry every,
tomorow tomorrow,plese please,frend friend,grosseries groceries,
grosery grocery,hungri hungry,buyed bought,goed went,sended sent,payed paid,
iam I'm,ihave I@have,iwill I@will,yu you,yuo you,tonite tonight,eated ate,comed came,
sayed said,telled told,taked took,gived gave,maked made,runned ran,writed wrote,
speaked spoke,teached taught,thinked thought,catched caught,sleeped slept,
keeped kept,feeled felt,finded found,bringed brought,drived drove,selled sold`;
const DICT = new Map(PAIRS.replace(/\n/g, '').split(',').map((p) => {
  const i = p.indexOf(' ');
  return [p.slice(0, i), p.slice(i + 1).replace(/@/g, ' ')];
}));
// "march" and "may" are left out, as both are ordinary words too.
for (const d of 'monday tuesday wednesday thursday friday saturday sunday january february april june july august september october november december'.split(' ')) {
  DICT.set(d, d[0].toUpperCase() + d.slice(1));
}

// Words that never rightly come twice. "Come in in the morning" is fine.
const REPEATS = new Set('the and a an to of for we at with be are was i you'.split(' '));
const LETTER = /[A-Za-z']/;
const JOINED = /[\p{L}\p{N}@/\\_#&.]/u;

const upper = (w) => w[0].toUpperCase() + w.slice(1);
function like(typed, word) {
  if (typed.length > 1 && typed === typed.toUpperCase()) return word.toUpperCase();
  return /^[A-Z]/.test(typed) ? upper(word) : word;
}

const SHORT = 'etc no nos rs mr mrs ms dr st vs approx dept eg ie ltd inc co corp kg g gm km cm mm ml l lb oz min mins max hr hrs sec pkt pkts qty tel ext fig vol prof incl misc est govt jan feb mar apr jun jul aug sep sept oct nov dec mon tue tues wed thu thurs fri'.replace(/ /g, '|');
const ENDS_SHORT = new RegExp(`(?:\\b(?:${SHORT})|\\.|(?:^|[\\s.(])[a-z])\\.\\s+$`, 'i');

/** True when a sentence or a line starts straight after this text. */
function startsSentence(before) {
  if (/(^|\n)[ \t]*(?:[-*•] )?$/.test(before)) return true;
  if (!/[.!?] +$/.test(before)) return false;
  return !ENDS_SHORT.test(before);
}

/** Certain fixes for the words that end between a and b. */
export function scan(text, a, b, skip) {
  const out = [];
  const re = /[A-Za-z][A-Za-z']*/g;
  re.lastIndex = Math.max(0, a - 60);
  while (re.lastIndex > 0 && LETTER.test(text[re.lastIndex - 1])) re.lastIndex--;
  let m, prev = null;
  while ((m = re.exec(text))) {
    const w = m[0], s = m.index, e = s + w.length, low = w.toLowerCase();
    if (e >= b) break;
    const next = text[e] || '';
    // Part of an address, a code or a word in another script.
    const joined = (s > 0 && JOINED.test(text[s - 1])) || (next !== '.' && JOINED.test(next))
      || (next === '.' && /[\p{L}\p{N}]/u.test(text[e + 1] || ''));
    if (e >= a && !joined && !skip.has(low)) {
      let to = w, at = s, quiet = false;
      const known = DICT.get(low);
      // "i." and "i)" are usually "i.e." or a list number.
      if (known && w !== 'IM' && !(low === 'i' && /[.)]/.test(next))) to = like(w, known);
      if (prev && prev.low === low && REPEATS.has(low) && (w === low || low === 'i') && /^ +$/.test(text.slice(prev.e, s)) && !skip.has(`${low} ${low}`)) {
        at = prev.s;
        to = prev.w;
      }
      const canRise = /^[a-z]+(?:'[a-z]+)?$/.test(w) && !/^(?:https?|www)$/.test(low) && !(w.length === 1 && /[.)]/.test(next));
      if (canRise && /^[a-z]/.test(to) && startsSentence(text.slice(0, at))) {
        quiet = to === w && at === s;
        to = upper(to);
      }
      const from = text.slice(at, e);
      if (to !== from) {
        if (out.length && out[out.length - 1].e > at) out.pop();
        out.push({ s: at, e, from, to, quiet });
      }
    }
    prev = { w, low, s, e };
  }
  return out;
}

const PAST = { go: 'went', come: 'came', see: 'saw', buy: 'bought', get: 'got', take: 'took', eat: 'ate', meet: 'met', give: 'gave', make: 'made', send: 'sent', tell: 'told', speak: 'spoke', write: 'wrote', pay: 'paid', leave: 'left' };
const VERBS = Object.keys(PAST).join('|');
// Likely mistakes that Harper misses. Each has the words before the mistake,
// the mistake, and what it should be. The last part, if any, is what must not
// come just before.
const RULES = [
  [/()\b(there)(?= (?:office|house|home|car|team|shop|address|number|name|bill|invoice)\b)/gi, () => 'their', /\b(?:is|are|was|were|if|be|not|when|because)\s$/i],
  [/()\b(their)(?= (?:going|coming|not|here|waiting)\b)/gi, () => "they're"],
  [/()\b(its)(?= (?:a|an|the|not|too)\b)/gi, () => "it's"],
  [/()\b(your)(?= welcome\b(?! (?:e?mail|message|pack|letter|note|party|speech|gift|drink|kit)))/gi, () => "you're"],
  [/()\b(advice)(?= (?:me|him|us|them)\b)/gi, () => 'advise'],
  [new RegExp(`(\\b(?:yesterday|last (?:night|week|month|year)),? (?:i|we|they|he|she|you) )(${VERBS})\\b`, 'gi'), (w) => PAST[w]],
  [new RegExp(`((?:^|[.!?\\n] ?)(?:i|we|they) )(${VERBS.replace('see|', '')})(?= [^.!?\\n]{0,40}\\b(?:yesterday|last (?:night|week|month|year))\\b)`, 'gi'), (w) => PAST[w]],
  [/(\bi )(am having)(?= (?:an?|one|two|three|four|five|\d+|some) (?:elder |younger )?(?:brother|sister|son|daughter|child|kid|doubt))/gi, () => 'have'],
  [/(\b(?:two|three|four|five|six|[2-9]|\d\d+) (?:elder |younger )?)(brother|sister|friend|son|daughter|ticket|boy|girl|room|bag|packet|bottle|hour|day|week|month|year)(?=\s*(?:[.,;!?\n]|$)| (?:and|or|are|were|have|had|who|will|came|to|for|from|in|at|with|by|on|before|after|as)\b)/gi, (w) => `${w}s`],
  [/()\b(since)(?= (?:(?:the )?(?:last|past) )?(?:an?|one|two|three|four|five|six|seven|eight|nine|ten|\d+|many|few) (?:hour|day|week|month|year)s?\b(?! (?:ago|back)))/gi, () => 'for'],
  [/()\b(less)(?= (?:people|children|friends|items|days|cars)\b)/gi, () => 'fewer'],
  [/(\blook(?:ing)? forward to )(meet|see|hear|visit|talk)\b/gi, (w) => `${w}ing`],
];

/** Likely mistakes to ask about. */
export function likely(text, skip) {
  const out = [];
  for (const [re, fix, unless] of RULES) {
    for (const m of text.matchAll(re)) {
      const s = m.index + m[1].length, from = m[2];
      if (skip.has(from.toLowerCase()) || unless?.test(text.slice(0, s))) continue;
      out.push({ s, e: s + from.length, from, to: like(from, fix(from.toLowerCase())) });
    }
  }
  return out;
}

export const overlap = (a, b) => a.s < b.e && b.s < a.e;

/** Everything to ask about, in order, with no two on the same words. */
export function toAsk(text, findings, skip) {
  const out = [];
  for (const f of likely(text, skip).concat(findings)) {
    if (skip.has(f.from.toLowerCase()) || text.slice(f.s, f.e) !== f.from) continue;
    if (!out.some((o) => overlap(o, f))) out.push({ ...f, id: `c${f.s}` });
  }
  return out.sort((a, b) => a.s - b.s);
}

/** Moves marks along when text before them changes, and drops those inside it. */
export function shift(marks, s, oldLen, newLen) {
  return marks
    .filter((f) => f.e <= s || f.s >= s + oldLen)
    .map((f) => (f.s >= s + oldLen ? { ...f, s: f.s + newLen - oldLen, e: f.e + newLen - oldLen } : f));
}

/** The one stretch that differs between two versions of the text. */
export function difference(old, now, caret) {
  const max = Math.min(old.length, now.length);
  // The caret tells which of two equal letters was typed.
  const limit = Math.min(max, Math.max(0, now.length > old.length ? caret - (now.length - old.length) : caret));
  let p = 0;
  while (p < limit && old[p] === now[p]) p++;
  let q = 0;
  while (q < max - p && old[old.length - 1 - q] === now[now.length - 1 - q]) q++;
  return { at: p, gone: old.length - q - p, added: now.slice(p, now.length - q) };
}

let made = 0;
/** Puts edits into the text, keeping marks and caret in the right place. */
export function applyEdits(text, fixes, edits, caret) {
  for (const d of [...edits].sort((a, b) => b.s - a.s)) {
    text = text.slice(0, d.s) + d.to + text.slice(d.e);
    fixes = shift(fixes, d.s, d.e - d.s, d.to.length);
    fixes.push({ id: `f${Date.now().toString(36)}${made++}`, s: d.s, e: d.s + d.to.length, from: d.from, to: d.to, quiet: !!d.quiet });
    if (caret >= d.e) caret += d.to.length - (d.e - d.s);
    else if (caret > d.s) caret = d.s + d.to.length;
  }
  fixes.sort((a, b) => a.s - b.s);
  return { text, fixes, caret };
}

/**
 * The sentences of a note, without list marks. `done` is true for one that has
 * its end mark, or a new line after it.
 */
export function sentences(text) {
  const out = [];
  for (const line of text.matchAll(/[^\n]+/g)) {
    const lead = line[0].match(/^\s*(?:(?:[-*•]|\d+[.)])\s+)?/)[0].length;
    const ended = line.index + line[0].length < text.length;
    let from = lead;
    const add = (to) => {
      const piece = line[0].slice(from, to), s = line.index + from + piece.length - piece.trimStart().length;
      const e = line.index + from + piece.trimEnd().length;
      from = to;
      if (e > s) out.push({ s, e, text: text.slice(s, e), done: ended || /[.!?]$/.test(piece.trimEnd()) });
    };
    for (const m of line[0].matchAll(/[.!?]+\s+/g)) {
      const end = m.index + m[0].length;
      if (m.index >= from && !ENDS_SHORT.test(line[0].slice(0, end))) add(end);
    }
    add(line[0].length);
  }
  return out;
}

/** The changes worth showing in a sentence: not those to commas and stops only. */
export function betterWords(old, now) {
  const bare = (t) => (t.match(/[\p{L}\p{N}']+/gu) || []).join(' ');
  return wordEdits(old, now).filter((d) => bare(d.from) !== bare(d.to));
}

/** What changed between two versions of a note, as edits for `applyEdits`. */
export function wordEdits(old, now) {
  const cut = (t) => t.match(/[\p{L}\p{N}\p{M}]+(?:['’][\p{L}\p{N}]+)*|\s|[^\p{L}\p{N}\p{M}\s]/gu) || [];
  const isWord = (w) => /[\p{L}\p{N}]/u.test(w);
  const a = cut(old), b = cut(now);
  let head = 0, tail = 0;
  while (head < a.length && head < b.length && a[head] === b[head]) head++;
  while (tail < Math.min(a.length, b.length) - head && a[a.length - 1 - tail] === b[b.length - 1 - tail]) tail++;
  const n = a.length - head - tail, m = b.length - head - tail;
  // best[i][j] is how many pieces still match from a[head + i] and b[head + j].
  const best = Array.from({ length: n + 1 }, () => new Uint16Array(m + 1));
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      best[i][j] = a[head + i] === b[head + j] ? best[i + 1][j + 1] + 1 : Math.max(best[i + 1][j], best[i][j + 1]);
    }
  }
  const runs = []; // [a from, a to, b from, b to]
  let i = 0, j = 0;
  while (i < n || j < m) {
    if (i < n && j < m && a[head + i] === b[head + j]) {
      i++;
      j++;
      continue;
    }
    const last = runs[runs.length - 1];
    const run = last && last[1] === head + i && last[3] === head + j ? last : [head + i, head + i, head + j, head + j];
    if (run !== last) runs.push(run);
    if (j >= m || (i < n && best[i + 1][j] >= best[i][j + 1])) run[1] = head + ++i;
    else run[3] = head + ++j;
  }
  // A change needs a word on both sides, or there is nothing to click on.
  const out = [];
  for (const run of runs) {
    const empty = () => !a.slice(run[0], run[1]).some(isWord) || !b.slice(run[2], run[3]).some(isWord);
    while (empty() && run[0] > 0 && a[run[0] - 1] !== '\n' && a[run[0] - 1] === b[run[2] - 1]) {
      run[0]--;
      run[2]--;
    }
    while (empty() && run[1] < a.length && a[run[1]] === b[run[3]]) {
      run[1]++;
      run[3]++;
    }
    const last = out[out.length - 1];
    if (last && run[0] <= last[1]) {
      last[1] = Math.max(last[1], run[1]);
      last[3] = Math.max(last[3], run[3]);
    } else out.push(run);
  }
  const place = (list, k) => list.slice(0, k).join('').length;
  return out.map(([s, e, x, y]) => ({ s: place(a, s), e: place(a, e), from: a.slice(s, e).join(''), to: b.slice(x, y).join('') }));
}

const NUMBERS = 'zero one two three four five six seven eight nine ten eleven twelve'.split(' ');
const TIMES = { once: '1', twice: '2', thrice: '3' };
const DATES = /^(?:mon|tues|wednes|thurs|fri|satur|sun)day$|^(?:january|february|april|june|july|august|september|october|november|december)$/i;
const plainNumbers = (t) => t.replace(/(\d),(?=\d)/g, '$1');
const parts = (n) => n.split(/\D/).map((d) => d.replace(/^0+(?=\d)/, ''));

/**
 * Numbers, dates and names in an answer that its note never mentions. A small
 * model sometimes makes these up, and they are the costly ones to get wrong.
 */
export function notInNote(answer, note) {
  const words = new Set((note.toLowerCase().match(/[\p{L}]+/gu) || []));
  note = plainNumbers(note);
  answer = plainNumbers(answer);
  const digits = new Set((note.match(/\d+/g) || []).flatMap(parts));
  const whole = new Set((note.match(/\d+[.:]\d+/g) || []).map((n) => parts(n).join(':')));
  NUMBERS.forEach((w, n) => {
    if (words.has(w)) digits.add(String(n));
  });
  const out = [];
  const add = (w) => {
    if (!out.includes(w)) out.push(w);
  };
  for (const m of answer.matchAll(/\d+(?:[.,:/]\d+)*|\p{L}+/gu)) {
    const w = m[0], low = w.toLowerCase();
    if (/^\d/.test(w)) {
      // 6.40 and 6:40 are the same time, and 6:00 is the same as 6.
      const clock = /^\d+[.:]\d+$/.test(w), ps = parts(w);
      const ok = clock ? whole.has(ps.join(':')) || (/\D00$/.test(w) && digits.has(ps[0])) : ps.every((d) => digits.has(d));
      if (!ok) add(w);
    } else if (words.has(low)) {
      continue;
    } else if (TIMES[low]) {
      add(w);
    } else if (NUMBERS.indexOf(low) > 1) {
      if (!digits.has(String(NUMBERS.indexOf(low)))) add(w);
    } else if (DATES.test(w)) {
      if (![3, 4, 5].some((n) => words.has(low.slice(0, n)))) add(w);
    } else if (/^\p{Lu}\p{Ll}+$/u.test(w) && !/(?:^|[.!?:]\s+|\n\s*(?:- )?|^- )$/.test(answer.slice(0, m.index))) {
      add(w);
    }
  }
  return out;
}

const SMALL = new Set('a an the is are was were be do does did i we you he she it they my our your his her their to of in on at for from by with and or not what when where who whom whose which why how much many now need should can will would have has had this that there any me us them about tell'.split(' '));
const stem = (w) => w.replace(/(?:ing|ed|es|s|e)$/, '');
const content = (t) => new Set((t.toLowerCase().match(/[\p{L}\p{N}]+/gu) || []).filter((w) => !SMALL.has(w)).map((w) => (w.length > 4 ? stem(w) : w)));

/** The lines of the note that share the most words with a question. */
export function linesAbout(question, note) {
  const asked = content(question);
  const lines = note.replace(/[.!?]\s+/g, (m, i) => (ENDS_SHORT.test(note.slice(0, i) + m) ? m : `${m[0]}\n`)).split(/\n+/).map((l) => l.replace(/^[-*•]\s*/, '').trim()).filter(Boolean);
  const scored = lines.map((line) => [[...content(line)].filter((w) => asked.has(w)).length, line]);
  const best = Math.max(0, ...scored.map(([n]) => n));
  return best ? scored.filter(([n]) => n === best).slice(0, 2).map(([, line]) => line) : [];
}

export const title = (text) => (text.split('\n').find((l) => l.trim()) || 'New note').trim().slice(0, 120);

export function when(time, now = Date.now()) {
  const day = (t) => new Date(t).setHours(0, 0, 0, 0);
  const ago = Math.round((day(now) - day(time)) / 864e5);
  const date = new Date(time);
  if (ago <= 0) return 'Today';
  if (ago === 1) return 'Yesterday';
  if (ago < 7) return date.toLocaleDateString('en-GB', { weekday: 'long' });
  const sameYear = date.getFullYear() === new Date(now).getFullYear();
  return date.toLocaleDateString('en-GB', { day: 'numeric', month: 'long', ...(sameYear ? {} : { year: 'numeric' }) });
}
