//! `ArrayBuffer`, typed arrays and `DataView`: what the differential corpus cannot show. Bytes are
//! charged against the memory limit while a buffer lives and given back when it is transferred
//! away or dies; a request that is too large is a `RangeError`, not a crash; and a run repeats.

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

#[test]
fn a_buffer_is_charged_to_the_memory_limit() {
    let r = run_with(
        "var a = []; for (var i = 0; ; i++) a.push(new ArrayBuffer(1 << 16));",
        Limits {
            fuel: u64::MAX,
            memory: 4 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn a_typed_array_is_charged_for_its_elements() {
    let r = run_with(
        "var a = []; for (var i = 0; ; i++) a.push(new Float64Array(1 << 12));",
        Limits {
            fuel: u64::MAX,
            memory: 4 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn a_request_beyond_the_largest_buffer_is_a_range_error() {
    assert_eq!(
        ok("try { new ArrayBuffer(2 ** 40); } catch (e) { e.name }"),
        "\"RangeError\""
    );
    assert_eq!(
        ok("try { new Uint8Array(2 ** 40); } catch (e) { e.name }"),
        "\"RangeError\""
    );
    assert_eq!(
        ok("try { new Float64Array(2 ** 31); } catch (e) { e.name }"),
        "\"RangeError\""
    );
    assert_eq!(
        ok("try { new ArrayBuffer(8).transfer(2 ** 40); } catch (e) { e.name }"),
        "\"RangeError\""
    );
}

#[test]
fn a_transferred_buffer_gives_its_bytes_back() {
    // Each round makes a megabyte and moves it; the old one is detached at once, so the live
    // total never passes two buffers' worth, though forty megabytes are made in all.
    let r = run_with(
        "var b = new ArrayBuffer(1 << 20); for (var i = 0; i < 40; i++) b = b.transfer(); b.byteLength",
        Limits {
            fuel: u64::MAX,
            memory: 8 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Ok { .. }), "{:?}", r.outcome);
}

#[test]
fn a_dead_buffer_is_collected() {
    let r = run_with(
        "for (var i = 0; i < 200; i++) { var b = new ArrayBuffer(1 << 20); b = null; } 1",
        Limits {
            fuel: u64::MAX,
            memory: 16 << 20,
        },
    );
    assert!(matches!(r.outcome, Outcome::Ok { .. }), "{:?}", r.outcome);
}

#[test]
fn a_slice_and_a_subarray_cost_what_they_hold() {
    let peak = |src: &str| run_with(src, Limits::default()).mem_peak;
    let base = peak("var a = new Uint8Array(1 << 16); 1");
    let sub = peak("var a = new Uint8Array(1 << 16); var s = a.subarray(1); 1");
    let sl = peak("var a = new Uint8Array(1 << 16); var s = a.slice(1); 1");
    assert!(sub - base < 4096, "a subarray shares the buffer: {base} {sub}");
    assert!(sl - base >= (1 << 16) - 1, "a slice copies it: {base} {sl}");
}

#[test]
fn a_run_repeats_exactly() {
    let src = "var a = new Float64Array(100); for (var i = 0; i < 100; i++) a[i] = Math.sqrt(i); a.sort(function (x, y) { return y - x; }); a.join()";
    assert_eq!(ok(src), ok(src));
    let (x, y) = (run_with(src, Limits::default()), run_with(src, Limits::default()));
    assert_eq!(
        (x.fuel_used, x.mem_peak, x.fingerprint),
        (y.fuel_used, y.mem_peak, y.fingerprint)
    );
}

#[test]
fn the_layout_does_not_depend_on_the_host() {
    // Little-endian always, and a NaN has one pattern, whatever the platform does with its own.
    assert_eq!(
        ok("var f = new Float64Array(1); f[0] = 0 / 0; Array.prototype.join.call(new Uint8Array(f.buffer))"),
        "\"0,0,0,0,0,0,248,127\""
    );
    assert_eq!(
        ok("var b = new ArrayBuffer(4); new Uint32Array(b)[0] = 0x01020304; Array.prototype.join.call(new Uint8Array(b))"),
        "\"4,3,2,1\""
    );
}

#[test]
fn sorting_with_a_comparator_that_detaches_does_not_throw() {
    assert_eq!(
        ok("var a = new Int8Array([3, 1, 2]); a.sort(function () { if (!a.buffer.detached) a.buffer.transfer(); return 0; }); a.length"),
        "0"
    );
}
