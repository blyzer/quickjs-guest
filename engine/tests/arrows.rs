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

#[test]
fn a_name_in_a_parameter_pattern_hides_the_functions_own() {
    // QuickJS reads `undefined`.
    let o = run("(function f({ f }) { return f })({ f: 7 })");
    assert!(matches!(&o, Outcome::Ok { value } if value == "7"), "{o:?}");
}

#[test]
fn a_regular_expression_may_follow_the_head_of_a_statement_in_parameters() {
    // The `)` in the pattern does not close the parameters. QuickJS refuses all of these.
    for body in [
        "if (x) /[)]/.test(x)",
        "if ((x)) /[)]/.test(x); else /[(]/.test(x)",
        "while (x) /[)]/.test(x)",
        "do ; while (x) /[)]/.test(x)",
        "for (; x;) /[)]/.test(x)",
        "for (x of [`${(1)}`]) /[)]/.test(x)",
        "with (x) /[)]/.test(x)",
    ] {
        let o = run(&format!("var x = 0; ((d = () => {{ {body} }}) => typeof d)()"));
        match &o {
            Outcome::Ok { value } => assert_eq!(value, "\"function\"", "{body}"),
            // The look-ahead read it: `with` is refused by the compiler.
            Outcome::Unsupported { .. } => assert!(body.starts_with("with"), "{body}"),
            _ => panic!("{body}: {o:?}"),
        }
    }
    let o = run("var x = 0; ((d = async () => { for await (x of []) /[)]/.test(x) }) => typeof d)()");
    assert!(matches!(&o, Outcome::Ok { value } if value == "\"function\""), "{o:?}");
}

#[test]
fn a_regular_expression_may_follow_a_block_in_parameters() {
    // A `}` that ends a statement is not an operand, so the pattern's bracket or quote is no token of the
    // parameters. QuickJS refuses all of these. (Where the `}` ends an expression a `/` divides: see
    // `corpus/run-time-text.js`.)
    for body in [
        "if (x) {} /[)]/.test(x)",
        "{} /'/.test(x)",
        "{} /[)]/.test(x); {} /[(]/.test(x)",
        "for (;0;) {} /\"/.test(x)",
        "while (0) {} /[)]/.test(x)",
        "do {} while (0) /[)]/.test(x)",
        "if (0) ; else {} /[)]/.test(x)",
        "try {} finally {} /[)]/.test(x)",
        "try {} catch {} /[)]/.test(x)",
        "try {} catch (e) {} /[)]/.test(x)",
        "switch (x) {} /[)]/.test(x)",
        "switch (x) { case 1: {} /[)]/.test(x) }",
        "switch (x) { case x ? {} : 1: {} /[)]/.test(x) }",
        "a: {} /[)]/.test(x)",
        "function q() {} /[(]/.test(x)",
        "async function q() {} /[)]/.test(x)",
        "function* q() {} /[)]/.test(x)",
        "class Q {} /[)]/.test(x)",
        "class Q extends class {} {} /[)]/.test(x)",
        "class Q { static {} static { {} /[)]/.test(x) } m() { {} /[)]/.test(x) } } /[)]/.test(x)",
        "({ m() { {} /[)]/.test(x) } })",
        "x\n{} /[)]/.test(x)",
        "x\nfunction q() {} /[)]/.test(x)",
        "return\n{} /[)]/.test(x)",
        "x = () => {}\n{} /[)]/.test(x)",
        "for (x of /[)]/.source) ;",
    ] {
        let o = run(&format!("var x = 0; ((d = () => {{ {body} }}) => typeof d)()"));
        assert!(
            matches!(&o, Outcome::Ok { value } if value == "\"function\""),
            "{body}: {o:?}"
        );
    }
    // A property may have any name, and a `/` after it divides.
    let o = run("((d = { if: 6 }.if / 2, e = ')') => d)()");
    assert!(matches!(&o, Outcome::Ok { value } if value == "3"), "{o:?}");
}
