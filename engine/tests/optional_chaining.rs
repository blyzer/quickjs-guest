//! Optional chaining and tagged templates: the early errors (the differential corpus cannot test
//! them, since it has no `eval`), the per-site template object, and the memory and fuel limits.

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

/// A program that must be rejected while it is parsed, with a `SyntaxError` and not `Unsupported`.
fn syntax_error(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::SyntaxError { message, .. } => message,
        other => panic!("{src:?} should be a syntax error: {other:?}"),
    }
}

#[test]
fn a_chain_is_not_an_assignment_target() {
    for src in [
        "var a = {}; a?.b = 1",
        "var a = {}; a?.b += 1",
        "var a = {}; a?.b ||= 1",
        "var a = {}; a?.[0] = 1",
        "var a = {}; a?.b.c = 1",
        "var a = {}; a?.b++",
        "var a = {}; --a?.b",
        "var a = {}; for (a?.b in {}) ;",
        "var a = {}; for (a?.b of []) ;",
        "var a = {}; [a?.b] = [1]",
        "var a = {}; ({x: a?.b} = {})",
        "var a = {}; a?.b()  = 1",
    ] {
        syntax_error(src);
    }
}

#[test]
fn a_chain_cannot_be_new_or_have_a_template() {
    for src in [
        "var a = {}; new a?.b()",
        "var a = {}; new a?.()",
        "var a = {}; new a.b?.c()",
        "var a = {}; a?.`x`",
        "var a = {}; a?.b`x`",
        "var a = {}; a?.b()`x`",
        "var a = {}; a?.[0]`x`",
        "var a = {}; a?.b.c`x`",
    ] {
        syntax_error(src);
    }
}

#[test]
fn super_cannot_start_a_chain() {
    syntax_error("class A { m() { super?.x; } }");
    syntax_error("class A { constructor() { super?.(); } }");
}

#[test]
fn a_question_dot_before_a_digit_is_still_a_conditional() {
    assert_eq!(ok("var a = 1; a?.5:2"), "0.5");
    assert_eq!(ok("var a = 0; a?.5:2"), "2");
    assert_eq!(ok("var o = {x: 1}; true?.5:o"), "0.5");
}

#[test]
fn a_chain_in_parentheses_ends_there() {
    assert_eq!(
        ok("var u; try { (u?.a).b; 'no' } catch (e) { e.name }"),
        "\"TypeError\""
    );
    assert_eq!(ok("var u; u?.a.b"), "");
}

#[test]
fn an_invalid_escape_is_an_error_untagged_and_undefined_tagged() {
    syntax_error("`\\u`");
    syntax_error("`\\xz`");
    syntax_error("`\\1`");
    syntax_error("var a = 1; `a${a}\\u{110000}`");
    assert_eq!(
        ok("function t(s) { return s[0] === undefined && s.raw[0] === '\\\\u'; } t`\\u`"),
        "true"
    );
    assert_eq!(
        ok(
            "function t(s) { return s[0] === undefined && s[1] === undefined && s.raw[1] === '\\\\xz'; } \
            t`\\1${0}\\xz`"
        ),
        "true"
    );
}

#[test]
fn a_template_that_never_ends_is_a_syntax_error_after_any_tag() {
    syntax_error("var t; t`abc");
    syntax_error("var t; t`abc${1");
    syntax_error("var t; t.u`abc");
}

#[test]
fn the_template_object_is_one_per_site() {
    // The same site evaluated twice is one object; two sites with the same text are two.
    assert_eq!(
        ok("function t(s) { return s; } function f() { return t`x`; } \
            [f() === f(), t`x` === t`x`].join()"),
        "\"true,false\""
    );
}

#[test]
fn a_template_survives_collections_while_it_is_cached() {
    // The cache is a root: the object is still the same one after the heap churned.
    let src = "function t(s) { return s; } function site() { return t`k${1}`; } \
               var a = site(); var junk = []; \
               for (var i = 0; i < 6000; i++) { junk.push({i: i, s: 'x' + i}); if (i % 7 == 0) junk = []; } \
               a === site() && a[0] === 'k' && a.raw[1] === '' && Object.isFrozen(a)";
    assert_eq!(ok(src), "true");
}

#[test]
fn a_site_allocates_its_template_once_not_per_evaluation() {
    // Keeping what every evaluation returned alive: with one object per site the peak memory
    // barely depends on the count, with one per evaluation it grows by a template (an array, its
    // `raw` array and the strings) each time.
    let peak = |n: u32| {
        let src = format!(
            "function t(s) {{ return s; }} var keep = []; \
             for (var i = 0; i < {n}; i++) keep.push(t`a${{i}}b`); keep.length"
        );
        let r = run_with(&src, Limits::default());
        assert!(matches!(r.outcome, Outcome::Ok { .. }), "{:?}", r.outcome);
        r.mem_peak
    };
    let (small, large) = (peak(100), peak(10_000));
    // 10,000 references are 16 bytes each; a template per evaluation would be at least 1 MB more.
    assert!(large - small < 400_000, "peak memory grew from {small} to {large}");
}

#[test]
fn a_site_that_is_never_reached_makes_no_template() {
    // The padding is made at run time, so the peak is there and not in the compiler.
    let peak = |dead: &str| {
        let src = format!("function t(s) {{ return s; }} {dead} 'x'.repeat(100000).length");
        run_with(&src, Limits::default()).mem_peak
    };
    let (base, site) = (peak(""), peak("if (false) t`x${1}y`;"));
    // The only difference is the code and the strings of the dead site.
    assert!(site - base < 2000, "{base} -> {site}");
}

#[test]
fn a_long_chain_works_and_a_very_long_one_stops_cleanly() {
    // Each `?.` adds two levels of nesting, so a chain reaches the nesting limit at about half
    // the length of a plain member chain. It stops with a trap, not a crash.
    let ok_len = format!("var o = {{}}; o.a = o; o{}.a === o", "?.a".repeat(400));
    assert_eq!(ok(&ok_len), "true");
    let none = format!("var u; u{}", "?.a".repeat(400));
    assert_eq!(ok(&none), "");
    let too_long = format!("var o = {{}}; o{}", "?.a".repeat(5000));
    match run_with(&too_long, Limits::default()).outcome {
        Outcome::Trap(Trap::TooDeep) => {}
        other => panic!("{other:?}"),
    }
    // Nested chains inside each other work to a depth and then stop with the same trap.
    let nest = |n: usize| format!("{}1{}", "(null?.a ?? ".repeat(n), ")".repeat(n));
    assert_eq!(ok(&nest(200)), "1");
    match run_with(&nest(3000), Limits::default()).outcome {
        Outcome::Trap(Trap::TooDeep) => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_parenthesized_chain_under_an_optional_call_keeps_this() {
    // `(a?.b)?.()` calls `b` with `this` set to `a`, as `(a?.b)()` and `a.b?.()` do.
    let src = "var a = {b() { return this._b; }, _b: {c: 42}}; \
               [(a?.b)().c, (a.b)?.().c, (a?.b)?.().c, ((a?.b))?.().c].join()";
    assert_eq!(ok(src), "\"42,42,42,42\"");
}
