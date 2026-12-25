//! Every native loop over the elements of a typed array or the bytes of a buffer is charged in proportion
//! to its work, before it runs, and what such a loop keeps in Rust memory respects the memory limit.

use fabric_engine::budget::Trap;
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;

fn run_with(src: &str, fuel: u64, memory: u64) -> Report {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || Vm::run(&src, Limits { fuel, memory }))
        .unwrap()
        .join()
        .unwrap()
}

const MEMORY: u64 = 256 << 20;

fn fuel(src: &str) -> u64 {
    let r = run_with(src, u64::MAX, MEMORY);
    assert!(matches!(r.outcome, Outcome::Ok { .. }), "{src}: {:?}", r.outcome);
    r.fuel_used
}

const SETUP: &str = "var N = 100000, a = new Uint8Array(N), b = new Uint8Array(N), f = new Float64Array(N), \
    h = new Float16Array(N), g = new BigInt64Array(N); var into = new Uint8Array(N); ";

/// What `op` costs, without the arrays it works on.
fn cost(op: &str) -> u64 {
    fuel(&format!("{SETUP}{op}; 1")) - fuel(&format!("{SETUP}; 1"))
}

const N: u64 = 100_000;

#[test]
fn a_loop_over_the_elements_costs_at_least_one_fuel_for_each() {
    for op in [
        "a.includes(3)",
        "f.includes(NaN)",
        "g.includes(3n)",
        "h.indexOf(3)",
        "a.lastIndexOf(3)",
        "a.fill(1)",
        "g.fill(1n)",
        "h.fill(0.1)",
        "a.reverse()",
        "a.toReversed()",
        "a.with(0, 1)",
        "a.sort()",
        "f.sort()",
        "h.toSorted()",
        "g.sort()",
        "a.set(f)",
        "h.set(a)",
        "f.set(new Float32Array(f.buffer, 0, N))",
        "new Float64Array(a)",
        "new Float16Array(f)",
        "new Uint8Array({ length: N })",
        "Uint8Array.from({ length: N })",
        "Uint8Array.from(a)",
        "a.join()",
        "a.toLocaleString()",
        "a.forEach(Array.isArray)",
        "a.every(Object.is) || a.every(Object)",
        "a.some(Array.isArray)",
        "a.find(Array.isArray)",
        "a.findLast(Array.isArray)",
        "a.map(Math.abs)",
        "a.filter(Array.isArray)",
        "a.reduce(Object.is)",
    ] {
        let c = cost(op);
        assert!(c >= N, "{op}: {c}");
    }
}

#[test]
fn a_block_copy_costs_one_fuel_for_every_sixteen_bytes() {
    for (op, bytes) in [
        ("a.set(b)", N),
        ("a.copyWithin(1, 0)", N - 1),
        ("f.copyWithin(1, 0)", 8 * (N - 1)),
        ("f.slice()", 8 * N),
        ("new Float64Array(f)", 8 * N),
        ("f.buffer.slice()", 8 * N),
        ("f.buffer.transfer()", 8 * N),
        // Into a buffer that already exists, so there is no allocation to pay for either.
        (
            "b.constructor = {}; b.constructor[Symbol.species] = function () { return into }; b.slice()",
            N,
        ),
        (
            "var c = a.buffer; c.constructor = {}; c.constructor[Symbol.species] = function () { return into.buffer }; c.slice()",
            N,
        ),
        // Onto itself.
        (
            "a.constructor = {}; a.constructor[Symbol.species] = function () { return a }; a.slice()",
            N,
        ),
    ] {
        let c = cost(op);
        assert!(c >= bytes / 16, "{op}: {c}");
        // And not much more: allocating the copy is one more for every 64 bytes.
        assert!(c <= bytes / 16 + bytes / 64 + 300, "{op}: {c}");
    }
}

#[test]
fn a_resize_pays_for_the_bytes_that_stay() {
    let src = |n: u32| {
        format!("var b = new ArrayBuffer(100000, {{ maxByteLength: 200000 }}); for (var i = 0; i < {n}; i++) {{ b.resize(150000); b.resize(100000) }} 1")
    };
    let each = (fuel(&src(20)) - fuel(&src(10))) / 10;
    // Two moves of 100,000 bytes and 50,000 new bytes.
    assert!((2 * 6250 + 781..13_400).contains(&each), "{each}");
    let same =
        "var b = new ArrayBuffer(100000, { maxByteLength: 200000 }); for (var i = 0; i < 100; i++) b.resize(100000); 1";
    assert!(
        fuel(same) - fuel(&src(0)) < 3000,
        "a resize to the same length does nothing"
    );
}

