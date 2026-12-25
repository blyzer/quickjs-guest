//! Text a script hands to the engine to parse or compile is paid for as it is read: both limits stop the
//! work in the middle, what was held is given back however it ends, and the price follows the work.

mod stack;

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;
use stack::on_test_stack;

const FUEL: u64 = 1 << 40;
const MEMORY: u64 = 64 << 20;

fn run(src: &str, fuel: u64, memory: u64) -> Report {
    on_test_stack(|| Vm::run(src, Limits { fuel, memory }))
}

fn value(src: &str) -> String {
    value_of(&run(src, FUEL, MEMORY), src)
}

fn value_of(r: &Report, src: &str) -> String {
    match &r.outcome {
        Outcome::Ok { value, .. } => value.clone(),
        other => panic!("{src}: {other:?}"),
    }
}

/// Fuel of `after`, on top of what building its input in `before` costs.
fn fuel(before: &str, after: &str) -> u64 {
    let cost = |src: &str| {
        let r = run(src, FUEL, 1 << 32);
        value_of(&r, src);
        r.fuel_used
    };
    cost(&format!("{before}; {after}; 0")) - cost(&format!("{before}; 0"))
}

#[test]
fn memory_stops_the_parser_in_the_middle() {
    // The text is 10 MB and its tree would be over a gigabyte.
    for end in ["", " + '}'"] {
        let src = format!("var s = '1;'.repeat(5000000){end}; Function(s)");
        let r = run(&src, FUEL, MEMORY);
        assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
        assert!(r.mem_peak <= MEMORY && r.mem_peak > MEMORY / 2, "{}", r.mem_peak);
        // It stopped long before the end, which costs 20 for each of ten million tokens.
        assert!(r.fuel_used < 10_000_000, "{}", r.fuel_used);
    }
}

#[test]
fn fuel_stops_the_parser_and_the_compiler_in_the_middle() {
    let text = "var s = '1;'.repeat(100000); Function(s); 'done'";
    let whole = run(text, FUEL, 1 << 32);
    assert_eq!(value_of(&whole, text), "\"done\"");
    assert!(whole.fuel_used > 1_000_000, "{}", whole.fuel_used);
    for part in 1..20 {
        let limit = whole.fuel_used * part / 20;
        let r = run(text, limit, 1 << 32);
        assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
        // What is spent past the limit is one charge, not the rest of the text.
        assert!(r.fuel_used <= limit + 5_000, "{} of {limit}", r.fuel_used);
    }
}

#[test]
fn limits_cannot_be_caught() {
    for (src, want) in [
        (
            "try { Function('1;'.repeat(5000000)) } catch (e) { 'caught' }",
            Trap::OutOfMemory,
        ),
        (
            "try { RegExp('a'.repeat(5000000)) } catch (e) { 'caught' }",
            Trap::OutOfMemory,
        ),
        (
            "try { JSON.parse('[' + '0,'.repeat(5000000) + '0]') } catch (e) { 'caught' }",
            Trap::OutOfMemory,
        ),
    ] {
        match run(src, FUEL, MEMORY).outcome {
            Outcome::Trap(t) => assert_eq!(t, want, "{src}"),
            other => panic!("{src}: {other:?}"),
        }
    }
}

/// Each way a text can be refused, many times: what one attempt held is there for the next.
#[test]
fn what_a_refused_text_held_is_given_back() {
    for attempt in [
        "Function(s + '}')",
        "Function(s + '\"')",
        "Function(s + '/(/')",
        "Function(s + '(')",
        "Function(s + 'class { #a; #a }')",
        "Function(s + 'break;')",
        "Function(s + '({a(){super()}})')",
        "Function(s + '('.repeat(5000))",
        "Function(s + 'let q; let q')",
        "Function('a = `', s)",
        "RegExp('(' + s)",
        "RegExp(s + '[b-a]')",
        "RegExp('(?<n>a)(?<n>' + s + ')')",
        "RegExp('[' + s + '--[', 'v')",
        "JSON.parse('[' + '0,'.repeat(20000))",
        "JSON.parse('[[0,0,0],[' + '0,'.repeat(20000) + 'x')",
    ] {
        let src = format!(
            "var s = '1;'.repeat(10000), n = 0; for (var i = 0; i < 40; i++) try {{ {attempt} }} catch (e) {{ n += e instanceof SyntaxError || e instanceof RangeError }} n"
        );
        let one = run(&src.replace("i < 40", "i < 1"), FUEL, MEMORY);
        assert_eq!(value_of(&one, &src), "1", "{attempt}");
        // Room for the garbage that waits for a collection, and not for what forty attempts hold.
        let all = run(&src, FUEL, one.mem_peak + (5 << 19));
        assert_eq!(value_of(&all, &src), "40", "{attempt}");
    }
}

#[test]
fn text_nested_too_deeply_is_a_range_error_the_script_can_catch() {
    for text in [
        "'('.repeat(5000)",
        "'{'.repeat(5000)",
        "'['.repeat(100000) + ']'.repeat(100000)",
        "'!'.repeat(100000) + 1",
        "'a=>'.repeat(20000) + 1",
        "'`${'.repeat(20000) + 1 + '}`'.repeat(20000)",
        "'function f(){'.repeat(5000) + '}'.repeat(5000)",
        "'1' + '**1'.repeat(100000)",
    ] {
        assert_eq!(
            value(&format!(
                "try {{ Function({text}); 'compiled' }} catch (e) {{ (e instanceof RangeError) + ' ' + e.message }}"
            )),
            "\"true Maximum call stack size exceeded\"",
            "{text}"
        );
    }
    // The machine goes on as before.
    assert_eq!(
        value("try { Function('('.repeat(5000)) } catch (e) {} Function('a', 'return a + 1')(1)"),
        "2"
    );
}

/// Four times the text costs about four times the fuel.
#[test]
fn the_price_of_a_text_is_in_proportion_to_it() {
    let list = |item: &str, sep: &str| format!("Array.from({{length: n}}, (_, i) => {item}).join('{sep}')");
    for (what, text) in [
        ("tokens", "'1;'.repeat(n)".to_string()),
        ("string constants", list("'\"s' + i + '\"'", ";")),
        (
            "parameters",
            format!("'!function(' + {} + '){{}}'", list("'p' + i", ",")),
        ),
        (
            "parameters with defaults",
            format!("'!function(' + {} + '){{}}'", list("'p' + i + '=1'", ",")),
        ),
        (
            "parameters a mapped arguments object shows",
            format!("'!function(' + {} + '){{ arguments; }}'", list("'p' + i", ",")),
        ),
        (
            "private names",
            format!("'(class {{' + {} + '}})'", list("'#p' + i + ';'", "")),
        ),
        (
            "parentheses that are not arrows",
            "('('.repeat(100) + 1 + ')'.repeat(100) + ';').repeat(n / 50)".into(),
        ),
        ("templates in parentheses", "('(`${`${1}`}`);').repeat(n)".into()),
        ("tagged templates", "'a`b`;'.repeat(n)".into()),
        ("a long string", "'\"' + 'x'.repeat(8 * n) + '\"'".into()),
        ("a long comment", "'/*' + 'x'.repeat(8 * n) + '*/'".into()),
    ] {
        let price = |n: u32| fuel(&format!("var n = {n}, s = {text}"), "Function(s)");
        let (small, large) = (price(1000), price(4000));
        let ratio = large as f64 / small as f64;
        assert!((3.0..=4.5).contains(&ratio), "{what}: {small} then {large}");
    }
}
