//! `BigInt`: literals, operators, conversions, limits and GC safety.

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

fn err(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Error { name, .. } => name,
        Outcome::Unsupported { what } => format!("Unsupported: {what}"),
        other => panic!("{src:?}: {other:?}"),
    }
}

#[test]
fn arithmetic_matches_exact_integers() {
    assert_eq!(ok("String(2n ** 100n)"), "\"1267650600228229401496703205376\"");
    assert_eq!(ok("String(-(2n ** 64n) / 3n)"), "\"-6148914691236517205\"");
    assert_eq!(ok("String(-7n % 3n) + String(7n % -3n)"), "\"-11\"");
    assert_eq!(ok("String((1n << 200n) - 1n >> 190n)"), "\"1023\"");
    assert_eq!(ok("String(-5n >> 1n)"), "\"-3\"");
    assert_eq!(
        ok("String(~0n) + String(-1n & 0xffn) + String(-8n | 3n) + String(5n ^ -2n)"),
        "\"-1255-5-5\""
    );
}

#[test]
fn comparisons_are_exact_across_types() {
    // QuickJS 0.18 gets the negative-number cases wrong; these are the exact answers.
    assert_eq!(
        ok("[-5n < -3, -3n < -5, -5n < -3.5, -3 < -5n, -5 < -3n, -3n > -5, -5n <= -3, -5n < -4294967296, -4294967296n < -5].join()"),
        "\"true,false,true,false,true,true,true,false,true\""
    );
    assert_eq!(ok("-(2n ** 1024n) < -Number.MAX_VALUE"), "true");
    assert_eq!(ok("2n ** 1024n > Number.MAX_VALUE"), "true");
    assert_eq!(ok("1n < NaN || 1n > NaN || 1n == NaN"), "false");
    assert_eq!(
        ok("[1n == 1, 1n === 1, 1n == '1', 2n ** 53n == 2 ** 53, 2n ** 53n + 1n == 2 ** 53].join()"),
        "\"true,false,true,true,false\""
    );
    assert_eq!(
        ok("[0n == '', 1n == 'x', 10n < '9', 10n > '9a'].join()"),
        "\"true,false,false,false\""
    );
}

#[test]
fn conversions_and_errors() {
    assert_eq!(ok("typeof 1n + typeof Object(1n)"), "\"bigintobject\"");
    assert_eq!(ok("String(BigInt('  0x1f ')) + BigInt(true) + BigInt('')"), "\"3110\"");
    assert_eq!(ok("String(Number(2n ** 64n + 1n))"), "\"18446744073709552000\"");
    assert_eq!(err("1n + 1"), "TypeError");
    assert_eq!(err("+1n"), "TypeError");
    assert_eq!(err("1n >>> 1n"), "TypeError");
    assert_eq!(err("1n / 0n"), "RangeError");
    assert_eq!(err("2n ** -1n"), "RangeError");
    assert_eq!(err("BigInt(1.5)"), "RangeError");
    assert_eq!(err("BigInt('1.5')"), "SyntaxError");
    assert_eq!(err("BigInt('0x-1')"), "SyntaxError");
    assert_eq!(err("new BigInt(1)"), "TypeError");
    assert_eq!(err("Math.abs(1n)"), "TypeError");
    assert_eq!(err("JSON.stringify(1n)"), "TypeError");
    assert_eq!(err("Symbol() + 1n"), "TypeError");
}

#[test]
fn builtins() {
    assert_eq!(
        ok("String(BigInt.asIntN(8, 255n)) + BigInt.asUintN(8, -1n)"),
        "\"-1255\""
    );
    assert_eq!(ok("(255n).toString(16) + (-255n).toString(2)"), "\"ff-11111111\"");
    assert_eq!(
        ok("Object.prototype.toString.call(1n) + BigInt.prototype[Symbol.toStringTag]"),
        "\"[object BigInt]BigInt\""
    );
    assert_eq!(ok("(10n).toLocaleString()"), "\"10\"");
    assert_eq!(
        ok("new Set([1n, 1n, 2n]).size + ',' + new Map([[1n, 'a']]).get(1n)"),
        "\"2,a\""
    );
}

