//! Properties that must hold for any program, tried on generated ones. The seed is fixed, so a run
//! repeats; set `PROPTEST_RNG_SEED` and `PROPTEST_CASES` to search further.

use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::syntax::parse_script;
use fabric_engine::vm::{steps::Program, Vm};
use proptest::prelude::*;
use proptest::test_runner::RngSeed;

fn config() -> ProptestConfig {
    let env = ProptestConfig::default();
    let seeded = std::env::var_os("PROPTEST_RNG_SEED").is_some();
    ProptestConfig {
        rng_seed: if seeded { env.rng_seed } else { RngSeed::Fixed(0x71) },
        cases: if std::env::var_os("PROPTEST_CASES").is_some() {
            env.cases
        } else if cfg!(debug_assertions) {
            // A debug build checks more on every collection, and is much slower for it.
            32
        } else {
            128
        },
        failure_persistence: None,
        ..env
    }
}

/// Run on a thread with the stack the engine expects; a panic fails the test.
fn run(src: &str, limits: Limits, stress: bool) -> Report {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || Vm::run_steps_with(&[&src], limits, stress))
        .unwrap()
        .join()
        .expect("the engine panicked")
}

const ROOMY: Limits = Limits {
    fuel: 2_000_000,
    memory: 64 << 20,
};

fn variable() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("a"), Just("b"), Just("c")]
}

fn expression() -> impl Strategy<Value = String> {
    let leaf = prop_oneof![
        (-9i32..100).prop_map(|n| format!("({n})")),
        "[a-z]{0,6}".prop_map(|s| format!("'{s}'")),
        variable().prop_map(String::from),
        Just("undefined".to_string()),
        Just("null".to_string()),
        Just("2.5".to_string()),
        Just("10n".to_string()),
    ];
    leaf.prop_recursive(4, 40, 3, |inner| {
        let pair = (inner.clone(), inner.clone());
        prop_oneof![
            (
                pair.clone(),
                prop_oneof![
                    Just("+"),
                    Just("-"),
                    Just("*"),
                    Just("%"),
                    Just("<"),
                    Just("==="),
                    Just("??")
                ]
            )
                .prop_map(|((x, y), op)| format!("({x} {op} {y})")),
            pair.clone().prop_map(|(x, y)| format!("[{x}, {y}]")),
            pair.clone().prop_map(|(x, y)| format!("({{ p: {x}, q: {y} }})")),
            pair.clone().prop_map(|(x, y)| format!("({x})?.[{y}]")),
            pair.clone().prop_map(|(x, y)| format!("`${{{x}}}-${{{y}}}`")),
            pair.clone().prop_map(|(x, y)| format!("((v) => [v, {x}])({y})")),
            pair.prop_map(|(x, y)| format!("new Map([[{x}, {y}]]).get({x})")),
            inner.clone().prop_map(|x| format!("String({x}).repeat(3)")),
            inner.clone().prop_map(|x| format!("[...String({x})].sort().join()")),
            inner.clone().prop_map(|x| format!("JSON.stringify({x})")),
            inner
                .clone()
                .prop_map(|x| format!("({{ toString() {{ return 'k' + {x} }} }})")),
            inner.prop_map(|x| format!("typeof {x}")),
        ]
    })
}

