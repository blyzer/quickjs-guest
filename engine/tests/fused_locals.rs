//! The fused ops for local variables and array elements (`vm/fuse.rs`). The differential corpus
//! (`corpus/speed.js`, run by `tools/diff.mjs` against QuickJS) is the main check on their
//! behaviour; this file pins what `cargo test` alone can see: the answers for the cases that
//! matter most (each one agrees with QuickJS), the fuel a fused sequence costs (one unit for the
//! whole op, plus the one visited object an element access charges), and that no fused op leaves
//! a value behind on the operand stack.

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::run;

const BIG: u64 = 1 << 30;

fn value_of(src: &str) -> String {
    let r = run(
        src,
        Limits {
            fuel: u64::MAX,
            memory: BIG,
        },
    );
    match r.outcome {
        Outcome::Ok { value } => value,
        other => panic!("{src}\n=> {other:?}"),
    }
}

fn fuel_of(src: &str) -> u64 {
    run(
        src,
        Limits {
            fuel: u64::MAX,
            memory: BIG,
        },
    )
    .fuel_used
}

fn peak_of(src: &str) -> u64 {
    run(
        src,
        Limits {
            fuel: u64::MAX,
            memory: BIG,
        },
    )
    .mem_peak
}

/// Programs and the value QuickJS gives for each.
const CASES: &[(&str, &str, &str)] = &[
    (
        "step local: valueOf runs once, in order, and may throw",
        r#"function f() { var log = []; var o = {valueOf: function () { log.push('v'); return 41; }}; o++; var p = {valueOf: function () { log.push('w'); throw new Error('boom'); }}; try { p--; } catch (e) { log.push(e.message); } return [o, typeof p, log.join('')].join('|'); } f()"#,
        r#""42|object|vwboom""#,
    ),
    (
        "step local: BigInt and mixed",
        r#"function f() { var a = 5n; a++; var b = 0n; b--; var c = -(2n ** 70n); ++c; return [a, b, c, typeof a].join(); } f()"#,
        r#""6,-1,-1180591620717411303423,bigint""#,
    ),
    (
        "step local: a symbol throws a TypeError and leaves the variable alone",
        r#"function f() { var s = Symbol('q'); var r; try { s++; } catch (e) { r = e.name; } return [r, typeof s].join(); } f()"#,
        r#""TypeError,symbol""#,
    ),
    (
        "step local: the result of the statement is not used but the variable is a number afterwards",
        r#"function f() { var a = '5'; a++; var b = '7'; --b; var c = true; c++; var d = null; d++; var e; e++; var g = [3]; g--; return [typeof a, a, typeof b, b, c, d, e, g].join(); } f()"#,
        r#""number,6,number,6,2,1,NaN,2""#,
    ),
    (
        "compare locals: valueOf order and count",
        r#"function f() { var log = []; var a = {valueOf: function () { log.push('a'); return 1; }}; var b = {valueOf: function () { log.push('b'); return 2; }}; var r = []; if (a < b) r.push('lt'); if (a >= b) r.push('ge'); if (b > a) r.push('gt'); if (a <= b) r.push('le'); return r.join() + '/' + log.join(''); } f()"#,
        r#""lt,gt,le/ababbaab""#,
    ),
    (
        "compare locals: BigInt against numbers and strings",
        r#"function f(a, b) { return [a < b, a > b, a <= b, a >= b, a === b, a !== b].join(); } [f(1n, 2), f(2, 1n), f(1n, 1), f(1n, '1'), f('2', 1n), f(1n, 1n), f(10n, NaN)].join(';')"#,
        r#""true,false,true,false,false,true;false,true,false,true,false,true;false,false,true,true,false,true;false,false,true,true,false,true;false,true,false,true,false,true;false,false,true,true,true,false;false,false,false,false,false,true""#,
    ),
    (
        "binary on locals: valueOf and toString order",
        r#"function f() { var log = []; var a = {valueOf: function () { log.push('a'); return 6; }}; var b = {valueOf: function () { log.push('b'); return 3; }}; return [a + b, a - b, a * b, a / b, a % b].join() + '/' + log.join(''); } f()"#,
        r#""9,3,18,2,0/ababababab""#,
    ),
    (
        "binary set: right side evaluated before the store, left operand read first",
        r#"function f() { var s = 1; function g() { s = 100; return 2; } s += g(); var t = 1; t = t + g(); return [s, t].join(); } f()"#,
        r#""100,3""#,
    ),
    (
        "binary set: valueOf order on both sides and a throwing valueOf",
        r#"function f() { var log = []; var s = {valueOf: function () { log.push('s'); return 1; }}; var o = {valueOf: function () { log.push('o'); return 2; }}; s += o; var p = {valueOf: function () { throw new Error('p'); }}; var q = 3, r; try { q += p; } catch (e) { r = e.message; } return [s, q, r, log.join('')].join('|'); } f()"#,
        r#""3|3|p|so""#,
    ),
    (
        "binary set: every operator with a right side that is neither a constant nor a local",
        r#"function f() { function g(x) { return x; } var a = 20, b = 20, c = 20, d = 20, e = 20, h = 'x'; a += g(3); b -= g(3); c *= g(3); d /= g(8); e %= g(6); h += g(1); var arr = [3, 4]; var s = 100; s -= arr[0]; s *= arr[1]; s /= arr[0]; s %= arr[1]; return [a, b, c, d, e, h, s].join(); } f()"#,
        r#""23,17,60,2.5,2,x1,1.3333333333333428""#,
    ),
    (
        "binary set: the old value of the variable is the left operand even when it changes in between",
        r#"function f() { var s = 1; s += (s = 10, 5); var t = 1; t = t + (t = 10, 5); return [s, t].join(); } f()"#,
        r#""6,6""#,
    ),
    (
        "element read from locals: dense arrays, holes and out-of-range",
        r#"function f(a, i) { return a[i]; } var a = [10, 20, , 40]; [f(a, 0), f(a, 1), f(a, 2), f(a, 3), f(a, 4), f(a, -1), f(a, 1.5), f(a, NaN), f(a, Infinity), f(a, '1'), f(a, 1e0), f(a, -0), f(a, 4294967295), f(a, 4294967294)].join()"#,
        r#""10,20,,40,,,,,,20,20,10,,""#,
    ),
    (
        "element read from locals: a hole sees an element on the prototype",
        r#"function f(a, i) { return a[i]; } var a = [1, , 3]; var r = [f(a, 1)]; Array.prototype[1] = 'p'; r.push(f(a, 1)); Object.prototype[1] = 'o'; delete Array.prototype[1]; r.push(f(a, 1)); delete Object.prototype[1]; r.push(f(a, 1)); r.join()"#,
        r#"",p,o,""#,
    ),
    (
        "element read from locals: an accessor element and a getter that changes the array",
        r#"function f(a, i) { return a[i]; } var a = [1, 2, 3]; Object.defineProperty(a, 1, {get: function () { a.length = 0; return 'g'; }}); [f(a, 0), f(a, 1), f(a, 2), a.length].join()"#,
        r#""1,g,,0""#,
    ),
    (
        "element write: a store into a hole sees a setter on the prototype",
        r#"function f(a, i, v) { a[i] = v; } var a = [1, , 3], log = []; Object.defineProperty(Array.prototype, 1, {set: function (v) { log.push('set' + v); }, configurable: true}); f(a, 1, 'x'); f(a, 0, 'y'); delete Array.prototype[1]; [a.join(), log.join()].join('|')"#,
        r#""y,,3|setx""#,
    ),
    (
        "element write: frozen, sealed and non-extensible arrays in sloppy mode",
        r#"function f(a, i, v) { a[i] = v; return a.join() + '/' + a.length; } [f(Object.freeze([1, 2]), 0, 9), f(Object.seal([1, 2]), 0, 9), f(Object.seal([1, 2]), 5, 9), f(Object.preventExtensions([1, , 3]), 1, 9), f(Object.preventExtensions([1, 2]), 0, 9)].join(';')"#,
        r#""1,2/2;9,2/2;1,2/2;1,,3/3;9,2/2""#,
    ),
    (
        "element write: the same stores in strict mode throw",
        r#"function f(a, i, v) { 'use strict'; try { a[i] = v; return 'ok:' + a.join(); } catch (e) { return e.name; } } [f(Object.freeze([1, 2]), 0, 9), f(Object.seal([1, 2]), 5, 9), f(Object.preventExtensions([1, , 3]), 1, 9), f([1, 2], 0, 9), f(Object.freeze([1]), 3, 4)].join(';')"#,
        r#""TypeError;TypeError;TypeError;ok:9,2;TypeError""#,
    ),
    (
        "element write: typed arrays convert and clamp",
        r#"function f(a, i, v) { a[i] = v; } var u = new Uint8Array(3), c = new Uint8ClampedArray(3), fl = new Float32Array(2); f(u, 0, 300); f(u, 1, -1); f(u, 5, 9); f(c, 0, 300); f(c, 1, -5); f(c, 2, 1.5); f(fl, 0, 0.1); [u.join(), c.join(), fl[0], u.length].join('|')"#,
        r#""44,255,0|255,0,2|0.10000000149011612|3""#,
    ),
    (
        "element write: a proxy sees the set trap",
        r#"function f(a, i, v) { a[i] = v; } var log = []; var p = new Proxy([1, 2], {set: function (t, k, v, r) { log.push(String(k) + '=' + v); return Reflect.set(t, k, v, r); }}); f(p, 0, 'a'); f(p, 5, 'b'); [log.join(), p.length].join('|')"#,
        r#""0=a,5=b|6""#,
    ),
    (
        "element read: a getter on the middle of a chain",
        r#"function f(a, i, k) { return a[i][k]; } var log = []; var m = [[1, 2]]; Object.defineProperty(m, 1, {get: function () { log.push('get'); return [7, 8]; }}); [f(m, 1, 1), f(m, 0, 0), log.join()].join()"#,
        r#""8,1,get""#,
    ),
    (
        "collection: valueOf that allocates a lot while a fused op holds its operands",
        r#"function f() { var junk = []; var a = {valueOf: function () { for (var i = 0; i < 3000; i++) junk.push([i, {x: i}]); junk.length = 0; return 5; }}; var s = {valueOf: function () { for (var i = 0; i < 3000; i++) junk.push({y: [i]}); junk.length = 0; return 2; }}; var r = []; r.push(a + s); var t = a; t += s; r.push(t); var u = 1; u += a; r.push(u); r.push(a < s); r.push(a * s); var w = a; w++; r.push(w); return r.join(); } f()"#,
        r#""7,7,6,false,10,6""#,
    ),
    (
        "collection: a setter that allocates during an element store",
        r#"function f() { var junk = [], log = []; var a = [1, 2, 3]; Object.defineProperty(a, 1, {set: function (v) { for (var i = 0; i < 4000; i++) junk.push({i: i}); junk.length = 0; log.push(v); }, get: function () { return 'g'; }}); var k = 1, v = {z: [1, 2]}; a[k] = v; a[0] = 'plain'; return log.length + ':' + a[0] + ':' + typeof log[0].z; } f()"#,
        r#""1:plain:object""#,
    ),
    (
        "fusion boundaries: a conditional whose branches end in the statement pop after an element store",
        r#"function f(c, a, i, b, j) { c ? a[i] = 1 : b[j] = 2; return a.join() + '|' + b.join(); } [f(true, [0, 0], 1, [0, 0], 0), f(false, [0, 0], 1, [0, 0], 0)].join(';')"#,
        r#""0,1|0,0;0,0|2,0""#,
    ),
    (
        "fusion boundaries: a conditional whose branches end in a postfix step",
        r#"function f(c) { var i = 5, j = 5; c ? i++ : j--; return i + ',' + j; } [f(true), f(false)].join(';')"#,
        r#""6,5;5,4""#,
    ),
    (
        "fusion boundaries: a conditional whose branches end in a compound assignment of a call",
        r#"function f(c) { var s = 10; function g() { return 3; } c ? s += g() : s -= g(); return s; } [f(true), f(false)].join(';')"#,
        r#""13;7""#,
    ),
    (
        "fusion boundaries: a conditional operand in front of a local compare and branch",
        r#"function f(c, a, b, d) { var r = ''; if ((c ? a : b) < d) r += 'lt'; else r += 'ge'; return r; } [f(true, 1, 9, 5), f(false, 1, 9, 5), f(true, 7, 0, 5), f(false, 7, 0, 5)].join()"#,
        r#""lt,ge,ge,lt""#,
    ),
    (
        "fusion boundaries: a conditional operand in front of a local element read",
        r#"function f(c, a, b, i) { return (c ? a : b)[i]; } [f(true, [1, 2], [3, 4], 1), f(false, [1, 2], [3, 4], 1), f(true, [1, 2], [3, 4], 5)].join()"#,
        r#""2,4,""#,
    ),
];

