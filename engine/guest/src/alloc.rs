//! The allocator of the module: the one of the standard library, with a block kept aside for the time when the host's
//! memory has run out.
//!
//! Rust ends the process where an allocation fails, which is a trap that the host cannot take back. So the engine asks
//! `room_for` before it makes anything large and once in a while (`Budget::with_memory`), and ends the program when the
//! answer is no. What it makes between two questions is small, and comes out of the kept block if it must.

use fabric_engine::budget::Room;
use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering::Relaxed};

/// The kept block. Between two questions the counted memory grows by 32 KB (`STEP` in `budget::real`), which can be three
/// times as much when a list doubles, and a few things of limited size are never asked about: the tables of
/// `fabric_engine::unicode` (24 to 97 KB each) and the working memory of a `BigInt` operation.
const KEPT: usize = 768 * 1024;
/// What is kept for a program that begins when there is no block of that size any more. The one before it was ended for
/// that, and this one may let go of what it left.
const LESS: usize = 256 * 1024;
/// The largest request that may open it. The engine has something else to do about a larger one that fails.
const SMALL: usize = 256 * 1024;
/// When there is not as much as this beside the kept block, a collection comes early.
const AHEAD: Layout = layout(256 * 1024);

const fn layout(bytes: usize) -> Layout {
    match Layout::from_size_align(bytes, 16) {
        Ok(l) => l,
        Err(_) => panic!("a layout"),
    }
}

static KEEPS: AtomicPtr<u8> = AtomicPtr::new(null_mut());
/// The size of the kept block, or of the one to have again.
static SIZE: AtomicUsize = AtomicUsize::new(KEPT);

pub struct Guarded;

/// Have the block. False when there is no memory for it.
fn keep() -> bool {
    if KEEPS.load(Relaxed).is_null() {
        // SAFETY: the size is not 0.
        KEEPS.store(unsafe { System.alloc(layout(SIZE.load(Relaxed))) }, Relaxed);
    }
    !KEEPS.load(Relaxed).is_null()
}

/// How often the host has called an export that takes memory.
static CALLS: AtomicUsize = AtomicUsize::new(0);

pub fn calls() -> usize {
    CALLS.load(Relaxed)
}

pub fn count_call() {
    CALLS.store(calls().wrapping_add(1), Relaxed);
}

/// Before a program begins: have the block, or a smaller one if there is only that.
pub fn begin() {
    count_call();
    let size = SIZE.load(Relaxed);
    if size < KEPT && has(layout(KEPT)) {
        give_up();
    }
    if KEEPS.load(Relaxed).is_null() {
        SIZE.store(KEPT, Relaxed);
        if !keep() {
            SIZE.store(LESS, Relaxed);
            keep();
        }
    }
}

/// Give the kept block to the allocator.
fn give_up() {
    let p = KEEPS.swap(null_mut(), Relaxed);
    if !p.is_null() {
        // SAFETY: it came from `System.alloc` with this size, and nothing else has it.
        unsafe { System.dealloc(p, layout(SIZE.load(Relaxed))) };
    }
}

/// Give the kept block to the allocator for a request of `bytes` that failed. False when there is none, or it is not for
/// that.
#[cold]
fn open(bytes: usize) -> bool {
    if bytes > SMALL || KEEPS.load(Relaxed).is_null() {
        return false;
    }
    #[cfg(feature = "measure")]
    count::OPENED.store(count::OPENED.load(Relaxed) + 1, Relaxed);
    give_up();
    true
}

/// Whether a block of `bytes` could be had now. It is asked for and given back.
fn has(l: Layout) -> bool {
    // SAFETY: the size is not 0, and the block goes back as it came.
    unsafe {
        let p = System.alloc(l);
        if p.is_null() {
            return false;
        }
        System.dealloc(p, l);
    }
    true
}

/// The answer for the engine (`fabric_engine::budget::RoomFor`).
pub fn room_for(bytes: usize) -> Room {
    if !keep() {
        return Room::None;
    }
    if bytes != 0 {
        match Layout::from_size_align(bytes, 16) {
            Ok(l) if has(l) => {}
            _ => return Room::None,
        }
    }
    if SIZE.load(Relaxed) == KEPT && has(AHEAD) {
        Room::Plenty
    } else {
        Room::Low
    }
}

fn host_layout(len: usize) -> Option<Layout> {
    Layout::from_size_align(len.max(1), 1).ok()
}

/// A block for the host, or null. It never comes out of the kept block. While that is gone, a small one can still be had
/// as long as something is left after it: a program that lets go of things needs a place for its text.
pub fn for_host(len: usize) -> *mut u8 {
    let Some(l) = host_layout(len) else { return null_mut() };
    count_call();
    if !keep() && (l.size() > SMALL || !has(AHEAD)) {
        return null_mut();
    }
    // SAFETY: the size is not 0.
    let p = unsafe { System.alloc(l) };
    count::took(p, l.size());
    p
}

/// Take a block back from the host.
///
/// # Safety
/// `p` is null or came from `for_host(len)`.
pub unsafe fn from_host(p: *mut u8, len: usize) {
    if let (false, Some(l)) = (p.is_null(), host_layout(len)) {
        count::gave(l.size());
        System.dealloc(p, l);
    }
}

// SAFETY: every block comes from the system's allocator and goes back to it as it came.
unsafe impl GlobalAlloc for Guarded {
    #[inline]
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let mut p = System.alloc(l);
        if p.is_null() && open(l.size()) {
            p = System.alloc(l);
        }
        count::took(p, l.size());
        p
    }
    #[inline]
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let mut p = System.alloc_zeroed(l);
        if p.is_null() && open(l.size()) {
            p = System.alloc_zeroed(l);
        }
        count::took(p, l.size());
        p
    }
    #[inline]
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        count::gave(l.size());
        System.dealloc(p, l)
    }
    #[inline]
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let mut q = System.realloc(p, l, n);
        if q.is_null() && open(n) {
            q = System.realloc(p, l, n);
        }
        if !q.is_null() {
            count::gave(l.size());
            count::took(q, n);
        }
        q
    }
}

#[global_allocator]
static ALLOCATOR: Guarded = Guarded;

/// What the measurements read.
#[cfg(feature = "measure")]
pub mod count {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    pub static LIVE: AtomicUsize = AtomicUsize::new(0);
    pub static PEAK: AtomicUsize = AtomicUsize::new(0);
    pub static LARGEST: AtomicUsize = AtomicUsize::new(0);
    pub static OPENED: AtomicUsize = AtomicUsize::new(0);
    pub fn took(p: *mut u8, bytes: usize) {
        if !p.is_null() {
            let live = LIVE.load(Relaxed) + bytes;
            LIVE.store(live, Relaxed);
            PEAK.fetch_max(live, Relaxed);
            LARGEST.fetch_max(bytes, Relaxed);
        }
    }
    pub fn gave(bytes: usize) {
        LIVE.store(LIVE.load(Relaxed) - bytes, Relaxed);
    }
}
#[cfg(not(feature = "measure"))]
mod count {
    pub fn took(_: *mut u8, _: usize) {}
    pub fn gave(_: usize) {}
}
