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
