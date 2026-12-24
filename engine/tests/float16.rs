//! `Float16Array`, `DataView.prototype.getFloat16`/`setFloat16` and `Math.f16round`: the two
//! conversions against an independent reference, and the behaviour the QuickJS differential
//! (`corpus/float16.js`) cannot check because QuickJS differs from the specification there.

use fabric_engine::budget::Trap;
use fabric_engine::float16::{from_f64, to_f64, NAN};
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

// ---- the reference -------------------------------------------------------------------------------

/// The magnitude of the pattern `h` (sign bit clear, not a NaN) from the definition of the format, in
/// floating-point arithmetic that is exact at these sizes. `0x7c00` gives 65536, the value the next
/// step would have: rounding treats Infinity as if it were there.
fn magnitude(h: u16) -> f64 {
    let (e, f) = (i32::from(h >> 10), f64::from(h & 0x3ff));
    if e == 0 {
        f / 16777216.0
    } else {
        (1024.0 + f) * 2f64.powi(e - 25)
    }
}

/// The nearest pattern to `x`, found by searching the ordered list of all values.
fn reference(values: &[f64], x: f64) -> u16 {
    if x.is_nan() {
        return 0x7e00;
    }
    let sign = if x.is_sign_negative() { 0x8000 } else { 0 };
    let a = x.abs();
    let above = values.partition_point(|v| *v <= a);
    if above == values.len() {
        return sign | 0x7c00;
    }
    // `below` holds the largest value not above `a`; the midpoint of two neighbours is exact.
    let below = above - 1;
    let middle = (values[below] + values[above]) / 2.0;
    let nearest = if a < middle || (a == middle && below % 2 == 0) {
        below
    } else {
        above
    };
    sign | nearest as u16
}

fn values() -> Vec<f64> {
    (0..=0x7c00).map(magnitude).collect()
}

/// The doubles next to `x` (positive and finite) on each side, and `x` itself.
fn around(x: f64) -> [f64; 3] {
    let b = x.to_bits();
    [f64::from_bits(b.saturating_sub(1)), x, f64::from_bits(b + 1)]
}

fn check(values: &[f64], x: f64) {
    for x in [x, -x] {
        let (got, want) = (from_f64(x), reference(values, x));
        assert_eq!(got, want, "{x:e} ({:#x}): got {got:#x}, want {want:#x}", x.to_bits());
    }
}

// ---- the conversions -------------------------------------------------------------------------------

#[test]
fn every_pattern_reads_exactly_and_writes_back() {
    for h in 0..=u16::MAX {
        let x = to_f64(h);
        let low = h & 0x7fff;
        if low > 0x7c00 {
            assert_eq!(x.to_bits(), 0x7ff8_0000_0000_0000, "{h:#x}");
            assert_eq!(from_f64(x), NAN);
            continue;
        }
        let size = if low == 0x7c00 { f64::INFINITY } else { magnitude(low) };
        let want = if h & 0x8000 != 0 { -size } else { size };
        assert_eq!(x.to_bits(), want.to_bits(), "{h:#x}");
        assert_eq!(from_f64(x), h, "{h:#x}");
    }
}

#[test]
fn every_midpoint_and_one_ulp_on_each_side_round_to_the_nearest_even() {
    let values = values();
    let mut rounded_twice = 0;
    for h in 0..0x7c00u16 {
        let middle = (values[h as usize] + values[h as usize + 1]) / 2.0;
        let even = h + (h & 1);
        let [below, at, above] = around(middle);
        for (x, want) in [(below, h), (at, even), (above, h + 1)] {
            // The expected pattern by construction, and the searching reference must agree with it.
            assert_eq!(from_f64(x), want, "{x:e}");
            check(&values, x);
            rounded_twice += u32::from(from_f64(f64::from(x as f32)) != want);
        }
    }
    // Rounding through `f32` first turns one neighbour of each midpoint into the tie.
    assert_eq!(rounded_twice, 0x7c00);
}

