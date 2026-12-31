import test from 'node:test';
import assert from 'node:assert/strict';
import { betterWords, sentences, applyEdits, difference, likely, linesAbout, notInNote, scan, shift, title, toAsk, when, wordEdits } from '../ui/text.js';

const none = new Set();
const fixed = (t, skip = none) => applyEdits(t, [], scan(t, 0, t.length, skip), 0).text;
const asked = (t) => likely(t, none).map((f) => `${f.from}>${f.to}`);

/** Types text one key at a time, the way the window does. */
function type(keys, skip = none) {
  let text = '', fixes = [];
  for (const k of keys) {
    const now = text + k;
    const d = difference(text, now, now.length);
    fixes = shift(fixes, d.at, d.gone, d.added.length);
    const r = applyEdits(now, fixes, /[A-Za-z']/.test(k) ? [] : scan(now, d.at, d.at + 1, skip), now.length);
    assert.equal(r.caret, r.text.length);
    ({ text, fixes } = r);
  }
  for (const f of fixes) assert.equal(text.slice(f.s, f.e), f.to);
  return text;
}

test('fixes clear typos as you type', () => {
  assert.equal(type('i recieved teh parcel tommorow '), 'I received the parcel tomorrow ');
  assert.equal(type('Teh meeting is on monday. bring alot of pens\nmilk and and bread '), 'The meeting is on Monday. Bring a lot of pens\nMilk and bread ');
  assert.equal(type("im sure he dont know. thankyou! "), "I'm sure he don't know. Thank you! ");
});

test('leaves the word being typed alone until it is finished', () => {
  assert.equal(fixed('see teh'), 'See teh');
  assert.equal(type('- milk'), '- milk');
  assert.equal(type('- milk\n'), '- Milk\n');
});

test('leaves names, codes, addresses and other scripts alone', () => {
  for (const t of ['Ask Priya and Anil about Koramangala ', 'Mail teh@adress.com or www.adress.com/teh now ', 'Use teh_file and #adress here ', 'The iPhone is here ', 'नमस्ते teh1 5im ']) {
    assert.equal(type(t), t);
  }
  assert.equal(type('ravi@example.com is new '), 'ravi@example.com is new ');
  assert.equal(type('www.example.com is new '), 'www.example.com is new ');
});

test('does not start a sentence after a short form', () => {
  for (const t of ['Pay Rs. two hundred ', 'See Dr. rao at 6 a.m. in town ', 'Fruit, e.g. apples ', 'Fruit, i.e. apples ', 'About approx. ten ']) {
    assert.equal(type(t), t);
  }
});

test('"could of course" is not touched', () => {
  assert.equal(type('We could of course go '), 'We could of course go ');
});

test('words the person kept are not changed', () => {
  assert.equal(type('See teh cat and and dog ', new Set(['teh', 'and and'])), 'See teh cat and and dog ');
});

test('asks about likely mistakes', () => {
  assert.deepEqual(asked('We can meet at there office. Their coming. Its a pity.'), ["there>their", "Their>They're", "Its>It's"]);
  assert.deepEqual(asked('Your welcome! Please advice me.'), ["Your>You're", 'advice>advise']);
  assert.deepEqual(asked('Yesterday I go to the bank. We meet him last week.'), ['go>went', 'meet>met']);
  assert.deepEqual(asked('I am having two brother'), ['am having>have', 'brother>brothers']);
  assert.deepEqual(asked('I look forward to meet you'), ['meet>meeting']);
});

test('does not ask about correct writing', () => {
  for (const t of ['There is an office. I went there. Their office is here.', 'Its colour is red.', 'Your welcome email came. Take the advice.', 'I go to the bank every day. Yesterday I went.', 'I am having lunch. Two brothers came. The two friends’ house.', 'I look forward to meeting you. We have less time.']) {
    assert.deepEqual(asked(t), [], t);
  }
});

test('one question per place, and only where the text still matches', () => {
  const t = 'there office is far';
  const engine = [{ s: 0, e: 5, from: 'there', to: 'their' }, { s: 6, e: 12, from: 'gone', to: 'x' }];
  assert.deepEqual(toAsk(t, engine, none).map((f) => f.from), ['there']);
  assert.deepEqual(toAsk(t, engine, new Set(['there'])), []);
});

test('finds what changed, also between equal letters', () => {
  assert.deepEqual(difference('aa', 'aaa', 1), { at: 0, gone: 0, added: 'a' });
  assert.deepEqual(difference('one two', 'one', 3), { at: 3, gone: 4, added: '' });
  assert.deepEqual(difference('one two', 'one 2 two', 6), { at: 4, gone: 0, added: '2 ' });
  assert.deepEqual(difference('abc', 'xyz', 3), { at: 0, gone: 3, added: 'xyz' });
});

test('marks and caret follow an edit in the middle', () => {
  const r = applyEdits('a teh b teh c', [], [{ s: 2, e: 5, from: 'teh', to: 'the' }, { s: 8, e: 11, from: 'teh', to: 'them' }], 13);
  assert.equal(r.text, 'a the b them c');
  assert.equal(r.caret, 14);
  assert.deepEqual(shift(r.fixes, 0, 1, 3).map((f) => f.s), [4, 10]);
  assert.deepEqual(shift(r.fixes, 3, 1, 1).map((f) => f.s), [8]);
});

test('flags invented numbers, dates and names in an answer', () => {
  const note = 'Dr. Rao changed the tablet from 5 mg to 10 mg, once a day after breakfast. Walk 20 minutes. Blood test on Saturday. Train at 6.40. Buy two books.';
  assert.deepEqual(notInNote('Take 10 mg twice a day.', note), ['twice']);
  assert.deepEqual(notInNote('The hotel phone number is 9876543210.', note), ['9876543210']);
  assert.deepEqual(notInNote('Rao said to walk 20 minutes. The train is at 6:40. Buy 2 books on Saturday.', note), []);
  assert.deepEqual(notInNote('- See Doctor Mehta\n- Test on Friday', note), ['Doctor', 'Mehta', 'Friday']);
  assert.deepEqual(notInNote('- Walk twenty\n- Eat breakfast\nPlease rest.', note), []);
});

test('finds the lines a question is about', () => {
  const note = 'Team meeting\n\nRavi moved the launch to 3 April. Kavita will write the job post this week.\n- Bring lunch';
  assert.deepEqual(linesAbout('Who is writing the job post?', note), ['Kavita will write the job post this week.']);
  assert.deepEqual(linesAbout('What do I need to do?', note), []);
});

test('names and dates notes in the list', () => {
  assert.equal(title('\n  \n Shopping \nMilk'), 'Shopping');
  assert.equal(title(''), 'New note');
  const now = new Date(2026, 11, 31, 9).getTime();
  assert.equal(when(new Date(2026, 11, 31, 1).getTime(), now), 'Today');
  assert.equal(when(new Date(2026, 11, 30, 23).getTime(), now), 'Yesterday');
  assert.equal(when(new Date(2026, 11, 28).getTime(), now), 'Monday');
  assert.equal(when(new Date(2026, 10, 2).getTime(), now), '2 November');
  assert.equal(when(new Date(2025, 10, 2).getTime(), now), '2 November 2025');
});

test('keeps capitals the way they were typed', () => {
  for (const t of ['MEETING ON MONDAY ', 'SALE IN AUGUST ', 'Send me an IM later ', 'Ask IT it is down ', 'Will will call back ', 'Come in in the morning ', 'Log on on Monday ']) {
    assert.equal(type(t), t);
  }
  assert.equal(type('I CANT COME '), "I CAN'T COME ");
});

test('short forms and dots do not start a sentence', () => {
  for (const t of ['Well... maybe ', 'Acme Ltd. was paid ', 'Buy 2 kg. sugar and 1 pkt. tea ', 'A 5 min. walk ', 'On 5 Jan. we met ']) {
    assert.equal(type(t), t);
  }
});

test('does not ask about more correct writing', () => {
  for (const t of ['Is there home delivery? Is there office space?', 'I see you were sick last week.', 'I got 3 friend requests and 2 ticket numbers.', 'I look forward to work tomorrow.', 'Its very existence is odd.']) {
    assert.deepEqual(asked(t), [], t);
  }
});

test('numbers, times and short dates count as the same when they are', () => {
  assert.deepEqual(notInNote('Rent is 5,000 on Monday, 5 January at 6:00.', 'rent 5000 mon 5 jan 6 pm'), []);
  assert.deepEqual(notInNote('Rent is 5000.', 'Rent is 5,000'), []);
  assert.deepEqual(notInNote('Pressure was 150/90.', 'It was 150 over 90'), []);
  assert.deepEqual(notInNote('Meet at 10:40.', 'Train 6.40, room 10'), ['10:40']);
});

test('quotes whole lines past a short form', () => {
  assert.deepEqual(linesAbout('How much is the rent?', 'Rent is Rs. 500. Call home.'), ['Rent is Rs. 500.']);
  assert.deepEqual(linesAbout('When do I meet Dr. Rao?', 'Meet Dr. Rao at 5. Buy milk.'), ['Meet Dr. Rao at 5.']);
});

test('a long note is quick to scan', () => {
  const t = 'Ravi recieved teh parcel and will call back. '.repeat(400);
  const start = performance.now();
  scan(t, 0, t.length, none);
  likely(t, none);
  assert.ok(performance.now() - start < 500);
});

test('shows what a correction changed, and nothing else', () => {
  const changes = (a, b) => wordEdits(a, b).map((e) => `${e.from} > ${e.to}`);
  assert.deepEqual(changes('He have to pay my rnt early', 'He has to pay my rent early.'), ['have > has', 'rnt > rent', 'early > early.']);
  assert.deepEqual(changes('Went to bank. ', 'Went to the bank. '), ['to  > to the ']);
  assert.deepEqual(changes('The same note.', 'The same note.'), []);
  const words = ['a', 'pay', 'the', ' ', ' ', ' ', '\n', '.', ',', "don't", '6.40', '😀', 'नमस्ते'];
  let seed = 7;
  const pick = () => words[(seed = (seed * 16807) % 2147483647) % words.length];
  for (let n = 0; n < 400; n++) {
    const a = Array.from({ length: n % 23 }, pick).join(''), b = Array.from({ length: (n * 7) % 19 }, pick).join('');
    const edits = wordEdits(a, b);
    assert.equal(applyEdits(a, [], edits, 0).text, b, JSON.stringify([a, b]));
    for (const e of edits) assert.equal(a.slice(e.s, e.e), e.from);
  }
});

test('asks about "since" with a length of time', () => {
  assert.deepEqual(asked('I have worked here since five years.'), ['since>for']);
  assert.deepEqual(asked('I have worked here since 2019, or since a year ago, or since Monday.'), []);
});

test('cuts a note into sentences, and knows which are finished', () => {
  const t = 'Shopping list\n- Buy 2 kg. rice today. Call Dr. Rao!\n1. Bread\nI am going to';
  const got = sentences(t);
  assert.deepEqual(got.map((x) => [x.text, x.done]), [['Shopping list', true], ['Buy 2 kg. rice today.', true], ['Call Dr. Rao!', true], ['Bread', true], ['I am going to', false]]);
  for (const x of got) assert.equal(t.slice(x.s, x.e), x.text);
});

test('a change to commas and stops alone is not worth suggesting', () => {
  assert.deepEqual(betterWords('I was late but he waited', 'I was late, but he waited.'), []);
  assert.deepEqual(betterWords('I catch a tran but he waited', 'I catch a train, but he waited.').map((x) => x.to), ['train,']);
});
