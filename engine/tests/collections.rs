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
        assert!((495..=505).contains(&more), "{body:?}: {more}");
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

// ---- the set methods: where V8 or QuickJS leave the specification, and limits ----

const SET_METHODS: [&str; 7] = [
    "union",
    "intersection",
    "difference",
    "symmetricDifference",
    "isSubsetOf",
    "isSupersetOf",
    "isDisjointFrom",
];

/// A result that is a text, without the quotes that the host puts around it, or a number.
fn text(src: &str) -> String {
    ok(src).trim_matches('"').to_string()
}

#[test]
fn set_methods_copy_the_receiver_when_the_specification_does() {
    // `union` and `symmetricDifference` copy it after they have called `keys`, `difference` before.
    let changed = "{size: 1, has() {}, keys() { a.add(9); a.delete(1); return [5].values() }}";
    for (method, want) in [
        ("union", "2,3,9,5"),
        ("symmetricDifference", "2,3,9,5"),
        ("difference", "1,2,3"),
    ] {
        let src = format!("var a = new Set([1, 2, 3]); [...a.{method}({changed})].join()");
        assert_eq!(text(&src), want, "{method}");
    }
    // `difference` asks for every value of its copy.
    let src = "var a = new Set([1, 2, 3]), seen = []; \
               var r = a.difference({size: 9, has(v) { seen.push(v); a.clear(); a.add(v + 10); return v === 2 }, keys() {}}); \
               [...r].join() + '|' + seen.join()";
    assert_eq!(text(src), "1,3|1,2,3");
    // The size is rounded towards zero before its sign is looked at.
    assert_eq!(
        text("new Set([1]).union({size: -0.5, has() {}, keys: () => [2].values()}).size"),
        "2"
    );
}

#[test]
fn set_methods_work_on_keys_that_collide() {
    // The numbers whose bits hash to a multiple of 2^32, as in `corpus/collections.js`.
    let src = "var a = new Set(keys.slice(0, 200)), b = new Set(keys.slice(100)); \
        var same = (s, l) => s.size === l.length && [...s].every((v, i) => v === l[i]) && l.every(v => s.has(v)) && !s.has(0.1); \
        [same(a.union(b), keys), same(a.intersection(b), keys.slice(100, 200)), same(a.difference(b), keys.slice(0, 100)), \
         same(a.symmetricDifference(b), [...keys.slice(0, 100), ...keys.slice(200)]), a.isSubsetOf(a.union(b)), a.isDisjointFrom(b), \
         same(a.difference(new Set(keys.slice(3))), keys.slice(0, 3))].join()";
    let src = format!("{}; {src}", colliding(300));
    assert_eq!(text(&src), "true,true,true,true,true,false,true");
}

#[test]
fn set_methods_stop_at_the_limits() {
    let own = "var n = 0, a = new Set(); for (var i = 0; i < 9; i++) a.add(i);";
    // An iterator without an end, and a `has` that adds a value for each that it is asked for.
    let endless = |value: &str| format!("{{size: 0, has() {{}}, keys: () => ({{next: () => ({{value: {value}}})}})}}");
    let grown =
        |says: bool| format!("{{size: 1 / 0, has(v) {{ a.delete(v); a.add(v + 1); return {says} }}, keys() {{}}}}");
    for (method, other) in [
        ("union", endless("n++")),
        ("symmetricDifference", endless("n++")),
        ("difference", endless("n++")),
        ("intersection", endless("n++")),
        ("isSupersetOf", endless("n++ % 9")),
        ("isDisjointFrom", endless("-1")),
        ("intersection", grown(true)),
        ("isSubsetOf", grown(true)),
        ("isDisjointFrom", grown(false)),
    ] {
        let limits = Limits {
            fuel: 5_000_000,
            memory: 1 << 20,
        };
        let r = run_with(&format!("{own} a.{method}({other})"), limits);
        let trapped = matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel | Trap::OutOfMemory));
        assert!(trapped, "{method} {other}: {:?}", r.outcome);
    }
}

