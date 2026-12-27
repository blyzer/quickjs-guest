//! `using`, `await using` and the stacks: where the engine follows the specification and QuickJS does not, and what the
//! differential corpus (`corpus/using.js`) cannot show: limits, accounting, a full call stack.

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;

const LARGE: Limits = Limits {
    fuel: u64::MAX,
    memory: 256 << 20,
};

/// Run the programs one after another, the jobs of each before the next.
fn steps(srcs: &[&str], limits: Limits, stress: bool) -> Report {
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn_scoped(s, || Vm::run_steps_with(srcs, limits, stress))
            .expect("spawn")
            .join()
            .expect("join")
    })
}

fn is(srcs: &[&str], want: &str) {
    for stress in [false, true] {
        match steps(srcs, LARGE, stress).outcome {
            Outcome::Ok { value } => assert_eq!(value, want, "{srcs:?} (stress {stress})"),
            other => panic!("{srcs:?} (stress {stress}): {other:?}"),
        }
    }
}

/// `DisposeResources` awaits `undefined` once for any number of async resources that are nothing. QuickJS takes one
/// more turn.
#[test]
fn nothing_waits_one_turn() {
    let turns = "Promise.resolve().then(() => log.push(1)).then(() => log.push(2)).then(() => log.push(3)); 0";
    let start = "var log = []; async function a() { {";
    let end = "} log.push('after'); } a(); log.push('sync');";
    for (body, want) in [
        ("await using x = null, y = undefined;", "sync,after,1,2,3"),
        (
            "await using x = null; using s = { [Symbol.dispose]() { log.push('s'); } };",
            "s,sync,after,1,2,3",
        ),
        // The sync one waits for the `null` after it, and the `null` before it waits again.
        (
            "await using x = null; using s = { [Symbol.dispose]() { log.push('s'); } }; await using y = null;",
            "sync,s,1,after,2,3",
        ),
        // Something was waited for already.
        (
            "await using x = null; await using y = { async [Symbol.asyncDispose]() { log.push('y'); } };",
            "y,sync,after,1,2,3",
        ),
        (
            "await using x = null; if (true) return log.push('ret');",
            "ret,sync,1,2,3",
        ),
    ] {
        is(
            &[&format!("{start}{body}{end}{turns}"), "log.join()"],
            &format!("\"{want}\""),
        );
    }
}

/// `%IteratorPrototype%[Symbol.dispose]` gives `undefined`. In QuickJS it gives what `return` gave.
#[test]
fn iterator_dispose_gives_nothing() {
    is(
        &["String({ __proto__: Iterator.prototype, return() { return 5; } }[Symbol.dispose]())"],
        "\"undefined\"",
    );
}

/// The promise of an async iterator's disposal takes one reaction on the promise `return` gave.
#[test]
fn async_iterator_dispose_waits() {
    is(
        &[
            "var log = [], P = Object.getPrototypeOf(Object.getPrototypeOf((async function* () {}).prototype)); \
             var go; var o = { __proto__: P, return(...a) { log.push(a.length); return new Promise(r => { go = r; }); } }; \
             o[Symbol.asyncDispose]().then(v => log.push(v)); log.push('sync'); 0",
            "log.push('go'); go(7); 0",
            "log.map(String).join()",
        ],
        "\"0,sync,go,undefined\"",
    );
}

/// Where there is no room to start the disposal, `disposeAsync` leaves the stack as it was.
#[test]
fn dispose_async_on_a_full_call_stack() {
    is(
        &[
            "var log = [], bad = 0; \
             function f() { \
               var s = new AsyncDisposableStack; s.defer(() => { log.push('ran'); }); \
               try { return f(); } catch (e) { \
                 try { s.disposeAsync(); if (!s.disposed) bad++; } catch (e) { if (s.disposed) bad++; else kept = s; } \
                 if (log.length < 3) throw 1; } } \
             var kept; new AsyncDisposableStack().disposeAsync(); f(); \
             if (kept) { var n = log.length; kept.disposeAsync(); if (log.length !== n + 1) bad++; } 0",
            "bad",
        ],
        "0",
    );
}

/// The object that holds what a stack disposes is not mistaken for a scope's own.
#[test]
fn a_stack_in_await_using_is_a_resource() {
    is(
        &[
            "var log = []; (async () => { var s = new AsyncDisposableStack; s.defer(() => { log.push('s'); }); \
             { await using x = s, y = { [Symbol.dispose]() { log.push('y'); } }; log.push('body'); } log.push(s.disposed); })(); 0",
            "log.join()",
        ],
        "\"body,y,s,true\"",
    );
}

#[test]
fn values_survive_collections() {
    is(
        &[
            "var junk = () => { for (var i = 0; i < 20; i++) [i]; }; var out = []; \
             function R(n) { return { get [Symbol.dispose]() { junk(); return () => { junk(); out.push(n); throw {n: n + 'e'}; }; } }; } \
             try { using a = R('a'), b = R('b'), c = R('c'); throw {n: 't'}; } \
             catch (e) { for (; e.error; e = e.suppressed) out.push(e.error.n); out.push(e.n); } \
             var s = new DisposableStack; s.use(R('x')); s.adopt({n: 'v'}, v => { junk(); out.push(v.n); throw {n: 've'}; }); \
             s = s.move(); junk(); \
             try { s.dispose(); } catch (e) { out.push(e.error.n, e.suppressed.n); } out.join()",
        ],
        "\"c,b,a,ae,be,ce,t,v,x,xe,ve\"",
    );
}

/// What a stack holds is counted, and given back.
#[test]
fn resources_are_counted() {
    let grow = "var s = new DisposableStack; for (;;) s.defer(Object);";
    let r = steps(
        &[grow],
        Limits {
            fuel: u64::MAX,
            memory: 4 << 20,
        },
        false,
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);

    let scopes = "async function f() { for (;;) { await using x = null; } } f();";
    let r = steps(
        &[scopes],
        Limits {
            fuel: 20_000_000,
            memory: 4 << 20,
        },
        false,
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);

    let again = "for (var i = 0; i < 300; i++) { var s = new DisposableStack; \
                 for (var j = 0; j < 500; j++) s.defer(Object); s.dispose(); s = s.disposed && null; } i";
    let r = steps(
        &[again],
        Limits {
            fuel: u64::MAX,
            memory: 2 << 20,
        },
        false,
    );
    assert!(
        matches!(&r.outcome, Outcome::Ok { value } if value == "300"),
        "{:?}",
        r.outcome
    );
}

/// A disposal loop that calls nothing of the script's still costs fuel.
#[test]
fn disposal_costs_fuel() {
    let fuel = |n: u32| {
        let src = format!("var s = new DisposableStack; for (var i = 0; i < {n}; i++) s.defer(Object); s.dispose(); 0");
        steps(&[&src], LARGE, false).fuel_used
    };
    let grow = |n: u32| {
        let src = format!("var s = new DisposableStack; for (var i = 0; i < {n}; i++) s.defer(Object); 0");
        steps(&[&src], LARGE, false).fuel_used
    };
    let (a, b) = (fuel(1000) - grow(1000), fuel(2000) - grow(2000));
    assert!(b - a >= 2000, "{a} {b}");
}
