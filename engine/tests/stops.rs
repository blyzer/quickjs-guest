//! A small part of what `examples/stopfuzz` does, for every run of the tests: programs of the corpus and random programs of
//! promises are stopped in every way there is, and the machine goes on.
#[allow(dead_code)]
#[path = "../examples/stopfuzz/core.rs"]
mod core;
#[path = "../examples/stopfuzz/promises.rs"]
mod promises;

use core::*;
use fabric_engine::vm::steps::Program;

/// Without debug assertions there are fewer ways to stop a program, and each takes less time.
const ROUNDS: u64 = if cfg!(debug_assertions) { 1 } else { 4 };

fn on_a_big_stack(test: fn() -> Tally) {
    let thread = std::thread::Builder::new().stack_size(64 << 20).spawn(test);
    let t = thread.unwrap().join().unwrap();
    t.print();
    assert!(t.faults.is_empty());
    let stops: u64 = t.kinds.values().map(|k| k[1]).sum();
    assert!(stops > 100, "{stops}");
}

/// One program of some files, every time the same.
#[test]
fn programs_of_the_corpus_leave_nothing() {
    on_a_big_stack(|| {
        let (mut t, fresh) = (Tally::default(), fresh());
        for dir in ["corpus", "corpus/modules"] {
            let mut files: Vec<_> = std::fs::read_dir(format!("{}/{dir}", env!("CARGO_MANIFEST_DIR")))
                .unwrap()
                .map(|f| f.unwrap().path())
                .filter(|p| p.extension().is_some_and(|e| e == "js"))
                .collect();
            files.sort();
            for path in files.into_iter().step_by(6) {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                let mut rng = Rng::named(&name);
                let cases = cases(&std::fs::read_to_string(&path).unwrap());
                let case = &cases[rng.below(cases.len() as u64) as usize];
                if let Ok(p) = Program::parse(case) {
                    fuzz(&p, &name, ROUNDS, &fresh, &mut rng, &mut t);
                }
            }
        }
        t
    });
}

#[test]
fn every_promise_is_told_once() {
    on_a_big_stack(|| {
        let mut t = Tally::default();
        for seed in 0..40 {
            promises::one(seed, &mut t);
        }
        t
    });
}
