//! Arrow functions: the places where the engine follows the specification and QuickJS does not.

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;

fn run(src: &str) -> Outcome {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || Vm::run(&src, Limits::default()).outcome)
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn an_arrow_body_in_a_for_initializer_does_not_take_the_in_operator() {
    // ConciseBody[?In]: inside `for (` the `in` ends the initializer, so this is a for-in with a
    // second declarator, a SyntaxError. QuickJS accepts it and prints true; the spec does not.
    let o = run("for (var f = () => 'a' in { a: 1 }, i = 0; i < 1; i++) {}");
    assert!(matches!(&o, Outcome::SyntaxError { .. }), "{o:?}");
    // Parenthesized, the `in` is fine.
    let o = run("var r = []; for (var f = () => ('a' in { a: 1 }), i = 0; i < 1; i++) r.push(f()); r.join()");
    assert!(matches!(&o, Outcome::Ok { value } if value == "\"true\""), "{o:?}");
}

#[test]
fn a_template_normalises_crlf_and_cr_to_lf() {
    // A carriage return cannot live in the corpus file, so this is checked here: `a\r\nb` is three
    // characters, with a line feed in the middle, and so is `a\rb`.
    for src in ["`a\r\nb`.charCodeAt(1)", "`a\rb`.charCodeAt(1)", "`a\r\nb`.length - 1"] {
        let want = if src.ends_with("- 1") { "2" } else { "10" };
        let o = run(src);
        assert!(matches!(&o, Outcome::Ok { value } if value == want), "{src:?}: {o:?}");
    }
}

#[test]
fn parameters_follow_the_specification_where_quickjs_differs() {
    // With no `var a` in the body, `a = 99` assigns the parameter itself, which the default's closure
    // also sees: 99. QuickJS prints 1.
    let o = run("function f(a, g = () => a) { a = 99; return g(); } f(1)");
    assert!(matches!(&o, Outcome::Ok { value } if value == "99"), "{o:?}");
    // A setter takes exactly one plain parameter; a rest parameter is a SyntaxError. QuickJS accepts it.
    let o = run("var o = { set s(...v) {} }");
    assert!(matches!(&o, Outcome::SyntaxError { .. }), "{o:?}");
}
