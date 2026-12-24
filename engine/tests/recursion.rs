//! Deep recursion through `super(...)`, async functions and generators: what the differential
//! corpus cannot show. `super(...)` and async functions run on the interpreter's own frame stack,
//! so their depth is the frame limit (1000), not the native-stack budget that nested callbacks
//! share (120). A generator that delegates to another still resumes it on the native stack, one
//! level of that budget each, so those chains stop at 119 levels. Past a limit the answer is a
//! `RangeError` that can be caught, and the machine goes on working: the `new.target` and
//! generator stacks are back in step, and nothing leaks into the next call.

use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;

fn steps(srcs: &[&str], limits: Limits) -> Report {
    let owned: Vec<String> = srcs.iter().map(|s| s.to_string()).collect();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            let refs: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
            Vm::run_steps(&refs, limits)
        })
        .unwrap()
        .join()
        .unwrap()
}

fn big() -> Limits {
    Limits {
        fuel: u64::MAX,
        memory: 256 << 20,
    }
}

fn value(srcs: &[&str]) -> String {
    match steps(srcs, big()).outcome {
        // A string result comes back JSON-quoted.
        Outcome::Ok { value } => value.trim_matches('"').to_string(),
        other => panic!("{srcs:?}: {other:?}"),
    }
}

/// A class chain `depth` levels deep, as a program that defines `C` and `Top` (the chain's top).
fn chain(depth: u32, body: &str) -> String {
    format!(
        "var C = class {{ constructor() {{ this.n = 0 }} }};
         for (var i = 0; i < {depth}; i++) {{
           C = (function (P) {{ return class extends P {{ constructor() {{ super(); this.n = this.n + 1; {body} }} }} }})(C);
         }}
         var Top = C;"
    )
}

#[test]
fn super_chains_run_as_deep_as_plain_calls() {
    // 990 derived classes: 991 frames with the script's own, under the 1000-frame limit.
    let src = format!("{} new Top().n", chain(990, ""));
    assert_eq!(value(&[&src]), "990");
}

#[test]
fn a_super_chain_past_the_frame_limit_is_a_catchable_range_error() {
    let src = format!(
        "{} var r = []; for (var k = 0; k < 3; k++) {{ try {{ new Top(); r.push('no') }} catch (e) {{ r.push(e.name) }} }} r.join()",
        chain(1100, "")
    );
    assert_eq!(value(&[&src]), "RangeError,RangeError,RangeError");
}

#[test]
fn after_a_super_chain_overflows_new_target_and_construction_still_work() {
    let src = format!(
        "{}
         var r = [];
         try {{ new Top() }} catch (e) {{ r.push(e.name) }}
         function NT() {{ this.ok = new.target === NT }}
         class A {{ constructor() {{ this.nt = new.target === B }} }}
         class B extends A {{ constructor() {{ super() }} }}
         r.push(new NT().ok, new B().nt, Reflect.construct(B, [], NT).nt);
         // and a short chain of the same shape
         var D = class {{ constructor() {{ this.n = 0 }} }};
         for (var j = 0; j < 40; j++) D = (function (P) {{ return class extends P {{ constructor() {{ super(); this.n = this.n + 1 }} }} }})(D);
         r.push(new D().n); r.join()",
        chain(1100, "")
    );
    assert_eq!(value(&[&src]), "RangeError,true,true,false,40");
}

#[test]
fn a_super_chain_survives_collections_in_the_middle() {
    let src = format!(
        "{} var o = new Top(); o.n",
        chain(
            600,
            "var junk = []; for (var j = 0; j < 60; j++) junk.push({ j: j, s: 'x' + j, a: [j] }); this.keep = junk.length"
        )
    );
    assert_eq!(value(&[&src]), "600");
}

#[test]
fn an_error_thrown_at_the_bottom_of_a_deep_super_chain_unwinds_every_frame() {
    let src = "
      class A { constructor(d) { if (d) throw new Error('bottom') } }
      var C = A;
      for (var i = 0; i < 800; i++) C = (function (P) { return class extends P { constructor(d) { super(d) } } })(C);
      var r = [];
      for (var k = 0; k < 4; k++) { try { new C(k % 2 == 0) ; r.push('ok') } catch (e) { r.push(e.message) } }
      r.join()";
    assert_eq!(value(&[src]), "bottom,ok,bottom,ok");
}

#[test]
fn async_chains_run_as_deep_as_plain_calls() {
    let src = "var r = 'pending'; async function f(n) { if (n) { var x = await f(n - 1); return x + 1 } return 0 }
               f(900).then(function (v) { r = 'ok' + v }, function (e) { r = String(e) });";
    assert_eq!(value(&[src, "r"]), "ok900");
    let src = "var r = 'pending'; async function f(n) { if (n) return f(n - 1); return 'bottom' }
               f(900).then(function (v) { r = 'ok' + v }, function (e) { r = String(e) });";
    assert_eq!(value(&[src, "r"]), "okbottom");
}

