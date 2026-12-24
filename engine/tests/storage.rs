//! Storage that a list no longer needs goes back when its bytes go back to the budget, and listing
//! the keys of an object costs fuel and memory in proportion to their number.

use fabric_engine::budget::{Budget, Trap};
use fabric_engine::heap::Heap;
use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::value::Value;
use fabric_engine::vm::Vm;

/// Run `src` and compare what the lists of the heap hold beyond their length with what is counted.
fn check(what: &str, src: &str) {
    let mut vm = Vm::new(Budget::new(u64::MAX, 1 << 30)).unwrap();
    let before = vm.heap.spare_storage();
    match vm.run_source(src) {
        Outcome::Ok { .. } => {}
        other => panic!("{what}: {other:?}"),
    }
    // Collect, so that only what the script still holds counts.
    vm.heap.stress_gc();
    assert!(matches!(vm.run_source("k.length"), Outcome::Ok { .. }), "{what}");
    let (spare, used) = (vm.heap.spare_storage() - before, vm.heap.budget.mem_used());
    // The machine itself takes less than a megabyte of `used`; every program below fills and
    // empties many times that.
    assert!(spare < used, "{what}: {spare} spare bytes, {used} counted");
    assert!(used < 4 << 20, "{what}: {used} counted");
    assert_eq!(vm.heap.recount(), vm.heap.budget.mem_used(), "{what}");
    vm.heap.verify().unwrap();
}

#[test]
fn emptied_arrays_give_their_storage_back() {
    let fill = "for (var i = 0; i < 10; i++) { var a = []; for (var j = 0; j < 20000; j++) a.push(j);";
    for (what, empty) in [
        ("length", "a.length = 0;"),
        ("length of a few", "a.length = 3;"),
        ("pop", "while (a.length) a.pop();"),
        ("splice", "a.splice(0);"),
        ("splice of the end", "a.splice(5, 19990);"),
        ("defineProperty", "Object.defineProperty(a, 'length', { value: 1 });"),
        (
            "an accessor in front",
            "a.length = 10000; while (a.length > 1) a.pop(); Object.defineProperty(a, 0, { get() { return 1 } });",
        ),
    ] {
        check(what, &format!("var k = []; {fill} {empty} k.push(a); }} 0"));
    }
    // Everything after the first element of a full array leaves the dense part, which keeps nothing.
    check(
        "holes",
        "var k = []; for (var i = 0; i < 20; i++) { var a = []; for (var j = 0; j < 30000; j += 100) a[j] = 1;
         Object.defineProperty(a, 0, { get() { return 1 } }); k.push(a); } 0",
    );
    let rows = "for (var i = 0; i < 1000; i++) { var a = []; for (var j = 0; j < 40; j++) a.push(j);";
    check(
        "shift",
        &format!("var k = []; {rows} while (a.length) a.shift(); k.push(a); }} 0"),
    );
    // Small ones too, which a program can have a million of.
    check(
        "small",
        "var k = []; for (var i = 0; i < 20000; i++) { var a = [1, 2, 3, 4, 5, 6, 7, 8]; a.length = 0; k.push(a); } 0",
    );
}

#[test]
fn objects_whose_keys_are_deleted_give_their_storage_back() {
    for (what, n, left) in [("large", 10_000, 0), ("large to a few", 10_000, 20), ("small", 8, 0)] {
        let times = 100_000 / n;
        check(
            what,
            &format!(
                "var k = [], ks = []; for (var j = 0; j < {n}; j++) ks.push('k' + j);
                 for (var i = 0; i < {times}; i++) {{ var a = {{}}; for (var x of ks) a[x] = 1;
                 for (var j = {left}; j < {n}; j++) delete a[ks[j]]; k.push(a); }} ks = 0"
            ),
        );
    }
}

