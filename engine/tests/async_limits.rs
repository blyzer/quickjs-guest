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
    // 2000 calls are all pending at once (their jobs run when the script ends), so the peak of one
    // batch grows with the number of calls: about 400 to 440 bytes each, depending on where the
    // collector's trigger falls. What must hold is that the memory is returned once the calls
    // finish. The peak of a session of repeated batches settles after the first few (garbage from
    // the last batch is collected when the next needs room); a leak would add about 800,000 bytes a
    // batch for ever.
    let batch = "async function f(i) { await 0; return i; } for (var i = 0; i < 2000; i++) f(i); 1";
    let one = steps(&[batch], big());
    let three = steps(&[batch, batch, batch], big());
    let six = steps(&[batch, batch, batch, batch, batch, batch], big());
    assert!(matches!(one.outcome, Outcome::Ok { .. }) && matches!(six.outcome, Outcome::Ok { .. }));
    assert!(
        six.mem_peak < three.mem_peak + 50_000,
        "{} vs {}",
        six.mem_peak,
        three.mem_peak
    );
    // And the cost while pending is bounded per call.
    let few = steps(
        &["async function f(i) { await 0; return i; } for (var i = 0; i < 10; i++) f(i); 1"],
        big(),
    );
    assert!(
        one.mem_peak < few.mem_peak + 2000 * 460,
        "{} vs {}",
        one.mem_peak,
        few.mem_peak
    );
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
