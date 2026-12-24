//! Limits and cost of the small built-ins of `corpus/small-builtins.js`, and the text of a stack,
//! which differs from QuickJS because compiled code keeps no source positions.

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

fn run(src: &str) -> Report {
    run_with(src, Limits::default())
}

fn value(src: &str) -> String {
    match run(src).outcome {
        Outcome::Ok { value } => value.trim_matches('"').to_string(),
        other => panic!("{src:?}: {other:?}"),
    }
}

#[test]
fn a_stack_names_the_running_calls() {
    let src = "function f() { return new Error('m').stack; } var o = {g: () => f()}; o.g().split('\\n').join('|')";
    assert_eq!(value(src), "    at f|    at g|    at <eval>|");
}

#[test]
fn a_stack_lists_at_most_ten_calls() {
    let src = "function f(n) { return n ? f(n - 1) : new Error().stack; } f(500).split('\\n').length";
    assert_eq!(value(src), "11");
}

#[test]
fn a_stack_survives_collection() {
    let src = "function f() { return new Error('m'); } var e = f(); for (var i = 0; i < 200000; i++) ({a: [i]}); \
               e.stack.split('\\n')[0]";
    let r = run(src);
    assert!(r.collections > 0);
    assert_eq!(value(src), "    at f");
}

/// The records a reviver needs are accounted while they are used and given back afterwards.
#[test]
fn records_for_a_reviver_do_not_accumulate() {
    let src = |n: u32| {
        format!(
            "var t = '[' + Array(2000).fill('{{\"a\":1}}').join() + ']'; \
             for (var i = 0; i < {n}; i++) JSON.parse(t, function (k, v) {{ return v; }}); 1"
        )
    };
    let (few, many) = (run(&src(10)), run(&src(40)));
    assert!(matches!(many.outcome, Outcome::Ok { .. }));
    assert!(
        many.mem_peak < few.mem_peak + few.mem_peak / 10,
        "{} {}",
        few.mem_peak,
        many.mem_peak
    );
}

#[test]
fn records_for_a_reviver_count_against_the_limit() {
    let src = |reviver: &str| format!("var t = '[' + Array(20000).fill('1').join() + ']'; JSON.parse(t{reviver}); 1");
    let plain = run(&src(""));
    let limits = Limits {
        fuel: u64::MAX,
        memory: plain.mem_peak + 500_000,
    };
    let r = run_with(&src(", function (k, v) { return v; }"), limits);
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

/// A failed parse with a reviver gives its records back too.
#[test]
fn records_of_failed_parses_are_returned() {
    let src = |n: u32| {
        format!(
            "var t = '[' + Array(5000).fill('1').join() + ',x]', c = 0; \
             for (var i = 0; i < {n}; i++) try {{ JSON.parse(t, function (k, v) {{ return v; }}); }} catch (e) {{ c++; }} c"
        )
    };
    let (few, many) = (run(&src(20)), run(&src(100)));
    assert!(
        many.mem_peak < few.mem_peak + few.mem_peak / 10,
        "{} {}",
        few.mem_peak,
        many.mem_peak
    );
}

#[test]
fn an_endless_sum_or_grouping_stops_on_a_limit() {
    let endless = "function* g() { for (;;) yield 1; }";
    let limits = || Limits {
        fuel: 5_000_000,
        memory: 4 << 20,
    };
    let r = run_with(&format!("{endless} Math.sumPrecise(g())"), limits());
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
    let r = run_with(&format!("{endless} Object.groupBy(g(), x => x)"), limits());
    assert!(matches!(r.outcome, Outcome::Trap(_)), "{:?}", r.outcome);
}

#[test]
fn text_conversions_are_charged_and_bounded() {
    let fuel = |n: u32| run(&format!("new Uint8Array({n}).toBase64().length")).fuel_used;
    assert!(fuel(4_000_000) > fuel(4) + 100_000);
    let r = run_with(
        "new Uint8Array(1500000).toHex().length",
        Limits {
            fuel: u64::MAX,
            memory: 4 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

// Where the engine follows the specification and QuickJS does not.

/// `GroupBy` calls the callback with `this` undefined; QuickJS passes the constructor.
#[test]
fn group_by_calls_back_without_a_receiver() {
    let src = "var t = []; Object.groupBy([1], function () { 'use strict'; t.push(this === undefined); }); t.join()";
    assert_eq!(value(src), "true");
}

/// `GroupBy` closes the iterator when the callback or the key conversion throws; QuickJS leaves it open.
#[test]
fn group_by_closes_the_iterator_on_an_error() {
    let src =
        "var closed = 0, it = {[Symbol.iterator]() { return this; }, next() { return {done: false, value: 1}; }, \
               return() { closed++; return {}; }}; \
               try { Object.groupBy(it, () => { throw 1; }); } catch (e) {} \
               try { Object.groupBy(it, () => ({toString() { throw 2; }})); } catch (e) {} closed";
    assert_eq!(value(src), "2");
}

/// The value a repeated name ends with is the last one, and so is its source; QuickJS gives none.
#[test]
fn a_repeated_name_has_the_source_of_its_last_value() {
    let src = "var log = []; JSON.parse('{\"a\":1,\"b\":[2],\"a\":3.0,\"5\":4.0,\"b\":7.0}', \
               function (k, v, c) { log.push(k + '=' + c.source); return v; }); log.join('|')";
    assert_eq!(value(src), "5=4.0|a=3.0|b=7.0|=undefined");
}
