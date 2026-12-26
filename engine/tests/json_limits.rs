//! `JSON.parse` and `JSON.stringify` against the limits: what they build outside the heap is counted while it
//! exists, also when script starts another call in the middle, it is given back however a call ends, and no
//! script gets much work for little fuel. A counting allocator measures what is really allocated; the engine
//! itself has no unsafe code: the allocator lives in this test binary only.
//!
//! What a call returns, and which values it keeps alive, is in `corpus/json-limits.js`.

mod stack;

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;
use stack::on_test_stack;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::{Duration, Instant};

const FUEL: u64 = 1 << 40;
const MB: u64 = 1_000_000;

thread_local! {
    static LIVE: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

fn add(n: usize) {
    let _ = LIVE.try_with(|l| {
        l.set(l.get() + n);
        let _ = PEAK.try_with(|p| p.set(p.get().max(l.get())));
    });
}

fn remove(n: usize) {
    let _ = LIVE.try_with(|l| l.set(l.get().saturating_sub(n)));
}

// SAFETY: every call goes to the system allocator unchanged; the counters are plain thread-local cells
// that never allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        add(l.size());
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        remove(l.size());
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        // The old and the new block both exist while the contents move.
        add(new);
        let q = System.realloc(p, l, new);
        remove(l.size());
        q
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Run `src`: the report, and the most bytes that were allocated at once.
fn run(src: &str, fuel: u64, memory: u64) -> (Report, u64) {
    // The counters are the thread's own.
    on_test_stack(|| {
        let before = LIVE.get();
        PEAK.set(before);
        let r = Vm::run(src, Limits { fuel, memory });
        (r, (PEAK.get() - before) as u64)
    })
}

fn value_of(r: &Report, src: &str) -> String {
    match &r.outcome {
        Outcome::Ok { value, .. } => value.clone(),
        other => panic!("{src}: {other:?}"),
    }
}

fn is_out_of_memory(r: &Report) -> bool {
    matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory))
}

#[test]
fn a_fresh_value_lives_while_to_json_is_looked_up() {
    // No stress: the trap allocates until a collection is due.
    const TRAP: &str = "for (let i = 0; i < 300000; i++) big = [i];";
    for (src, want) in [
        (
            format!(
                "var big; var P = new Proxy({{}}, {{ get(t) {{ {TRAP} return function () {{ return this.q; }}; }} }});
                 JSON.stringify({{ get a() {{ return Object.create(P); }} }})"
            ),
            r#""{}""#,
        ),
        (
            format!(
                "var big; Object.setPrototypeOf(BigInt.prototype, new Proxy({{}}, {{ get(t) {{ {TRAP}
                 return function () {{ 'use strict'; return String(this); }}; }} }}));
                 JSON.stringify({{ get a() {{ return 2n ** 100n; }} }})"
            ),
            r#""{\"a\":\"1267650600228229401496703205376\"}""#,
        ),
        (
            format!(
                "var big; JSON.stringify({{ toJSON() {{ var n = new Number(1); Object.setPrototypeOf(n, new Proxy({{}},
                 {{ get(t, k) {{ {TRAP} if (k === 'valueOf') return function () {{ return 7; }}; }} }})); return n; }} }})"
            ),
            r#""7""#,
        ),
    ] {
        let (r, _) = run(&src, FUEL, 64 * MB);
        assert_eq!(value_of(&r, &src), want, "{src}");
    }
}

/// Programs that hold several buffers or lists at once, more of them than the limit has room for.
const NESTED: &[(&str, &str)] = &[
    (
        "output",
        "var s = 'a'.repeat(1e6), d = 0;
         var o = [s, { toJSON() { if (d++ < 40) JSON.stringify(o); return 1; } }]; JSON.stringify(o).length",
    ),
    (
        "output, from a replacer",
        "var s = 'a'.repeat(1e6), d = 0;
         function f(k, v) { if (k === '1' && d++ < 40) JSON.stringify([s, 1], f); return v; }
         JSON.stringify([s, 1], f).length",
    ),
    (
        "names of the object",
        "var o = { get k0() { if (d++ < 60) JSON.stringify(o); throw 1; } }, d = 0;
         for (var i = 1; i < 10000; i++) o['k' + i] = 1; try { JSON.stringify(o) } catch (e) { 'caught' }",
    ),
    (
        "names a trap gives",
        "var a = [], d = 0; for (var i = 0; i < 10000; i++) a.push('k' + i);
         var p = new Proxy({}, { ownKeys() { return a } });
         Object.defineProperty(a, 10000, { get() { if (d++ < 60) JSON.stringify(p); throw 1; } });
         try { JSON.stringify(p) } catch (e) { 'caught' }",
    ),
    (
        "names of the replacer",
        "var a = []; for (var i = 0; i < 10000; i++) a.push('k' + i);
         var d = 0, o = { get k0() { if (d++ < 60) JSON.stringify(o, a); throw 1; } };
         try { JSON.stringify(o, a) } catch (e) { 'caught' }",
    ),
    (
        "names for a reviver",
        "var big = {}, d = 0; for (var i = 0; i < 10000; i++) big['k' + i] = 1;
         function go() { JSON.parse('[0,0]', function (k, v) {
           if (k === '0') this[1] = big; if (k === 'k0') { if (d++ < 60) go(); throw 1; } return v; }) }
         try { go() } catch (e) { 'caught' }",
    ),
];