#[test]
fn set_methods_that_call_themselves_end_in_a_range_error() {
    for method in SET_METHODS {
        for size in ["9", "0"] {
            let src = format!(
                "var a = new Set([1]), like = {{size: {size}, has() {{ return a.{method}(like) }}, keys() {{ return a.{method}(like) }}}}; \
                 try {{ a.{method}(like); 'none' }} catch (e) {{ e.name }}"
            );
            let got = text(&src);
            // `isSubsetOf` of less and `isSupersetOf` of more answer at once.
            let at_once = matches!((method, size), ("isSubsetOf", "0") | ("isSupersetOf", "9"));
            assert_eq!(got, if at_once { "none" } else { "RangeError" }, "{method} {size}");
        }
    }
}

#[test]
fn what_set_methods_leave_behind_is_collected_while_they_run() {
    // Each value comes in an object of its own; together they take many times the limit.
    let keys = "{size: 0, has() {}, keys: () => many.values().map(x => x)}";
    for method in SET_METHODS {
        // The two that end at the first value that is not there have to find them all.
        let (a, like) = match method {
            "isSupersetOf" => ("many", keys),
            "isSubsetOf" => (
                "Array(8000).keys()",
                "{size: 1 / 0, has: v => [{v}, {v}, {v}], keys() {}}",
            ),
            _ => ("[-1]", keys),
        };
        let src = format!(
            "var many = []; for (var i = 0; i < 60000; i++) many.push(i % 50); var a = new Set({a}); \
             var r = a.{method}({like}); r.size ?? r"
        );
        let r = run_with(
            &src,
            Limits {
                fuel: u64::MAX,
                memory: 2_500_000,
            },
        );
        assert!(matches!(r.outcome, Outcome::Ok { .. }), "{method}: {:?}", r.outcome);
        assert!(r.collections > 5, "{method}: {} collections", r.collections);
    }
    // A set that most values were taken out of does not keep their places.
    let kept = |n: u32| {
        let src = format!(
            "var a = new Set, b = new Set, kept = []; for (var i = 0; i < 4000; i++) {{ a.add(i); if (i) b.add(i) }} \
             for (var i = 0; i < {n}; i++) kept.push(a.difference(b)); kept.length"
        );
        let r = run_with(&src, Limits::default());
        assert!(matches!(r.outcome, Outcome::Ok { .. }), "{:?}", r.outcome);
        r.mem_peak
    };
    assert!(kept(60) < kept(5) + 1_000_000, "{} and {}", kept(5), kept(60));
}

/// Numbers that collide in the index of a collection, `n` of them, as `keys`.
fn colliding(n: u32) -> String {
    format!(
        "var M = (1n << 64n) - 1n; var inv = a => {{ var x = 1n; for (var i = 0; i < 7; i++) x = x * (2n - a * x) & M; return x & M }}; \
         var i1 = inv(0xff51afd7ed558ccdn), i2 = inv(0xc4ceb9fe1a85ec53n), xs = x => x ^ (x >> 33n); \
         var un = y => {{ var x = xs(y); x = x * i2 & M; x = xs(x); x = x * i1 & M; return xs(x) }}; \
         var u = new BigUint64Array(1), f = new Float64Array(u.buffer), keys = []; \
         for (var k = 1n; keys.length < {n}; k++) {{ u[0] = (un(k << 32n) & M) ^ 0x9e3779b97f4a7c15n; if (Number.isFinite(f[0])) keys.push(f[0]) }}"
    )
}

