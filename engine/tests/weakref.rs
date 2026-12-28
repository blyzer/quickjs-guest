//! `WeakRef` and `FinalizationRegistry`: what the differential corpus cannot show, because
//! QuickJS counts references and so answers when a target dies, not when a collection runs.
//!
//! Here a target dies in the collection that first finds it unreachable, a collection runs where
//! the program has allocated enough (a function of the program alone), `deref` keeps a target
//! alive until the job ends, and a cleanup callback runs as its own job after a collection found
//! a dead cell. Every program here is run twice and must give the same report.

use fabric_engine::budget::{Budget, Trap};
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;

/// Allocates enough short-lived objects to make the collector run many times.
const CHURN: &str = "function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }";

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

/// Run the steps twice, check the two runs agree on everything the host can see, and give the
/// value of the last step.
fn value(srcs: &[&str]) -> String {
    let a = steps(srcs, Limits::default());
    let b = steps(srcs, Limits::default());
    assert_eq!(
        (a.fuel_used, a.mem_peak, a.collections, a.fingerprint),
        (b.fuel_used, b.mem_peak, b.collections, b.fingerprint),
        "two runs of {srcs:?} differ"
    );
    match a.outcome {
        Outcome::Ok { value } => value.trim_matches('"').to_string(),
        other => panic!("{srcs:?}: {other:?}"),
    }
}

fn with_churn(body: &str) -> String {
    format!("{CHURN}\n{body}")
}

#[test]
fn a_target_seen_in_a_job_is_not_collected_during_it() {
    let s1 = with_churn("var wr; (function () { wr = new WeakRef({a: 1}); })(); churn(); var during = wr.deref() === undefined ? 'gone' : 'alive';");
    // The second step is a new job: the kept list was cleared, so the churn can take it.
    let s2 = "churn(); var after = wr.deref() === undefined ? 'gone' : 'alive'; during + '/' + after";
    assert_eq!(value(&[&s1, s2]), "alive/gone");
}

#[test]
fn deref_keeps_the_target_for_the_rest_of_the_job() {
    // The first step makes the reference and ends without a collection, so the target is still
    // there. In the second, `deref` comes first (its result is dropped) and the churn after it: the
    // target must outlive the churn, and in the next step (a new job) it may not.
    let s1 = with_churn("var wr; (function () { wr = new WeakRef({a: 1}); })();");
    // (The answer is compared at once so no stale stack slot holds the target by accident.)
    let s2 = "var seen = wr.deref() === undefined ? 'gone' : 'alive'; churn(); seen + '/' + (wr.deref() === undefined ? 'gone' : 'alive')";
    assert_eq!(value(&[&s1, s2]), "alive/alive");
    let s3 = "churn(); wr.deref() === undefined";
    assert_eq!(value(&[&s1, s2, s3]), "true");
}

#[test]
fn a_cleanup_callback_runs_after_the_target_is_collected_and_gets_the_held_value() {
    let s1 = with_churn(
        "var log = []; var fr = new FinalizationRegistry(function (h) { log.push(h.name); }); \
         (function () { fr.register({a: 1}, {name: 'one'}); fr.register({b: 2}, {name: 'two'}); })();",
    );
    // The callbacks run as a job, after the step that collected the targets.
    let s2 = "churn(); log.length";
    let s3 = "log.join()";
    assert_eq!(value(&[&s1, s2, s3]), "one,two");
}

#[test]
fn a_callback_does_not_run_inside_the_step_that_found_the_target_dead() {
    let s1 = with_churn(
        "var log = []; var fr = new FinalizationRegistry(function (h) { log.push(h); }); \
         (function () { fr.register({a: 1}, 'h'); })(); churn(); var inside = log.length;",
    );
    let s2 = "inside + '/' + log.length";
    assert_eq!(value(&[&s1, s2]), "0/1");
}

#[test]
fn a_registry_nothing_refers_to_calls_nothing_back() {
    let s1 = with_churn(
        "var log = []; (function () { var fr = new FinalizationRegistry(function (h) { log.push(h); }); fr.register({a: 1}, 'h'); })();",
    );
    let s2 = "churn(); log.length";
    let s3 = "churn(); log.length";
    assert_eq!(value(&[&s1, s2, s3]), "0");
}

#[test]
fn unregister_removes_the_cell_and_reports_whether_it_did() {
    let s1 = with_churn(
        "var log = []; var fr = new FinalizationRegistry(function (h) { log.push(h); }); var tok = {}; \
         (function () { fr.register({a: 1}, 'gone-quietly', tok); fr.register({b: 2}, 'also', tok); })(); \
         var first = fr.unregister(tok); var second = fr.unregister(tok);",
    );
    let s2 = "churn(); first + '/' + second + '/' + log.length";
    assert_eq!(value(&[&s1, s2]), "true/false/0");
}

#[test]
fn a_token_that_died_unregisters_nothing_but_the_callback_still_runs() {
    let s1 = with_churn(
        "var log = []; var fr = new FinalizationRegistry(function (h) { log.push(h); }); \
         (function () { fr.register({a: 1}, 'h', {}); })();",
    );
    let s2 = "churn(); 0";
    let s3 = "log.join()";
    assert_eq!(value(&[&s1, s2, s3]), "h");
}

