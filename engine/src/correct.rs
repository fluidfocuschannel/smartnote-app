//! Corrects a whole note and keeps everything it says.
//!
//! SmolLM2 rewrites one sentence at a time, and is never taken at its word:
//! its version is compared with what was typed, and only small grammar changes
//! are used. A dropped fact, a new word or a changed number stays as typed.
use crate::check::{Checker, Finding};
use crate::context::{self, Settled};
use crate::llm::{Llm, Turn};
use crate::spell;

/// Forms of one word, a group on each line. After the empty line come words that
/// are often mixed up.
const FORMS: &str = include_str!("forms.txt");
/// Words that sound alike, a group on each line.
const HOMOPHONES: &str = include_str!("homophones.txt");
/// Small words that may be put in or taken out to make a sentence right.
const ADD: &str =
    "a an the to of in on at for and so is are was were am be been has have had do does did";
const DROP: &str =
    "a an the to of in on at for about is are was were am be been has have had do does did";
const PLACES: &str = "to of in on at for from with by since until before after under over";
const SHORT: &str = "rs mr ms dr st vs eg ie kg km cm mm ml oz lb etc approx";
const NOTS: &str = "not no never nothing nobody none without cannot neither nor";

/// How much more natural another form of a word must sound to be used.
const LEAD: f32 = 4.0;
/// A verb likelier than this is taken to have the right form.
const EXPECTED: f32 = -2.5;
/// A word less likely than this is looked at again.
const ODD: f32 = -7.0;
/// The same for a word with a twin that sounds alike.
const ODD_TWIN: f32 = -4.0;
/// How far another real word may be, and how much better it must sound.
const NEAR: f32 = 1.3;
const WRONG_LEAD: f32 = 4.0;
/// Words that say who, how many or when, which are never swapped for others.
const FIXED: &str = "he she him her his hers one two three four five six seven eight nine ten eleven twelve hundred thousand lakh crore am pm monday tuesday wednesday thursday friday saturday sunday january february april june july august september october november december";
/// Longest note to correct, in characters: about four pages.
pub const MAX_NOTE: usize = 9000;
/// Longest sentence to send, in characters.
const MAX_SENTENCE: usize = 600;

fn examples() -> Vec<Turn> {
    let mut turns: Vec<Turn> = vec![(
        "system",
        "You correct spelling and grammar. Keep every word and fact that is already right. Reply with only the corrected text.".into(),
    )];
    for (typed, right) in [
        (
            "i goed to shop and buyed 3 pen for Asha.",
            "I went to the shop and bought 3 pens for Asha.",
        ),
        (
            "The class is at 4 pm on Monday, bring your laptop.",
            "The class is at 4 pm on Monday, bring your laptop.",
        ),
        (
            "We was tired so we didnt walked home because it are far",
            "We were tired, so we didn't walk home because it is far.",
        ),
    ] {
        turns.push(("user", typed.into()));
        turns.push(("assistant", right.into()));
    }
    turns
}

/// Corrects the spelling of a note, as far as its sentences make it clear.
pub fn spelling(
    checker: &mut Checker,
    llm: &Llm,
    settled: &mut Settled,
    note: &str,
    my_words: &[String],
    mut go_on: impl FnMut() -> bool,
) -> Result<String, String> {
    let found = context::check(checker, llm, settled, note, my_words, |_, _| go_on())?;
    let mut units: Vec<u16> = note.encode_utf16().collect();
    let split =
        |t: &str| -> Vec<String> { words(t).iter().map(|&(s, e)| plain(&t[s..e])).collect() };
    let fits =
        |f: &&Finding| f.sure || f.grammar && safe(&split(&f.from), &split(&f.to), None, true);
    for f in found.iter().rev().filter(fits) {
        units.splice(f.s..f.e, f.to.encode_utf16());
    }
    Ok(String::from_utf16_lossy(&units))
}