#[test]
fn fused_sequences_give_the_answers_quickjs_gives() {
    for (name, src, want) in CASES {
        assert_eq!(&value_of(src), want, "{name}");
    }
}

/// Fuel for the loop body alone: the cost of `n` more iterations, divided by `n`. The two programs must
/// be of the same length, because compiling is paid for too: hence the padded counts (`{n:4}`).
fn per_iteration(program: impl Fn(u32) -> String, n: u32) -> u64 {
    let (a, b) = (fuel_of(&program(0)), fuel_of(&program(n)));
    assert_eq!((b - a) % n as u64, 0, "iterations do not cost a whole number of fuel");
    (b - a) / n as u64
}

#[test]
fn a_counting_loop_costs_three_fuel_per_iteration() {
    // compare-and-branch on two locals, `i++` on a local, and the jump back: one unit each.
    let cost = per_iteration(
        |n| format!("function f(n) {{ for (var i = 0; i < n; i++) {{}} }} f({n:4})"),
        1000,
    );
    assert_eq!(cost, 3);
}

#[test]
fn an_element_store_loop_costs_eight_fuel_per_iteration() {
    // compare-and-branch, the array and index pushed together, the value, the store that pops,
    // `m += p` (two ops) and the jump: seven dispatches, and one more for the element visited.
    let cost = per_iteration(
        |n| {
            format!(
                "var q = []; for (var i = 0; i < 1000; i++) q.push(1); \
                 function f(n, a, p) {{ for (var m = 0; m < n; m += p) a[m] = false; }} f({n:4}, q, 1)"
            )
        },
        1000,
    );
    assert_eq!(cost, 8);
}

