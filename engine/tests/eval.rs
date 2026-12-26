//! `eval`: what it costs, and the places where QuickJS differs from the specification.
//! `corpus/eval.js` compares the rest with QuickJS.

use fabric_engine::budget::{Budget, Trap};
use fabric_engine::heap::Heap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::syntax::parse_script;
use fabric_engine::vm::compile::compile_program;
use fabric_engine::vm::{run, Vm};

/// A thread of a test has a small stack; the engine's own limits are for a large one.
fn report(src: &str, fuel: u64, memory: u64) -> Report {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || run(&src, Limits { fuel, memory }))
        .unwrap()
        .join()
        .unwrap()
}

fn ok(src: &str) -> String {
    match report(src, u64::MAX, 1 << 30).outcome {
        Outcome::Ok { value } => value,
        other => panic!("{src}\n=> {other:?}"),
    }
}

/// The name of the error eval of `text` ends in, or `ok`.
fn outcome_of(text: &str) -> String {
    let r = ok(&format!(
        "var r; try {{ (0, eval)({text:?}); r = 'ok'; }} catch (e) {{ r = e.name; }} r"
    ));
    r.trim_matches('"').to_string()
}

#[test]
fn a_const_and_a_function_of_one_name_conflict() {
    // QuickJS accepts this one.
    assert_eq!(outcome_of("const a = 1; function a() {}"), "SyntaxError");
}

#[test]
fn text_nested_too_deeply_can_be_caught() {
    let text = format!("{}1{}", "(".repeat(20_000), ")".repeat(20_000));
    assert_eq!(outcome_of(&text), "RangeError");
}

#[test]
fn what_is_not_built_ends_the_run() {
    let r = report(
        "try { (0, eval)('() => { { function arguments() {} } return arguments; }') } catch (e) {}",
        u64::MAX,
        1 << 30,
    );
    assert!(matches!(r.outcome, Outcome::Unsupported { .. }), "{:?}", r.outcome);
}

