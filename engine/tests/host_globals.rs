//! What a script sees of its host besides host functions: the words for a stack overflow, the clock, the seed of
//! `Math.random`, and the globals `Vm::install_host_globals` adds.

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
            vm.install_host_globals().unwrap();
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
        assert!(vm.install_host_globals().is_err());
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

// ---- the globals ----------------------------------------------------------------------------

fn host(vm: &mut Vm) {
    answer(vm, &[NOW, NOW, NOW + 543.0, NOW + 1545.0, 5.0]);
    vm.seed_random_from_clock(1).unwrap();
    vm.install_host_globals().unwrap();
}

/// The value of the last of `scripts` on a machine with the globals, the same with collections everywhere.
fn hosted(scripts: &[&str]) -> String {
    let one = |stress: bool| {
        on_test_stack(|| {
            let mut vm = Vm::new(Budget::new(FUEL, MEMORY)).unwrap();
            host(&mut vm);
            if stress {
                vm.heap.stress_gc();
            }
            let mut last = String::new();
            for src in scripts {
                last = text(vm.run_source(src), src);
                vm.heap.verify().unwrap();
                assert_eq!(vm.heap.recount(), vm.heap.budget.mem_used(), "bytes miscounted: {src}");
                assert_eq!(vm.heap.budget.ext_used(), 0, "bytes still held: {src}");
            }
            last
        })
    };
    let value = one(false);
    assert_eq!(value, one(true), "a collection changed: {scripts:?}");
    value
}

#[test]
fn a_machine_has_the_globals_only_if_asked() {
    let src = "[typeof performance, typeof queueMicrotask, typeof atob, typeof btoa, Object.keys(globalThis).length]";
    let none = text(run(|_| (), false, src), src);
    assert_eq!(none, "[\"undefined\",\"undefined\",\"undefined\",\"undefined\",0]");
    assert_eq!(hosted(&[src]), "[\"object\",\"function\",\"function\",\"function\",1]");
    // The DOM's own error class is not one of them.
    assert_eq!(hosted(&["typeof DOMException"]), "\"undefined\"");
}

#[test]
fn the_globals_have_the_attributes_of_the_shipped_ones() {
    let help = "function flags(o, k) { var p = Object.getOwnPropertyDescriptor(o, k);
        return k + ' ' + (p.writable ? 'w' : '-') + (p.enumerable ? 'e' : '-') + (p.configurable ? 'c' : '-'); } ";
    let of = |src: &str| hosted(&[&format!("{help} {src}")]);
    assert_eq!(
        of("['performance', 'queueMicrotask', 'atob', 'btoa'].map(k => flags(globalThis, k)).join()"),
        "\"performance wec,queueMicrotask w-c,atob w-c,btoa w-c\""
    );
    assert_eq!(
        of("Object.getOwnPropertyNames(performance).map(k => flags(performance, k)).join()"),
        "\"now -e-,timeOrigin -e-\""
    );
    assert_eq!(
        of("[queueMicrotask, atob, btoa, performance.now].map(f => {
            var made; try { made = new f(() => 1); } catch (e) { made = e.name; }
            return [f.name, f.length, flags(f, 'name'), flags(f, 'length'), 'prototype' in f, made].join(' ');
        }).join()"),
        "\"queueMicrotask 1 name --c length --c false TypeError,atob 1 name --c length --c false TypeError,\
         btoa 1 name --c length --c false TypeError,now 0 name --c length --c false TypeError\""
    );
    // They can be replaced, shadowed and deleted like any global.
    assert_eq!(
        hosted(&[
            "performance = 4; var r = [performance, delete globalThis.performance, typeof performance]; delete globalThis.atob",
            "let btoa = 5; r.concat(typeof atob, btoa, typeof globalThis.btoa)"
        ]),
        "[4,true,\"undefined\",\"undefined\",5,\"function\"]"
    );
}

