//! Compile time grows with the length of the source, not with its square. A script can compile text
//! it made (`Function`), so a scan of every name declared so far for each new name is work it gets
//! almost for nothing. Each source here has `n` names of one kind; a source four times
//! as long is compiled once for every four times the shorter one is, which must take about the same
//! time. With a quadratic scan it takes about four times as long.

use fabric_engine::budget::Budget;
use fabric_engine::heap::Heap;
use fabric_engine::syntax::parse_script;
use fabric_engine::vm::compile::compile_program;
use std::time::Instant;

/// Nanoseconds of processor time this thread has used (Linux, in steps of a few milliseconds), or of
/// time passed elsewhere: other work on the machine should not count.
fn now(start: Instant) -> u64 {
    let stat = std::fs::read_to_string("/proc/thread-self/schedstat").ok();
    let cpu = stat.and_then(|s| s.split_whitespace().next()?.parse().ok());
    cpu.unwrap_or_else(|| start.elapsed().as_nanos() as u64)
}

/// Time to parse and compile `src` so many times, and to compile alone.
fn compile_ns(src: &str, times: usize) -> (u64, u64) {
    let start = Instant::now();
    let (mut all, mut compile) = (0, 0);
    for _ in 0..times {
        let t = now(start);
        let mut heap = Heap::new(Budget::unlimited());
        let program = parse_script(src, false).unwrap();
        let parsed = now(start);
        compile_program(&mut heap, &program).unwrap();
        let end = now(start);
        all += end - t;
        compile += end - parsed;
    }
    (all, compile)
}

fn list(n: usize, sep: &str, f: impl Fn(usize) -> String) -> String {
    (0..n).map(f).collect::<Vec<_>>().join(sep)
}

fn assert_linear(what: &str, src: impl Fn(usize) -> String) {
    const N: usize = 16_000;
    let (small, big) = (compile_ns(&src(N), 4).0, compile_ns(&src(4 * N), 1).0);
    let ratio = big as f64 / small as f64;
    assert!(
        ratio < 2.5,
        "{what}: the same number of names takes x{ratio:.1} as long in sources four times as long"
    );
}

#[test]
fn var_names() {
    assert_linear("var", |n| {
        format!("function f() {{ var {}; }}", list(n, ",", |i| format!("a{i}")))
    });
}

#[test]
fn let_against_var_and_function_names_of_a_function() {
    assert_linear("let and var", |n| {
        format!(
            "function f() {{ {} }}",
            list(n, "", |i| format!("let a{i}; {{ var b{i} }}"))
        )
    });
    assert_linear("let and function", |n| {
        format!(
            "function f() {{ {} }}",
            list(n, "", |i| format!("let a{i}; function b{i}() {{}}"))
        )
    });
}

#[test]
fn let_against_var_and_function_names_of_a_block() {
    assert_linear("block", |n| {
        let one = |i| format!("let a{i}; function b{i}() {{}} {{ var c{i} }}");
        format!("function f() {{ {{ {} }} }}", list(n, "", one))
    });
}

#[test]
fn names_of_a_switch() {
    assert_linear("switch", |n| {
        let one = |i| format!("case {i}: let a{i}; {{ var b{i} }}");
        format!("function f() {{ switch (0) {{ {} }} }}", list(n, "", one))
    });
}

#[test]
fn names_of_a_loop_head_against_its_body() {
    assert_linear("for", |n| {
        let (a, b) = (list(n, ",", |i| format!("a{i}")), list(n, ",", |i| format!("b{i}")));
        format!("function f() {{ for (let [{a}] = []; ;) {{ var {b} }} }}")
    });
}

#[test]
fn names_of_a_catch_pattern_against_its_block() {
    assert_linear("catch", |n| {
        let (a, b) = (list(n, ",", |i| format!("a{i}")), list(n, ",", |i| format!("b{i}")));
        format!("function f() {{ try {{}} catch ([{a}]) {{ let {b} }} }}")
    });
}

#[test]
fn finding_a_name_does_not_depend_on_the_nesting() {
    // Every `x;` in the innermost function is looked up past all the functions around it.
    let nest = |depth: usize| {
        let open = list(depth, "", |i| format!("function f{i}() {{ let b; "));
        compile_ns(&format!("{open}{}{}", "x;".repeat(100_000), "}".repeat(depth)), 4).1
    };
    let (one, deep) = (nest(1), nest(120));
    let ratio = deep as f64 / one as f64;
    assert!(ratio < 3.0, "1 function: {one} ns, 120 nested: {deep} ns, x{ratio:.1}");
}