#[test]
fn an_inner_product_step_costs_fourteen_fuel() {
    // `s += a[i][k] * b[k][j]` and the loop around it: ten dispatches and four elements visited.
    let cost = per_iteration(
        |n| {
            format!(
                "var m = []; for (var r = 0; r < 100; r++) {{ var row = []; for (var c = 0; c < 100; c++) row.push(r + c); m.push(row); }} \
                 function f(n, a, b, i, j) {{ var s = 0; for (var k = 0; k < n; k++) s += a[i][k] * b[k][j]; return s; }} f({n:4}, m, m, 3, 4)"
            )
        },
        100,
    );
    assert_eq!(cost, 14);
}

#[test]
fn a_read_that_misses_the_dense_part_walks_the_chain_and_costs_more_than_a_hit() {
    // A hole with an element on the prototype goes through `get_obj`, which visits the array and
    // then its prototype; a dense hit visits one object. The index is a local, so the read is one
    // fused op (`LocalElemL`); a constant index has no fused form and costs three more.
    let hole = |reads: u32| {
        format!(
            "Array.prototype[1] = 'p'; function f(a, n) {{ var j = 1; for (var k = 0; k < n; k++) a[j]; }} f([1, , 3], {reads:4})"
        )
    };
    let hit = |reads: u32| {
        format!("function f(a, n) {{ var j = 1; for (var k = 0; k < n; k++) a[j]; }} f([1, 2, 3], {reads:4})")
    };
    let (hole, hit) = (per_iteration(hole, 100), per_iteration(hit, 100));
    assert_eq!(
        hit, 6,
        "JNotLL, the element read, its pop, the step and the jump, and the one object visited"
    );
    assert!(
        hole > hit,
        "a hole read ({hole}) walks the chain, a dense read ({hit}) does not"
    );
}

