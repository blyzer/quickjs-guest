//! `Map`, `Set` and `JSON`: what the differential corpus cannot show. Resource accounting (a
//! collection's bytes are charged while it grows and returned when it shrinks or dies), the
//! limits that stop a runaway program, and that nothing depends on addresses or run order.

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

#[test]
fn a_big_map_runs_out_of_memory_instead_of_growing_without_bound() {
    let r = run_with(
        "var m = new Map(); for (var i = 0; ; i++) m.set(i, i);",
        Limits {
            fuel: u64::MAX,
            memory: 1 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn a_runaway_set_loop_runs_out_of_fuel() {
    let r = run_with(
        "var s = new Set(); while (true) { s.add(1); s.delete(1); }",
        Limits {
            fuel: 50_000,
            memory: 1 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn hashing_a_long_string_key_is_charged_by_its_length() {
    // The same number of lookups costs more fuel when the keys are 100 times longer.
    let short = run_with(
        "var m = new Map([['a', 1]]); for (var i = 0; i < 50; i++) m.get('a');",
        Limits::default(),
    );
    let long = run_with(
        "var k = 'a'.repeat(20000); var m = new Map([[k, 1]]); for (var i = 0; i < 50; i++) m.get(k);",
        Limits::default(),
    );
    assert!(
        long.fuel_used > short.fuel_used + 20_000,
        "{} vs {}",
        long.fuel_used,
        short.fuel_used
    );
}

#[test]
fn memory_comes_back_when_a_collection_shrinks_or_dies() {
    // The peak is what is held at the most; building and dropping a big map again and again must
    // not raise it above one round's worth.
    let one = "var m = new Map(); for (var i = 0; i < 5000; i++) m.set(i, i); m.size";
    let many =
        "for (var r = 0; r < 8; r++) { var m = new Map(); for (var i = 0; i < 5000; i++) m.set(i, i); m.clear(); } 0";
    let a = run_with(one, Limits::default());
    let b = run_with(many, Limits::default());
    assert!(
        b.mem_peak < a.mem_peak + a.mem_peak / 4,
        "one round {} bytes, eight rounds {} bytes",
        a.mem_peak,
        b.mem_peak
    );
    let dead = run_with(
        "for (var r = 0; r < 8; r++) { var s = new Set(); for (var i = 0; i < 5000; i++) s.add(i); s = null; } 0",
        Limits::default(),
    );
    assert!(dead.mem_peak < a.mem_peak * 3, "{} vs {}", dead.mem_peak, a.mem_peak);
}

#[test]
fn deleting_and_adding_for_a_long_time_does_not_leak_entries() {
    // A queue: the table is rebuilt as tombstones pile up, so the size stays near the live count.
    let empty = run_with("new Map().size", Limits::default());
    let r = run_with(
        "var m = new Map(); for (var i = 0; i < 200000; i++) { m.set(i, i); if (i >= 10) m.delete(i - 10); } m.size",
        Limits::default(),
    );
    assert_eq!(r.outcome, Outcome::Ok { value: "10".into() });
    assert!(
        r.mem_peak < empty.mem_peak + 20_000,
        "{} {}",
        r.mem_peak,
        empty.mem_peak
    );
}

#[test]
fn a_run_is_the_same_twice() {
    let src = "var m = new Map(); for (var i = 0; i < 3000; i++) { m.set('k' + (i * 7919 % 1013), {i: i}); if (i % 5 == 0) m.delete('k' + (i % 300)); } var s = new Set(m.keys()); [m.size, s.size, JSON.stringify(Array.from(m.keys()).slice(0, 5))]";
    let a = run_with(src, Limits::default());
    let b = run_with(src, Limits::default());
    assert_eq!(a.outcome, b.outcome);
    assert_eq!(
        (a.fuel_used, a.mem_peak, a.collections, a.fingerprint),
        (b.fuel_used, b.mem_peak, b.collections, b.fingerprint)
    );
}

#[test]
fn iteration_order_does_not_depend_on_the_keys_hashes() {
    assert_eq!(
        ok("Array.from(new Set(['b', 3, 'a', 1, {}.x, null, 2.5, 'c'])).map(String).join()"),
        "\"b,3,a,1,undefined,null,2.5,c\""
    );
}

#[test]
fn json_nesting_is_capped_instead_of_overflowing_the_stack() {
    let r = run_with(
        "var s = ''; for (var i = 0; i < 100000; i++) s += '['; var r; try { JSON.parse(s); } catch (e) { r = e.name; } r",
        Limits::default(),
    );
    assert_eq!(
        r.outcome,
        Outcome::Ok {
            value: "\"RangeError\"".into()
        }
    );
    let r = run_with(
        "var a = []; for (var i = 0; i < 100000; i++) a = [a]; var r; try { JSON.stringify(a); } catch (e) { r = e.name; } r",
        Limits::default(),
    );
    assert_eq!(
        r.outcome,
        Outcome::Ok {
            value: "\"RangeError\"".into()
        }
    );
}

#[test]
fn json_output_is_charged_and_bounded() {
    let r = run_with(
        "var big = []; for (var i = 0; i < 200000; i++) big.push('x'.repeat(10)); JSON.stringify(big).length",
        Limits {
            fuel: u64::MAX,
            memory: 1 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
    let r = run_with(
        "var big = []; for (var i = 0; i < 2000; i++) big.push(i); for (var j = 0; j < 100000; j++) JSON.stringify(big);",
        Limits {
            fuel: 2_000_000,
            memory: 64 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn a_weak_map_does_not_keep_dead_keys_alive() {
    // Three hundred thousand dead keys (about 90 MB) would not fit in the limit if the map held
    // them. The limit leaves room for the entries a collection empties but the next insert has not
    // yet compacted, so where the collector happens to run does not decide the result.
    let r = run_with(
        "var w = new WeakMap(); for (var i = 0; i < 300000; i++) w.set({i: i}, [i, i]); w.has({})",
        Limits {
            fuel: u64::MAX,
            memory: 16 << 20,
        },
    );
    assert_eq!(r.outcome, Outcome::Ok { value: "false".into() });
    assert!(r.collections > 0, "no collection ran");
    // The same loop with a Map keeps every key, so it must run out of memory.
    let r = run_with(
        "var m = new Map(); for (var i = 0; i < 300000; i++) m.set({i: i}, [i, i]); 0",
        Limits {
            fuel: u64::MAX,
            memory: 16 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn a_weak_map_keeps_a_value_alive_while_its_key_is_reachable() {
    // Each value is reachable only through the previous key; the collector must follow the chain
    // (an ephemeron), including across several collections.
    let r = run_with(
        "var w = new WeakMap(), root = {}, k = root; for (var i = 0; i < 2000; i++) { var next = {i: i, pad: [i, i, i]}; w.set(k, next); k = next; } \
         for (var j = 0; j < 40000; j++) { var junk = {j: [j]}; } \
         var n = 0, cur = root; while (w.has(cur)) { cur = w.get(cur); n++; } [n, cur.i]",
        Limits {
            fuel: u64::MAX,
            memory: 4 << 20,
        },
    );
    assert_eq!(
        r.outcome,
        Outcome::Ok {
            value: "[2000,1999]".into()
        }
    );
    assert!(r.collections > 0, "no collection ran");
}

#[test]
fn a_weak_map_whose_only_reference_to_a_key_is_its_own_value_lets_both_go() {
    let r = run_with(
        "var w = new WeakMap(); for (var i = 0; i < 100000; i++) { var a = {}; w.set(a, {back: a, pad: [i]}); } 1",
        Limits {
            fuel: u64::MAX,
            memory: 4 << 20,
        },
    );
    assert_eq!(r.outcome, Outcome::Ok { value: "1".into() });
}

#[test]
fn a_weak_map_that_loses_its_keys_is_compacted_by_the_collection() {
    // Dead keys leave tombstones in the entries; the collector compacts a weak map that lost
    // most of them, so the footprint follows what is alive and a tight limit is enough.
    let r = run_with(
        "var w = new WeakMap(); for (var i = 0; i < 300000; i++) w.set({i: i}, [i, i]); w.has({})",
        Limits {
            fuel: u64::MAX,
            memory: 3 << 20,
        },
    );
    assert_eq!(r.outcome, Outcome::Ok { value: "false".into() });
}

/// What one more run of `body` costs, after `setup`.
fn cost(setup: &str, body: &str) -> u64 {
    let fuel = |times: u32| {
        let r = run_with(
            &format!("{setup}; for (var i = 0; i < {times}; i++) {{ {body} }} 1"),
            Limits::default(),
        );
        assert!(matches!(r.outcome, Outcome::Ok { .. }), "{body:?}: {:?}", r.outcome);
        r.fuel_used
    };
    (fuel(30) - fuel(10)) / 20
}

/// `n` deleted entries before a live one, all behind what `front` puts first.
fn with_deleted(front: &str, n: u32) -> String {
    format!(
        "var m = new Map; {front}; for (var i = 0; i < {n}; i++) m.set(i, i); m.set('last', 1); \
         for (var i = 0; i < {n}; i++) m.delete(i); function all() {{ m.forEach(function () {{}}); }}"
    )
}

#[test]
fn passing_over_deleted_entries_is_charged() {
    let front = "m.set('first', 1)";
    let (few, many) = ("var k = m.keys(); k.next(); k.next()", "all()");
    for body in [few, many] {
        let more = cost(&with_deleted(front, 4000), body) - cost(&with_deleted(front, 10), body);
        assert!((120..=130).contains(&more), "{body:?}: {more}");
    }
}

#[test]
fn deleted_entries_in_front_are_passed_over_once() {
    for body in ["m.keys().next()", "all()"] {
        assert_eq!(
            cost(&with_deleted("", 4000), body),
            cost(&with_deleted("", 10), body),
            "{body:?}"
        );
    }
}

#[test]
fn a_long_bigint_key_is_charged_by_its_length() {
    let setup = |bits: u32| format!("var a = 1n << {bits}n, b = 1n << {bits}n, m = new Map([[a, 1]])");
    // 100,000 bits are 3,125 limbs: hashed once, and compared when the other cell is equal.
    let more = |body: &str| cost(&setup(100_000), body) - cost(&setup(10), body);
    assert_eq!(more("m.get(a)"), 3125 / 16);
    assert_eq!(more("m.get(b)"), 2 * (3125 / 16));
    assert_eq!(more("a === b"), 3125 / 16);
    assert_eq!(more("a === a"), 0);
}
