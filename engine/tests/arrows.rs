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
        "x\n++/[)]/.lastIndex",
        "x = [++/[)]/.lastIndex, --/[(]/.lastIndex]",
        "for (async of => {}; x;) /[)]/.test(x)",
        "x = async () => await /[)]/.test(x)",
        "x = async a => x ? await\n{} / 2 : await /[(]/",
        "x = { async m() { await\n{} / 2; await /[)]/ }, *g() { yield /[)]/; yield\n{} /[)]/ } }",
        "class Q { async\n m() { await } static async *g() { await\n{} / 2; yield /[)]/ } m2() { var q\n{} /[)]/ } }",
        "async function* q() { x = await\nfunction () {} / 2; yield\nfunction f() {} /[)]/ }",
        "for (const async of /[)]/g.source) ;",
        "for (let async of /[)]/g.source) ;",
        "for (var let of /[)]/g.source) ;",
        "async () => { for await (async of /[)]/) ; for await (let of of /[)]/) ; }",
        "x = class { get\n*m() { yield /[)]/ } }",
        // `of` is the parameter of an asynchronous arrow function in the head of any statement.
        "if (async of => await /[)]/) ;",
        "while (async of => await /[)]/) break",
        "switch (async of => await /[)]/) {}",
        "for (var f = async of => await /[)]/; x;) ;",
        "for (; async of => await /[)]/;) break",
        "for (x of async of => await /[)]/) ;",
        "async () => { for await (x of async of => await /[)]/) ; }",
        // A generator method may be named `async`.
        "x = { *async() { yield /[)]/ } }",
        "x = { async *async() { await /[)]/; yield /[(]/ } }",
        "x = class { static *async() { yield /[)]/ } }",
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

#[test]
fn a_regular_expression_may_follow_a_name_without_a_value_in_parameters() {
    // Nothing divides a label, or a variable that is declared without a value: the statement ends with the line.
    for body in [
        "var y\n/[)]/.test(x)",
        "let y\n/\"/.test(x)",
        "let\ny\n/[)]/.test(x)",
        "var y = 1, z\n/[)]/.test(x)",
        "var y = 1\n, z\n/[)]/.test(x)",
        "var y = a => 1, z\n/[)]/.test(x)",
        "var y = x ? 1 : 2, z\n/[)]/.test(x)",
        "let {} = 1, y\n/[)]/.test(x)",
        "let\n{} = 1, y\n/[)]/.test(x)",
        "const [] = [], y = 1; let z\n/[)]/.test(x)",
        "if (x) var y, z\n/[)]/.test(x)",
        "switch (x) { case 1: let y\n/[)]/.test(x) }",
        "do ; while (x) let y\n/[)]/.test(x)",
        "do ; while (x)\nlet y\n/[)]/.test(x)",
        "var async\n/[)]/.test(x)",
        "var of, let\n/[)]/.test(x)",
        "function* q() { var y = yield\n, z\n/[)]/.test(x) }",
        "l: for (;;) { break l\n/[)]/.test(x) }",
        "l: for (;;) { continue l\n/[)]/.test(x) }",
        "async: for (;;) { break async\n/[)]/.test(x) }",
    ] {
        let o = run(&format!("var x = 0; ((d = () => {{ {body} }}) => typeof d)()"));
        assert!(
            matches!(&o, Outcome::Ok { value } if value == "\"function\""),
            "{body}: {o:?}"
        );
    }
}