#[test]
fn a_limit_that_works_for_a_set_method_works_when_raised() {
    let two =
        |n: u32| format!("var a = new Set, b = new Set; for (var i = 0; i < {n}; i++) {{ a.add(i); b.add('k' + i) }}");
    // Garbage that waits for a collection when the method begins.
    let garbage = |n: u32| format!("var g; for (var i = 0; i < {n}; i++) g = [i, i, i];");
    let with_garbage = format!("{} {}", two(3000), garbage(1500));
    // A `has` that makes an object and is no script.
    let makes = "{size: 1e9, has: Object.create.bind(null, null), keys() {}}";
    let collide = format!(
        "{} var a = new Set; for (var k of keys) a.add(k); keys = 0; {}",
        colliding(1000),
        garbage(3000)
    );
    // Large values that go into an ordered index, which holds a copy of each.
    let bigs = format!(
        "{} var a = new Set(keys), b = new Set; for (var i = 0; i < 300; i++) b.add((1n << 32000n) + BigInt(i)); {}",
        colliding(140),
        garbage(3000)
    );
    for (made, end) in [
        (&two(3000), "a.union(b).size"),
        (
            &two(3000),
            "a.symmetricDifference({size: 9, has() {}, keys: () => b.keys().map(x => x)}).size",
        ),
        (&two(3000), "a.intersection(new Set(a)).size"),
        (&two(3000), "a.difference(b).size"),
        (&with_garbage, "b = a; a.intersection(b).size"),
        (&with_garbage, &format!("a.isSubsetOf({makes})")),
        (&with_garbage, &format!("a.difference({makes}).size")),
        (&with_garbage, &format!("a.intersection({makes}).size")),
        (&with_garbage, "new Set(a).size"),
        (&with_garbage, "new Map(a.entries()).size"),
        (
            &format!("{} {}", two(4096), garbage(400)),
            "a.add(-1); new Map([[1, a]]).size",
        ),
        (&collide, "a.union(new Set).size"),
        (&bigs, "a.union(b).size"),
        (&collide, "a.intersection(a).size"),
    ] {
        let works = |memory: u64| {
            let r = run_with(&format!("{made} {end}"), Limits { fuel: u64::MAX, memory });
            matches!(r.outcome, Outcome::Ok { .. })
        };
        let (mut low, mut high) = (0, 8 << 20);
        while high - low > 64 {
            let mid = (low + high) / 2;
            *(if works(mid) { &mut high } else { &mut low }) = mid;
        }
        // The search ends above a gap as well as below one, so look at less than what it found, too.
        let mut enough = None;
        for memory in (high / 2..2 * high).step_by(high as usize / 120) {
            if works(memory) {
                enough = enough.or(Some(memory));
            } else if let Some(less) = enough {
                panic!("{end}: {memory} is too little, and {less} is enough");
            }
        }
        assert!(enough.is_some(), "{end}");
    }
}

#[test]
fn a_value_that_is_there_already_asks_for_no_room() {
    // The index of the copy is full, and there is no room for the next size. No value needs it.
    let src = "var a = new Set; for (var i = 0; i < 4096; i++) a.add(i); a.union(a).size";
    let run = |memory| run_with(src, Limits { fuel: u64::MAX, memory });
    let free = run(1 << 30);
    for more in [0, 20_000, 60_000, 120_000] {
        let r = run(free.mem_peak + more);
        assert!(matches!(r.outcome, Outcome::Ok { .. }), "{:?}", r.outcome);
        assert!(r.collections < 40, "{} collections", r.collections);
    }
}

