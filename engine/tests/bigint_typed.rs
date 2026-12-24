//! `BigInt64Array`, `BigUint64Array` and the `DataView` BigInt accessors: content types, 64-bit
//! wrapping, the places a fresh BigInt is held across user code, and the limits.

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

fn text(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Ok { value } => value.trim_matches('"').to_string(),
        Outcome::Error { name, .. } => name,
        other => panic!("{src:?}: {other:?}"),
    }
}

#[test]
fn elements_wrap_to_64_bits_and_read_back_as_bigints() {
    assert_eq!(
        text("var a = new BigInt64Array(4); a[0] = 2n ** 63n - 1n; a[1] = -(2n ** 63n); a[2] = 2n ** 64n + 5n; a[3] = -(2n ** 70n) - 1n; a.join()"),
        "9223372036854775807,-9223372036854775808,5,-1"
    );
    assert_eq!(
        text("var a = new BigUint64Array(3); a[0] = -1n; a[1] = 2n ** 128n + 9n; a[2] = 2n ** 63n; a.join()"),
        "18446744073709551615,9,9223372036854775808"
    );
    assert_eq!(
        text("var a = new BigInt64Array([3n]); typeof a[0] + (a[0] === 3n)"),
        "biginttrue"
    );
}

#[test]
fn the_two_types_share_bytes_and_differ_in_sign() {
    assert_eq!(
        text("var b = new ArrayBuffer(8); var s = new BigInt64Array(b); var u = new BigUint64Array(b); s[0] = -1n; u[0] + ',' + (u[0] = 5n, s[0])"),
        "18446744073709551615,5"
    );
}

#[test]
fn content_types_do_not_mix() {
    for src in [
        "var a = new BigInt64Array(1); a[0] = 1",
        "var a = new Int8Array(1); a[0] = 1n",
        "new BigInt64Array(1).fill(1)",
        "new BigInt64Array(1).with(0, 1)",
        "new BigInt64Array(new Int8Array(2))",
        "new Int8Array(new BigUint64Array(2))",
        "new BigInt64Array(2).set(new Float32Array(1))",
        "new Float64Array(2).set(new BigInt64Array(1))",
        "BigInt64Array.from([1, 2])",
        "BigInt64Array.of(1n, 2)",
        "new BigInt64Array([1])",
        "new BigInt64Array(1).map(function () { return 1 })",
        "new BigInt64Array(2).sort(function (a, b) { return a - b })",
        "new DataView(new ArrayBuffer(8)).setBigInt64(0, 1)",
        "Object.defineProperty(new BigInt64Array(1), 0, { value: 5 })",
    ] {
        assert_eq!(text(src), "TypeError", "{src}");
    }
}

#[test]
fn a_species_of_the_other_content_type_is_refused() {
    // `subarray` is one of them: the specification checks the content type, QuickJS does not.
    for method in [
        "slice()",
        "subarray(0)",
        "map(function (v) { return v })",
        "filter(function () { return true })",
    ] {
        let src = format!(
            "class X extends BigInt64Array {{ static get [Symbol.species]() {{ return Float64Array }} }} new X(2).{method}"
        );
        assert_eq!(text(&src), "TypeError", "{method}");
    }
    assert_eq!(
        text("class X extends BigInt64Array { static get [Symbol.species]() { return BigUint64Array } } new X(2).slice().constructor.name"),
        "BigUint64Array"
    );
}

#[test]
fn searches_compare_bigints_by_value_and_never_match_a_number() {
    assert_eq!(
        text("var a = new BigInt64Array([1n, 2n, 3n, 2n]); [a.includes(2n), a.includes(2), a.indexOf(2n), a.indexOf(2), a.lastIndexOf(2n), a.indexOf(9n), a.includes(2n ** 64n + 2n)].join()"),
        "true,false,1,-1,3,-1,false"
    );
}

#[test]
fn sorting_orders_bigints_by_value_not_by_text() {
    assert_eq!(
        text("new BigInt64Array([5n, -3n, 0n, -1n, 9n, -9n, 10n]).sort().join()"),
        "-9,-3,-1,0,5,9,10"
    );
    assert_eq!(
        text("new BigUint64Array([5n, 2n ** 63n, 0n, 2n ** 64n - 1n, 9n]).toSorted().join()"),
        "0,5,9,9223372036854775808,18446744073709551615"
    );
    assert_eq!(
        text("var seen = []; new BigInt64Array([3n, 1n, 2n]).sort(function (x, y) { seen.push(typeof x + typeof y); return 0 }); seen[0]"),
        "bigintbigint"
    );
}

#[test]
fn dataview_bigint_accessors_follow_the_coercion_order() {
    assert_eq!(
        text("var d = new DataView(new ArrayBuffer(16)); d.setBigInt64(0, -2n); d.setBigUint64(8, 2n ** 64n - 1n, true); [d.getBigInt64(0), d.getBigUint64(0), d.getBigInt64(8, true), d.getUint8(7), d.getUint8(8)].join()"),
        "-2,18446744073709551614,-1,254,255"
    );
    // The index, then the value; the range is checked after both.
    assert_eq!(
        text("var d = new DataView(new ArrayBuffer(8)); var log = []; try { d.setBigInt64({ valueOf: function () { log.push('i'); return 100 } }, { valueOf: function () { log.push('v'); return 1n } }) } catch (e) { log.push(e.name) } log.join()"),
        "i,v,RangeError"
    );
    assert_eq!(
        text("var b = new ArrayBuffer(8); var d = new DataView(b); b.transfer(); try { d.getBigInt64(0) } catch (e) { e.name }"),
        "TypeError"
    );
}