#[test]
fn every_value_and_one_ulp_on_each_side() {
    let values = values();
    for v in &values {
        for x in around(*v) {
            check(&values, x);
        }
    }
}

#[test]
fn the_ends_of_the_range() {
    for (x, want) in [
        (0.0, 0),
        (-0.0, 0x8000),
        (f64::from_bits(1), 0),
        (-f64::from_bits(1), 0x8000),
        (2f64.powi(-25), 0),
        (f64::from_bits(2f64.powi(-25).to_bits() + 1), 1),
        (-f64::from_bits(2f64.powi(-25).to_bits() + 1), 0x8001),
        (2f64.powi(-24), 1),
        (2f64.powi(-14), 0x0400),
        (f64::from_bits(2f64.powi(-14).to_bits() - 1), 0x0400),
        (65504.0, 0x7bff),
        (f64::from_bits(65520f64.to_bits() - 1), 0x7bff),
        (65520.0, 0x7c00),
        (-65520.0, 0xfc00),
        (f64::MAX, 0x7c00),
        (f64::INFINITY, 0x7c00),
        (f64::NEG_INFINITY, 0xfc00),
    ] {
        assert_eq!(from_f64(x), want, "{x:e}");
    }
    // Every NaN, whatever its sign and payload, is stored as one pattern.
    for bits in [
        0x7ff8_0000_0000_0000,
        0xfff8_0000_0000_0000,
        0x7ff0_0000_0000_0001,
        u64::MAX,
    ] {
        assert_eq!(from_f64(f64::from_bits(bits)), 0x7e00);
    }
}

#[test]
fn a_million_other_doubles() {
    let values = values();
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    for i in 0..1_000_000u64 {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        // Any bits at all, then exponents from 2^-30 to 2^19, where the format has its values.
        let x = if i % 8 == 0 {
            f64::from_bits(s)
        } else {
            f64::from_bits((s & 0x800f_ffff_ffff_ffff) | (993 + i % 50) << 52)
        };
        check(&values, x);
    }
}

// ---- through the engine -----------------------------------------------------------------------------

#[test]
fn a_nan_is_stored_as_one_pattern_by_every_way_to_write_it() {
    let src = "var out = []; function see(f) { out.push(new Uint16Array(f.buffer)[0].toString(16)) } var f; \
        f = new Float16Array(1); f[0] = NaN; see(f); \
        see(new Float16Array([-NaN])); see(new Float16Array(1).fill(undefined)); see(new Float16Array(1).with(0, 'x')); \
        see(Float16Array.of(NaN)); see(new Float16Array(1).map(function () { return NaN })); \
        see(new Float16Array(new Float32Array(new Uint32Array([0xffc12345]).buffer))); \
        f = new Float16Array(1); f.set(new Float64Array(new BigUint64Array([0xfff0000000000001n]).buffer)); see(f); \
        var d = new DataView(new ArrayBuffer(2)); d.setFloat16(0, NaN, true); see(d); out.join()";
    assert_eq!(text(src), ["7e00"; 9].join(","));
}

#[test]
fn set_from_an_overlapping_view_of_another_kind_reads_the_source_first() {
    // The specification copies the source bytes first (QuickJS overwrites them as it goes), so the
    // result is the one a source with a buffer of its own gives.
    let src = "var bad = [], n = 0; \
        [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float16Array, Float32Array, Float64Array].forEach(function (K) { \
          for (var fo = 0; fo <= 16; fo += 2) for (var ko = 0; ko <= 16; ko += K.BYTES_PER_ELEMENT) for (var way = 0; way < 2; way++) { \
            var bytes = []; for (var i = 0; i < 48; i++) bytes.push(i % 2 ? 60 + i % 9 : i * 3); \
            var make = function () { var b = new ArrayBuffer(48); new Uint8Array(b).set(bytes); return way ? [new K(b, ko, 4), new Float16Array(b, fo, 4)] : [new Float16Array(b, fo, 4), new K(b, ko, 4)] }; \
            var a = make(), b = make(), apart = make(); a[0].set(a[1]); b[0].set(apart[1]); n++; \
            if (new Uint8Array(a[0].buffer).join() !== new Uint8Array(b[0].buffer).join()) bad.push(K.name + fo + '/' + ko); } }); \
        n + ':' + bad.join()";
    assert_eq!(text(src), "1728:");
}

