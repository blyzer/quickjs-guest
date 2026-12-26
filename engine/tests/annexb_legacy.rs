//! Annex B where QuickJS has nothing to compare with: `RegExp.$1` and the like, and `f() = 1`. The rest is in
//! `corpus/annexb-globals.js`.

use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;

fn run_with(src: &str, limits: Limits, stress: bool) -> Report {
    Vm::run_steps_with(&[src], limits, stress)
}

#[track_caller]
fn gives(src: &str, want: &str) {
    for stress in [false, true] {
        match run_with(src, Limits::default(), stress).outcome {
            Outcome::Ok { value } => assert_eq!(value, format!("\"{want}\""), "{src} (stress {stress})"),
            other => panic!("{src:?}: {other:?}"),
        }
    }
}

const ALL: &str = "function all() { return [RegExp.input, RegExp.lastMatch, RegExp.lastParen, RegExp.leftContext, \
    RegExp.rightContext, RegExp.$1, RegExp.$2, RegExp.$9].join('|') } \
    function get(f) { try { return f() } catch (e) { return e.name } } ";

#[track_caller]
fn all(src: &str, want: &str) {
    gives(&format!("{ALL}{src}"), want);
}

#[test]
fn the_last_match() {
    all("all()", "|||||||");
    all("/(b)(x)?(c)/.exec('abcd'); all()", "abcd|bc|c|a|d|b||");
    // The last group is the last of the pattern, matched or not.
    all("/(b)(x)?/.exec('abcd'); all()", "abcd|b||a|cd|b||");
    all("/b/.exec('abcd'); all()", "abcd|b||a|cd|||");
    all("/(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)/.exec('-abcdefghijkl'); [RegExp.$1, RegExp.$9, RegExp['$+'], RegExp['$&']].join()",
        "a,i,k,abcdefghijk");
    all(
        "/(b)/.exec('abc'); ['$_', '$&', '$+', '$`', \"$'\"].map(k => RegExp[k]).join('|')",
        "abc|b|b|a|c",
    );
    all(
        "/(\u{1f600})(é)/.exec('x\u{1f600}é€'); all() === 'x\u{1f600}é€|\u{1f600}é|é|x|€|\u{1f600}|é|' ? 'yes' : all()",
        "yes",
    );
}

#[test]
fn what_counts_as_a_match() {
    // A failed match changes nothing.
    all("/(b)/.exec('abc'); /(z)/.exec('q'); all()", "abc|b|b|a|c|b||");
    all("/(b)/.test('abc'); all()", "abc|b|b|a|c|b||");
    all("'xay'.replace(/(a)/, (m) => all())", "xxay|a|a|x|y|a||y");
    all("'a1b2'.replace(/([a-z])(\\d)/g, ''); all()", "a1b2|b2|2|a1||b|2|");
    all("'a1b2'.match(/([a-z])(\\d)/g); all()", "a1b2|b2|2|a1||b|2|");
    all("'xyz'.search(/y/); all()", "xyz|y||x|z|||");
    all("'a-b'.split(/(-)/); all()", "a-b|-|-|a|b|-||");
    all("[...'a1b2'.matchAll(/([a-z])(\\d)/g)]; all()", "a1b2|b2|2|a1||b|2|");
    all("RegExp('(b)').exec('abc'); all()", "abc|b|b|a|c|b||");
    all(
        "Reflect.construct(RegExp, ['(b)'], RegExp).exec('abc'); all()",
        "abc|b|b|a|c|b||",
    );
    all("/q/.compile('(b)').exec('abc'); all()", "abc|b|b|a|c|b||");
}

#[test]
fn input_can_be_set() {
    all("/b/.exec('abc'); RegExp.input = 5; all()", "5|b||a|c|||");
    all(
        "RegExp.$_ = {toString() { /b/.exec('abc'); return 'q' }}; all()",
        "q|b||a|c|||",
    );
    all("RegExp.$_ = 'q'; /b/.exec('abc'); RegExp.input", "abc");
    all("get(() => { RegExp.input = Symbol() })", "TypeError");
    all("get(() => { 'use strict'; RegExp.$1 = 1 })", "TypeError");
    all("RegExp.$1 = 1; '' + RegExp.$1", "");
}

