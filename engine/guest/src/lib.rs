//! The `qg_*` interface of the shipped module (`../../../src/lib.rs`) on the engine: the same exports and imports, so a
//! host can load either file. What they do is `fabric_engine::session`; here are only the numbers and pointers of the
//! boundary. `scripts/contract` holds both modules to the same answers.
//!
//! This crate has the only unsafe code of the engine, in this file and in `alloc.rs`.
mod alloc;
#[cfg(feature = "measure")]
mod measure;

use fabric_engine::budget::{Gate, Question};
use fabric_engine::session::{Kind, Options, Sessions, State};
use fabric_engine::vm::host::Host;
use std::ptr::null_mut;

/// What `qg_last_engine` answers. 2 is QuickJS, the engine of the shipped module.
const ENGINE: i32 = 3;
/// The error of a program whose text is not in memory.
const NO_SOURCE: &str = "the source is not in memory";

#[link(wasm_import_module = "env")]
extern "C" {
    fn qg_host_call(
        session: u32,
        promise: u32,
        reference: *const u8,
        reference_len: usize,
        args: *const u8,
        args_len: usize,
    );
    fn qg_host_sync(
        session: u32,
        op: *const u8,
        op_len: usize,
        arg: *const u8,
        arg_len: usize,
        out: *mut u8,
        out_len: usize,
    ) -> i32;
    fn qg_host_print(session: u32, line: *const u8, line_len: usize);
    fn qg_should_interrupt(session: u32) -> i32;
    fn qg_now_us() -> f64;
}

thread_local! {
    static SESSIONS: Sessions = Sessions::default();
}

fn sessions<T>(f: impl FnOnce(&Sessions) -> T) -> T {
    SESSIONS.with(f)
}

/// The host behind the imports. It may call the exports before it returns: `Sessions` is made for that, and nothing
/// here holds on to anything meanwhile.
struct Env {
    session: u32,
}

impl Host for Env {
    fn call(&mut self, promise: u32, reference: &str, args: &str) {
        // SAFETY: both texts stay where they are until the call returns. The host only reads them.
        unsafe {
            qg_host_call(
                self.session,
                promise,
                reference.as_ptr(),
                reference.len(),
                args.as_ptr(),
                args.len(),
            )
        }
    }

    fn sync(&mut self, op: &str, arg: &str, out: &mut [u8]) -> i32 {
        let at = if out.is_empty() { null_mut() } else { out.as_mut_ptr() };
        // SAFETY: as above, and the host writes no more than `out.len()` bytes to `out`, which nobody else has.
        unsafe {
            qg_host_sync(
                self.session,
                op.as_ptr(),
                op.len(),
                arg.as_ptr(),
                arg.len(),
                at,
                out.len(),
            )
        }
    }

    fn print(&mut self, line: &str) {
        // SAFETY: as in `call`.
        unsafe { qg_host_print(self.session, line.as_ptr(), line.len()) }
    }

    fn now_us(&mut self) -> f64 {
        // SAFETY: only a number comes back.
        unsafe { qg_now_us() }
    }
}

fn should_stop(q: &Question) -> bool {
    let calls = alloc::calls();
    // SAFETY: a number goes there and another comes back.
    let stop = sessions(|s| s.should_stop(q, || unsafe { qg_should_interrupt(q.id) } != 0));
    q.used_memory.set(calls != alloc::calls());
    stop
}

/// The bytes a host names. A null pointer is none, whatever the length says. `None` if they are not all in memory.
///
/// # Safety
/// The host wrote them there and leaves them alone until the export returns.
unsafe fn bytes<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if ptr.is_null() || len == 0 {
        return Some(&[]);
    }
    let end = (ptr as usize).checked_add(len)?;
    // Compared in pages: the bytes of a whole memory of 4 GiB are one more than a `usize` has.
    let is_there = (end - 1) / PAGE < core::arch::wasm32::memory_size::<0>() && len <= isize::MAX as usize;
    is_there.then(|| std::slice::from_raw_parts(ptr, len))
}

const PAGE: usize = 64 * 1024;

/// Do what may run a script, with memory kept aside for it.
fn begin<T>(f: impl FnOnce(&Sessions) -> T) -> T {
    alloc::begin();
    sessions(f)
}

fn done(yes: bool) -> i32 {
    if yes {
        0
    } else {
        -1
    }
}

// ---- memory --------------------------------------------------------------------------------

/// A block of `len` bytes for the host, or null if there is none.
#[no_mangle]
pub extern "C" fn qg_alloc(len: usize) -> *mut u8 {
    alloc::for_host(len)
}

/// Give back a block.
///
/// # Safety
/// It is null, or came from `qg_alloc(len)` and was not given back yet.
#[no_mangle]
pub unsafe extern "C" fn qg_dealloc(ptr: *mut u8, len: usize) {
    alloc::from_host(ptr, len);
}

/// The memory that all sessions count: 0 without one.
#[no_mangle]
pub extern "C" fn qg_heap_used() -> usize {
    sessions(|s| s.used() as usize)
}

// ---- sessions ------------------------------------------------------------------------------

