//! The scope of a parameter list with default values, where QuickJS differs from the specification
//! (it gives the body a copy of every parameter as soon as one has a default). The rest is compared
//! with QuickJS in `corpus/params-scope.js`.

use fabric_engine::budget::Budget;
use fabric_engine::heap::Heap;
use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::syntax::parse_script;
use fabric_engine::vm::code::Op;
use fabric_engine::vm::{compile::compile_program, run};

fn ok(src: &str) -> String {
    let limits = Limits {
        fuel: 100_000_000,
        memory: 1 << 30,
    };
    match run(src, limits).outcome {
        Outcome::Ok { value } => value,
        other => panic!("{src}\n=> {other:?}"),
    }
}

/// The ops of the first function of `src`.
fn ops(src: &str) -> Vec<Op> {
    let mut heap = Heap::new(Budget::unlimited());
    compile_program(&mut heap, &parse_script(src, false).unwrap())
        .unwrap()
        .codes
        .swap_remove(1)
        .ops
}

#[test]
fn an_assignment_in_the_body_reaches_the_parameter_the_defaults_see() {
    assert_eq!(
        ok("function f(a, g = () => a, h = () => { a++; }) { a = 5; h(); return [a, g()].join(); } f(1)"),
        "\"6,6\""
    );
    assert_eq!(
        ok("function f(a = () => b, b = 1) { b = 10; b++; return [a(), b].join(); } f()"),
        "\"11,11\""
    );
    let src = "function f(a, get = () => a, set = v => { a = v; }) {
        var b = 1; var own = () => a + b; set(5); b = 2; return [own(), get(), a].join(); } f(1)";
    assert_eq!(ok(src), "\"7,5,5\"");
}

#[test]
fn a_computed_key_cannot_read_a_later_parameter() {
    assert_eq!(
        ok("var r; try { (function ({ [k]: v }, k) {})({}, 1); } catch (e) { r = e.name; } r"),
        "\"ReferenceError\""
    );
}

#[test]
fn parameters_that_do_not_need_it_have_no_dead_zone_and_no_second_scope() {
    // Reads in order, and a closure over names that only the parameters bind.
    let code = ops("function f(a, b = a, { c = b, d = c } = {}, g = () => a) { var x = d; let y = x; return g; }");
    let envs = code.iter().filter(|o| matches!(o, Op::PushEnv(_))).count();
    assert_eq!(envs, 1, "one scope for the captured parameter");
    let checked = |o: &&Op| matches!(o, Op::GetLocalChk(..) | Op::SetLocalChk(..) | Op::GetEnvChk(..));
    assert_eq!(code.iter().filter(checked).count(), 0);
}
