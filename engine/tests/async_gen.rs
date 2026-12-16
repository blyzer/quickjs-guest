//! Async generators and `for await` under limits, and the places where the engine follows the
//! specification and QuickJS does not. A suspended async generator and every request waiting on
//! it are heap data charged to the memory budget; a body that never settles stops on the budget,
//! not on a cap; and nothing depends on addresses or run order.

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
fn a_loop_that_never_ends_runs_out_of_fuel() {
    let r = steps(
        &["async function* g() { for (;;) { await 0; yield 1; } } var it = g(); function f() { it.next().then(f); } f();"],
        Limits {
            fuel: 300_000,
            memory: 1 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn requests_that_pile_up_run_out_of_memory_not_the_machine() {
    // The body waits on a promise that never settles, so every `next` call queues.
    let r = steps(
        &["var p = new Promise(function () {}); async function* g() { await p; } var it = g(); for (;;) it.next();"],
        Limits {
            fuel: u64::MAX,
            memory: 1 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn memory_comes_back_when_the_requests_are_served() {
    let src = |n: u32| {
        format!(
            "async function* g() {{ for (var i = 0; i < {n}; i++) yield i; }} var it = g(); for (var i = 0; i < {n}; i++) it.next(); 1"
        )
    };
    let a = steps(&[&src(10)], big());
    let b = steps(&[&src(3000)], big());
    assert!(matches!(a.outcome, Outcome::Ok { .. }) && matches!(b.outcome, Outcome::Ok { .. }));
    // 3000 queued requests cost their bytes while they wait and give them back; what is left is
    // bounded by the queue's high-water mark, not by the number of requests served.
    assert!(b.mem_peak < a.mem_peak + 3000 * 600, "{} vs {}", b.mem_peak, a.mem_peak);
}

#[test]
fn an_unreachable_suspended_generator_with_waiting_requests_is_collected() {
    let src = "for (var i = 0; i < 3000; i++) { var it = (async function* () { await new Promise(function () {}); })(); it.next(); it.next(); } 1";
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
fn ten_thousand_yields_through_for_await_finish() {
    let v = value(
        &[
            "var n = 0; async function* g() { for (var i = 0; i < 10000; i++) yield i; } async function f() { for await (var x of g()) n += x; } f(); 1",
            "n",
        ],
        big(),
    );
    assert_eq!(v, "49995000");
}

#[test]
fn nested_delegation_does_not_overflow_the_native_stack() {
    let v = value(
        &[
            "var r; async function* g(n) { if (n > 0) yield* g(n - 1); yield n; } (async function () { var s = 0; for await (var x of g(40)) s += x; r = s; })().catch(function (e) { r = e.name; }); 1",
            "r",
        ],
        big(),
    );
    assert!(v == "820" || v == "\"RangeError\"", "{v}");
}

#[test]
fn the_same_program_costs_the_same_every_time() {
    let src = "async function* g() { try { yield 1; yield* [2, 3]; } finally { await 0; } } var s = 0; (async function () { for await (var x of g()) s += x; })(); 1";
    let a = steps(&[src, "s"], big());
    let b = steps(&[src, "s"], big());
    assert_eq!(
        (a.fuel_used, a.mem_peak, a.collections, a.fingerprint),
        (b.fuel_used, b.mem_peak, b.collections, b.fingerprint)
    );
}

// ---- where the engine follows the specification and QuickJS does not -----------------

#[test]
fn return_on_a_finished_generator_then_drains_the_queue() {
    // After `return(v)` has waited for `v`, the requests queued behind it are served.
    let v = value(
        &[
            "var log = []; async function* g() {} var it = g(); it.next().then(function () { it.return(Promise.resolve('v')).then(function (r) { log.push(r.value); }); it.next().then(function (r) { log.push(r.done); }); it.return('w').then(function (r) { log.push(r.value); }); });",
            "log.join()",
        ],
        big(),
    );
    assert_eq!(v, "\"v,true,w\"");
}

#[test]
fn an_error_from_next_does_not_close_a_for_await_iterator() {
    let v = value(
        &[
            "var log = []; var it = { [Symbol.asyncIterator]() { return this; }, next() { throw new RangeError('n'); }, return() { log.push('return'); return {}; } }; (async function () { try { for await (var x of it) {} } catch (e) { log.push(e.name); } })();",
            "log.join()",
        ],
        big(),
    );
    assert_eq!(v, "\"RangeError\"");
}

#[test]
fn a_sync_iterator_whose_next_throws_is_not_closed_by_for_await() {
    // The async-from-sync iterator rejects without closing; QuickJS calls `return` here.
    let v = value(
        &[
            "var log = []; var it = { [Symbol.iterator]() { return { next() { throw 'next-err'; }, return() { log.push('ret'); return {}; } }; } }; (async function () { try { for await (var x of it) {} } catch (e) { log.push(e); } })();",
            "log.join()",
        ],
        big(),
    );
    assert_eq!(v, "\"next-err\"");
}

#[test]
fn dynamic_function_text_cannot_close_the_function_early() {
    let v = value(
        &["var r = []; [['a', '}); (function () { '], ['a) { return 1 }, function (b', 'return 2'], ['', '}) + (function () {']].forEach(function (p) { try { Function.apply(null, p); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()"],
        big(),
    );
    assert_eq!(v, "\"SyntaxError,SyntaxError,SyntaxError\"");
}