#[test]
fn performance_counts_from_when_it_was_made() {
    assert_eq!(
        hosted(&["[performance.timeOrigin, performance.now(), performance.now.call(null), performance.now()]"]),
        "[1700000000123.456,0.54296875,1.544921875,-1700000000123.4512]"
    );
    assert_eq!(
        hosted(&["[String(performance), Object.getPrototypeOf(performance) === Object.prototype, JSON.stringify(performance)]"]),
        "[\"[object Object]\",true,\"{\\\"timeOrigin\\\":1700000000123.456}\"]"
    );
    assert_eq!(
        hosted(&["'use strict'; var r = [];
            for (var f of [() => performance.now = 1, () => performance.timeOrigin = 1, () => delete performance.now])
                try { f(); r.push('done'); } catch (e) { r.push(e.name); }
            performance.mark = 1; r.concat(performance.mark)"]),
        "[\"TypeError\",\"TypeError\",\"TypeError\",1]"
    );
    // Whatever the clock says, it is a number.
    for odd in [&[f64::NAN], &[f64::INFINITY], &[f64::MIN], &[-1.0]] {
        let set = move |vm: &mut Vm| {
            answer(vm, odd);
            vm.install_host_globals().unwrap();
        };
        let src = "[performance.now(), isFinite(performance.timeOrigin)]";
        assert_eq!(text(run(set, false, src), src), "[0,true]", "{odd:?}");
    }
    // Without a clock it stands still too.
    let src = "[performance.timeOrigin, performance.now()]";
    let set = |vm: &mut Vm| {
        vm.set_now(1234.0);
        vm.install_host_globals().unwrap();
    };
    assert_eq!(text(run(set, false, src), src), "[1234,0]");
}

#[test]
fn microtasks_take_their_turn_with_promise_jobs() {
    assert_eq!(
        hosted(&[
            "var l = [];
             queueMicrotask(() => l.push('a'));
             Promise.resolve().then(() => l.push('b')).then(() => l.push('f'));
             queueMicrotask(() => { l.push('c'); queueMicrotask(() => l.push('g')); });
             (async () => { await 1; l.push('d'); await 1; l.push('h'); })();
             queueMicrotask(() => l.push('e'));
             l.push(queueMicrotask(() => 0, 1) === undefined);",
            "l.join('')"
        ]),
        "\"trueabcdefgh\""
    );
    // Called with the global object, also in strict code, and without arguments. What they throw is lost.
    assert_eq!(
        hosted(&[
            "var l = [];
             queueMicrotask(function () { l.push(this === globalThis, arguments.length); });
             queueMicrotask(function () { 'use strict'; l.push(this === globalThis); });
             queueMicrotask(function (a, b) { l.push(this.x, a, b === undefined); }.bind({ x: 1 }, 2));
             queueMicrotask(() => { throw new Error('lost'); });
             queueMicrotask(class { constructor() { l.push('never'); } });
             queueMicrotask(async function () { throw 1; });
             queueMicrotask(new Proxy(() => 0, { apply() { l.push('trap'); } })); 0",
            "l"
        ]),
        "[true,0,true,1,2,true,\"trap\"]"
    );
    assert_eq!(
        hosted(&[
            "[undefined, null, 1, 'f', {}, Symbol(), /a/, new Proxy({}, {})].map(x => {
                try { queueMicrotask(x); } catch (e) { return String(e); } }).join()"
        ]),
        format!("\"{}\"", ["TypeError: not a function"; 8].join(","))
    );
}

