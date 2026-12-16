//! Promises and the job queue: what the differential corpus cannot show. The queue and the
//! reactions on a promise are charged to the memory budget and returned when they run, jobs
//! cost fuel so a chain that never ends is stopped by the budget, the collector keeps what a
//! pending reaction holds, and nothing depends on addresses or run order.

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

fn value(srcs: &[&str], limits: Limits) -> String {
    match steps(srcs, limits).outcome {
        Outcome::Ok { value } => value,
        other => panic!("{srcs:?}: {other:?}"),
    }
}

#[test]
fn a_chain_of_jobs_that_never_ends_runs_out_of_fuel() {
    let r = steps(
        &["function f() { Promise.resolve().then(f); } f();"],
        Limits {
            fuel: 200_000,
            memory: 1 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn a_job_that_queues_two_more_runs_out_of_memory_or_fuel_not_the_machine() {
    let r = steps(
        &["function f() { Promise.resolve().then(f); Promise.resolve().then(f); } f();"],
        Limits {
            fuel: u64::MAX,
            memory: 1 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn a_million_pending_reactions_run_out_of_memory() {
    let r = steps(
        &["var p = new Promise(function () {}); for (var i = 0; ; i++) p.then(function () {});"],
        Limits {
            fuel: u64::MAX,
            memory: 1 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn memory_for_reactions_and_jobs_comes_back_when_they_have_run() {
    // Queue and run 3,000 jobs three times over. One round peaks near 1.15 MB and three rounds
    // near 2.0 MB (the collector lets the heap grow to twice its live size before it runs, so the
    // peak moves in steps with the realm). If the bytes did not come back, three rounds would
    // need about 3.4 MB, well past this budget.
    let round = "var n = 0; for (var i = 0; i < 3000; i++) Promise.resolve(i).then(function () { n++; });";
    let limits = Limits {
        fuel: u64::MAX,
        memory: 2_500_000,
    };
    let v = value(&[round, round, round, "n"], limits);
    assert_eq!(v, "3000");
}

#[test]
fn what_a_pending_reaction_holds_survives_collection() {
    // A tight budget forces collections while thousands of promises wait on one that settles
    // late; every callback still sees its own closed-over value.
    let setup = "var res; var gate = new Promise(function (r) { res = r; }); var sum = 0; \
                 for (var i = 0; i < 2000; i++) { (function (k) { var big = { k: k, pad: [1, 2, 3] }; \
                 gate.then(function () { sum += big.k + big.pad.length; }); })(i); } \
                 var junk; for (var j = 0; j < 20000; j++) junk = { a: j, b: [j] };";
    let r = steps(
        &[setup, "res(1);", "sum"],
        Limits {
            fuel: u64::MAX,
            memory: 4_000_000,
        },
    );
    match r.outcome {
        Outcome::Ok { value } => assert_eq!(value, (2000 * 1999 / 2 + 2000 * 3).to_string()),
        other => panic!("{other:?}"),
    }
    assert!(r.collections > 0, "the budget was meant to force collections");
}

#[test]
fn the_same_program_costs_the_same_every_time() {
    let src = "var log = []; Promise.all([1, Promise.resolve(2), new Promise(function (r) { r(3); })]) \
               .then(function (v) { log.push(v.join()); return Promise.reject(4); }) \
               .catch(function (e) { log.push(e); }).finally(function () { log.push('f'); });";
    let a = steps(&[src, "log.join()"], Limits::default());
    let b = steps(&[src, "log.join()"], Limits::default());
    assert_eq!(a.fuel_used, b.fuel_used);
    assert_eq!(a.mem_peak, b.mem_peak);
    assert_eq!(a.collections, b.collections);
    assert_eq!(a.fingerprint, b.fingerprint);
    match a.outcome {
        Outcome::Ok { value } => assert_eq!(value, "\"1,2,3,4,f\""),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_script_value_is_taken_before_its_jobs_run() {
    // The value a script ends with is read when the script ends; the jobs run after.
    assert_eq!(
        value(
            &[
                "var x = 'before'; Promise.resolve().then(function () { x = 'after'; }); x",
                "x"
            ],
            Limits::default()
        ),
        "\"after\""
    );
    match steps(
        &["var x = 'before'; Promise.resolve().then(function () { x = 'after'; }); x"],
        Limits::default(),
    )
    .outcome
    {
        Outcome::Ok { value } => assert_eq!(value, "\"before\""),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_error_thrown_in_a_job_does_not_change_the_script_result() {
    let r = steps(
        &["Promise.resolve().then(function () { throw new Error('late'); }); 42"],
        Limits::default(),
    );
    match r.outcome {
        Outcome::Ok { value } => assert_eq!(value, "42"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn deep_thenable_chains_do_not_overflow_the_native_stack() {
    // Each resolution goes through a job, not a native call, so depth costs time, not stack.
    let v = value(
        &[
            "var p = Promise.resolve(0); for (var i = 0; i < 20000; i++) p = p.then(function (x) { return x + 1; }); var out; p.then(function (x) { out = x; });",
            "out",
        ],
        Limits::default(),
    );
    assert_eq!(v, "20000");
}
