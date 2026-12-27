//! The array shortcuts (store to an existing element, `push`, `pop` on a plain dense array) must
//! give the specification's answer whenever something could observe the difference. The cases
//! QuickJS agrees on are in corpus/array-fastpaths.js; these are the ones it does not, plus the
//! fuel and memory facts the shortcut must keep.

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
fn push_calls_a_setter_for_the_index_on_object_prototype() {
    // OrdinarySet finds the accessor on Object.prototype and calls it; the array gets no element.
    let src = "var log = []; Object.defineProperty(Object.prototype, '1', {set: function (v) { log.push(v); }, configurable: true}); \
               var a = [0]; a.push(5); var r = [log.join(), a.length, a.hasOwnProperty('1')]; delete Object.prototype[1]; r";
    assert_eq!(ok(src), r#"["5",2,false]"#);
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

/// Loops whose turns all do the same: one that `n` turns warmed costs what the first ones did.
const WARM: [(&str, &str); 6] = [
    (
        "inherited method",
        "function A() {} A.prototype.m = function () { return 1; }; var o = Object.create(new A()), s = 0; \
         for (var i = 0; i < N; i++) s += o.m(); s",
    ),
    (
        "method of a string",
        "String.prototype.one = function () { return 1; }; var s = 0; for (var i = 0; i < N; i++) s += 'x'.one(); s",
    ),
    (
        "constructor",
        "function C() { this.a = 1; this.b = 2; this.c = 3; this.d = 4; this.e = 5; } var s = 0, o; \
         for (var i = 0; i < N; i++) { o = new C(); s += o.e - o.d; } s",
    ),
    (
        "object literal",
        "var s = 0, o; for (var i = 0; i < N; i++) { o = {a: 1, b: {c: 2}, d: 3}; s += o.d - o.b.c; } s",
    ),
    (
        "closure",
        "var s = 0, f; for (var i = 0; i < N; i++) { f = function g(a) { return 1; }; s += f(); } s",
    ),
    (
        "arrow and method",
        "var s = 0, f; for (var i = 0; i < N; i++) { f = {m() { return x => x; }}; s += f.m()(1); } s",
    ),
];

#[test]
fn a_warm_place_costs_the_fuel_of_a_cold_one() {
    for (name, src) in WARM {
        let at = |n: u32| {
            let r = run_with(&src.replace('N', &n.to_string()), Limits::default());
            assert!(
                matches!(&r.outcome, Outcome::Ok { value } if *value == n.to_string()),
                "{name}"
            );
            r.fuel_used
        };
        // Two digits each, so that the text costs the same.
        let runs: Vec<u64> = (10..40).map(at).collect();
        let first = runs[1] - runs[0];
        assert!(runs.windows(2).all(|w| w[1] - w[0] == first), "{name}: {runs:?}");
    }
}

#[test]
fn limits_end_a_warm_place_wherever_they_fall() {
    for (name, src) in WARM {
        let src = src.replace('N', "12");
        let full = run_with(&src, Limits::default());
        for back in 1..400 {
            let fuel = full.fuel_used - back;
            let r = run_with(
                &src,
                Limits {
                    fuel,
                    ..Limits::default()
                },
            );
            assert!(
                matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)),
                "{name} {fuel}: {:?}",
                r.outcome
            );
            assert!(r.fuel_used > fuel, "{name}");
        }
        for back in 0..100 {
            let memory = full.mem_peak - back * 24;
            let r = run_with(
                &src,
                Limits {
                    memory,
                    ..Limits::default()
                },
            );
            match r.outcome {
                Outcome::Ok { value } => assert_eq!(value, "12", "{name}"),
                Outcome::Trap(Trap::OutOfMemory) => {}
                other => panic!("{name} {memory}: {other:?}"),
            }
            assert!(r.mem_peak <= memory, "{name}");
        }
    }
}

#[test]
fn a_typed_array_answers_numbers_itself_at_a_warm_place() {
    // `NaN` and `Infinity` are never properties of a typed array, nor looked for above it. QuickJS stores them.
    let src = "function w(o, v) { o.NaN = v; } function f(o) { return o.NaN; } var t = new Uint8Array(1), o = Object.create(t), \
               p = Object.create(Uint8Array.prototype), r = []; Uint8Array.prototype.NaN = 7; \
               for (var i = 0; i < 4; i++) { w(t, i); w(o, i); r.push(f(p), f(t) === undefined, f(o) === undefined, \
               Object.keys(t).length, Object.keys(o).length); } r.join()";
    assert_eq!(ok(src), format!("{:?}", ["7,true,true,1,0"; 4].join(",")));
}
