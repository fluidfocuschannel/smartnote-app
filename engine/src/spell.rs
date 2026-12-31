//! Picks a replacement for a misspelled word, and says how sure it is.
//!
//! Harper finds candidates; the ranking here is ours, because Harper's first
//! suggestion is often wrong for quick typos ("nigths" gave "ninths").
use harper_core::spell::Dictionary;
use harper_core::Dialect;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The words people write most. A typo is far likelier to be one of these.
const COMMON: &str = include_str!("common_words.txt");

/// Everyday words, from the first list of SCOWL (http://wordlist.aspell.net).
const FREQUENT: &str = include_str!("frequent_words.txt");

/// Everyday words, and how much likelier than others each one is.
fn everyday() -> &'static HashMap<Vec<char>, f32> {
    static WORDS: OnceLock<HashMap<Vec<char>, f32>> = OnceLock::new();
    WORDS.get_or_init(|| {
        let list = |text: &'static str, bonus| {
            text.split_whitespace()
                .map(move |w| (w.chars().collect(), bonus))
        };
        list(FREQUENT, 0.25).chain(list(COMMON, 0.5)).collect()
    })
}

/// How far a word is from what was typed, in likely slips of the finger.
pub fn distance(typed: &str, word: &str) -> f32 {
    let chars = |w: &str| w.chars().collect::<Vec<char>>();
    cost(&chars(typed), &chars(word), false)
}

/// Everyday words close enough to a real word to have been meant instead, such
/// as "buy" for "by".
pub fn near(word: &str, most: f32) -> Vec<(f32, String)> {
    let typed: Vec<char> = word.chars().collect();
    let mut found: Vec<(f32, String)> = everyday()
        .keys()
        .filter(|w| w.len().abs_diff(typed.len()) < 3 && **w != typed)
        .map(|w| (cost(&typed, w, false), w.iter().collect()))
        .filter(|(c, _)| *c <= most)
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    found.truncate(8);
    found
}

/// Two words typed without a space, such as "iam".
fn joined_words(typed: &[char]) -> Vec<(f32, String)> {
    let words = everyday();
    let ok = |w: &[char]| matches!(w, ['i' | 'a']) || w.len() > 1 && words.contains_key(w);
    (1..typed.len())
        .filter(|&i| ok(&typed[..i]) && ok(&typed[i..]))
        .map(|i| {
            let half = |w: &[char]| match w {
                ['i'] => "I".to_string(),
                w => w.iter().collect(),
            };
            let far = if typed[..i] == ['i'] { 0.0 } else { 0.7 };
            (far, format!("{} {}", half(&typed[..i]), half(&typed[i..])))
        })
        .collect()
}

pub struct Guess {
    /// The likeliest words with how far each is from what was typed.
    pub words: Vec<(f32, String)>,
    /// True when the best word is close enough, and far enough ahead of the
    /// next one, to put in without asking.
    pub sure: bool,
}

const DAYS: &str = "Monday Tuesday Wednesday Thursday Friday Saturday Sunday January February April June July August September October November December";

const SURE_COST: f32 = 1.25;
const SURE_GAP: f32 = 0.45;

fn vowel(c: char) -> bool {
    "aeiou".contains(c)
}

