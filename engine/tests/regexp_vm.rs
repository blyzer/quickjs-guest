//! `RegExp` in the interpreter: where the object model deliberately differs from QuickJS, and the
//! resource behaviour a differential run cannot judge. Everything else about it is compared with
//! QuickJS in `corpus/regexp.js`.

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;

fn run_with(src: &str, limits: Limits) -> Report {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || Vm::run(&src, limits))
        .unwrap()
        .join()
        .unwrap()
}

fn ok(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Ok { value } => value,
        other => panic!("{src:?}: {other:?}"),
    }
}

#[test]
fn source_escapes_line_terminators_as_the_specification_asks() {
    // QuickJS leaves U+2028, U+2029 and a backslash-newline raw; test262 (and the specification's
    // EscapeRegExpPattern) require that a line terminator never appears in `source`.
    assert_eq!(ok("new RegExp('\\u2028\\u2029').source"), "\"\\\\u2028\\\\u2029\"");
    assert_eq!(ok("new RegExp('\\\\\\n').source"), "\"\\\\n\"");
    assert_eq!(ok("new RegExp('\\n').source"), "\"\\\\n\"");
    assert_eq!(ok("new RegExp('a/b').source"), "\"a\\\\/b\"");
    assert_eq!(ok("new RegExp('[/]').source"), "\"[/]\"");
    assert_eq!(ok("new RegExp('').source"), "\"(?:)\"");
}

#[test]
fn a_flags_override_that_never_advances_is_stopped_by_the_budget() {
    // `flags` says g but the regexp is not global, so `match` never moves past the first match.
    // The specification loops forever; here the memory (or fuel) limit ends it.
    let r = run_with(
        "var r = /a/; Object.defineProperty(r, 'flags', {value: 'g'}); 'aaa'.match(r)",
        Limits {
            fuel: 50_000_000,
            memory: 8_000_000,
        },
    );
    assert!(
        matches!(
            r.outcome,
            Outcome::Trap(Trap::OutOfMemory) | Outcome::Trap(Trap::OutOfFuel)
        ),
        "{:?}",
        r.outcome
    );
}

#[test]
fn a_pattern_that_backtracks_without_end_runs_out_of_fuel_with_a_fixed_count() {
    let limits = Limits {
        fuel: 1_000_000,
        memory: 16_000_000,
    };
    let a = run_with("/(a+)+$/.test('aaaaaaaaaaaaaaaaaaaaaaaaaaaa!')", limits);
    let b = run_with("/(a+)+$/.test('aaaaaaaaaaaaaaaaaaaaaaaaaaaa!')", limits);
    assert!(matches!(a.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", a.outcome);
    assert_eq!(a.fuel_used, b.fuel_used);
}

#[test]
fn a_regular_expression_literal_is_a_new_object_each_time_it_is_evaluated() {
    assert_eq!(
        ok("var out = []; for (var i = 0; i < 2; i++) out.push(/a/g); out[0] === out[1]"),
        "false"
    );
}

#[test]
fn program_memory_is_charged_and_comes_back() {
    // Compiling a pattern costs the budget its program size, and a collected regexp returns it.
    let limits = Limits {
        fuel: u64::MAX,
        memory: 3_000_000,
    };
    let r = run_with(
        "var n = 0; for (var i = 0; i < 3000; i++) { var r = new RegExp('(a|b)+' + (i % 7) + '[a-z]{3,9}x'); n += r.source.length > 0 ? 1 : 0; } n",
        limits,
    );
    match r.outcome {
        Outcome::Ok { value } => assert_eq!(value, "3000"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn unsupported_regexp_features_are_reported_and_never_guessed() {
    for src in ["/x/v", "new RegExp('x', 'v')", "/\\p{Script=Greek}/u"] {
        match run_with(src, Limits::default()).outcome {
            Outcome::Unsupported { .. } => {}
            other => panic!("{src:?}: {other:?}"),
        }
    }
}

#[test]
fn an_invalid_literal_is_an_early_error_and_nothing_runs() {
    for src in [
        "var ran = 1; /(/",
        "var ran = 1; /a/gg",
        "var ran = 1; /a/x",
        "var ran = 1; /(?<n>a)(?<n>b)/",
        "var ran = 1; /[b-a]/",
        "var ran = 1; /\\u{110000}/u",
    ] {
        match run_with(src, Limits::default()).outcome {
            Outcome::SyntaxError { .. } => {}
            other => panic!("{src:?}: {other:?}"),
        }
    }
    // The early error stops the whole script: a statement before the bad literal never runs.
    let r = run_with("print('ran'); /(/", Limits::default());
    assert!(matches!(r.outcome, Outcome::SyntaxError { .. }), "{:?}", r.outcome);
}

#[test]
fn compiled_literals_are_counted_when_the_script_loads() {
    // The programs of a script's regexp literals live as long as its code, so they count against
    // the memory limit when it loads: a script of many literals cannot hide their cost.
    let src: String = (0..3000)
        .map(|i| format!("var r{i} = /(a|b)+x{i}[a-z]{{3,9}}(?:c|d)*/;\n"))
        .collect();
    let tight = run_with(
        &src,
        Limits {
            fuel: u64::MAX,
            memory: 1_000_000,
        },
    );
    assert!(
        matches!(tight.outcome, Outcome::Trap(Trap::OutOfMemory)),
        "{:?}",
        tight.outcome
    );
    let roomy = run_with(
        &(src + "r2999.source.length"),
        Limits {
            fuel: u64::MAX,
            memory: 64_000_000,
        },
    );
    match roomy.outcome {
        Outcome::Ok { value } => assert_eq!(value, "29"),
        other => panic!("{other:?}"),
    }
}
