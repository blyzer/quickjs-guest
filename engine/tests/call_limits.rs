//! Calls under limits: where a limit may strike while a call is half made, what the value stack counts for,
//! and work whose size a script chooses.

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;

const FUEL: u64 = 1 << 40;
const MEMORY: u64 = 256 << 20;

/// Do `f` on a thread with a big stack: a debug build needs more of it.
fn on_a_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let t = std::thread::Builder::new().stack_size(64 << 20).spawn(f).unwrap();
    t.join().expect("no panic")
}

fn run(src: &str, fuel: u64, memory: u64) -> Report {
    let src = src.to_string();
    on_a_big_stack(move || Vm::run(&src, Limits { fuel, memory }))
}

fn value(src: &str) -> String {
    match run(src, FUEL, MEMORY).outcome {
        Outcome::Ok { value } => value,
        other => panic!("{src}: {other:?}"),
    }
}

fn fuel(src: &str) -> u64 {
    let r = run(src, FUEL, MEMORY);
    assert!(matches!(r.outcome, Outcome::Ok { .. }), "{src}: {:?}", r.outcome);
    r.fuel_used
}

/// Run `src` under every fuel limit up to what it takes, and under memory limits up to its peak. A
/// limit that is too small stops the run with its own trap and nothing else, and one that is enough
/// changes nothing. The limits that only the making of the machine meets are thinned out.
fn sweep(src: &'static str) {
    on_a_big_stack(move || {
        let at = |fuel, memory| Vm::run(src, Limits { fuel, memory });
        let whole = at(FUEL, MEMORY);
        let made = Vm::run(
            "",
            Limits {
                fuel: FUEL,
                memory: MEMORY,
            },
        );
        assert!(
            matches!(whole.outcome, Outcome::Ok { .. }),
            "{src}: {:?}",
            whole.outcome
        );
        let few = (0..made.fuel_used).step_by(499);
        for fuel in few.chain(made.fuel_used - 5..=whole.fuel_used) {
            let r = at(fuel, MEMORY);
            if fuel < whole.fuel_used {
                assert_eq!(r.outcome, Outcome::Trap(Trap::OutOfFuel), "{src}: fuel {fuel}");
            } else {
                assert_eq!(r.outcome, whole.outcome);
            }
        }
        let few = (0..made.mem_peak).step_by(20_011);
        for memory in few.chain((made.mem_peak - 64..whole.mem_peak).step_by(8)) {
            match at(FUEL, memory).outcome {
                Outcome::Trap(Trap::OutOfMemory) => {}
                // A collection that comes sooner can make the program fit.
                o => assert_eq!(o, whole.outcome, "{src}: memory {memory}"),
            }
        }
    });
}

#[test]
fn a_limit_that_strikes_while_an_async_function_starts_is_a_trap() {
    sweep("async function f() { [1, 2, 3].join() } f(); 1");
    sweep("Promise.resolve().then(async () => { [1, 2, 3].join() }); 1");
    sweep("Promise.resolve().then(async () => { [1].join(); await [2].join(); [3].join() }); 1");
    sweep("[1, 2].map(async (x) => { [x].join() }).length");
    sweep("async function f() { throw [1].join() } Promise.resolve().then(f).catch(() => 1); 1");
}

#[test]
fn a_limit_that_strikes_while_a_generator_starts_is_a_trap() {
    sweep("Promise.resolve().then(async function* () { yield [1].join() }); 1");
    sweep("async function* g() { yield [1].join() } g().next(); 1");
    sweep("Promise.resolve().then(function* () { yield [1].join() }); 1");
    sweep("[1, 2].map(function* (x) { yield x }).map((g) => g.next().value).length");
    sweep("[1, 2].map(async function* (x) { yield x }).map((g) => g.next()).length");
    sweep("Array.from((function* () { yield* [1, 2] })()).length");
}