// ---- garbage collection ----------------------------------------------------------------------

/// A function that allocates enough to start collections.
const JUNK: &str = "var junk = function () { var a = []; for (var i = 0; i < 400; i++) a.push({i: i, s: 'v' + i}); return a.length; }; ";

#[test]
fn the_values_filter_keeps_survive_the_collections_its_callback_starts() {
    let src = format!(
        "{JUNK} var a = new BigInt64Array(40); for (var i = 0; i < 40; i++) a[i] = BigInt(i) * 1000003n; \
         var f = a.filter(function (x) {{ junk(); return x % 2n === 0n; }}); f.length + ':' + f[19]"
    );
    assert_eq!(text(&src), "20:38000114");
}

#[test]
fn the_pair_a_comparator_sees_survives_the_collections_it_starts() {
    let src = format!(
        "{JUNK} var a = new BigInt64Array(40); for (var i = 0; i < 40; i++) a[i] = BigInt((i * 17) % 40) * 1000003n; \
         a.sort(function (x, y) {{ junk(); return x < y ? -1 : x > y ? 1 : 0; }}); a[0] + ',' + a[39]"
    );
    assert_eq!(text(&src), "0,39000117");
}

#[test]
fn elements_read_by_callbacks_survive_the_collections_those_callbacks_start() {
    let src = format!(
        "{JUNK} var a = new BigUint64Array(30); for (var i = 0; i < 30; i++) a[i] = BigInt(i) * 99999999999n; \
         var seen = 0n; a.forEach(function (x) {{ junk(); seen += x; }}); \
         var m = a.map(function (x) {{ junk(); return x + 1n; }}); \
         var r = a.reduce(function (s, x) {{ junk(); return s + x; }}, 0n); \
         [seen === r, m[29] === a[29] + 1n, a.find(function (x) {{ junk(); return x > 5n * 99999999999n; }}) === 6n * 99999999999n].join()"
    );
    assert_eq!(text(&src), "true,true,true");
}

#[test]
fn a_getter_run_by_to_locale_string_does_not_lose_the_element() {
    // `toLocaleString` is looked up on the element itself, and here that lookup runs a getter that
    // allocates until the collector runs, before the element is used again. The lookup roots its
    // receiver, so this guards the behaviour rather than a particular line.
    let src = format!(
        "{JUNK} Object.defineProperty(BigInt.prototype, 'toLocaleString', {{ get: function () {{ for (var k = 0; k < 40; k++) junk(); return function () {{ return 'n' + this; }}; }}, configurable: true }}); \
         var a = new BigInt64Array(30); for (var i = 0; i < 30; i++) a[i] = BigInt(i) * 99999999999n; \
         var r = a.toLocaleString().split(','); r.length + ':' + r[29]"
    );
    assert_eq!(text(&src), "30:n2899999999971");
}

#[test]
fn coercions_that_allocate_do_not_lose_the_other_arguments() {
    let src = format!(
        "{JUNK} var a = new BigInt64Array(4); \
         a.fill({{ valueOf: function () {{ junk(); return 7n; }} }}, {{ valueOf: function () {{ junk(); return 1; }} }}); \
         a.set([{{ valueOf: function () {{ junk(); return 9n; }} }}], 3); \
         a.with(0, {{ valueOf: function () {{ junk(); return 5n; }} }}).join() + '|' + a.join()"
    );
    assert_eq!(text(&src), "5,7,7,9|0,7,7,9");
}

#[test]
fn many_elements_read_in_a_loop_survive_the_collections_between_reads() {
    let src = "var a = new BigInt64Array(2000); for (var i = 0; i < 2000; i++) a[i] = BigInt(i) * 1000000007n; \
         var s = 0n; for (var x of a) s += x; var t = 0n; for (var i = 0; i < 2000; i++) t += a[i]; \
         [s === t, s + ''].join()";
    assert_eq!(text(src), "true,1999000013993000");
}

// ---- limits --------------------------------------------------------------------------------------

#[test]
fn reading_elements_is_charged_and_stops_on_the_memory_limit() {
    // Each element read allocates a BigInt; a tight memory limit stops a program that keeps them.
    let limits = Limits {
        memory: 1 << 20,
        ..Limits::default()
    };
    let r = run_with(
        "var a = new BigInt64Array(200000); var keep = []; for (var i = 0; i < 200000; i++) { a[i] = BigInt(i) + 2n ** 40n; keep.push(a[i]); } keep.length",
        limits,
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn a_huge_array_length_is_a_range_error_not_a_crash() {
    assert_eq!(
        text("try { new BigInt64Array(2 ** 40) } catch (e) { e.name }"),
        "RangeError"
    );
}
