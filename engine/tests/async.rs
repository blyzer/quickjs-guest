//! Async functions and promises: where the engine follows the specification and QuickJS does
//! not, and what the differential corpus cannot show (limits, accounting, determinism).

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;

fn run_with(src: &str, limits: Limits) -> Report {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || Vm::run(&src, limits))
        .expect("spawn")
        .join()
        .expect("join")
}

/// Run `srcs` one after another on one machine, the jobs of each finishing before the next starts:
/// a script's own value is read before its jobs run, so what an async function did shows in a
/// later step.
fn steps(srcs: &[&str], limits: Limits) -> Report {
    let owned: Vec<String> = srcs.iter().map(|s| s.to_string()).collect();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            let refs: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
            Vm::run_steps(&refs, limits)
        })
        .expect("spawn")
        .join()
        .expect("join")
}

fn ok(src: &str) -> String {
    let r = run_with(
        src,
        Limits {
            fuel: u64::MAX,
            memory: 256 << 20,
        },
    );
    match r.outcome {
        Outcome::Ok { value } => value,
        other => panic!("{src}: {other:?}"),
    }
}

#[test]
fn an_await_whose_promise_resolve_throws_throws_into_the_body() {
    // The specification's `Await` runs `PromiseResolve`; if reading `constructor` throws, the
    // `await` throws it (QuickJS lets it escape past the `try`).
    let r = steps(
        &[
            "var out; var p = Promise.resolve(1); Object.defineProperty(p, 'constructor', { get() { throw 'cg'; } }); \
            async function f() { try { await p; } catch (e) { return e; } } f().then(function (v) { out = v; });",
            "out",
        ],
        Limits {
            fuel: u64::MAX,
            memory: 64 << 20,
        },
    );
    assert_eq!(r.outcome, Outcome::Ok { value: "\"cg\"".into() });
}

#[test]
fn a_script_that_ends_in_a_plain_value_still_runs_the_jobs_it_queued() {
    // The result is the value at the end of the script; the jobs run after it is read, and
    // their effects are visible to a later script on the same machine.
    let mut vm = Vm::new(fabric_engine::budget::Budget::new(u64::MAX, 64 << 20)).expect("vm");
    let a = vm.run_source("var log = []; Promise.resolve().then(function () { log.push('job'); }); log.length");
    assert_eq!(a, Outcome::Ok { value: "0".into() });
    let b = vm.run_source("log.length");
    assert_eq!(b, Outcome::Ok { value: "1".into() });
}

#[test]
fn an_await_that_never_settles_ends_the_script_instead_of_hanging() {
    // The suspended function stays in memory; the script's value is read and the run finishes.
    let r = run_with(
        "async function f() { await new Promise(function () {}); } f(); 1",
        Limits {
            fuel: u64::MAX,
            memory: 64 << 20,
        },
    );
    assert_eq!(r.outcome, Outcome::Ok { value: "1".into() });
}

#[test]
fn a_runaway_job_chain_runs_out_of_fuel() {
    let r = run_with(
        "function loop() { return Promise.resolve().then(loop); } loop()",
        Limits {
            fuel: 5_000_000,
            memory: 64 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn queued_jobs_and_reactions_are_charged_to_memory() {
    // A million pending reactions on one promise cannot fit in a small limit.
    let r = run_with(
        "var p = new Promise(function () {}); for (var i = 0; i < 1000000; i++) p.then(function () {}); 0",
        Limits {
            fuel: u64::MAX,
            memory: 8 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn memory_comes_back_when_settled_promises_and_finished_async_functions_die() {
    // Far more async calls than fit in the limit if each kept its state.
    let r = steps(
        &[
            "async function f(i) { await null; return i; } var total; \
             async function main() { var s = 0; for (var i = 0; i < 200000; i++) s += await f(i); return s; } \
             main().then(function (v) { total = v; });",
            "total",
        ],
        Limits {
            fuel: u64::MAX,
            memory: 6 << 20,
        },
    );
    assert_eq!(
        r.outcome,
        Outcome::Ok {
            value: "19999900000".into()
        }
    );
    assert!(r.collections > 0, "no collection ran");
}

#[test]
fn a_run_is_the_same_twice() {
    let src = "async function f(i) { await null; return i * 2; } var out = []; \
               for (var i = 0; i < 50; i++) f(i).then(function (v) { out.push(v); }); \
               Promise.all([f(1), f(2)]).then(function () { return out.length; })";
    let lim = || Limits {
        fuel: u64::MAX,
        memory: 64 << 20,
    };
    let (a, b) = (run_with(src, lim()), run_with(src, lim()));
    assert_eq!(a.outcome, b.outcome);
    assert_eq!(
        (a.fuel_used, a.mem_peak, a.collections),
        (b.fuel_used, b.mem_peak, b.collections)
    );
    assert_eq!(a.fingerprint, b.fingerprint);
}

#[test]
fn async_syntax_errors() {
    for src in [
        "async function f(a = await 1) {}",
        "async function f() { var await; }",
        "async function f() { return () => await 1; }",
        "async (a = await 1) => 1",
        "class C { async constructor() {} }",
        "async function* g() {}",
    ] {
        let r = run_with(
            src,
            Limits {
                fuel: u64::MAX,
                memory: 64 << 20,
            },
        );
        assert!(
            matches!(r.outcome, Outcome::SyntaxError { .. } | Outcome::Unsupported { .. }),
            "{src}: {:?}",
            r.outcome
        );
    }
}

#[test]
fn await_is_an_identifier_outside_async_functions() {
    assert_eq!(ok("var await = 4; function f() { return await + 1; } f()"), "5");
    assert_eq!(ok("var o = { await: 1 }; o.await"), "1");
}

#[test]
fn promise_try_gives_back_a_promise_of_the_same_constructor_as_it_is() {
    // The 2026 wording of `Promise.try` returns `PromiseResolve(C, result)`, so a promise of the
    // receiver's own constructor is not wrapped. QuickJS 0.18 still wraps it, so this is pinned
    // here and not in the differential corpus.
    assert_eq!(
        ok("var s = Promise.resolve(1); Promise.try(function () { return s; }) === s"),
        "true"
    );
    assert_eq!(
        ok("class S extends Promise {} var t = S.resolve(1); S.try(function () { return t; }) === t"),
        "true"
    );
    assert_eq!(
        ok("class S extends Promise {} var t = S.resolve(1); Promise.try(function () { return t; }) === t"),
        "false"
    );
}