#[test]
fn a_division_may_follow_any_operand_in_parameters() {
    // Each was taken for a regular expression that never ends, or for a statement.
    for body in [
        // `of` is a name but in the head of a `for`.
        "if (1) { a\n of / (1) }",
        "function f() { var of = 4; x = of\nof / (2) }",
        "switch (a) { case 1: a\nof / (1) }",
        "for (let of = 4; of / (2) > 2; of--) ;",
        "x = a++ / (1)",
        // `await` and `yield` are names outside the functions they belong to.
        "a = await / (1)",
        "a = yield / (1)",
        "async function f() { return () => { await / (1); yield / (1) } }",
        "async function f() { [async b => await b, x => await / (1)] }",
        "x = a ? async b => await b : await / (1)",
        "x = { async: 1, m() { await / (1) } }",
        "x = { async() { await / (1) } }",
        "x = { a: async * 2, m() { yield / (1) } }",
        // In parameters and in the value of a field they are not those of the function around.
        "x = async () => { x = { m(a = await / (1)) {} } }",
        "x = function* () { x = { m(a = yield / (1)) {} } }",
        "x = async () => { x = class { m(a = await / (1)) {} } }",
        "x = async () => { x = class { a = await / (1) } }",
        "x = async () => { x = class { a = async b => 1; c = await / (1) } }",
        "x = async () => { x = { async m(a = b => await / (1)) {} } }",
        "x = function* () { x = { *m(a = b => yield / (1)) {} } }",
        // After an update, on a new line too.
        "x = a++\n/ (1)",
        "x = b => a--\n/ (1)",
        // A variable that has a value, and a name after a comma that declares nothing.
        "var y = a\n/ (1)",
        "a = 1, x\n/ (1)",
        "var y = 1; a, x\n/ (1)",
        "var y = 1\na, x\n/ (1)",
        "var y\na, x\n/ (1)",
        "var y\n+a, x\n/ (1)",
        "var y = (1, x\n/ (1))",
        "var y = a++\n(a), x\n/ (1)",
        "function* q() { var y = yield\n(a), x\n/ (1) }",
        "for (var y in a, x / (1)) ;",
        "for (let y in a, x\n/ (1)) ;",
        "for (let y = 1; a, x\n/ (1) > 9;) ;",
        // `let` is a name where no declaration can stand, and nothing goes on from a `break` without a label.
        "var let; a = let\nx / (1)",
        "var let; if (0) let\nx\n/ (1)",
        "var let; if (1) ; else let\nx\n/ (1)",
        "var let; l: let\nx\n/ (1)",
        "var let; let = 1, x\n/ (1)",
        "var let; let / (1)",
        "for (;;) { break\nx\n/ (1) }",
    ] {
        for (text, what) in [
            (
                format!("var a = 1, x, await = 1, yield = 1; ((d = () => {{ {body} }}) => 1)()"),
                body,
            ),
            (
                format!("var a = 1, x, await = 1, yield = 1; ((d = () => {{ {body}\n{{}} /[)]/ }}) => 1)()"),
                "with a regular expression after it",
            ),
        ] {
            let o = run(&text);
            assert!(
                matches!(&o, Outcome::Ok { value } if value == "1"),
                "{body} ({what}): {o:?}"
            );
        }
    }
    // An `await` goes on where the line ends, in every kind of asynchronous function.
    for head in ["async () =>", "async function ()", "async function* ()", "async x =>"] {
        for operand in [
            "{} / (2)",
            "function () {} / (2)",
            "class {} / (2)",
            "/[)]/ / (2)",
            "x / (2)",
        ] {
            let o = run(&format!("((d = {head} {{ y = await\n{operand} }}) => 1)()"));
            assert!(
                matches!(&o, Outcome::Ok { value } if value == "1"),
                "{head} {operand}: {o:?}"
            );
        }
    }
    // Where the look-ahead starts inside such a function, too.
    let o = run("async function f() { return ((d = x ? 1 : async () => 1) => 1)(await\n{} / (2)) } f(); 1");
    assert!(matches!(&o, Outcome::Ok { value } if value == "1"), "{o:?}");
}