/// Corrects the grammar of a note whose spelling is already right. `before` is
/// what comes before it on the same line, only to be read. `on_step`
/// hears how many sentences are done, and returns false to stop.
pub fn grammar(
    llm: &Llm,
    before: &str,
    note: &str,
    mut on_step: impl FnMut(usize, usize) -> bool,
) -> Result<String, String> {
    let parts = parts(note);
    let total = parts.iter().filter(|p| p.kind != Part::Other).count();
    if total == 0 {
        return Ok(note.into());
    }
    let mut chat = llm.chat(&examples())?;
    let mut out = String::new();
    let mut done = 0;
    for part in parts {
        if part.kind == Part::Other {
            out += part.text;
            continue;
        }
        if !on_step(done, total) {
            return Err("stopped".into());
        }
        // The sentence before helps to tell what this one is about.
        let whole = format!("{before}{out}");
        let line = whole.rsplit('\n').next().unwrap_or("");
        let from = line.char_indices().rev().nth(200).map_or(0, |(i, _)| i);
        let mut now = wrong_words(llm, &line[from..], part.text)?;
        // A second look helps where only half of a change was safe to use.
        for _ in 0..2 {
            let reply = chat.reply(&now, now.len() / 2 + 40, 0, |_| on_step(done, total))?;
            let (next, refused) = merge(&now, &reply, part.kind == Part::Sentence);
            // SmolLM2 also gets things wrong, and can hear it when it does.
            let worse = next != now && {
                // A new full stop says nothing about the words before it.
                let end = next.trim_end_matches(char::is_alphanumeric);
                let end = if end.len() == next.len() && now.ends_with(char::is_alphanumeric) {
                    next.chars().last().map(String::from).unwrap_or_default()
                } else {
                    String::new()
                };
                let natural = llm.naturalness(&[format!("{now}{end}"), next.clone()])?;
                natural[1] < natural[0]
            };
            if worse {
                break;
            }
            let same = next == now;
            now = next;
            if same || !refused {
                break;
            }
        }
        out += &forms(llm, &now)?;
        done += 1;
    }
    Ok(out)
}

/// Finds real words that are the wrong ones, such as "by" for "buy". Only words
/// that surprise the model are looked at, and only everyday words that are
/// spelled much like them can take their place.
fn wrong_words(llm: &Llm, before: &str, sentence: &str) -> Result<String, String> {
    let list = words(sentence);
    let chances = llm.word_chances(before, sentence, &list)?;
    let mut text = sentence.to_string();
    let mut moved = 0isize;
    for (i, &(s, e)) in list.iter().enumerate() {
        let word = &sentence[s..e];
        let low = plain(word);
        let raised = word.starts_with(char::is_uppercase);
        let twins = HOMOPHONES
            .lines()
            .find(|line| is(line, &low))
            .unwrap_or_default();
        if chances[i] >= if twins.is_empty() { ODD } else { ODD_TWIN }
            || !word.chars().all(|c| c.is_ascii_alphabetic())
            || is(NOTS, &low)
            || is(FIXED, &low)
            || raised && i > 0
        {
            continue;
        }
        let mut options = spell::near(&low, NEAR);
        for twin in twins.split_whitespace().filter(|t| *t != low) {
            options.retain(|(_, w)| w != twin);
            options.push((0.5, twin.to_string()));
        }
        if options.is_empty() {
            continue;
        }
        let (from, to) = ((s as isize + moved) as usize, (e as isize + moved) as usize);
        let texts: Vec<String> = std::iter::once(&low)
            .chain(options.iter().map(|(_, w)| w))
            .map(|w| {
                let mut w = w.clone();
                if raised {
                    w[..1].make_ascii_uppercase();
                }
                format!("{before}{}{w}{}", &text[..from], &text[to..])
            })
            .collect();
        let natural = llm.naturalness(&texts)?;
        let score = |k: usize| natural[k + 1] - 2.0 * options[k].0;
        let best = (0..options.len())
            .max_by(|&a, &b| score(a).total_cmp(&score(b)))
            .unwrap_or(0);
        if score(best) - natural[0] > WRONG_LEAD && !is(NOTS, &options[best].1) {
            let next = texts[best + 1][before.len()..].to_string();
            moved += next.len() as isize - text.len() as isize;
            text = next;
        }
    }
    Ok(text)
}

