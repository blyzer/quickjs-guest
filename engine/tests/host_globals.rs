//! What a script sees of its host besides host functions: the words for a stack overflow, the clock, and the
//! seed of `Math.random`.

mod stack;

use fabric_engine::budget::{Budget, Trap};
use fabric_engine::lang::Outcome;
use fabric_engine::vm::Vm;
use stack::on_test_stack;
use std::cell::Cell;
use std::rc::Rc;

const FUEL: u64 = 1 << 32;
const MEMORY: u64 = 64 << 20;

/// The outcome of `src` on a machine that `prepare` has seen; with `stress` a collection runs wherever one may.
fn run(prepare: impl Fn(&mut Vm) + Send, stress: bool, src: &str) -> Outcome {
    on_test_stack(move || {
        let mut vm = Vm::new(Budget::new(FUEL, MEMORY)).unwrap();
        prepare(&mut vm);
        if stress {
            vm.heap.stress_gc();
        }
        let outcome = vm.run_source(src);
        vm.heap.verify().unwrap();
        assert_eq!(vm.heap.recount(), vm.heap.budget.mem_used(), "bytes miscounted: {src}");
        assert_eq!(vm.heap.budget.ext_used(), 0, "bytes still held: {src}");
        outcome
    })
}

fn text(outcome: Outcome, src: &str) -> String {
    match outcome {
        Outcome::Ok { value } => value,
        other => panic!("{src}: {other:?}"),
    }
}

/// Programs that nest something without end, one for every way to run out of stack.
const DEEP: [&str; 24] = [
    "(function f() { f(); })()",
    "(function f() { [0].forEach(f); })()",
    "(function f() { new f(); })()",
    "(function f() { Reflect.construct(f, []); })()",
    "(function f() { Reflect.apply(f, null, []); })()",
    "(function f() { f.bind(null)(); })()",
    "(function f() { eval('f()'); })()",
    "(function f() { (function* () { f(); })().next(); })()",
    "(function f() { for (var x of (function* () { f(); })()); })()",
    "(function* g() { yield* g(); })().next()",
    "function* g() { Array.from(g()); } g().next()",
    "function* e() {} var g = []; for (var i = 0; i < 2000; i++) g.push(e()); (function f(i) { for (var x of g[i]); f(i + 1); })(0)",
    "function* e() {} (function f() { [0].forEach(e().next, e()); [0].forEach(f); })()",
    "function C() { Array.from.call(C, []); } new C",
    "var a = 1; for (var i = 0; i < 600; i++) a = [a]; JSON.parse('[1, 2]', function (k, v) { if (k === '0') this[1] = a; return v; })",
    "function nest(v) { for (var i = 0; i < 500; i++) v = [v]; return v; } (function f() { JSON.stringify(nest({ toJSON: f })); })()",
    "function nest(v, n) { for (var i = 0; i < n; i++) v = [v]; return v; }
     (function f() { RegExp('(?:'.repeat(200) + ')'.repeat(200)); JSON.stringify(nest({ toJSON: f }, 100)); })()",
    "var o = { get x() { return this.x; } }; o.x",
    "var a = []; a[0] = a; a.flat(Infinity)",
    "JSON.parse('['.repeat(5000) + ']'.repeat(5000))",
    "JSON.stringify({ toJSON() { return JSON.stringify(this); } })",
    "var a = []; for (var i = 0; i < 5000; i++) a = [a]; JSON.stringify(a)",
    "var p = {}; for (var i = 0; i < 5000; i++) p = new Proxy(p, {}); p.x",
    "Function('('.repeat(50000) + ')'.repeat(50000))",
];

#[test]
fn a_host_chooses_the_words_for_a_stack_overflow() {
    for src in DEEP {
        let caught = format!("try {{ {src}; 'nothing' }} catch (e) {{ e.name + ': ' + e.message }}");
        let usual = text(run(|_| (), false, &caught), src);
        assert_eq!(usual, "\"RangeError: Maximum call stack size exceeded\"", "{src}");
        let told = |vm: &mut Vm| vm.overflow_text = "stack overflow";
        let other = text(run(told, false, &caught), src);
        assert_eq!(other, "\"RangeError: stack overflow\"", "{src}");
        let expected = Outcome::Error {
            name: "RangeError".into(),
            message: "stack overflow".into(),
        };
        assert_eq!(run(told, false, src), expected, "{src}");
    }
}

// ---- the clock ------------------------------------------------------------------------------

/// 2023-11-14T22:13:20.123456Z.
const NOW: f64 = 1_700_000_000_123_456.0;

/// Give `vm` a host whose clock says `answers` one after the other and then the last of them again, and that counts
/// how often it was asked.
fn answer(vm: &mut Vm, answers: &'static [f64]) -> Rc<Cell<usize>> {
    let asked = Rc::new(Cell::new(0));
    let count = asked.clone();
    vm.set_clock(move || {
        let i = count.replace(count.get() + 1);
        answers[i.min(answers.len() - 1)]
    });
    asked
}

/// The value of `src` with the clock `answers`, the same with collections everywhere, and how often it was read.
fn timed(answers: &'static [f64], src: &str) -> (String, usize) {
    let one = |stress: bool| {
        on_test_stack(|| {
            let mut vm = Vm::new(Budget::new(FUEL, MEMORY)).unwrap();
            let asked = answer(&mut vm, answers);
            if stress {
                vm.heap.stress_gc();
            }
            (text(vm.run_source(src), src), asked.get())
        })
    };
    let r = one(false);
    assert_eq!(r, one(true), "a collection changed: {src}");
    r
}

