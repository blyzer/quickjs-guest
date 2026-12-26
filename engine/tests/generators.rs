//! Generators: early errors (which a differential run cannot compare, since QuickJS's `eval`
//! is not available to the engine), the cost model, and the limits.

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

fn ok(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Ok { value } => value,
        other => panic!("{src:?}: {other:?}"),
    }
}

fn err(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Error { name, .. } => name,
        Outcome::SyntaxError { .. } => "SyntaxError".to_string(),
        Outcome::Unsupported { what } => format!("Unsupported: {what}"),
        other => panic!("{src:?}: {other:?}"),
    }
}

#[test]
fn early_errors() {
    for src in [
        "function* g(a = yield) {}",
        "function* g() { var yield; }",
        "function* g() { function yield() {} }",
        "function* g() { yield\n* 1 }",
        "function* g() { yield* }",
        "({ get *x() {} })",
        "({ *x }) ",
        "class C { *constructor() {} }",
        "class C { get *x() {} }",
        "function* g() { (yield) => 1 }",
        "function* g() { ({ yield }) }",
        "'use strict'; function yield() {}",
    ] {
        assert_eq!(err(src), "SyntaxError", "{src}");
    }
    // `yield` is an identifier outside a generator in sloppy code.
    assert_eq!(ok("var yield = 4; yield + 1"), "5");
    assert_eq!(
        ok("function* g() { function f() { var yield = 2; return yield; } yield f(); } g().next().value"),
        "2"
    );
}

#[test]
fn a_suspended_generator_is_charged_for_what_it_holds() {
    // Every suspended generator keeps its frame and stack slice, and the memory limit sees it.
    let src = "function* g() { var a = 1, b = 2, c = 3; yield a; yield b + c; } \
               var all = []; for (var i = 0; i < 1000000; i++) { var it = g(); it.next(); all.push(it); } all.length";
    let r = run_with(
        src,
        Limits {
            fuel: 2_000_000_000,
            memory: 8 * 1024 * 1024,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn finished_generators_give_their_memory_back() {
    // A generator that has run to completion holds only its fixed part, so a loop that makes
    // and drains many of them stays inside a small limit.
    let src = "function* g() { var big = [1, 2, 3, 4, 5, 6, 7, 8]; yield big.length; } \
               var n = 0; for (var i = 0; i < 20000; i++) { for (var v of g()) n += v; } n";
    let r = run_with(
        src,
        Limits {
            fuel: 2_000_000_000,
            memory: 4 * 1024 * 1024,
        },
    );
    match r.outcome {
        Outcome::Ok { value } => assert_eq!(value, "160000"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn collection_keeps_what_a_suspended_generator_holds() {
    let src =
        "function* g(i) { var o = { i: i, name: 'n' + i }; var junk = [o, [o]]; yield o.name; yield junk[1][0].i; } \
               var gens = []; for (var i = 0; i < 300; i++) { var it = g(i); it.next(); gens.push(it); } \
               var pile = []; for (var i = 0; i < 20000; i++) pile.push({ a: [i] }); \
               var s = 0; for (var i = 0; i < 300; i++) s += gens[i].next().value; s";
    let r = run_with(src, Limits::default());
    assert!(r.collections > 0, "the run should have collected");
    match r.outcome {
        Outcome::Ok { value } => assert_eq!(value, "44850"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_generator_that_resumes_itself_is_a_type_error_and_recovers() {
    let src = "var it; function* g() { try { it.next(); } catch (e) { yield e.constructor.name; } yield 'after'; } \
               it = g(); var a = it.next().value; var b = it.next().value; var c = it.next().done; [a, b, c].join()";
    assert_eq!(ok(src), "\"TypeError,after,true\"");
}

#[test]
fn deep_delegation_ends_in_a_range_error_not_a_crash() {
    let src = "function* d(n) { if (n == 0) { yield 'bottom'; return; } yield* d(n - 1); } \
               var r; try { r = d(5000).next().value; } catch (e) { r = e.constructor.name; } r";
    let v = ok(src);
    assert!(v == "\"bottom\"" || v == "\"RangeError\"", "{v}");
}

#[test]
fn deep_recursion_through_generator_bodies_is_bounded() {
    let src = "function* g(n) { if (n > 0) { for (var x of g(n - 1)) yield x; } else yield 'bottom'; } \
               var r; try { r = g(2000).next().value; } catch (e) { r = e.constructor.name; } r";
    let v = ok(src);
    assert!(v == "\"bottom\"" || v == "\"RangeError\"", "{v}");
}

#[test]
fn fuel_is_charged_per_resume() {
    let none = run_with(
        "function* g() { for (var i = 0; i < 0; i++) yield i; } var s = 0; for (var v of g()) s += v; s",
        Limits::default(),
    );
    let few = run_with(
        "function* g() { for (var i = 0; i < 100; i++) yield i; } var s = 0; for (var v of g()) s += v; s",
        Limits::default(),
    );
    let many = run_with(
        "function* g() { for (var i = 0; i < 10000; i++) yield i; } var s = 0; for (var v of g()) s += v; s",
        Limits::default(),
    );
    // The fixed cost of the realm is the same in all, so the differences are the resumes.
    let (few, many) = (few.fuel_used - none.fuel_used, many.fuel_used - none.fuel_used);
    assert!(few >= 100 && many >= 90 * few, "{few} {many}");
    // And a generator that never yields cannot run past the fuel limit.
    let r = run_with(
        "function* g() { while (true) {} } g().next()",
        Limits {
            fuel: 100_000,
            memory: 1 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn runs_are_deterministic() {
    let src = "function* g() { var a = yield 1; var b = yield a; return a + b; } var it = g(); it.next(); it.next(3); JSON.stringify(it.next(4))";
    let a = run_with(src, Limits::default());
    let b = run_with(src, Limits::default());
    assert_eq!(
        (a.fuel_used, a.mem_peak, a.fingerprint),
        (b.fuel_used, b.mem_peak, b.fingerprint)
    );
}
