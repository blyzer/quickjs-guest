//! Code that no function, frame, generator or literal names any more is freed, with its text, its names and the places
//! it had. `corpus/dropped-code.js` compares what is left with QuickJS; here is what only the machine can say.

mod stack;

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::steps::Program;
use fabric_engine::vm::Vm;
use stack::on_test_stack;

const MB: u64 = 1 << 20;
/// Enough for some collections. What is counted is the same in a debug build, which is slow.
const TIMES: u32 = if cfg!(debug_assertions) { 8000 } else { 24_000 };

fn run(src: &str, memory: u64) -> Report {
    on_test_stack(|| Vm::run(src, Limits { fuel: 1 << 40, memory }))
}

fn value_of(r: &Report, src: &str) -> String {
    match &r.outcome {
        Outcome::Ok { value, .. } => value.clone(),
        other => panic!("{src}: {other:?}"),
    }
}

/// `body` for each `i` below `n`.
fn times(n: u32, body: &str) -> String {
    format!("let L; for (var i = 0; i < {n}; i++) {{ {body} }} 0")
}

/// Each makes new code every time, most of it with names that nothing had before.
const DROPPED: &[&str] = &[
    "(0, eval)('1 + ' + i)",
    "eval('var o = { p' + i + ': 1 }; o.q' + i + ' = 1')",
    "new Function('return ' + i)()",
    "new Function('a' + i, 'return function b' + i + '() { return a' + i + ' }')(1)()",
    "try { new Function('return n' + i + ' +') } catch (e) {}",
    "try { (0, eval)('throw e' + i) } catch (e) {}",
    "try { (0, eval)('var u' + i + '; var L') } catch (e) {}",
    "(0, eval)('({ \"k' + i + '\": 1, get \"g' + i + '\"() {}, \"\\\\ud800' + i + '\": 2 })')",
    "(0, eval)('class C' + i + ' { #p' + i + ' = 1; static s' + i + ' = /x' + i + '/ }')",
    "(0, eval)('(s => s)`t' + i + '${1}`')",
    "(0, eval)('(function* () { yield ' + i + '; yield 1 })')().next()",
    "[...(0, eval)('(function* () { yield ' + i + ' })')()]",
    "new Function('return (async () => ' + i + ')()')()",
    "(0, eval)('(x => { eval(\"x + ' + i + '\") })')(1)",
    "/x/.compile('y' + i)",
];

#[test]
fn a_loop_that_drops_its_code_stays_small() {
    let base = run("0", 64 * MB).mem_peak;
    for body in DROPPED {
        let src = times(TIMES, body);
        let r = run(&src, 64 * MB);
        assert_eq!(value_of(&r, &src), "0");
        // The first collection is due after a megabyte, and so is every other, as little stays.
        assert!(r.collections > 1, "{body}");
        assert!(
            r.mem_peak < base + MB + MB / 8,
            "{} bytes, {base} without: {body}",
            r.mem_peak
        );
    }
}

/// The same with little room, where a loop needs what it dropped.
#[test]
fn what_code_took_is_there_for_the_next() {
    for body in DROPPED {
        let src = times(4000, body);
        let r = run(&src, 900_000);
        assert_eq!(value_of(&r, &src), "0", "{body}");
    }
}

#[test]
fn code_that_is_still_used_counts() {
    for keep in [
        "k.push(new Function('return ' + i))",
        "k.push(new Function('return function* () { yield ' + i + ' }')()())",
        "k.push((0, eval)('/x' + i + '/'))",
        "k.push(new Function('return this').bind(i))",
        "k.push(new Proxy(new Function('return 1'), {}))",
    ] {
        let src = format!("var k = []; {}", times(1_000_000, keep));
        let r = run(&src, 4 * MB);
        assert_eq!(r.outcome, Outcome::Trap(Trap::OutOfMemory), "{keep}");
    }
}

/// A generator that has ended names no code, however long it is kept.
#[test]
fn a_generator_that_ended_lets_its_code_go() {
    let src = |end: &str| {
        format!(
            "var k = []; for (var i = 0; i < 1000; i++) {{
                 var g = new Function('return (function* () {{ yield 1 }})();' + ' '.repeat(4000))(); g.next(); {end}; k.push(g) }}
             g = 0; for (var i = 0; i < 40000; i++) [i]; k.length"
        )
    };
    assert_eq!(run(&src(""), 6 * MB).outcome, Outcome::Trap(Trap::OutOfMemory));
    let ended = src("g.next()");
    assert_eq!(value_of(&run(&ended, 6 * MB), &ended), "1000");
}

