//! The engine behind the exports of the shipped module (`../../src/lib.rs`): the part that decides about memory.
mod alloc;

use fabric_engine::budget::{Budget, Gate, Question, Room};
use fabric_engine::lang::Outcome;
use fabric_engine::vm::Vm;
use std::borrow::Cow;
use std::cell::RefCell;

/// Part of the limit of a session that a program only gets when the ones before it have filled the rest.
const GRACE: u64 = 32 * 1024;

struct Session {
    vm: Vm,
    result: Vec<u8>,
    state: i32,
    limit: u64,
    /// The last program met a limit.
    stopped: bool,
}

#[link(wasm_import_module = "env")]
extern "C" {
    fn qg_should_interrupt(session: u32) -> i32;
}

fn should_stop(q: &Question) -> bool {
    // SAFETY: a number goes there and another comes back.
    unsafe { qg_should_interrupt(q.id) != 0 }
}

/// The fuel of a program. The step limits of the shipped module are not part of this prototype.
static FUEL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1 << 52);

thread_local! {
    static SESSIONS: RefCell<Vec<Option<Box<Session>>>> = const { RefCell::new(Vec::new()) };
}

fn with<T>(id: u32, none: T, f: impl FnOnce(&mut Session) -> T) -> T {
    SESSIONS.with(|s| match s.borrow_mut().get_mut((id as usize).wrapping_sub(1)) {
        Some(Some(s)) => f(s),
        _ => none,
    })
}

#[no_mangle]
pub extern "C" fn qg_alloc(len: usize) -> *mut u8 {
    let mut v: Vec<u8> = Vec::new();
    if v.try_reserve_exact(len.max(1)).is_err() {
        return std::ptr::null_mut();
    }
    std::mem::ManuallyDrop::new(v).as_mut_ptr()
}

/// # Safety
/// `ptr` came from `qg_alloc(len)`, or is null.
#[no_mangle]
pub unsafe extern "C" fn qg_dealloc(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        drop(Vec::from_raw_parts(ptr, 0, len.max(1)));
    }
}

#[no_mangle]
pub extern "C" fn qg_alloc_roundtrip() -> i32 {
    let mut v = vec![0xabu8; 64];
    v.reserve_exact(256);
    let v = std::hint::black_box(v);
    (v[63] == 0xab && v.capacity() >= 320) as i32
}

#[no_mangle]
pub extern "C" fn qg_libc_probe() -> i32 {
    1
}

/// The memory that the sessions count: 0 without one.
#[no_mangle]
pub extern "C" fn qg_heap_used() -> usize {
    SESSIONS.with(|s| {
        s.borrow()
            .iter()
            .flatten()
            .map(|s| s.vm.heap.budget.total_used() as usize)
            .sum()
    })
}

#[no_mangle]
pub extern "C" fn qg_session_new(memory_limit: u32) -> u32 {
    let limit = if memory_limit == 0 {
        u64::MAX
    } else {
        u64::from(memory_limit)
    };
    if alloc::room_for(0) == Room::None {
        return 0;
    }
    let Ok(vm) = Vm::new(Budget::with_memory(u64::MAX, limit, alloc::room_for)) else {
        return 0;
    };
    let mut s = Box::new(Session {
        vm,
        result: Vec::new(),
        state: 0,
        limit,
        stopped: false,
    });
    SESSIONS.with(|all| {
        let mut all = all.borrow_mut();
        let place = all.iter().position(Option::is_none).unwrap_or_else(|| {
            all.push(None);
            all.len() - 1
        });
        let id = place as u32 + 1;
        s.vm.set_gate(Some(Gate {
            should_stop,
            id,
            every: Gate::EVERY,
        }));
        all[place] = Some(s);
        id
    })
}

#[no_mangle]
pub extern "C" fn qg_session_free(id: u32) {
    let gone = SESSIONS.with(|s| {
        let mut all = s.borrow_mut();
        let gone = all.get_mut((id as usize).wrapping_sub(1)).and_then(Option::take);
        if all.iter().all(Option::is_none) {
            *all = Vec::new();
        }
        gone
    });
    drop(gone);
}