#[test]
fn a_held_value_that_refers_to_its_target_keeps_it_alive_while_the_registry_is() {
    let s1 = with_churn(
        "var log = []; var fr = new FinalizationRegistry(function (h) { log.push(1); }); var wr; \
         (function () { var o = {a: 1}; wr = new WeakRef(o); fr.register(o, {ref: o}); })();",
    );
    let s2 = "churn(); 0";
    let s3 = "(wr.deref() === undefined ? 'gone' : 'alive') + '/' + log.length";
    assert_eq!(value(&[&s1, s2, s3]), "alive/0");
}

#[test]
fn symbols_are_held_so_they_are_never_cleared() {
    let s1 = with_churn(
        "var log = []; var fr = new FinalizationRegistry(function (h) { log.push(h); }); var wr; \
         (function () { var s = Symbol('k'); wr = new WeakRef(s); fr.register(s, 'sym'); })();",
    );
    let s2 = "churn(); 0";
    let s3 = "(wr.deref() === undefined ? 'gone' : typeof wr.deref()) + '/' + log.length";
    assert_eq!(value(&[&s1, s2, s3]), "symbol/0");
}

#[test]
fn a_registered_symbol_cannot_be_held_weakly() {
    let s = "var r = []; \
        try { new WeakRef(Symbol.for('x')); r.push('ok'); } catch (e) { r.push(e.constructor.name); } \
        try { new FinalizationRegistry(function () {}).register(Symbol.for('x'), 1); r.push('ok'); } catch (e) { r.push(e.constructor.name); } \
        try { new FinalizationRegistry(function () {}).register({}, 1, Symbol.for('x')); r.push('ok'); } catch (e) { r.push(e.constructor.name); } \
        try { new FinalizationRegistry(function () {}).unregister(Symbol.for('x')); r.push('ok'); } catch (e) { r.push(e.constructor.name); } \
        r.join()";
    assert_eq!(value(&[s]), "TypeError,TypeError,TypeError,TypeError");
}

#[test]
fn a_callback_that_throws_does_not_stop_the_others_or_the_run() {
    let s1 = with_churn(
        "var log = []; var fr = new FinalizationRegistry(function (h) { log.push(h); if (h === 'a') { throw new Error('boom'); } }); \
         (function () { fr.register({}, 'a'); fr.register({}, 'b'); fr.register({}, 'c'); })();",
    );
    let s2 = "churn(); 0";
    let s3 = "log.join()";
    assert_eq!(value(&[&s1, s2, s3]), "a,b,c");
}

#[test]
fn a_callback_may_allocate_enough_to_collect_and_still_see_its_held_value() {
    let s1 = with_churn(
        "var log = []; var fr = new FinalizationRegistry(function (h) { churn(); log.push(h.tag + ':' + h.items.length); }); \
         (function () { for (var i = 0; i < 3; i++) { fr.register({}, {tag: 't' + i, items: [1, 2, 3, i]}); } })();",
    );
    let s2 = "churn(); 0";
    let s3 = "log.join()";
    assert_eq!(value(&[&s1, s2, s3]), "t0:4,t1:4,t2:4");
}

