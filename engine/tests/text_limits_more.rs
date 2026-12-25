//! The text built-ins, sorting and the symbol registry stay inside both limits: what they really allocate
//! follows the limit, whatever a script hands them, and reading a text costs fuel in proportion to it.

mod stack;

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;
use stack::on_test_stack;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static LIVE: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

/// Counts what is allocated. One request far over any limit here is refused at once, instead of filling the
/// memory of the machine that runs the tests.
struct Counting;

const REFUSE: usize = 1 << 30;

fn add(n: usize) {
    let _ = LIVE.try_with(|l| {
        l.set(l.get() + n);
        let _ = PEAK.try_with(|p| p.set(p.get().max(l.get())));
    });
}

fn remove(n: usize) {
    let _ = LIVE.try_with(|l| l.set(l.get().saturating_sub(n)));
}

// SAFETY: every call goes to the system allocator unchanged or fails; the counters are plain thread-local
// cells that never allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if l.size() > REFUSE {
            return std::ptr::null_mut();
        }
        add(l.size());
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        remove(l.size());
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        if new > REFUSE {
            return std::ptr::null_mut();
        }
        add(new);
        let q = System.realloc(p, l, new);
        remove(l.size());
        q
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const MB: u64 = 1 << 20;

/// The report of `src`, and the most bytes that were allocated at once.
fn run(src: &str, fuel: u64, memory: u64) -> (Report, u64) {
    // The counters are the thread's own.
    on_test_stack(|| {
        let before = LIVE.get();
        PEAK.set(before);
        let r = Vm::run(src, Limits { fuel, memory });
        (r, (PEAK.get() - before) as u64)
    })
}

fn value(src: &str, memory: u64) -> (String, Report) {
    let (r, _) = run(src, u64::MAX, memory);
    match &r.outcome {
        Outcome::Ok { value } => (value.clone(), r),
        other => panic!("{src}: {other:?}"),
    }
}

