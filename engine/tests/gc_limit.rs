//! Collections near the memory limit. Garbage must not stop a run that has room for what it keeps, and
//! collections that come often because there is little room must be paid for in fuel.

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;

const MB: u64 = 1 << 20;

fn run(steps: &[&str], memory: u64) -> Report {
    let limits = Limits { fuel: 1 << 40, memory };
    Vm::run_steps(steps, limits)
}

/// Keep `live` one-element arrays, then make and drop `garbage` more.
fn churn(live: u32, garbage: u32) -> String {
    format!(
        "var k = []; for (var i = 0; i < {live}; i++) k.push([i]); for (var i = 0; i < {garbage}; i++) [i]; k.length"
    )
}

fn ok(r: &Report, value: &str) -> bool {
    r.outcome == Outcome::Ok { value: value.into() }
}

/// The most arrays that fit, found by trying.
fn most(memory: u64) -> u32 {
    let (mut lo, mut hi) = (0, (memory / 32) as u32);
    while lo + 1 < hi {
        let mid = lo + (hi - lo) / 2;
        if ok(&run(&[&churn(mid, 0)], memory), &mid.to_string()) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

#[test]
fn garbage_does_not_use_up_the_memory() {
    // 45 MB of live arrays under a limit of 80 MB: the next collection used to be due at the limit itself.
    let r = run(&[&churn(280_000, 500_000)], 80 * MB);
    assert!(ok(&r, "280000"), "{:?}", r.outcome);
    // The same with anything from a tenth to nearly all of the memory in use.
    let top = most(2 * MB);
    for per_mille in [100, 300, 340, 450, 490, 500, 510, 600, 800, 900, 990, 999] {
        let live = (top as u64 * per_mille / 1000) as u32;
        let r = run(&[&churn(live, 40_000)], 2 * MB);
        assert!(ok(&r, &live.to_string()), "{per_mille}: {:?}", r.outcome);
        assert!(r.mem_peak <= 2 * MB);
    }
}

#[test]
fn collections_near_the_limit_are_paid_for() {
    let top = most(2 * MB);
    let cost = |live: u32| {
        let (a, b) = (run(&[&churn(live, 0)], 2 * MB), run(&[&churn(live, 20_000)], 2 * MB));
        (b.fuel_used - a.fuel_used, (b.collections - a.collections) as u64)
    };
    let (plain, _) = cost(top / 10);
    for per_mille in [900, 990, 999] {
        let live = (top as u64 * per_mille / 1000) as u32;
        let (fuel, collections) = cost(live);
        // Each visits every live array, and all but a small part of each is unpaid.
        assert!(
            fuel >= plain + (collections - 1) * live as u64 * 8 / 10,
            "{per_mille}: {fuel} {collections}"
        );
        assert!(collections >= 4 * (per_mille - 800) / 100);
    }
    // A run with too little fuel for them stops.
    let limits = Limits {
        fuel: 5_000_000,
        memory: 2 * MB,
    };
    let r = Vm::run_steps(&[&churn(top - 20, 100_000)], limits);
    assert_eq!(r.outcome, Outcome::Trap(Trap::OutOfFuel));
}

#[test]
fn a_distant_limit_changes_nothing() {
    let src = churn(50_000, 200_000);
    let (a, b) = (run(&[&src], 64 * MB), run(&[&src], 1024 * MB));
    assert!(a.collections > 4);
    assert_eq!(
        (a.fuel_used, a.mem_peak, a.collections),
        (b.fuel_used, b.mem_peak, b.collections)
    );
}

#[test]
fn code_that_takes_the_room_brings_the_next_collection_forward() {
    // The second script's text is held outside the heap, after the point of the next collection was set.
    let first = churn(20_000, 0);
    let second = format!(
        "/*{}*/ for (var i = 0; i < 100000; i++) [i]; k.length",
        "x".repeat(400_000)
    );
    let r = run(&[&first, &second], 6 * MB);
    assert!(ok(&r, "20000"), "{:?}", r.outcome);
}

#[test]
fn one_allocation_larger_than_what_is_left_still_stops_the_run() {
    let twice = |between: &str| {
        let src = format!("var a = 'x'.repeat(2500000), b = a; {between} a = 'y'.repeat(2500000); a.length");
        run(&[&src], 4 * MB)
    };
    assert_eq!(twice("").outcome, Outcome::Trap(Trap::OutOfMemory));
    // What is garbage by then makes room for it.
    let r = twice("a = b = 0;");
    assert!(ok(&r, "2500000"), "{:?}", r.outcome);
}

#[test]
fn a_chain_of_weak_entries_takes_one_look_at_each() {
    // Each value is the key of the entry in front of it. One pass over them all for each link takes minutes.
    let src = "var n = 20000, ks = []; for (var i = 0; i < n; i++) ks.push({});
               var w = new WeakMap; for (var i = n - 1; i > 0; i--) w.set(ks[i - 1], ks[i]);
               var k = ks[0]; ks = 0; for (var i = 0; i < 1e6; i++) [i];
               for (var i = 1; i < n; i++) k = w.get(k); [typeof k, w.has(k)].join()";
    let start = std::time::Instant::now();
    let r = run(&[src], 64 * MB);
    assert!(ok(&r, "\"object,false\""), "{:?}", r.outcome);
    assert!(r.collections > 5, "{}", r.collections);
    let took = start.elapsed();
    assert!(took < std::time::Duration::from_secs(20), "{took:?}");
}

#[test]
fn places_that_dropped_values_left_do_not_make_collections_dear() {
    // The last of the objects keeps the places of all. Each collection visits them, and there used to be one for every 256 KB.
    let left =
        "function a(n) { var x = []; for (var i = 0; i < n; i++) x.push({}); return x[n - 1] } var k = a(500000);";
    let small = |memory| {
        let without = run(&[left], memory);
        let with = run(&[left, "for (var i = 0; i < 1500000; i++) [i]; typeof k"], memory);
        assert!(ok(&with, "\"object\""), "{:?}", with.outcome);
        (
            with.collections - without.collections,
            with.fuel_used - without.fuel_used,
        )
    };
    let (collections, fuel) = small(1024 * MB);
    assert!(collections <= 6, "{collections}");
    // Near the limit they come sooner and are paid for.
    let (_, near) = small(64 * MB);
    assert!(near < 3 * fuel, "{near} {fuel}");
}

#[test]
fn work_that_goes_from_kind_to_kind_does_not_grow_the_heap() {
    // One in 64 stays, so the places of the others are never at the end.
    let src = |kinds: &str| {
        format!(
            "var k = [], f = [{kinds}]; for (var r = 0; r < 6; r++) for (var i = 0; i < 100000; i++) \
             {{ var v = f[r % f.length](i); if (i % 64 == 0) k.push(v) }} k.length"
        )
    };
    let peak = |kinds| {
        let r = run(&[&src(kinds)], 1024 * MB);
        assert!(ok(&r, "9378"), "{:?}", r.outcome);
        r.mem_peak
    };
    let (one, three) = (peak("i => ({})"), peak("i => ({}), i => 'a' + i + 'b', i => Symbol()"));
    assert!(three < one + one / 2, "{three} {one}");
}