#[test]
fn an_arrow_function_without_braces_ends_where_the_grammar_says() {
    // `W` is an operator before `/[)]/` and a name before `/ (1)`. What is around it says which, once the
    // arrow functions before it are over: those there are of the other kind.
    for body in [
        "for (x = ARROW b; W;) ;",
        "for (x = ARROW b; x; W) ;",
        "for (; x = ARROW b, W;) ;",
        "x = [ARROW b, W]",
        "x = `${ARROW b}${W}`",
        "x = { a: ARROW b, c: W }",
        "x = { ...ARROW b, [W]: 1 }",
        "x = a ? ARROW b : W",
        "x = a ? ARROW b ? ARROW c : d : W",
        "x = a ? b ? ARROW c : W : d",
        "x = a ? ARROW b ? c : ARROW d ? e : f : W",
        "x = ARROW b\nW",
        "x = ARROW b\n!W",
        "if (x) x = ARROW b\nelse W",
        "do x = ARROW b\nwhile (W)",
        "switch (x) { case ARROW b: W }",
        "x = ARROW {}\n[W]",
        "x = ARROW ARROW {}\n[W]",
        "x = ARROW ARROW {}\n/[)]/ / W",
        "x = class { a = ARROW b; [W] = 1 }",
        "x = class { a = ARROW b\nc\n[W] = 1 }",
        "x = class { a = ARROW {}\n[W] = 1 }",
        "x = class extends f(ARROW b, W) {}",
        // Nothing calls or indexes what `++` and `--` give.
        "x = ARROW b++\n[W]",
        "x = ARROW b--\n(W)",
        "x = ARROW ARROW b++\n`${W}`",
        "x = class { a = b++\n[W] = 1 }",
        "x = class { a = b--\n[W]() {} }",
        "x = class { a = ARROW b++\n[W] = 1 }",
    ] {
        for (outer, inner, word) in [
            ("async () =>", "a =>", "await /[)]/"),
            ("() =>", "async a =>", "await / (1)"),
            ("function* ()", "a =>", "typeof (yield /[)]/)"),
        ] {
            let body = body.replace("ARROW", inner).replace('W', word);
            let o = run(&format!("((d = {outer} {{ {body} }}) => 1)()"));
            assert!(
                matches!(&o, Outcome::Ok { value } if value == "1"),
                "{outer} {body}: {o:?}"
            );
        }
    }
    // And it does not end sooner. The word is the arrow function's.
    for body in [
        "x = ARROW ? b : W",
        "x = ARROW b ? ARROW c : W",
        "x = ARROW b\n? c : W",
        "x = ARROW class A\n{ [W]() {} }",
        "x = ARROW class extends class { a = b => 1 } { [W] = 1 }",
        "x = class { a = ARROW b\n* W }",
        "x = ARROW (b => 1, W)",
        "x = b => ARROW W",
        "x = ARROW b++\n/ W",
        "x = ARROW b\n(W)",
        "x = ARROW b\n[W]",
        "x = ARROW ++b\n[W]",
    ] {
        for (outer, inner, word) in [
            ("() =>", "async a =>", "await /[)]/"),
            ("async () =>", "a =>", "await / (1)"),
            ("function* ()", "a =>", "yield / (1)"),
        ] {
            // Class code is strict, and `yield` is no name there.
            if body.contains("class") && word.starts_with("yield") {
                continue;
            }
            let body = body.replace("ARROW ?", &format!("{inner} a ?"));
            let body = body.replace("ARROW", inner).replace('W', word);
            let o = run(&format!("((d = {outer} {{ {body} }}) => 1)()"));
            assert!(
                matches!(&o, Outcome::Ok { value } if value == "1"),
                "{outer} {body}: {o:?}"
            );
        }
    }
}

#[test]
fn words_that_are_sometimes_names_are_names() {
    for (src, value) in [
        ("function* g() { yield `a${1}b` } g().next().value", "\"a1b\""),
        ("var of = 3; function* g() { yield of } g().next().value", "3"),
        (
            "class A { #x; *g() { yield #x in this } } new A().g().next().value",
            "true",
        ),
        ("var n = 0; for (let of = 4; of / 2 > 1; of--) n++; n", "2"),
        ("var n = 0; for (let of of [1, 2]) n += of; n", "3"),
        ("var let = 1; let\nclass A {} typeof A", "\"function\""),
        ("((d = () => { if (async of => await /[)]/) return 1 }) => d())()", "1"),
        (
            "((d = () => { var x = { *async() { yield /[)]/ } }; return x.async().next().value.source }) => d())()",
            "\"[)]\"",
        ),
        (
            "((d = () => { var x\n/[)]/.test(')') && (x = 1); return x }) => d())()",
            "1",
        ),
        (
            "((d = async () => { class A { a = () => {}\nin\n[await /[)]/] = 1 } }) => 1)()",
            "1",
        ),
        (
            "((d = async () => { class A { a = () => {}\nin() {}\n[await /[)]/]() {} } }) => 1)()",
            "1",
        ),
        (
            "((d = () => { class A { a = () => {}\nin() { x: {} /[)]/; return 1 } } return new A().in() }) => d())()",
            "1",
        ),
        (
            "((d = () => { class A { a = async () => {}\ninstanceof() { l: {} /[)]/ } } return 1 }) => d())()",
            "1",
        ),
        ("((d = () => { for (var x\nin { p: 1 }) return x }) => d())()", "\"p\""),
        (
            "((d = () => { var i = 0; l: for (; i++ < 2;) { continue l\n/[)]/ } return i }) => d())()",
            "3",
        ),
    ] {
        let o = run(src);
        assert!(matches!(&o, Outcome::Ok { value: v } if v == value), "{src}: {o:?}");
    }
    for src in [
        "for (let of [1]) ;",
        "\"use strict\"; let\nclass A {}",
        "function* g() { yield ...a }",
    ] {
        let o = run(src);
        assert!(!matches!(&o, Outcome::Ok { .. }), "{src}: {o:?}");
    }
}
