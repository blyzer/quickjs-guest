//! A list may have any number of items, and a chain of operators, member accesses, calls or `else if`
//! any number of links: fuel and memory limit them, not the stack.

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;

const N: usize = 100_000;

fn run(src: &str, memory: u64) -> Outcome {
    Vm::run(src, Limits { fuel: 1 << 34, memory }).outcome
}

fn check(what: &str, src: &str, expected: &str) {
    match run(src, 1 << 30) {
        Outcome::Ok { value, .. } => assert_eq!(value, expected, "{what}"),
        other => panic!("{what}: {other:?}"),
    }
}

fn items(n: usize, item: impl Fn(usize) -> String) -> String {
    (0..n).map(item).collect()
}

#[test]
fn a_list_of_any_length_compiles() {
    for (what, src, expected) in [
        ("array", format!("[{}].length", "1,".repeat(N)), "100000"),
        ("holes", format!("[{}].length", ",".repeat(N)), "100000"),
        ("spread", format!("[{}].length", "...[1],".repeat(N)), "100000"),
        (
            "object",
            format!("Object.keys({{{}}}).length", items(N, |i| format!("a{i}:1,"))),
            "100000",
        ),
        ("sequence", format!("(1{},7)", ",1".repeat(N)), "7"),
        (
            "arguments",
            format!("(function () {{ return arguments.length }})({}1)", "1,".repeat(N)),
            "100001",
        ),
        ("new", format!("new Array({}1).length", "1,".repeat(N)), "100001"),
        ("template", format!("`{}`.length", "${1}".repeat(N)), "100000"),
        (
            "parameters",
            format!("(function ({}b) {{}}).length", items(N, |i| format!("a{i},"))),
            "100001",
        ),
        (
            "class",
            format!(
                "Object.getOwnPropertyNames((class {{{}}}).prototype).length",
                items(N, |i| format!("m{i}(){{}}"))
            ),
            "100001",
        ),
        ("fields", format!("new (class {{{}}})().x", "x=7;".repeat(N)), "7"),
        (
            "cases",
            format!("switch (-1) {{{}default: 7}}", items(N, |i| format!("case {i}:"))),
            "7",
        ),
        ("declarators", format!("var a = 1{}; a", ", a = 7".repeat(N)), "7"),
        ("statements", format!("{}7", "1;".repeat(N)), "7"),
        ("binding", format!("var [{}b] = [3]; b", ",".repeat(N)), ""),
        ("assignment", format!("var a; [a{}] = [7]; a", ",".repeat(N)), "7"),
    ] {
        check(what, &src, expected);
    }
}

#[test]
fn a_chain_of_any_length_compiles() {
    let o = "var o = {f() { return this }}; o.o = o; function g() { return g } ";
    for (what, src, expected) in [
        ("+", format!("1{}", "+1".repeat(N)), "100001"),
        ("strings", format!("(''{}).length", "+'a'".repeat(N)), "100000"),
        ("- and *", format!("1{}", "-1*1".repeat(N)), "-99999"),
        ("&&", format!("1{}", "&&1".repeat(N)), "1"),
        ("||", format!("0{}", "||0".repeat(N)), "0"),
        ("??", format!("null{}??7", "??null".repeat(N)), "7"),
        (".o", format!("{o}o{} === o", ".o".repeat(N)), "true"),
        ("['o']", format!("{o}o{} === o", "['o']".repeat(N)), "true"),
        ("()", format!("{o}g{} === g", "()".repeat(N)), "true"),
        (".f()", format!("{o}o{} === o", ".f()".repeat(N)), "true"),
        ("?.o", format!("{o}o{} === o", "?.o".repeat(N)), "true"),
        ("?.f?.()", format!("{o}o{} === o", "?.f?.()".repeat(N)), "true"),
        ("``", format!("{o}g{} === g", "``".repeat(N)), "true"),
        (
            "new",
            format!("g.g = g; {o}typeof new g{}", ".g".repeat(N)),
            "\"function\"",
        ),
        (
            "else if",
            format!(
                "var x = -1; if (x === -2) 1; {} else 7",
                items(N, |i| format!("else if (x === {i}) 1;"))
            ),
            "7",
        ),
        ("?:", format!("var x = 0; {}7", "x ? 1 : ".repeat(N)), "7"),
    ] {
        check(what, &src, expected);
    }
}

/// The tree of a text that is refused at its end is dropped, as deep as it is.
#[test]
fn a_long_chain_that_ends_in_an_error_is_dropped() {
    for text in [
        "'1' + '+1'.repeat(200000) + '+'",
        "'a' + '.b()'.repeat(200000) + '.'",
        "'if(1);' + 'else if(1);'.repeat(100000) + 'else'",
        "'1?1:'.repeat(200000)",
        "'(' + '1,'.repeat(200000)",
    ] {
        check(
            text,
            &format!("try {{ Function({text}) }} catch (e) {{ e.name }}"),
            "\"SyntaxError\"",
        );
    }
}

#[test]
fn memory_limits_a_wide_text() {
    for text in ["1,".repeat(1 << 20), "1+".repeat(1 << 20)] {
        let r = run(&format!("[{text}1]"), 16 << 20);
        assert!(matches!(r, Outcome::Trap(Trap::OutOfMemory)), "{r:?}");
    }
}
