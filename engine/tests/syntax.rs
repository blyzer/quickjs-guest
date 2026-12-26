//! Parser tests: programs that must parse, programs that must be rejected, and
//! constructs that are reported as unsupported rather than mis-parsed.

use fabric_engine::syntax::{parse_script, ErrKind};

fn kind(src: &str) -> Option<ErrKind> {
    parse_script(src, false).err().map(|e| e.kind)
}

fn must_parse(srcs: &[&str]) {
    for s in srcs {
        if let Err(e) = parse_script(s, false) {
            panic!("should parse: {s:?}: {:?} {} at {}", e.kind, e.msg, e.pos);
        }
    }
}

fn must_reject(srcs: &[&str]) {
    let mut bad = Vec::new();
    for s in srcs {
        match parse_script(s, false) {
            Ok(_) => bad.push(format!("should be a syntax error: {s:?}")),
            Err(e) if e.kind != ErrKind::Syntax => bad.push(format!(
                "{s:?}: {:?} (not a syntax error): {} at {}",
                e.kind, e.msg, e.pos
            )),
            Err(_) => {}
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn statements() {
    must_parse(&[
        "",
        ";;;",
        "var a = 1, b, c = a + b;",
        "let x = 1; const y = 2;",
        "if (a) b; else c;",
        "if (a) { } else if (b) { } else { }",
        "for (var i = 0; i < 3; i++) { }",
        "for (;;) break;",
        "for (var k in o) { continue; }",
        "for (k in o) ;",
        "for (o.p in q) ;",
        "for (var i = 0, j = 1; i < j; ) { }",
        "while (a) { break; }",
        "do x(); while (y)",
        "do { } while (a); b",
        "switch (x) { case 1: a; break; case 2: default: b; }",
        "switch (x) { }",
        "try { } catch (e) { }",
        "try { } finally { }",
        "try { } catch (e) { } finally { }",
        "try { } catch { }",
        "throw new Error('x');",
        "function f(a, b) { return a + b; }",
        "function f() { return\n1 }",
        "a: for (;;) { b: while (1) { continue a; break b; } }",
        "a: b: for (;;) { continue a; }",
        "a: { break a; }",
        "with (o) x;",
        "debugger;",
        "{ { } }",
        "function f() { function g() {} }",
        "if (a) function f() {}",
        "x = function () {}",
        "x = function named() {}",
        "var f = function () { return this; };",
        "'use strict'; var a = 1;",
        "function f() { 'use strict'; return 1; }",
        "var let = 1; let\nx = 2;",
        "var yield = 1; var static = 2; var await = 3; var async = 4; var of = 5; var get = 6;",
        "yield: 1;",
    ]);
}

#[test]
fn expressions() {
    must_parse(&[
        "1 + 2 * 3 - 4 / 5 % 6",
        "a ? b : c ? d : e",
        "a = b = c",
        "a += 1; a -= 1; a *= 1; a /= 1; a %= 1; a <<= 1; a >>= 1; a >>>= 1; a &= 1; a |= 1; a ^= 1; a **= 2",
        "a ||= 1; a &&= 2; a ??= 3",
        "a ?? b",
        "(a ?? b) || c",
        "a || (b ?? c)",
        "2 ** 3 ** 2",
        "(-2) ** 2",
        "a, b, c",
        "typeof a; void 0; delete a.b; !a; ~a; -a; +a;",
        "++a; --a; a++; a--",
        "a.b.c; a[b][c]; a.b[c].d",
        "f(); f(1, 2); f(a)(b)(c); new F; new F(); new F(1).x; new a.b.C(); new (f())(); new new F()()",
        "a in b; a instanceof B; !(a in b)",
        "[]; [1, 2, 3]; [, ,]; [1, , 2]; [1, 2, ]",
        "({}); ({a: 1}); ({'a': 1, 2: 3, c: 4}); ({get a() { return 1; }, set a(v) {}})",
        "({get: 1, set: 2, async: 3, new: 4, class: 5})",
        "x = {a: 1,}",
        "a.if; a.class; a.function",
        "/re/g.test(s)",
        "a / b / c",
        "a\n/b/g",
        "x = /[/]/",
        "x = /\\//; y = /=/",
        "a = 1 / 2 / 3",
        "0x10 + 0b11 + 0o7 + 1e3 + .5 + 5. + 0.5e-3",
        "'a\\n\\x41\\u0042\\u{43}\\\n'",
        "'\\0'",
        "a\n++b",
        "a = b\n(c)",
        "1_000 + 0x1_0",
        "var \\u0061bc = 1",
        "x = 123n",
        "function f() { return typeof this; }",
        "i\n++\nj",
        "<!-- a comment\n1",
        "1\n--> a comment",
    ]);
}

#[test]
fn strict_mode() {
    must_parse(&[
        "'use strict'; var a = 1; a = 2;",
        "'use strict'; function f(a, b) { return a; }",
        "function f(a, a) { }",
        "var public = 1; public;",
        "var eval = 1; eval = 2; arguments = 3;",
        "010; '\\01'",
        "with (a) b",
        "delete x",
        "function f() { 'use strict'; }",
    ]);
    must_reject(&[
        "'use strict'; var public = 1;",
        "'use strict'; var yield;",
        "'use strict'; eval = 1;",
        "'use strict'; arguments++;",
        "'use strict'; var eval;",
        "'use strict'; 010;",
        "'use strict'; '\\01';",
        "'use strict'; with (a) b;",
        "'use strict'; delete x;",
        "'use strict'; function f(a, a) { }",
        "'use strict'; function eval() { }",
        "function f(a, a) { 'use strict'; }",
        "function eval() { 'use strict'; }",
        "function f(eval) { 'use strict'; }",
        "'\\01'; 'use strict';",
        "function f() { 'use strict'; var static; }",
        "'use strict'; let\nlet = 1;",
        "'use strict'; implements: 1",
    ]);
}

#[test]
fn syntax_errors() {
    must_reject(&[
        "var",
        "var 1",
        "var a b",
        "var if",
        "if",
        "if (a",
        "1 +",
        "a +* b",
        "(",
        ")",
        "}",
        "{",
        "a = ;",
        "1 = 2",
        "'use strict'; a() = 1",
        "a + b = 1",
        "++1",
        "1++",
        "a++ ++",
        "for (var i = 0; i < 1)",
        "for (a, b in c) ;",
        "for (var a, b in c) ;",
        "for (let a = 1 in b) ;",
        "return",
        "return 1",
        "break",
        "continue",
        "a: continue a;",
        "a: while (1) { b: break c; }",
        "a: a: ;",
        "throw\nx",
        "try { }",
        "try { } catch (1) { }",
        "switch (a) { default: default: }",
        "switch (a) { x }",
        "const a",
        "const a;",
        "let let = 1",
        "function () { }",
        "function f( 1 ) { }",
        "function f(1) { }",
        "({ get a(x) { } })",
        "({ set a() { } })",
        "({ a b })",
        "({ a: })",
        "x = 'unterminated",
        "x = 'a\nb'",
        "/* unterminated",
        "x = /unterminated",
        "x = /a\n/",
        "08.5e",
        "1e",
        "0x",
        "0b2",
        "1__0",
        "1_",
        "0_1",
        "3in []",
        "3x",
        "'\\u{110000}'",
        "'\\xZ'",
        "var \\u0069f = 1",
        "a ?? b || c",
        "a || b ?? c",
        "a && b ?? c",
        "-2 ** 2",
        "typeof a ** 2",
        "new.target",
        "if (a) let\n[0] = 1",
        "while (1) function f() {}",
        "for (var i = 0 in {}) ;\nfor (let x = 1 in {}) ;",
        "@",
    ]);
}

#[test]
fn generators_parse() {
    must_parse(&[
        "function* g() {}",
        "x = function* () { yield 1; }",
        "function* g() { yield; yield 1; yield* y; var a = yield; a = yield b; }",
        "function* g() { yield\n1 }",
        "({*g() { yield 1; }})",
        "({*[k]() {}, *1() {}, *'s'() {}})",
        "class A { *g() {} static *s() {} *[k]() {} }",
        "var yield = 1; yield + 1;",
        "function f() { var yield; }",
        "function* g() { function f() { var yield = 1; } }",
        "function* g() { var f = function () { yield: 1; }; }",
    ]);
    must_reject(&[
        "function* g(a = yield) {}",
        "function* g() { var yield; }",
        "function* g() { function yield() {} }",
        "function* yield() { }; (function* yield() {})",
        "function* g() { yield\n* 1 }",
        "function* g() { yield* }",
        "({ get *x() {} })",
        "({ *x })",
        "class A { *constructor() {} }",
        "class A { get *x() {} }",
        "function* g() { (yield) => 1 }",
        "function* g() { yield => 1 }",
        "function* g() { ({ yield }) }",
    ]);
}

#[test]
fn the_head_of_a_for_of_may_not_start_with_let_or_be_async() {
    must_reject(&[
        "for (let of y) ;",
        "for (let.x of y) ;",
        "for (async of y) ;",
        "async function f() { for await (let of y) ; }",
        "async function f() { for await (let.x of y) ; }",
    ]);
    must_parse(&[
        // An escaped `async` is an identifier, and `for await` has no `async of` rule.
        "var async; for (\\u0061sync of [7]) ;",
        "async function f() { for await (async of y) ; }",
        "for (async.x of []) ;",
        "for (async in {}) ;",
        "for (let in {}) ;",
        "for (let x of y) ;",
        "for (let [a] of y) ;",
    ]);
}

#[test]
fn later_milestones_are_unsupported_not_misparsed() {
    must_parse(&[
        "async function* f() {}",
        "async function f() { for await (x of y) ; }",
        "async function f() { for await (var x of y) ; for await (const [a, b] of y) ; }",
        "({async *m() {}})",
        "(async function* () { yield* x; await 1; })",
        "tag`template`",
        "a?.b",
        "a?.[b]?.(c).d",
        "tag`a${b}`.c`d`",
        "tag`\\unicode and \\u{55}`",
    ]);
    must_reject(&[
        "a?.b = 1",
        "new a?.b()",
        "a?.`x`",
        "a?.b`x`",
        "`\\unicode`",
        "for await (x of y) ;",
        "function f() { for await (x of y) ; }",
        "async function f() { for await (x in y) ; }",
        "async function f() { for await (;;) ; }",
        "async function f() { for await (x of y, z) ; }",
        "async function* f(await) {}",
        "async function f(await) {}",
        "async (await) => 1",
        "async await => 1",
    ]);
    // Module syntax is an error in a script; `import()` is not.
    must_reject(&["import x from 'y'", "export var a = 1", "import.meta"]);
    // A private name outside a class is an error, whatever follows it.
    must_reject(&["a.#p", "#p in a", "class A { m() { return this.#p; } }"]);
}

#[test]
fn iteration_and_object_syntax() {
    must_parse(&[
        "import('x')",
        "import('x', { with: {} }).then(f)",
        "for (var x of y) ;",
        "for (x of y) ;",
        "for (let x of y) { }",
        "for (const x of y) { }",
        "for (o.p of y) ;",
        "for (o[0] of y) ;",
        "for (x of a = b) ;",
        "for (var of of y) ;",
        "a: for (x of y) { continue a; }",
        "f(...a)",
        "f(a, ...b, c)",
        "new F(...a)",
        "[...a]",
        "[...a, ...b, 1]",
        "[, ...a]",
        "({a() {}})",
        "({a})",
        "({a, b})",
        "({[k]: 1})",
        "({[k]() {}})",
        "({get [k]() { return 1; }})",
        "({set [k](v) {}})",
        "({'a b'() {}, 1() {}})",
    ]);
    must_reject(&[
        "for (var x = 1 of y) ;",
        "for (let x, z of y) ;",
        "for (x of y, z) ;",
        "for (1 of y) ;",
        "'use strict'; for (f() of y) ;",
        "({a(x, x) {}})",
        "({if})",
        "({a(x, ...y,) {}})",
        "f(...)",
        "[...]",
        "(...a)",
        "({[k]})",
        "'use strict'; ({eval(a, a) {}})",
        "'use strict'; ({yield})",
    ]);
}

#[test]
fn nesting_is_a_limit_not_a_crash() {
    // Debug builds use far more stack per call than release; the limit is a
    // constant, so run the check with room (the wasm32 build is measured by
    // tools/stackdepth.mjs against a 1 MiB stack).
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(nesting_checks)
        .unwrap()
        .join()
        .unwrap();
}

fn nesting_checks() {
    let deep = format!("{}1{}", "(".repeat(5000), ")".repeat(5000));
    assert_eq!(kind(&deep), Some(ErrKind::TooDeep));
    let blocks = format!("{}{}", "{".repeat(5000), "}".repeat(5000));
    assert_eq!(kind(&blocks), Some(ErrKind::TooDeep));
    must_parse(&[
        &format!("{}1{}", "(".repeat(100), ")".repeat(100)),
        // A chain that goes on to the right is not nesting.
        &vec!["1"; 20000].join(" + "),
        &format!("a{}", ".b".repeat(20000)),
    ]);
}

#[test]
fn function_text_positions_are_recorded() {
    let src = "var f = function  g(a) { return a; };";
    let p = parse_script(src, false).unwrap();
    let fabric_engine::syntax::ast::Stmt::Var(_, decls) = &p.body[0] else {
        panic!()
    };
    let Some(fabric_engine::syntax::ast::Expr::Function(f)) = &decls[0].init else {
        panic!()
    };
    let text: String = src
        .chars()
        .skip(f.start as usize)
        .take((f.end - f.start) as usize)
        .collect();
    assert_eq!(text, "function  g(a) { return a; }");
}

#[test]
fn update_expressions_may_be_the_base_of_exponentiation() {
    must_parse(&["++a ** 2", "--a ** 2", "a++ ** 2", "(-a) ** 2", "2 ** -a"]);
    assert_eq!(kind("-a ** 2"), Some(ErrKind::Syntax));
    assert_eq!(kind("typeof a ** 2"), Some(ErrKind::Syntax));
}

#[test]
fn arrow_parameter_covers_are_unsupported_not_errors() {
    // Plain parameter lists, with a trailing comma, are arrows now; the rest of the cover
    // grammar (rest, defaults, patterns) waits for its own stage.
    must_parse(&[
        "(a,) => 1",
        "(a, b,) => 1",
        "x => 1",
        "(x) => 1",
        "() => 1",
        "(a, b) => a",
    ]);
    // Defaults, a rest parameter and patterns are built too.
    must_parse(&[
        "(a, ...b) => 1",
        "(...a) => 1",
        "(a = 1) => a",
        "(a, b = a) => b",
        "function f(a = 1, ...r) {}",
        "([a]) => 1",
        "({a}) => 1",
        "(a, [b]) => 1",
        "function f({a}) {}",
        "function f(a, [b]) {}",
        "({a}, [b] = [], ...[c]) => 1",
    ]);
    must_reject(&[
        "function f([a], a) {}",
        "function f({a}, {a}) {}",
        "function f(...[a], b) {}",
        "(a, [a]) => 1",
        "function f(a, [b, b]) {}",
        "function f(...a, b) {}",
        "function f(...a = []) {}",
        "function f(...a,) {}",
        "function f(a, ...a) {}",
        "function f(a, a, b = 1) {}",
        "function f(a = 1) { 'use strict'; }",
        "function f(...a) { 'use strict'; }",
        "(a, ...a) => 1",
        "({ set s(...v) {} })",
        "({ get g(a = 1) {} })",
    ]);
    assert_eq!(kind("(a,)"), Some(ErrKind::Syntax));
    must_reject(&[
        "()",
        "(,) => 1",
        "(a b) => 1",
        "(a, a) => 1",
        "a\n=> 1",
        "1 => 1",
        "a.b => 1",
        "x => {} + 1",
    ]);
    must_parse(&[
        "`a`",
        "`${a}`",
        "`a${b}c${d}e`",
        "`${`${a}`}`",
        "`${{a: 1}.a}`",
        "`a\\`b`",
        "`${'}'}`",
    ]);
    must_reject(&["`", "`${", "`${}`", "`${a`", "`\\1`", "`\\xZ`", "`\\u{110000}`"]);
}

#[test]
fn destructuring_syntax() {
    must_parse(&[
        "var {a} = o",
        "var [a] = o",
        "let [a, , b = 1, ...c] = o",
        "const {a: {b}, [k]: c = 2, ...d} = o",
        "[a, b] = c",
        "({a} = o)",
        "({a, b: [c, d]} = o)",
        "[a.b, c[0]] = x",
        "[...a.b] = x",
        "({a: b.c} = x)",
        "({...a} = x)",
        "({...a.b} = x)",
        "({...a})",
        "({a, ...b, c})",
        "for (var [a, b] of c) ;",
        "for (let {a} of c) ;",
        "for ([a, b] of c) ;",
        "for ({a} in c) ;",
        "for (const [a] = [1]; ; ) break;",
        "try {} catch ([a]) {}",
        "try {} catch ({a, b}) {}",
        "({a = 1} = {})",
        "[...a,]",
        "({...a,})",
        "f(...a,)",
        "[{a = 1}] = [{}]",
        "({a = 1}) => a",
        "x = [a = 1] = []",
        // Statements in a function inside a pattern whose own shorthand waits for the `=`.
        "({a = 1, b = () => { a++ }} = {})",
        "[{a = 1}, b = () => { a++ }] = [{}]",
        "for ({a = 1, b = function () { a++ }} of [{}]) ;",
        "for ({a = 1, b = function () { for (0; a < 3;) a++ }} of [{}]) ;",
        "({d = 1, x: O = class { m() { 1 } }} = {})",
        "({d = 1, x: O = (e = function () { 1 }) => 1} = {})",
        "({a = 1, b = () => { ({c = 2} = {}); for ({c = 2} of []) ; }} = {})",
    ]);
    must_reject(&[
        "var [a]",
        "let {a}",
        "const [a]",
        "for (var [a];;) ;",
        "let [a, a] = x",
        "const {a, a} = x",
        "[a, b] += c",
        "({a = 1})",
        "({a = 1}).b",
        "f({a = 1})",
        "for ({a = 1};;) ;",
        "for ({a = 1, b = function () { a++ }};;) ;",
        "({a = 1, b = function () { a++ }})",
        "({a = 1, b = () => { ({c = 1}); }} = {})",
        "({a = 1, b = () => { for ({c = 1};;) ; }} = {})",
        "({a = 1, b = () => { if ({c = 1}) ; }} = {})",
        "({a = 1, b = () => { return {c = 1} }} = {})",
        "({a = 1, b = () => [{c = 1}]} = {})",
        // Wherever a statement has one, not only an expression statement.
        "if ({a = 1}) ;",
        "while ({a = 1}) ;",
        "var x = {a = 1}",
        "let x = [{a = 1}]; x",
        "switch ({a = 1}) {}",
        "for (x of {a = 1}) ;",
        "function f(x = {a = 1}) {}",
        "class A { x = {a = 1} }",
        "[({a})] = x",
        "[(a, b)] = x",
        "[...a,] = x",
        "for ([...a,] of b) ;",
        "for ([...a,] in b) ;",
        "({...a,} = x)",
        "[...a, b] = x",
        "({...a, b} = x)",
        "({a: 1} = x)",
        "[1] = x",
        "[...a, b] = x",
        "var [...a, b] = x",
        "var [...a = 1] = x",
        "({...{a}} = x)",
        "var {...{a}} = x",
        "var {...a, b} = x",
        "try {} catch ([a, a]) {}",
        "for (let [a, a] of b) ;",
        "({a}) = 1",
        "([a]) = 1",
        "for ([a] = 1 of b) ;",
        "for (var [a] = 1 of b) ;",
        "for (var [a] = 1 in b) ;",
        "'use strict'; [eval] = x",
        "'use strict'; ({a: arguments} = x)",
        "'use strict'; var [eval] = x",
        "'use strict'; function f([eval]) {}",
    ]);
}

#[test]
fn class_syntax() {
    must_parse(&[
        "class A {}",
        "x = class {}",
        "x = class N extends B {}",
        "class A extends B { constructor() { super(); } }",
        "class A extends (B, C) { }",
        "class A extends f() { }",
        "class A { m() {} get g() {} set s(v) {} static m() {} static get g() {} static set s(v) {} }",
        "class A { 'm'() {} 1() {} [k]() {} static [k]() {} get [k]() {} }",
        "class A { get() {} set() {} static() {} static static() {} async() {} }",
        "class A { x; y = 1; static z; static w = 2; ['c'] = 3; 'q' = 4; 5 = 6; }",
        "class A { a = 1\n b = 2\n m() {} }",
        "class A { ; ; m() {} ; }",
        "class A { m() { return super.x + super[y]; } }",
        "class A extends B { constructor() { return super.x; } }",
        "class A extends B { x = super.y; static z = super.w; }",
        "class A { m() { return new.target; } }",
        "class A { x = new.target; }",
        "class A { constructor() { var f = () => new.target; } }",
        "class A extends B { constructor() { var f = () => super(); } }",
        "class A extends B { constructor() { (() => super.x)(); } }",
        "class A { m() { class B extends A { constructor() { super(); } } } }",
        "class A { static async() {} }",
        "class A { static }",
        "class A { static = 1 }",
        "var C = class { static m() {} }; C.m()",
    ]);
    must_reject(&[
        "class A { constructor() {} constructor() {} }",
        "class A { get constructor() {} }",
        "class A { set constructor(v) {} }",
        "class A { constructor = 1 }",
        "class A { 'constructor' = 1 }",
        "class A { static prototype() {} }",
        "class A { static prototype = 1 }",
        "class A { static 'prototype'() {} }",
        "class A { constructor() { super(); } }",
        "class A extends B { m() { super(); } }",
        "class A extends B { static constructor() { super(); } }",
        "class A { x = super(); }",
        "class A extends B { x = super(); }",
        "function f() { super.x; }",
        "function f() { super(); }",
        "x = { m() { super(); } }",
        "class { }",
        "class A { m() }",
        "class A { async a }",
        "class A { async a\n }",
        "class A { async null\n new() {} }",
        "class A { static async #a = 1 }",
        "class A { m() {} x y }",
        "class A { x = 1 y = 2 }",
        "class A extends { }",
        "class let {}",
        "class yield {}",
        "class A { m() { 010; } }",
        "class A { m() { with (a) b; } }",
        "class A { m(a, a) {} }",
        "class A { m() { var public; } }",
        "class A { set s() {} }",
        "class A { get g(x) {} }",
        "class A { x = arguments; }",
        "class A { constructor() { new.target = 1; } }",
        "new.target",
    ]);
    must_parse(&[
        "class A { #p = 1 }",
        "class A { async; a }",
        "class A { async\n a() {} }",
        "class A { static async #a() {} }",
        "class A { #m() {} }",
        "class A { static #s = 1 }",
        "class A { #p; m() { return this.#p; } }",
        "class A { #p; static has(o) { return #p in o; } }",
        "class A { static { } }",
        "class A { static { var x; let y; } }",
        // `super` in an object literal method was unsupported until it was built.
        "x = { m() { return super.x; } }",
        "x = { get g() { return super.x; }, set s(v) { super.x = v; }, *gen() { yield super.x; } }",
        "x = { m() { super.x = 1; super[k] += 2; super.y++; [super.z] = [1]; } }",
    ]);
    must_reject(&["x = { f: function () { return super.x; } }", "x = { m: () => super.x }"]);
}

#[test]
fn use_strict_over_a_non_simple_parameter_list_is_an_error_even_in_strict_code() {
    must_reject(&[
        "function f(a = 1) { 'use strict'; }",
        "function f(...r) { 'use strict'; }",
        "function f([a]) { 'use strict'; }",
        "function f({a}) { 'use strict'; }",
        "'use strict'; function f(a = 1) { 'use strict'; }",
        "(a = 1) => { 'use strict'; }",
        "'use strict'; (...r) => { 'use strict'; }",
        "class A { m(a, ...r) { 'use strict'; } }",
        "class A { m([a]) { 'use strict'; } }",
        "class A { static m({a}) { 'use strict'; } }",
        "x = { m(a = 1) { 'use strict'; } }",
    ]);
    must_parse(&[
        "function f(a, b) { 'use strict'; }",
        "'use strict'; function f(a, b) { 'use strict'; }",
        "function f(a = 1) { 'a string'; }",
        "class A { m(a = 1) { } }",
        "class A { m(a, b) { 'use strict'; } }",
        "(a) => { 'use strict'; }",
    ]);
}

#[test]
fn a_private_name_at_the_end_of_an_optional_chain_can_not_be_deleted() {
    must_reject(&[
        "class A { #x; m() { delete this?.#x } }",
        "class A { #x; m() { delete (this?.#x) } }",
        "class A { #x; m() { delete this.y?.a.#x } }",
        "class A { #x; m() { delete this.#x } }",
    ]);
    must_parse(&[
        "class A { #x; m() { delete this?.#x.y } }",
        "class A { #x; m() { delete this?.x } }",
    ]);
}

#[test]
fn sloppy_code_may_assign_to_a_call() {
    // Annex B: an error only when it runs (`tests/annexb_legacy.rs`).
    must_parse(&[
        "a() = 1",
        "(a()) = 1",
        "a() += 1",
        "a()++",
        "--a()",
        "for (f() of y) ;",
        "for (f() in y) ;",
    ]);
    must_reject(&[
        "a() &&= 1",
        "a() ??= 1",
        "[a()] = 1",
        "({a: b()} = 1)",
        "a?.() = 1",
        "new a() = 1",
        "a`` = 1",
        "class A { m() { a() = 1 } }",
    ]);
}