#[test]
fn values_that_come_and_go_do_not_collect_again_and_again() {
    // Nothing but the values of `live` and one small collection, so a collection of the heap finds nothing.
    let live = "var live = []; for (var i = 0; i < 6000; i++) live.push({i});";
    let big = format!("{} var s = new Set(keys), b = (1n << 100000n) + 1n;", colliding(200));
    // An index that grows by more than there is room for beside it, and entries after that until the next
    // collection is due.
    let refill = |n: u32, turns: u32| {
        format!("for (var r = 0; r < {turns}; r++) {{ s.clear(); for (var i = 0; i < {n}; i++) s.add(i) }}")
    };
    for (made, turns) in [
        ("var s = new Set;", &*refill(1030, 60)),
        ("var s = new Set;", &refill(1474, 60)),
        ("var s = new Set;", &refill(164, 100)),
        ("var s = new Set;", &refill(130, 200)),
        // One that is made anew in its place.
        (
            "var s = new Set;",
            "for (var i = 0; i < 6000; i++) { s.add(i); s.delete(i) }",
        ),
        (
            "var s = new WeakSet;",
            "for (var i = 0; i < 6000; i++) { s.add(live[i]); s.delete(live[i]) }",
        ),
        // A large key that an ordered index copies.
        (&big, "for (var i = 0; i < 300; i++) { s.add(b); s.delete(b) }"),
        // A small one that is filled again while a native loop makes another.
        (
            "var s = new Set, k = 0;",
            "new Set({ [Symbol.iterator]() { return this }, value: 1, get done() { return k++ > 1500 }, \
             next() { s.clear(); s.add(1); return this } });",
        ),
        (
            "class S extends Set { add(v) { super.add(v); super.clear() } } var k = 0;",
            "new S({ [Symbol.iterator]() { return this }, value: 1, get done() { return k++ > 1500 }, next() { return this } });",
        ),
    ] {
        // Next to the lowest limit the calls of `add` collect a little more often.
        let most = if made.starts_with("class") { 100 } else { 40 };
        let src = format!("{made} {live} {turns} 1");
        let run = |memory| run_with(&src, Limits { fuel: u64::MAX, memory });
        let works = |memory| matches!(run(memory).outcome, Outcome::Ok { .. });
        let (mut low, mut high) = (0, 8 << 20);
        while high - low > 64 {
            let mid = (low + high) / 2;
            *(if works(mid) { &mut high } else { &mut low }) = mid;
        }
        for more in [0, 900, 8_000, 20_000, 30_000, 36_000, 42_000] {
            let r = run(high + more);
            assert!(matches!(r.outcome, Outcome::Ok { .. }), "{turns}: {:?}", r.outcome);
            assert!(r.collections < most, "{turns} {more}: {} collections", r.collections);
        }
    }
}

/// The lowest memory limit that `src` works with, to 64 bytes.
fn lowest(src: &str) -> u64 {
    let (mut low, mut high) = (0, 8 << 20);
    while high - low > 64 {
        let memory = (low + high) / 2;
        let r = run_with(src, Limits { fuel: u64::MAX, memory });
        *(if matches!(r.outcome, Outcome::Ok { .. }) {
            &mut high
        } else {
            &mut low
        }) = memory;
    }
    high
}

/// Every limit up to `most` above the lowest one works, in steps of `step`.
fn works_above_the_lowest(src: &str, step: usize, most: u64) {
    let low = lowest(src);
    for more in (0..=most).step_by(step) {
        let r = run_with(
            src,
            Limits {
                fuel: u64::MAX,
                memory: low + more,
            },
        );
        assert!(
            matches!(r.outcome, Outcome::Ok { .. }),
            "{src}\n{low} + {more}: {:?}",
            r.outcome
        );
    }
}

#[test]
fn a_native_loop_finds_the_room_of_what_died_before_it() {
    // The collections while `s` is filled find little. Then it dies, and `z`, and no script says so: the loop at the end takes
    // little before it needs their room.
    let program = |z: u32, fill: u32, turns: u32, last: &str| {
        format!(
            "const h = []; for (let i = 0; i < 1500; i++) h.push({{i}}); let s = new Set, q = [], small = new Map; \
             for (let i = 0; i < 556; i++) q.push([i, i]); for (let i = 0; i < 200; i++) small.set(i, i); \
             {{ let z = new Uint8Array({z}); class L extends Set {{ add(v) {{ s.clear(); for (let i = 0; i < {fill}; i++) s.add(i) }} }} \
             new L(new Array({turns}).fill(1)); z = null; s = null }} \
             const it = [0, 1].values().flatMap(x => x ? small.entries() : q.slice(0, 280)); {last}"
        )
    };
    for last in [
        "new Map(it).size",
        "new Set(it).size",
        "new Set().union({size: 1, has() {}, keys: () => it}).size",
    ] {
        works_above_the_lowest(&program(12_311, 700, 8, last), 1500, 42_000);
        works_above_the_lowest(&program(0, 1400, 10, last), 1500, 42_000);
    }
}

