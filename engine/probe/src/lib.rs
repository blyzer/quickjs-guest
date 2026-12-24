//! Exports just enough of the engine to a wasm host to run a script and read
//! the numbers back. The engine itself forbids unsafe code; this shim needs a
//! little to hand a buffer across the boundary and is not part of the engine.

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;
use fabric_engine::selftest;
use std::cell::RefCell;

#[derive(Default)]
struct Last {
    fuel: u64,
    peak: u64,
    collections: u32,
    text: Vec<u8>,
}

thread_local! {
    static LAST: RefCell<Last> = RefCell::new(Last::default());
}

#[no_mangle]
pub extern "C" fn probe_alloc(len: usize) -> *mut u8 {
    let mut v = vec![0u8; len.max(1)];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

#[no_mangle]
pub extern "C" fn probe_free(ptr: *mut u8, len: usize) {
    // SAFETY: `ptr` came from `probe_alloc(len)`, which leaked a Vec of that length.
    unsafe { drop(Vec::from_raw_parts(ptr, len.max(1), len.max(1))) }
}

/// Run UTF-8 source at `ptr`. Returns 0 ok, 1 error, 2 unsupported, 3 trap.
#[no_mangle]
pub extern "C" fn probe_run(ptr: *const u8, len: usize, fuel: f64, memory: f64) -> u32 {
    // SAFETY: the host passes a buffer it got from `probe_alloc` and filled.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    let src = String::from_utf8_lossy(bytes).into_owned();
    // A line `//@@` splits the program into steps run one after another on one machine, the
    // jobs of each finishing before the next starts.
    let steps: Vec<&str> = src.split("\n//@@\n").collect();
    let r = Vm::run_steps(
        &steps,
        Limits {
            fuel: fuel as u64,
            memory: memory as u64,
        },
    );
    let (status, text) = match &r.outcome {
        Outcome::Ok { value } => (0, value.clone()),
        Outcome::Error { name, message } => (1, format!("{name}: {message}")),
        Outcome::SyntaxError { message } => (1, format!("SyntaxError: {message}")),
        Outcome::Unsupported { what } => (2, what.clone()),
        Outcome::Trap(t) => (3, t.name().to_string()),
    };
    LAST.with(|l| {
        *l.borrow_mut() = Last {
            fuel: r.fuel_used,
            peak: r.mem_peak,
            collections: r.collections,
            text: text.into_bytes(),
        }
    });
    status
}

#[no_mangle]
pub extern "C" fn probe_fuel() -> f64 {
    LAST.with(|l| l.borrow().fuel as f64)
}
#[no_mangle]
pub extern "C" fn probe_peak() -> f64 {
    LAST.with(|l| l.borrow().peak as f64)
}
#[no_mangle]
pub extern "C" fn probe_collections() -> u32 {
    LAST.with(|l| l.borrow().collections)
}
#[no_mangle]
pub extern "C" fn probe_text_len() -> usize {
    LAST.with(|l| l.borrow().text.len())
}
#[no_mangle]
pub extern "C" fn probe_text_ptr() -> *const u8 {
    LAST.with(|l| l.borrow().text.as_ptr())
}

/// The heap workload fingerprint, split in two halves so a JS host need not
/// handle a 64-bit integer.
#[no_mangle]
pub extern "C" fn probe_heap_fingerprint_hi() -> u32 {
    (selftest::heap_workload() >> 32) as u32
}
#[no_mangle]
pub extern "C" fn probe_heap_fingerprint_lo() -> u32 {
    selftest::heap_workload() as u32
}

/// (fuel, peak, fingerprint) of the language workload, one field per call.
#[no_mangle]
pub extern "C" fn probe_lang_fuel() -> f64 {
    selftest::lang_workload().0 as f64
}
#[no_mangle]
pub extern "C" fn probe_lang_peak() -> f64 {
    selftest::lang_workload().1 as f64
}
#[no_mangle]
pub extern "C" fn probe_lang_fingerprint_hi() -> u32 {
    (selftest::lang_workload().2 >> 32) as u32
}
#[no_mangle]
pub extern "C" fn probe_lang_fingerprint_lo() -> u32 {
    selftest::lang_workload().2 as u32
}

/// Parse only. Returns 0 parsed, 1 syntax error, 2 unsupported, 3 too deep.
#[no_mangle]
pub extern "C" fn probe_parse(ptr: *const u8, len: usize) -> u32 {
    // SAFETY: the host passes a buffer it got from `probe_alloc` and filled.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    let src = String::from_utf8_lossy(bytes).into_owned();
    match fabric_engine::syntax::parse_script(&src, false) {
        Ok(_) => 0,
        Err(e) => match e.kind {
            fabric_engine::syntax::ErrKind::Syntax => 1,
            fabric_engine::syntax::ErrKind::Unsupported => 2,
            fabric_engine::syntax::ErrKind::TooDeep | fabric_engine::syntax::ErrKind::Stopped(_) => 3,
        },
    }
}

/// Spike builds only: 0 stack, 1 fused stack ops, 2 register code. Affects the
/// machines `probe_run` creates after this call.
#[cfg(feature = "spike")]
#[no_mangle]
pub extern "C" fn probe_set_mode(m: u32) {
    use fabric_engine::vm::reg::{set_mode, Mode};
    set_mode(match m {
        1 => Mode::Fused,
        2 => Mode::Reg,
        _ => Mode::Stack,
    });
}