/// Tries the other forms of each common verb, such as "have" and "has", and
/// uses one that sounds clearly better in the sentence.
fn forms(llm: &Llm, sentence: &str) -> Result<String, String> {
    let groups = FORMS.split("\n\n").next().unwrap_or("");
    let list = words(sentence);
    let chances = llm.word_chances("", sentence, &list)?;
    let mut text = sentence.to_string();
    // Changing a word moves the later ones, so go from the end.
    for (i, (s, e)) in list.into_iter().enumerate().rev() {
        let word = &sentence[s..e];
        if chances[i] > EXPECTED {
            continue;
        }
        let Some(group) = groups.lines().find(|line| is(line, word)) else {
            continue;
        };
        let others: Vec<&str> = group.split(' ').filter(|w| *w != word).collect();
        let with = |w: &str| format!("{}{w}{}", &sentence[..s], &text[e..]);
        let texts: Vec<String> = std::iter::once(word)
            .chain(others.iter().copied())
            .map(with)
            .collect();
        let natural = llm.naturalness(&texts)?;
        let best = (1..natural.len()).max_by(|&a, &b| natural[a].total_cmp(&natural[b]));
        if let Some(best) = best.filter(|&b| natural[b] - natural[0] > LEAD) {
            text = texts[best].clone();
        }
    }
    Ok(text)
}

#[derive(PartialEq, Debug, Clone, Copy)]
enum Part {
    Sentence,
    /// Corrected, but not given a full stop.
    Item,
    /// Spaces, headings and short list entries.
    Other,
}

#[derive(Debug)]
struct Piece<'a> {
    kind: Part,
    text: &'a str,
}

/// Cuts a note into sentences and what lies between them, dropping nothing.
fn parts(note: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let lines: Vec<&str> = note.split_inclusive('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        let body = line.trim_start_matches(|c: char| {
            c.is_whitespace() || c.is_ascii_digit() || "-*•.)".contains(c)
        });
        let start = line[..line.len() - body.len()].trim_end();
        // "3 people came" starts with a number that belongs to the sentence.
        let marked = !start.is_empty() && !start.ends_with(|c: char| c.is_ascii_digit());
        let lead = if marked {
            line.len() - body.len()
        } else {
            line.len() - line.trim_start().len()
        };
        // A short line on its own, with no full stop.
        let heading = words(line).len() < 7
            && lines.get(i + 1).is_some_and(|n| n.trim().is_empty())
            && !line.trim_end().ends_with(['.', '!', '?']);
        if lead > 0 {
            out.push(Piece {
                kind: Part::Other,
                text: &line[..lead],
            });
        }
        for text in sentences(&line[lead..]) {
            let whole = text.trim_end();
            let english = whole.chars().filter(char::is_ascii).count() * 2 > whole.chars().count();
            let kind =
                if words(whole).len() < 4 || heading || !english || whole.len() > MAX_SENTENCE {
                    Part::Other
                } else if marked {
                    Part::Item
                } else {
                    Part::Sentence
                };
            out.push(Piece { kind, text: whole });
            out.push(Piece {
                kind: Part::Other,
                text: &text[whole.len()..],
            });
        }
    }
    out.retain(|p| !p.text.is_empty());
    out
}

fn sentences(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    for (i, c) in line.char_indices() {
        let end = i + c.len_utf8();
        if !".!?".contains(c) || !line[end..].starts_with(' ') {
            continue;
        }
        let last = line[from..i].rsplit(' ').next().unwrap_or("");
        let next = line[end..].trim_start().chars().next();
        // "Dr. Rao", "Rs. 500", "e.g. this" and "well... maybe" go on.
        let short = c == '.'
            && (last.len() == 1 && !last.starts_with(|c: char| c.is_ascii_digit())
                || is(SHORT, &last.to_lowercase())
                || last.eq_ignore_ascii_case("no") && next.is_some_and(|c| c.is_ascii_digit())
                || last.contains('.')
                || last.starts_with(|c: char| c.is_uppercase()) && last.len() < 5
                || next.is_some_and(|c| c.is_lowercase()) && last.len() < 5);
        if !short {
            out.push(&line[from..end]);
            from = end;
        }
    }
    if from < line.len() {
        out.push(&line[from..]);
    }
    // The spaces between sentences belong to the end of the one before.
    let mut fixed: Vec<&str> = Vec::new();
    let mut at = 0;
    for piece in &out {
        let lead = piece.len() - piece.trim_start().len();
        if lead > 0 && !fixed.is_empty() {
            let last = fixed.len() - 1;
            let begin = at - fixed[last].len();
            fixed[last] = &line[begin..at + lead];
            fixed.push(&line[at + lead..at + piece.len()]);
        } else {
            fixed.push(piece);
        }
        at += piece.len();
    }
    fixed.retain(|p| !p.is_empty());
    fixed
}

