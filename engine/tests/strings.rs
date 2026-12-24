//! `String`: the constructor, the methods, the pattern protocols and the resource limits.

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

fn err(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Error { name, .. } => name,
        Outcome::SyntaxError { .. } => "SyntaxError".into(),
        Outcome::Unsupported { what } => format!("Unsupported: {what}"),
        Outcome::Trap(t) => format!("Trap: {t:?}"),
        other => panic!("{src:?}: {other:?}"),
    }
}

#[test]
fn string_wrapper_objects_and_the_prototype() {
    assert_eq!(
        ok("var w = new String('abc'); [w.length, w[1], 1 in w, 3 in w]"),
        "[3,\"b\",true,false]"
    );
    assert_eq!(ok("typeof new String('x') + typeof String('x')"), "\"objectstring\"");
    assert_eq!(ok("String.prototype.length"), "0");
    assert_eq!(
        ok("Object.getOwnPropertyNames(new String('ab')).join()"),
        "\"0,1,length\""
    );
    assert_eq!(ok("new String('ab') == 'ab'"), "true");
}

#[test]
fn the_pattern_protocols_are_looked_up_on_objects_only() {
    // A symbol method on String.prototype must not be reached through a primitive argument.
    assert_eq!(
        ok("Object.defineProperty(String.prototype, Symbol.replace, {get: function () { throw new Error('no') }}); 'a,b'.replace(',', 'X')"),
        "\"aXb\""
    );
    assert_eq!(
        ok("var o = {}; o[Symbol.replace] = function (s, r) { return s + '|' + r }; 'abc'.replace(o, 'Z')"),
        "\"abc|Z\""
    );
    // A string argument to match/search/matchAll is made into a regular expression first.
    assert_eq!(ok("'abc'.match('b').index"), "1");
    assert_eq!(ok("'abc'.search('c')"), "2");
    assert_eq!(
        ok("[...'a1b2'.matchAll('[0-9]')].map(function (m) { return m[0] + m.index }).join()"),
        "\"11,23\""
    );
}

#[test]
fn lone_surrogates_survive_every_operation() {
    assert_eq!(ok("var s = 'a\\uD800b'; [s.length, s.slice(1, 2).charCodeAt(0), s.toUpperCase().charCodeAt(1), s.padEnd(5, '\\uDC00').charCodeAt(4)]"), "[3,55296,55296,56320]");
    assert_eq!(ok("'\\uD83D\\uDE00'.codePointAt(0)"), "128512");
    assert_eq!(
        ok("'\\uD83D'.isWellFormed() + ',' + '\\uD83D'.toWellFormed().charCodeAt(0)"),
        "\"false,65533\""
    );
}

#[test]
fn results_follow_the_specification_for_replacement_patterns() {
    assert_eq!(ok("'xyz'.replace('y', '[$`|$&|$\\']')"), "\"x[x|y|z]z\"");
    assert_eq!(ok("'aaa'.replaceAll('a', '$$')"), "\"$$$\"");
    assert_eq!(ok("'abc'.replaceAll('', '-')"), "\"-a-b-c-\"");
}

#[test]
fn too_long_a_result_is_a_limit_not_a_crash() {
    // Repeating past the maximum string length stops the run before anything is allocated.
    assert_eq!(
        err("'abcdefghij'.repeat(2 * 1024 * 1024 * 1024)"),
        "Trap: StringTooLong"
    );
    assert_eq!(err("'x'.padEnd(2 * 1024 * 1024 * 1024)"), "Trap: StringTooLong");
    // A result that fits the string limit but not the memory budget stops with OutOfMemory
    // before the Rust buffer is built.
    let limits = Limits {
        fuel: 200_000_000,
        memory: 1 << 20,
    };
    let r = run_with("'0123456789'.repeat(900000)", limits);
    assert!(matches!(r.outcome, Outcome::Trap(_)), "{:?}", r.outcome);
}

#[test]
fn callbacks_that_allocate_do_not_corrupt_the_result() {
    let src = "var junk = []; \
               var r = 'a-b-c-d-e-f-g-h'.replaceAll('-', function (m, p) { \
                 var i = 0; while (i < 600) { junk.push({a: [i, p]}); if (i % 7 == 0) junk = []; i = i + 1; } \
                 return '<' + p + '>' }); r";
    let r = run_with(src, Limits::default());
    assert!(r.collections > 0, "the test must trigger collections");
    match r.outcome {
        Outcome::Ok { value } => assert_eq!(value, "\"a<1>b<3>c<5>d<7>e<9>f<11>g<13>h\""),
        other => panic!("{other:?}"),
    }
}