/// Make a session that may use `memory_limit` bytes, or any number of them if that is 0. 0 if there is no room for one.
#[no_mangle]
pub extern "C" fn qg_session_new(memory_limit: u32) -> u32 {
    let options = Options {
        memory: match memory_limit {
            0 => u64::MAX,
            n => u64::from(n),
        },
        gate: Some(Gate {
            should_stop,
            id: 0,
            every: Gate::EVERY,
        }),
        room_for: Some(alloc::room_for),
        #[cfg(feature = "measure")]
        fuel: measure::fuel(),
        ..Options::default()
    };
    alloc::count_call();
    sessions(|s| s.open(|session| Box::new(Env { session }), options))
}

/// Let go of a session. One that runs, because the host was called from it, ends when the host returns.
#[no_mangle]
pub extern "C" fn qg_session_free(id: u32) {
    sessions(|s| s.free(id));
}

/// Set how many loops and calls each program may take, 0 for any number. -1 if there is no such session.
#[no_mangle]
pub extern "C" fn qg_set_step_limit(id: u32, steps: u32) -> i32 {
    let turns = (steps != 0).then_some(u64::from(steps));
    done(sessions(|s| s.set_turns(id, turns)))
}

/// The engine that runs programs of this session, 0 before the first.
#[no_mangle]
pub extern "C" fn qg_last_engine(id: u32) -> i32 {
    if sessions(|s| s.began(id)) {
        ENGINE
    } else {
        0
    }
}

/// Give a global the value of a JSON text. -1 if that fails.
///
/// # Safety
/// The two texts are not changed meanwhile.
#[no_mangle]
pub unsafe extern "C" fn qg_set_json(
    id: u32,
    name: *const u8,
    name_len: usize,
    json: *const u8,
    json_len: usize,
) -> i32 {
    let texts = bytes(name, name_len).zip(bytes(json, json_len));
    done(texts.is_some_and(|(name, json)| begin(|s| s.set_json(id, name, json))))
}

/// Give a global a number. -1 if that fails.
///
/// # Safety
/// The name is not changed meanwhile.
#[no_mangle]
pub unsafe extern "C" fn qg_set_f64(id: u32, name: *const u8, name_len: usize, value: f64) -> i32 {
    done(bytes(name, name_len).is_some_and(|name| begin(|s| s.set_f64(id, name, value))))
}

// ---- programs ------------------------------------------------------------------------------

/// Run a program: 0 if it waits for a promise, 1 if it is done, 2 if it failed.
///
/// # Safety
/// The two texts are not changed meanwhile.
#[no_mangle]
pub unsafe extern "C" fn qg_eval(id: u32, source: *const u8, len: usize, file: *const u8, file_len: usize) -> i32 {
    run(id, bytes(source, len), bytes(file, file_len), Sessions::eval)
}

/// The same for a program whose value is never waited for.
///
/// # Safety
/// The two texts are not changed meanwhile.
#[no_mangle]
pub unsafe extern "C" fn qg_eval_c(id: u32, source: *const u8, len: usize, file: *const u8, file_len: usize) -> i32 {
    run(id, bytes(source, len), bytes(file, file_len), Sessions::eval_now)
}

fn run(
    id: u32,
    source: Option<&[u8]>,
    file: Option<&[u8]>,
    eval: impl FnOnce(&Sessions, u32, &[u8], &[u8]) -> State,
) -> i32 {
    begin(|s| match source {
        Some(source) => eval(s, id, source, file.unwrap_or_default()),
        None => s.reject(id, NO_SOURCE),
    }) as i32
}

/// Run the jobs of a program that waits, and say how it is.
#[no_mangle]
pub extern "C" fn qg_poll(id: u32) -> i32 {
    begin(|s| s.poll(id)) as i32
}

/// Settle the promise of a `hostCall`. -1 if there is no such session, or the texts are not in memory.
///
/// # Safety
/// The two texts are not changed meanwhile.
#[no_mangle]
pub unsafe extern "C" fn qg_settle(
    id: u32,
    promise: u32,
    kind: i32,
    payload: *const u8,
    len: usize,
    extra: *const u8,
    extra_len: usize,
) -> i32 {
    let texts = bytes(payload, len).zip(bytes(extra, extra_len));
    done(texts.is_some_and(|(payload, extra)| begin(|s| s.settle(id, promise, kind, payload, extra))))
}

// ---- results -------------------------------------------------------------------------------

/// What the result is: 0 undefined, 1 JSON, 2 the text of an error.
#[no_mangle]
pub extern "C" fn qg_result_kind(id: u32) -> i32 {
    sessions(|s| s.result(id, |kind: Kind, _| kind as i32))
}

/// Where its bytes are, until something else is asked of the session. Null if there are none.
#[no_mangle]
pub extern "C" fn qg_result_ptr(id: u32) -> *const u8 {
    sessions(|s| {
        s.result(id, |_, text| match text {
            [] => std::ptr::null(),
            text => text.as_ptr(),
        })
    })
}

#[no_mangle]
pub extern "C" fn qg_result_len(id: u32) -> usize {
    sessions(|s| s.result(id, |_, text| text.len()))
}

// ---- for the smoke test --------------------------------------------------------------------

/// Whether blocks can be had, grown and given back.
#[no_mangle]
pub extern "C" fn qg_alloc_roundtrip() -> i32 {
    let mut v = vec![0xabu8; 64];
    v.reserve_exact(256);
    let v = std::hint::black_box(v);
    (v.iter().all(|&b| b == 0xab) && v.capacity() >= 320) as i32
}

/// The shipped module tests its C library here. This one has none.
#[no_mangle]
pub extern "C" fn qg_libc_probe() -> i32 {
    1
}
