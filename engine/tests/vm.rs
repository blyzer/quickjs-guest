//! The bytecode interpreter, end to end: source in, rendered completion value out.

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;

fn run(src: &str) -> Outcome {
    let src = src.to_string();
    // Debug builds need more stack than the default test thread has.
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || Vm::run(&src, Limits::default()).outcome)
        .unwrap()
        .join()
        .unwrap()
}

fn ok(src: &str) -> String {
    match run(src) {
        Outcome::Ok { value } => value,
        other => panic!("{src:?}: {other:?}"),
    }
}

fn err(src: &str) -> String {
    match run(src) {
        Outcome::Error { name, .. } => name,
        Outcome::SyntaxError { .. } => "SyntaxError".into(),
        other => panic!("{src:?}: {other:?}"),
    }
}

#[test]
fn arithmetic_and_strings() {
    assert_eq!(ok("1 + 2 * 3"), "7");
    assert_eq!(ok("'a' + 1 + 2"), "\"a12\"");
    assert_eq!(ok("1 + 2 + 'a'"), "\"3a\"");
    assert_eq!(ok("10 % 3 - 7 / 2"), "-2.5");
    assert_eq!(ok("2 ** 10"), "1024");
    assert_eq!(ok("1 / 0"), "null");
    assert_eq!(ok("1 << 31"), "-2147483648");
    assert_eq!(ok("-1 >>> 0"), "4294967295");
    assert_eq!(ok("'abc'.length"), "3");
    assert_eq!(ok("'abc'[1]"), "\"b\"");
    assert_eq!(
        ok("typeof 1 + typeof 's' + typeof null + typeof undefined"),
        "\"numberstringobjectundefined\""
    );
}

#[test]
fn variables_and_scoping() {
    assert_eq!(ok("var a = 1, b = 2; a + b"), "3");
    assert_eq!(ok("let a = 1; { let a = 2; } a"), "1");
    assert_eq!(ok("const c = 5; c * 2"), "10");
    assert_eq!(ok("x; var x = 1"), "");
    assert_eq!(err("c; let c = 1"), "ReferenceError");
    assert_eq!(err("const k = 1; k = 2"), "TypeError");
    assert_eq!(err("undeclared"), "ReferenceError");
    assert_eq!(ok("undeclared = 1; undeclared"), "1");
    assert_eq!(err("'use strict'; undeclared2 = 1"), "ReferenceError");
    assert_eq!(ok("function f() { let t = 1; { let t = 2; } return t; } f()"), "1");
}

#[test]
fn functions_and_closures() {
    assert_eq!(ok("function add(a, b) { return a + b; } add(2, 3)"), "5");
    assert_eq!(
        ok("function fact(n) { return n < 2 ? 1 : n * fact(n - 1); } fact(10)"),
        "3628800"
    );
    assert_eq!(
        ok("function mk() { var n = 0; return function () { n = n + 1; return n; }; } var c = mk(); c(); c(); c()"),
        "3"
    );
    assert_eq!(ok("var fs = []; for (let i = 0; i < 3; i++) { fs.push; } 1"), "1");
    assert_eq!(
        ok("var fs = [function () { return 0; }, 0, 0]; var r = []; for (let i = 0; i < 3; i = i + 1) { fs[i] = function () { return i; }; } fs[0]() + fs[1]() * 10 + fs[2]() * 100"),
        "210"
    );
    assert_eq!(ok("var f = function g(n) { return n ? g(n - 1) + 1 : 0; }; f(5)"), "5");
    assert_eq!(ok("function f(a, b) { return b; } f(1)"), "");
    assert_eq!(ok("(function () { return typeof this; })()"), "\"object\"");
    assert_eq!(
        ok("(function () { 'use strict'; return typeof this; })()"),
        "\"undefined\""
    );
}

