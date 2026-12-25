//! What native code holds outside the heap counts as memory for as long as it is held, whatever holds it: the
//! lists of a sort, of an iterable, of keys and of descriptors, the text of a join, and the text that the
//! completion value or an uncaught error becomes. A counting allocator measures what there really is.

mod stack;

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;
use stack::on_test_stack;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

const FUEL: u64 = 1 << 40;
const MB: u64 = 1_000_000;

thread_local! {
    static LIVE: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

fn add(n: usize) {
    let _ = LIVE.try_with(|l| {
        l.set(l.get() + n);
        let _ = PEAK.try_with(|p| p.set(p.get().max(l.get())));
    });
}

fn remove(n: usize) {
    let _ = LIVE.try_with(|l| l.set(l.get().saturating_sub(n)));
}

// SAFETY: every call goes to the system allocator unchanged; the counters are plain thread-local cells
// that never allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        add(l.size());
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        remove(l.size());
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        // The old and the new block both exist while the contents move.
        add(new);
        let q = System.realloc(p, l, new);
        remove(l.size());
        q
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Run `src`: the report, and the most bytes that were allocated at once.
fn run(src: &str, fuel: u64, memory: u64) -> (Report, u64) {
    // The counters are the thread's own.
    on_test_stack(|| {
        let before = LIVE.get();
        PEAK.set(before);
        let r = Vm::run(src, Limits { fuel, memory });
        (r, (PEAK.get() - before) as u64)
    })
}

fn value_of(r: &Report, src: &str) -> String {
    match &r.outcome {
        Outcome::Ok { value, .. } => value.clone(),
        other => panic!("{src}: {other:?}"),
    }
}

fn is_out_of_memory(r: &Report) -> bool {
    matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory))
}

/// Uses `n` bytes or so of live arrays.
const FILL: &str =
    "function fill(n) { var a = []; for (var i = 0; i < n / 16000; i++) a.push(new Array(1000).fill(i)); return a } ";

/// Programs that hold several lists or texts at once, more of them than the limit has room for.
const HELD: &[(&str, &str)] = &[
    (
        "a sort with a comparator, nested",
        "var t = new Uint8Array(300000), d = 0;
         function c(a, b) { if (++d < 30) new Uint8Array(t.buffer).sort(c); throw 1 } try { t.sort(c) } catch (e) {} d",
    ),
    (
        "toSorted with a comparator, nested",
        "var t = new Float64Array(200000), d = 0;
         function c(a, b) { if (++d < 30) t.toSorted(c); throw 1 } try { t.toSorted(c) } catch (e) {} d",
    ),
    (
        "the text of a join, nested",
        "var S = 'x'.repeat(1000000), d = 0;
         function go() { var it = { __proto__: Iterator.prototype, i: 0, next() { if (this.i++ == 1) { if (++d < 100) go(); \
         return { done: true } } return { value: S } } }; it.join('') } go(); d",
    ),
    (
        "what an iterable gives a typed array",
        "function* g() { for (var i = 0; i < 600000; i++) yield 0; keep = fill(13e6) } var keep; new Uint8Array(g()).length",
    ),
    (
        "what an iterable gives TypedArray.from",
        "function* g() { for (var i = 0; i < 600000; i++) yield 0; keep = fill(13e6) } var keep; Uint8Array.from(g()).length",
    ),
    (
        "what a filter keeps",
        "var keep, n = 0; new Uint8Array(600000).filter(() => { if (++n == 600000) keep = fill(13e6); return true }).length",
    ),
    (
        "descriptors",
        "var d = 0, o = {}; for (var i = 1; i < 5000; i++) o['k' + i] = { value: 1 };
         Object.defineProperty(o, 'z', { get() { if (d++ < 40) Object.defineProperties({}, o); throw 1 }, enumerable: true });
         try { Object.defineProperties({}, o) } catch (e) { d }",
    ),
    (
        "names that are copied",
        "var d = 0, o = { get a() { if (d++ < 60) Object.assign({}, o); throw 1 } };
         for (var i = 1; i < 20000; i++) o['k' + i] = 1; try { Object.assign({}, o) } catch (e) { d }",
    ),
    (
        "indices that are read",
        "var d = 0, o = new Array(40000).fill(1);
         Object.defineProperty(o, 'z', { get() { if (d++ < 60) ({ ...o }); throw 1 }, enumerable: true });
         try { ({ ...o }) } catch (e) { d }",
    ),
    (
        "names of a loop",
        "var d = 0, o = {}; for (var i = 1; i < 20000; i++) o['k' + i] = 1;
         Object.setPrototypeOf(o, new Proxy({}, { ownKeys() { if (d++ < 60) for (var k in o); throw 1 } }));
         try { for (var k in o); } catch (e) { d }",
    ),
];

