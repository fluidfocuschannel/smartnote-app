//! Tries prompts on a model file:
//! cargo run --release -p engine --example try_prompts -- model.gguf jobs.json
//! jobs.json: [[name, system prompt, user prompt], ...]
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let llm = engine::llm::Llm::load(a[1].as_ref()).unwrap();
    let jobs: Vec<(String, String, String)> =
        serde_json::from_str(&std::fs::read_to_string(&a[2]).unwrap()).unwrap();
    for (name, system, user) in jobs {
        let t = std::time::Instant::now();
        let out = llm
            .generate(&[("system", system), ("user", user)], 220, 0, |_| true)
            .unwrap();
        println!("### {name} [{:.1}s]\n{out}\n", t.elapsed().as_secs_f32());
    }
}
