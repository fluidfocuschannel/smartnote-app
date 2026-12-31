//! The same work without the app: correct <model file> "<note>"
fn main() {
    let args: Vec<String> = std::env::args().collect();
    // Android gives new threads little stack, so the app asks for this much too.
    let work = move || trial::correct(args[1].as_ref(), &args[2]).unwrap();
    let out = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(work)
        .unwrap()
        .join()
        .unwrap();
    println!("{:?} ms\n{}", out.times, out.text);
}
