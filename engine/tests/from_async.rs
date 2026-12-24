//! `Array.fromAsync` under limits, and the places where the engine follows the specification and
//! QuickJS does not. The function is script compiled on first use, so its first call is charged for
//! the compile and later calls are not; an iterator that never ends stops on the budget; and
//! nothing depends on addresses or run order.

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

fn value(srcs: &[&str]) -> String {
    match steps(srcs, big()).outcome {
        Outcome::Ok { value } => value.trim_matches('"').to_string(),
        other => panic!("{srcs:?}: {other:?}"),
    }
}

#[test]
fn an_endless_async_iterator_runs_out_of_memory() {
    let r = steps(
        &["var it = {[Symbol.asyncIterator]() { return {next() { return {done: false, value: {pad: 1}}; }}; }}; var out; Array.fromAsync(it).then(function (a) { out = a; });"],
        Limits {
            fuel: u64::MAX,
            memory: 2 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn an_endless_async_iterator_runs_out_of_fuel() {
    let r = steps(
        &["var it = {[Symbol.asyncIterator]() { return {next() { return {done: false, value: 1}; }}; }}; Array.fromAsync(it, function () { return 1; });"],
        Limits {
            fuel: 300_000,
            memory: 64 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn only_the_first_call_pays_for_compiling() {
    let one = steps(&["Array.fromAsync([1]); 0"], big()).fuel_used;
    let two = steps(&["Array.fromAsync([1]); Array.fromAsync([1]); 0"], big()).fuel_used;
    let three = steps(
        &["Array.fromAsync([1]); Array.fromAsync([1]); Array.fromAsync([1]); 0"],
        big(),
    )
    .fuel_used;
    let first = one;
    let second = two - one;
    let third = three - two;
    assert_eq!(second, third, "a later call costs the same every time");
    assert!(
        first > second * 5,
        "the first call carries the compile: {first} vs {second}"
    );
}

#[test]
fn a_run_costs_the_same_every_time() {
    let src =
        "var out = []; Array.fromAsync([1, 2, 3], function (x) { return x + 1; }).then(function (a) { out = a; });";
    let a = steps(&[src, "out.join()"], big());
    let b = steps(&[src, "out.join()"], big());
    assert_eq!(a.fuel_used, b.fuel_used);
    assert_eq!(a.mem_peak, b.mem_peak);
}

#[test]
fn a_program_that_replaces_the_globals_cannot_change_it() {
    let v = value(&[
        "var out = []; var A = Array.fromAsync; Promise = function () { throw 1; }; Symbol = undefined; Reflect = undefined; Object.defineProperty = undefined; A([1, 2]).then(function (a) { out = a; });",
        "out.join()",
    ]);
    assert_eq!(v, "1,2");
}

// ---- places where the engine follows the specification and QuickJS does not ------------------

#[test]
fn an_error_from_next_does_not_close_the_iterator() {
    // IteratorStep failing is not an abrupt completion of the loop body: `return` is not called.
    let v = value(&[
        "var log = []; var it = {[Symbol.asyncIterator]() { return {next() { throw new Error('nx'); }, return() { log.push('return'); return {}; }}; }}; Array.fromAsync(it).catch(function (e) { log.push(e.message); });",
        "log.join()",
    ]);
    assert_eq!(v, "nx");
}

#[test]
fn a_throwing_return_does_not_replace_the_first_error() {
    // AsyncIteratorClose with a throw completion returns that completion, whatever `return` does.
    let v = value(&[
        "var log = []; var it = {[Symbol.asyncIterator]() { return {next() { return {done: false, value: 1}; }, return() { throw new Error('closing'); }}; }}; Array.fromAsync(it, function () { throw new Error('first'); }).catch(function (e) { log.push(e.message); });",
        "log.join()",
    ]);
    assert_eq!(v, "first");
}

#[test]
fn an_iterator_result_that_is_not_an_object_rejects() {
    let v = value(&[
        "var log = []; var it = {[Symbol.asyncIterator]() { return {next() { return 1; }}; }}; Array.fromAsync(it).catch(function (e) { log.push(e.name); });",
        "log.join()",
    ]);
    assert_eq!(v, "TypeError");
}

#[test]
fn a_length_is_converted_with_tolength_and_this_must_be_a_constructor() {
    let v = value(&[
        "var log = []; Array.fromAsync({length: -1}).then(function (a) { log.push('neg:' + a.length); }); Array.fromAsync({length: 2.7, 0: 1, 1: 2}).then(function (a) { log.push('frac:' + a.length); }); Array.fromAsync.call(() => 1, [1]).then(function (a) { log.push('arrow:' + Array.isArray(a)); }); Array.fromAsync.call(Math.max, [1]).then(function (a) { log.push('native:' + Array.isArray(a)); });",
        "log.join()",
    ]);
    assert_eq!(v, "neg:0,frac:2,arrow:true,native:true");
}