#[test]
fn what_natives_hold_while_script_runs_is_counted() {
    for (name, src) in HELD {
        let src = format!("{FILL}{src}");
        let (r, real) = run(&src, FUEL, 20 * MB);
        assert!(is_out_of_memory(&r), "{name}: {:?}", r.outcome);
        // An iterable leaves result objects behind, which take more than they count for.
        if name.starts_with("what an iterable") {
            continue;
        }
        assert!(real < 28 * MB, "{name}: {real} bytes under a limit of 20 MB");
        // With room for all of it the program ends, and what was counted is about what there was. Small strings
        // take more than they count for.
        let (r, real) = run(&src, FUEL, 4000 * MB);
        value_of(&r, name);
        assert!(real < 2 * r.mem_peak + 4 * MB, "{name}: {real} of {}", r.mem_peak);
    }
}

/// Everything held is given back, on every way out: a loop of calls that return, throw or run into an
/// iterator that does ends with the memory it began with. A stress run checks the counts themselves.
#[test]
fn what_natives_held_is_given_back() {
    for call in [
        "t.sort((a, b) => 0)",
        "t.sort(() => { throw 1 })",
        "t.toSorted(() => { throw 1 })",
        "g().join('-')",
        "g(1).join('-')",
        "Iterator.from([{ toString() { throw 1 } }]).join()",
        "new Uint8Array(g())",
        "new Uint8Array(g(1))",
        "Uint8Array.from(g(1))",
        "Uint8Array.from(g(), () => { throw 1 })",
        "t.filter(x => { if (++n % t.length == 0) throw 1; return true })",
        "Object.defineProperties({}, o)",
        "Object.defineProperties({}, { ...o, get z() { throw 1 } })",
        "Object.assign({}, o, { get z() { throw 1 } })",
        "for (var k in o) { if (k == 'k9') throw 1 }",
        "Object.keys(new Proxy(o, { getOwnPropertyDescriptor() { throw 1 } }))",
        "JSON.stringify(o, (k, v) => { if (k == 'k10') throw 1; return v })",
    ] {
        let src = |times: u32, size: u32| {
            format!(
                "var t = new Uint8Array({size}0), n = 0, o = {{}}; for (var i = 0; i < {size}; i++) o['k' + i] = {{ value: i }};
                 function* g(x) {{ for (var i = 0; i < {size}0; i++) yield i; if (x) throw 1 }}
                 for (var i = 0; i < {times}; i++) try {{ {call} }} catch (e) {{ if (e !== 1) throw e }} 1"
            )
        };
        let (r, _) = run(&src(200, 1000), FUEL, 8 * MB);
        assert_eq!(value_of(&r, call), "1");
        let limits = Limits {
            fuel: FUEL,
            memory: 64 * MB,
        };
        let r = on_test_stack(|| Vm::run_steps_with(&[&src(1, 40)], limits, true));
        assert_eq!(value_of(&r, call), "1");
    }
}

