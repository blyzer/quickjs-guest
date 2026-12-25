//! Functions declared in blocks of sloppy code (Annex B.3.2) where QuickJS differs from the
//! specification, and what they cost code that has none. `corpus/annexb-functions.js` compares the rest.

use fabric_engine::budget::Budget;
use fabric_engine::heap::Heap;
use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::syntax::parse_script;
use fabric_engine::vm::compile::{compile_program, CompileError};
use fabric_engine::vm::run;

fn ok(src: &str) -> String {
    let limits = Limits {
        fuel: 10_000_000,
        memory: 1 << 26,
    };
    match run(src, limits).outcome {
        Outcome::Ok { value } => value.trim_matches('"').to_string(),
        other => panic!("{src}\n=> {other:?}"),
    }
}

/// `body` is a function's body.
fn call(body: &str) -> String {
    ok(&format!("String((function () {{ {body} }})())"))
}

#[test]
fn the_variable_gets_the_value_the_block_has() {
    // The declaration copies the block's binding when it is evaluated. QuickJS makes a new function.
    assert_eq!(call("{ f = 5; function f() {} } return f;"), "5");
    let body = "var r = []; for (var i = 0; i < 2; i++) { r.push(f); function f() {} r.push(f); } \
                return [r[0] === r[1], r[1] === r[2], r[3] === f];";
    assert_eq!(call(body), "true,false,true");
}

#[test]
fn both_branches_of_an_if_set_it() {
    let body = "var r = []; for (var x of [1, 0]) { if (x) function f() { return 1; } \
                else function f() { return 2; } r.push(f()); } return r;";
    assert_eq!(call(body), "1,2");
}

#[test]
fn two_functions_of_one_name_in_a_block() {
    // Read to the letter, each is in the way of the other. Browsers set the variable all the same, to
    // the one the block has: the last.
    let body = "{ function f() { return 1; } function f() { return 2; } } return f();";
    assert_eq!(call(body), "2");
}