#[test]
fn code_and_text_count_against_the_memory_limit() {
    // A function keeps the code and the text of the eval that made it.
    let src = |n: u32| {
        format!("var k = []; for (var i = 0; i < {n}; i++) k.push((0, eval)('() => i;' + ' '.repeat(1000))); i")
    };
    let peak = |n: u32| report(&src(n), u64::MAX, 1 << 30).mem_peak;
    let each = (peak(600) - peak(100)) / 500;
    assert!(each >= 4000, "a text of 1000 characters keeps {each} bytes");
    let r = report(&src(1_000_000), u64::MAX, 4 << 20);
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn a_loop_of_evals_runs_out_of_fuel() {
    let r = report("for (;;) (0, eval)('')", 1_000_000, 1 << 30);
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn a_failed_eval_declares_nothing_and_keeps_no_code() {
    let src = |n: u32| {
        format!("let l; for (var i = 0; i < {n}; i++) try {{ (0, eval)('var x' + i % 9 + ', l') }} catch (e) {{}} typeof x0")
    };
    assert_eq!(ok(&src(20)), "\"undefined\"");
    let peak = |n: u32| report(&src(n), u64::MAX, 1 << 30).mem_peak;
    // Enough failures that the first collections have been.
    let (few, many) = (peak(5000), peak(50_000));
    assert!(many < few + 100_000, "5000 failures: {few} bytes, 50000: {many}");
}

/// `f` is a function's source text.
fn call(f: &str) -> String {
    ok(&format!("String(({f})())")).trim_matches('"').to_string()
}

#[test]
fn a_direct_eval_follows_the_specification_where_quickjs_does_not() {
    // `var x;` leaves a variable that is there alone.
    assert_eq!(
        call("function () { eval('var w = 5'); eval('var w;'); return w; }"),
        "5"
    );
    assert_eq!(
        call("function () { eval('var arguments = 4'); return arguments; }"),
        "4"
    );
    // EvalDeclarationInstantiation gives a `var` to the VariableEnvironment of the function, which has
    // `arguments` already: `CreateMutableBinding` is skipped, and the initializer sets that one.
    let src = "(function () { eval('var arguments = 3'); return arguments; })(1)";
    assert_eq!(ok(src), "3");
    // An assignment finds its variable before its right side adds a closer one: in AssignmentExpression
    // the left side is evaluated to a Reference first (step 1.a), and PutValue uses that one.
    let src = "var x1 = 'g'; (function () { x1 = eval(\"var x1 = 'inner'; 'set'\"); return x1; })() + x1";
    assert_eq!(ok(src), "\"innerset\"");
    let src = "var x = 10; function f() { x = (eval('var x = 1'), 2); return x; } [f(), x].join()";
    assert_eq!(ok(src), "\"1,2\"");
    let src = "var x = 10; function f() { x += (eval('var x = 1'), 2); return x; } [f(), x].join()";
    assert_eq!(ok(src), "\"1,12\"");
    let src = "var x = 10; function f() { x ||= 1; x &&= eval('var x = 5; 6'); return x; } [f(), x].join()";
    assert_eq!(ok(src), "\"5,6\"");
    // A `var` with the name of a catch parameter: the value goes to the parameter, the variable is
    // the function's.
    let f = "function () { var r = []; try { throw 1; } catch (e) { eval('var e = 2'); r.push(e); } \
             r.push(typeof e, delete e); return r; }";
    assert_eq!(call(f), "2,undefined,true");
    let f = "function () { try { throw [1]; } catch ([e]) { eval('var e'); return e; } }";
    assert_eq!(call(f), "1");
    // The heritage and the computed keys of a class are strict code.
    let f = "function () { class A extends (eval('var h = 1'), Object) { [eval('var k = 1; 0')]() {} } \
             return [typeof h, typeof k]; }";
    assert_eq!(call(f), "undefined,undefined");
    // Writing a `const` in its dead zone.
    let f = "function () { try { eval('c = 1'); } catch (e) { return e.name; } const c = 1; }";
    assert_eq!(call(f), "ReferenceError");
    // The body and the parameters share the parameters.
    assert_eq!(
        call("function (a = 1, g = () => a) { eval('a = 2'); return g(); }"),
        "2"
    );
    assert_eq!(
        call("function (a, b = () => eval('a'), c = eval('a = 5')) { return b(); }"),
        "5"
    );
    // The name of a function expression is outside its variables: it is bound in `funcEnv`, around the
    // function's own environment, so a `var` of the name makes a new variable there.
    assert_eq!(
        call("function fn() { eval('var fn = 1'); return typeof fn; }"),
        "number"
    );
    assert_eq!(call("function me() { eval('var me = 1'); return me; }"), "1");
}

#[test]
fn super_in_an_object_literal_method_is_that_of_the_method() {
    // The literal is the home object, kept for the text only because the method calls `eval`.
    let f = "function m() { var p = { x: 5 }; var o = { __proto__: p, x: 6, get() { return eval('super.x + this.x'); } }; return o.get(); }";
    assert_eq!(call(f), "11");
}

#[test]
fn a_direct_eval_pays_for_the_names_around_it() {
    // Each run puts the compiler back in the scope of the call.
    let src = |names: u32, runs: u32| {
        let vars: String = (0..names).map(|i| format!("var v{i} = {i};")).collect();
        format!("(function () {{ {vars} for (var i = 0; i < {runs}; i++) eval('i'); }})()")
    };
    let each = |names: u32| {
        let r = |runs| report(&src(names, runs), u64::MAX, 1 << 30);
        let (few, many) = (r(100), r(1100));
        (
            (many.fuel_used - few.fuel_used) / 1000,
            (many.mem_peak - few.mem_peak) / 1000,
        )
    };
    let (small, large) = (each(10), each(2010));
    assert!(
        large.0 >= small.0 + 2000,
        "fuel: {small:?} with 10 names, {large:?} with 2010"
    );
    // What stays is the code, whatever is around it.
    assert!(
        large.1 <= small.1 + 100,
        "bytes: {small:?} with 10 names, {large:?} with 2010"
    );
}

#[test]
fn direct_evals_stop_at_the_limits() {
    let r = report("(function () { for (;;) eval('') })()", 1_000_000, 1 << 30);
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
    let r = report(
        "(function () { for (var k = [];;) k.push(eval('var x = 1; () => x')) })()",
        u64::MAX,
        4 << 20,
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
    let src = "var n = 0; function f(s) { n++; eval(s); } try { f('f(s)'); } catch (e) { [e.name, n > 20].join(); }";
    assert_eq!(ok(src), "\"RangeError,true\"");
    let src = "var s = 'n++; eval(s)', n = 0; try { eval(s); } catch (e) { [e.name, n > 20].join(); }";
    assert_eq!(ok(src), "\"RangeError,true\"");
}

#[test]
fn an_eval_changes_the_code_of_the_functions_around_it_only() {
    let ops = |src: &str, code: usize| {
        let prog = parse_script(src, false).unwrap();
        let module = compile_program(&mut Heap::new(Budget::unlimited()), &prog).unwrap();
        format!("{:?}", module.codes[code].ops)
    };
    let f = "function f(a, b = a) { let c = a; { const d = c; c = () => d + arguments.length; } return typeof b + c; }";
    let g = |call: &str| format!("function g(x) {{ {call}('x'); }}");
    let (without, with) = (format!("{f} {}", g("other")), format!("{f} {}", g("eval")));
    assert_eq!(ops(&without, 1), ops(&with, 1));
    let last = |src: &str| ops(src, 3);
    assert!(!last(&without).contains("DirectEval") && last(&with).contains("DirectEval"));
}

#[test]
fn a_catch_clause_forgets_the_value_of_the_block() {
    // TryStatement: the value is that of the catch clause, `undefined` if it is empty. QuickJS keeps
    // the block's.
    for (text, value) in [
        ("2; try { 7; throw 1 } catch (e) { }", "undefined"),
        ("2; try { 7; throw 1 } catch { }", "undefined"),
        ("2; try { 7; throw [1] } catch ([e]) { var x; }", "undefined"),
        ("2; try { 7; throw 1 } catch (e) { 8 }", "8"),
        ("2; try { 7 } catch (e) { 8 }", "7"),
        ("2; try { 7; throw 1 } catch (e) { } finally { 9 }", "undefined"),
        (
            "do { 2; try { 3; throw 1 } catch (e) { break } } while (0)",
            "undefined",
        ),
        ("do { 2; try { 3; throw 1 } catch (e) { 4; continue } } while (0)", "4"),
    ] {
        assert_eq!(ok(&format!("String(eval({text:?}))")), format!("{value:?}"), "{text}");
        assert_eq!(ok(text), value.replace("undefined", ""), "{text}");
    }
}

#[test]
fn a_redeclaration_error_is_about_the_first_name_in_the_text() {
    // Functions first, as they are declared first. The order may not come from a hash table: that
    // is not the same on every target (`corpus/determinism/eval-depth.js` compares them).
    let names: Vec<String> = (0..200).map(|i| format!("n{i}")).collect();
    let all = names.join(", ");
    for (text, first) in [
        (format!("var q, n77, {all}"), "n77"),
        (format!("var {all}; function p() {{}} function n99() {{}}"), "n99"),
    ] {
        let src =
            format!("(function () {{ let {all}; try {{ {{ eval({text:?}) }} }} catch (e) {{ return e.message }} }})()");
        let message = format!("\"Identifier '{first}' has already been declared\"");
        assert_eq!(ok(&src), message);
    }
}

fn fuel(src: &str) -> u64 {
    let limits = Limits {
        fuel: 1 << 32,
        memory: 1 << 29,
    };
    let report = Vm::run(src, limits);
    assert!(matches!(report.outcome, Outcome::Ok { .. }), "{:?}", report.outcome);
    report.fuel_used
}

#[test]
fn a_run_pays_for_the_length_of_the_names_in_sight() {
    // Each run looks up every name around the call, and a long one costs more: a unit for 128 characters.
    const LENGTH: u64 = 1_000_000;
    let with_name = |times: u32, decl: &str| {
        fuel(&format!(
            "new Function({decl} + '; for (var i = 0; i < {times}; i++) try {{ eval(\"(\") }} catch (e) {{}}')()"
        ))
    };
    for decl in [
        "'var ' + 'q'.repeat(1e6)",
        "'let ' + 'q'.repeat(1e6)",
        "'class A { #' + 'q'.repeat(1e6) + '; static { for (var i = 0; i < 20; i++) try { eval(\"(\") } catch (e) {} } }'",
    ] {
        let used = if decl.contains("class") {
            with_name(0, decl)
        } else {
            with_name(20, decl) - with_name(0, decl)
        };
        assert!(used > 20 * LENGTH / 128, "{decl}: {used}");
    }
}

#[test]
fn a_function_pays_for_the_catch_scopes_its_name_passes() {
    // On its way to the scope it is declared in, past the parameters of its name.
    let with = |depth: usize, name: &str, block: bool| {
        let function = match block {
            true => format!("{{ function {name}() {{}} }}"),
            false => format!("function {name}() {{}}"),
        };
        let (open, close) = ("try { throw 1 } catch (a) {".repeat(depth), "}".repeat(depth));
        let src = format!("var t = '{function}'.repeat(1000); {open} eval(t) {close}");
        let r = report(&src, u64::MAX, 1 << 30);
        assert!(matches!(r.outcome, Outcome::Ok { .. }), "{:?}", r.outcome);
        r.fuel_used
    };
    for block in [false, true] {
        let passes = |depth| with(depth, "a", block) - with(depth, "b", block);
        let used = passes(161) - passes(1);
        assert!(used >= 1000 * 160 / 8, "block: {block}, {used}");
    }
}

#[test]
fn a_private_name_is_found_in_every_class_around_an_eval() {
    let src = |text: &str| {
        format!(
            "class A {{ #a = 1; #b = 2; m() {{
                 class B {{ #b = 3; n(o) {{ return eval({text:?}) }} }}
                 return new B().n(this)
             }} }}
             new A().m()"
        )
    };
    assert_eq!(
        ok(&src("[#a in this, #a in o, #b in this, #b in o, this.#b, o.#a].join()")),
        "\"false,true,true,false,3,1\""
    );
    assert_eq!(
        ok(&src("class C { #c = 4; r = [this.#c, o.#a] } new C().r.join()")),
        "\"4,1\""
    );
    assert_eq!(ok(&src("eval('o.#a') + eval('this.#b')")), "4");
    for text in ["o.#c", "class C { m() { this.#c } }"] {
        assert_eq!(
            ok(&format!("try {{ {} }} catch (e) {{ e.name }}", src(text))),
            "\"SyntaxError\"",
            "{text}"
        );
    }
}

#[test]
fn nested_blocks_pay_for_the_vars_in_them() {
    // Each block with a `let` compares its names with those of every `var` inside.
    let nested = |depth: usize, text: &str| {
        let (open, close) = ("{let a;".repeat(depth), "}".repeat(depth));
        fuel(&format!("{open}{text}{close}"))
    };
    let more = |text: &str| nested(101, text) - nested(1, text);
    let used = more(&format!("var x{};", ",x".repeat(50_000)));
    assert!(used > 100 * 25_000, "many names: {used}");
    // Two names that differ are told apart by their hashes, so the length of one costs a block nothing. That
    // it takes no time either is a case of `the_time_a_text_takes_is_in_proportion_to_its_price`.
    assert_eq!(more(&format!("var {};", "q".repeat(1_000_000))), more("var q;"));
}

#[test]
fn nested_functions_pay_for_the_names_that_go_through_them() {
    // The names free in a function are looked at again in every function around it.
    let nested = |depth: usize, open: &str, text: &str| {
        let text = format!("if (0) {{ {}{text}{} }}", open.repeat(depth), "}".repeat(depth));
        fuel(&text)
    };
    let name = format!("() => {}", "q".repeat(1_000_000));
    for open in ["function f() { ", "function f() { eval(1); "] {
        let used = nested(101, open, &name) - nested(1, open, &name);
        assert!(used > 100 * 1_000_000 / 128, "{open}: {used}");
    }
    // A block only asks which of its own names are used in functions: the hash says that this is another.
    let more = |name: &str| nested(101, "{ function f() {} ", name) - nested(1, "{ function f() {} ", name);
    assert_eq!(more(&name), more("() => q"));
    // The holes of a pattern are looked at again too.
    let holes = format!("var [{}q] = [];", ",".repeat(200_000));
    let used = nested(101, "{ let a;", &holes) - nested(1, "{ let a;", &holes);
    assert!(used > 100 * 200_000 / 8, "holes: {used}");
}