#[test]
fn the_text_of_the_result_is_paid_for_and_counted() {
    let big = "var s = 'x'.repeat(100000), a = []; for (var i = 0; i < 300; i++) a.push(s); ";
    for value in [
        "a",
        "({ a })",
        "a.map(x => ({ x }))",
        "a.map(x => ({ get x() { return x + 1 } }))",
    ] {
        let src = format!("{big}{value}");
        let (r, real) = run(&src, FUEL, 4 * MB);
        assert!(is_out_of_memory(&r), "{value}: {:?}", r.outcome);
        assert!(real < 7 * MB, "{value}: {real} bytes under a limit of 4 MB");
        // Nothing of the kind is free, so a little fuel is a little work.
        let (r, real) = run(&src, 1_000_000, 4000 * MB);
        assert!(
            matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)),
            "{value}: {:?}",
            r.outcome
        );
        assert!(real < 40 * MB, "{value}: {real}");
        let (r, real) = run(&src, FUEL, 4000 * MB);
        assert!(value_of(&r, value).len() > 30_000_000);
        assert!(r.fuel_used > 30_000_000 / 16, "{value}: {}", r.fuel_used);
        assert!(real < r.mem_peak + r.mem_peak / 8, "{value}: {real} of {}", r.mem_peak);
    }
    // Numbers, and a list of nothing much.
    for value in ["new Array(1000000).fill(0.1)", "var a = []; a.length = 4000000; a"] {
        let (r, real) = run(value, FUEL, 4000 * MB);
        value_of(&r, value);
        assert!(
            real < r.mem_peak + r.mem_peak / 8 + MB,
            "{value}: {real} of {}",
            r.mem_peak
        );
        let (r, _) = run(value, FUEL, r.mem_peak - 1);
        assert!(is_out_of_memory(&r), "{value}: {:?}", r.outcome);
    }
    // It counts as long as jobs run.
    let src = format!("{FILL}var keep; Promise.resolve().then(() => {{ keep = fill(9e6) }}); 'x'.repeat(3e6)");
    assert!(is_out_of_memory(&run(&src, FUEL, 11 * MB).0));
    assert_eq!(value_of(&run(&src, FUEL, 14 * MB).0, &src).len(), 3_000_002);
}

#[test]
fn the_text_of_an_uncaught_error_is_paid_for_and_counted() {
    for (src, texts) in [
        ("throw 'x'.repeat(4e6)", 1),
        ("throw new Error('x'.repeat(4e6))", 1),
        ("throw { toString() { return 'x'.repeat(4e6) } }", 1),
        ("var e = new Error('x'.repeat(4e6)); e.name = e.message; throw e", 2),
        (
            "var e = new Error('x'); e.name = { toString() { return '\\u4e00'.repeat(2e6) } }; throw e",
            1,
        ),
    ] {
        let (r, real) = run(src, FUEL, 7 * MB);
        assert!(is_out_of_memory(&r), "{src}: {:?}", r.outcome);
        assert!(real < 9 * MB, "{src}: {real} bytes under a limit of 7 MB");
        let (r, _) = run(src, 200_000, 4000 * MB);
        assert!(
            matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)),
            "{src}: {:?}",
            r.outcome
        );
        let (r, _) = run(src, FUEL, 4000 * MB);
        let Outcome::Error { name, message } = &r.outcome else {
            panic!("{src}")
        };
        assert!(name.len() + message.len() >= texts * 4_000_000, "{src}");
        assert!(r.mem_peak > (1 + texts as u64) * 4_000_000, "{src}: {}", r.mem_peak);
    }
}

/// An index that an array-like does not have gets no name: nothing could free it before the method returns.
#[test]
fn a_place_with_nothing_in_it_makes_no_name() {
    for call in [
        "Array.prototype.shift.call({ length: 1000000 })",
        "Array.prototype.unshift.call({ length: 1000000 }, 1)",
        "Array.prototype.splice.call({ length: 1000000 }, 0, 1)",
        "Array.prototype.splice.call({ length: 1000000 }, 0, 0, 1)",
        "Array.prototype.copyWithin.call({ length: 1000000 }, 0, 1)",
        "Array.prototype.reverse.call({ length: 1000000 })",
        "Array.prototype.indexOf.call({ length: 1000000 }, 1)",
        "Array.prototype.forEach.call({ length: 1000000 }, x => 1)",
        // One name that is an index makes every other one looked for.
        "var o = { 5: 1 }; Array.prototype.shift.call({ length: 1000000 })",
        "var a = []; a[100000000] = 1; Array.prototype.shift.call({ length: 1000000 })",
        "Array.prototype.shift.call(new Proxy({ length: 200000 }, {}))",
        "Array.prototype.shift.call(Object.create({ 7: 1 }, { length: { value: 1000000, writable: true } }))",
    ] {
        let (r, _) = run(call, FUEL, 16 * MB);
        value_of(&r, call);
        assert!(r.mem_peak < MB, "{call}: {}", r.mem_peak);
    }
}