const OUT_OF_MEMORY: i32 = -1;

/// `name: message` in the storage of `message`, which can be large; without the name if there is no memory to add it.
fn named(name: &str, mut message: String) -> String {
    if message.try_reserve_exact(name.len() + 2).is_ok() {
        message.insert_str(0, ": ");
        message.insert_str(0, name);
    }
    message
}

/// # Safety
/// `ptr` and `len` name a text in memory.
#[no_mangle]
pub unsafe extern "C" fn qg_eval(id: u32, ptr: *const u8, len: usize, _file: *const u8, _file_len: usize) -> i32 {
    let bytes = std::slice::from_raw_parts(ptr, len);
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        // Each bad byte becomes three, in a text that doubles.
        Err(_) if alloc::room_for(6 * len) == Room::None => return OUT_OF_MEMORY,
        Err(_) => String::from_utf8_lossy(bytes),
    };
    with(id, -1, |s| {
        s.result = Vec::new();
        let is_short = std::mem::take(&mut s.stopped) || alloc::room_for(0) != Room::Plenty;
        let fuel = FUEL.load(std::sync::atomic::Ordering::Relaxed);
        s.vm.start_program(s.limit.saturating_sub(GRACE), GRACE, is_short);
        s.vm.heap.budget.begin(fuel, u64::MAX);
        let (state, text) = match s.vm.run_source(&text) {
            Outcome::Ok { value } => (1, value),
            Outcome::Error { name, message } => (2, named(&name, message)),
            Outcome::SyntaxError { message } => (2, named("SyntaxError", message)),
            Outcome::Unsupported { what } => (2, what),
            Outcome::Trap(t) => {
                s.stopped = true;
                (2, t.name().to_string())
            }
            Outcome::Pending => (0, String::new()),
        };
        s.result = text.into_bytes();
        s.state = state;
        state
    })
}

#[no_mangle]
pub extern "C" fn qg_result_kind(id: u32) -> i32 {
    with(id, 0, |s| s.state)
}
#[no_mangle]
pub extern "C" fn qg_result_ptr(id: u32) -> *const u8 {
    with(id, std::ptr::null(), |s| s.result.as_ptr())
}
#[no_mangle]
pub extern "C" fn qg_result_len(id: u32) -> usize {
    with(id, 0, |s| s.result.len())
}

#[cfg(feature = "measure")]
mod measure {
    use super::*;
    use std::sync::atomic::Ordering::Relaxed;

    #[no_mangle]
    pub extern "C" fn m_live() -> usize {
        alloc::count::LIVE.load(Relaxed)
    }
    /// The most that was live since the last call.
    #[no_mangle]
    pub extern "C" fn m_peak() -> usize {
        alloc::count::PEAK.swap(alloc::count::LIVE.load(Relaxed), Relaxed)
    }
    #[no_mangle]
    pub extern "C" fn m_largest() -> usize {
        alloc::count::LARGEST.swap(0, Relaxed)
    }
    /// How often the kept block was opened.
    #[no_mangle]
    pub extern "C" fn m_opened() -> usize {
        alloc::count::OPENED.load(Relaxed)
    }
    #[no_mangle]
    pub extern "C" fn m_counted(id: u32) -> f64 {
        with(id, 0.0, |s| s.vm.heap.budget.total_used() as f64)
    }
    #[no_mangle]
    pub extern "C" fn m_counted_peak(id: u32) -> f64 {
        with(id, 0.0, |s| s.vm.heap.budget.mem_peak() as f64)
    }
    #[no_mangle]
    pub extern "C" fn m_fuel(id: u32) -> f64 {
        with(id, 0.0, |s| s.vm.heap.budget.fuel_used() as f64)
    }
    /// The fuel of each program after this.
    #[no_mangle]
    pub extern "C" fn m_set_fuel(fuel: f64) {
        FUEL.store(fuel as u64, Relaxed);
    }
    #[no_mangle]
    pub extern "C" fn m_vm_size() -> usize {
        std::mem::size_of::<Vm>()
    }
}