/// The words of a text, as start and end. Numbers such as 6.40 are one word.
fn words(text: &str) -> Vec<(usize, usize)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let part = |i: usize| chars.get(i).is_some_and(|(_, c)| c.is_alphanumeric());
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !part(i) {
            i += 1;
            continue;
        }
        let start = chars[i].0;
        while part(i)
            || (chars.get(i).is_some_and(|(_, c)| "'’.,:/@_-&".contains(*c))
                && part(i + 1)
                && part(i - 1))
        {
            i += 1;
        }
        out.push((start, chars.get(i).map_or(text.len(), |c| c.0)));
    }
    out
}

fn plain(word: &str) -> String {
    word.to_lowercase().replace('’', "'")
}

/// "don't" as "do not", so that the two compare as the same.
fn long(words: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for w in words {
        let (head, tail) = match w.as_str() {
            "can't" | "cannot" => ("can", "not"),
            "won't" => ("will", "not"),
            w => match w.rsplit_once('\'') {
                Some((h, "t")) if h.ends_with('n') => (&h[..h.len() - 1], "not"),
                Some((h, "m")) => (h, "am"),
                Some((h, "re")) => (h, "are"),
                Some((h, "ve")) => (h, "have"),
                Some((h, "ll")) => (h, "will"),
                Some(("it", "s")) => ("it", "is"),
                _ => (w, ""),
            },
        };
        out.push(head.to_string());
        if !tail.is_empty() {
            out.push(tail.to_string());
        }
    }
    out
}

fn stem(word: &str) -> String {
    let mut w = word.replace('\'', "");
    for end in ["ing", "ly", "ed", "es", "s"] {
        if w.len() > end.len() + 2 && w.ends_with(end) && !w.ends_with("ss") {
            w.truncate(w.len() - end.len());
            break;
        }
    }
    let b = w.as_bytes();
    if b.len() > 3 && b[b.len() - 1] == b[b.len() - 2] {
        w.pop();
    }
    if w.len() > 2 && w.ends_with(['e', 'y', 'i']) {
        w.pop();
    }
    w
}

/// Two forms of the same word, or two words that are often mixed up.
fn kin(a: &str, b: &str) -> bool {
    if a.chars().chain(b.chars()).any(|c| c.is_ascii_digit()) {
        return a == b;
    }
    a == b
        || (a.is_ascii() && b.is_ascii() && a.len() > 2 && b.len() > 2 && stem(a) == stem(b))
        || FORMS
            .lines()
            .any(|line| line.split(' ').any(|w| w == a) && line.split(' ').any(|w| w == b))
}

/// Two words spelled so much alike that one can be a slip for the other.
fn alike(a: &str, b: &str) -> bool {
    let plain = |w: &str| w.len() > 1 && w.chars().all(|c| c.is_ascii_alphabetic());
    plain(a)
        && plain(b)
        && ![a, b].iter().any(|w| is(FIXED, w) || is(NOTS, w))
        && spell::distance(a, b) <= 1.0
}

fn is(list: &str, word: &str) -> bool {
    list.split(' ').any(|w| w == word)
}

/// True when putting `new` in place of `old` can't change what a note says.
/// `next` is the word after them.
fn safe(old: &[String], new: &[String], next: Option<&String>, names: bool) -> bool {
    let (old, new) = (long(old), long(new));
    let nots = |list: &[String]| list.iter().filter(|w| is(NOTS, w)).count();
    // "I am" and "I'm" are both right.
    if old == new || nots(&old) != nots(&new) || old.len() > 8 || new.len() > 8 {
        return false;
    }
    let mut left: Vec<&String> = new.iter().collect();
    let mut gone: Vec<&String> = Vec::new();
    for word in &old {
        match left
            .iter()
            .position(|w| *w == word)
            .or_else(|| left.iter().position(|w| kin(word, w)))
            .or_else(|| left.iter().position(|w| !names && alike(word, w)))
        {
            Some(i) => drop(left.remove(i)),
            None => gone.push(word),
        }
    }
    // "from Monday" must not become "to Monday".
    let places = |list: &[&String]| list.iter().any(|w| is(PLACES, w));
    !(places(&gone) && places(&left))
        && left.iter().all(|w| is(ADD, w))
        && gone.iter().all(|w| {
            is(DROP, w) || (*w == "more" && new.iter().chain(next).any(|n| n.ends_with("er")))
        })
}

