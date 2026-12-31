//! Uses the sentence around a misspelling to work out which word was meant.
//!
//! SmolLM2 never writes anything here. It only says which of the words the
//! spelling checker came up with sounds most natural in the sentence, so it
//! can't make anything up.
use crate::check::{Checker, Finding};
use crate::llm::Llm;
use std::collections::HashMap;

/// How much a step away from the typed letters weighs against sounding natural.
const LETTERS: f32 = 4.0;
/// How clearly a word must win before it is changed without asking.
const LEAD: f32 = 3.0;
/// The same, while the rest of the sentence is not there to go by.
const EARLY_LEAD: f32 = 6.0;
/// The same, for a word that may be a name.
const NAME_LEAD: f32 = 4.0;

/// The furthest a word may be from the typed letters to be put in unasked.
const FAR: f32 = 2.0;

/// What was settled before, by the text around it, so nothing is weighed twice.
pub type Settled = HashMap<String, (String, bool)>;

#[derive(Debug)]
pub struct Weighed {
    pub word: String,
    pub distance: f32,
    pub natural: f32,
}

impl Weighed {
    pub fn score(&self) -> f32 {
        self.natural - LETTERS * self.distance
    }
}

/// The part of the note to read: the same line, up to the end of the sentence.
fn around(before: &str, after: &str) -> (String, String) {
    let line = before.rsplit('\n').next().unwrap_or("");
    let skip = line.chars().count().saturating_sub(240);
    let mut left: String = line.chars().skip(skip).collect();
    if skip > 0 {
        left = left.split_once(' ').map_or(left.clone(), |(_, r)| r.into());
    }
    let mut right = String::new();
    for c in after.chars().take(45) {
        if c == '\n' {
            break;
        }
        right.push(c);
        if ".!?".contains(c) {
            break;
        }
    }
    (left, right)
}

/// Weighs the words a misspelling could stand for. The first is the typed word.
fn weigh(
    llm: &Llm,
    (left, right): (&str, &str),
    typed: &str,
    options: &[(f32, String)],
) -> Result<Vec<Weighed>, String> {
    let words: Vec<(f32, String)> = std::iter::once((0.0, typed.to_string()))
        .chain(options.iter().cloned())
        .collect();
    let texts: Vec<String> = words
        .iter()
        .map(|(_, w)| format!("{left}{w}{right}"))
        .collect();
    let natural = llm.naturalness(&texts)?;
    Ok(words
        .into_iter()
        .zip(natural)
        .map(|((distance, word), natural)| Weighed {
            word,
            distance,
            natural,
        })
        .collect())
}

/// Like `Checker::check`, with the unsure spellings settled by their sentence.
/// `see` hears how each one was weighed, and returns false to leave the rest.
pub fn check(
    checker: &mut Checker,
    llm: &Llm,
    settled: &mut Settled,
    text: &str,
    my_words: &[String],
    mut see: impl FnMut(&Finding, &[Weighed]) -> bool,
) -> Result<Vec<Finding>, String> {
    let found = checker.look(text, my_words);
    let units: Vec<u16> = text.encode_utf16().collect();
    let part = |a: usize, b: usize| String::from_utf16_lossy(&units[a..b]);
    if settled.len() > 2000 {
        settled.clear();
    }
    let mut out: Vec<Finding> = Vec::new();
    // The note so far, with its misspellings already put right.
    let mut before = String::new();
    let mut at = 0;
    let mut go_on = true;
    for (i, (finding, options)) in found.iter().enumerate() {
        before += &part(at, finding.s);
        at = finding.e;
        let mut finding = finding.clone();
        if go_on && !finding.sure && !options.is_empty() {
            let mut after = String::new();
            let mut from = finding.e;
            for (next, words) in found[i + 1..].iter().take(20) {
                after += &part(from, next.s);
                after += if words.is_empty() || next.name {
                    &next.from
                } else {
                    &next.to
                };
                from = next.e;
            }
            after += &part(from, units.len().min(from + 200));
            let (left, right) = around(&before, &after);
            let key = format!("{left}\n{}\n{right}", finding.from);
            if let Some((to, sure)) = settled.get(&key) {
                (finding.to, finding.sure) = (to.clone(), *sure);
            } else {
                let weighed = weigh(llm, (&left, &right), &finding.from, options)?;
                go_on = see(&finding, &weighed);
                let early =
                    right.split_whitespace().count() < 3 && !right.ends_with(['.', '!', '?']);
                // A name must be ruled out as well.
                let enough = match () {
                    _ if early => EARLY_LEAD,
                    _ if finding.name => NAME_LEAD,
                    _ => LEAD,
                };
                settle(&mut finding, weighed, enough);
                settled.insert(key, (finding.to.clone(), finding.sure));
            }
        }
        if finding.name && !finding.sure {
            before += &finding.from;
            continue;
        }
        before += if options.is_empty() {
            &finding.from
        } else {
            &finding.to
        };
        out.push(finding);
    }
    Ok(out)
}

fn settle(finding: &mut Finding, weighed: Vec<Weighed>, enough: f32) {
    let mut words = weighed.into_iter();
    let Some(typed) = words.next() else { return };
    let mut words: Vec<Weighed> = words.collect();
    words.sort_by(|a, b| b.score().total_cmp(&a.score()));
    let Some(best) = words.first() else { return };
    let lead = words
        .get(1)
        .map_or(f32::MAX, |next| best.score() - next.score());
    finding.to = best.word.clone();
    finding.sure = best.distance <= FAR && lead > enough && best.score() - typed.score() > enough;
}