/// Edit distance where the slips people make most often cost less.
///
/// With `strict`, a wrong letter costs too much to be sure about, because that
/// is how a word nobody listed looks ("pista" is not "pasta"). Mixed-up vowels
/// in a long word are still fine ("definately").
fn cost(typed: &[char], word: &[char], strict: bool) -> f32 {
    let (n, m) = (typed.len(), word.len());
    let wrong_letter = if strict { 9.0 } else { 1.0 };
    let wrong_vowel = if strict && n < 8 { 9.0 } else { 0.7 };
    let mut d = vec![vec![0f32; m + 1]; n + 1];
    // A letter that doubles its neighbour is easily dropped or added.
    let gap = |w: &[char], i: usize| {
        let c = w[i];
        let double = (i > 0 && w[i - 1] == c) || w.get(i + 1) == Some(&c);
        match () {
            _ if c == '\'' => 0.3,
            _ if double => 0.5,
            _ if i == 0 => 1.6,
            _ if vowel(c) => 0.8,
            _ => 1.0,
        }
    };
    for i in 1..=n {
        d[i][0] = d[i - 1][0] + gap(typed, i - 1);
    }
    for j in 1..=m {
        d[0][j] = d[0][j - 1] + gap(word, j - 1);
    }
    for i in 1..=n {
        for j in 1..=m {
            let (a, b) = (typed[i - 1], word[j - 1]);
            let swap = match () {
                _ if a == b => 0.0,
                _ if i == 1 && j == 1 => 1.6,
                _ if vowel(a) && vowel(b) => wrong_vowel,
                _ => wrong_letter,
            };
            let mut best = (d[i - 1][j - 1] + swap)
                .min(d[i - 1][j] + gap(typed, i - 1))
                .min(d[i][j - 1] + gap(word, j - 1));
            if i > 1 && j > 1 && a == word[j - 2] && typed[i - 2] == b && a != b {
                best = best.min(d[i - 2][j - 2] + 0.6);
            }
            d[i][j] = best;
        }
    }
    d[n][m]
}

pub fn guess(typed: &str, dictionary: &impl Dictionary, dialect: Dialect) -> Guess {
    let chars: Vec<char> = typed.to_lowercase().replace('’', "'").chars().collect();
    let mut found: Vec<(f32, String)> = Vec::new();
    // "fone" is written the way it sounds.
    let sounds: Vec<char> = match &chars[..] {
        ['f', rest @ ..] => ['p', 'h'].iter().chain(rest).copied().collect(),
        _ => vec![],
    };
    let by_sound = (!sounds.is_empty()).then(|| dictionary.fuzzy_match(&sounds, 1, 20));
    for hit in dictionary
        .fuzzy_match(&chars, 3, 400)
        .into_iter()
        .chain(by_sound.into_iter().flatten())
    {
        let word: String = hit.word.iter().collect();
        // Other names and abbreviations are never what a lowercase typo meant.
        if word.chars().any(|c| c.is_uppercase()) && !DAYS.split(' ').any(|d| d == word)
            || hit.metadata.swear == Some(true)
            || !hit.metadata.dialects.is_dialect_enabled(dialect)
            || found.iter().any(|(_, w)| *w == word)
        {
            continue;
        }
        let lower: Vec<char> = hit.word.iter().map(char::to_ascii_lowercase).collect();
        let mut c = cost(&chars, &lower, false);
        if !sounds.is_empty() {
            c = c.min(0.6 + cost(&sounds, &lower, false));
        }
        if !hit.metadata.common {
            c += if hit.metadata.derived_from.is_none() {
                0.8
            } else {
                0.35
            };
        }
        c -= everyday().get(hit.word).copied().unwrap_or(0.0);
        // "childrens" meant "children", not "children's".
        if word.ends_with("'s") && !chars.contains(&'\'') {
            c += 0.8;
        }
        found.push((c, word));
    }
    // The dictionary's own search gives up early on very short words.
    if chars.len() < 5 {
        for (c, word) in near(typed, 2.0) {
            let chars: Vec<char> = word.chars().collect();
            let bonus = everyday().get(&chars).copied().unwrap_or(0.0);
            if !found.iter().any(|(_, w)| *w == word) {
                found.push((c - bonus, word));
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let sure = chars.len() >= 5
        && found.first().is_some_and(|best| {
            best.0 <= SURE_COST
                && cost(
                    &chars,
                    &best.1.to_lowercase().chars().collect::<Vec<_>>(),
                    true,
                ) <= SURE_COST
                && (chars.contains(&'\'') || !best.1.contains('\''))
                && found.get(1).is_none_or(|next| next.0 - best.0 >= SURE_GAP)
        });
    if !sure {
        found.extend(joined_words(&chars));
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    }
    Guess {
        words: found.into_iter().take(7).collect(),
        sure,
    }
}
