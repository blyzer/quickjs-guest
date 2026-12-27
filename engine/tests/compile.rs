//! The bytecode compiler: it accepts what it should, rejects redeclarations, and
//! reports what is not built yet instead of miscompiling it.

use fabric_engine::budget::Budget;
use fabric_engine::heap::Heap;
use fabric_engine::syntax::parse_script;
use fabric_engine::vm::code::Op;
use fabric_engine::vm::compile::{compile_program, CompileError};

fn compile(src: &str) -> Result<fabric_engine::vm::code::Module, CompileError> {
    let prog = parse_script(src, false).expect("parses");
    let mut heap = Heap::new(Budget::unlimited());
    compile_program(&mut heap, &prog)
}

fn ok(src: &str) {
    if let Err(e) = compile(src) {
        panic!("should compile: {src:?}: {e:?}");
    }
}

#[test]
fn programs_compile() {
    ok("var a = 1; var b = a + 2; b");
    ok("function f(a, b) { return a + b; } f(1, 2)");
    ok("function outer() { var x = 1; function inner() { return x; } return inner; } outer()()");
    ok("for (var i = 0; i < 3; i++) { if (i == 1) continue; }");
    ok("for (let i = 0; i < 3; i++) { var f = function () { return i; }; }");
    ok("var o = { a: 1, get b() { return 2; }, set b(v) {} }; for (var k in o) { o[k]; }");
    ok("try { throw 1; } catch (e) { e; } finally { 2; }");
    ok("a: for (;;) { try { break a; } finally { 1; } }");
    ok("switch (1) { case 1: let x = 1; break; default: x; }");
    ok("var f = function g() { return g; };");
    ok("var x = 1; x += 2; x ||= 3; x ??= 4; x++; --x; typeof x; delete x; void x;");
    ok("var o = {}; o.a += 1; o['b'] ||= 2; o.c++; ++o.d; o[1]--; delete o.a; delete o[1];");
}

#[test]
fn redeclarations_are_syntax_errors() {
    for src in [
        "let a; let a;",
        "let a; var a;",
        "var a; let a;",
        "function f() { let a; var a; }",
        "function f(a) { let a; }",
        "function f({ a }) { let a; }",
        "{ let a; var a; }",
        "{ let a; let a; }",
        "switch (1) { case 1: let a; case 2: var a; }",
        "try {} catch (e) { let e; }",
        "try {} catch ([a, b]) { let b; }",
        "for (let i;;) { let i; var i; }",
        "const a = 1; function a() {}",
    ] {
        match compile(src) {
            Err(CompileError::Syntax(_)) => {}
            other => panic!("{src:?} should be a SyntaxError, got {other:?}"),
        }
    }
    ok("var a; var a;");
    ok("function f(a) { var a; }");
    ok("function f() {} function f() {}");
    ok("{ function f() {} } { let f; }");
}

#[test]
fn a_function_named_arguments_in_a_block_of_an_arrow_function_is_a_variable_of_it() {
    let m = compile("() => { { function arguments() {} } return arguments; }").unwrap();
    assert!(m.codes[1].args_slot.is_none(), "the arrow function keeps no arguments");
    // Without that function the name means the arguments of the function around.
    let m = compile("function f() { return () => { { let arguments; } return arguments; }; }").unwrap();
    assert!(m.codes[1].args_slot.is_some());
}

#[test]
fn a_function_that_names_arguments_compiles_and_gets_the_array_of_arguments() {
    let m = compile("function f(a) { return arguments; }").unwrap();
    let f = &m.codes[1];
    assert!(f.args_slot.is_some(), "the frame must keep every argument");
    assert!(
        f.ops.iter().any(|o| matches!(o, Op::MakeArguments(true))),
        "{:?}",
        f.ops
    );
    // A strict function, or one with a default, gets the unmapped object.
    let m = compile("function f(a) { 'use strict'; return arguments; }").unwrap();
    assert!(m.codes[1].ops.iter().any(|o| matches!(o, Op::MakeArguments(false))));
    let m = compile("function f(a = 1) { return arguments; }").unwrap();
    assert!(m.codes[1].ops.iter().any(|o| matches!(o, Op::MakeArguments(false))));
    // A function that does not name it pays nothing.
    let m = compile("function f(a) { return a; }").unwrap();
    assert!(m.codes[1].args_slot.is_none());
    // An arrow shares the one of the function around it.
    let m = compile("function f() { return () => arguments; }").unwrap();
    assert!(m.codes[1].args_slot.is_some() && m.codes[2].args_slot.is_none());
}

#[test]
fn captured_variables_live_in_heap_scopes() {
    let m = compile("function f() { var a = 1; var b = 2; return function () { return a; }; }").unwrap();
    let f = &m.codes[1];
    // `a` is captured and `b` is not.
    assert!(
        f.ops.iter().any(|o| matches!(o, Op::PushEnv(1))),
        "one captured variable: {:?}",
        f.ops
    );
    assert!(
        f.ops.iter().any(|o| matches!(o, Op::InitLocal(_))),
        "b stays in a frame slot"
    );
    let inner = &m.codes[2];
    assert!(
        inner.ops.iter().any(|o| matches!(o, Op::GetEnv(0, 0))),
        "the inner function reads it by scope: {:?}",
        inner.ops
    );
}

#[test]
fn deep_nesting_is_a_limit_not_a_crash() {
    // Debug builds use far more stack per call than release builds.
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(deep_nesting)
        .unwrap()
        .join()
        .unwrap();
}

fn deep_nesting() {
    let src = format!("{}1{}", "(".repeat(300), ")".repeat(300));
    ok(&src);
    let deep = format!("var f = {}1{};", "function () { return ".repeat(1200), "}".repeat(1200));
    let refused = match parse_script(&deep, false) {
        // The parser may already refuse; if not, the compiler must.
        Err(_) => true,
        Ok(p) => {
            let mut heap = Heap::new(Budget::unlimited());
            compile_program(&mut heap, &p).is_err()
        }
    };
    assert!(refused, "1200 nested functions must be refused, not compiled");
}

#[test]
fn a_regexp_literal_is_compiled_once_with_the_script_and_the_op_points_at_it() {
    // The program is built here, not each time the literal is evaluated: a literal in a loop is one
    // program and one op, however many times it runs.
    let m = compile("for (var i = 0; i < 1000; i++) { /a(b)+/g.test('ab'); }").unwrap();
    let script = &m.codes[0];
    assert_eq!(script.regexps.len(), 1);
    let sites: Vec<_> = script
        .ops
        .iter()
        .filter_map(|o| match o {
            Op::RegExp(site, src) => Some((*site, *src)),
            _ => None,
        })
        .collect();
    assert_eq!(sites.len(), 1, "{:?}", script.ops);
    assert_eq!(sites[0].0, 0);
    assert_eq!(script.strs[sites[0].1 as usize].to_rust_string(), "a(b)+");
    assert!(script.regexps[0].flags.global);
    // Each function keeps its own.
    let m = compile("function f() { return /x/; } function g() { return /y/i; } /z/").unwrap();
    assert_eq!(
        m.codes.iter().map(|c| c.regexps.len()).collect::<Vec<_>>(),
        vec![1, 1, 1]
    );
}
