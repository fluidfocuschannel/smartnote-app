//! Finds spelling and grammar mistakes in a note.
use crate::spell;
use harper_core::linting::{LintGroup, LintKind, Linter, Suggestion};
use harper_core::spell::{Dictionary, FstDictionary};
use harper_core::{remove_overlaps, Dialect, Document};
use serde::Serialize;
use std::sync::Arc;

/// Everyday Indian words written in English letters. They are not mistakes.
const LOCAL_WORDS: &str = include_str!("local_words.txt");
/// The words and short forms of two letters. Any other is a typo.
const TWO_LETTERS: &str = "ac ad ah am an as at aw be bf bp by cc cm cv da di do dj dr ec eh er ex ft gb gf gm go ha he hi hm ho hr id if in is it ji ka ke kg ki km ko kw la lb ma mb me mg mi ml mm mr ms mu my na nd ne no of oh ok on or ow ox oz pa pc pg ph pi pm pt qr rd re rs se sh si so sq st tb th ti to tv uh um up us vs we wo ya ye yo";

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Finding {
    /// Start and end in UTF-16 units, which is how the note editor counts.
    pub s: usize,
    pub e: usize,
    pub from: String,
    pub to: String,
    /// Put in without asking. Only ever set for spelling.
    pub sure: bool,
    /// About how the words go together, and not about one word's spelling.
    #[serde(skip)]
    pub grammar: bool,
    /// Perhaps a name, as it has a capital letter. Never to be asked about.
    #[serde(skip)]
    pub name: bool,
}

/// Words a misspelling could stand for, and how far each is from it.
pub(crate) type Options = Vec<(f32, String)>;

pub struct Checker {
    dictionary: Arc<FstDictionary>,
    linter: LintGroup,
    dialect: Dialect,
}

pub fn dialect(english: &str) -> Dialect {
    match english {
        "us" => Dialect::American,
        "gb" => Dialect::British,
        _ => Dialect::Indian,
    }
}

fn starts_sentence(before: &[char]) -> bool {
    let end = before.iter().rposition(|c| *c != ' ').map_or(0, |i| i + 1);
    match before[..end].last() {
        None | Some('\n') => true,
        Some(c) => ".!?".contains(*c) && end < before.len(),
    }
}

/// True for part of a code, an address or a link, such as "teh" in "teh_file".
fn joined(chars: &[char], s: usize, e: usize) -> bool {
    let odd = |c: &char| c.is_alphanumeric() || "@/\\_#&".contains(*c);
    let before = &chars[..s];
    let after = &chars[e..];
    before.last().is_some_and(odd)
        || after.first().is_some_and(odd)
        || matches!(after, ['.', c, ..] if odd(c))
        || matches!(before, [.., c, '.'] if odd(c))
}

impl Checker {
    pub fn new(english: &str) -> Self {
        let dictionary = FstDictionary::curated();
        let dialect = dialect(english);
        let mut linter = LintGroup::new_curated(dictionary.clone(), dialect);
        // Spelling goes through spell::guess instead.
        linter.config.set_rule_enabled("SpellCheck", false);
        Self {
            dictionary,
            linter,
            dialect,
        }
    }

    /// `my_words` are left alone whatever their case.
    pub fn check(&mut self, text: &str, my_words: &[String]) -> Vec<Finding> {
        self.look(text, my_words)
            .into_iter()
            .map(|(finding, _)| finding)
            .filter(|f| !f.name)
            .collect()
    }

    /// True when the note has a word that only its sentence can settle.
    pub fn unsure(&mut self, text: &str, my_words: &[String]) -> bool {
        self.look(text, my_words)
            .iter()
            .any(|(finding, options)| !finding.sure && !options.is_empty())
    }