/// A generator keeps its operand stack while it is suspended and the heap accounts for it, so a
/// value a fused op left behind on every iteration shows as peak memory that grows with the loop.
#[test]
fn no_fused_op_leaves_a_value_on_the_operand_stack() {
    let bodies = [
        "a[1] = i;",
        "a[i % 2] = a[(i + 1) % 2];",
        "i; a[0]; a[1];",
        "s += a[0];",
        "s -= g(); s *= 1; s /= 1; s %= 7;",
        "var t = i < 3; if (i < s) { s++; } else { s--; }",
        "s = s + i; s = i + s;",
        "x[i % 2][0] = i;",
        "var j = i; j++; --j; j--;",
        "x[i % 2][a[0]]; s = i + a[1]; s *= i; if (a[0] < i) s = 1;",
        "o.k += o.m(); o.k++; this.z = o.k--;",
        "switch (i % 3) { case 0: s = 1; break; case s: s = 2; }",
    ];
    for body in bodies {
        let program = |n: u32| {
            format!(
                "function g() {{ return 1; }} function* gen() {{ var a = [0, 1], x = [[0], [0]], s = 5, o = {{k: 1, m: g}}; \
                 for (var i = 0; i < {n}; i++) {{ {body} }} yield 1; }} gen().next().value"
            )
        };
        let (short, long) = (peak_of(&program(10)), peak_of(&program(4000)));
        assert!(
            long < short + 64,
            "`{body}` grows the operand stack: peak memory {short} after 10 iterations, {long} after 4000"
        );
    }
}

