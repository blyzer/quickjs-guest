//! Generators resumed on the interpreter's frame stack: what the differential corpus
//! (`corpus/generator-frames.js`) cannot show. That is the exact depth reached and what happens past
//! it, the limits hit in the middle of a deep chain, what a deep chain costs, collections at every
//! step of a generator's life, and the cases where QuickJS and the specification differ.

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;

const BIG: Limits = Limits {
    fuel: 5_000_000_000,
    memory: 256 << 20,
};

/// Run on a 2 MiB native stack: a chain that still used native stack for each level would overflow
/// it long before the depths below.
fn steps(srcs: &[&str], limits: Limits) -> Report {
    steps_on(2 << 20, srcs, limits)
}

fn steps_on(native_stack: usize, srcs: &[&str], limits: Limits) -> Report {
    let owned: Vec<String> = srcs.iter().map(|s| s.to_string()).collect();
    std::thread::Builder::new()
        .stack_size(native_stack)
        .spawn(move || {
            let refs: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
            Vm::run_steps(&refs, limits)
        })
        .unwrap()
        .join()
        .unwrap()
}

fn text(r: Report) -> String {
    match r.outcome {
        Outcome::Ok { value } => value.trim_matches('"').to_string(),
        other => panic!("{other:?}"),
    }
}

fn value(src: &str) -> String {
    text(steps(&[src], BIG))
}

/// `d(n)`: generators nested `n` deep, each consuming the next in its own way, the last yielding 0.
const CHAINS: [(&str, &str); 8] = [
    (
        "yield*",
        "function* d(n) { if (n) yield* d(n - 1); else yield 0 }",
    ),
    (
        "for-of",
        "function* d(n) { if (n) { for (var x of d(n - 1)) yield x } else yield 0 }",
    ),
    (
        "next()",
        "function* d(n) { if (n) { var i = d(n - 1), r; while (!(r = i.next()).done) yield r.value } else yield 0 }",
    ),
    (
        "pattern",
        "function* d(n) { if (n) { var [x] = d(n - 1); yield x } else yield 0 }",
    ),
    (
        "rest",
        "function* d(n) { if (n) { var [...x] = d(n - 1); yield x[0] } else yield 0 }",
    ),
    (
        "spread",
        "function* d(n) { if (n) yield [...d(n - 1)][0]; else yield 0 }",
    ),
    (
        "call spread",
        "function id(x) { return x } function* d(n) { if (n) yield id(...d(n - 1)); else yield 0 }",
    ),
    (
        "bound next",
        "function* d(n) { if (n) { var i = d(n - 1), f = i.next.bind(i), r; while (!(r = f()).done) yield r.value } else yield 0 }",
    ),
];

#[test]
fn nested_generators_go_as_deep_as_the_frame_stack() {
    // The script's frame and 999 generators make the 1000 frames. QuickJS stops at 454 for `yield*`
    // and 908 for `for-of`.
    for (name, d) in CHAINS {
        let src = format!("{d} var g = d(998), r = [g.next().value]; r.push(g.next().done); r.join()");
        assert_eq!(value(&src), "0,true", "{name}");
        let src = format!("{d} var r; try {{ d(999).next(); r = 'no' }} catch (e) {{ r = e.name }} r");
        assert_eq!(value(&src), "RangeError", "{name}");
    }
}

#[test]
fn past_the_limit_the_error_can_be_caught_and_the_machine_goes_on() {
    for (name, d) in CHAINS {
        let src = format!(
            "{d} var r = [];
             for (var k = 0; k < 3; k++) {{ try {{ d(5000).next(); r.push('no') }} catch (e) {{ r.push(e.name) }} }}
             r.push(d(900).next().value);
             function N() {{ this.ok = new.target === N }} r.push(new N().ok);
             function* self() {{ try {{ me.next() }} catch (e) {{ yield e.name }} }} var me = self(); r.push(me.next().value);
             r.join()"
        );
        assert_eq!(
            value(&src),
            "RangeError,RangeError,RangeError,0,true,TypeError",
            "{name}"
        );
    }
}

#[test]
fn return_throw_and_break_close_the_deepest_chains() {
    for (name, d) in &CHAINS[..2] {
        let d = d
            .replace("{ if (n)", "{ try { if (n)")
            .replace("yield 0 }", "{ yield 0; yield 1 } } finally { closed++ } }");
        let src = format!(
            "var closed = 0; {d}
             var g = d(990); g.next(); var r = [g.return('R').value, closed]; closed = 0;
             g = d(990); g.next(); try {{ g.throw('T') }} catch (e) {{ r.push(e, closed) }} closed = 0;
             for (var x of d(990)) break; r.push(closed); closed = 0;
             try {{ for (var x of d(990)) throw 'B' }} catch (e) {{ r.push(e, closed) }} closed = 0;
             var [a] = d(990); r.push(closed);
             r.join()"
        );
        assert_eq!(value(&src), "R,991,T,991,991,B,991,991", "{name}");
    }
}