#[test]
fn an_async_function_that_loops_in_a_job_runs_out() {
    let r = run("Promise.resolve().then(async () => { for (;;); })", 100_000, MEMORY);
    assert_eq!(r.outcome, Outcome::Trap(Trap::OutOfFuel));
    let src = "Promise.resolve().then(async () => { var a = []; for (;;) a.push([a]) })";
    assert_eq!(run(src, FUEL, 1 << 20).outcome, Outcome::Trap(Trap::OutOfMemory));
}

/// `BODY` runs after native calls nested to a depth where `new A('')`, whose parent is a bound function, has room
/// for its first step and none for the second.
const FAILED_NEW: &str = "
    var BF = Function.bind(); BF.prototype = {}; var hit = 0, bad = 0;
    function inner() { (function () { class A extends BF {} try { new A('') } catch (e) { hit++ } })() }
    function mk(n, g) { var p = { get x() { g(); return 1 } }; while (n--) p = [p]; return p }
    var P2, P1 = mk(400, function () { JSON.stringify(P2) });
    function rec(d) { return d ? [0].map(function () { return rec(d - 1) })[0] : JSON.stringify(P1) }
    for (var n = 240; n < 256; n++) {
        hit = 0; P2 = mk(n, inner); try { rec(100) } catch (e) {}
        if (hit) { BODY }
    }
    bad";

#[test]
fn a_construction_that_failed_leaves_no_new_target_behind() {
    let plain = "if (Object.getPrototypeOf(Function('return 1')) !== Function.prototype) bad++";
    assert_eq!(value(&FAILED_NEW.replace("BODY", plain)), "0");
    // The class is garbage by the time `Function` runs.
    let collected = "for (var j = 0, a = []; j < 200000; j++) a.push({}); a = null; Function('return 1')";
    assert_eq!(value(&FAILED_NEW.replace("BODY", collected)), "0");
}

#[test]
fn the_locals_of_nested_calls_count_as_memory() {
    let src = "var ps = []; for (var i = 0; i < 20000; i++) ps.push('p' + i);
               var f = Function(ps.join(), 'try { return p0(p0, p1) } catch (e) { return 1 }'); f(f)";
    assert_eq!(run(src, FUEL, 64 << 20).outcome, Outcome::Trap(Trap::OutOfMemory));
    // 1000 frames of 20,000 values, of 16 bytes at the least.
    let r = run(src, FUEL, 4 << 30);
    assert_eq!(r.outcome, Outcome::Ok { value: "1".into() });
    assert!(r.mem_peak > 320_000_000, "{}", r.mem_peak);
}

#[test]
fn the_arguments_of_nested_calls_count_as_memory() {
    let list = "var a = []; for (var i = 0; i < 60000; i++) a.push(i); var d = 0;";
    for call in [
        "f.apply(null, a)",
        "f(...a)",
        "Reflect.apply(f, null, a)",
        "new f(...a)",
    ] {
        let src = format!("{list} function f() {{ arguments; return d++ < 100 ? {call} : 1 }} f()");
        let r = run(&src, FUEL, 16 << 20);
        assert_eq!(r.outcome, Outcome::Trap(Trap::OutOfMemory), "{call}");
    }
    for src in [
        // Natives that call natives, with no frame of a script function between them.
        "a[0] = Reflect.apply; a[1] = null; a[2] = a; Reflect.apply(Reflect.apply, null, a)",
        "var p = function () {}; for (var i = 0; i < 60; i++) p = new Proxy(p, {}); p(...a)",
        "var c = Function.prototype.call; for (var i = 0; i < 100; i++) a[i] = c; c.apply(c, a)",
        "var p = function () {}; for (var i = 0; i < 60; i++) p = p.bind(null, ...a); p()",
    ] {
        let r = run(&format!("{list} {src}"), FUEL, 16 << 20);
        assert_eq!(r.outcome, Outcome::Trap(Trap::OutOfMemory), "{src}");
    }
    // Operands that wait on the stack while a later argument is evaluated.
    let src = "var f = Function('n', 'return n ? f(' + '0,'.repeat(50000) + 'f(n - 1)) : 1'); f(500)";
    assert_eq!(run(src, FUEL, 64 << 20).outcome, Outcome::Trap(Trap::OutOfMemory));
}