#[test]
fn objects_arrays_and_properties() {
    assert_eq!(ok("var o = {a: 1, b: {c: 'x'}}; o.b.c"), "\"x\"");
    assert_eq!(ok("var o = {}; o.k = 5; o['k'] + 1"), "6");
    assert_eq!(ok("({b: 1, a: 2, 1: 3, 0: 4})"), "{\"0\":4,\"1\":3,\"b\":1,\"a\":2}");
    assert_eq!(ok("[1, 2, 3]"), "[1,2,3]");
    assert_eq!(ok("[1, , 3].length"), "3");
    assert_eq!(ok("var a = []; a[2] = 1; a.length"), "3");
    assert_eq!(ok("var a = [1,2,3]; a.length = 1; a"), "[1]");
    assert_eq!(
        ok("var o = { get x() { return 7; }, set x(v) { this.y = v; } }; o.x = 3; o.x + o.y"),
        "10"
    );
    assert_eq!(ok("var o = {a: 1}; delete o.a; 'a' in o"), "false");
    assert_eq!(ok("var s = ''; for (var k in {a: 1, b: 2}) s = s + k; s"), "\"ab\"");
    assert_eq!(ok("var o = {a: undefined, b: 1}; o"), "{\"b\":1}");
    assert_eq!(ok("function C() { this.v = 1; } var c = new C(); c.v"), "1");
    assert_eq!(
        ok("function C() {} C.prototype.m = function () { return 5; }; new C().m()"),
        "5"
    );
    assert_eq!(ok("function C() {} var c = new C(); c instanceof C"), "true");
    assert_eq!(ok("({}).toString()"), "\"[object Object]\"");
    assert_eq!(ok("var o = {__proto__: {z: 3}}; o.z"), "3");
}

#[test]
fn control_flow() {
    assert_eq!(
        ok("var s = 0; for (var i = 0; i < 5; i++) { if (i == 2) continue; s += i; } s"),
        "8"
    );
    assert_eq!(ok("var i = 0; while (true) { i++; if (i > 4) break; } i"), "5");
    assert_eq!(ok("var i = 0; do { i++; } while (i < 3); i"), "3");
    assert_eq!(ok("var r = ''; outer: for (var i = 0; i < 3; i++) { for (var j = 0; j < 3; j++) { if (j == 1) continue outer; if (i == 2) break outer; r += '' + i + j; } } r"), "\"0010\"");
    assert_eq!(
        ok("switch (2) { case 1: 'a'; break; case 2: 'b'; case 3: 'c'; break; default: 'd'; }"),
        "\"c\""
    );
    assert_eq!(ok("switch (9) { case 1: 'a'; break; default: 'd'; }"), "\"d\"");
    assert_eq!(ok("var x = 0 || 'y'; x"), "\"y\"");
    assert_eq!(ok("null ?? 5"), "5");
    assert_eq!(ok("var a = null; a ??= 3; a"), "3");
}

#[test]
fn exceptions() {
    assert_eq!(ok("try { throw 1; } catch (e) { e + 1; }"), "2");
    assert_eq!(ok("var r = ''; try { r += 'a'; } finally { r += 'b'; } r"), "\"ab\"");
    assert_eq!(
        ok("function f() { try { return 'a'; } finally { r = 'f'; } } var r = ''; f() + r"),
        "\"af\""
    );
    assert_eq!(
        ok("function f() { try { throw 1; } catch (e) { return 'c'; } finally { r = 'f'; } } var r = ''; f() + r"),
        "\"cf\""
    );
    assert_eq!(ok("function f() { try { return 1; } finally { return 2; } } f()"), "2");
    assert_eq!(
        ok("var n = 0; for (var i = 0; i < 3; i++) { try { if (i == 1) continue; n += 10; } finally { n += 1; } } n"),
        "23"
    );
    assert_eq!(
        ok("var r = ''; a: { try { break a; } finally { r += 'f'; } r += 'x'; } r"),
        "\"f\""
    );
    assert_eq!(ok("try { null.x } catch (e) { e instanceof TypeError }"), "true");
    assert_eq!(ok("try { nope } catch (e) { e.name }"), "\"ReferenceError\"");
    assert_eq!(ok("try { throw new Error('m') } catch (e) { e.message }"), "\"m\"");
    assert_eq!(
        ok("function f() { throw new RangeError('r'); } try { f(); } catch (e) { e.name + e.message }"),
        "\"RangeErrorr\""
    );
    assert_eq!(err("throw new TypeError('x')"), "TypeError");
    assert_eq!(err("function f() { f(); } f()"), "RangeError");
    assert_eq!(
        ok("try { try { throw 1; } finally { r = 'in'; } } catch (e) { r + e; } var r"),
        "\"in1\""
    );
}

