//! Prints how each option for each misspelling was weighed, as JSON lines:
//! cargo run --release -p engine --example context_dump -- model.gguf lines.txt
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let llm = engine::llm::Llm::load(a[1].as_ref()).unwrap();
    let mut checker = engine::check::Checker::new("in");
    for line in std::fs::read_to_string(&a[2]).unwrap().lines() {
        let start = std::time::Instant::now();
        let mut seen = vec![];
        let found = engine::context::check(
            &mut checker,
            &llm,
            &mut Default::default(),
            line,
            &[],
            |f, w| {
                let words: Vec<_> = w.iter().map(|w| (&w.word, w.distance, w.natural)).collect();
                seen.push(serde_json::json!({"s": f.s, "from": f.from, "words": words}));
                true
            },
        )
        .unwrap();
        println!(
            "{}",
            serde_json::json!({"line": line, "ms": start.elapsed().as_millis() as u64, "seen": seen, "found": found})
        );
    }
}