#[test]
fn cells_are_charged_to_the_memory_budget_and_given_back() {
    // Without unregistering, 40,000 cells do not fit in a tiny budget: they are counted.
    let many = "var fr = new FinalizationRegistry(function () {}); var keep = []; \
        for (var i = 0; i < 40000; i++) { var o = {}; keep.push(o); fr.register(o, i); }";
    let r = steps(
        &[many],
        Limits {
            fuel: u64::MAX,
            memory: 1 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
    // Registering and unregistering the same one over and over fits, however many times.
    let again = "var fr = new FinalizationRegistry(function () {}); var o = {}; \
        for (var i = 0; i < 40000; i++) { fr.register(o, i, o); fr.unregister(o); } 'done'";
    let r = steps(
        &[again],
        Limits {
            fuel: u64::MAX,
            memory: 1 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Ok { .. }), "{:?}", r.outcome);
}

#[test]
fn a_chain_of_cleanups_that_never_ends_runs_out_of_fuel() {
    // Each callback registers a new target and so makes a new cleanup. The budget ends it.
    let s = with_churn(
        "var fr = new FinalizationRegistry(function () { fr.register({}, 0); churn(); }); fr.register({}, 0); churn();",
    );
    let r = steps(
        &[&s],
        Limits {
            fuel: 30_000_000,
            memory: 8 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn a_weak_ref_made_in_a_cleanup_callback_is_kept_until_that_job_ends() {
    let s1 = with_churn(
        "var seen; var fr = new FinalizationRegistry(function () { var o = {z: 1}; var w = new WeakRef(o); o = null; churn(); seen = w.deref() === undefined ? 'gone' : 'alive'; }); \
         (function () { fr.register({}, 0); })();",
    );
    let s2 = "churn(); 0";
    let s3 = "seen";
    assert_eq!(value(&[&s1, s2, s3]), "alive");
}

#[test]
fn promise_jobs_run_before_a_cleanup_and_order_is_fixed() {
    let s1 = with_churn(
        "var log = []; var fr = new FinalizationRegistry(function (h) { log.push('cleanup:' + h); }); \
         (function () { fr.register({}, 'x'); })();",
    );
    let s2 = "churn(); Promise.resolve().then(function () { log.push('promise'); }); 0";
    let s3 = "log.join()";
    assert_eq!(value(&[&s1, s2, s3]), "promise,cleanup:x");
}

#[test]
fn the_receiver_and_arguments_of_a_callback_are_as_the_specification_says() {
    let s1 = with_churn(
        "var info; var fr = new FinalizationRegistry(function () { 'use strict'; info = (this === undefined) + '/' + arguments.length; }); \
         (function () { fr.register({}, 7); })();",
    );
    let s2 = "churn(); 0";
    let s3 = "info";
    assert_eq!(value(&[&s1, s2, s3]), "true/1");
}

/// Register `n` cells whose targets are all dead, let the cleanup run, and say how long the whole
/// run took and how many callbacks ran.
fn cleanup_of(n: usize) -> (std::time::Duration, String) {
    let s1 = with_churn(&format!(
        "var calls = 0; var fr = new FinalizationRegistry(function (h) {{ calls++; }}); \
         (function () {{ for (var i = 0; i < {n}; i++) fr.register({{i: i}}, i); }})();"
    ));
    let limits = Limits {
        fuel: 4_000_000_000,
        memory: 512 << 20,
    };
    let t = std::time::Instant::now();
    let r = steps(&[&s1, "churn(); 0", "calls"], limits);
    let took = t.elapsed();
    match r.outcome {
        Outcome::Ok { value } => (took, value.trim_matches('"').to_string()),
        other => panic!("{other:?}"),
    }
}

#[test]
fn cleaning_a_big_registry_takes_time_in_proportion_to_its_size() {
    // Taking each due cell out of the middle of the list made this quadratic, and fuel never saw
    // it (one unit per cell): 80,000 cells took 4.5 s and 160,000 about 18 s while the fuel looked
    // the same. Four times the cells must now take about four times as long, not sixteen. The
    // best of two runs of each size keeps a busy machine from deciding the answer.
    let best = |n: usize| {
        let mut best = None;
        for _ in 0..2 {
            let (t, calls) = cleanup_of(n);
            assert_eq!(calls, n.to_string(), "every callback ran once");
            best = Some(best.map_or(t, |b: std::time::Duration| b.min(t)));
        }
        best.unwrap()
    };
    let (small, big) = (best(25_000), best(100_000));
    let ratio = big.as_secs_f64() / small.as_secs_f64().max(0.01);
    assert!(
        ratio < 9.0,
        "25,000 cells took {small:?} and 100,000 took {big:?}: the ratio {ratio:.1} is that of quadratic work"
    );
}

#[test]
fn a_callback_that_unregisters_a_cell_still_waiting_stops_its_callback() {
    // The cells are taken one at a time, as the specification says, so a callback can remove one
    // that is due and has not run yet.
    let s1 = with_churn(
        "var log = []; var tb = {}; var fr = new FinalizationRegistry(function (h) { log.push(h); if (h === 'a') { fr.unregister(tb); } }); \
         (function () { fr.register({}, 'a'); fr.register({}, 'b', tb); fr.register({}, 'c'); fr.register({}, 'd'); })();",
    );
    assert_eq!(value(&[&s1, "churn(); 0", "log.join()"]), "a,c,d");
}

#[test]
fn a_callback_that_registers_a_cell_does_not_disturb_the_walk() {
    // The new cell's target dies later, so it is cleaned by a later job, after the three that were due.
    let s1 = with_churn(
        "var log = []; var fr = new FinalizationRegistry(function (h) { log.push(h); if (h === 'a') { fr.register({}, 'n'); } }); \
         (function () { fr.register({}, 'a'); fr.register({}, 'b'); fr.register({}, 'c'); })();",
    );
    assert_eq!(value(&[&s1, "churn(); 0", "log.join()"]), "a,b,c");
    assert_eq!(value(&[&s1, "churn(); 0", "churn(); 0", "log.join()"]), "a,b,c,n");
}

/// What `unregister` takes out is given back, also where the fuel ends in the middle of it.
#[test]
fn unregister_gives_back_what_it_takes_wherever_it_is_stopped() {
    let setup =
        "var r = new FinalizationRegistry(() => 0), t = {}; for (let i = 0; i < 99; i++) r.register({}, i, t); 0";
    let mut stops = 0;
    for fuel in 0.. {
        let mut vm = Vm::new(Budget::unlimited()).unwrap();
        vm.run_source(setup);
        vm.heap.budget.begin(fuel, u64::MAX);
        let outcome = vm.run_source("r.unregister(t); 0");
        assert_eq!(vm.heap.recount(), vm.heap.budget.mem_used(), "with {fuel}: {outcome:?}");
        if !matches!(outcome, Outcome::Trap(_)) {
            break;
        }
        stops += 1;
    }
    assert!(stops > 100, "{stops}");
}
