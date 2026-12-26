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
fn the_v_flag_works_through_the_object_api() {
    for (src, expect) in [
        ("/[\\p{L}--x]/v.test('x')", "false"),
        ("new RegExp('[\\\\q{ab|c}]', 'v').exec('zab')[0]", "\"ab\""),
        ("'a1b2'.replace(/[\\d--[2]]/gv, '#')", "\"a#b2\""),
        ("/\\p{RGI_Emoji}/v.exec('x\\u{1F44D}\\u{1F3FD}')[0].length", "4"),
        ("[...'\\u{1F600}a'.matchAll(/./gv)].length", "2"),
        ("/x/v.flags + /x/v.unicodeSets + /x/u.unicodeSets", "\"vtruefalse\""),
    ] {
        match run_with(src, Limits::default()).outcome {
            Outcome::Ok { value } => assert_eq!(value, expect, "{src}"),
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

#[test]
fn escape_follows_the_specification_where_quickjs_escapes_more() {
    // `EncodeForRegExpEscape` leaves a code point alone unless it is a syntax character, a
    // punctuator, white space, a line terminator or a lone surrogate. QuickJS 0.18 also escapes
    // letters outside ASCII and each half of a surrogate pair; test262 expects the specification.
    assert_eq!(ok("RegExp.escape('\\u00e9\\u4e2d')"), "\"\u{e9}\u{4e2d}\"");
    assert_eq!(ok("RegExp.escape('\\ud83d\\ude00')"), "\"\u{1F600}\"");
    assert_eq!(ok("RegExp.escape('a\\ud83d\\ude00')"), "\"\\\\x61\u{1F600}\"");
    assert_eq!(ok("RegExp.escape('\\ud83d')"), "\"\\\\ud83d\"");
    assert_eq!(ok("RegExp.escape('\\ude00x')"), "\"\\\\ude00x\"");
}

#[test]
fn escape_output_is_a_valid_pattern_that_matches_the_text_literally() {
    assert_eq!(
        ok("var s = '1-2 \\ud83d\\ude00,/a.b*c'; new RegExp('^' + RegExp.escape(s) + '$', 'u').test(s)"),
        "true"
    );
    assert_eq!(ok("RegExp.escape('')"), "\"\"");
}

#[test]
fn modifiers_keep_the_flags_of_the_pattern_outside_the_group() {
    // The `i`, `m` and `s` a group changes are put back after it, in every direction.
    assert_eq!(ok("/(?i:a)b/.test('AB')"), "false");
    assert_eq!(ok("/a(?-i:b)c/i.test('AbC')"), "true");
    assert_eq!(ok("/a(?-i:b)c/i.test('ABC')"), "false");
    assert_eq!(ok("/(?m:^a)^b/.test('a\\nb')"), "false");
}

#[test]
fn two_groups_with_one_name_must_be_in_different_alternatives() {
    assert_eq!(ok("new RegExp('(?<a>x)|(?<a>y)') instanceof RegExp"), "true");
    for bad in ["(?<a>x)(?<a>y)", "(?<a>x(?<a>y))", "(?<a>x)|(?<a>y)(?<a>z)"] {
        assert_eq!(
            ok(&format!("try {{ new RegExp('{bad}'); 'ok' }} catch (e) {{ e.name }}")),
            "\"SyntaxError\"",
            "{bad}"
        );
    }
}

fn fuel_of(src: &str) -> u64 {
    let limits = Limits {
        fuel: 1 << 40,
        memory: 1 << 30,
    };
    let r = run_with(src, limits);
    assert!(matches!(r.outcome, Outcome::Ok { .. }), "{src}: {:?}", r.outcome);
    r.fuel_used
}

/// Each run sets the counters of the whole pattern to zero, whatever it gets to.
#[test]
fn the_counters_of_a_pattern_are_paid_for_by_each_run() {
    let cost = |loops: u32| {
        let src = |runs: u32| {
            format!("var r = new RegExp('^x' + '(?:ab?){{2,100}}'.repeat({loops})); for (var i = 0; i < {runs}; i++) r.test('y')")
        };
        (fuel_of(&src(300)) - fuel_of(&src(100))) / 200
    };
    // Two counters for each loop.
    let (small, large) = (cost(10), cost(10_000));
    assert!(large >= small + 19_900 / 16, "{small} {large}");
}

/// What a lookaround leaves behind is looked at again by each one around it.
#[test]
fn lookarounds_around_each_other_pay_for_what_they_look_at() {
    let cost = |depth: usize| {
        let (open, close) = ("(?=".repeat(depth), ")".repeat(depth));
        let src = |n: u32| format!("var s = 'a'.repeat({n}); /^{open}(?:a|(b))*{close}x/.test(s)");
        fuel_of(&src(60_000)) - fuel_of(&src(20_000))
    };
    let (one, many) = (cost(1), cost(101));
    assert!(many >= one + 100 * 40_000 / 16, "{one} {many}");
}

/// One instruction of the matcher can take many steps: the limit sees all of them at the next one.
#[test]
fn a_run_with_little_fuel_stops_soon_after_it_is_gone() {
    for src in [
        "var r = new RegExp('b' + '()'.repeat(100000) + 'x'); r.test('a'.repeat(200000))",
        "/^(a+)(?:\\1|b)*c/.test('a'.repeat(20000))",
    ] {
        let limits = Limits {
            fuel: 20_000_000,
            memory: 1 << 28,
        };
        let r = run_with(src, limits);
        assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
        assert!(r.fuel_used < limits.fuel + 100_000, "{src}: {}", r.fuel_used);
    }
}