/// Programs that make or keep far more than they were given: each stops at a limit, and never held more than
/// a small multiple of it. Every one of them held hundreds of megabytes, or made one request the machine
/// cannot serve.
#[test]
fn real_memory_follows_the_limit() {
    let sorted = "k === 'length' ? 4294967295 : 1";
    let programs = [
        (
            "a template that repeats the text before the match",
            "var t = '$`'.repeat(20000), s = 'b'.repeat(200000) + 'a'; s.replace('a', t).length".to_string(),
        ),
        (
            "a template that repeats a long pattern",
            "var p = 'b'.repeat(40000); (p + p).replaceAll(p, '$&'.repeat(40000)).length".into(),
        ),
        (
            "the same with a regexp",
            "var t = '$`'.repeat(20000), s = 'b'.repeat(200000) + 'a'; s.replace(/a/, t).length".into(),
        ),
        (
            "a rope of a gigabyte",
            "var s = 'abcdefghijklmnopqrstuvwxyz\\u0100'; while (s.length < 5e8) s += s; s.charCodeAt(0)".into(),
        ),
        (
            "a narrow rope of a gigabyte",
            "var s = 'abcdefghijklmnopqrstuvwxyzabcdef'; while (s.length < 5e8) s += s; s.charCodeAt(0)".into(),
        ),
        (
            "sort by text",
            format!("[].sort.call(new Proxy({{}}, {{has() {{ return true }}, get(t, k) {{ return {sorted} }}}}))"),
        ),
        (
            "toSorted with a comparator",
            format!("[].toSorted.call(new Proxy({{}}, {{get(t, k) {{ return {sorted} }}}}), (a, b) => a - b)"),
        ),
        (
            "quotes in an attribute",
            "'x'.anchor('\"'.repeat(7000000))".into(),
        ),
        ("escaped text", "RegExp.escape(' '.repeat(7000000)).length".into()),
        (
            "every match of an exec that never ends",
            "var m = {0: 'a'}; RegExp.prototype[Symbol.match].call({flags: 'g', exec() { return m }}, 'a')".into(),
        ),
        (
            "every result of an exec that never ends",
            "var m = {0: 'a'}; RegExp.prototype[Symbol.replace].call({flags: 'g', exec() { return m }}, 'a', 'b')"
                .into(),
        ),
        (
            "a match with four billion groups",
            "var m = {0: 'a', length: 4294967295}; RegExp.prototype[Symbol.replace].call({flags: '', exec() { return m }}, 'a', 'b')"
                .into(),
        ),
        (
            "the same in split",
            "class R extends RegExp {} R.prototype.exec = function () { this.lastIndex = 1; return {0: 'a', length: 4294967295} }; 'aa'.split(new R('a'))"
                .into(),
        ),
        (
            "the receivers of nested calls",
            "var d = 0; function f() { return d++ > 60 ? 0 : String.prototype.indexOf.call({toString() { return 'a'.repeat(3e6) + d }}, 'x', {valueOf() { return f() }}) } f()"
                .into(),
        ),
        (
            "the patterns of nested calls",
            "var d = 0; function f() { return d++ > 60 ? 0 : 'abc'.includes({toString() { return 'a'.repeat(3e6) + d }}, {valueOf() { return f() }}) } f()"
                .into(),
        ),
        (
            "the sources of nested calls",
            "var d = 0; function f() { return d++ > 60 ? '' : RegExp.prototype.toString.call({get source() { return 'a'.repeat(3e6) + d }, get flags() { f(); return '' }}) } f()"
                .into(),
        ),
        (
            "the unfinished texts of nested calls",
            "var s = 'x'.repeat(1e6), d = 0; function f() { if (d++ < 60) String.raw({raw: {length: 2, 0: s, get 1() { return f() }}}); return '' } f()"
                .into(),
        ),
        (
            "the unfinished replacements of nested calls",
            "var s = 'a' + 'x'.repeat(1e6) + 'a', d = 0; function f(m, at) { if (at && d++ < 60) s.replaceAll('a', f); return '' } f(0, 1)"
                .into(),
        ),
    ];
    let mut bad = Vec::new();
    for (what, src) in &programs {
        let (r, real) = run(src, 100_000_000, 16 * MB);
        println!("{what:50} {:?} {:.1} MB", r.outcome, real as f64 / MB as f64);
        if !matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)) {
            bad.push(format!("{what}: {:?}", r.outcome));
        }
        assert!(r.mem_peak <= 16 * MB);
        // A list doubles, and a table has room to spare: four times the limit is generous for both.
        if real > 64 * MB {
            bad.push(format!("{what}: {real} bytes allocated under a limit of 16 MB"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// An array-like of undefined values has nothing to keep: only the time to look at them is spent.
#[test]
fn undefined_values_are_counted_and_not_kept() {
    for src in [
        "[].toSorted.call({length: 4294967295})",
        "[].sort.call(new Proxy({length: 4294967295}, {has() { return true }}))",
    ] {
        let (r, real) = run(src, 3_000_000, 16 * MB);
        assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
        assert!(real < 4 * MB, "{src}: {real}");
    }
}

/// Reading a text costs a sixteenth of its length at least, whether anything in it changes or not.
#[test]
fn a_text_that_is_read_is_paid_for() {
    let n = 160_000;
    let cost = |text: &str, call: &str| {
        let fuel = |call: &str| {
            let src = format!("var s = {text}, r; s.charCodeAt(0); try {{ {call} }} catch (e) {{}} 0");
            value(&src, 1 << 32).1.fuel_used
        };
        fuel(call) - fuel("")
    };
    let long = format!("'a'.repeat({n})");
    let wide = format!("'\\u4e00'.repeat({n})");
    for (text, call) in [
        (&long, "s.toLowerCase()"),
        (&long.to_uppercase().replace("REPEAT", "repeat"), "s.toUpperCase()"),
        (&wide, "s.toLowerCase()"),
        (&wide, "s.toUpperCase()"),
        (&format!("' '.repeat({n}) + 'x'"), "s.trimStart()"),
        (&format!("' '.repeat({n}) + 'x'"), "s.trim()"),
        (&format!("'x' + ' '.repeat({n})"), "s.trimEnd()"),
        (&format!("' '.repeat({n})"), "s.trim()"),
        (&long, "s.normalize()"),
        (&long, "s.localeCompare('b')"),
        (&long, "'b'.localeCompare(s)"),
        (&long, "s.isWellFormed()"),
        (&wide, "s.isWellFormed()"),
        (&wide, "s.toWellFormed()"),
        (&long, "s.includes('b')"),
        (&long, "s.indexOf('b')"),
        (&long, "s.lastIndexOf('b')"),
        (&long, "s.startsWith(s)"),
        (&long, "s.endsWith(s)"),
        (&long, "s.split('b')"),
        (&long, "s.replace('b', '')"),
        (&long, "s.replaceAll('b', '')"),
        (&long, "s.slice(1)"),
        (&long, "s.substring(1)"),
        (&long, "s.substr(1)"),
        (&long, "s.bold()"),
        (&long, "'b'.anchor(s)"),
        (&long, "'b'.replace('b', s)"),
        (&long, "'b'.replace(/b/, s)"),
        (&long, "String.raw({raw: [s]})"),
        (&long, "Symbol.for(s)"),
        (&long, "Symbol(s).toString()"),
        (&long, "RegExp.escape(s)"),
        (&long, "'b'.replaceAll({flags: s, [Symbol.match]: 1}, '')"),
        (
            &long,
            "RegExp.prototype[Symbol.match].call({flags: s, exec() { return null }}, '')",
        ),
    ] {
        let paid = cost(text, call);
        assert!(paid >= n / 16, "{call}: {paid} for {n} units");
    }
    // A symbol takes no copy of its text, but room for one.
    let paid = cost(&long, "Symbol(s)");
    assert!(paid >= n / 64, "Symbol: {paid}");
    // Long keys that differ at the end only: each step down the table reads both.
    let keys = "for (var i = 0; i < 64; i++) Symbol.for(s + i);";
    let paid = cost(&long, &format!("{keys} Symbol.for(s + 'x')")) - cost(&long, keys);
    assert!(paid >= 5 * n / 16, "{paid}");
}

/// A name that is never closed is looked for once. Without that this takes minutes, or hours, here.
#[test]
fn a_template_is_expanded_in_linear_time() {
    let src = |n: u32| format!("'a'.replace(/(?<n>a)/, '$<'.repeat({n})).length");
    let (small, large) = (value(&src(100_000), 64 * MB), value(&src(400_000), 64 * MB));
    assert_eq!((small.0.as_str(), large.0.as_str()), ("200000", "800000"));
    let ratio = large.1.fuel_used as f64 / small.1.fuel_used as f64;
    assert!((3.0..=5.0).contains(&ratio), "{ratio}");
}

/// A leaf that a rope holds many times is visited as often: 64,000 of them here, and four cost at least one.
#[test]
fn the_leaves_of_a_rope_are_paid_for() {
    let src = |times: u32| {
        format!("var t = 'x'.repeat(32); for (var i = 0; i < 1000; i++) t += 'y'; for (var i = 0; i < 6; i++) t += t; for (var i = 0; i < {times}; i++) (t + i).charCodeAt(0); t.length")
    };
    let fuel = |times| value(&src(times), 64 * MB).1.fuel_used;
    let one = (fuel(11) - fuel(1)) / 10;
    assert!(one >= 16_000, "{one}");
}

/// What a method counted for its buffer is there again for the next one, however the method ended.
#[test]
fn a_buffer_is_given_back_however_the_method_ends() {
    for attempt in [
        "s.replaceAll('b', function () { throw 1 })",
        "s.replace(/b/g, function () { throw 1 })",
        "s.replace(/(?<n>b)/g, {toString() { return '$`$<n>$`' }})",
        "String.raw({raw: {length: 2, 0: s, get 1() { throw 1 }}})",
        "RegExp.prototype[Symbol.replace].call({flags: '', exec() { return {0: 'b', index: 9, length: 1, groups: {get n() { throw 1 }}} }}, s, '$`$\\'$<n>')",
        "list.sort(function () { throw 1 })",
        "list.toSorted(function (a, b) { return a - b })",
        "list.toSorted()",
        "s.anchor('\"')",
        "String(new RegExp(s.slice(0, 1000)))",
        "RegExp.escape(s)",
    ] {
        let src = |times: u32| {
            format!("var s = 'a'.repeat(50000) + 'bb' + 'a'.repeat(50000), list = Array.from({{length: 5000}}, (_, i) => i * 7919 % 5000), n = 0; for (var i = 0; i < {times}; i++) try {{ {attempt} }} catch (e) {{ if (e !== 1) throw e }} finally {{ n++ }} n")
        };
        let (_, one) = value(&src(1), 64 * MB);
        // Room for the garbage that waits for a collection, and not for sixty buffers.
        let (n, _) = value(&src(60), one.mem_peak + 2 * MB);
        assert_eq!(n, "60", "{attempt}");
    }
}

/// The registry keeps its symbols and what it counts for them.
#[test]
fn registered_symbols_are_counted() {
    let peak = |n: u32| {
        value(
            &format!("for (var i = 0; i < {n}; i++) Symbol.for('k' + i); 0"),
            64 * MB,
        )
        .1
        .mem_peak
    };
    let each = (peak(20_000) - peak(10_000)) / 10_000;
    assert!(each >= 100, "{each}");
}

/// Where QuickJS differs from the specification, so `corpus/text-limits.js` cannot say it.
#[test]
fn escapes_keep_pairs_and_name_line_terminators() {
    for (src, want) in [
        (
            r#"RegExp.escape("\ud83d\ude00\ud83d") === "\ud83d\ude00\\ud83d""#,
            "true",
        ),
        (r#"RegExp("\\\n[\\\n/]/").source"#, r#""\\n[\\n/]\\/""#),
        (r#"RegExp("\u2028\\\u2029\r").source"#, r#""\\u2028\\u2029\\r""#),
    ] {
        assert_eq!(value(src, 64 * MB).0, want, "{src}");
    }
}

/// A text that comes out about as long as its source is held once while it is built.
#[test]
fn an_edit_of_a_long_text_fits() {
    let long = "var s = 'a'.repeat(12e6) + 'b'; ";
    for (attempt, want) in [
        ("s.replace('b', 'c').length", "12000001"),
        ("s.replaceAll('b', '[$&]').length", "12000003"),
        ("s.replace(/b/g, 'c').length", "12000001"),
        ("s.replace(/(b)/, () => 'c').length", "12000001"),
        ("RegExp.escape(s).length", "12000004"),
        ("(s + '\\u00e9').toUpperCase().length", "12000002"),
    ] {
        assert_eq!(value(&format!("{long}{attempt}"), 64 * MB).0, want, "{attempt}");
    }
}

/// The groups of one match are gone before the next: a hundred matches with many need the room of one.
#[test]
fn groups_are_kept_for_one_match() {
    let src = "var c = 0, big = {length: 3e5, 0: 'a', index: 0}; \
        RegExp.prototype[Symbol.replace].call({flags: 'g', exec() { return c++ < 100 ? big : null }}, 'aaa', '').length";
    assert_eq!(value(src, 16 * MB).0, "2");
}

/// Reading a rope of short leaves pays for the walk, and no more than a quarter of a unit a leaf.
#[test]
fn a_leaf_of_a_rope_costs_part_of_a_unit() {
    let fuel = |reads: u32| {
        value(
            &format!("var s = ''; for (var i = 0; i < 80000; i++) s += 'x'; for (var i = 0; i < {reads}; i++) (s + i).charCodeAt(0); 0"),
            64 * MB,
        )
        .1
        .fuel_used
    };
    let one = (fuel(21) - fuel(1)) / 20;
    // 80,000 leaves: 5,000 units for the copy, which pay for as many leaves, and a quarter for the others.
    assert!((23_000..25_000).contains(&one), "{one}");
}

/// Room for a text that stays short is not taken from the script that runs while it is built. So a limit
/// that is large enough stays so when it is raised.
#[test]
fn an_edit_that_shortens_a_text_leaves_room_for_the_replacer() {
    let objects = |n: u32| format!("var t = []; for (var i = 0; i < {n}; i++) t.push({{i}})");
    let kept = "var s = 'b'.repeat(140000) + 'a' + 'b' + 'a'.repeat(860000), c = 0;";
    let runs = [
        (
            format!(
                "var s = 'a'.repeat(1e6); s.replace(/a+/g, () => {{ {}; return '' }}).length",
                objects(4000)
            ),
            "0",
        ),
        (
            format!(
                "var s = 'a'.repeat(1e6); s.replace(s, () => {{ {}; return '' }}).length",
                objects(4000)
            ),
            "0",
        ),
        // Some of the text is there when the replacer needs its memory.
        (
            format!(
                "{kept} s.replace(/a+/g, () => {{ if (++c == 2) {{ {} }} return '' }}).length",
                objects(4000)
            ),
            "140001",
        ),
        (
            format!(
                "{kept} s.replace(/a+/g, () => {{ if (++c == 2) {{ {} }} return '' }}).length",
                objects(16000)
            ),
            "140001",
        ),
    ];
    for (src, want) in runs {
        let fits = |limit: u64| matches!(run(&src, u64::MAX, limit * 50_000).0.outcome, Outcome::Ok { .. });
        let first = (1..=140).find(|&l| fits(l)).unwrap();
        assert!(first <= 95, "{src}: {first}");
        for limit in first..=140 {
            assert_eq!(value(&src, limit * 50_000).0, want, "{limit}: {src}");
        }
    }
    // Where no script runs, the room is there from the start: no more than the text and a little.
    assert_eq!(value("RegExp.escape('a'.repeat(300000)).length", 1_300_000).0, "300003");
    assert_eq!(
        value("'\\u0131'.repeat(300000).toUpperCase().length", 1_600_000).0,
        "300000"
    );
}