/// The text of an outer eval stays while an inner one can still ask for its variables, and no longer.
#[test]
fn an_inner_eval_keeps_the_outer_one() {
    let src =
        "var churn = () => { for (var i = 0; i < 40; i++) { new Function('return z' + i); if (i < 3) new Array(60000).fill(i) } };
        var f = new Function('var aa = 1, bb = 2; return s => eval(s)')();
        for (var j = 0; j < 20; j++) { f = f('var v' + j + ' = ' + j + '; (s => eval(s))'); churn() }
        f('aa + bb + v0 + v7 + v19')";
    assert_eq!(value_of(&run(src, 64 * MB), src), "29");
}

/// The same for async functions, once they have been resumed.
#[test]
fn async_code_goes_when_it_has_run() {
    let src = "(async () => { for (var i = 0; i < 24000; i++) await new Function('return (async () => { await ' + i + ' })()')() })()";
    let r = run(src, 2 * MB);
    assert_eq!(value_of(&r, src), "{}");
}

/// The bytes are counted again after each step of a stress run, also when a limit stopped it with jobs waiting.
#[test]
fn a_run_that_a_limit_stops_counts_right() {
    for src in [
        "Promise.resolve().then(() => 1); Promise.resolve().then(() => 2); for (;;);",
        "var t = {}, w = new WeakRef(t); Promise.resolve().then(() => { w.deref(); for (;;); }); 0",
        "Promise.resolve().then(() => 1); for (;;) (0, eval)('(s => s)`x${/a/}`; class A { #p = eval(\"1\") }; new A')",
    ] {
        for fuel in (12_000..20_000).step_by(if cfg!(debug_assertions) { 1999 } else { 499 }) {
            let limits = Limits { fuel, memory: 64 * MB };
            let r = on_test_stack(|| Vm::run_steps_with(&[src], limits, true));
            assert_eq!(r.outcome, Outcome::Trap(Trap::OutOfFuel), "{src}");
        }
    }
}

/// What live functions count for is not what a collection costs: as many come with them as without.
#[test]
fn live_code_does_not_make_collections_frequent() {
    let collections = |n: u32| {
        let src = format!(
            "var k = []; for (var i = 0; i < {n}; i++) k.push(new Function('return ' + i)); for (var i = 0; i < 400000; i++) [i]; 0"
        );
        let r = run(&src, 1 << 32);
        assert_eq!(value_of(&r, &src), "0");
        r.collections
    };
    let (none, many) = (collections(0), collections(20_000));
    assert!(many <= none + 20, "{none} collections with none, {many} with 20000");
}

/// The body of a module and its hoisted functions are found by place, after others were freed, and code made by a
/// function of a module belongs to that module.
#[test]
fn modules_among_dropped_code_keep_theirs() {
    let program = "function churn() { for (var i = 0; i < 6; i++) { new Function('return 0 && c' + i)(); new Array(SIZE).fill(i) } }
churn(); var out = [];
//@@ module b.js
churn(); export function h() { return late + eval('late') } export let late = 'L'; churn();
//@@ module c.js
export const c = 'C';
//@@ module a.js
import { h, late } from './b.js';
export function f() { churn(); return h() }
export function g() { churn(); return import.meta === meta && eval('(() => { churn(); return late })')() }
const meta = import.meta;
export const site = () => (s => s)`x${1}`.raw; churn();
await null; churn();
const c = await eval(\"import('./c.js')\"); out.push(c.c, late);
//@@ run a.js
//@@
churn(); import('a.js').then(m => { churn(); out.push(m.f(), m.g(), m.site()[0], m.site() === m.site(), Object.keys(m).join('')) }).catch(e => { out.push('' + e) });
//@@
out.join()";
    let limits = Limits {
        fuel: 1 << 40,
        memory: 64 * MB,
    };
    // Without stress it takes some garbage to have a collection.
    for (stress, size) in [(false, "60000"), (true, "1")] {
        let program = Program::parse(&program.replace("SIZE", size)).unwrap();
        let r = on_test_stack(|| Vm::run_program(program, limits, stress));
        assert_eq!(
            value_of(&r, "modules"),
            "\"C,L,LL,L,x,true,fgsite\"",
            "stress: {stress}"
        );
    }
}