#[test]
fn a_subclass_is_not_told_of() {
    let sub = "class S extends RegExp {} ";
    all(
        &format!(
            "{sub}/b/.exec('abc'); new S('(b)').exec('abc'); [get(() => RegExp.$1), get(() => RegExp.input)].join()"
        ),
        "TypeError,TypeError",
    );
    // Setting `input` brings that one back, and the next match all of them.
    all(
        &format!("{sub}new S('b').exec('abc'); RegExp.input = 'i'; [RegExp.input, get(() => RegExp.$1)].join()"),
        "i,TypeError",
    );
    all(
        &format!("{sub}new S('b').exec('abc'); /b/.exec('abc'); all()"),
        "abc|b||a|c|||",
    );
    all(&format!("{sub}new S('z').exec('abc'); all()"), "|||||||");
    all(
        "Reflect.construct(RegExp, ['b'], Object).constructor === Object ? 'yes' : 'no'",
        "yes",
    );
    all(
        &format!(
            "{sub}[get(() => new S('b').compile('c')), get(() => S.$1), get(() => Object.create(RegExp).input)].join()"
        ),
        "TypeError,TypeError,TypeError",
    );
}

#[test]
fn the_accessors_have_the_right_shape() {
    all("var r = []; for (var k of ['input', '$_', 'lastMatch', '$&', 'lastParen', '$+', 'leftContext', '$`', 'rightContext', \"$'\", \
         '$1', '$9']) { var d = Object.getOwnPropertyDescriptor(RegExp, k); r.push(typeof d.get, typeof d.set, d.enumerable, d.configurable, \
         get(() => d.get.call(undefined)), get(() => d.get.call(/a/))) } [...new Set(r)].join()",
        "function,false,true,TypeError,undefined");
    // The text of a built-in function has to be a function's, and `$&` is no name.
    all("['$&', '$1', '$_', 'input'].map(k => Object.getOwnPropertyDescriptor(RegExp, k).get).concat([/a/.exec, RegExp.prototype[Symbol.match]]) \
         .map(f => String(f).slice(9, -20)).join('|')", "|get $1|get $_|get input|exec|[Symbol.match]");
    let named = |name: &str, want: &str| {
        gives(
            &format!("Object.defineProperty(parseInt, 'name', {{value: '{name}'}}); String(parseInt)"),
            &format!("function {want}() {{ [native code] }}"),
        );
    };
    for good in ["a1", "é\u{10400}", "[a.b1]", "get [a]", "set x", "get", ""] {
        named(good, good);
    }
    for bad in [
        "1a",
        "a b",
        "a\u{a0}b",
        "a\u{d7}b",
        "[a](){} b]",
        "[]",
        "[a.]",
        "[.a]",
        "[a..b]",
        "[",
        "get ",
        "get 1",
        "a.b",
        "\\ud800",
        "a\\u2028b",
    ] {
        named(bad, "");
    }
    all(
        "var d = Object.getOwnPropertyDescriptor(RegExp, 'input'); get(() => d.set.call({}, 1))",
        "TypeError",
    );
}

#[test]
fn a_call_that_is_assigned_to() {
    let pre =
        "var n = 0, log = []; function f() { log.push('f'); return {} } function g() { log.push('g'); return 1 } \
        function t(h) { try { h() } catch (e) { log.push(e.name) } } ";
    for (code, want) in [
        ("f() = g()", "f,ReferenceError"),
        ("(f()) = g()", "f,ReferenceError"),
        ("f() += g()", "f,ReferenceError"),
        ("f() **= g()", "f,ReferenceError"),
        ("f()++", "f,ReferenceError"),
        ("--f()", "f,ReferenceError"),
        ("for (f() in {a: 1}) g()", "f,ReferenceError"),
        ("for (f() of [1, 2]) g()", "f,ReferenceError"),
        // The head of a loop that never runs.
        ("for (f() of []) g()", ""),
        ("for (f() in null) g()", ""),
        ("for (f() = 1; ;) g()", "f,ReferenceError"),
        ("var o = {m: f}; o.m() = g()", "f,ReferenceError"),
        ("[1, f() = g(), 2]", "f,ReferenceError"),
        ("g(1, f()++, f() = 2)", "f,ReferenceError"),
        ("n = f() = g()", "f,ReferenceError"),
        ("if (false) f() = 1; if (false) f()++; g()", "g"),
        ("f() = function () { return f() = 1 }", "f,ReferenceError"),
        ("try { f() = 1 } finally { g() }", "f,g,ReferenceError"),
        ("for (var x of [1]) { try { f() = 1 } catch { g(); continue } }", "f,g"),
        ("null() = g()", "TypeError"),
    ] {
        gives(&format!("{pre}t(function () {{ {code} }}); log.join()"), want);
    }
    // An iterator is closed when its head cannot be assigned to.
    gives(
        &format!("{pre}var it = {{[Symbol.iterator]() {{ return {{next() {{ return {{}} }}, return() {{ log.push('closed'); return {{}} }}}} }}}}; \
            t(function () {{ for (f() of it); }}); log.join()"),
        "f,closed,ReferenceError",
    );
    // In a generator and an async function, where the stack is moved away.
    gives(
        &format!("{pre}function* q() {{ f(yield 1) = yield 2 }} var i = q(); i.next(); t(() => i.next()); log.join()"),
        "f,ReferenceError",
    );
    gives(
        &format!("{pre}eval('t(() => {{ eval(\"f()\") = 1 }})'); log.join()"),
        "f,ReferenceError",
    );
}

