//! `chunks`, `windows`, `join` and `includes` under the engine's limits: an unbounded buffer, an
//! unbounded string and an endless search all stop on the budget, and a call costs the same
//! every time.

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

const ENDLESS: &str = "function* g() { for (var i = 0; ; i++) yield i; }";

#[test]
fn an_endless_chunk_runs_out_of_memory() {
    let r = run_with(
        &format!("{ENDLESS} g().chunks(4294967295).next()"),
        Limits {
            fuel: u64::MAX,
            memory: 2 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn an_endless_join_stops_on_the_budget() {
    let r = run_with(
        &format!("{ENDLESS} g().join(',')"),
        Limits {
            fuel: u64::MAX,
            memory: 2 << 20,
        },
    );
    let stopped = matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory))
        || matches!(&r.outcome, Outcome::Error { name, .. } if name == "RangeError");
    assert!(stopped, "{:?}", r.outcome);
}

#[test]
fn an_endless_search_runs_out_of_fuel() {
    let r = run_with(
        &format!("{ENDLESS} g().includes(-1)"),
        Limits {
            fuel: 200_000,
            memory: 1 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn windows_over_an_endless_iterator_stay_bounded() {
    let r = run_with(
        &format!("{ENDLESS} var w = g().windows(50); var n = 0; while (n < 20000) {{ w.next(); n++; }} n"),
        Limits::default(),
    );
    assert!(matches!(r.outcome, Outcome::Ok { .. }), "{:?}", r.outcome);
}

#[test]
fn a_call_costs_the_same_every_time() {
    let src = "[1, 2, 3, 4, 5].values().chunks(2).toArray().length + [1, 2, 3].values().windows(2).toArray().length + [1, 2].values().join('-').length";
    let a = run_with(src, Limits::default());
    let b = run_with(src, Limits::default());
    assert_eq!(a.fuel_used, b.fuel_used);
    assert!(matches!(a.outcome, Outcome::Ok { .. }));
}