#[test]
fn a_parameter_and_the_arguments_object_stay() {
    assert_eq!(
        ok("(function ({ f }) { { function f() {} } return f; })({ f: 2 })"),
        "2"
    );
    let body = "function arguments() { return 1; } { function arguments() { return 2; } } return arguments();";
    assert_eq!(call(body), "2");
    // In an arrow function it stays in its block, and code that could see the difference is refused.
    assert_eq!(
        ok("(() => { { function arguments() { return 5; } return arguments(); } })()"),
        "5"
    );
    let program = parse_script("() => { { function arguments() {} } arguments }", false).unwrap();
    match compile_program(&mut Heap::new(Budget::unlimited()), &program) {
        Err(CompileError::Unsupported(w)) => assert!(w.contains("arguments"), "{w}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn eval_skips_what_is_in_the_way_without_an_error() {
    let body = "let a = 1; { let b = 2; eval('{ function a() {} function b() {} function c() {} }'); \
                return [a, b, typeof c]; }";
    assert_eq!(call(body), "1,2,function");
    assert_eq!(
        call("for (let f = 0; f < 1; f++) eval('{ function f() {} }'); return typeof f;"),
        "undefined"
    );
    assert_eq!(
        ok("let f = 1; (0, eval)('{ function f() {} }'); [f, 'f' in globalThis].join()"),
        "1,false"
    );
    // A `catch` parameter is not in the way (B.3.4).
    let body = "try { throw 1; } catch (f) { eval('{ function f() { return 2; } }'); var r = f; } return [r, f()];";
    assert_eq!(call(body), "1,2");
}

#[test]
fn a_deleted_variable_comes_back_where_it_was() {
    // Eval code can delete its variable before the declaration is evaluated. Setting it then makes it
    // again in the calling function. QuickJS and V8 set a variable further out, or make a global.
    let body = "eval('delete f; { function f() {} }'); return typeof f;";
    assert_eq!(call(body), "function");
    assert_eq!(ok(&format!("(function () {{ {body} }})(); typeof f")), "undefined");
    assert_eq!(
        call(&format!("var f = 5; (function () {{ {body} }})(); return f;")),
        "5"
    );
}

#[test]
fn a_global_that_cannot_be_made_is_skipped() {
    let src = "Object.preventExtensions(globalThis); (0, eval)('{ function zz() {} }'); typeof zz";
    assert_eq!(ok(src), "undefined");
}

#[test]
fn code_without_one_is_the_same() {
    let ops = |src: &str| {
        let program = parse_script(src, false).unwrap();
        let module = compile_program(&mut Heap::new(Budget::unlimited()), &program).unwrap();
        format!("{:?}", module.codes[1].ops)
    };
    // In strict code, and with a `let` in the way, the function stays in its block.
    let f = |head: &str| ops(&format!("function f() {{ {head} {{ function g() {{}} g(); }} }}"));
    assert!(f("").len() > f("'use strict';").len());
    assert_eq!(
        f("let g;").matches("InitLocal").count(),
        f("'use strict'; let g;").matches("InitLocal").count()
    );
}

#[test]
fn a_label_on_a_function_changes_nothing() {
    // QuickJS sets the variable at the label, not at the start of the function or script.
    assert_eq!(ok("var r = f(); l: function f() { return 1; } r"), "1");
    // At the top of a function they are like `var`: they can repeat a name, and the last one wins.
    // QuickJS has a SyntaxError.
    assert_eq!(
        call("return f(); function f() { return 1; } l: function f() { return 2; }"),
        "2"
    );
    assert_eq!(
        call("return f(); l: function f() { return 1; } function f() { return 2; }"),
        "2"
    );
    assert_eq!(call("var v; l: function v() {} return typeof v;"), "function");
    assert_eq!(
        ok("(function (p) { l: function p() {} return typeof p; })(1)"),
        "function"
    );
    // In a block too.
    assert_eq!(
        call("{ function f() { return 1; } l: function f() { return 2; } } return f();"),
        "2"
    );
    // An arrow function whose parameter is named `async`: QuickJS has a SyntaxError.
    assert_eq!(ok("l: async => 1; 2"), "2");
}

#[test]
fn a_function_named_arguments_sets_the_variable_of_an_arrow_function() {
    for (body, want) in [
        (
            "var arguments = 3; { function arguments() {} } return typeof arguments;",
            "function",
        ),
        (
            "{ function arguments() {} } var arguments; return typeof arguments;",
            "function",
        ),
        (
            "var arguments = 3; if (1) function arguments() {} return typeof arguments;",
            "function",
        ),
        (
            "var arguments = 3; if (0) function arguments() {} return typeof arguments;",
            "number",
        ),
        (
            "var arguments = 3; switch (1) { case 1: function arguments() {} } return typeof arguments;",
            "function",
        ),
        (
            "for (var arguments of [1]); { function arguments() {} } return typeof arguments;",
            "function",
        ),
        (
            "function arguments() { return 1; } { function arguments() { return 2; } } return arguments();",
            "2",
        ),
        (
            "var arguments; { arguments = 5; function arguments() {} } return typeof arguments;",
            "number",
        ),
        (
            "var arguments = 3; { function arguments() {} } return eval('typeof arguments');",
            "function",
        ),
        (
            "let arguments = 3; { function arguments() {} } return typeof arguments;",
            "number",
        ),
    ] {
        assert_eq!(ok(&format!("(() => {{ {body} }})()")), want, "{body}");
        assert_eq!(ok(&format!("((a = 1) => {{ {body} }})()")), want, "{body}");
        assert_eq!(
            ok(&format!(
                "(function () {{ return ((a = arguments.length) => {{ {body} }})(); }})(1)"
            )),
            want,
            "{body}"
        );
    }
}

#[test]
fn a_parameter_named_arguments_of_an_arrow_function_keeps_its_value() {
    for params in [
        "arguments",
        "[arguments]",
        "{ 0: arguments }",
        "...[[arguments]]",
        "arguments = 1",
    ] {
        for read in ["arguments", "eval('arguments')", "(() => eval('arguments'))()"] {
            let src = format!("(({params}) => {{ {{ function arguments() {{}} }} return '' + {read}; }})('3')");
            assert_eq!(ok(&src), "3", "{src}");
        }
    }
}

#[test]
fn a_function_named_arguments_and_the_parameters() {
    let body = "function arguments() { return 1; } { function arguments() { return 2; } } return arguments();";
    // Without an expression in the parameters there is no arguments object.
    for params in ["", "a", "...a", "[a]", "{ length }", "...[a]"] {
        assert_eq!(
            ok(&format!("(function ({params}) {{ {body} }})('ab')")),
            "2",
            "{params}"
        );
    }
    for params in ["a = 1", "[a = 1]", "{ ['length']: a }", "[[a = 1] = []]"] {
        assert_eq!(
            ok(&format!("(function ({params}) {{ {body} }})('ab')")),
            "1",
            "{params}"
        );
    }
}