#[test]
fn a_loop_of_searches_runs_out_of_fuel() {
    // Each call visits 10 million elements: without a charge this would run for hours.
    for op in [
        "a.includes(3)",
        "a.fill(1)",
        "a.reverse()",
        "a.set(b)",
        "a.copyWithin(1, 0)",
        "a.slice()",
        "a.sort()",
        "a.buffer.slice()",
    ] {
        let src = format!("var a = new Uint8Array(1e7), b = new Uint8Array(1e7); for (;;) {op}");
        let r = run_with(&src, 30_000_000, MEMORY);
        assert!(
            matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)),
            "{op}: {:?}",
            r.outcome
        );
    }
}

#[test]
fn the_charge_is_for_the_length_after_the_arguments_were_converted() {
    // The value shrinks the buffer to 10 bytes, so there is almost nothing left to do.
    let setup = "var b = new ArrayBuffer(1000000, { maxByteLength: 1000000 }), t = new Uint8Array(b); function v(x) { return { valueOf: function () { b.resize(10); return x } } } ";
    let shrink = format!("{setup} +v(1); 1");
    for op in ["t.fill(v(1))", "t.fill(1, v(0))", "t.copyWithin(v(0), 1)"] {
        let c = fuel(&format!("{setup} {op}; 1")).saturating_sub(fuel(&shrink));
        assert!(c < 200, "{op}: {c}");
    }
    // It grows the buffer: the range was fixed before, and the work stays what it was.
    let setup = "var b = new ArrayBuffer(10, { maxByteLength: 1000000 }), t = new Uint8Array(b); function v(x) { return { valueOf: function () { b.resize(1000000); return x } } } ";
    let c = fuel(&format!("{setup} t.fill(v(1)); 1")) - fuel(&format!("{setup} +v(1); 1"));
    assert!(c < 200, "{c}");
}

#[test]
fn a_comparator_that_shrinks_the_buffer_keeps_what_fits() {
    let r = run_with(
        "var b = new ArrayBuffer(8, { maxByteLength: 8 }), t = new Uint8Array(b); t.set([8, 7, 6, 5, 4, 3, 2, 1]); t.sort(function (x, y) { b.resize(4); return x - y }); t.join()",
        u64::MAX,
        MEMORY,
    );
    assert!(
        matches!(&r.outcome, Outcome::Ok { value } if value == "\"1,2,3,4\""),
        "{:?}",
        r.outcome
    );
}

// ---- memory ----------------------------------------------------------------------------------------

#[test]
fn an_array_is_charged_before_its_elements_are_read() {
    // Reading a billion missing elements first would take 32 GB of lists.
    let r = run_with("new Uint8Array({ length: 1e9 })", u64::MAX, 64 << 20);
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
    let r = run_with("Uint8Array.from({ length: 1e9 })", u64::MAX, 64 << 20);
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn a_list_of_iterated_values_respects_the_memory_limit() {
    let forever =
        "{ [Symbol.iterator]: function () { return { next: function () { return { value: 1, done: false } } } } }";
    for src in [
        format!("new Uint8Array({forever})"),
        format!("Uint8Array.from({forever})"),
    ] {
        let r = run_with(&src, 200_000_000, 8 << 20);
        assert!(
            matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)),
            "{src}: {:?}",
            r.outcome
        );
    }
}

