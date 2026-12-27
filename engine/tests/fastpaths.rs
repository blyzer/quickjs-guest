//! The array shortcuts (store to an existing element, `push`, `pop` on a plain dense array) must
//! give the specification's answer whenever something could observe the difference. The cases
//! QuickJS agrees on are in corpus/array-fastpaths.js; these are the ones it does not, plus the
//! fuel and memory facts the shortcut must keep.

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
fn push_calls_a_setter_for_the_index_on_object_prototype() {
    // OrdinarySet finds the accessor on Object.prototype and calls it; the array gets no element.
    let src = "var log = []; Object.defineProperty(Object.prototype, '1', {set: function (v) { log.push(v); }, configurable: true}); \
               var a = [0]; a.push(5); var r = [log.join(), a.length, a.hasOwnProperty('1')]; delete Object.prototype[1]; r";
    assert_eq!(ok(src), r#"["5",2,false]"#);
}

#[test]
fn a_store_site_sees_a_setter_on_object_prototype_come_and_go() {
    let src = "var seen = ''; function add(a, v) { a[a.length] = v; return a.length; } var r = ''; \
               for (var i = 0; i < 6; i++) { \
                 if (i === 2) Object.defineProperty(Object.prototype, '1', {set: function (v) { seen += v; }, configurable: true}); \
                 if (i === 4) delete Object.prototype['1']; \
                 r += add([0], i); \
               } r + ' ' + seen";
    assert_eq!(ok(src), r#""221122 23""#);
}

#[test]
fn a_proxy_above_array_prototype_is_asked() {
    let src = "var p = Object.getPrototypeOf(Array.prototype), a = [], log = ''; \
               function add(v) { a.push(v); a[a.length] = v; } add(1); \
               Object.setPrototypeOf(Array.prototype, new Proxy(p, {set: function (t, k, v, r) { log += k; return Reflect.set(t, k, v, r); }})); \
               add(2); Object.setPrototypeOf(Array.prototype, p); add(3); log + ' ' + a.join()";
    assert_eq!(ok(src), r#""23 1,1,2,2,3,3""#);
}

#[test]
fn the_shortcut_comes_back_after_the_index_atoms_are_collected() {
    // Interning an index text turns the shortcut off; once nothing holds it, it is on again and
    // still right.
    let src = "var o = {}; o[7] = 1; o = null; var a = []; for (var i = 0; i < 100; i++) a.push(i); \
               var s = 0; while (a.length) s += a.pop(); s";
    assert_eq!(ok(src), "4950");
}

#[test]
fn a_run_is_repeatable_with_the_shortcut() {
    let src = "var a = []; for (var i = 0; i < 5000; i++) a.push(i); for (var j = 0; j < a.length; j++) a[j] = a[j] * 2; a[4999]";
    let (x, y) = (run_with(src, Limits::default()), run_with(src, Limits::default()));
    assert_eq!(x.fuel_used, y.fuel_used);
    assert_eq!(x.mem_peak, y.mem_peak);
    assert!(matches!(x.outcome, Outcome::Ok { ref value } if value == "9998"));
}

#[test]
fn fuel_still_stops_a_push_loop() {
    let src = "var a = []; for (;;) a.push(1);";
    let r = run_with(
        src,
        Limits {
            fuel: 200_000,
            ..Limits::default()
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(_)), "{:?}", r.outcome);
}

#[test]
fn memory_limit_still_stops_a_push_loop() {
    let src = "var a = []; for (;;) a.push(1);";
    let r = run_with(
        src,
        Limits {
            memory: 1 << 20,
            ..Limits::default()
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(_)), "{:?}", r.outcome);
}

/// Programs around the short ways of `push`, `pop` and the store after the last element, with the fuel that each spent
/// before there were any beside that of `0`, and the sum of what the run reports at each lower limit.
const PRICED: &[(&str, u64, u64)] = &[
    (
        "var a = []; for (var i = 0; i < 9; i++) a.push(i); while (a.length) a.pop();",
        1272,
        818836,
    ),
    ("var a = []; for (var i = 0; i < 9; i++) a[a.length] = i;", 893, 407225),
    (
        "var a = [1, , 3], b = new Array(3); a[1] = 2; b[2] = 1; b[0] = 1; b.push(1);",
        1114,
        630691,
    ),
    // A plain element of `Array.prototype` ends the walk of a store one object earlier.
    (
        "Array.prototype[1] = 5; var a = [0]; a[1] = 1; a.push(2); a[3] = 3;",
        886,
        401333,
    ),
    (
        "class S extends Array {} var a = new S(); a.push(1); a[1] = 2; a.pop();",
        1048,
        562901,
    ),
    (
        "var a = [1, 2, 3].map(function (x) { return x; }).filter(function (x) { return x > 1; });",
        1204,
        744272,
    ),
];

#[test]
fn the_short_ways_cost_what_the_long_ones_did() {
    let fuel = |src: &str, fuel| {
        let limits = Limits {
            fuel,
            ..Limits::default()
        };
        run_with(src, limits).fuel_used
    };
    for &(src, whole, below) in PRICED {
        // The built-ins are made first, for a price that every new one changes.
        let start = fuel("0", u64::MAX);
        let total = fuel(src, u64::MAX) - start;
        let sum = (0..total).map(|l| fuel(src, start + l) - start).sum::<u64>();
        assert_eq!((total, sum), (whole, below), "{src}");
    }
}

#[test]
fn elements_count_the_same_whichever_way_they_are_added() {
    // From five elements on, each counts for 16 bytes.
    let peak = |body: &str, n: usize| {
        let r = run_with(
            &format!("var a = []; for (var i = 0; i < {n}; i++) {body} 0"),
            Limits::default(),
        );
        assert!(matches!(r.outcome, Outcome::Ok { .. }), "{:?}", r.outcome);
        r.mem_peak
    };
    for body in [
        "a.push(i);",
        "a[a.length] = i;",
        "a[i] = i;",
        "{ a.push(i, i); a.pop(); }",
    ] {
        assert_eq!(peak(body, 3000) - peak(body, 1000), 2000 * 16, "{body}");
    }
}

#[test]
fn a_store_that_does_not_fit_leaves_the_memory_limit_whole() {
    for body in ["a.push(1)", "a[a.length] = 1"] {
        let limits = Limits {
            memory: 1 << 20,
            ..Limits::default()
        };
        let r = run_with(&format!("var a = []; for (;;) {body};"), limits);
        assert!(
            matches!(r.outcome, Outcome::Trap(t) if t.name() == "OutOfMemory"),
            "{:?}",
            r.outcome
        );
        assert!(r.mem_peak <= 1 << 20 && r.mem_peak > (1 << 20) - 64, "{}", r.mem_peak);
    }
}
