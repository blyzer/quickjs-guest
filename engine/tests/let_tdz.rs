//! Temporal dead zones and the checks the compiler leaves out. `corpus/let-tdz.js` compares the
//! behaviour with QuickJS; this file has the places where QuickJS differs from the specification,
//! what a loop costs, and which accesses keep their check.

use fabric_engine::budget::Budget;
use fabric_engine::heap::Heap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::syntax::parse_script;
use fabric_engine::vm::code::Op;
use fabric_engine::vm::{compile::compile_program, run};

fn report(src: &str) -> Report {
    run(
        src,
        Limits {
            fuel: u64::MAX,
            memory: 1 << 30,
        },
    )
}

fn ok(src: &str) -> String {
    match report(src).outcome {
        Outcome::Ok { value } => value,
        other => panic!("{src}\n=> {other:?}"),
    }
}

/// Fuel per iteration of the loop `src`, a function body that runs `n` times round.
/// The counts are padded: compiling is paid for by the character, so both texts must be as long.
fn per_iteration(body: &str) -> f64 {
    let at = |n: u32| report(&format!("function f(n, a) {{ {body} }} f({n:4}, [1, 2, 3])")).fuel_used;
    (at(1100) - at(100)) as f64 / 1000.0
}

/// The checked accesses in the code of the first function of `src`.
fn checks(src: &str) -> usize {
    let mut heap = Heap::new(Budget::unlimited());
    let m = compile_program(&mut heap, &parse_script(src, false).unwrap()).unwrap();
    let checked = |o: &&Op| matches!(o, Op::GetLocalChk(..) | Op::SetLocalChk(..));
    m.codes[1].ops.iter().filter(checked).count()
}

#[test]
fn a_let_loop_costs_what_a_var_loop_does() {
    for body in [
        "for (KIND i = 0; i < n; i++) {}",
        "KIND s = 0; for (KIND i = 0; i < n; i++) { s += i; } return s;",
        "KIND s = 0; for (KIND i = 0; i < n; i++) { s = s * 3 % 7; if (s > i) s--; } return s;",
        "KIND s = 0, i = n; while (i--) { s += a[1]; a[2] = i; } return s;",
    ] {
        let (v, l) = (
            per_iteration(&body.replace("KIND", "var")),
            per_iteration(&body.replace("KIND", "let")),
        );
        assert_eq!(v, l, "{body}");
    }
    assert_eq!(per_iteration("for (let i = 0; i < n; i++) {}"), 3.0);
}

#[test]
fn a_const_in_a_loop_body_costs_one_more_than_a_var() {
    // Entering the block marks the slot uninitialized: without that the last iteration's value would
    // stay alive while this one's is made.
    let v = per_iteration("for (var i = 0; i < n; i++) { var t = i + 1; }");
    let c = per_iteration("for (let i = 0; i < n; i++) { const t = i + 1; }");
    assert_eq!(c, v + 1.0);
}

#[test]
fn a_check_stays_exactly_where_the_declaration_may_not_have_run() {
    for (n, src) in [
        (0, "function f() { let a = 1; a = a + 1; a++; return a; }"),
        (
            0,
            "function f(c) { let a = c ? 1 : 2; while (c) { a += c; } return a; }",
        ),
        (
            0,
            "function f() { let {a, b = a} = {}; let [c = b] = []; return a + b + c; }",
        ),
        (1, "function f() { return a; let a = 1; }"),
        (1, "function f() { let a = a; return a; }"),
        (1, "function f() { let {a = b, b} = {}; return a + b; }"),
        (1, "function f(c) { while (c) { if (c) a; let a = 1; a; } }"),
        // Past a case label the declaration of an earlier case may have been jumped over.
        (1, "function f(c) { switch (c) { case 0: let a = 1; a; case 1: a; } }"),
        // ... but one before the `switch` has run.
        (0, "function f(c) { let a = 1; switch (c) { case 0: a; case 1: a; } }"),
        (
            1,
            "function f(c) { switch (c) { case 0: { let a = 1; a; } let b = 2; b; case 1: b; } }",
        ),
        // Writing to a `const` checks it first, then fails.
        (1, "function f() { a = 1; const a = 2; a = 3; }"),
    ] {
        assert_eq!(checks(src), n, "{src}");
    }
}

#[test]
fn a_captured_variable_is_always_checked() {
    let mut heap = Heap::new(Budget::unlimited());
    let src = "function f() { let a = 1; a; return () => a; }";
    let m = compile_program(&mut heap, &parse_script(src, false).unwrap()).unwrap();
    let env = |i: usize| m.codes[i].ops.iter().filter(|o| matches!(o, Op::GetEnvChk(..))).count();
    assert_eq!((env(1), env(2)), (1, 1));
}

/// QuickJS gives a TypeError in each of these; the specification checks the dead zone first
/// (`SetMutableBinding`, step 3, comes before the test of an immutable binding).
#[test]
fn assigning_a_const_in_its_dead_zone_is_a_reference_error() {
    let name = |body: &str| {
        ok(&format!(
            "function f() {{ try {{ {body} }} catch (e) {{ return e.name; }} }} f()"
        ))
    };
    assert_eq!(name("c = 2; const c = 1;"), "\"ReferenceError\"");
    assert_eq!(name("const c = 1; c = 2;"), "\"TypeError\"");
    assert_eq!(name("c = 2; const c = 1; (() => c)();"), "\"ReferenceError\"");
    assert_eq!(name("const c = 1; (() => c)(); c = 2;"), "\"TypeError\"");
    assert_eq!(
        name("let X = class X { static [(() => { X = 1; })()] = 1; };"),
        "\"ReferenceError\""
    );
    assert_eq!(name("class X { m() { X = 1; } } new X().m();"), "\"TypeError\"");
}

#[test]
fn the_names_of_a_catch_pattern_have_a_dead_zone() {
    // QuickJS reads undefined. The slots hold what the blocks before left there.
    for body in [
        "{ let q = 5, w = 7; } try { throw []; } catch ([a = b, b]) { return a; }",
        "try { throw 1; let q = 1, w = 2; } catch {} try { throw {}; } catch ({ a = b, b = 2 }) { return a; }",
        "try { throw []; } catch ([a = typeof b, b]) { return a; }",
        "try { throw []; } catch ([a = (b = 1), b]) { return b; }",
        "try { throw []; } catch ([a = (() => b)(), b]) { return a; }",
        "try { throw []; } catch ([a = eval('b'), b]) { return a; }",
        // A `var` of the text has the name of the pattern's variable, and its value goes there.
        "try { throw []; } catch ([a = eval('var b = 1'), b]) { return a; }",
        "try { throw {}; } catch ({ [k]: a, k }) { return a; }",
    ] {
        let src = format!(
            "(function () {{ try {{ return (function () {{ {body} }})(); }} catch (e) {{ return e.name; }} }})()"
        );
        assert_eq!(ok(&src), "\"ReferenceError\"", "{body}");
    }
    let src = "(function () { try { throw [1, undefined, { c: 3 }]; } catch ([a, b = a + 1, { c }]) {
        a++; var get = () => [a, b, c].join(); b *= 5; { function c2() { return c; } } return get() + c2(); } })()";
    assert_eq!(ok(src), "\"2,10,33\"");
}