#[test]
fn a_native_between_two_generators_still_costs_a_native_level() {
    // `Array.from` runs the generator in a nested loop: that recursion keeps the native-depth cap.
    // The frames of a debug build are large, so this one test gets a large native stack.
    let value = |src: &str| text(steps_on(64 << 20, &[src], BIG));
    let d = "function* d(n) { if (n) yield Array.from(d(n - 1))[0]; else yield 0 }";
    assert_eq!(value(&format!("{d} d(100).next().value")), "0");
    let src = format!(
        "{d} var r = []; for (var k = 0; k < 3; k++) try {{ d(990).next() }} catch (e) {{ r.push(e.name) }} r.join()"
    );
    assert_eq!(value(&src), "RangeError,RangeError,RangeError");
}

#[test]
fn bound_functions_recurse_on_the_frame_stack() {
    // Each level used to take a native loop that no counter saw: wasm32 trapped at 437 levels.
    let f = "function f(n) { return n ? f.bind(null, n - 1)() : 'bottom' }";
    assert_eq!(value(&format!("{f} f(990)")), "bottom");
    assert_eq!(
        value(&format!(
            "{f} var r; try {{ f(5000) }} catch (e) {{ r = e.name }} r + f(5)"
        )),
        "RangeErrorbottom"
    );
    let c = "function C(n) { this.n = n ? new (C.bind(null, n - 1))().n + 1 : 0 }";
    assert_eq!(value(&format!("{c} new C(990).n")), "990");
}

#[test]
fn an_exception_survives_a_close_that_has_no_frame_left() {
    // `a` is suspended in a loop over `b` and gets a throw at every depth up to the limit. Closing `b`
    // takes one more frame; when there is none, the error of the close is dropped like any other.
    let src = "var log = [];
      function* b() { try { yield 1; yield 2 } finally { closed = true } }
      function* a() { for (var x of b()) yield x }
      function* p() { var [y = yield 'd'] = u() } function* u() { try { yield undefined } finally { closed = true } }
      var closed;
      function down(n, g) { if (n) return down(n - 1, g); try { g.throw('E') } catch (e) { return typeof e === 'string' ? e : e.name } }
      for (var mk of [a, p]) for (var n = 990; n < 1000; n++) { closed = false; var g = mk(); g.next(); var r;
        try { r = down(n, g) } catch (e) { r = 'none' } log.push(r + (closed ? '+' : '-')) }
      log.join()";
    let half = "E+,E+,E+,E+,E+,E+,E+,E-,RangeError-,none-";
    assert_eq!(value(src), format!("{half},{half}"));
}

#[test]
fn a_deep_chain_costs_fuel_in_proportion_to_its_depth() {
    let run = |depth: u32, values: u32| {
        let src = format!(
            "function* d(n) {{ if (n) yield* d(n - 1); else for (var i = 0; i < {values}; i++) yield i }}
             var c = 0; for (var x of d({depth})) c++; c"
        );
        let r = steps(&[&src], BIG);
        let fuel = r.fuel_used;
        assert_eq!(text(r), values.to_string());
        fuel
    };
    // The cost of one more value, at three depths.
    let per_value = |depth| (run(depth, 300) - run(depth, 100)) / 200;
    let (a, b, c) = (per_value(100), per_value(200), per_value(400));
    assert!(a >= 200, "every level is charged: {a}");
    assert!(b > a * 19 / 10 && b < a * 21 / 10, "{a} {b} {c}");
    assert!(c > b * 19 / 10 && c < b * 21 / 10, "{a} {b} {c}");
}

#[test]
fn fuel_runs_out_at_any_point_of_a_deep_chain() {
    let src = "function* d(n) { try { if (n % 3 == 0 && n) yield* d(n - 1); else if (n % 3 == 1) { for (var x of d(n - 1)) yield x }
         else if (n) { var [...a] = d(n - 1); yield* a } else { yield 1; yield 2 } } finally { c++ } }
       var c = 0; async function f() { for (var v of d(120)) { await null; if (v == 2) break } }
       f(); for (var v of d(120)) { try { throw v } catch (e) {} } var g = d(120); g.next(); g.return(1); c";
    let full = steps(&[src], BIG);
    let start = steps(&["0"], BIG).fuel_used;
    let span = full.fuel_used - start;
    // Two levels are still suspended at the `await` when the script's value is read.
    assert_eq!(text(full), "361");
    for i in 0..400 {
        let fuel = start + span * i / 400;
        let r = steps(&[src], Limits { fuel, ..BIG });
        assert!(
            matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)),
            "at {fuel}: {:?}",
            r.outcome
        );
    }
}