/// An op that does the work of the next ones (`fuse::pair`) stops where they would: under any limit the run ends one
/// unit past it, and what it costs is what the single ops cost.
#[test]
fn a_pair_of_ops_ends_a_run_one_unit_past_the_limit() {
    let bodies = [
        "a[i % 2]; s = s + i;",
        "s = r[i % 2][i % 2];",
        "s = r[k][k]; s = (0, r)[k][k];",
        "o.x -= s * i; o.x += i;",
        "o.m(i); s += o.x * k;",
        "if (o.x < i) s = 1; else s = 2;",
        "switch (i) { case 1: s = 3; break; case s: s = 4; }",
        "t[k] = o.x++; g(t[k]--);",
    ];
    for body in bodies {
        let src = format!(
            "function P() {{ this.x = 1; }} P.prototype.m = function (v) {{ return v; }}; \
             (function () {{ function g(v) {{ return v; }} var a = [1, 2], r = [a, a], t = [5], o = new P(), s = 1, k = 0; \
             for (var i = 0; i < 12; i++) {{ {body} }} return s; }})()"
        );
        let all = fuel_of(&src);
        // Before the loop there are allocations, which cost several units at once.
        for fuel in all - 140..all {
            let r = run(&src, Limits { fuel, memory: BIG });
            assert!(
                matches!(r.outcome, Outcome::Trap(_)),
                "`{body}` ran on past {fuel} of {all}"
            );
            assert_eq!(r.fuel_used, fuel + 1, "`{body}` with {fuel} of {all}");
        }
    }
}