fn statement() -> impl Strategy<Value = String> {
    let leaf = prop_oneof![
        (variable(), expression()).prop_map(|(v, e)| format!("{v} = {e};")),
        (variable(), expression()).prop_map(|(v, e)| format!("{v} += {e};")),
        (variable(), expression(), expression()).prop_map(|(v, k, e)| format!("{v}[{k}] = {e};")),
        expression().prop_map(|e| format!("throw {e};")),
    ];
    leaf.prop_recursive(3, 16, 3, |inner| {
        let block = prop::collection::vec(inner, 1..3).prop_map(|s| s.join(" "));
        prop_oneof![
            (expression(), block.clone()).prop_map(|(e, s)| format!("if ({e}) {{ {s} }}")),
            (1u32..20, block.clone()).prop_map(|(n, s)| format!("for (let i = 0; i < {n}; i++) {{ {s} }}")),
            (block.clone(), block.clone()).prop_map(|(x, y)| format!("try {{ {x} }} catch (e) {{ {y} c = e; }}")),
            (variable(), block.clone())
                .prop_map(|(v, s)| format!("{v} = (() => {{ let seen = {v}; {s} return () => seen; }})();")),
            block
                .clone()
                .prop_map(|s| format!("(function* () {{ yield 1; {s} }})().forEach(() => {{}});")),
            block.prop_map(|s| format!("Promise.resolve().then(() => {{ {s} }});")),
        ]
    })
}

fn program() -> impl Strategy<Value = String> {
    prop::collection::vec(statement(), 1..6)
        .prop_map(|body| format!("var a = 1, b = 'two', c = [3];\n{}\nString([a, b, c])", body.join("\n")))
}

fn source_text() -> impl Strategy<Value = String> {
    const TOKENS: &[&str] = &[
        "var", "let", "const", "function", "class", "return", "if", "else", "for", "of", "in", "new", "this", "async",
        "await", "yield", "import", "export", "=>", "...", "?.", "??", "**", "(", ")", "[", "]", "{", "}", ";", ",",
        ".", ":", "?", "=", "+", "-", "*", "/", "<", ">", "!", "`", "${", "'", "\"", "\\", "#", "/*", "//", "\n", " ",
        "a", "x", "0", "1n", "0x", "1e", "\\u{", "\u{2028}", "é", "😀",
    ];
    prop_oneof![
        any::<String>(),
        prop::collection::vec(prop::sample::select(TOKENS), 0..60).prop_map(|t| t.concat()),
        prop::collection::vec(prop::sample::select(TOKENS), 0..40).prop_map(|t| t.join(" ")),
    ]
}

proptest! {
    #![proptest_config(config())]

    /// A collection may run wherever an allocation may; running one every time changes no result.
    #[test]
    fn collecting_at_every_chance_changes_no_result(src in program()) {
        let plain = run(&src, ROOMY, false);
        let stressed = run(&src, ROOMY, true);
        // Fuel and memory are charged differently under stress, so a run that hit a limit is not compared.
        if !matches!(plain.outcome, Outcome::Trap(_)) && !matches!(stressed.outcome, Outcome::Trap(_)) {
            prop_assert_eq!(plain.outcome, stressed.outcome);
        }
    }

    /// Whatever the limits, a run ends: with the answer it has without them, or with a trap.
    #[test]
    fn a_limit_ends_a_program_and_never_changes_its_answer(
        src in program(),
        fuel in 0u64..200_000,
        memory in (0u64..4096).prop_map(|k| k * 1024),
    ) {
        let free = run(&src, ROOMY, false);
        let bound = run(&src, Limits { fuel, memory }, false);
        // The count runs past the limit, to say how far the program got; such a run must have been stopped.
        if bound.fuel_used > fuel {
            prop_assert!(matches!(bound.outcome, Outcome::Trap(_)), "used {} of {fuel}: {:?}", bound.fuel_used, bound.outcome);
        }
        prop_assert!(bound.mem_peak <= memory, "held {} of {memory}", bound.mem_peak);
        if !matches!(bound.outcome, Outcome::Trap(_)) && !matches!(free.outcome, Outcome::Trap(_)) {
            prop_assert_eq!(bound.outcome, free.outcome);
        }
    }

    /// Any text is parsed or refused.
    #[test]
    fn parsing_never_panics(src in source_text()) {
        let _ = parse_script(&src, false);
        let _ = parse_script(&src, true);
        // The corpus format reads module headers out of the same text.
        let _ = Program::parse(&src);
    }
}
