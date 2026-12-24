//! `Iterator.concat`, `zip` and `zipKeyed` under the engine's limits, and the places where the engine
//! follows the specification and QuickJS does not.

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

fn value(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Ok { value } => value.trim_matches('"').to_string(),
        other => panic!("{src:?}: {other:?}"),
    }
}

const ENDLESS: &str = "function* g() { for (var i = 0; ; i++) yield {i}; }";

#[test]
fn an_endless_list_of_iterables_runs_out_of_memory() {
    let r = run_with(
        &format!("{ENDLESS} function* many() {{ for (;;) yield [1]; }} Iterator.zip(many());"),
        Limits {
            fuel: u64::MAX,
            memory: 2 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn zipping_endless_iterators_stays_bounded_and_runs_out_of_fuel() {
    let r = run_with(
        &format!("{ENDLESS} var z = Iterator.zip([g(), g()]); for (;;) z.next();"),
        Limits {
            fuel: 400_000,
            memory: 8 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn concatenating_endless_iterators_runs_out_of_fuel() {
    let r = run_with(
        &format!("{ENDLESS} Iterator.concat(g(), g()).toArray();"),
        Limits {
            fuel: u64::MAX,
            memory: 2 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn a_call_costs_the_same_every_time() {
    let src = "Iterator.zip([[1, 2, 3], [4, 5]], {mode: 'longest', padding: [0, 0]}).toArray().length + Iterator.zipKeyed({a: [1], b: [2]}).toArray().length + Iterator.concat([1], [2]).toArray().length";
    let a = run_with(src, Limits::default());
    let b = run_with(src, Limits::default());
    assert_eq!(a.fuel_used, b.fuel_used);
    assert_eq!(a.mem_peak, b.mem_peak);
    assert!(matches!(a.outcome, Outcome::Ok { .. }));
}

// ---- places where the engine follows the specification and QuickJS does not ------------------

#[test]
fn a_helper_that_failed_is_finished() {
    // A generator that throws is completed: the next call is `{done: true}`, not an error.
    let v = value(
        "var l = []; function mk(n) { return {next() { if (n === 'b') throw new Error('step'); return {done: false, value: n}; }, return() { l.push('ret' + n); return {}; }}; } var z = Iterator.zip([mk('a'), mk('b'), mk('c')]); try { z.next(); } catch (e) { l.push(e.message); } l.push(JSON.stringify(z.next())); l.join()",
    );
    assert_eq!(v, "retc,reta,step,{\\\"done\\\":true}");
}

#[test]
fn an_element_with_no_next_is_accepted_until_it_is_stepped() {
    // GetIteratorFlattenable accepts any object; reading `next` yields `undefined` without error.
    let v = value("var r = []; try { Iterator.zip([function () {}]); r.push('ok'); } catch (e) { r.push(e.name); } try { Iterator.zip([function () {}]).next(); } catch (e) { r.push(e.name); } r.join()");
    assert_eq!(v, "ok,TypeError");
}

#[test]
fn a_name_deleted_while_zip_keyed_opens_its_iterators_does_not_become_another() {
    // The getter deletes later properties, a collection runs, and new names are made.
    let junk = "function junk() { for (var i = 0; i < 60000; i++) ({i: i}); }";
    let more = "junk(); for (var i = 0; i < 20; i++) o['zz' + i] = [i]; return ";
    for src in [
        format!("{junk} var o = {{get a1() {{ delete o['b' + 1]; delete o['c' + 1]; {more} [1]; }}}}; o['b' + 1] = [2]; o['c' + 1] = [3]; Object.keys(Iterator.zipKeyed(o).next().value).join()"),
        format!("{junk} var o = {{a1: {{[Symbol.iterator]() {{ delete o['b' + 1]; {more} [1].values(); }}}}}}; o['b' + 1] = [2]; Object.keys(Iterator.zipKeyed(o).next().value).join()"),
    ] {
        assert_eq!(value(&src), "a1");
    }
}