/// A word of the merged text: what it is, and where it stands in each version.
struct Word<'a> {
    text: &'a str,
    old: Option<usize>,
    new: Option<usize>,
}

/// Takes the safe changes from `reply` into `typed`. Also says whether any
/// change had to be left out.
fn merge(typed: &str, reply: &str, sentence: bool) -> (String, bool) {
    let reply = reply.lines().next().unwrap_or("").trim();
    let (a, b) = (words(typed), words(reply));
    let old: Vec<String> = a.iter().map(|&(s, e)| plain(&typed[s..e])).collect();
    let new: Vec<String> = b.iter().map(|&(s, e)| plain(&reply[s..e])).collect();
    if old.is_empty() || new.is_empty() {
        return (typed.into(), false);
    }
    let gap = |text: &str, list: &[(usize, usize)], i: usize| -> String {
        text[list[i - 1].1..list[i].0].to_string()
    };
    let named = |range: std::ops::Range<usize>| {
        a[range]
            .iter()
            .any(|&(s, _)| typed[s..].starts_with(char::is_uppercase))
    };
    let mut refused = false;
    let mut out: Vec<Word> = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut same = same_words(&old, &new);
    same.push((old.len(), new.len()));
    for (x, y) in same {
        if i < x || j < y {
            // Punctuation inside the stretch would be lost with it.
            let stops = (i.max(1)..(x + 1).min(old.len()))
                .filter(|&k| k > i || i == x)
                .any(|k| !gap(typed, &a, k).trim().is_empty());
            if !stops && safe(&old[i..x], &new[j..y], old.get(x), named(i..x)) {
                let even = x - i == y - j;
                for k in j..y {
                    out.push(Word {
                        text: &reply[b[k].0..b[k].1],
                        old: if even || k == j && i < x {
                            Some(i + k - j)
                        } else if k == y - 1 && i < x {
                            Some(x - 1)
                        } else {
                            None
                        },
                        new: Some(k),
                    });
                }
            } else {
                refused |= long(&old[i..x]) != long(&new[j..y]);
                for (k, w) in a.iter().enumerate().take(x).skip(i) {
                    out.push(Word {
                        text: &typed[w.0..w.1],
                        old: Some(k),
                        new: None,
                    });
                }
            }
        }
        if x < old.len() && y < new.len() {
            let (was, now) = (&typed[a[x].0..a[x].1], &reply[b[y].0..b[y].1]);
            let raise = x == 0 && now.starts_with(char::is_uppercase) || now == "I";
            out.push(Word {
                text: if raise { now } else { was },
                old: Some(x),
                new: Some(y),
            });
        }
        (i, j) = (x + 1, y + 1);
    }

    let mut text = typed[..a[0].0].to_string();
    for (k, word) in out.iter().enumerate() {
        if k > 0 {
            let next_to = |a: Option<usize>, b: Option<usize>| match (a, b) {
                (Some(a), Some(b)) if a + 1 == b => Some(b),
                _ => None,
            };
            let was = next_to(out[k - 1].old, word.old).map(|n| gap(typed, &a, n));
            let now = next_to(out[k - 1].new, word.new).map(|n| gap(reply, &b, n));
            // A comma may go in where there is no other mark close by.
            let quiet =
                |n: usize| n == 0 || n >= a.len() || gap(typed, &a, n).chars().all(|c| c == ' ');
            let alone = word
                .old
                .or(out[k - 1].old.map(|n| n + 1))
                .is_none_or(|n| quiet(n.saturating_sub(1)) && quiet(n) && quiet(n + 1));
            text += &match (was, now) {
                (Some(was), Some(now)) if was == " " && now == ", " && alone => now,
                (Some(was), _) => was,
                (None, Some(now)) if now == ", " && alone => now,
                _ => " ".into(),
            };
        }
        // A new first word takes over the capital letter.
        if k == 0 && typed[a[0].0..].starts_with(char::is_uppercase) {
            let mut c = word.text.chars();
            text.extend(c.next().into_iter().flat_map(char::to_uppercase));
            text += c.as_str();
        } else {
            text += word.text;
        }
    }
    let end = &typed[a[a.len() - 1].1..];
    let new_end = &reply[b[b.len() - 1].1..];
    text += if sentence && end.is_empty() && [".", "?"].contains(&new_end) {
        new_end
    } else {
        end
    };
    (text, refused)
}

