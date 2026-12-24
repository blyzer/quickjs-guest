//! Iterator helpers: the places the engine follows the current specification where QuickJS 0.18
//! differs or where the answer is easy to get wrong (what is rooted while user code runs, what
//! closes the underlying iterator, what a running helper accepts), and the resource limits.

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;

fn run_with(src: &str, limits: Limits) -> Report {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || Vm::run(&src, limits))
        .unwrap()
        .join()
        .unwrap()
}

fn ok(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Ok { value } => value,
        other => panic!("{src:?}: {other:?}"),
    }
}

fn text(src: &str) -> String {
    let v = ok(src);
    let inner = v
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .expect("a string result");
    inner.replace("\\\"", "\"").replace("\\\\", "\\")
}

/// A source iterator whose `next` allocates enough that the collector runs inside it, while the
/// helper (or the consumer) is holding a value of its own in a Rust local.
const GREEDY: &str = "var junk = function () { var a = []; for (var i = 0; i < 300; i++) a.push({ i: i, s: 'g' + i }); return a.length; }; \
    var greedy = function (n) { return { __proto__: Iterator.prototype, i: 0, next: function () { junk(); \
        return this.i < n ? { value: { n: this.i++ }, done: false } : { done: true }; } }; }; ";

fn collections(src: &str) -> u32 {
    run_with(src, Limits::default()).collections
}

#[test]
fn the_greedy_source_really_collects() {
    // The rooting tests below only mean something if a collection runs in the source's `next`.
    let n = collections(&format!("{GREEDY} greedy(40).toArray().length"));
    assert!(n >= 3, "expected collections while the source allocates, saw {n}");
}

/// A source whose `next` removes itself from the object on its first call and allocates: after
/// that the method is reachable only through the copy the consumer read once.
const SELF_DELETING: &str = "var junk = function () { var a = []; for (var i = 0; i < 400; i++) a.push({ i: i, s: 'd' + i }); return a.length; }; \
    var make = function () { var it = { __proto__: Iterator.prototype, i: 0 }; \
        Object.defineProperty(it, 'next', { configurable: true, writable: true, value: (function () { var made = []; return function () { \
            junk(); delete it.next; return this.i < 6 ? { value: this.i++, done: false } : { done: true }; }; })() }); return it; }; ";

#[test]
fn the_next_method_read_once_stays_alive_when_the_source_drops_it() {
    // `GetIteratorDirect` reads `next` once; the consumers and helpers keep that copy. If the
    // source removes the property and a collection runs, only the cached copy keeps it alive.
    for call in [
        "make().toArray().join()",
        "make().reduce(function (a, v) { junk(); return a + v; }, 0)",
        "(function () { var s = 0; make().forEach(function (v) { junk(); s += v; }); return s; })()",
        "make().some(function (v) { junk(); return v === 5; })",
        "make().every(function (v) { junk(); return v < 9; })",
        "make().find(function (v) { junk(); return v === 5; })",
        "make().map(function (v) { junk(); return v * 2; }).toArray().join()",
        "make().filter(function (v) { junk(); return v % 2; }).toArray().join()",
        "make().take(4).toArray().join()",
        "make().drop(2).toArray().join()",
        "make().flatMap(function (v) { junk(); return [v]; }).toArray().join()",
    ] {
        let src = format!("{SELF_DELETING} String({call})");
        let got = text(&src);
        assert_ne!(got, "", "{call}");
        assert!(!got.contains("TypeError"), "{call}: {got}");
    }
    assert_eq!(
        text(&format!("{SELF_DELETING} String(make().toArray().join())")),
        "0,1,2,3,4,5"
    );
}

#[test]
fn reduce_keeps_its_accumulator_alive_while_the_source_runs() {
    // The accumulator is a fresh object that only `reduce`'s own local holds when the source's
    // `next` (which allocates and collects) runs.
    let src = format!(
        "{GREEDY} var r = greedy(30).reduce(function (acc, v) {{ acc.list.push({{ n: v.n }}); return acc; }}, {{ list: [] }}); \
         var bad = 0; for (var i = 0; i < r.list.length; i++) if (r.list[i].n !== i) bad++; bad + ',' + r.list.length"
    );
    assert_eq!(text(&src), "0,30");
}

#[test]
fn reduce_without_an_initial_value_keeps_the_first_value_alive() {
    let src = format!(
        "{GREEDY} var r = greedy(20).reduce(function (acc, v) {{ acc.sum = (acc.sum || 0) + v.n; return acc; }}); r.sum + ',' + r.n"
    );
    assert_eq!(text(&src), "190,0");
}

#[test]
fn to_array_keeps_the_partial_array_alive_while_the_source_runs() {
    let src = format!(
        "{GREEDY} var r = greedy(40).toArray(); var bad = 0; for (var i = 0; i < r.length; i++) if (r[i].n !== i) bad++; bad + ',' + r.length"
    );
    assert_eq!(text(&src), "0,40");
}

#[test]
fn map_filter_and_take_hold_up_while_the_source_collects() {
    let src = format!(
        "{GREEDY} var r = greedy(60).map(function (v) {{ return {{ m: v.n * 2 }}; }}).filter(function (o) {{ return o.m % 4 === 0; }}).take(10).toArray(); \
         r.map(function (o) {{ return o.m; }}).join()"
    );
    assert_eq!(text(&src), "0,4,8,12,16,20,24,28,32,36");
}