/// The compiler copies a function's instructions when it is done with it: not when the copy did not fit.
#[test]
fn code_that_does_not_fit_is_not_copied() {
    let src =
        "Function('with({}){'.repeat(100)+Array.from({length:1000},(_,i)=>'n'+i+'+=1').join(';')+'}'.repeat(100));0";
    let (whole, _) = run(src, FUEL, 1000 * MB);
    assert_eq!(value_of(&whole, src), "0");
    for tenths in [6, 7, 8, 9] {
        let limit = whole.mem_peak / 10 * tenths;
        let (r, real) = run(src, FUEL, limit);
        assert!(is_out_of_memory(&r), "{tenths}");
        assert!(real <= limit, "{real} bytes under a limit of {limit}");
    }
}

/// What each `finally` does for each place that is jumped to stays with the code, and there is one entry for it however
/// many jumps go there.
#[test]
fn what_finally_does_for_jumps_is_counted() {
    let base = 2 * MB;
    let jumps =
        |n: u32| format!("'for(;;){{'+'try{{'.repeat(300)+'break;'.repeat({n})+'}}finally{{}}'.repeat(300)+'}}'");
    let labels = "Array.from({length:100},(_,i)=>'L'+i+':{').join('')+'try{'.repeat(200)+\
         Array.from({length:100},(_,i)=>'if(x)break L'+i+';').join('')+'}finally{}'.repeat(200)+'}'.repeat(100)";
    for text in [jumps(1), jumps(1000), labels.into()] {
        let src = format!("const t={text};for(let i=0;i<40;i++)Function(t);0");
        let (r, real) = run(&src, FUEL, 1000 * MB);
        assert_eq!(value_of(&r, &src), "0");
        assert!(
            real <= r.mem_peak + r.mem_peak / 4 + base,
            "{real} bytes, {} counted: {src}",
            r.mem_peak
        );
    }
}

/// `f(n)` calls itself `n` times with 880 `try` handlers open in each call, then runs `then`.
fn deep_handlers(then: &str) -> String {
    format!(
        "{FILL}var f = Function('n', 'if(n>0){{'+'try{{'.repeat(440)+'return this.f(n-1)'+\
         '}}catch{{}}finally{{}}'.repeat(440)+'}}{then}'); this.f = f; "
    )
}

#[test]
fn open_try_handlers_are_counted() {
    let calls = format!("{}f(990); 0", deep_handlers(""));
    // Each generator stops with its handlers open, and then each resumes the next.
    let generators = "var G = Function('return function*(g){'+'try{'.repeat(440)+'yield 0;g&&g.next()'+\
                      '}catch{}finally{}'.repeat(440)+'}')(), g;
                      for (var i = 0; i < 110; i++) { g = G(g); g.next() } g.next(); 0";
    for (src, limit) in [(calls.as_str(), 2 * MB), (generators, 3 * MB)] {
        let (r, real) = run(src, FUEL, limit);
        assert!(is_out_of_memory(&r), "{:?}", r.outcome);
        assert!(real < limit + 2 * MB, "{real} bytes under a limit of {limit}");
        let (r, real) = run(src, FUEL, 1000 * MB);
        assert_eq!(value_of(&r, src), "0");
        assert!(real < r.mem_peak + 2 * MB, "{real} of {}", r.mem_peak);
    }
}

/// The room of many handlers is there again once the calls are over, and garbage does not take it.
#[test]
fn the_room_of_try_handlers_is_given_back() {
    let deep = deep_handlers("");
    let src = format!("{deep}for (var i = 0; i < 3; i++) {{ f(990); fill(50e6).length }} 0");
    assert_eq!(value_of(&run(&src, FUEL, 70 * MB).0, &src), "0");
    let src = format!("{deep}var a = fill(12e6); a = 0; f(400); 0");
    assert_eq!(value_of(&run(&src, FUEL, 34 * MB).0, &src), "0");
}

