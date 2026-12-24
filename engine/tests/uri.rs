//! `encodeURI` and friends under the engine's limits: the work is charged in proportion to the
//! text, a doubling string runs out of memory instead of growing without bound, and the cost of a
//! call is the same every time.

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

fn fuel_of(src: &str) -> u64 {
    let r = run_with(src, Limits::default());
    assert!(matches!(r.outcome, Outcome::Ok { .. }), "{src:?}: {:?}", r.outcome);
    r.fuel_used
}

#[test]
fn the_cost_grows_with_the_length_of_the_text() {
    let short = fuel_of("var s = 'é'.repeat(100); encodeURIComponent(s).length");
    let long = fuel_of("var s = 'é'.repeat(100000); encodeURIComponent(s).length");
    assert!(long > short + 10_000, "{short} vs {long}");
}

#[test]
fn a_doubling_string_runs_out_of_memory() {
    let r = run_with(
        "var s = '\\u00e9'; while (true) s = encodeURIComponent(s + s);",
        Limits {
            fuel: u64::MAX,
            memory: 4 << 20,
        },
    );
    assert!(
        matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory))
            || matches!(&r.outcome, Outcome::Error { name, .. } if name == "RangeError"),
        "{:?}",
        r.outcome
    );
}

#[test]
fn a_runaway_loop_of_calls_runs_out_of_fuel() {
    let r = run_with(
        "while (true) decodeURIComponent(encodeURIComponent('a b'));",
        Limits {
            fuel: 100_000,
            memory: 1 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn a_call_costs_the_same_every_time() {
    let one = fuel_of("encodeURI('a b é'); 0");
    let again = fuel_of("encodeURI('a b é'); 0");
    assert_eq!(one, again);
}