#[test]
fn base64_there_and_back() {
    assert_eq!(
        hosted(&["['', 'a', 'ab', 'abc', undefined, null, 1.5, -0, '\\xff\\xe9', [1, [2]], { toString() { return 'hi'; } }].map(btoa).join()"]),
        "\",YQ==,YWI=,YWJj,dW5kZWZpbmVk,bnVsbA==,MS41,MA==,/+k=,MSwy,aGk=\""
    );
    assert_eq!(hosted(&["btoa()"]), "\"dW5kZWZpbmVk\"");
    assert_eq!(
        hosted(
            &["var s = ''; for (var i = 0; i < 256; i++) s += String.fromCharCode(i);
            var bad = []; for (i = 0; i <= 256; i++) if (atob(btoa(s.slice(0, i))) !== s.slice(0, i)) bad.push(i);
            [bad.length, btoa(s).length, btoa(s).slice(-8)]"]
        ),
        "[0,344,\"/P3+/w==\"]"
    );
    // White space anywhere, and padding or none, but not the wrong one.
    assert_eq!(
        hosted(&[
            "['', 'YQ==', 'YQ', 'YQ= =', ' Y\\tQ\\n=\\f=\\r ', 'YWI=', 'YWI', 'YWJj', 'YR==', ' '].map(atob).join()"
        ]),
        "\",a,a,a,a,ab,ab,abc,a,\""
    );
    assert_eq!(
        hosted(&["['YQ=', 'YQ===', 'YWI==', 'YWJj=', 'YWJj==', '=', '==', 'Y', 'YW-_', 'YQ\\v==', 'a=b=', 'aa=b', 'YQ\\xa0', 'Y\\u0141==', '\\0', undefined]
            .filter(x => { try { atob(x); return true; } catch (e) { return e.name !== 'InvalidCharacterError'; } }).length"]),
        "0"
    );
    // Strings that take two bytes a character though none of these needs it, and ropes.
    assert_eq!(
        hosted(&["var w = ('\\u1234' + 'x\\xff'.repeat(40)).slice(1), r = 'YWJj'.repeat(20), k = '';
            for (var i = 0; i < 50; i++) k += 'abc' + i;
            [btoa(w) === btoa('x\\xff'.repeat(40)), atob(('\\u1234' + r).slice(1)) === 'abc'.repeat(20), atob(btoa(k)) === k]"]),
        "[true,true,true]"
    );
}

#[test]
fn a_wrong_character_is_an_error_with_the_name_and_code_of_the_dom() {
    let src = "[[btoa, 'a\\u0100'], [btoa, 'a'.repeat(99) + '\\u1234'], [atob, 'a'], [atob, '\\u0100'], [atob, '\\xff']].map(([f, x]) => {
        try { f(x); } catch (e) {
            return [String(e), e.code, e instanceof Error, e.constructor === Error, Object.keys(e).length, typeof e.stack].join();
        } }).join('|')";
    let (b, a) = (
        "InvalidCharacterError: String contains an invalid character,5,true,true,0,string",
        "InvalidCharacterError: The string to be decoded is not correctly encoded,5,true,true,0,string",
    );
    assert_eq!(hosted(&[src]), format!("\"{}\"", [b, b, a, a, a].join("|")));
    let uncaught = run(host, false, "atob('a')");
    let expected = Outcome::Error {
        name: "InvalidCharacterError".into(),
        message: "The string to be decoded is not correctly encoded".into(),
    };
    assert_eq!(uncaught, expected);
    // The conversion to a string is that of the language.
    assert_eq!(
        hosted(&["var l = []; var o = { toString() { l.push('s'); return {}; }, valueOf() { l.push('v'); return 'YQ=='; } };
            [atob(o), btoa(o), l.join(''), ...[Symbol(), { toString() { throw 7; } }].flatMap(x => [atob, btoa].map(f => {
                try { return f(x); } catch (e) { return e === 7 ? 7 : e.name; } }))]"]),
        "[\"a\",\"WVE9PQ==\",\"svsv\",\"TypeError\",\"TypeError\",7,7]"
    );
}

#[test]
fn a_conversion_that_calls_again_runs_out_of_stack() {
    for f in ["atob", "btoa"] {
        let src = format!("(function f() {{ {f}({{ toString: f }}); }})()");
        let expected = Outcome::Error {
            name: "RangeError".into(),
            message: "Maximum call stack size exceeded".into(),
        };
        assert_eq!(run(host, false, &src), expected, "{f}");
    }
}

// ---- limits ---------------------------------------------------------------------------------

/// Programs that use every function a lot.
const BUSY: [&str; 6] = [
    "var s = 'abc'; for (var i = 0; i < 14; i++) s += s; for (i = 0; i < 20; i++) if (atob(btoa(s)) !== s) throw 1; s.length",
    "var s = ''; for (var i = 0; i < 300; i++) s = btoa(s).slice(0, 400); s.length",
    "var w = ('\\u1234' + 'x'.repeat(30000)).slice(1); for (var i = 0; i < 20; i++) btoa(w).length",
    "var n = 0; for (var i = 0; i < 500; i++) { try { atob('a' + i + '='); } catch (e) { n++; } } n",
    "var n = 0; for (var i = 0; i < 2000; i++) queueMicrotask(() => n++); i",
    "var a = []; for (var i = 0; i < 2000; i++) a.push(performance.now(), new Date()); a.length",
];

fn limited(src: &str, fuel: u64, memory: u64) -> Outcome {
    let Ok(mut vm) = Vm::new(Budget::new(fuel, memory)) else {
        return Outcome::Trap(Trap::OutOfMemory);
    };
    answer(&mut vm, &[NOW]);
    if vm.install_host_globals().is_err() {
        return Outcome::Trap(Trap::OutOfMemory);
    }
    let r = vm.run_source(src);
    vm.heap.verify().unwrap();
    assert_eq!(vm.heap.budget.ext_used(), 0, "bytes still held: {src}");
    r
}

#[test]
fn a_memory_limit_that_works_stays_enough_when_raised() {
    on_test_stack(|| {
        for src in BUSY {
            let works = |memory| matches!(limited(src, FUEL, memory), Outcome::Ok { .. });
            let (mut low, mut high) = (400_000, 4 << 20);
            assert!(works(high), "{src}");
            while high - low > 1 {
                let middle = (low + high) / 2;
                if works(middle) {
                    high = middle;
                } else {
                    low = middle;
                }
            }
            for i in 1..40 {
                assert!(
                    works(high + i * 331),
                    "{src}: {high} bytes are enough, but not {} more",
                    i * 331
                );
            }
        }
    });
}

#[test]
fn a_limit_anywhere_ends_the_run_and_nothing_else() {
    on_test_stack(|| {
        for src in BUSY {
            let mut stops = 0;
            for i in 0..60 {
                let memory = limited(src, FUEL, 570_000 + i * 4_999);
                let fuel = limited(src, 11_000 + i * i * 41, MEMORY);
                for r in [memory, fuel] {
                    assert!(
                        matches!(
                            r,
                            Outcome::Ok { .. } | Outcome::Trap(Trap::OutOfMemory | Trap::OutOfFuel)
                        ),
                        "{src}: {r:?}"
                    );
                    stops += usize::from(matches!(r, Outcome::Trap(_)));
                }
            }
            assert!(stops > 10, "{src}: {stops} stops");
        }
        // Without end: jobs that make jobs, and jobs that pile up.
        let endless = "(function f() { queueMicrotask(f); })()";
        assert_eq!(limited(endless, 1 << 22, MEMORY), Outcome::Trap(Trap::OutOfFuel));
        let flood = "for (;;) queueMicrotask(Date)";
        assert_eq!(limited(flood, FUEL, 2 << 20), Outcome::Trap(Trap::OutOfMemory));
    });
}

#[test]
fn text_is_paid_for_by_its_length() {
    let fuel = |src: &str| {
        on_test_stack(|| {
            let mut vm = Vm::new(Budget::new(FUEL, MEMORY)).unwrap();
            host(&mut vm);
            vm.run_source("var s = 'a'.repeat(1 << 20), b = btoa(s)");
            let before = vm.heap.budget.fuel_used();
            text(vm.run_source(src), src);
            vm.heap.budget.fuel_used() - before
        })
    };
    for src in ["btoa(s).length", "atob(b).length"] {
        assert!(fuel(src) > (1 << 20) / 4, "{src}: {}", fuel(src));
    }
}

#[test]
fn base64_asks_whether_there_is_memory_for_all_of_it() {
    use fabric_engine::budget::Room;
    // Room for the string, and for one of the two texts that `btoa` makes of it.
    fn room_for(bytes: usize) -> Room {
        if bytes < 600_000 {
            Room::Plenty
        } else {
            Room::None
        }
    }
    for (src, fits) in [
        ("btoa('x'.repeat(200000)).length", true),
        ("btoa('x'.repeat(400000)).length", false),
        ("atob('YWJj'.repeat(20000)).length", true),
        ("atob('YWJj'.repeat(50000)).length", false),
    ] {
        let outcome = on_test_stack(move || {
            let mut vm = Vm::new(Budget::with_memory(FUEL, MEMORY, room_for)).unwrap();
            assert!(vm.install_host_globals().is_ok());
            vm.run_source(src)
        });
        match outcome {
            Outcome::Ok { .. } if fits => {}
            Outcome::Trap(Trap::OutOfMemory) if !fits => {}
            other => panic!("{src}: {other:?}"),
        }
    }
}