#[test]
fn results_of_ten_million_characters_fit_in_the_default_memory() {
    // The text while it is made and the result take twice its size, whatever the size: no more is
    // needed because a buffer grows. A slow build does one large value for many small ones.
    let rows = if cfg!(debug_assertions) { 4_000 } else { 65_000 };
    let pad = if rows == 4_000 { 32 } else { 1 };
    for (src, want) in [
        (
            format!(
                "var a = []; for (var i = 0; i < {rows}; i++) a.push({{ id: i, name: 'User ' + i,
                 email: ('user' + i + '@example.com').repeat({pad}), active: true,
                 text: 'lorem ipsum dolor sit amet consectetur adipiscing elit sed do '.repeat({pad}) + i }});
                 JSON.stringify(a).length > 8400000"
            ),
            "true",
        ),
        ("JSON.stringify({ a: 'a'.repeat(1e7) }).length".into(), "10000008"),
        ("JSON.stringify('a'.repeat(2e7)).length".into(), "20000002"),
        (
            "var a = new Array(3e6).fill(1); JSON.stringify(a).length".into(),
            "6000001",
        ),
        ("JSON.stringify(new Uint8Array(1e6)).length".into(), "10888891"),
        (
            r#"JSON.parse('["\\n' + 'a'.repeat(8e6) + '\\nb"]')[0].length"#.into(),
            "8000003",
        ),
        // All in UTF-16, for its last unit.
        (
            r"JSON.stringify({ a: 'a'.repeat(9e6), b: '\u4e00' }).length".into(),
            "9000016",
        ),
    ] {
        let (r, real) = run(&src, FUEL, 64 << 20);
        assert_eq!(value_of(&r, &src), want, "{src}");
        // What an array takes while it grows is the heap's account.
        if !src.starts_with("var a") {
            assert!(
                real < r.mem_peak + r.mem_peak / 8 + 2 * MB,
                "{src}: {real} of {}",
                r.mem_peak
            );
        }
    }
}

#[test]
fn the_text_does_not_live_on_uncounted_while_a_reviver_runs() {
    // Only `parse` has the text, and a collection in the reviver frees the string.
    let src = r"var d = 0; var f = () => JSON.parse({ toString() { return '[' + d + ',\x22\u4e00\x22,' + ' '.repeat(2.2e6) + '0]' } },
        function (k, v) { if (k === '0') { var z = []; for (var i = 0; i < 3e5; i++) z = [i]; if (d++ < 8) f(); } return 0 }); f(); d";
    let (r, real) = run(src, FUEL, 64 * MB);
    assert_eq!(value_of(&r, src), "9");
    assert!(real < r.mem_peak + 10 * MB, "{real} of {}", r.mem_peak);
}

#[test]
fn what_nested_calls_hold_is_counted() {
    for (name, src) in NESTED {
        let (r, real) = run(src, FUEL, 10 * MB);
        assert!(is_out_of_memory(&r), "{name}: {:?}", r.outcome);
        assert!(real < 15 * MB, "{name}: {real} bytes under a limit of 10 MB");
        // With room for all of it the program ends, and what was counted is what there was.
        let (r, real) = run(src, FUEL, 4000 * MB);
        value_of(&r, name);
        assert!(
            real < r.mem_peak + r.mem_peak / 8 + 4 * MB,
            "{name}: {real} of {}",
            r.mem_peak
        );
    }
}