#[test]
fn the_clock_of_the_host_is_read_at_every_call() {
    let ticks = &[1000.0, 2999.0, 3000.0, 86_400_000_000.0];
    assert_eq!(
        timed(
            ticks,
            "[Date.now(), new Date().getTime(), Date.now(), Date(), Date.now()]"
        ),
        ("[1,2,3,\"Fri Jan 02 1970 00:00:00 GMT+0000\",86400000]".into(), 5)
    );
    // A loop that waits for the time to pass ends.
    let src = "var n = 0, end = Date.now() + 3; while (Date.now() < end) n++; n";
    assert_eq!(timed(&[0.0, 1000.0, 1500.0, 2999.0, 3000.0], src), ("3".into(), 5));
    // These need no clock.
    let src =
        "[new Date(5) - 0, String(new Date(undefined)), Date.UTC(1970, 0), new Date(1970, 0) - 0, Date.parse('1970')]";
    assert_eq!(timed(&[NOW], src), ("[5,\"Invalid Date\",0,0,0]".into(), 0));
}

#[test]
fn without_a_host_the_clock_stands_still() {
    let src = "[Date.now(), new Date().getTime(), Date()]";
    let of = |ms: Option<f64>| {
        let set = |vm: &mut Vm| {
            if let Some(ms) = ms {
                vm.set_now(ms);
            }
        };
        text(run(set, false, src), src)
    };
    let epoch = "[0,0,\"Thu Jan 01 1970 00:00:00 GMT+0000\"]";
    assert_eq!(of(None), epoch);
    assert_eq!(
        of(Some(1.7e12 + 0.9)),
        "[1700000000000,1700000000000,\"Tue Nov 14 2023 22:13:20 GMT+0000\"]"
    );
    assert_eq!(
        of(Some(8.64e15)),
        "[8640000000000000,8640000000000000,\"Sat Sep 13 275760 00:00:00 GMT+0000\"]"
    );
    for odd in [f64::NAN, f64::INFINITY, -8.7e15, 1e300, -0.0] {
        assert_eq!(of(Some(odd)), epoch, "{odd}");
    }
}

#[test]
fn whatever_the_host_answers_is_a_time() {
    let all = "var t = Date.now(); [t, Object.is(t, -0), new Date().getTime(), new Date().toISOString().length > 0]";
    for (answers, ms) in [
        (&[f64::NAN], "0"),
        (&[-0.0], "0"),
        (&[-1.0], "0"),
        (&[-1500.0], "-1"),
        (&[NOW + 543.5], "1700000000123"),
        (&[f64::INFINITY], "8640000000000000"),
        (&[f64::MAX], "8640000000000000"),
        (&[f64::NEG_INFINITY], "-8640000000000000"),
        (&[-9.3e18], "-8640000000000000"),
    ] {
        assert_eq!(
            timed(answers, all),
            (format!("[{ms},false,{ms},true]"), 3),
            "{answers:?}"
        );
    }
    // Backwards is what the host said as well.
    assert_eq!(timed(&[5e6, 2e6], "Date.now() - Date.now()"), ("3000".into(), 2));
}

#[test]
fn the_same_answers_give_the_same_run() {
    let src = "var a = [], t; do { t = Date.now(); a.push(t * Math.random()); } while (t < 5000); a.join()";
    let go = |answers| {
        on_test_stack(move || {
            let mut vm = Vm::new(Budget::new(FUEL, MEMORY)).unwrap();
            let asked = answer(&mut vm, answers);
            vm.seed_random_from_clock(3).unwrap();
            let outcome = vm.run_source(src);
            let b = &vm.heap.budget;
            (outcome, asked.get(), b.fuel_used(), b.mem_peak(), vm.heap.fingerprint())
        })
    };
    let ticks: &[f64] = &[1e6, 2e6, 3e6, f64::NAN, 2.5e6, 7e6];
    assert_eq!(go(ticks), go(ticks));
    assert_ne!(go(ticks).0, go(&[1e6, 2e6, 3e6, 4e6, 7e6]).0);
}

#[test]
fn a_question_to_the_host_costs_fuel() {
    on_test_stack(|| {
        let mut vm = Vm::new(Budget::new(200_000, MEMORY)).unwrap();
        let asked = answer(&mut vm, &[NOW]);
        assert_eq!(vm.run_source("for (;;) Date.now()"), Outcome::Trap(Trap::OutOfFuel));
        let n = asked.get();
        assert!((1000..200_000 / 16).contains(&n), "asked {n} times");
        // Nor is it asked once there is none left.
        vm.run_source("Date.now()");
        assert!(vm.seed_random_from_clock(1).is_err());
        assert_eq!(asked.get(), n);
    });
}

// ---- Math.random ----------------------------------------------------------------------------

#[test]
fn the_seed_depends_on_the_time_and_the_session() {
    let first = |answers, session| {
        let src = "[Math.random(), Math.random()]";
        let seed = move |vm: &mut Vm| {
            answer(vm, answers);
            vm.seed_random_from_clock(session).unwrap();
        };
        text(run(seed, false, src), src)
    };
    let mut seen = std::collections::BTreeSet::new();
    let clocks: [&[f64]; 5] = [&[0.0], &[1.0], &[NOW], &[NOW + 1.0], &[-1.0]];
    for answers in clocks {
        for session in [0, 1, 2, u32::MAX] {
            let draws = first(answers, session);
            assert_eq!(draws, first(answers, session));
            assert!(seen.insert(draws), "{answers:?} {session}");
        }
    }
    assert_eq!(first(&[f64::NAN], 1), first(&[0.0], 1));
}
