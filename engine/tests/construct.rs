//! `[[Construct]]`, the prototype a built-in constructor gives its result, and the cost of the chains
//! of bound functions and prototypes that a script can make as long as it likes. `corpus/construct.js`
//! has the results that QuickJS agrees on.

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

fn run(src: &str) -> Report {
    let limits = Limits {
        fuel: 100_000_000,
        memory: 64 << 20,
    };
    run_with(src, limits)
}

fn value(src: &str) -> String {
    match run(src).outcome {
        Outcome::Ok { value } => value.trim_matches('"').to_string(),
        other => panic!("{src:?}: {other:?}"),
    }
}

/// `body`, run `times` times, costs at least `per` fuel each time.
#[track_caller]
fn costs(setup: &str, body: &str, per: u64) {
    let fuel = |times: u32| {
        let r = run(&format!("{setup}; for (var i = 0; i < {times}; i++) {{ {body} }} 1"));
        assert!(matches!(r.outcome, Outcome::Ok { .. }), "{body:?}: {:?}", r.outcome);
        r.fuel_used
    };
    let each = (fuel(30) - fuel(10)) / 20;
    assert!(each >= per, "{body:?} costs {each}, not {per}");
}

const BOUND: &str = "function N() {} N.prototype = Map.prototype; var f = N; \
    for (var i = 0; i < 2000; i++) { f = f.bind(); delete f.name; }";
const PROTOS: &str = "var p = {}; for (var i = 0; i < 2000; i++) p = Object.create(p); p.next = 1; var a = []; \
    Object.setPrototypeOf(a, p); var push = Array.prototype.push";

#[test]
fn no_constructor_changes_the_prototype_of_an_object_it_did_not_make() {
    // Object.prototype would be its own prototype, and every walk along the chain endless.
    for make in [
        "Reflect.construct(Object, [Object.prototype])",
        "class A extends Object {} Reflect.construct(A, [Object.prototype], Object)",
        "Reflect.construct(Object.bind(null, Object.prototype), [])",
    ] {
        let ask = "[Object.getPrototypeOf(Object.prototype), Map.prototype.isPrototypeOf({}), \
                   Object.getPrototypeOf(Object.setPrototypeOf({}, {})) === Object.prototype].join()";
        assert_eq!(value(&format!("{make}; {ask}")), ",false,false", "{make}");
    }
}

#[test]
fn a_cycle_through_a_proxy_runs_out_of_fuel() {
    // The specification walks this chain for ever.
    let r = run("var t = {}, p = new Proxy(t, {}); Object.setPrototypeOf(t, p); Map.prototype.isPrototypeOf(t)");
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn a_chain_of_bound_functions_is_charged_by_its_length() {
    costs(BOUND, "f()", 2000);
    costs(BOUND, "new f", 4000);
    costs(BOUND, "Reflect.construct(f, [], Map)", 4000);
    costs(BOUND, "({}) instanceof f", 2000);
    costs(
        &format!(
            "{BOUND}; class A {{}} Object.setPrototypeOf(A, f); class B extends A {{}}; Object.setPrototypeOf(B, f)"
        ),
        "new B",
        4000,
    );
}

#[test]
fn the_arguments_moved_along_a_chain_of_bound_functions_are_charged() {
    // Each layer puts its argument in front of all those gathered so far.
    let setup = "var f = function () { return arguments.length; }; \
        for (var i = 0; i < 2000; i++) { f = f.bind(null, 1); delete f.name; }";
    costs(setup, "f()", 2000 * 2000 / 2 / 16);
}

#[test]
fn whether_a_bound_function_is_a_constructor_takes_no_walk() {
    // The check is all these do with the chain, so the fuel is that of a short one.
    let each = |n: u32| {
        let src = |times: u32| {
            format!(
                "var f = function () {{}}; for (var i = 0; i < {n}; i++) {{ f = f.bind(); delete f.name; }} \
                 f.prototype = {{}}; for (var i = 0; i < {times}; i++) Reflect.construct(Map, [], f); 1"
            )
        };
        run(&src(20)).fuel_used - run(&src(10)).fuel_used
    };
    assert_eq!(each(3), each(3000));
}

#[test]
fn a_chain_of_prototypes_is_charged_by_its_length() {
    costs(PROTOS, "Map.prototype.isPrototypeOf(p)", 2000);
    costs(PROTOS, "Object.setPrototypeOf({}, p)", 2000);
    costs(PROTOS, "({}).__proto__ = p", 2000);
    costs(PROTOS, "p instanceof Map", 2000);
    costs(PROTOS, "Iterator.from(p)", 2000);
    // The fast path for a plain array has to know that nothing on the chain is in its way.
    costs(PROTOS, "push.call(a, 1)", 2000);
}

#[test]
fn a_chain_of_proxies_is_charged_by_its_length() {
    let setup = "var p = []; for (var i = 0; i < 2000; i++) p = new Proxy(p, {})";
    costs(setup, "Array.isArray(p)", 2000);
}

#[test]
fn a_regexp_reads_the_prototype_before_it_converts_the_pattern() {
    // `RegExpAlloc` comes before `RegExpInitialize`. QuickJS has them the other way round.
    let src = "var log = []; var nt = new Proxy(function () {}, { get: function (t, k) { log.push(String(k)); return t[k]; } }); \
        var text = function (s) { return { toString: function () { log.push(s); return ''; } }; }; \
        Reflect.construct(RegExp, [text('pattern'), text('flags')], nt); log.join()";
    assert_eq!(value(src), "prototype,pattern,flags");
}

#[test]
fn a_dynamic_function_reads_the_prototype_after_its_text_is_checked() {
    let src = "var log = []; var nt = new Proxy(function () {}, { get: function (t, k) { log.push(String(k)); return t[k]; } }); \
        try { Reflect.construct(Function, ['}'], nt); } catch (e) { log.push(e.name); } \
        Reflect.construct(Function, [{ toString: function () { log.push('body'); return ''; } }], nt); log.join()";
    assert_eq!(value(src), "SyntaxError,body,prototype");
}
