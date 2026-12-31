//! Scores the spelling guesses against a list of "typo right-word" lines.
//! A line with one word is a real word that must not be changed on its own.
use harper_core::spell::{Dictionary, FstDictionary};
fn main() {
    let dict = FstDictionary::curated();
    let file = std::env::args().nth(1).unwrap();
    let verbose = std::env::args().nth(2).is_some();
    let (mut n, mut first, mut any, mut sure, mut wrong, mut known) = (0, 0, 0, 0, 0, 0);
    for line in std::fs::read_to_string(file).unwrap().lines() {
        let (typo, right) = line.split_once(' ').unwrap_or((line, ""));
        n += 1;
        if dict.contains_word_str(typo) {
            known += 1;
            continue;
        }
        let g = engine::spell::guess(typo, &dict, harper_core::Dialect::Indian);
        first += (g.words.first().map(|w| w.1.as_str()) == Some(right)) as u32;
        any += g.words.iter().take(3).any(|w| w.1 == right) as u32;
        if g.sure {
            sure += 1;
            if g.words[0].1 != right {
                wrong += 1;
                if verbose {
                    println!("{typo} -> {} (meant {right})", g.words[0].1);
                }
            }
        }
    }
    println!("{n} lines, {known} already in dictionary; first guess right {first}, in top 3 {any}; changed without asking {sure}, of which wrong {wrong}");
}