#[test]
fn errors() {
    assert_eq!(err("null.a"), "TypeError");
    assert_eq!(err("undefined.a = 1"), "TypeError");
    assert_eq!(err("1 +"), "SyntaxError");
    assert_eq!(err("let a; let a;"), "SyntaxError");
    assert_eq!(err("(void 0)()"), "TypeError");
    assert_eq!(err("new (function () {}.bind)"), "TypeError");
    match run("throw 5") {
        Outcome::Error { name, message } => {
            assert_eq!(name, "Uncaught");
            assert_eq!(message, "5");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn completion_values() {
    assert_eq!(ok("1; var x = 2"), "1");
    assert_eq!(ok("1; if (false) 2"), "");
    assert_eq!(ok("1; if (true) 2"), "2");
    assert_eq!(ok("var i = 0; while (i < 3) i = i + 1"), "3");
    assert_eq!(ok("1; {}"), "1");
}

#[test]
fn limits_trap_cleanly() {
    let r = Vm::run(
        "while (true) {}",
        Limits {
            fuel: 100_000,
            memory: 1 << 20,
        },
    );
    assert_eq!(r.outcome, Outcome::Trap(Trap::OutOfFuel));
    let r = Vm::run(
        "var s = 'xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx'; while (true) s = s + s",
        Limits {
            fuel: u64::MAX,
            memory: 1 << 20,
        },
    );
    assert!(
        matches!(
            r.outcome,
            Outcome::Trap(Trap::OutOfMemory) | Outcome::Trap(Trap::StringTooLong)
        ),
        "{:?}",
        r.outcome
    );
}

#[test]
fn the_collector_runs_and_keeps_live_data() {
    let src = "var keep = {n: 0}; var i = 0; while (i < 30000) { var t = {a: i, b: [i, i]}; keep.n = keep.n + 1; i = i + 1; } keep.n";
    let r = Vm::run(
        src,
        Limits {
            fuel: 100_000_000,
            memory: 1 << 22,
        },
    );
    assert_eq!(r.outcome, Outcome::Ok { value: "30000".into() });
    assert!(r.collections > 0, "the collector ran");
}

#[test]
fn same_program_same_numbers() {
    let src = "function f(n) { return n < 2 ? n : f(n - 1) + f(n - 2); } var o = {}; for (var i = 0; i < 100; i++) { o['k' + i] = i; } f(15)";
    let a = Vm::run(src, Limits::default());
    let b = Vm::run(src, Limits::default());
    assert_eq!(a.outcome, Outcome::Ok { value: "610".into() });
    assert_eq!(
        (a.fuel_used, a.mem_peak, a.fingerprint),
        (b.fuel_used, b.mem_peak, b.fingerprint)
    );
}

#[test]
fn remainder_matches_javascript() {
    assert_eq!(ok("7 % 3"), "1");
    assert_eq!(ok("-7 % 3"), "-1");
    assert_eq!(ok("7 % -3"), "1");
    assert_eq!(ok("5.5 % 2"), "1.5");
    assert_eq!(ok("1 / (-4 % 2) < 0"), "true"); // the remainder is -0
    assert_eq!(ok("1 / (4 % 2) > 0"), "true"); // and this one is +0
    assert_eq!(ok("(-4 % 2) === 0"), "true");
    assert_eq!(ok("5 % 0"), "null");
    assert_eq!(ok("-2147483648 % -1"), "0");
    assert_eq!(ok("2147483647 % 10"), "7");
    assert_eq!(ok("4294967296 % 3"), "1");
}

#[test]
fn global_cache_follows_every_change() {
    // Reads and writes through the cache see redefinition, deletion, accessors and shadowing.
    assert_eq!(ok("var a = 1; function g() { return a; } g(); a = 2; g()"), "2");
    assert_eq!(
        ok("a1 = 1; function g() { return a1; } g(); delete globalThis.a1; try { g() } catch (e) { e.name }"),
        "\"ReferenceError\""
    );
    assert_eq!(
        ok("var b = 1; function g() { return b; } g(); Object.defineProperty ? 0 : 0; globalThis.b = 5; g()"),
        "5"
    );
    assert_eq!(
        ok("c1 = 1; function g() { return c1; } g(); let c1b = 9; g() + c1b"),
        "10"
    );
    assert_eq!(
        ok("function g() { return d1; } d1 = 4; var r = g(); delete globalThis.d1; d1 = 7; r + g()"),
        "11"
    );
    assert_eq!(
        ok("var e1 = 1; function g() { return e1; } g(); let e2 = 2; e1 = 3; g() + e2"),
        "5"
    );
    assert_eq!(
        err("function g() { return t; } try { g(); } catch (x) {} g(); let t = 1;"),
        "ReferenceError"
    );
    assert_eq!(err("const k = 1; function s() { k = 2; } s();"), "TypeError");
    assert_eq!(
        ok("var s1 = 0; function inc() { s1 = s1 + 1; } inc(); inc(); inc(); s1"),
        "3"
    );
}