#[test]
fn one_call_counts_what_it_builds() {
    for src in [
        // Every unit becomes six.
        r"JSON.stringify('\x01'.repeat(2e6)).length",
        "JSON.stringify('a'.repeat(4e6)).length",
        r"JSON.stringify('\u4e00'.repeat(4e6)).length",
        "var a = []; for (var i = 0; i < 100000; i++) a.push('abcdefghijklmnop'); JSON.stringify(a, null, 4).length",
        "var k = 'k'.repeat(4e6), o = {}; o[k] = 1; JSON.stringify([o, o, o]).length",
        "JSON.stringify([JSON.rawJSON('1'.repeat(3e6)), 1]).length",
        r#"JSON.parse('"' + '\\n'.repeat(3e6) + '"').length"#,
        r#"JSON.parse('"' + 'a'.repeat(6e6) + '\\n"').length"#,
        r#"JSON.parse('"' + 'a'.repeat(6e6) + '"').length"#,
        r#"var n = '"' + 'a'.repeat(1e6) + '\\n'; var s = '1'; for (var i = 0; i < 5; i++) s = '{' + n + i + '":' + s + '}';
           JSON.parse(s), 1"#,
        "JSON.parse('1'.repeat(8e6))",
        r#"JSON.rawJSON('"' + '\\n'.repeat(2e6) + '"').rawJSON.length"#,
    ] {
        let (r, real) = run(src, FUEL, 4000 * MB);
        value_of(&r, src);
        assert!(
            real < r.mem_peak + r.mem_peak / 8 + 2 * MB,
            "{src}: {real} of {}",
            r.mem_peak
        );
        // Just too little: the run stops there, and has not allocated more.
        let works = |limit| {
            let (r, real) = run(src, FUEL, limit);
            assert!(
                real < limit + limit / 8 + 2 * MB,
                "{src}: {real} under a limit of {limit}"
            );
            if !is_out_of_memory(&r) {
                value_of(&r, src);
                assert!(r.mem_peak <= limit, "{src}: {} over a limit of {limit}", r.mem_peak);
            }
            !is_out_of_memory(&r)
        };
        if !works(r.mem_peak - 1) {
            continue;
        }
        // It came by with less, as garbage was collected when there was no room for it. That has an end.
        let (mut low, mut high) = (r.mem_peak / 2, r.mem_peak - 1);
        assert!(!works(low), "{src}: works with half of what it took");
        while high - low > r.mem_peak / 500 {
            let middle = (low + high) / 2;
            match works(middle) {
                true => high = middle,
                false => low = middle,
            }
        }
    }
}

#[test]
fn every_exit_gives_back_what_was_counted() {
    let big = "var s = 'x'.repeat(5e4), big = {}; for (var i = 0; i < 2000; i++) big['k' + i] = 1;
               var names = Object.keys(big);";
    for call in [
        "JSON.stringify([s, big])",
        "JSON.stringify([s, big], null, 10)",
        "JSON.stringify([s, big], names)",
        "JSON.stringify([s, 1n])",
        "JSON.stringify([s, { a: big, get b() { throw 1; } }])",
        "JSON.stringify([s, { a: big, get b() { throw 1; } }], names.concat('a', 'b'))",
        "JSON.stringify([s, big], (k, v) => { if (k === 'k7') throw 1; return v; })",
        "var o = [s, big]; o[2] = { a: 1, o }; JSON.stringify(o)",
        "var o = []; for (var j = 0; j < 600; j++) o = { a: o, s: 1 }; JSON.stringify([s, o])",
        "JSON.stringify([s, { toJSON() { JSON.stringify([s, big, { get a() { throw 1; } }]) } }])",
        "JSON.stringify([s, big, { toJSON() { JSON.stringify([s, big]); return big; } }])",
        "JSON.stringify(1, { __proto__: null })",
        "var p = new Proxy(names, { get(t, k) { if (k === '1500') throw 1; return t[k]; } }); JSON.stringify(1, p)",
        "JSON.stringify([s], null, { __proto__: String.prototype })",
        "var n = new Number(1); n.valueOf = () => { throw 1; }; JSON.stringify([s], names, n)",
        r#"JSON.parse('["' + s + '\\n"]')"#,
        r#"JSON.parse('["' + s + '\\q"]')"#,
        r#"JSON.parse('["' + s + '\\u00')"#,
        r#"JSON.parse('["' + s + '\\n')"#,
        r#"JSON.parse('{"' + s + '\\n":1 x')"#,
        r#"JSON.rawJSON('"' + s + '\\q"')"#,
        "JSON.parse(JSON.stringify([s, big]), (k, v) => v)",
        "JSON.parse(JSON.stringify([s, big]), (k, v) => { if (k === 'k7') throw 1; return v; })",
        "JSON.parse(JSON.stringify([s, big]), (k, v) => { if (k === 'k7') JSON.parse('[1', x => x); return v; })",
    ] {
        // 50 calls leave no more behind than one does. Anything kept would add up to more than there is.
        let src = format!("{big} for (var i = 0; i < 50; i++) try {{ {call} }} catch (e) {{}} 1");
        let (r, _) = run(&src, FUEL, 4 * MB);
        assert_eq!(value_of(&r, &src), "1", "{call}");
    }
}