/// The longest run of words that both have in the same order.
fn same_words(a: &[String], b: &[String]) -> Vec<(usize, usize)> {
    let mut best = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            best[i][j] = if a[i] == b[j] {
                best[i + 1][j + 1] + 1
            } else {
                best[i + 1][j].max(best[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            out.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if best[i + 1][j] >= best[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn takes(typed: &str, reply: &str, want: &str) {
        assert_eq!(merge(typed, reply, true).0, want, "{typed} / {reply}");
    }

    #[test]
    fn takes_grammar_changes() {
        for (typed, reply) in [
            ("He have to send the invoice", "He has to send the invoice."),
            (
                "I am having two brother and one sister.",
                "I have two brothers and one sister.",
            ),
            (
                "We was suppose to meet Ravi at station",
                "We were supposed to meet Ravi at the station.",
            ),
            (
                "As I am playing golf I am thirsty I need water",
                "As I am playing golf, I am thirsty, so I need water.",
            ),
            (
                "the childrens is playing in park near to our house",
                "The children are playing in the park near our house.",
            ),
            (
                "This phone is more better then the old one",
                "This phone is better than the old one.",
            ),
            (
                "Yesterday I go to the bank",
                "Yesterday, I went to the bank.",
            ),
        ] {
            takes(typed, reply, reply);
        }
    }

    #[test]
    fn keeps_every_fact_whatever_the_model_says() {
        for (typed, reply) in [
            ("I am thirsty I need water.", "I am tired I need water."),
            ("Pay 500 rupees to Asha.", "Pay 5000 rupees to Asha."),
            ("Do not stop the tablet.", "Do stop the tablet."),
            (
                "Stop the tablet now please.",
                "Do not stop the tablet now please.",
            ),
            (
                "Moved from Monday to Friday.",
                "Moved to Monday from Friday.",
            ),
            ("Buy milk and pay the rent.", "Buy milk."),
            (
                "Buy milk and pay the rent.",
                "Buy milk and pay the rent and call Ravi.",
            ),
            ("Meena paid the rent.", "Ravi paid the rent."),
            (
                "The owner is asking.",
                "I'm sorry, but I can't help with that.",
            ),
            ("I am at home and I am well.", "I'm at home and I'm well."),
            ("Buy milk (2 litres), eggs.", "Buy milk 2 litres eggs."),
            ("The owner is asking.", ""),
        ] {
            takes(typed, reply, typed);
        }
    }

    #[test]
    fn takes_a_word_spelled_like_the_typed_one() {
        takes(
            "I want to by food and also tp pay the rent.",
            "I want to buy food and pay the rent.",
            "I want to buy food and also tp pay the rent.",
        );
        takes(
            "It is now time to stop.",
            "It is not time to stop.",
            "It is now time to stop.",
        );
        takes(
            "Give two to Ravi on Monday.",
            "Give too to Rani on Sunday.",
            "Give two to Ravi on Monday.",
        );
    }

    #[test]
    fn a_comma_never_moves() {
        takes(
            "I am hungry, today I also need to pay",
            "I'm hungry today, and also need to pay.",
            "I am hungry, today I also need to pay.",
        );
    }

    #[test]
    fn cuts_a_note_without_losing_anything() {
        let note = "Trip plan\n\nMeet Dr. Rao at 6.40 today. Please come to it. Then we go home! ok\n1. Bread\n- call the plumber on Monday\n  3 people came to see us today at home\n\nनमस्ते, मैं घर पर हूँ।\n";
        let cut = parts(note);
        assert_eq!(cut.iter().map(|p| p.text).collect::<String>(), note);
        let kept: Vec<_> = cut
            .iter()
            .filter(|p| p.kind != Part::Other)
            .map(|p| (p.kind, p.text))
            .collect();
        assert_eq!(
            kept,
            [
                (Part::Sentence, "Meet Dr. Rao at 6.40 today."),
                (Part::Sentence, "Please come to it."),
                (Part::Sentence, "Then we go home!"),
                (Part::Item, "call the plumber on Monday"),
                (Part::Sentence, "3 people came to see us today at home"),
            ]
        );
    }
}
