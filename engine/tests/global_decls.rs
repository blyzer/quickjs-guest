//! What a script declares in the global scope is checked before any of it is created
//! (GlobalDeclarationInstantiation). `corpus/global-decls.js` compares the rest with QuickJS.

use fabric_engine::budget::Budget;
use fabric_engine::lang::Outcome;
use fabric_engine::vm::Vm;

/// The outcome of each script in turn on one machine: its value, or the name of its error.
fn outcomes(scripts: &[&str]) -> Vec<String> {
    let mut vm = Vm::new(Budget::new(u64::MAX, 1 << 30)).unwrap();
    let run = |s: &&str| match vm.run_source(s) {
        Outcome::Ok { value } => value,
        Outcome::Error { name, .. } => name,
        other => panic!("{s}\n=> {other:?}"),
    };
    scripts.iter().map(run).collect()
}

const NAMES: &str = "[typeof aa, typeof bb, typeof ff, 'bb' in globalThis, 'ff' in globalThis].join()";

#[test]
fn a_script_that_cannot_declare_everything_declares_nothing() {
    for (before, script, error) in [
        ("let zz", "let aa = 1; var bb; function ff() {} var zz", "SyntaxError"),
        (
            "let zz",
            "let aa = 1; var bb; function ff() {} function zz() {}",
            "SyntaxError",
        ),
        (
            "Object.defineProperty(globalThis, 'zz', { value: 1 })",
            "let aa = 1; var bb; function ff() {} let zz",
            "SyntaxError",
        ),
        (
            "Object.defineProperty(globalThis, 'zz', { value: 1 })",
            "let aa = 1; var bb; function ff() {} function zz() {}",
            "TypeError",
        ),
    ] {
        let r = outcomes(&[before, script, NAMES]);
        assert_eq!(r[1], error, "{before}; {script}");
        assert_eq!(
            r[2], "\"undefined,undefined,undefined,false,false\"",
            "{before}; {script}"
        );
    }
}

#[test]
fn a_global_object_that_is_not_extensible_takes_no_new_names() {
    let r = outcomes(&[
        "var there = 1; Object.preventExtensions(globalThis)",
        "let aa = 1; var bb",
        "let aa = 1; function ff() {}",
        NAMES,
        // Those that are there already, and the names that are not properties.
        "let aa = 5; var there; function there() {} [aa, typeof there].join()",
        // Not an error for a function in a block (Annex B.3.2.2): it only sets no variable. QuickJS throws.
        "{ function gg() {} } typeof gg",
    ]);
    assert_eq!(r[1..3], ["TypeError", "TypeError"]);
    assert_eq!(r[3], "\"undefined,undefined,undefined,false,false\"");
    assert_eq!(r[4..], ["\"5,function\"", "\"undefined\""]);
}

#[test]
fn a_function_needs_a_property_it_can_replace() {
    let fixed = |flags: &str| format!("Object.defineProperty(globalThis, 'q', {{ value: 1, {flags} }})");
    for (flags, result) in [
        ("writable: true", "TypeError"),
        ("enumerable: true", "TypeError"),
        ("writable: true, enumerable: true", "\"function,false\""),
        ("configurable: true", "\"function,false\""),
    ] {
        let r = outcomes(&[&fixed(flags), "function q() {} [typeof q, delete globalThis.q].join()"]);
        assert_eq!(r[1], result, "{flags}");
    }
}
