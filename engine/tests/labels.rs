//! Several labels on one statement: `break` and `continue` may name any of them. `corpus/labels.js` is
//! compared with QuickJS; these are the forms it refuses or gets wrong.

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;

fn value(src: &str) -> String {
    match Vm::run(src, Limits::default()).outcome {
        Outcome::Ok { value, .. } => value,
        other => panic!("{src}: {other:?}"),
    }
}

#[test]
fn break_may_name_any_label_of_any_statement() {
    for body in [
        "{ n++; break L; n = 9 }",
        "if (1) { n++; break L; n = 9 }",
        "if (0) n = 9; else if (++n) break L; else n = 9;",
        "switch (1) { case 1: n++; break L; default: n = 9 }",
        "try { break L; n = 9 } finally { n++ }",
        "try { throw 1 } catch (e) { n++; break L; n = 9 }",
        "try { throw 1 } finally { n++; break L; n = 9 }",
        "for (;;) { n++; break L; n = 9 }",
        "for (var v of [1, 2]) { n += v; break L; n = 9 }",
        "do { n++; break L; n = 9 } while (1)",
    ] {
        for name in ["a", "b", "c"] {
            let stmt = body.replace('L', name);
            let src = format!("(function () {{ var n = 0; a: b: c: {stmt}\n return n }})()");
            assert_eq!(value(&src), "1", "{src}");
        }
    }
}

#[test]
fn continue_may_name_any_label_of_a_loop() {
    for (body, expected) in [
        (
            "for (var i = 0; i < 4; i++) { if (i & 1) continue L; log.push(i) }",
            "0,2",
        ),
        ("while (n++ < 4) { if (n & 1) continue L; log.push(n) }", "2,4"),
        ("do { if (n & 1) continue L; log.push(n) } while (n++ < 4)", "0,2,4"),
        (
            "for (var v of [1, 2, 3]) { if (v === 2) continue L; log.push(v) }",
            "1,3",
        ),
        (
            "for (var k in { x: 1, y: 2 }) { if (k === 'x') continue L; log.push(k) }",
            "y",
        ),
        (
            "for (var i = 0; i < 3; i++) { x: y: for (;;) { try { continue L } finally { log.push(i) } } }",
            "0,1,2",
        ),
        (
            "for (let i = 0; i < 4; i++) { log.push({ toString: () => i }); if (i & 1) continue L }",
            "0,1,2,3",
        ),
    ] {
        for name in ["a", "b", "c"] {
            let stmt = body.replace('L', name);
            let src = format!("(function () {{ var log = [], n = 0; a: b: c: {stmt}\n return log.join() }})()");
            assert_eq!(value(&src), format!("\"{expected}\""), "{src}");
        }
    }
}