#[test]
fn what_died_in_a_weak_collection_takes_no_room_after_a_collection() {
    let program = |ctor: &str, add: &str, n: u32, kept: u32| {
        format!("const keep = [], w = new {ctor}; for (let i = 0; i < {n}; i++) {{ const k = {{i}}; if (i % {kept} == 0) keep.push(k); {add} }}")
    };
    for src in [
        program("WeakSet", "w.add(k)", 20_000, 10),
        program("WeakMap", "w.set(k, i)", 6_000, 3),
    ] {
        works_above_the_lowest(&src, 1000, 42_000);
    }
    // The same third of the keys is alive in both. Before a collection the dead ones do take room.
    let all = lowest(&program("WeakSet", "w.add(k)", 3_000, 3));
    let alive = lowest(&program("WeakSet", "if (i % 3 == 0) w.add(k)", 3_000, 3));
    assert!(all < alive + 20_000, "{all} and {alive}");
}

#[test]
fn a_set_that_grew_in_little_room_does_not_put_off_later_collections() {
    // `b` is alive when the index of `s` grows, so a collection finds little; it is gone when the entries are made.
    let program = |grow: &str| {
        format!(
            "var a = []; for (var i = 0; i < 3000; i++) a.push({{i}}); var o = {{}}; for (var i = 0; i < 63; i++) o['p' + i] = 0; \
             var b = [], s = new Set, x, k = 0; for (var i = 0; i < 6000; i++) b.push(i); for (var i = 0; i < 65; i++) {grow}; \
             b.length = 0; for (var i = 0; i < 200; i++) {{ x = [i]; k += Object.entries(o).length }} k"
        )
    };
    let (with, without) = (lowest(&program("s.add(i)")), lowest(&program("s.has(i)")));
    // The set itself is 65 * 48 bytes and its index.
    assert!(with < without + 8_000, "{with} and {without}");
}

#[test]
fn a_key_that_is_deleted_and_added_again_costs_what_is_walked() {
    let made = "var s = new Set; for (var i = 0; i < 100; i++) s.add(i);";
    let turns =
        |key: &str| format!("(() => {{ for (var i = 0; i < 10000; i++) {{ s.add({key}); s.delete({key}) }} }})()");
    // The old places of the same key are in the way, but no keys are compared there.
    let (same, new) = (cost(made, &turns("-1")), cost(made, &turns("-1 - i")));
    assert!(new > 10_000 && same < 2 * new, "{same} and {new}");
}

#[test]
fn a_loop_whose_collections_give_little_makes_fewer_of_them() {
    // Every turn fills a set again, which looks like garbage.
    let live = "var live = []; for (var i = 0; i < 6000; i++) live.push({i}); var s = new Set, x = new Uint8Array(12000), k = 0;";
    let fill = "s.clear(); for (var i = 0; i < 350; i++) s.add(i);";
    for turns in [
        // 1 KB on every turn is garbage.
        format!("class Log extends Set {{ add(v) {{ x = new Uint8Array(100); {fill} }} }} new Log(new Array(300).fill(1));"),
        // Much is garbage on every fifth turn.
        format!(
            "function* turns() {{ while (++k <= 300) {{ {fill} if (k % 5 == 0) x = new Uint8Array(12000); yield k }} }} new Set(turns());"
        ),
    ] {
        let run = |memory| run_with(&format!("{live} {turns} 1"), Limits { fuel: u64::MAX, memory });
        let (mut low, mut high) = (0, 8 << 20);
        while high - low > 64 {
            let mid = (low + high) / 2;
            *(if matches!(run(mid).outcome, Outcome::Ok { .. }) { &mut high } else { &mut low }) = mid;
        }
        for more in [10_000, 16_000, 24_000, 36_000, 44_000] {
            let r = run(high + more);
            assert!(matches!(r.outcome, Outcome::Ok { .. }), "{turns} {more}: {:?}", r.outcome);
            assert!(r.collections < 120, "{turns} {more}: {} collections", r.collections);
        }
    }
}