#[test]
fn the_other_lists_give_their_storage_back() {
    for (what, src) in [
        (
            // The index is rebuilt, for the entries still alive, when enough have come and gone.
            "map",
            "for (var i = 0; i < 20; i++) { var m = new Map; for (var j = 0; j < 5000; j++) m.set(j, 1);
             for (var j = 0; j < 5000; j++) m.delete(j);
             for (var j = 0; j < 12000; j++) { m.set(j, 1); m.delete(j) } k.push(m); }",
        ),
        (
            "cleared set",
            "for (var i = 0; i < 20; i++) { var m = new Set; for (var j = 0; j < 5000; j++) m.add(j); m.clear(); k.push(m); }",
        ),
        (
            "registry",
            "var t = {}; for (var i = 0; i < 10; i++) { var f = new FinalizationRegistry(() => 0);
             for (var j = 0; j < 10000; j++) f.register(t, 1, t); f.unregister(t); k.push(f); }",
        ),
        (
            "bigint",
            "var a = 1n << 1000000n, b = a - 1n; for (var i = 0; i < 300; i++) k.push(a - b, a / b, (a + 1n) % a); a = b = 0;",
        ),
        (
            "buffer",
            "for (var i = 0; i < 30; i++) { var b = new ArrayBuffer(1e6, { maxByteLength: 1e6 }); b.resize(1); k.push(b); }",
        ),
        (
            "async generator",
            "async function* g() { await 1 } for (var i = 0; i < 10; i++) { var x = g(); for (var j = 0; j < 5000; j++) x.next(); k.push(x); }",
        ),
    ] {
        check(what, &format!("var k = []; {src} 0"));
    }
}

#[test]
fn adding_and_removing_in_turn_does_not_move_an_array_every_time() {
    // The capacity after a removal must leave room to add, and after an addition to remove.
    let mut h = Heap::new(Budget::unlimited());
    for n in [1usize, 2, 5, 8, 100, 4096] {
        let a = h
            .new_object_of(None, fabric_engine::value::Class::array(Vec::new()))
            .unwrap();
        h.add_root(Value::Object(a));
        for i in 0..4 * n {
            h.array_set(a, i, Value::Null).unwrap();
        }
        h.array_resize(a, n).unwrap();
        let mut changes = 0;
        let mut spare = h.spare_storage();
        for _ in 0..1000 {
            h.array_resize(a, n - 1).unwrap();
            h.array_resize(a, n).unwrap();
            changes += u32::from(h.spare_storage() != spare);
            spare = h.spare_storage();
        }
        assert!(changes <= 1, "{n}: {changes}");
    }
}

fn run(src: &str, memory: u64) -> (Outcome, u64) {
    let limits = Limits {
        memory,
        ..Limits::default()
    };
    let r = Vm::run(src, limits);
    (r.outcome, r.fuel_used)
}

/// The fuel of one `call` after `make`, both with `N` replaced by `n`.
fn cost(make: &str, call: &str, n: usize) -> u64 {
    let make = make.replace('N', &n.to_string());
    let fuel = |times: u32| {
        let src = format!("{make}; for (var r = 0; r < {times}; r++) {{ {call} }} 0");
        match run(&src, 256 << 20) {
            (Outcome::Ok { .. }, fuel) => fuel,
            (other, _) => panic!("{src}: {other:?}"),
        }
    };
    fuel(2) - fuel(1)
}

