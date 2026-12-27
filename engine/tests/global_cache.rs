//! The cache of globals and the ops that read them (`Heap::remember_global`, `vm/fuse.rs`). `corpus/global-cache.js`
//! compares the answers with QuickJS; this file pins what the ops cost, that they leave nothing behind, and
//! what happens past the last place of the cache.

use fabric_engine::budget::Budget;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::{run, Vm};

fn run_with(src: &str, fuel: u64) -> Report {
    let memory = 1 << 30;
    run(src, Limits { fuel, memory })
}

fn value_of(src: &str) -> String {
    match run_with(src, u64::MAX).outcome {
        Outcome::Ok { value } => value,
        other => panic!("{src}\n=> {other:?}"),
    }
}

/// Bodies of a loop over the globals `i` and `n`, and the fuel of a turn from before there were ops for several.
const COSTS: &[(&str, u64)] = &[
    ("", 12),
    ("x++;", 18),
    ("--x;", 15),
    ("x = i;", 14),
    ("while (x < n) x = n;", 21),
    ("a[0]; a[x];", 22),
    ("f(x);", 24),
    ("o.m(x);", 27),
    ("o.x = x;", 17),
];

fn program(body: &str, turns: u32) -> String {
    format!(
        "var x = 0, n = {turns}, a = [1, 2], o = {{m: f}}; function f(v) {{ return a[0] + v; }} \
         function go() {{ for (i = 0; i < n; i++) {{ {body} x = 0; }} }} var i; go(); go(); i"
    )
}

#[test]
fn an_op_for_several_costs_as_much_as_they_do() {
    for &(body, turn) in COSTS {
        let cost = |turns| run_with(&program(body, turns), u64::MAX).fuel_used;
        assert_eq!(
            (cost(30) - cost(20), cost(20) - cost(10)),
            (20 * turn, 20 * turn),
            "{body}"
        );
    }
}

/// Without a call each op pays for itself alone, so the run ends one unit over the limit wherever that is.
#[test]
fn a_run_ends_at_the_limit_inside_such_an_op() {
    for &(body, _) in COSTS.iter().filter(|(body, _)| !body.contains('(')) {
        let src = program(body, 50);
        let total = run_with(&src, u64::MAX).fuel_used;
        for limit in total - 200..total {
            let r = run_with(&src, limit);
            assert!(
                matches!(r.outcome, Outcome::Trap(_)),
                "{body} at {limit}: {:?}",
                r.outcome
            );
            assert_eq!(r.fuel_used, limit + 1, "{body}");
        }
        assert!(matches!(run_with(&src, total).outcome, Outcome::Ok { .. }), "{body}");
    }
}

/// A suspended generator keeps its operand stack, which counts as memory.
#[test]
fn no_op_leaves_a_value_on_the_operand_stack() {
    let bodies = [
        "x++; --x;",
        "x; n;",
        "if (x < n) x = 0;",
        "a[k];",
        "f(x);",
        "o.m(x);",
        "g = x++;",
    ];
    for body in bodies {
        let peak = |turns: u32| {
            let src = format!(
                "var x = 0, n = 9, g, a = [0, 1], o = {{m: f}}; function f(v) {{ return v; }} \
                 function* gen() {{ for (var i = 0, k = 1; i < {turns}; i++) {{ {body} }} yield 1; }} gen().next().value"
            );
            run_with(&src, u64::MAX).mem_peak
        };
        let (short, long) = (peak(10), peak(4000));
        assert!(long < short + 64, "`{body}`: {short} after 10 turns, {long} after 4000");
    }
}

/// Names past the last place of the cache are found without it.
#[test]
fn more_names_than_the_cache_has_places() {
    let src = "for (var i = 0; i < 33000; i++) globalThis['v' + i] = i;
        var f = Function('var s = 0; for (var k = 0; k < 3; k++) { v32999++; v5++; s += v32999 + v5; if (v5 < v32999) s++; } return s');
        var r = [f(), v5, v32999]; globalThis.v32999 = 'x'; v32998 = 'y';
        [r, Function('return v32999 + globalThis.v32998 + v5')()].join()";
    assert_eq!(value_of(src), "\"99027,8,33002,xy8\"");
}

/// A getter's frame begins above what `o.m()` leaves on the operand stack, also where one op does the read of `o` and the
/// call's look-up: the stack grows, which counts, at the same depth.
#[test]
fn a_getter_of_a_method_has_the_same_stack_below_it() {
    let peak = |object: &str, vars: usize| {
        let list = (0..vars).map(|i| format!("v{i}")).collect::<Vec<_>>().join(",");
        let src = format!(
            "var n = 0, G = {{get m() {{ var {list}; n++; if (n < 118) {object}.m(); return function () {{ }}; }}}}; {object}.m(); n"
        );
        // An unoptimized build has large native frames.
        let run = move || run_with(&src, u64::MAX);
        let big = std::thread::Builder::new().stack_size(64 << 20);
        let r = big.spawn(run).expect("spawn").join().expect("no panic");
        assert!(matches!(&r.outcome, Outcome::Ok { value } if value == "118"));
        r.mem_peak
    };
    for vars in 130..145 {
        let (one_op, apart) = (peak("G", vars), peak("[G][0]", vars));
        assert!(
            // A larger stack is half a megabyte or more.
            one_op.abs_diff(apart) < 100_000,
            "{vars} variables: {one_op} and {apart} bytes"
        );
    }
}

/// Caches of what a prototype has are good for one epoch, and nothing ends the last one.
#[test]
fn the_last_epoch_of_prototype_chains_caches_none() {
    let cases = [
        (
            "Boolean.prototype.a = 1; Boolean.prototype.q = 2; function f(v) { return v.q; } var r = [f(true), f(true), f(true)]; \
             delete Boolean.prototype.q; r.push(f(true)); r.join()",
            "\"2,2,2,\"",
        ),
        (
            "Number.prototype.q = 1; function f(v) { return v.q; } var r = [f(1), f(1), f(1)]; \
             Object.defineProperty(Number.prototype, 'q', {get() { return 'got'; }}); r.push(f(1)); r.join()",
            "\"1,1,1,got\"",
        ),
        (
            "class A { m() { return 1; } } class B extends A {} var o = new B(); function f(v) { return v.m(); } \
             var r = [f(o), f(o), f(o)]; B.prototype.m = () => 2; r.push(f(o)); delete A.prototype.m; delete B.prototype.m; \
             try { f(o); } catch (e) { r.push(e.name); } r.join()",
            "\"1,1,1,2,TypeError\"",
        ),
        (
            "function f(o) { o.w = 1; return Object.keys(o).length; } var P = {}, r = [1, 2, 3].map(() => f(Object.create(P))); \
             Object.defineProperty(P, 'w', {set() {}}); r.push(f(Object.create(P))); r.join()",
            "\"1,1,1,0\"",
        ),
    ];
    for (src, want) in cases {
        for epoch in [1, u32::MAX - 1, u32::MAX] {
            let mut vm = Vm::new(Budget::new(u64::MAX, 1 << 30)).unwrap();
            vm.heap.chain_epoch = vm.heap.chain_epoch.max(epoch);
            let got = vm.run_source(src);
            assert!(
                matches!(&got, Outcome::Ok { value } if value == want),
                "{src}\nfrom epoch {epoch}: {got:?}"
            );
        }
    }
}