#[test]
fn flat_map_holds_the_inner_iterator_while_both_sources_collect() {
    let src = format!(
        "{GREEDY} var r = greedy(6).flatMap(function (v) {{ return greedy(3); }}).toArray(); \
         var bad = 0; for (var i = 0; i < r.length; i++) if (r[i].n !== i % 3) bad++; bad + ',' + r.length"
    );
    assert_eq!(text(&src), "0,18");
}

#[test]
fn drop_and_the_early_exit_methods_survive_collections() {
    let src = format!(
        "{GREEDY} [greedy(20).drop(15).toArray().map(function (v) {{ return v.n; }}).join(), \
         greedy(20).find(function (v) {{ return v.n === 7; }}).n, \
         greedy(20).some(function (v) {{ return v.n === 9; }}), \
         greedy(20).every(function (v) {{ return v.n < 20; }})].join('|')"
    );
    assert_eq!(text(&src), "15,16,17,18,19|7|true|true");
}

#[test]
fn a_result_object_built_by_the_helper_survives_the_collection_it_triggers() {
    // `next` returns `{ value, done }` objects; with a tiny heap threshold every allocation of
    // the result object is a candidate for the collection that must keep it.
    let src = format!(
        "{GREEDY} var h = greedy(50).map(function (v) {{ return {{ k: v.n }}; }}); var a = []; var r; \
         while (!(r = h.next()).done) a.push(r.value.k); a.length + ',' + a[0] + ',' + a[49]"
    );
    assert_eq!(text(&src), "50,0,49");
}

#[test]
fn a_helper_reachable_only_through_another_object_keeps_its_state() {
    let src = "var holder = { it: [1, 2, 3, 4].values().map(function (x) { return { v: x }; }).filter(function (o) { return o.v > 1; }) }; \
        var junk = []; for (var i = 0; i < 4000; i++) junk.push({ i: i, t: 'q' + i }); junk = null; \
        var r = []; var n; while (!(n = holder.it.next()).done) r.push(n.value.v); r.join()";
    assert_eq!(text(src), "2,3,4");
}

#[test]
fn a_helper_running_inside_its_own_callback_cannot_be_reentered() {
    assert_eq!(
        text("var h; var r = []; h = [1, 2].values().map(function (x) { try { h.next(); } catch (e) { r.push(e.name); } try { h.return(); } catch (e) { r.push(e.name); } return x; }); h.next(); r.join()"),
        "TypeError,TypeError"
    );
}

#[test]
fn the_limit_of_take_and_drop_follows_the_specification() {
    // Finite and larger than 2^53 - 1 is a RangeError; 2^53 - 1 itself and infinity are not.
    assert_eq!(
        text("var r = []; [9007199254740991, Infinity, 9007199254740992, 1e300, NaN, -1].forEach(function (n) { try { [1].values().take(n); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()"),
        "ok,ok,RangeError,RangeError,RangeError,RangeError"
    );
}

#[test]
fn drop_reads_done_but_never_the_value_of_a_dropped_result() {
    assert_eq!(
        text("var log = []; var it = { __proto__: Iterator.prototype, n: 0, next: function () { var n = ++this.n; return n > 3 ? { done: true } : { done: false, get value() { log.push('v' + n); return n; } }; } }; it.drop(2).toArray(); log.join()"),
        "v3"
    );
}

#[test]
fn argument_validation_closes_the_underlying_iterator_before_reading_next() {
    let src = "var log = []; var it = { __proto__: Iterator.prototype, get next() { log.push('get next'); return function () { return { done: true }; }; }, return: function () { log.push('return'); return {}; } }; \
        try { it.map(); } catch (e) { log.push(e.name); } try { it.take(NaN); } catch (e) { log.push(e.name); } log.join()";
    assert_eq!(text(src), "return,TypeError,return,RangeError");
}

#[test]
fn array_iterator_next_rejects_a_helper_and_a_wrapper() {
    // Helper objects are `Class::Iter` values too; the array iterator must not accept them.
    assert_eq!(
        text("var next = Object.getPrototypeOf([].values()).next; var r = []; \
              [[1].values().map(function (x) { return x; }), Iterator.from({ next: function () { return { done: true }; } })].forEach(function (o) { try { next.call(o); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()"),
        "TypeError,TypeError"
    );
}

#[test]
fn the_constructor_is_abstract_but_subclassable() {
    assert_eq!(
        text("var r = []; try { new Iterator(); } catch (e) { r.push(e.name); } try { Iterator(); } catch (e) { r.push(e.name); } \
              class Sub extends Iterator {} r.push(new Sub() instanceof Iterator); r.join()"),
        "TypeError,TypeError,true"
    );
}

#[test]
fn a_pipeline_over_a_long_generator_is_fuel_bounded_not_unbounded() {
    // An infinite source under `take` finishes; without `take` the fuel limit stops it.
    assert_eq!(
        ok("function* nat() { var i = 0; while (true) yield i++; } nat().map(function (x) { return x * 2; }).take(5).toArray().join()"),
        "\"0,2,4,6,8\""
    );
    let limits = Limits {
        fuel: 200_000,
        ..Limits::default()
    };
    let r = run_with(
        "function* nat() { var i = 0; while (true) yield i++; } nat().map(function (x) { return x; }).toArray()",
        limits,
    );
    assert!(
        matches!(
            r.outcome,
            Outcome::Trap(Trap::OutOfFuel) | Outcome::Trap(Trap::OutOfMemory)
        ),
        "{:?}",
        r.outcome
    );
}
