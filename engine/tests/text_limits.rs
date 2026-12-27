//! Text a script hands to the engine to parse or compile is paid for as it is read: both limits stop the
//! work in the middle, what was held is given back however it ends, and the price follows the work.

mod stack;

use std::time::{Duration, Instant};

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
        ("variables", list("'var v' + i", ";")),
        (
            "variables in a block",
            format!("'{{ let a;' + {} + '}}'", list("'var v' + i", ";")),
        ),
        ("variables and constants", list("'let a' + i + '; var b' + i", ";")),
        ("a long string", "'\"' + 'x'.repeat(8 * n) + '\"'".into()),
        ("a long comment", "'/*' + 'x'.repeat(8 * n) + '*/'".into()),
    ] {
        let price = |n: u32| fuel(&format!("var n = {n}, s = {text}"), "Function(s)");
        let (small, large) = (price(1000), price(4000));
        let ratio = large as f64 / small as f64;
        assert!((3.0..=4.5).contains(&ratio), "{what}: {small} then {large}");
    }
}

/// Each block walks everything inside it for the variables declared there, so each pays for it.
#[test]
fn every_block_around_a_variable_is_paid_for() {
    for (open, close) in [
        ("{ let a;", "}"),
        ("for (let a;;) {", "}"),
        ("for (let a of []) {", "}"),
        ("switch (1) { case 1: let a;", "}"),
        ("try {} catch ([a]) {", "}"),
    ] {
        let price = |levels: u32| {
            fuel(
                &format!("var s = '{open}'.repeat({levels}) + 'var b;'.repeat(1000) + '{close}'.repeat({levels})"),
                "Function(s)",
            )
        };
        let (few, many) = (price(10), price(60));
        assert!(many - few >= 50 * 2000, "{open}: {few} then {many}");
    }
}

