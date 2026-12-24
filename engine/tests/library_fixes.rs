//! Limits of the accessor methods of Annex B; what they compute is in `corpus/library-fixes.js`.

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;

fn run_with(src: &str, limits: Limits) -> Report {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || Vm::run(&src, limits))
        .unwrap()
        .join()
        .unwrap()
}

/// A proxy can claim to be its own prototype, so the walk may have no end.
#[test]
fn a_lookup_along_an_endless_chain_runs_out_of_fuel() {
    let r = run_with(
        "var p = new Proxy({}, {getPrototypeOf() { return p; }}); p.__lookupGetter__('x')",
        Limits {
            fuel: 2_000_000,
            memory: 16 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

/// The key and the object a trap returned are held while more script runs and collections happen.
#[test]
fn a_lookup_survives_collections_in_its_traps() {
    let src = "function junk() { for (var i = 0; i < 20000; i++) ({['t' + i]: [i]}); } \
               var n = 0; \
               function link() { return new Proxy({}, {getPrototypeOf() { junk(); return ++n < 6 ? link() : end; }}); } \
               var end = {get ['na' + 'me' + 1]() { return 1; }}; \
               typeof link().__lookupGetter__({toString() { return 'na' + 'me' + 1; }})";
    let r = run_with(src, Limits::default());
    assert!(r.collections > 0);
    match r.outcome {
        Outcome::Ok { value } => assert_eq!(value.trim_matches('"'), "function"),
        other => panic!("{other:?}"),
    }
}