#[test]
fn listing_keys_costs_fuel_for_each() {
    let names = "var o = {}; for (var i = 0; i < N; i++) o['k' + i] = i";
    let mixed = "var o = {}; for (var i = 0; i < N; i++) o[i * 7919 % 20011] = i";
    let hidden = "var o = {}; for (var i = 0; i < N; i++) Object.defineProperty(o, 'k' + i, { value: i })";
    let frozen = &format!("{names}; Object.freeze(o)");
    // What a call must cost for each key, in hundredths of a fuel.
    for (make, call, each) in [
        (names, "Object.getOwnPropertySymbols(o)", 25),
        (mixed, "Object.getOwnPropertySymbols(o)", 25),
        (hidden, "Object.keys(o)", 25),
        (hidden, "for (var k in o);", 25),
        (hidden, "Object.values(o)", 125),
        (hidden, "Object.assign({}, o)", 125),
        (hidden, "({ ...o })", 125),
        (hidden, "Object.defineProperties({}, o)", 125),
        (hidden, "JSON.stringify(o)", 25),
        (frozen, "Object.isFrozen(o)", 125),
        (frozen, "Object.freeze(o)", 125),
        (mixed, "Object.keys(o)", 300),
        ("var o = Object.freeze(new Array(N).fill(1))", "Object.isFrozen(o)", 325),
        (
            "var o = new Array(N).fill(1)",
            "Object.isFrozen(o); Reflect.ownKeys(o)",
            200,
        ),
        (
            "var o = Object.preventExtensions(new Array(N).fill(1))",
            "Object.isFrozen(o)",
            12,
        ),
        (
            "var o = Object.preventExtensions(new Uint8Array(N))",
            "Object.isFrozen(o)",
            12,
        ),
        (
            &format!("{names}; for (var i = 0; i < 10; i++) o = new Proxy(o, {{}})"),
            "Reflect.ownKeys(o)",
            400,
        ),
    ] {
        let (n, few) = (20_000, 20);
        let got = cost(make, call, n) - cost(make, call, few);
        let want = (n - few) as u64 * each / 100;
        assert!(got >= want, "{make}; {call}: {got} for {n} keys, at least {want}");
    }
}

#[test]
fn listing_the_keys_of_a_small_object_costs_what_its_result_does() {
    // Sixteen keys are listed for the price of the call.
    let names = "var o = {}; for (var i = 0; i < N; i++) o['k' + i] = i";
    for call in ["Object.keys(o)", "for (var k in o);", "Object.assign({}, o)"] {
        let per_key = |a, b| (cost(names, call, b) - cost(names, call, a)) as f64 / (b - a) as f64;
        let (small, large) = (per_key(1, 9), per_key(1000, 2000));
        assert!(small <= large && large < small + 1.5, "{call}: {small} {large}");
    }
}

#[test]
fn an_own_keys_trap_is_checked_in_proportion_to_its_result() {
    let n = if cfg!(debug_assertions) { 30_000 } else { 200_000 };
    let (outcome, fuel) = run(
        &format!(
            "var o = {{}}; for (var i = 0; i < {n}; i++) o['k' + i] = i; Object.freeze(o); var ks = Object.keys(o);
             Reflect.ownKeys(new Proxy(o, {{ ownKeys: () => ks }})).length"
        ),
        256 << 20,
    );
    assert!(
        matches!(&outcome, Outcome::Ok { value } if *value == n.to_string()),
        "{outcome:?} {fuel}"
    );
}

#[test]
fn a_list_of_keys_needs_room_with_those_already_held() {
    let limit = 32 << 20;
    // A string of half a gigabyte is a few hundred bytes of heap, but its keys are not.
    let long = "var s = 'x'; while (s.length < 5e8) s += s; s = new String(s);";
    for call in [
        "Object.keys(s)",
        "Reflect.ownKeys(s)",
        "for (var k in s);",
        "Object.freeze(s)",
        "({ ...s })",
        "Object.assign({}, s)",
    ] {
        let (outcome, _) = run(&format!("{long} {call}"), limit);
        assert!(
            matches!(outcome, Outcome::Trap(Trap::OutOfMemory)),
            "{call}: {outcome:?}"
        );
    }
    assert!(matches!(
        run(&format!("{long} Object.getOwnPropertySymbols(s).length"), limit).0,
        Outcome::Ok { .. }
    ));
    // Calls inside calls each hold a list.
    let nest =
        "var a = new Array(2e5).fill(1), d = 0; var t = { set 0(v) { if (d++ < DEPTH) Object.assign(t, a); throw 1 } };
        try { Object.assign(t, a) } catch (e) { } d";
    assert!(matches!(run(&nest.replace("DEPTH", "3"), limit).0, Outcome::Ok { value } if value == "4"));
    let (outcome, _) = run(&nest.replace("DEPTH", "50"), limit);
    assert!(matches!(outcome, Outcome::Trap(Trap::OutOfMemory)), "{outcome:?}");
}