#[test]
fn an_index_that_just_fits_leaves_room_for_the_next_value() {
    // The index grows for value 1025. Where it takes the last bytes, a native loop has to collect before it goes on, so the
    // limits are looked at in small steps.
    let made =
        "var a = new Set; for (var i = 0; i < 1100; i++) a.add(i); var g; for (var i = 0; i < 300; i++) g = [i, i, i];";
    for end in [
        "var q = [...a]; a = null; new Set(q).size",
        "new Map(a.entries()).size",
        "Map.groupBy(a, Number).size",
        "new Set(['x']).union(a).size",
        // Garbage fills the place of a large set that was cleared, so no more is in use than after the last collection.
        "a = null; var q = [], q2 = [], t = new Set; for (var i = 0; i < 1028; i++) q.push([Math.max(0, i - 8), i]); \
         for (var i = 1020; i < 1044; i++) q2.push([i, i]); \
         var small = new Map; for (var i = 0; i < 200; i++) small.set(i, i); \
         function* parts() { yield q; for (var i = 0; i < 1000; i++) t.add(i); for (var i = 0; i < 3000; i++) g = [i, i, i]; \
           t.clear(); for (var i = 0; i < 130; i++) g = [i, i, i]; yield q2; yield small.entries() } \
         new Map(parts().flatMap(x => x)).size",
    ] {
        let works = |memory: u64| {
            let r = run_with(&format!("{made} {end}"), Limits { fuel: u64::MAX, memory });
            matches!(r.outcome, Outcome::Ok { .. })
        };
        let (mut low, mut high) = (0, 4 << 20);
        while high - low > 32 {
            let mid = (low + high) / 2;
            *(if works(mid) { &mut high } else { &mut low }) = mid;
        }
        // The search may have ended above such a limit.
        let mut enough = None;
        for memory in (high - 16_000..high + 16_000).step_by(200) {
            if works(memory) {
                enough = enough.or(Some(memory));
            } else if let Some(less) = enough {
                panic!("{end}: {memory} is too little, and {less} is enough");
            }
        }
        assert!(enough.is_some(), "{end}");
    }
}

#[test]
fn what_a_list_gives_is_collected_while_it_is_grouped() {
    // A callback that is no script, so only the native loop can see to it.
    for f in [
        "Map.groupBy(a, Boolean).size",
        "Object.keys(Object.groupBy(a, Boolean)).length",
    ] {
        let limits = Limits {
            fuel: u64::MAX,
            memory: 2_000_000,
        };
        let r = run_with(&format!("var a = new Array(20000).fill(1); {f}"), limits);
        assert!(matches!(r.outcome, Outcome::Ok { .. }), "{f}: {:?}", r.outcome);
    }
}

#[test]
fn set_methods_charge_for_every_value() {
    // The sides are sets, so no script runs that would pay for itself.
    for method in SET_METHODS {
        let cost_of = |n: u32| {
            let made = format!("var a = new Set, b; for (var i = 0; i < {n}; i++) a.add(i); b = new Set(a);");
            cost(&made, &format!("a.{method}(b)"))
        };
        let more = cost_of(2000) - cost_of(1000);
        // `isDisjointFrom` finds the first value of the one in the other.
        assert!(more >= 2000 || method == "isDisjointFrom", "{method}: {more}");
    }
    let apart = |n: u32| {
        let made = format!("var a = new Set, b = new Set; for (var i = 0; i < {n}; i++) {{ a.add(i); b.add(-1 - i) }}");
        cost(&made, "a.isDisjointFrom(b)")
    };
    assert!(apart(2000) - apart(1000) >= 2000);
}

#[test]
fn a_long_search_among_colliding_keys_is_paid_for() {
    // They all have one home, and the last is 99 places from it.
    let made = format!("{} var a = new Set(keys);", colliding(100));
    let (near, far) = (cost(&made, "a.has(keys[0])"), cost(&made, "a.has(keys[99])"));
    // One for 8 places, and a place where the hash is the same counts for 3.
    assert_eq!(far - near, 3 * 99 / 8);
}