#[test]
fn a_sort_with_a_comparator_respects_the_memory_limit() {
    // Two lists of 16 bytes an element: 64 MB for an array of 2 million bytes.
    let src = "new Uint8Array(2000000).sort(Math.imul)";
    let r = run_with(src, u64::MAX, 16 << 20);
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn values_an_iterator_gave_survive_the_collections_of_its_later_steps() {
    let src = "var junk = function () { var k = []; for (var i = 0; i < 30000; i++) k.push({ i: i, s: 'v' + i }); return k.length }; \
        var g = { *[Symbol.iterator]() { for (var i = 0; i < 3; i++) { yield (function (n) { return { valueOf: function () { return n + 7 } } })(i); junk() } } }; \
        [new Float64Array(g).join(), Float64Array.from(g).join(), Float64Array.from(g, function (x) { return { valueOf: function () { junk(); return +x } } }).join()].join('|')";
    let r = run_with(src, u64::MAX, MEMORY);
    assert!(
        matches!(&r.outcome, Outcome::Ok { value } if value == "\"7,8,9|7,8,9|7,8,9\""),
        "{:?}",
        r.outcome
    );
}

/// A name that starts like a number is read as one, and the number is written again to compare. That is paid
/// for, and done once for a lookup however many typed arrays are on its way.
#[test]
fn a_name_that_looks_like_a_number_pays_for_the_reading() {
    let each = |setup: &str, op: &str| {
        let run = |n: u32| {
            fuel(&format!(
                "var a = new Uint8Array(4), o = {{}}; {setup}; for (var i = 0; i < {n}; i++) {{ {op} }} 0"
            ))
        };
        (run(1100) - run(100)) / 1000
    };
    let two = "var x = ['3.7073486372809807e-0308', '1.5e-300']";
    let slow = each(two, "x[i & 1] in a");
    let plain = each("var x = ['ab', 'cd']", "x[i & 1] in a");
    assert!(slow >= plain + 15, "{slow} {plain}");
    for op in [
        "a[x[i & 1]]",
        "a[x[i & 1]] = 1",
        "delete a[x[i & 1]]",
        "Object.hasOwn(a, x[i & 1])",
    ] {
        let cost = each(two, op);
        assert!(cost >= 15, "{op}: {cost}");
    }
    let chain = "for (var i = 0; i < 99; i++) { var b = new Uint8Array(4); Object.setPrototypeOf(b, a); a = b }";
    let through = each(&format!("{two}; {chain}"), "x[0] in a");
    // Two for each array on the way, and one reading at most.
    assert!((99..300).contains(&through), "{through}");
    // What the reading finds has not changed.
    let r = run_with(
        "var a = Object.setPrototypeOf(new Uint8Array([5]), { '-0': 1, 'Infinity': 1, 'NaN': 1, '1.5': 1, '1.50': 2, 'Inf': 3, '1e21': 4, \
         '1e+21': 1, '-1': 1, 'N': 5, '00': 6, '0.1000000000000000055511151231257827': 7 }); \
         ['-0', 'Infinity', 'NaN', '1.5', '1.50', 'Inf', '1e21', '1e+21', '-1', 'N', '00', \
         '0.1000000000000000055511151231257827', '0'].map(k => a[k]).join()",
        u64::MAX,
        MEMORY,
    );
    assert!(
        matches!(&r.outcome, Outcome::Ok { value } if value == "\",,,,2,3,4,,,5,6,7,5\""),
        "{:?}",
        r.outcome
    );
}

/// A number written with more digits than a double holds is read again with exact arithmetic when the short way
/// cannot decide, and the further it is from 1, the longer the numbers of that arithmetic. It pays for that
/// wherever it is read.
#[test]
fn a_long_number_pays_for_exact_arithmetic() {
    let cost = |op: &str, text: &str| {
        let before = format!("var s = {text}; s.length; var j = '[' + s + ']'; j.length; ");
        fuel(&format!("{before}{op}; 1")) - fuel(&format!("{before}1"))
    };
    let ops = [
        "Number(s)",
        "+s",
        "parseFloat(s)",
        "JSON.parse(j)",
        "(0, eval)(s)",
        "Function(s)",
    ];
    for op in ops {
        // What a double holds is read the short way.
        let short = cost(op, "'1234567.1234567'");
        assert!(cost(op, "'1234567890.123456789'") <= short + 4, "{op}");
        for (text, least) in [
            ("'1'.repeat(30) + 'e-354'", 200),
            (
                "'2470328229206232720882843964341106861825299013071623822127928412503' + 'e-389'",
                220,
            ),
            ("'4.' + '9'.repeat(300) + 'e-324'", 350),
            ("'1'.repeat(760)", 600),
            ("'0.' + '0'.repeat(300) + '7'.repeat(400)", 550),
        ] {
            let more = cost(op, text) - short;
            assert!(more >= least, "{op} of {text}: {more}");
        }
    }
    // A literal of the program itself.
    let literal = |digits: usize| fuel(&format!("1; {}e-324; 1", "1".repeat(digits)));
    assert!(literal(30) - literal(15) >= 200);
}