#[test]
fn the_levels_of_a_value_share_the_replacers_names() {
    let src = "var a = []; for (var i = 0; i < 1e5; i++) a.push('k' + i);
               var o = { get a() { throw 1 } }; for (var i = 0; i < 400; i++) o = { a: o }; a[0] = 'a';
               try { JSON.stringify(o, a) } catch (e) { e }";
    let (r, real) = run(src, FUEL, 30 * MB);
    assert_eq!(value_of(&r, src), "1");
    assert!(real < 34 * MB, "{real}");
}

#[test]
fn the_space_argument_costs_nothing_for_its_length() {
    // `x` makes the string flat, which is paid for once.
    let src = |n: u32, call: &str| {
        format!("var s = 'abcdefgh'; for (var i = 0; i < {n}; i++) s += s; var x = s.charCodeAt(3); {call}; 1")
    };
    let extra = |n| {
        let (with, real) = run(&src(n, "JSON.stringify(1, null, s)"), FUEL, 64 * MB);
        let (without, base) = run(&src(n, "x"), FUEL, 64 * MB);
        (with.fuel_used - without.fuel_used, real - base)
    };
    let ((fuel, _), (fuel_long, real_long)) = (extra(3), extra(20));
    assert_eq!(fuel, fuel_long);
    assert!(real_long < 100_000, "{real_long} bytes allocated to read ten units");
}

#[test]
fn a_long_replacer_array_takes_time_in_proportion() {
    // A search through all earlier names for each new one takes minutes here.
    for name in ["'k' + i", "i * 7"] {
        let array = format!("var a = []; for (var i = 0; i < 200000; i++) a.push({name})");
        let (r, real_before) = run(&array, FUEL, 64 * MB);
        let counted_before = r.mem_peak;
        let start = Instant::now();
        let src = format!("{array}; JSON.stringify({{}}, a)");
        let (r, real) = run(&src, FUEL, 64 * MB);
        assert_eq!(value_of(&r, &src), r#""{}""#);
        assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
        // The strings and atoms themselves are the heap's.
        let (real, counted) = (real - real_before, r.mem_peak - counted_before);
        assert!(real < counted + counted / 2, "{real} of {counted}");
    }
}

#[test]
fn the_search_for_a_cycle_is_charged() {
    // Each object at the bottom is looked for among those around it.
    let fuel = |depth: u32| {
        let src = format!(
            "var a = []; for (var i = 0; i < 10000; i++) a.push({{}}); for (var i = 0; i < {depth}; i++) a = [a];
             JSON.stringify(a).length > 1"
        );
        let (r, _) = run(&src, FUEL, 64 * MB);
        assert_eq!(value_of(&r, &src), "true");
        r.fuel_used
    };
    let (flat, deep) = (fuel(0), fuel(500));
    assert!(deep > flat + 10000 * 500 / 16, "{flat} {deep}");
}

/// A text that is read once more after a collection is paid for once more, also for what makes no values.
#[test]
fn the_second_reading_of_a_text_is_paid_for() {
    let second = |spaces: u64| {
        let src = format!(
            "let t = '[' + ' '.repeat({spaces}) + '{{}},'.repeat(20000) + '1]', g = []; t.charCodeAt(5);
             for (let i = 0; i < 9000; i++) g = [i, g.length]; JSON.parse(t).length"
        );
        let run = |memory| on_test_stack(|| Vm::run(&src, Limits { fuel: FUEL, memory }));
        let works = |memory| matches!(run(memory).outcome, Outcome::Ok { .. });
        let (mut low, mut high) = (MB, 16 * MB);
        while high - low > 2000 {
            let middle = (low + high) / 2;
            match works(middle) {
                true => high = middle,
                false => low = middle,
            }
        }
        run(high).fuel_used - run(16 * MB).fuel_used
    };
    let (short, long) = (second(0), second(400_000));
    assert!(short > 50_000, "read once: {short}");
    // One unit of fuel for eight characters, and a little for the garbage that waits.
    assert!(long > short + 400_000 / 8, "{short}, with spaces {long}");
}
