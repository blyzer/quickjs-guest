//! A deliberately small evaluator. It exists so the M0 harnesses (test262
//! runner, differential runner, benchmarks) have a real engine to drive and so
//! the heap, shapes, atoms, collector and accounting are exercised end to end.
//! M1 replaces it with the real bytecode interpreter; the [`run`] entry point
//! and [`Outcome`] type are the contract the harnesses use and they stay.

mod eval;
mod lex;
mod parse;

use crate::budget::{Budget, Trap};

pub use eval::show_number;

/// Why a program did not run to a value.
#[derive(Debug)]
pub enum Fail {
    Syntax(String),
    Unsupported(String),
    Trap(Trap),
}

impl Fail {
    pub fn syntax(m: impl Into<String>) -> Fail {
        Fail::Syntax(m.into())
    }
    pub fn unsupported(m: impl Into<String>) -> Fail {
        Fail::Unsupported(m.into())
    }
}

impl From<Trap> for Fail {
    fn from(t: Trap) -> Fail {
        Fail::Trap(t)
    }
}

/// Resource limits for one run.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub fuel: u64,
    pub memory: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            fuel: 200_000_000,
            memory: 64 * 1024 * 1024,
        }
    }
}

/// What a run produced. `value` is the completion value rendered like
/// `JSON.stringify` (and `""` for `undefined`), which is what the oracle prints.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Ok {
        value: String,
    },
    /// A thrown error: `name` is the error class, or `Uncaught` for a thrown
    /// non-error value, whose text is in `message`.
    Error {
        name: String,
        message: String,
    },
    SyntaxError {
        message: String,
    },
    /// The program uses something the evaluator does not implement yet.
    Unsupported {
        what: String,
    },
    Trap(Trap),
    /// The module still waits at an `await`, and there is no job left that could end that.
    Pending,
}

#[derive(Debug)]
pub struct Report {
    pub outcome: Outcome,
    pub fuel_used: u64,
    pub mem_peak: u64,
    pub collections: u32,
    pub fingerprint: u64,
    /// Loops and calls (`Budget::turns`).
    pub turns: u64,
}

/// Parse and run `source` as a script under `limits`.
pub fn run(source: &str, limits: Limits) -> Report {
    eval::run(source, Budget::new(limits.fuel, limits.memory))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(src: &str) -> String {
        match run(src, Limits::default()).outcome {
            Outcome::Ok { value } => value,
            other => panic!("{src:?}: {other:?}"),
        }
    }

    fn err_name(src: &str) -> String {
        match run(src, Limits::default()).outcome {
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
        assert_eq!(ok("1 / 0"), "null");
        assert_eq!(ok("-0"), "0");
        assert_eq!(ok("1e21"), "1e+21");
        assert_eq!(ok("0.1 + 0.2"), "0.30000000000000004");
        assert_eq!(ok("'abc'.length"), "3");
        assert_eq!(ok("'abc'[1]"), "\"b\"");
    }

    #[test]
    fn equality_and_logic() {
        assert_eq!(ok("1 === 1"), "true");
        assert_eq!(ok("'1' == 1"), "true");
        assert_eq!(ok("null == undefined"), "true");
        assert_eq!(ok("null === undefined"), "false");
        assert_eq!(ok("0/0 === 0/0"), "false");
        assert_eq!(ok("'a' < 'b'"), "true");
        assert_eq!(ok("'10' < '9'"), "true");
        assert_eq!(ok("10 < '9'"), "false");
        assert_eq!(ok("0 || 'x'"), "\"x\"");
        assert_eq!(ok("1 && 2"), "2");
        assert_eq!(ok("1 ? 'y' : 'n'"), "\"y\"");
        assert_eq!(ok("typeof null"), "\"object\"");
        assert_eq!(ok("typeof nope"), "\"undefined\"");
    }

    #[test]
    fn variables_objects_and_shapes() {
        assert_eq!(ok("var a = 1, b = 2; a + b"), "3");
        assert_eq!(ok("x; var x = 1"), "");
        assert_eq!(ok("var o = {a: 1, b: {c: 'x'}}; o.b.c"), "\"x\"");
        assert_eq!(ok("var o = {}; o.k = 5; o['k'] + 1"), "6");
        assert_eq!(ok("({b: 1, a: 2, 1: 3, 0: 4})"), "{\"0\":4,\"1\":3,\"b\":1,\"a\":2}");
        assert_eq!(ok("({a: undefined, b: 1})"), "{\"b\":1}");
        assert_eq!(ok("var o = {}; o.a = o; 1"), "1");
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
    fn errors() {
        assert_eq!(err_name("nope"), "ReferenceError");
        assert_eq!(err_name("null.a"), "TypeError");
        assert_eq!(err_name("undefined.a = 1"), "TypeError");
        assert_eq!(err_name("1 +"), "SyntaxError");
        assert_eq!(err_name("var 1"), "SyntaxError");
        assert_eq!(err_name("throw\n1"), "SyntaxError");
        assert_eq!(err_name("'use strict'; undeclared = 1"), "ReferenceError");
        assert_eq!(ok("undeclared = 1; undeclared"), "1");
        match run("throw 5", Limits::default()).outcome {
            Outcome::Error { name, message } => {
                assert_eq!(name, "Uncaught");
                assert_eq!(message, "5");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn unsupported_is_not_wrong() {
        for src in [
            "function f() {}",
            "for (;;) {}",
            "[1]",
            "a()",
            "x => 1",
            "`t`",
            "/r/",
            "1n",
            "a++",
            "let q = 1",
        ] {
            match run(src, Limits::default()).outcome {
                Outcome::Unsupported { .. } => {}
                other => panic!("{src:?}: {other:?}"),
            }
        }
    }

    #[test]
    fn fuel_and_memory_limits_trap() {
        let r = run(
            "while (true) {}",
            Limits {
                fuel: 10_000,
                memory: 1 << 20,
            },
        );
        assert_eq!(r.outcome, Outcome::Trap(Trap::OutOfFuel));
        let r = run(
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
    fn deep_nesting_is_a_trap_not_a_crash() {
        let src = format!("{}1{}", "(".repeat(5000), ")".repeat(5000));
        assert_eq!(run(&src, Limits::default()).outcome, Outcome::Trap(Trap::TooDeep));
        let chain = vec!["1"; 5000].join(" + ");
        assert_eq!(run(&chain, Limits::default()).outcome, Outcome::Trap(Trap::TooDeep));
    }

    #[test]
    fn same_program_same_numbers() {
        let src = "var o = {}; var i = 0; while (i < 300) { o['k' + i] = i; o = {n: o}; i = i + 1 } i";
        let a = run(src, Limits::default());
        let b = run(src, Limits::default());
        assert_eq!(a.fuel_used, b.fuel_used);
        assert_eq!(a.mem_peak, b.mem_peak);
        assert_eq!(a.fingerprint, b.fingerprint);
    }
}
