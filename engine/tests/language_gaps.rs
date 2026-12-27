//! `Object.fromEntries` over any iterable, `new.target` in arrows, and parameter defaults that read
//! a later parameter, under the engine's limits.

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

fn value(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Ok { value } => value.trim_matches('"').to_string(),
        other => panic!("{src:?}: {other:?}"),
    }
}

#[test]
fn from_entries_over_an_endless_iterator_runs_out_of_memory() {
    let r = run_with(
        "function* g() { for (var i = 0; ; i++) yield ['k' + i, i]; } Object.fromEntries(g());",
        Limits {
            fuel: u64::MAX,
            memory: 2 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn from_entries_over_an_endless_repeat_runs_out_of_fuel() {
    // The same key every time: nothing grows, so only fuel can stop it.
    let r = run_with(
        "function* g() { for (;;) yield ['k', 1]; } Object.fromEntries(g());",
        Limits {
            fuel: 200_000,
            memory: 8 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn from_entries_keeps_its_entries_alive_across_a_collection() {
    // Each entry is built fresh and the collector runs between steps.
    let v = value(
        "function* g() { for (var i = 0; i < 400; i++) { var junk = []; for (var j = 0; j < 20; j++) junk.push({j}); yield ['k' + i, {i, pad: 'x'.repeat(30)}]; } } var o = Object.fromEntries(g()); Object.keys(o).length + ':' + o.k399.i",
    );
    assert_eq!(v, "400:399");
}

#[test]
fn a_call_costs_the_same_every_time() {
    let src = "function f(a = b, b = 1) { return a; } var r = 0; try { f(); } catch (e) { r++; } function G() { return (() => new.target)(); } new G(); Object.fromEntries(new Map([['a', 1]])).a + r";
    let a = run_with(src, Limits::default());
    let b = run_with(src, Limits::default());
    assert_eq!(
        (a.fuel_used, a.mem_peak, a.collections),
        (b.fuel_used, b.mem_peak, b.collections)
    );
    assert!(matches!(a.outcome, Outcome::Ok { .. }), "{:?}", a.outcome);
}

#[test]
fn a_parameter_default_that_throws_for_a_later_parameter_leaves_no_trace() {
    // The peak settles where the collector's trigger falls (about 1.6 MB here, the same as for a
    // function that throws a plain error); a leak would keep growing with the number of calls.
    let run = |n: u32| {
        run_with(
            &format!("function f(a = b, b) {{}} for (var i = 0; i < {n}; i++) try {{ f(); }} catch (e) {{}} 1"),
            Limits::default(),
        )
    };
    let (some, many) = (run(20_000), run(60_000));
    assert!(matches!(many.outcome, Outcome::Ok { .. }), "{:?}", many.outcome);
    assert!(
        many.mem_peak < some.mem_peak + 20_000,
        "{} vs {}",
        many.mem_peak,
        some.mem_peak
    );
}

// ---- the specification and QuickJS agree here, so these pin only the shape ----------------------

#[test]
fn the_error_for_an_uninitialized_parameter_names_it() {
    let v = value("try { (function (a = b, b) {})(); } catch (e) { e.name + ': ' + /b/.test(e.message) }");
    assert_eq!(v, "ReferenceError: true");
}

// ---- super in object literals and assignment to super properties ----------------------------------

#[test]
fn object_literals_with_super_methods_do_not_leak() {
    // Each literal keeps itself in a hidden variable while it is built; the memory comes back.
    let run = |n: u32| {
        run_with(
            &format!(
                "var base = {{ v: 1 }}; var s = 0; for (var i = 0; i < {n}; i++) {{ var o = {{ __proto__: base, m() {{ return super.v; }} }}; s += o.m(); }} s"
            ),
            Limits::default(),
        )
    };
    let (some, many) = (run(20_000), run(60_000));
    assert!(matches!(many.outcome, Outcome::Ok { .. }), "{:?}", many.outcome);
    assert!(
        many.mem_peak < some.mem_peak + 20_000,
        "{} vs {}",
        many.mem_peak,
        some.mem_peak
    );
}

#[test]
fn a_super_setter_that_loops_runs_out_of_fuel() {
    let r = run_with(
        "var o = { __proto__: { set x(v) { for (;;); } }, m() { super.x = 1; } }; o.m();",
        Limits {
            fuel: 100_000,
            memory: 4 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn a_super_assignment_keeps_its_values_alive_across_a_collection() {
    // The setter allocates enough to collect while the four operands wait on the stack.
    let v = value(
        "var o = { __proto__: { set x(v) { var junk = []; for (var i = 0; i < 3000; i++) junk.push({i}); this.got = v.tag; } }, m() { super['x'] = { tag: 'kept' + 'value' }; return this.got; } }; o.m()",
    );
    assert_eq!(v, "keptvalue");
}

#[test]
fn super_costs_the_same_every_time() {
    let src = "var o = { __proto__: { a: 1, set b(v) {} }, m() { super.b = super.a; super.c ||= 2; return super.a++; } }; o.m()";
    let a = run_with(src, Limits::default());
    let b = run_with(src, Limits::default());
    assert_eq!(
        (a.fuel_used, a.mem_peak, a.collections),
        (b.fuel_used, b.mem_peak, b.collections)
    );
    assert!(matches!(a.outcome, Outcome::Ok { .. }), "{:?}", a.outcome);
}

/// Past the last index an element has a name, which every turn of a loop makes and drops. They do not pile up, whatever
/// the limit is, and only fuel ends a loop over all of them.
#[test]
fn loops_past_the_last_index_need_little_memory() {
    let empty = run_with("0", Limits::default()).mem_peak;
    for (src, want) in [
        ("[].indexOf.call(o, 1, -3e4)", "-1"),
        ("[].includes.call(o, 1, -3e4)", "false"),
        ("[].slice.call(o, -3e4).length", "30000"),
        ("[].copyWithin.call(o, -3e4, -6e4, -3e4).length", "9007199254740991"),
        ("[].splice.call(o, -3e4, 1e4).length", "10000"),
    ] {
        let src = format!("var o = {{ length: 2 ** 53 - 1 }}; {src}");
        for room in (30..400).step_by(37) {
            let limits = Limits {
                fuel: 100_000_000,
                memory: empty + (room << 10),
            };
            let r = run_with(&src, limits);
            assert!(
                matches!(&r.outcome, Outcome::Ok { value } if value == want),
                "{src} with {room} KB: {:?}",
                r.outcome
            );
        }
    }
    for src in [
        "[].lastIndexOf.call(o, 1)",
        "[].reverse.call(o)",
        "[].reduceRight.call(o, x => x, 0)",
    ] {
        let limits = Limits {
            fuel: 3_000_000,
            memory: empty + (100 << 10),
        };
        let r = run_with(&format!("var o = {{ length: 2 ** 53 - 1 }}; {src}"), limits);
        assert!(
            matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)),
            "{src}: {:?}",
            r.outcome
        );
    }
}

/// `arguments` is no name to read in a field or a static block of a class, a shorthand property included.
#[test]
fn a_shorthand_arguments_is_an_error_in_a_class_field() {
    for src in [
        "class C { x = {arguments} }",
        "class C { static { ({arguments}) } }",
        "class C { x = () => ({arguments}) }",
        "class C { x = {a: 1, arguments, b: 2} }",
        "class C { x = eval('({arguments})') } new C",
        "class C { static x = {arguments} }",
    ] {
        let r = run_with(
            &format!("try {{ (0, eval)({src:?}); 'ran' }} catch (e) {{ e.name }}"),
            Limits::default(),
        );
        assert!(
            matches!(&r.outcome, Outcome::Ok { value } if value == "\"SyntaxError\""),
            "{src}: {:?}",
            r.outcome
        );
    }
    let src = "class C { x = function () { return {arguments}.arguments.length } } new C().x(1, 2)";
    let r = run_with(src, Limits::default());
    assert!(
        matches!(&r.outcome, Outcome::Ok { value } if value == "2"),
        "{:?}",
        r.outcome
    );
}