/// A collection walks the open handlers, however many there are.
#[test]
fn the_walk_of_open_try_handlers_is_paid_for() {
    let cost = |depth: u32| {
        let cost = |then: &str| {
            let src = format!("{}f({depth}); 0", deep_handlers(then));
            let (r, _) = run(&src, FUEL, 1000 * MB);
            assert_eq!(value_of(&r, &src), "0");
            (r.fuel_used, u64::from(r.collections))
        };
        let (a, b) = (
            cost("for(let i=0;i<10;i++)new ArrayBuffer(300)"),
            cost("for(let i=0;i<300;i++)new ArrayBuffer(2600000)"),
        );
        (b.0 - a.0, b.1 - a.1)
    };
    let ((shallow, _), (deep, collections)) = (cost(0), cost(500));
    assert!(collections > 20, "{collections}");
    // The innermost call does all of it, with 440,000 handlers open below it.
    assert!(
        deep > shallow + collections * 440_000 / 20,
        "{deep}, {shallow} without handlers, {collections} collections"
    );
}

/// The capture slots and counters of a pattern count while it runs, and the groups of a match until they are in an array.
#[test]
fn what_a_run_of_a_regexp_holds_is_counted() {
    let peak = |loops: u32, groups: u32, run_it: &str| {
        // With enough alive that the peak is not where the pattern was compiled.
        let src = format!(
            "{FILL}var r = new RegExp('y|^x' + '(?:ab?){{2,100}}'.repeat({loops}) + '()'.repeat({groups})), a = fill(24e6); {run_it}0"
        );
        let (r, real) = run(&src, FUEL, 1000 * MB);
        assert_eq!(value_of(&r, &src), "0");
        (r.mem_peak, real)
    };
    // Two counters for each loop and two slots for each group, of 4 bytes.
    for (loops, groups, bytes) in [(20_000, 0, 160_000), (0, 20_000, 160_000), (2000, 2000, 32_000)] {
        let (before, real_before) = peak(loops, groups, "");
        let (after, real) = peak(loops, groups, "r.test('z');");
        assert!(after >= before + bytes, "{before} {after}");
        assert!(real - real_before <= after - before + 1000, "{real_before} {real}");
    }
    let (before, real_before) = peak(0, 20_000, "");
    let (after, real) = peak(0, 20_000, "r.exec('y');");
    assert!(
        real - real_before <= after - before + 10_000,
        "{}, {} counted",
        real - real_before,
        after - before
    );
}

/// A dropped value leaves its place behind when one made after it is alive. Places are of one kind each, so a
/// program that goes from kind to kind could hold as many of each as the limit has room for.
#[test]
fn what_dropped_values_leave_behind_is_counted() {
    let limit = 16 * MB;
    let make = "function a(n, f) { var x = []; for (var i = 0; i < n; i++) x.push(f(i)); return x[n - 1] } var k = [];
        k.push(a(300000, i => ({}))); k.push(a(260000, i => 'x' + i)); k.push(a(260000, i => BigInt(i) + 2n ** 60n));
        k.push(a(350000, i => Symbol())); k.push(a(70000, i => ({ ['k' + i]: 1 }))); ";
    // Small things take up to 3.3 times what they count for, and a list of them is copied to grow. This came to 164 MB.
    let (r, real) = run(&format!("{make} k.length"), FUEL, limit);
    assert!(real < 5 * limit, "{real} {:?}", r.outcome);
    // With nothing after them there is room for something else.
    let src = format!("{make} k = 0; for (var i = 0; i < 1e6; i++) [i]; new Uint8Array(28e6).fill(1).length");
    let (r, _) = run(&src, FUEL, 2 * limit);
    assert_eq!(value_of(&r, "kinds in turn"), "28000000");
    // One kind, all of them dropped but the last: what that one holds is part of the count.
    let last =
        "function a(n) { var x = []; for (var i = 0; i < n; i++) x.push({}); return x[n - 1] } var k = a(300000);";
    let (r, _) = run(&format!("{last} new Uint8Array(13e6).length"), FUEL, limit);
    assert!(is_out_of_memory(&r), "{:?}", r.outcome);
    // The next objects go there, so it is not lost for them.
    let (r, _) = run(&format!("{last} a(300000); a(300000); typeof k"), FUEL, limit);
    assert_eq!(value_of(&r, last), "\"object\"");
    // Without the last the end comes free as soon as new values have gone below it.
    let garbage = "k = 0; for (var i = 0; i < 1e6; i++) [i];";
    let (r, _) = run(&format!("{last} {garbage} new Uint8Array(13e6).length"), FUEL, limit);
    assert_eq!(value_of(&r, last), "13000000");
}