#[test]
fn big_strings_stay_linear() {
    // charAt and indexOf on a 1 MiB string in a loop must not copy the string each time.
    let src = "var s = 'abcdefghij'.repeat(100000); var n = 0; var i = 0; \
               while (i < 20000) { if (s.charAt(i * 40) == 'a') n = n + 1; i = i + 1; } \
               [s.length, n, s.indexOf('j', 999990), s.lastIndexOf('a')]";
    let r = run_with(src, Limits::default());
    match r.outcome {
        Outcome::Ok { value } => assert_eq!(value, "[1000000,20000,999999,999990]"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn string_results_are_deterministic() {
    let src = "var out = []; var i = 0; while (i < 200) { out.push(('k' + i).padStart(6, '0').toUpperCase().slice(1)); i = i + 1; } out.join().length";
    let a = run_with(src, Limits::default());
    let b = run_with(src, Limits::default());
    assert_eq!(a.fingerprint, b.fingerprint);
    assert_eq!(a.fuel_used, b.fuel_used);
    assert_eq!(a.mem_peak, b.mem_peak);
}

fn fuel(src: &str) -> u64 {
    let r = run_with(src, Limits::default());
    assert!(matches!(r.outcome, Outcome::Ok { .. }), "{src:?}: {:?}", r.outcome);
    r.fuel_used
}

#[test]
fn sorting_long_equal_text_is_paid_for() {
    // Different strings with one long start: each comparison reads all of it.
    let src = |n: u32| {
        format!(
            "var p = 'x'.repeat({n}), a = []; for (var i = 0; i < 64; i++) a.push(p + (i * 37 % 64)); a.join().length; \
             var before = a.length; a.sort(); a[0].length"
        )
    };
    let (short, long) = (fuel(&src(1000)), fuel(&src(161_000)));
    // At least 160 comparisons (64 strings need more), 1 fuel for every 16 units each.
    assert!(long - short > 160 * 160_000 / 16, "{short} {long}");
    // One string many times over costs nothing to compare.
    let same = "var p = 'x'.repeat(100000), a = []; for (var i = 0; i < 64; i++) a.push(p); a.sort(); a.length";
    assert!(fuel(same) < 50_000);
}

#[test]
fn sorting_by_text_survives_a_collection_in_a_conversion() {
    // Each `toString` makes enough garbage to collect; the texts already made must live on.
    let src = "var a = []; for (var i = 0; i < 40; i++) a.push({i: i, toString: function () { \
        var g = []; for (var j = 0; j < 400; j++) g.push('garbage ' + j); return 'text number ' + (this.i * 7 % 40 + 100); }}); \
        a.sort(); a.map(function (o) { return o.i * 7 % 40; }).join()";
    let r = run_with(src, Limits::default());
    assert!(r.collections > 0);
    let want: Vec<String> = (0..40).map(|i| i.to_string()).collect();
    assert_eq!(ok(src), format!("{:?}", want.join(",")));
}

#[test]
fn a_key_string_remembered_across_collections_is_never_stale() {
    // The one string kept as a key while its atom dies: its property is deleted and a collection
    // runs, then other names take the atom's place before the same string is used again.
    let src = "var k = 'key' + 1, o = {}, bad = 0; for (var r = 0; r < 30; r++) { o[k] = r; if (o[k] !== r) bad++; delete o[k]; \
        for (var i = 0; i < 3000; i++) { var t = {}; t['n' + r + '-' + i] = i; } \
        if (k in o || o[k] !== undefined) bad++; o[k] = 'again'; if (o.key1 !== 'again') bad++; delete o[k]; } bad";
    let r = run_with(src, Limits::default());
    assert!(r.collections > 5);
    assert_eq!(ok(src), "0");
}

#[test]
fn a_string_used_twice_as_a_key_costs_the_same_as_two_strings() {
    // Remembering the last key saves time, not fuel.
    let one = fuel("var o = {}, k = 'abc' + 1, l = 'abc' + 1; o[k] = 1; o[k] = 2; l; 0");
    let two = fuel("var o = {}, k = 'abc' + 1, l = 'abc' + 1; o[k] = 1; o[l] = 2; l; 0");
    assert_eq!(one, two);
}
