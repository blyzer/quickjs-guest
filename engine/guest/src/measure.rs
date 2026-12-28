//! Exports for measurements and for the scripts that attack the module, in a build with `--features measure`.
use super::{alloc, sessions};
use fabric_engine::vm::Vm;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

static FUEL: AtomicU64 = AtomicU64::new(u64::MAX);

pub fn fuel() -> u64 {
    FUEL.load(Relaxed)
}

/// The fuel of each program of the sessions that are made from here on.
#[no_mangle]
pub extern "C" fn m_set_fuel(fuel: f64) {
    FUEL.store(fuel as u64, Relaxed);
}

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

/// 0 for a session that runs or is not there.
fn look(id: u32, f: impl FnOnce(&Vm) -> u64) -> f64 {
    sessions(|s| s.look(id, |s| f(s.vm())).unwrap_or(0)) as f64
}

#[no_mangle]
pub extern "C" fn m_counted(id: u32) -> f64 {
    look(id, |vm| vm.heap.budget.total_used())
}

#[no_mangle]
pub extern "C" fn m_counted_peak(id: u32) -> f64 {
    look(id, |vm| vm.heap.budget.mem_peak())
}

#[no_mangle]
pub extern "C" fn m_fuel(id: u32) -> f64 {
    look(id, |vm| vm.heap.budget.fuel_used())
}

#[no_mangle]
pub extern "C" fn m_vm_size() -> usize {
    std::mem::size_of::<Vm>()
}