#[test]
fn the_values_of_nested_generators_count_as_memory() {
    let src = "var ps = []; for (var i = 0; i < 20000; i++) ps.push('p' + i);
               var G = Object.getPrototypeOf(function* () {}).constructor;
               var g = G(ps.join(), 'if (p0 < 900) yield* p1(p0 + 1, p1)'); g(0, g).next().done";
    assert_eq!(run(src, FUEL, 64 << 20).outcome, Outcome::Trap(Trap::OutOfMemory));
}

#[test]
fn the_memory_of_a_deep_stack_comes_back() {
    // The recursion takes half of the limit, and what follows more than the other half.
    let deep = "var ps = []; for (var i = 0; i < 200; i++) ps.push('p' + i);
                var f = Function(ps.join(), 'return p0 ? f(p0 - 1) : 1');";
    let fill = "a = null; var a = []; for (var i = 0; i < 40000; i++) a.push({ i });";
    let src = format!("{deep} f(900); {fill} f(900); {fill} f(900); {fill} f(900); a.length");
    let r = run(&src, FUEL, 24 << 20);
    assert_eq!(r.outcome, Outcome::Ok { value: "40000".into() });
    assert!(r.mem_peak > 12 << 20, "{}", r.mem_peak);
}

#[test]
fn small_functions_nest_without_counting_their_stack() {
    let nested = |n| format!("function f(n, a, b) {{ return n ? f(n - 1, a, b) : 1 }} f({n})");
    let (one, many) = (run(&nested(1), FUEL, MEMORY), run(&nested(990), FUEL, MEMORY));
    assert_eq!(
        one.mem_peak + 8,
        many.mem_peak,
        "only the text is longer, by two characters"
    );
}

#[test]
fn a_function_pays_for_many_locals() {
    let calls = |params: usize, n: usize| {
        let ps: Vec<String> = (0..params).map(|i| format!("p{i}")).collect();
        fuel(&format!(
            "var f = Function('{}', ''); for (var i = 0; i < {n}; i++) f()",
            ps.join(",")
        ))
    };
    let per_call = |params| (calls(params, 1100) - calls(params, 100)) / 1000;
    assert_eq!(per_call(60), per_call(1));
    assert_eq!(per_call(6400), per_call(1) + 400);
}

#[test]
fn a_variable_many_scopes_out_costs_by_distance() {
    // 1000 reads and 1000 writes of a variable `n` scopes out, without the cost of the scopes.
    let per_access = |n: usize| {
        let (open, close) = ("{ let a; () => a;".repeat(n), "}".repeat(n));
        let src = |times| {
            format!("(function () {{ let z = 1; () => z; {open} for (var i = 0; i < {times}; i++) {{ z; z = 1; }} {close} }})()")
        };
        (fuel(&src(1100)) - fuel(&src(100))) as f64 / 1000.0
    };
    let near = per_access(0);
    assert_eq!(per_access(7), near, "ordinary code pays nothing");
    assert_eq!(per_access(8), near + 2.0);
    assert_eq!(per_access(300), near + 2.0 * 147.0);
}

#[test]
fn taking_the_oldest_entry_of_a_map_costs_the_same_whatever_its_size() {
    let per_round = |n: usize| {
        let src = |rounds| {
            format!(
                "var m = new Map(); for (var i = 0; i < {n}; i++) m.set(i, i);
                 for (var i = 0; i < {rounds}; i++) {{ var k = m.keys().next().value; m.delete(k); m.set({n} + i, i) }}
                 m.size"
            )
        };
        (fuel(&src(3000)) - fuel(&src(0))) as f64 / 3000.0
    };
    let (small, large) = (per_round(10), per_round(10_000));
    assert!(large < small + 5.0, "{small} for 10 entries, {large} for 10,000");
}

