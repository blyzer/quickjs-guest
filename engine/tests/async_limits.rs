//! Async functions under limits: what the differential corpus cannot show. A suspended call is a saved
//! frame charged to the memory budget and returned when it finishes or is collected, awaits
//! cost fuel so a loop that never settles stops on the budget, and deep recursion through
//! async calls ends in an error, not a crash.

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;

fn steps(srcs: &[&str], limits: Limits) -> Report {
    let owned: Vec<String> = srcs.iter().map(|s| s.to_string()).collect();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            let refs: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
            Vm::run_steps(&refs, limits)
        })
        .unwrap()
        .join()
        .unwrap()
}

fn big() -> Limits {
    Limits {
        fuel: u64::MAX,
        memory: 64 << 20,
    }
}

fn value(srcs: &[&str], limits: Limits) -> String {
    match steps(srcs, limits).outcome {
        Outcome::Ok { value } => value,
        other => panic!("{srcs:?}: {other:?}"),
    }
}

#[test]
fn an_async_loop_that_never_ends_runs_out_of_fuel() {
    let r = steps(
        &["async function f() { for (;;) { await 0; } } f();"],
        Limits {
            fuel: 200_000,
            memory: 1 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn calls_that_never_settle_run_out_of_memory_not_the_machine() {
    let r = steps(
        &["var p = new Promise(function () {}); async function f() { await p; } for (;;) f();"],
        Limits {
            fuel: u64::MAX,
            memory: 1 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn memory_comes_back_when_the_calls_finish() {
    let a = steps(
        &["async function f(i) { await 0; return i; } for (var i = 0; i < 10; i++) f(i); 1"],
        big(),
    );
    let b = steps(
        &["async function f(i) { await 0; return i; } for (var i = 0; i < 2000; i++) f(i); 1"],
        big(),
    );
    assert!(matches!(a.outcome, Outcome::Ok { .. }) && matches!(b.outcome, Outcome::Ok { .. }));
    assert!(b.mem_peak < a.mem_peak + 2000 * 400, "{} vs {}", b.mem_peak, a.mem_peak);
}

#[test]
fn a_suspended_call_nobody_can_reach_is_collected() {
    let src =
        "var n = 0; for (var i = 0; i < 3000; i++) { (async function () { await new Promise(function () {}); })(); } 1";
    let r = steps(
        &[src],
        Limits {
            fuel: u64::MAX,
            memory: 2 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Ok { .. }), "{:?}", r.outcome);
    assert!(r.collections > 0);
}

#[test]
fn a_chain_of_20000_awaits_finishes() {
    let v = value(
        &[
            "var n = 0; async function f() { for (var i = 0; i < 20000; i++) await i; n = i; } f(); 1",
            "n",
        ],
        big(),
    );
    assert_eq!(v, "20000");
}

#[test]
fn deep_recursion_through_async_calls_is_an_error_not_a_crash() {
    let v = value(
        &["var r; async function f(n) { if (n === 0) return 0; return 1 + await f(n - 1); } f(100000).then(function (v) { r = 'ok'; }, function (e) { r = e.name; }); 1", "r"],
        big(),
    );
    assert!(
        v == "\"RangeError\"" || v == "\"InternalError\"" || v == "\"ok\"",
        "{v}"
    );
}

#[test]
fn the_same_program_costs_the_same_every_time() {
    let src = "async function f(i) { await 0; try { await Promise.reject(i); } catch (e) { return e; } } var s = 0; for (var i = 0; i < 100; i++) f(i).then(function (v) { s += v; }); 1";
    let a = steps(&[src, "s"], big());
    let b = steps(&[src, "s"], big());
    assert_eq!(
        (a.fuel_used, a.mem_peak, a.collections, a.fingerprint),
        (b.fuel_used, b.mem_peak, b.collections, b.fingerprint)
    );
}
