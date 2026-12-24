//! What the natives of `RegExp` and `Function` hold while a conversion runs a script that collects: each
//! value converted earlier must still be there.

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::run;

const GC: &str = "function gc() { var a = []; for (var i = 0; i < 30000; i++) a.push({x: i}); }";

fn value(src: &str) -> String {
    let r = run(
        &format!("{GC}; {src}"),
        Limits {
            fuel: 100_000_000,
            memory: 64 << 20,
        },
    );
    assert!(r.collections > 1, "the script must collect: {src}");
    match r.outcome {
        Outcome::Ok { value, .. } => value,
        other => panic!("{src}: {other:?}"),
    }
}

/// An object whose conversion to a string collects first, and makes a new string.
const LATE: &str = "{toString() { gc(); return 'g' + ''; }}";

#[test]
fn a_pattern_survives_the_conversion_of_the_flags() {
    let pattern = "{toString() { return 'a' + 1; }}";
    for make in [
        format!("new RegExp({pattern}, {LATE})"),
        format!("RegExp({pattern}, {LATE})"),
        format!("/x/.compile({pattern}, {LATE})"),
        format!("new RegExp(12, {LATE})"),
    ] {
        let source = if make.contains("12") { "12" } else { "a1" };
        assert_eq!(
            value(&format!("var r = {make}; r.source + '/' + r.flags")),
            format!("\"{source}/g\""),
            "{make}"
        );
    }
}

#[test]
fn a_source_survives_the_getter_of_the_flags() {
    let like = "{[Symbol.match]: true, get source() { return 'a' + 1; }, get flags() { gc(); return 'g'; }}";
    for make in [format!("new RegExp({like})"), format!("RegExp({like})")] {
        assert_eq!(value(&format!("{make}.source")), "\"a1\"", "{make}");
    }
}

#[test]
fn methods_that_call_scripts_keep_what_they_hold() {
    for (src, want) in [
        (
            "'xabyab'.replace(/(?<n>a)(b)/g, function (m, a, b) { gc(); return b + a + m; })",
            "\"xbaabybaab\"",
        ),
        (
            "var r = /b/y; r.lastIndex = {valueOf() { gc(); return 1; }}; r.exec('a' + 'b').index",
            "1",
        ),
        (
            "class R extends RegExp { static get [Symbol.species]() { gc(); return function (p, f) { gc(); return new RegExp(p, f); }; } get flags() { gc(); return 'g' + ''; } } var r = new R('b', 'g'); [...('a' + 'bcb').matchAll(r)].length + '|' + r[Symbol.split]('a' + 'bcb' + 'd').join()",
            "\"2|a,c,d\"",
        ),
        (
            "var n = 0, r = /./; r.exec = function () { gc(); return n++ ? null : {length: 2, index: {valueOf() { gc(); return 1; }}, 0: {toString() { return 'b' + ''; }}, 1: {toString() { gc(); return 'c' + 1; }}, groups: new Proxy({}, {get(t, k) { gc(); return k + 1; }})}; }; r[Symbol.replace]('a' + 'bc', '[$1$<kq7>$&]')",
            "\"a[c1kq71b]c\"",
        ),
        (
            "var n = 0, r = /./g; r.exec = function () { gc(); return n++ < 3 ? {0: {toString() { gc(); return 'm' + n; }}} : null; }; r[Symbol.match]('a' + 'b').join()",
            "\"m1,m2,m3\"",
        ),
    ] {
        assert_eq!(value(src), want, "{src}");
    }
}

#[test]
fn the_arguments_of_a_function_constructor_survive_one_another() {
    let arg = |text: &str| format!("{{toString() {{ gc(); return '{text}' + 1; }}}}");
    let src = format!(
        "Function({}, {}, {}, {{toString() {{ gc(); return 'return [zqa1, zqb1, zqc' + 1 + '].join()'; }}}})",
        arg("zqa"),
        arg("zqb"),
        arg("zqc")
    );
    assert_eq!(value(&format!("({src})(1, 2, 3)")), "\"1,2,3\"");
}
