//! Corrects each line of a file the way "Correct note" does:
//! cargo run --release -p engine --example try_correct -- model.gguf lines.txt
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let llm = engine::llm::Llm::load(a[1].as_ref()).unwrap();
    let mut checker = engine::check::Checker::new("in");
    for line in std::fs::read_to_string(&a[2]).unwrap().lines() {
        let start = std::time::Instant::now();
        let line = &line.replace("\\n", "\n");
        let spelt = engine::correct::spelling(
            &mut checker,
            &llm,
            &mut Default::default(),
            line,
            &[],
            || true,
        )
        .unwrap();
        let out = engine::correct::grammar(&llm, "", &spelt, |_, _| true).unwrap();
        let took = start.elapsed().as_secs_f32();
        println!("< {line}\n> {out} [{took:.1}s]");
    }
}
