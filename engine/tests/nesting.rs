//! Everything that recurses on something a script made counts against one stack: it ends in an error the
//! script can catch, at the same depth on every target, whatever the recursions are and however they are
//! stacked. `corpus/determinism/nesting.js` has every shape; these run on 2 MiB in a release build.

mod stack;

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;
use stack::on_test_stack;

fn run(src: &str) -> Outcome {
    let limits = Limits {
        fuel: 1 << 32,
        memory: 64 << 20,
    };
    on_test_stack(|| Vm::run(src, limits)).outcome
}

fn value(src: &str) -> String {
    match run(src) {
        Outcome::Ok { value, .. } => value,
        other => panic!("{src}: {other:?}"),
    }
}

#[test]
fn calling_a_bound_function_without_end_is_a_range_error() {
    for call in [
        "d.bind(null)()",
        "new (d.bind(null))",
        "d.bind(null).bind(null)()",
        "var B = d.bind(null); B.prototype = {}; new (class extends B {})",
    ] {
        let src = format!("function d() {{ {call} }} try {{ d() }} catch (e) {{ e.name + ': ' + e.message }}");
        assert_eq!(
            value(&src),
            "\"RangeError: Maximum call stack size exceeded\"",
            "{call}"
        );
    }
}

#[test]
fn recursions_of_different_kinds_share_the_stack() {
    let help = "function nest(v, n) { for (var i = 0; i < n; i++) v = [v]; return v; }
        function proxies(v, n) { for (var i = 0; i < n; i++) v = new Proxy(v, {}); return v; }";
    for go in [
        "JSON.stringify(nest({ toJSON: go }, 500))",
        "proxies({ get x() { return go(); } }, 390).x",
        "proxies({ set x(v) { go(); } }, 190).x = 1",
        "JSON.parse('['.repeat(500) + ']'.repeat(500), go)",
        "JSON.stringify(nest(proxies({ toJSON: go }, 100), 100))",
    ] {
        let src = format!("{help} function go() {{ {go} }} try {{ go() }} catch (e) {{ e.name }}");
        assert_eq!(value(&src), "\"RangeError\"", "{go}");
    }
}

/// How many parentheses `Function` accepts from `depth` callbacks inside one another.
fn parentheses(depth: u32) -> u32 {
    let src = format!(
        "function limit() {{
            var lo = 0, hi = 5000;
            while (hi - lo > 1) {{
                var m = (lo + hi) >> 1;
                try {{ Function('('.repeat(m) + 1 + ')'.repeat(m)); lo = m; }}
                catch (e) {{ if (!(e instanceof RangeError)) throw e; hi = m; }}
            }}
            return lo;
        }}
        function g(n) {{ return n === 0 ? limit() : [0].map(function () {{ return g(n - 1); }})[0]; }}
        g({depth})"
    );
    value(&src).parse().unwrap()
}

#[test]
fn text_compiled_inside_other_recursion_has_what_is_left_of_the_stack() {
    let limits: Vec<u32> = [0, 40, 80, 119].map(parentheses).to_vec();
    assert!(limits.windows(2).all(|w| w[0] > w[1]), "{limits:?}");
    assert!(limits[0] >= 300 && limits[3] >= 100, "{limits:?}");
}

#[test]
fn the_script_itself_nested_too_deeply_is_a_trap() {
    for (open, middle, close) in [
        ("(", "1", ")"),
        ("[", "", "]"),
        ("{", "", "}"),
        ("(function(){", "", "})"),
        ("class A{x=", "1", "}"),
        ("!", "1", ""),
        ("`${", "1", "}`"),
        ("({[", "1", "]: 1})"),
        ("({[", "1", "](){}})"),
    ] {
        let nested = |n: usize| format!("{}{middle}{}", open.repeat(n), close.repeat(n));
        assert!(matches!(run(&nested(100)), Outcome::Ok { .. }), "{open}");
        for n in [2_000, 100_000] {
            let r = run(&nested(n));
            assert!(matches!(r, Outcome::Trap(Trap::TooDeep)), "{open} {n}: {r:?}");
        }
    }
}
