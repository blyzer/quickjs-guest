//! `Number`, `Boolean`, `Math` and the global numeric functions.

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

fn err(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Error { name, .. } => name,
        Outcome::Unsupported { what } => format!("Unsupported: {what}"),
        other => panic!("{src:?}: {other:?}"),
    }
}

#[test]
fn number_formatting_uses_the_exact_binary_value() {
    assert_eq!(ok("(1.005).toFixed(2)"), "\"1.00\"");
    assert_eq!(ok("(0.1).toFixed(20)"), "\"0.10000000000000000555\"");
    assert_eq!(ok("(123456789012345680000).toFixed(2)"), "\"123456789012345683968.00\"");
    assert_eq!(ok("(1e21).toFixed(2)"), "\"1e+21\"");
    assert_eq!(ok("(25).toPrecision(1)"), "\"3e+1\"");
    assert_eq!(ok("(5e-324).toExponential()"), "\"5e-324\"");
    assert_eq!(ok("(1.7976931348623157e308).toExponential(5)"), "\"1.79769e+308\"");
}

#[test]
fn digit_arguments_are_range_checked_before_the_work() {
    for src in [
        "(1).toFixed(101)",
        "(1).toFixed(-1)",
        "(1).toFixed(Infinity)",
        "(1).toExponential(101)",
        "(1).toPrecision(0)",
        "(1).toPrecision(101)",
        "(1).toString(1)",
        "(1).toString(37)",
    ] {
        assert_eq!(err(src), "RangeError", "{src}");
    }
    // Non-finite receivers print as themselves whatever the digits.
    assert_eq!(ok("NaN.toExponential(1000)"), "\"NaN\"");
    assert_eq!(ok("Infinity.toPrecision(500)"), "\"Infinity\"");
}

#[test]
fn wrapper_objects_and_this_checks() {
    assert_eq!(
        ok("var n = new Number(7); [typeof n, n + 1, n.valueOf()]"),
        "[\"object\",8,7]"
    );
    assert_eq!(ok("Number.prototype.valueOf()"), "0");
    assert_eq!(ok("Boolean.prototype.valueOf()"), "false");
    assert_eq!(ok("new Boolean(false) ? 1 : 2"), "1");
    for src in [
        "Number.prototype.toFixed.call('1')",
        "Number.prototype.valueOf.call({})",
        "Boolean.prototype.toString.call(1)",
    ] {
        assert_eq!(err(src), "TypeError", "{src}");
    }
}

#[test]
fn parse_functions_are_shared_between_global_and_number() {
    assert_eq!(
        ok("Number.parseFloat === parseFloat && Number.parseInt === parseInt"),
        "true"
    );
    assert_eq!(
        ok("[parseInt('0x1f'), parseInt('12px'), parseFloat('1.5e2x'), parseInt('9', 8)]"),
        "[31,12,150,null]"
    );
}

#[test]
fn math_is_exact_where_it_can_be_and_follows_the_special_cases() {
    assert_eq!(
        ok("[Math.max(), Math.min(), Math.max(0, -0), 1 / Math.min(0, -0)]"),
        "[null,null,0,null]"
    );
    assert_eq!(
        ok("Math.round(0.49999999999999994) + ',' + Math.round(-0.5) + ',' + Math.round(2.5)"),
        "\"0,0,3\""
    );
    assert_eq!(
        ok("[1 ** Infinity, Math.pow(NaN, 0), (-1) ** Infinity]"),
        "[null,1,null]"
    );
    assert_eq!(ok("Math.hypot(1e200, 1e200) > 1e200"), "true");
    assert_eq!(
        ok("Math.imul(0xffffffff, 5) + ',' + Math.clz32(1) + ',' + Math.fround(16777217)"),
        "\"-5,31,16777216\""
    );
}

#[test]
fn math_random_is_a_reproducible_stream() {
    let a = ok("var s = []; var i = 0; while (i < 5) { s.push(Math.random()); i = i + 1; } s.join()");
    let b = ok("var s = []; var i = 0; while (i < 5) { s.push(Math.random()); i = i + 1; } s.join()");
    assert_eq!(a, b, "the same program draws the same numbers");
    assert!(ok("var r = Math.random(); r >= 0 && r < 1") == "true");
}

#[test]
fn math_and_formatting_are_deterministic() {
    let src = "var s = 0; var i = 1; var out = []; \
               while (i <= 60) { s = s + Math.sin(i) * Math.exp(i / 30) + Math.pow(i, 0.37) + Math.atan2(i, 7); \
                                 out.push(s.toFixed(10)); i = i + 1; } out.join()";
    let a = run_with(src, Limits::default());
    let b = run_with(src, Limits::default());
    assert_eq!(a.fingerprint, b.fingerprint);
    assert_eq!(a.fuel_used, b.fuel_used);
    assert_eq!(a.mem_peak, b.mem_peak);
}

#[test]
fn number_prototype_has_a_constructor_and_array_from_does_not_build_a_wrapper() {
    // `Number.prototype.constructor` makes `Number` reachable from a primitive; `Array.from` called with a
    // non-array constructor must construct that constructor with no arguments, not with a length.
    assert_eq!(ok("Number.prototype.constructor === Number"), "true");
    assert_eq!(ok("(5).constructor === Number"), "true");
    assert_eq!(
        ok("var r = Array.from.call(Object, []); Object.prototype.toString.call(r)"),
        "\"[object Object]\""
    );
    assert_eq!(ok("Array.from.call(Object, []) instanceof Number"), "false");
}

/// Of two shortest texts that are equally near, the one with an even last digit, everywhere.
#[test]
fn a_tie_between_shortest_digits_goes_to_the_even_one() {
    for (x, plain, exponential) in [
        ("2 ** -25", "2.9802322387695312e-8", "2.9802322387695312e-8"),
        ("1000000000000000.2", "1000000000000000.2", "1.0000000000000002e+15"),
        ("547727.9711914062", "547727.9711914062", "5.477279711914062e+5"),
        // No ties from 2^53 on; these end in an odd digit.
        ("9007199254740993e1", "90071992547409940", "9.007199254740994e+16"),
        (
            "1.2345678901234567e200",
            "1.2345678901234567e+200",
            "1.2345678901234567e+200",
        ),
    ] {
        assert_eq!(ok(&format!("String({x})")), format!("\"{plain}\""));
        assert_eq!(ok(&format!("({x}).toExponential()")), format!("\"{exponential}\""));
    }
}

/// Digits in a radix come several at a time from the exact value, whatever it is.
#[test]
fn digits_in_a_radix_are_those_of_the_exact_integer() {
    let wrong = "var bad = []; for (const x of [2 ** 53, 2 ** 53 + 2, 1e22, 123456789012345678901234567890, 2 ** 64, 36 ** 40, \
                 7 ** 77, 10 ** 100, 2 ** 1023, Number.MAX_VALUE, 3 * 2 ** 500]) for (let r = 2; r <= 36; r++) if (r != 10) \
                 if ((-x).toString(r) !== '-' + BigInt(x).toString(r)) bad.push([x, r]); bad.join()";
    assert_eq!(ok(wrong), "\"\"");
}