#[test]
fn apply_keeps_what_the_getters_of_its_list_gave() {
    // Each getter gives a fresh object, and the next one makes enough garbage for a collection.
    let src = "function churn() { for (var i = 0, a = []; i < 60000; i++) a.push({}); }
               var list = { length: 3, get 0() { return { v: 1 } }, get 1() { churn(); return { v: 2 } }, get 2() { churn(); return { v: 3 } } };
               function f(a, b, c) { return [a.v, b.v, c.v].join() }
               [f.apply(null, list), Reflect.apply(f, null, list), Reflect.construct(function (a, b, c) { this.r = f(a, b, c) }, list).r].join('|')";
    assert_eq!(value(src), "\"1,2,3|1,2,3|1,2,3\"");
}

#[test]
fn reading_a_list_of_arguments_costs_for_each() {
    for call in [
        "f.apply(null, l)",
        "Reflect.apply(f, null, l)",
        "Reflect.construct(f, l)",
    ] {
        let src = |n: u32| {
            format!("var f = function () {{}}, l = (function () {{ return arguments }})(...Array({n}).fill(1)), g = () => {call}; g(); g()")
        };
        let without = |n| fuel(&src(n)) - fuel(&src(n).replace("; g(); g()", ""));
        // Once for reading it, and once for what it takes to have it on the stack.
        let each = (without(3000) - without(1000)) as f64 / 2000.0 / 2.0;
        assert!(each >= 1.0, "{call}: {each}");
    }
}

/// Whether a function can construct, and which realm it is from, are found at the end of its chain.
#[test]
fn a_chain_of_bound_functions_is_paid_for_by_length() {
    for call in ["Reflect.construct(Object, [], f)", "Reflect.construct(Array, [], f)"] {
        let src = |links: u32, calls: u32| {
            format!("var f = function () {{}}; for (var i = 0; i < {links}; i++) f = f.bind(); for (var i = 0; i < {calls}; i++) {call}; 0")
        };
        let per_call = |links| (fuel(&src(links, 11)) - fuel(&src(links, 1))) / 10;
        let each = (per_call(2000) - per_call(1000)) as f64 / 1000.0;
        assert!(each >= 1.0, "{call}: {each}");
    }
}

/// The text of a double far from 1 can take the standard library microseconds, and so can reading 20 digits.
#[test]
fn numbers_that_take_long_to_write_or_read_are_paid_for() {
    let each = |src: &str| {
        let make = |n: u32| fuel(&src.replace('#', &n.to_string()));
        (make(2_000) - make(1_000)) / 1_000
    };
    for (slow, quick, more) in [
        ("4.2560181230567925e-307", "7", 18),
        ("4.2444661472555267e307", "7", 18),
        ("1.5", "7", 3),
    ] {
        for src in [
            "var a = new Array(#).fill(@); JSON.stringify(a)",
            "var a = new Array(#).fill(@); a.join('')",
            "for (var i = 0; i < #; i++) String(@)",
            "for (var i = 0; i < #; i++) (@).toString()",
        ] {
            let (s, q) = (each(&src.replace('@', slow)), each(&src.replace('@', quick)));
            assert!(s >= q + more, "{src} {slow}: {s} and {q}");
        }
    }
    for src in [
        "var s = '@'; for (var i = 0; i < #; i++) +s",
        "var s = '@'; for (var i = 0; i < #; i++) parseFloat(s)",
        "JSON.parse('[' + new Array(#).fill('@').join() + ']')",
    ] {
        let (s, q) = (
            each(&src.replace('@', "2.4703282292062327208e-324")),
            each(&src.replace('@', "2.470328229206232e-324")),
        );
        assert!(s >= q + 90, "{src}: {s} and {q}");
    }
}