#[test]
fn only_a_host_that_asks_gets_eval_script() {
    use fabric_engine::vm::steps::Program;
    let src = "typeof evalScript === 'undefined' ? 'none' : (evalScript('let a = 1; var b = 2; a'), \
        [evalScript('a + b'), typeof globalThis.a, (() => { try { evalScript('let a') } catch (e) { return e.name } })()].join())";
    gives(src, "none");
    let mut p = Program::scripts(&[src]);
    p.eval_script = true;
    match Vm::run_program(p, Limits::default(), true).outcome {
        Outcome::Ok { value } => assert_eq!(value, "\"3,undefined,SyntaxError\""),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_limit_that_is_enough_stays_enough() {
    // A wide text with halves for `eval`, and what `RegExp` cuts out of a long one.
    for src in [
        "var s = '\\ud800\\ufffdxy'.repeat(4000); eval(\"'\" + s + \"'\").length",
        "/(b+)/.exec('a'.repeat(20000) + 'b'.repeat(20000) + 'c'.repeat(20000)); RegExp.leftContext.length + RegExp.$1.length + RegExp[\"$'\"].length",
        "unescape(escape('\\u20ac'.repeat(5000))).length",
    ] {
        let run = |mem: u64| matches!(run_with(src, Limits { memory: mem, ..Limits::default() }, false).outcome, Outcome::Ok { .. });
        let top = 2 << 20;
        assert!(run(top), "{src}");
        let mut worked = false;
        for mem in (200_000..top).step_by(9_973) {
            let ok = run(mem);
            assert!(ok || !worked, "{src}: fails with {mem} after less was enough");
            worked = ok;
        }
    }
}

#[test]
fn the_room_a_long_result_takes_is_asked_for_at_once() {
    // The host writes the value as JSON, with a chunk for each quote and more for escapes. A little more memory was too little.
    let made = "var o = []; for (var i = 0; i < 300; i++) o.push('a'.repeat(2000).length); ";
    let full =
        "var a = 'a'.repeat(65564), b = a.slice(33), g; for (var i = 0; i < 37; i++) g = 'b'.repeat(8000 + i).length; ";
    for (src, steps) in [
        (format!("{made}o.join()"), 6000),
        (format!("{made}JSON.stringify(o.join())"), 6000),
        (format!("{made}o.join('\\n')"), 6000),
        (format!("{made}JSON.stringify(o.join('\\n')).length"), 6000),
        (format!("{made}JSON.stringify(o.join('\\x01')).length"), 9000),
        (
            format!("{made}var p = {{}}; p[o.join('\\t')] = 1; JSON.stringify(p).length"),
            9000,
        ),
        // A Latin-1 chunk begins with the quote of the first text that is not Latin-1.
        (format!("{full}JSON.stringify([a, b, '\\u4e00']).length"), 60_000),
    ] {
        let works = |memory: u64| {
            matches!(
                run_with(
                    &src,
                    Limits {
                        memory,
                        ..Limits::default()
                    },
                    false
                )
                .outcome,
                Outcome::Ok { .. }
            )
        };
        let (mut low, mut high) = (0, 4 << 20);
        while high - low > 1 {
            let mid = (low + high) / 2;
            *(if works(mid) { &mut high } else { &mut low }) = mid;
        }
        for memory in (high..high + steps).step_by(steps as usize / 300) {
            assert!(works(memory), "{src}: {memory}, and {high} is enough");
        }
    }
}