/// The work a text makes takes about as long as its price says, whatever its names are.
#[test]
fn the_time_a_text_takes_is_in_proportion_to_its_price() {
    let time = |src: &str| {
        let start = Instant::now();
        let r = run(src, FUEL, 1 << 32);
        value_of(&r, src);
        start.elapsed() / (r.fuel_used / 1000) as u32
    };
    let list = |n: u32, item: &str| format!("Array.from({{length: {n}}}, (_, i) => {item}).join('')");
    let many = list(8000, "'var b' + i + ';'");
    let long = "'q'.repeat(3000)";
    let many_scopes = list(
        250,
        "'{let ' + Array.from({length: 100}, (_, j) => 'v' + i + '_' + j) + ';'",
    );
    let texts = [
        ("variables", many.clone()),
        (
            "jumps out of many finally",
            "'for (;;) {' + 'try {'.repeat(400) + 'break;'.repeat(5000) + '} finally {}'.repeat(400) + '}'".into(),
        ),
        (
            "a pattern",
            format!("'var {{' + {} + '}} = 1'", list(8000, "'a' + i + ','")),
        ),
        (
            "variables in blocks",
            format!("'{{ let a;'.repeat(50) + {many} + '}}'.repeat(50)"),
        ),
        (
            "a long variable in blocks",
            "'{ let a;'.repeat(400) + 'var ' + 'q'.repeat(1e6) + '}'.repeat(400)".into(),
        ),
        (
            "a long name used in blocks with functions",
            "'{ function f() {} '.repeat(300) + '() => ' + 'q'.repeat(1e6) + '}'.repeat(300)".into(),
        ),
        (
            "constants and variables",
            format!("{} + {many}", list(8000, "'let a' + i + ';'")),
        ),
        (
            "constants and functions",
            format!(
                "'let z' + {} + ';' + {}",
                list(16000, "',a' + i"),
                list(16000, "'function b' + i + '(){}'")
            ),
        ),
        (
            "a loop's names",
            format!(
                "'for (let [' + {} + '] of []) {{' + {many} + '}}'",
                list(8000, "'a' + i + ','")
            ),
        ),
        (
            "a switch's names",
            format!(
                "'switch (1) {{ case 1:' + {} + {many} + '}}'",
                list(8000, "'let a' + i + ';'")
            ),
        ),
        (
            "a catch's names",
            format!(
                "'try {{}} catch ([' + {} + ']) {{' + {many} + '}}'",
                list(8000, "'a' + i + ','")
            ),
        ),
        (
            "long names in arrows",
            format!(
                "'a=>'.repeat(150) + '{{' + {} + '}}'",
                list(100, &format!("{long} + i + ';'"))
            ),
        ),
        (
            "long names in classes",
            format!(
                "'class A {{' + {} + 'm(){{' + 'class B{{a(){{'.repeat(60) + {} + '}}}}'.repeat(60) + '}}}}'",
                list(50, &format!("'#' + {long} + i + ';'")),
                list(50, &format!("'this.#' + {long} + i + ';'"))
            ),
        ),
        (
            "names used in a function, with many names in each scope around it",
            format!(
                "{many_scopes} + '()=>{{' + {} + '}}' + '}}'.repeat(250)",
                list(40000, "'z' + i % 50 + ';'")
            ),
        ),
        (
            "names of functions, with many names in each scope around them",
            format!(
                "{many_scopes} + ('()=>{{' + {} + '}};').repeat(5) + '}}'.repeat(250)",
                list(2000, "'n' + i + ';'")
            ),
        ),
        (
            "the same names in functions, in many blocks",
            format!(
                "'{{ let a;'.repeat(300) + ('()=>{{' + {} + '}};').repeat(10) + '}}'.repeat(300)",
                list(3000, "'n' + i + ';'")
            ),
        ),
        (
            "small functions with names of their own, in many blocks",
            format!(
                "'{{ let a;'.repeat(80) + {} + '}}'.repeat(80)",
                list(
                    320,
                    "'()=>' + Array.from({length: 25}, (_, j) => 'x' + i + '_' + j).join('+') + ';'"
                )
            ),
        ),
        (
            "empty methods, in many blocks",
            format!(
                "'{{ let a;'.repeat(300) + 'class A {{' + {} + '}}' + '}}'.repeat(300)",
                list(10000, "'a(){}'")
            ),
        ),
        (
            "conditions and arrow functions in parameters",
            "'(a = () => {' + 'b ? c => d ? 1 : e : { f: 2 }\\n'.repeat(10000) + '}) => 1'".into(),
        ),
        (
            "parameters a mapped arguments object shows",
            format!(
                "'!function(z,' + {} + 'y){{ arguments }}'",
                list(20000, "'a' + i + ','")
            ),
        ),
        (
            "parameters after one with a default",
            format!(
                "'!function(z = a1,' + {} + 'y){{ () => arguments }}'",
                list(20000, "'a' + i + ','")
            ),
        ),
    ];
    // Texts that run others, in many scopes or with many names in sight.
    let private = |class: u32| list(20000, &format!("'#p{class}_' + i + ';'"));
    let in_catches = |text: &str| {
        // Ten evals in one another, each in 95 more scopes.
        format!(
            "var t = {text}, n = 0;
             var s = 'try {{ throw 1 }} catch (a) {{'.repeat(95)
                 + 'if (++n < 10) eval(s); else {{ let b; try {{ eval(t) }} catch (e) {{}} }}' + '}}'.repeat(95);
             eval(s); 0"
        )
    };
    let programs = [
        (
            "a text with a SyntaxError, with many private names in sight",
            format!(
                "var s = 'for (var i = 0; i < 100; i++) try {{ eval(\"(\") }} catch (e) {{}}';
                 for (var c of [{}, {}, {}]) s = 'new class {{' + c + 'm() {{' + s + '}} }}().m()';
                 eval(s); 0",
                private(1),
                private(2),
                private(3)
            ),
        ),
        (
            "functions with the name of the catch parameters around an eval",
            in_catches("'function a() {}'.repeat(20000) + 'function b() {}'"),
        ),
        (
            "functions in blocks with the name of the catch parameters around an eval",
            in_catches("'{ function a() {} }'.repeat(10000)"),
        ),
    ];
    let texts = texts.map(|(what, text)| (what, format!("Function({text}); 0")));
    // Running it: a `finally` that many jumps leave through.
    let programs = programs.into_iter().chain([(
        "a finally that many jumps leave through",
        "Function('for (let i = 0; i < 20000; i++) { try { if (i < 0) {' + 'break;'.repeat(20000) + '} continue } finally {} }')(); 0"
            .into(),
    )]);
    for (what, text) in texts.into_iter().chain(programs) {
        // Next to what a plain loop takes for a thousand fuel. In turns, and the least of each, since the
        // machine may do other work, which only makes them longer. The loop is over a `let`: a step of a global is
        // one op for several, and takes less than half the time of the others for its fuel.
        let turns = (0..5).map(|_| (time("for (let i = 0; i < 300000; i++); 0"), time(&text)));
        let least = |a: (Duration, Duration), b: (Duration, Duration)| (a.0.min(b.0), a.1.min(b.1));
        let (plain, took) = turns.reduce(least).unwrap();
        assert!(
            took < plain * 9,
            "{what}: {took:?} for a thousand fuel, a loop {plain:?}"
        );
    }
}

/// A script cannot choose names that take longer to look up than others.
#[test]
fn names_that_collide_take_no_longer_than_others() {
    // Pairs of three letters after which a simple hash is in the same state, as far as its low bits go: one
    // more pair makes twice as many names.
    let collide = "var names = ['v'], state = 0x2325 ^ 118;
        var next = (s, b) => { for (var i = 0; i < 3; i++) s = (s ^ b.charCodeAt(i)) * 0x1b3 & 0xffff; return s; };
        state = state * 0x1b3 & 0xffff;
        while (names.length < 32768) {
            for (var seen = {}, i = 1296; ; i++) {
                var block = i.toString(36), to = next(state, block);
                if (to in seen) break;
                seen[to] = block;
            }
            names = names.map(n => n + seen[to]).concat(names.map(n => n + block));
            state = to;
        }";
    let differ = "var names = Array.from({length: 32768}, (_, i) => 'v' + String(i).padStart(45, '0'));";
    let time = |names: &str| {
        let src = format!("{names} Function(names.join(';') + ';' + names.join(';')); names[9].length");
        let start = Instant::now();
        assert_eq!(value_of(&run(&src, FUEL, 1 << 32), &src), "46");
        start.elapsed()
    };
    // In turns, and the least of each, since the machine may do other work. A table that can be made slow
    // took nine times as long.
    let times: Vec<_> = (0..4).map(|_| (time(collide), time(differ))).collect();
    let collide = times.iter().map(|t| t.0).min().unwrap();
    let differ = times.iter().map(|t| t.1).min().unwrap();
    assert!(collide < differ * 4, "{collide:?}, and {differ:?} for others");
}