    /// Each finding, with the words a misspelling could stand for.
    pub(crate) fn look(&mut self, text: &str, my_words: &[String]) -> Vec<(Finding, Options)> {
        let document = Document::new_plain_english(text, &self.dictionary);
        let chars = document.get_source();
        // utf16[i] is where character i starts in the editor's own counting.
        let mut utf16 = Vec::with_capacity(chars.len() + 1);
        let mut at = 0;
        for c in chars {
            utf16.push(at);
            at += c.len_utf16();
        }
        utf16.push(at);
        let text_of = |s: usize, e: usize| chars[s..e].iter().collect::<String>();
        let mine: Vec<String> = LOCAL_WORDS
            .split_whitespace()
            .map(str::to_string)
            .chain(my_words.iter().map(|w| w.to_lowercase()))
            .collect();

        let mut out: Vec<(Finding, Options)> = Vec::new();
        for token in document.tokens().filter(|t| t.kind.is_word()) {
            let (s, e) = (token.span.start, token.span.end);
            let word = &chars[s..e];
            let from = text_of(s, e);
            let low = from.to_lowercase();
            // A capital letter or a non-English letter means a name or another
            // language.
            let name = word[0].is_ascii_uppercase() && starts_sentence(&chars[..s]);
            if word.len() < 2
                || word.len() == 2 && TWO_LETTERS.split(' ').any(|w| w == low)
                || !word
                    .iter()
                    .skip(usize::from(name))
                    .all(|c| c.is_ascii_lowercase() || "'’".contains(*c))
                || joined(chars, s, e)
                || mine.contains(&low)
            {
                continue;
            }
            let plain = low.replace('’', "'");
            let known = |w: &str| {
                self.dictionary
                    .get_word_metadata_str(w)
                    .is_some_and(|m| m.dialects.is_dialect_enabled(self.dialect))
            };
            if word.len() > 2 && (known(&plain) || name && known(&from)) {
                continue;
            }
            let mut guess = spell::guess(&plain, &self.dictionary, self.dialect);
            if name {
                guess.sure = false;
                for (_, w) in &mut guess.words {
                    w[..1].make_ascii_uppercase();
                }
            }
            if let Some((_, to)) = guess.words.first() {
                let finding = Finding {
                    s: utf16[s],
                    e: utf16[e],
                    from,
                    to: to.clone(),
                    sure: guess.sure,
                    grammar: false,
                    name,
                };
                out.push((finding, guess.words));
            }
        }

        let mut lints = self.linter.lint(&document);
        lints.retain(|l| {
            matches!(
                l.lint_kind,
                LintKind::Agreement
                    | LintKind::BoundaryError
                    | LintKind::Eggcorn
                    | LintKind::Grammar
                    | LintKind::Malapropism
                    | LintKind::Repetition
                    | LintKind::Typo
                    | LintKind::Usage
                    | LintKind::WordChoice
            ) && !l.suggestions.is_empty()
        });
        remove_overlaps(&mut lints);
        for lint in lints {
            let (mut s, mut e) = (lint.span.start, lint.span.end);
            let from = text_of(s, e);
            let mut to = match &lint.suggestions[0] {
                Suggestion::ReplaceWith(new) => new.iter().collect(),
                Suggestion::InsertAfter(new) => from.clone() + &new.iter().collect::<String>(),
                Suggestion::Remove => String::new(),
            };
            if to.is_empty() {
                // Take a space with the word, so that no double space is left.
                if s > 0 && chars[s - 1] == ' ' {
                    s -= 1;
                } else if chars.get(e) == Some(&' ') {
                    e += 1;
                }
                // Show the word before it, so the person sees what is left.
                while s > 0 && chars[s - 1].is_alphanumeric() {
                    s -= 1;
                    to.insert(0, chars[s]);
                }
            }
            let from = text_of(s, e);
            if joined(chars, s, e) {
                continue;
            }
            let finding = Finding {
                s: utf16[s],
                e: utf16[e],
                from,
                to,
                sure: false,
                grammar: true,
                name: false,
            };
            let clash = |(o, _): &(Finding, Options)| o.s < finding.e && finding.s < o.e;
            if finding.from != finding.to
                && !finding.to.trim().is_empty()
                && !finding.from.contains('\n')
                && !out.iter().any(clash)
                && !finding
                    .from
                    .split_whitespace()
                    .any(|w| mine.contains(&w.to_lowercase()))
            {
                out.push((finding, vec![]));
            }
        }
        out.sort_by_key(|(f, _)| f.s);
        out
    }
}