#[test]
fn an_async_chain_past_the_frame_limit_rejects_and_the_machine_goes_on() {
    let src = "var r = 'pending'; async function f(n) { if (n) { return await f(n - 1) } return 'ok' }
               f(5000).then(function (v) { r = v }, function (e) { r = e.name });";
    assert_eq!(value(&[src, "r"]), "RangeError");
    // The same machine, a second run: a short chain works and so do plain async calls.
    let src2 = "var r2 = 'pending'; async function g(n) { if (n) return (await g(n - 1)) + 1; return 0 }
                g(50).then(function (v) { r2 = v });";
    assert_eq!(value(&[src, "r", src2, "r2"]), "50");
}

#[test]
fn async_chains_survive_collections_in_the_middle() {
    let src = "var r = 'pending';
      async function f(n) { var junk = []; for (var j = 0; j < 50; j++) junk.push({ j: j, s: 'x' + j }); if (n) { var x = await f(n - 1); return x + junk.length } return 0 }
      f(500).then(function (v) { r = v }, function (e) { r = String(e) });";
    assert_eq!(value(&[src, "r"]), "25000");
}

#[test]
fn a_deep_async_chain_that_throws_at_the_bottom_rejects_every_level() {
    let src = "var seen = 0, r = 'pending';
      async function f(n) { try { if (n) return await f(n - 1); throw new Error('bottom') } finally { seen = seen + 1 } }
      f(700).then(function () { r = 'no' }, function (e) { r = e.message + ':' + seen });";
    assert_eq!(value(&[src, "r"]), "bottom:701");
}

// ---- generators: `yield*` and `for-of` over a generator resume it directly, one native level a step

/// A chain of `depth` generators, each delegating to the next with `how` (`yield*` or `for-of`),
/// as a program that defines `chain` (the top generator function).
fn gen_chain(how: &str) -> &'static str {
    match how {
        "star" => "function* d(n) { if (n) yield* d(n - 1); yield n }",
        _ => "function* d(n) { if (n) { for (var x of d(n - 1)) yield x } yield n }",
    }
}

#[test]
fn generator_chains_run_a_hundred_levels_deep_both_ways() {
    for how in ["star", "for"] {
        let src = format!(
            "{} var c = 0, s = 0; for (var x of d(110)) {{ c++; s += x }} c + ':' + s",
            gen_chain(how)
        );
        assert_eq!(value(&[&src]), "111:6105", "{how}");
    }
}

#[test]
fn a_generator_chain_past_the_budget_is_a_catchable_range_error_and_the_machine_goes_on() {
    for how in ["star", "for"] {
        let src = format!(
            "{} var r = [];
             for (var k = 0; k < 3; k++) {{
               try {{ var c = 0; for (var x of d(400)) c++; r.push('no' + c) }} catch (e) {{ r.push(e.name) }}
             }}
             // the generator stack and the frame stack are back in step: a short chain still runs
             var c2 = 0; for (var y of d(20)) c2++; r.push(c2);
             function* plain() {{ yield 1; yield 2 }} r.push([...plain()].join('')); r.join()",
            gen_chain(how)
        );
        assert_eq!(value(&[&src]), "RangeError,RangeError,RangeError,21,12", "{how}");
    }
}

#[test]
fn a_generator_chain_survives_collections_in_the_middle() {
    // Every level allocates before and after it delegates; the collector runs under the chain.
    let src = "function* d(n) {
         var junk = []; for (var i = 0; i < 30; i++) junk.push({ a: [i], s: 's' + i });
         if (n) yield* d(n - 1);
         yield junk.length + n;
         var more = []; for (var j = 0; j < 30; j++) more.push('m' + j);
       }
       var t = 0, c = 0; for (var x of d(100)) { t += x; c++; } t + ':' + c";
    assert_eq!(value(&[src]), "8080:101");
}

#[test]
fn a_throw_at_the_bottom_of_a_deep_generator_chain_reaches_every_level_and_the_top() {
    let src = "var seen = 0;
       function* d(n) {
         try { if (n) yield* d(n - 1); else throw new Error('bottom'); }
         catch (e) { seen++; throw e }
       }
       var r; try { for (var x of d(100)) {} r = 'none' } catch (e) { r = e.message }
       r + ':' + seen";
    assert_eq!(value(&[src]), "bottom:101");
}

#[test]
fn return_and_throw_through_a_delegation_chain_close_every_level() {
    // `return` and `throw` on the outermost generator travel down the `yield*` chain.
    let src = "var closed = 0;
       function* d(n) { try { if (n) yield* d(n - 1); yield n } finally { closed++ } }
       var g = d(60); g.next(); var r1 = g.return(7).value;
       var h = d(60); h.next(); var r2; try { h.throw(new Error('t')) } catch (e) { r2 = e.message }
       r1 + ':' + r2 + ':' + closed";
    assert_eq!(value(&[src]), "7:t:122");
}

#[test]
fn a_replaced_next_and_a_borrowed_next_still_go_through_the_call() {
    // The direct resume is only for the intrinsic `next`; anything else is an ordinary call.
    let src = "function* g() { yield 1; yield 2 }
       var it = g(); var calls = 0; var real = it.next;
       it.next = function (v) { calls++; return real.call(this, v) };
       var a = []; for (var x of it) a.push(x);
       var r = [a.join(), calls];
       var fake = { next: Object.getPrototypeOf(g.prototype).next, [Symbol.iterator]() { return this } };
       try { for (var y of fake) {} r.push('no') } catch (e) { r.push(e.name) }
       r.join('|')";
    assert_eq!(value(&[src]), "1,2|3|TypeError");
}
