//! Picks a replacement for a misspelled word, and says how sure it is.
//!
//! Harper finds candidates; the ranking here is ours, because Harper's first
//! suggestion is often wrong for quick typos ("nigths" gave "ninths").
use harper_core::spell::Dictionary;
use harper_core::Dialect;

/// The words people write most. A typo is far likelier to be one of these.
const COMMON: &str = include_str!("common_words.txt");

pub struct Guess {
    /// The likeliest words with how far each is from what was typed.
    pub words: Vec<(f32, String)>,
    /// True when the best word is close enough, and far enough ahead of the
    /// next one, to put in without asking.
    pub sure: bool,
}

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
    for hit in dictionary.fuzzy_match(&chars, 3, 400) {
        let word: String = hit.word.iter().collect();
        // Names and abbreviations are never what a lowercase typo meant.
        if word.chars().any(|c| c.is_uppercase())
            || hit.metadata.swear == Some(true)
            || !hit.metadata.dialects.is_dialect_enabled(dialect)
            || found.iter().any(|(_, w)| *w == word)
        {
            continue;
        }
        let mut c = cost(&chars, hit.word, false);
        if !hit.metadata.common {
            c += if hit.metadata.derived_from.is_none() {
                0.8
            } else {
                0.35
            };
        }
        if COMMON.split_whitespace().any(|w| w == word) {
            c -= 0.5;
        }
        // "childrens" meant "children", not "children's".
        if word.ends_with("'s") && !chars.contains(&'\'') {
            c += 0.8;
        }
        found.push((c, word));
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let sure = chars.len() >= 5
        && found.first().is_some_and(|best| {
            best.0 <= SURE_COST
                && cost(&chars, &best.1.chars().collect::<Vec<_>>(), true) <= SURE_COST
                && (chars.contains(&'\'') || !best.1.contains('\''))
                && found.get(1).is_none_or(|next| next.0 - best.0 >= SURE_GAP)
        });
    Guess {
        words: found.into_iter().take(7).collect(),
        sure,
    }
}