#[test]
fn a_bigint_species_is_refused_whatever_the_method() {
    // `TypedArraySpeciesCreate` checks the content type before any element is stored. QuickJS does not
    // for these: it returns a BigInt64Array.
    for method in [
        "filter(function () { return false })",
        "map(function () { return true })",
        "subarray(0, 1)",
    ] {
        let src = format!(
            "var f = new Float16Array(4); f.constructor = {{}}; f.constructor[Symbol.species] = BigInt64Array; f.{method}"
        );
        assert_eq!(text(&src), "TypeError", "{method}");
    }
}

#[test]
fn slice_survives_an_argument_that_empties_the_buffer() {
    // The start of the copy is then past the end of the buffer; this used to panic for every kind.
    let src = "['Float16Array', 'Uint8Array', 'BigInt64Array'].map(function (n) { var b = new ArrayBuffer(64, { maxByteLength: 64 }), f = new globalThis[n](b); \
        return f.slice(3, { valueOf: function () { b.resize(0); return 6 } }).join('/') }).join()";
    assert_eq!(text(src), "0/0/0,0/0/0,0/0/0");
}

#[test]
fn error_messages_name_the_type() {
    for (src, want) in [
        ("Float16Array(1)", "Constructor Float16Array requires 'new'"),
        (
            "new Float16Array(new ArrayBuffer(4), 1)",
            "start offset of Float16Array should be a multiple of 2",
        ),
        (
            "new Float16Array(new ArrayBuffer(3))",
            "byte length of Float16Array should be a multiple of 2",
        ),
    ] {
        assert_eq!(text(&format!("try {{ {src} }} catch (e) {{ e.message }}")), want);
    }
}

#[test]
fn the_smallest_value_prints_with_the_fewest_digits() {
    // 2^-24 is 5.9604644775390625e-8 exactly; the shortest text that reads back is one digit shorter.
    assert_eq!(
        text("var f = new Float16Array(new Uint16Array([1]).buffer); f[0] + ',' + (f[0] === Math.pow(2, -24))"),
        "5.960464477539063e-8,true"
    );
}

#[test]
fn elements_and_arguments_survive_collections_in_the_middle() {
    let src = "var junk = function () { var a = []; for (var i = 0; i < 400; i++) a.push({i: i, s: 'v' + i}); return a.length; }; \
        var n = function (v) { return { valueOf: function () { junk(); return v } } }; \
        var f = Float16Array.from({ length: 40 }, function (_, i) { return n(i / 4) }); \
        f.set([n(0.1), n(0.2)], n(3)); f.fill(n(7), n(1), n(2)); \
        var g = f.map(function (x) { junk(); return n(x * 2) }).filter(function (x) { junk(); return x > 9 }).sort(function (a, b) { junk(); return b - a }); \
        var d = new DataView(f.buffer); d.setFloat16(n(0), n(1.5), true); \
        [f[0], f[1], f[3], f[4], g.length, g[0], g[g.length - 1], Math.f16round(n(0.3))].join()";
    assert_eq!(
        text(src),
        "1.5,7,0.0999755859375,0.199951171875,22,19.5,9.5,0.300048828125"
    );
}

#[test]
fn elements_cost_two_bytes_and_the_limit_holds() {
    let small = run_with("var f = new Float16Array(1010); 1", Limits::default());
    let large = run_with("var f = new Float16Array(9010); 1", Limits::default());
    assert_eq!(large.mem_peak - small.mem_peak, 16000);
    let limits = Limits {
        memory: 1 << 20,
        ..Limits::default()
    };
    let r = run_with("new Float16Array(1 << 20)", limits);
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
    assert_eq!(text("new Float16Array(Math.pow(2, 40))"), "RangeError");
}
