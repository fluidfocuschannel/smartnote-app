//! Downloads SmolLM2 the way the app does, then has it write one summary:
//! cargo run --release -p engine --example get_model -- some/folder
use engine::{ask, download, llm::Llm};
use std::sync::atomic::AtomicBool;

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("a folder"));
    std::fs::create_dir_all(&dir).unwrap();
    let to = download::model_path(&dir);
    let mut size = 0;
    download::fetch(
        download::MODEL_URL,
        download::MODEL_SHA256,
        &to,
        &AtomicBool::new(false),
        |done, _| size = done,
    )
    .unwrap();
    println!("Downloaded {size} bytes, and the fingerprint is right.");
    let note = "Call with Priya about the order. She will check the invoice amount and call back tomorrow morning. We need the new price by Friday.";
    let model = Llm::load(&to).unwrap();
    let start = std::time::Instant::now();
    let answer = ask::run(&model, ask::Kind::Summary, note, "", 0, |_| true).unwrap();
    println!("{:.1} s: {answer}", start.elapsed().as_secs_f32());
    assert!(
        answer.contains("Priya"),
        "that is not a summary of the note"
    );
}