#[test]
fn memory_runs_out_at_any_point_of_a_deep_chain() {
    let src = "function* d(n) { var a = n, b = 'k' + n; if (n) yield* d(n - 1); else yield 1 }
       var all = [], r; try { while (true) { var g = d(300); g.next(); all.push(g) } } catch (e) { r = 'caught' } r";
    // From where the built-ins just fit.
    let base = steps(&["0"], BIG).mem_peak;
    for i in 0..60 {
        let memory = base + i * 9_973;
        let r = steps(&[src], Limits { memory, ..BIG });
        assert!(
            matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)),
            "at {memory}: {:?}",
            r.outcome
        );
    }
}

/// `junk()` allocates past the collector's threshold, so every call collects at least once: whatever a step
/// holds without a root is freed there and reading it panics.
const JUNK: &str =
    "function junk() { var n = 0; for (var i = 0; i < 3; i++) n += 'x'.repeat(1000000).length; return n / 3 }";

#[test]
fn collections_at_every_step_keep_what_generators_hold() {
    let src = format!(
        "{JUNK} var log = [];
         function box(s) {{ var o = {{ s: 'b' + s }}; junk(); return o }}
         function* d(n) {{
           var mine = box(n);
           try {{
             junk();
             if (n) {{ var r = yield* d(n - 1); junk(); log.push(r.s) }}
             else {{ var got = yield box('y1'); junk(); log.push(got.s); try {{ yield box('y2') }} catch (e) {{ junk(); log.push(e.s) }} yield box('y3') }}
             return box('r' + n)
           }} finally {{ junk(); log.push(mine.s) }}
         }}
         var g = d(3), r;
         r = g.next(box('n0')); junk(); log.push(r.value.s);
         r = g.next(box('n1')); junk(); log.push(r.value.s);
         r = g.throw(box('t')); junk(); log.push(r.value.s);
         r = g.next(box('n2')); junk(); log.push(r.value.s, r.done);
         g = d(2); g.next(); r = g.return(box('ret')); junk(); log.push(r.value.s, r.done);
         g = d(2); g.next(); try {{ g.throw(box('T')) }} catch (e) {{ junk(); log.push(e.s) }}
         log.join()"
    );
    let r = steps(&[&src], BIG);
    assert!(r.collections >= 40, "{}", r.collections);
    // The throw before the inner `try` is not caught: it reaches the top.
    assert_eq!(
        text(r),
        "by1,bn1,by2,bt,by3,b0,br0,b1,br1,b2,br2,b3,br3,true,b0,b1,b2,bret,true,b0,b1,b2,bT"
    );
}

#[test]
fn collections_in_every_consumer_of_a_generator() {
    // The result object, the value read from it, the array being built and the exception being passed
    // on are all alive only through what the engine roots.
    let src = format!(
        "{JUNK} var log = [];
         function* g(n) {{ try {{ for (var i = 0; i < n; i++) {{ junk(); yield {{ s: 'v' + i }} }} }} finally {{ junk(); log.push('f') }} }}
         function show(a) {{ junk(); log.push(a.map(function (o) {{ return o && o.s }}).join('')) }}
         show([...g(3), ...g(2)]); show(((...a) => a)(...g(3)));
         var [a, , ...b] = g(4); show([a, ...b]);
         var [c, d = (junk(), {{ s: 'dflt' }})] = g(1); show([c, d]);
         var [e] = g(2); show([e]);
         for (var x of g(3)) {{ junk(); show([x]); if (x.s === 'v1') break }}
         try {{ for (var x of g(3)) throw {{ s: 'body' + junk() }} }} catch (e) {{ show([e]) }}
         try {{ var [y = (() => {{ throw {{ s: 'pat' + junk() }} }})()] = (function* () {{ try {{ yield }} finally {{ junk() }} }})() }} catch (e) {{ show([e]) }}
         show(Array.from(g(2), function (o) {{ junk(); return {{ s: o.s + '!' }} }}));
         log.join()"
    );
    let r = steps(&[&src], BIG);
    assert!(r.collections >= 40, "{}", r.collections);
    assert_eq!(
        text(r),
        "f,f,v0v1v2v0v1,f,v0v1v2,f,v0v2v3,f,v0dflt,f,v0,v0,v1,f,f,body1000000,pat1000000,f,v0!v1!"
    );
}

