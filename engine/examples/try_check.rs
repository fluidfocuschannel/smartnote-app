//! Prints what the checker finds in each line of a file.
fn main() {
    let mut checker = engine::check::Checker::new("in");
    for line in std::fs::read_to_string(std::env::args().nth(1).unwrap())
        .unwrap()
        .lines()
    {
        let t = std::time::Instant::now();
        let f = checker.check(line, &[]);
        println!("{line}   ({} ms)", t.elapsed().as_millis());
        for x in f {
            println!(
                "    {} {:?} -> {:?}",
                if x.sure { "FIX" } else { "ask" },
                x.from,
                x.to
            );
        }
    }
}