#[test]
fn a_huge_result_is_bounded_by_fuel_and_by_size() {
    // Too large is a RangeError, not a trap.
    assert_eq!(err("1n << 1048577n"), "RangeError");
    assert_eq!(err("2n ** 2000000n"), "RangeError");
    // A large but legal result costs fuel in proportion to its size.
    let small = run_with("var x = 1n << 100n; x * x", Limits::default()).fuel_used;
    let big = run_with("var x = 1n << 400000n; x * x", Limits::default()).fuel_used;
    assert!(big > small * 100, "{big} vs {small}");
    let tight = Limits {
        fuel: 200_000,
        memory: 64 << 20,
    };
    assert_eq!(
        run_with("var x = 3n ** 600000n; x * x", tight).outcome,
        Outcome::Trap(Trap::OutOfFuel)
    );
}

#[test]
fn an_operand_stays_alive_while_user_code_runs_during_a_conversion() {
    // The left operand's valueOf allocates enough to force collections while the right
    // operand has already been popped. Both must survive.
    let src = "
        var junk = [];
        var left = { valueOf: function () { for (var i = 0; i < 4000; i++) junk = [{ i: i }, 'x' + i]; return 2n; } };
        var right = { valueOf: function () { for (var i = 0; i < 4000; i++) junk = [{ i: i }]; return 3n; } };
        String(left * right) + String(left ** right) + String(left < right) + String(left == right);
    ";
    assert_eq!(ok(src), "\"68truefalse\"");
    let src = "
        var junk = [];
        var o = { valueOf: function () { for (var i = 0; i < 4000; i++) junk = [{ i: i }, 'y' + i]; return 1; } };
        var r = { a: 1 };
        ('a' in r) + ',' + (o instanceof Object) + ',' + ((o + 1) + (o - 1) + (o * 5) + (o | 2));
    ";
    assert_eq!(ok(src), "\"true,true,10\"");
}

#[test]
fn a_bigint_survives_a_collection() {
    let src = "
        var keep = []; for (var i = 0; i < 50; i++) keep.push(2n ** BigInt(100 + i));
        var junk = []; for (var j = 0; j < 20000; j++) junk = [j, 'a' + j, { k: j }];
        var s = 0n; for (var i = 0; i < 50; i++) s += keep[i] >> BigInt(100 + i);
        String(s)
    ";
    assert_eq!(ok(src), "\"50\"");
}

#[test]
fn printing_costs_fuel_by_radix() {
    // A power of two is one pass over the bits; any other radix divides the whole number once
    // per chunk of digits, which is quadratic, and is charged that way.
    let hex = run_with("var x = (1n << 400000n) - 1n; x.toString(16).length", Limits::default()).fuel_used;
    let dec = run_with("var x = (1n << 400000n) - 1n; x.toString(10).length", Limits::default()).fuel_used;
    assert!(hex < 200_000, "{hex}");
    assert!(dec > hex * 100, "{dec} vs {hex}");
    // The largest value in decimal does not fit the default budget; in hex it is nearly free.
    assert_eq!(
        run_with(
            "var x = (1n << 1048575n) - 1n; x.toString(10).length",
            Limits::default()
        )
        .outcome,
        Outcome::Trap(Trap::OutOfFuel)
    );
    assert_eq!(ok("((1n << 1048575n) - 1n).toString(16).length"), "262144");
}

#[test]
fn power_of_two_radices_print_the_same_digits_as_division_would() {
    let bits = format!("{:b}", (1u128 << 70) - 5);
    assert_eq!(ok("(-(2n ** 70n) + 5n).toString(2)"), format!("\"-{bits}\""));
    assert_eq!(ok("(2n ** 64n - 1n).toString(8)"), "\"1777777777777777777777\"");
    assert_eq!(
        ok("(0xdeadbeefcafebabe1234n).toString(32)"),
        format!("\"{}\"", radix32(0xdeadbeefcafebabe1234u128))
    );
    assert_eq!(
        ok("[(0n).toString(2), (1n).toString(4), (-1n).toString(16), (31n).toString(32), (32n).toString(32)].join()"),
        "\"0,1,-1,v,10\""
    );
}

fn radix32(mut n: u128) -> String {
    let digits = b"0123456789abcdefghijklmnopqrstuv";
    let mut out = Vec::new();
    while n > 0 {
        out.push(digits[(n % 32) as usize]);
        n /= 32;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}
