//! What SmolLM2 is asked for each button. The wording was chosen by trying
//! several on real-style notes: a plain "write a summary" made it invent facts.
use crate::llm::{Llm, Turn};

/// Longest note sent to the model, in characters: about four pages.
const MAX_CHARS: usize = 9000;
const MAX_ANSWER: usize = 320;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Summary,
    Bullets,
    Ask,
}

pub fn turns(kind: Kind, note: &str, question: &str) -> Vec<Turn> {
    let (system, user) = match kind {
        Kind::Summary => (
            "You summarise personal notes. Use only facts from the note.",
            format!("Summarise this note in one or two short sentences.\n\n{note}"),
        ),
        Kind::Bullets => (
            "You turn personal notes into short bullet points. Use only facts from the note.",
            format!("Turn this note into 3 to 6 short bullet points.\n\n{note}"),
        ),
        Kind::Ask => (
            "You answer questions about a note. Use only facts from the note. Answer in one short sentence.",
            format!("Note:\n{note}\n\nQuestion: {question}"),
        ),
    };
    vec![("system", system.into()), ("user", user)]
}

/// Gives every bullet the same "- " whatever list style the model used.
pub fn tidy(kind: Kind, answer: &str) -> String {
    if kind != Kind::Bullets {
        return answer.trim().to_string();
    }
    let mut out: Vec<String> = Vec::new();
    for line in answer.lines() {
        let line = line.trim();
        let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
        let body = if digits.len() < line.len()
            && (digits.starts_with(". ") || digits.starts_with(") "))
        {
            &digits[1..]
        } else {
            line.trim_start_matches(['-', '*', '•'])
        };
        let body = body.trim();
        let bullet = format!("- {body}");
        if !body.is_empty() && !out.contains(&bullet) {
            out.push(bullet);
        }
    }
    out.join("\n")
}

pub fn run(
    llm: &Llm,
    kind: Kind,
    note: &str,
    question: &str,
    tries: u32,
    on_text: impl FnMut(&str) -> bool,
) -> Result<String, String> {
    if note.chars().count() > MAX_CHARS || question.chars().count() > 500 {
        return Err("too long".into());
    }
    let answer = llm.generate(&turns(kind, note, question), MAX_ANSWER, tries, on_text)?;
    Ok(tidy(kind, &answer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bullets_come_out_in_one_style() {
        let raw = "1. Milk\n2) Eggs\n* Bread\n- 2 kg rice\n\n3.5 litres oil\n- Milk";
        assert_eq!(
            tidy(Kind::Bullets, raw),
            "- Milk\n- Eggs\n- Bread\n- 2 kg rice\n- 3.5 litres oil"
        );
        assert_eq!(tidy(Kind::Summary, " 1. as is "), "1. as is");
    }
}
