//! What a script sees of its host besides host functions: the words for a stack overflow, the clock, the seed of
//! `Math.random`, and the globals `Vm::install_host_globals` adds.

mod stack;

use fabric_engine::budget::Budget;
use fabric_engine::lang::Outcome;
use fabric_engine::vm::Vm;
use stack::on_test_stack;

const FUEL: u64 = 1 << 32;
const MEMORY: u64 = 64 << 20;

/// The outcome of `src` on a machine that `prepare` has seen; with `stress` a collection runs wherever one may.
fn run(prepare: impl Fn(&mut Vm) + Send, stress: bool, src: &str) -> Outcome {
    on_test_stack(move || {
        let mut vm = Vm::new(Budget::new(FUEL, MEMORY)).unwrap();
        prepare(&mut vm);
        if stress {
            vm.heap.stress_gc();
        }
        let outcome = vm.run_source(src);
        vm.heap.verify().unwrap();
        assert_eq!(vm.heap.recount(), vm.heap.budget.mem_used(), "bytes miscounted: {src}");
        assert_eq!(vm.heap.budget.ext_used(), 0, "bytes still held: {src}");
        outcome
    })
}

fn text(outcome: Outcome, src: &str) -> String {
    match outcome {
        Outcome::Ok { value } => value,
        other => panic!("{src}: {other:?}"),
    }
}

/// Programs that nest something without end, one for every way to run out of stack.
const DEEP: [&str; 24] = [
    "(function f() { f(); })()",
    "(function f() { [0].forEach(f); })()",
    "(function f() { new f(); })()",
    "(function f() { Reflect.construct(f, []); })()",
    "(function f() { Reflect.apply(f, null, []); })()",
    "(function f() { f.bind(null)(); })()",
    "(function f() { eval('f()'); })()",
    "(function f() { (function* () { f(); })().next(); })()",
    "(function f() { for (var x of (function* () { f(); })()); })()",
    "(function* g() { yield* g(); })().next()",
    "function* g() { Array.from(g()); } g().next()",
    "function* e() {} var g = []; for (var i = 0; i < 2000; i++) g.push(e()); (function f(i) { for (var x of g[i]); f(i + 1); })(0)",
    "function* e() {} (function f() { [0].forEach(e().next, e()); [0].forEach(f); })()",
    "function C() { Array.from.call(C, []); } new C",
    "var a = 1; for (var i = 0; i < 600; i++) a = [a]; JSON.parse('[1, 2]', function (k, v) { if (k === '0') this[1] = a; return v; })",
    "function nest(v) { for (var i = 0; i < 500; i++) v = [v]; return v; } (function f() { JSON.stringify(nest({ toJSON: f })); })()",
    "function nest(v, n) { for (var i = 0; i < n; i++) v = [v]; return v; }
     (function f() { RegExp('(?:'.repeat(200) + ')'.repeat(200)); JSON.stringify(nest({ toJSON: f }, 100)); })()",
    "var o = { get x() { return this.x; } }; o.x",
    "var a = []; a[0] = a; a.flat(Infinity)",
    "JSON.parse('['.repeat(5000) + ']'.repeat(5000))",
    "JSON.stringify({ toJSON() { return JSON.stringify(this); } })",
    "var a = []; for (var i = 0; i < 5000; i++) a = [a]; JSON.stringify(a)",
    "var p = {}; for (var i = 0; i < 5000; i++) p = new Proxy(p, {}); p.x",
    "Function('('.repeat(50000) + ')'.repeat(50000))",
];

#[test]
fn a_host_chooses_the_words_for_a_stack_overflow() {
    for src in DEEP {
        let caught = format!("try {{ {src}; 'nothing' }} catch (e) {{ e.name + ': ' + e.message }}");
        let usual = text(run(|_| (), false, &caught), src);
        assert_eq!(usual, "\"RangeError: Maximum call stack size exceeded\"", "{src}");
        let told = |vm: &mut Vm| vm.overflow_text = "stack overflow";
        let other = text(run(told, false, &caught), src);
        assert_eq!(other, "\"RangeError: stack overflow\"", "{src}");
        let expected = Outcome::Error {
            name: "RangeError".into(),
            message: "stack overflow".into(),
        };
        assert_eq!(run(told, false, src), expected, "{src}");
    }
}
