//! Downloads SmolLM2 the way the app does, then has it correct one note:
//! cargo run --release -p engine --example get_model -- some/folder
use engine::{check::Checker, correct, download, llm::Llm};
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
    let note = "Yesterday I woud lik to buy grosseries but the shop were closed. He have to pay the ren early for 2 room.";
    let model = Llm::load(&to).unwrap();
    let start = std::time::Instant::now();
    let mut checker = Checker::new("in");
    let mut settled = Default::default();
    let spelt = correct::spelling(&mut checker, &model, &mut settled, note, &[], || true).unwrap();
    let right = correct::grammar(&model, "", &spelt, |_, _| true).unwrap();
    println!("{:.1} s: {right}", start.elapsed().as_secs_f32());
    for want in [
        "would like",
        "groceries",
        "He has to",
        "the rent early",
        "2 rooms",
    ] {
        assert!(right.contains(want), "{want} is missing");
    }
}
