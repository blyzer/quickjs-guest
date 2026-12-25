//! Destructuring, and the places the engine follows the specification where QuickJS does not.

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

fn err(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Error { name, .. } => name,
        Outcome::SyntaxError { .. } => "SyntaxError".to_string(),
        Outcome::Unsupported { what } => format!("Unsupported: {what}"),
        other => panic!("{src:?}: {other:?}"),
    }
}

const SER: &str = "function ser(o) { return Object.keys(o).map(function (k) { return k + '=' + o[k]; }).join(); } ";

#[test]
fn spreading_a_string_into_an_object_copies_its_indices() {
    // QuickJS ignores every primitive source in an object spread, so `{...'ab'}` is `{}` there. The
    // specification converts the source with ToObject first, and `Object.assign` agrees with it.
    assert_eq!(ok(&format!("{SER} ser({{ ...'ab' }})")), "\"0=a,1=b\"");
    assert_eq!(ok(&format!("{SER} ser({{ ...'ab', ...[7] }})")), "\"0=7,1=b\"");
    assert_eq!(ok(&format!("{SER} ser({{ ...5, ...true, ...null }})")), "\"\"");
}

#[test]
fn pattern_parameters_bind_before_the_body_runs() {
    assert_eq!(
        ok("function f({ a }, [b]) { var a2 = a; return a2 + b; } f({ a: 1 }, [2])"),
        "3"
    );
    assert_eq!(err("function f([a]) { let a = 1; } f([1])"), "SyntaxError");
}

#[test]
fn a_function_in_a_pattern_may_have_statements_after_a_shorthand_default() {
    for (src, value) in [
        ("let a, b; ({a = 1, b = () => { a++ }} = {}); b(); a", "2"),
        ("let a, b; [{a = 1}, b = () => { a++ }] = [{}]; b(); a", "2"),
        ("let a, b; for ({a = 1, b = function () { a++ }} of [{}]) b(); a", "2"),
        (
            "let a, b; for ({a = 1, b = function () { for (0; a < 3;) a++ }} of [{}]) b(); a",
            "3",
        ),
        (
            "let d, O; ({d = 1, x: O = class { m() { 5 } }} = {}); d + typeof O",
            "\"1function\"",
        ),
    ] {
        assert_eq!(ok(src), value, "{src}");
    }
    assert_eq!(
        err("let a, b; ({a = 1, b = () => { ({c = 1}); }} = {});"),
        "SyntaxError"
    );
}

#[test]
fn a_default_may_not_read_a_name_a_later_pattern_binds() {
    // A ReferenceError, as the specification says (this was "Unsupported" until parameters could
    // start uninitialized; corpus/language-gaps.js compares it with QuickJS).
    assert_eq!(err("function f(a = b, { b } = {}) { return a; } f()"), "ReferenceError");
    assert_eq!(ok("function f(a = b, { b } = { b: 4 }) { return a; } f(1)"), "1");
}

#[test]
fn temporary_slots_are_reused_between_patterns() {
    // Each pattern needs a few frame slots of its own; they must not pile up across a long function.
    let mut src = String::from("function f() { var s = 0; ");
    for i in 0..400 {
        src.push_str(&format!(
            "var [a{i}, {{ b: b{i} }}] = [{i}, {{ b: 1 }}]; s = s + a{i} + b{i}; "
        ));
    }
    src.push_str("return s; } f()");
    assert_eq!(ok(&src), (400 * 399 / 2 + 400).to_string());
}

#[test]
fn a_lexical_declaration_may_not_reuse_a_pattern_parameter_name() {
    // QuickJS accepts both of these; the specification makes them early errors.
    assert_eq!(err("function f([a]) { let a = 1; } f([1])"), "SyntaxError");
    assert_eq!(err("function f({ a }) { const a = 1; } f({})"), "SyntaxError");
    assert_eq!(err("try { throw [1]; } catch ([a]) { let a = 2; }"), "SyntaxError");
    assert_eq!(
        err("try { throw {}; } catch ({ a }) { function a() {} }"),
        "SyntaxError"
    );
    // A `var` of a simple catch parameter's name is allowed (Annex B), a pattern's is not.
    assert_eq!(ok("var r; try { throw 1; } catch (e) { var e = 2; r = e } r"), "2");
    assert_eq!(err("try { throw [1]; } catch ([a]) { var a = 2; }"), "SyntaxError");
}

#[test]
fn a_parenthesized_target_does_not_name_its_default() {
    // IsIdentifierRef of the target is false. QuickJS names these.
    let src = "var f, r = []; [(f) = function () {}] = []; r.push(f.name); ({ a: (f) = () => 1 } = {}); r.push(f.name);
        for ([(f) = class {}] of [[]]) r.push(f.name); [f = function () {}] = []; r.push(f.name);
        ({ f = class {} } = {}); r.push(f.name); r.join()";
    assert_eq!(ok(src), "\",,,f,f\"");
}