#[test]
fn collections_inside_the_getters_of_a_result_passed_down_a_chain() {
    // `done` is a getter that collects, read once a level while nothing but the engine holds the result.
    let src = format!(
        "{JUNK} var n = 0;
         function it() {{ return {{ [Symbol.iterator]() {{ return this }}, i: 0,
           next(v) {{ junk(); var me = this; return {{ get done() {{ junk(); n++; return me.i > 2 }}, get value() {{ junk(); return {{ s: 'v' + me.i++ }} }} }} }},
           return(v) {{ junk(); return {{ get done() {{ junk(); return true }}, get value() {{ junk(); return {{ s: v.s + '-closed' }} }} }} }} }} }}
         function* d(k) {{ return k ? yield* d(k - 1) : yield* it() }}
         var g = d(4), out = []; for (var k = 0; k < 4; k++) {{ var r = g.next(); junk(); out.push(r.done, r.value.s) }}
         g = d(4); g.next(); r = g.return({{ s: 'R' }}); junk(); out.push(r.value.s, r.done); out.join() + ':' + n"
    );
    let r = steps(&[&src], BIG);
    assert!(r.collections >= 60, "{}", r.collections);
    let v = text(r);
    assert!(
        v.starts_with("false,v0,false,v1,false,v2,true,v3,R-closed,true:"),
        "{v}"
    );
}

#[test]
fn collections_across_awaits_with_a_chain_suspended() {
    let src = format!(
        "{JUNK} var log = [];
         function* d(n) {{ var o = {{ s: 'k' + n }}; try {{ if (n) yield* d(n - 1); else {{ junk(); yield {{ s: 'a' }}; junk(); yield {{ s: 'b' }} }} }} finally {{ junk(); log.push(o.s) }} }}
         async function f() {{ for (var x of d(2)) {{ junk(); var y = await {{ s: x.s + 'w' }}; junk(); log.push(x.s + y.s); if (x.s === 'b') return {{ s: 'end' }} }} }}
         async function* ag() {{ for (var x of d(1)) {{ junk(); yield x }} }}
         f().then(function (r) {{ junk(); log.push(r.s) }});
         (async function () {{ for await (var x of ag()) {{ junk(); log.push('ag' + x.s) }} }})();"
    );
    let r = steps(
        &[
            &src,
            "log.filter(s => !s.startsWith('ag')).join() + '|' + log.filter(s => s.startsWith('ag')).join()",
        ],
        BIG,
    );
    assert!(r.collections >= 20, "{}", r.collections);
    assert_eq!(text(r), "aaw,bbw,k0,k1,k2,end,k0,k1|aga,agb");
}

#[test]
fn the_return_of_a_yield_drops_the_operands_under_it() {
    // These left operands on the stack: the first panicked the engine, the others missed the close.
    let src =
        "function f() {} function* g() { for (var k in { a: 1, b: 2 }) { try { f(1, yield k) } finally { continue } } }
       var i = g(); i.next(); var r = i.return(3); r.value + ':' + r.done";
    assert_eq!(value(src), "b:false");
    let src = "var c = 0; function* s() { try { yield 1; yield 2 } finally { c++ } } function f() {}
       function* g() { for (var x of s()) f(1, [2, `${yield x}`]) } var i = g(); i.next(); i.return(3).value + ':' + c";
    assert_eq!(value(src), "3:1");
}

#[test]
fn where_quickjs_and_the_specification_differ() {
    // A `return` at a `yield` in the pattern of a `for-of` head closes the pattern's iterator and then the
    // loop's (ForIn/OfBodyEvaluation); QuickJS closes only the first.
    let src = "var log = []; function* s(n, v) { try { yield v } finally { log.push(n) } }
       function* g() { for (var [a = yield 1] of s('loop', s('pattern'))) ; }
       var i = g(); i.next(); i.return(); log.join()";
    assert_eq!(value(src), "pattern,loop");
    // An error from `next` itself never closes the iterator; QuickJS closes it in a spread.
    let src = "var c = 0; function it() { return { [Symbol.iterator]() { return this }, next() { throw 1 }, return() { c++; return {} } } }
       try { [...it()] } catch (e) {} try { Math.max(...it()) } catch (e) {} c";
    assert_eq!(value(src), "0");
    // A `throw` queued on an async generator that has finished by the time it is served rejects.
    let src = "var log = []; async function* g() { yield 1 } var i = g();
       i.next(); i.return('R').then(r => log.push(r.value)); i.next().then(r => log.push(r.done)); i.throw('E').catch(e => log.push(e));";
    assert_eq!(text(steps(&[src, "log.join()"], BIG)), "R,true,E");
}
