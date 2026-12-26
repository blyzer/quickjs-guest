//! Heap for the C engine.
//!
//! QuickJS calls `malloc`, `calloc`, `realloc`, and `free`. Those symbols are
//! defined here and resolved before `wasi-libc`, so the C engine's heap is the
//! Rust global allocator. `memcpy` and libm still come from `wasi-libc`.

use std::alloc::{alloc, alloc_zeroed, dealloc, Layout};
use std::mem::size_of;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};

/// `0` means no cap. Any other value is the most bytes this heap will hand out.
static LIMIT: AtomicUsize = AtomicUsize::new(0);
static USED: AtomicUsize = AtomicUsize::new(0);

/// Sets the heap cap. `0` leaves the heap uncapped.
pub fn set_limit(bytes: usize) {
    LIMIT.store(bytes, Ordering::Relaxed);
}

/// Bytes currently charged to the C heap.
pub fn used() -> usize {
    USED.load(Ordering::Relaxed)
}

/// The heap cap, or `0` for none.
pub fn limit() -> usize {
    LIMIT.load(Ordering::Relaxed)
}

fn try_charge(bytes: usize) -> bool {
    let limit = LIMIT.load(Ordering::Relaxed);
    let mut current = USED.load(Ordering::Relaxed);
    loop {
        let Some(next) = current.checked_add(bytes) else {
            return false;
        };
        if limit != 0 && next > limit {
            return false;
        }
        match USED.compare_exchange_weak(current, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return true,
            Err(observed) => current = observed,
        }
    }
}

fn uncharge(bytes: usize) {
    USED.fetch_sub(bytes, Ordering::Relaxed);
}

const ALIGN: usize = 16;

#[repr(C)]
struct Header {
    layout_size: usize,
}

fn layout_for(user_size: usize) -> Option<Layout> {
    let bytes = size_of::<Header>().checked_add(user_size.max(1))?;
    let layout = Layout::from_size_align(bytes, ALIGN).ok()?;
    let rounded = layout.size().checked_add(ALIGN - 1)? & !(ALIGN - 1);
    Layout::from_size_align(rounded, ALIGN).ok()
}

unsafe fn header(user: *mut u8) -> *mut Header {
    user.sub(size_of::<Header>()) as *mut Header
}

unsafe fn allocate(user_size: usize, zero: bool) -> *mut u8 {
    let Some(layout) = layout_for(user_size) else {
        return ptr::null_mut();
    };
    if !try_charge(layout.size()) {
        return ptr::null_mut();
    }
    let raw = if zero {
        alloc_zeroed(layout)
    } else {
        alloc(layout)
    };
    if raw.is_null() {
        uncharge(layout.size());
        return raw;
    }
    ptr::write(
        raw as *mut Header,
        Header {
            layout_size: layout.size(),
        },
    );
    raw.add(size_of::<Header>())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn malloc(size: usize) -> *mut u8 {
    allocate(size, false)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn calloc(count: usize, size: usize) -> *mut u8 {
    let Some(bytes) = count.checked_mul(size) else {
        return ptr::null_mut();
    };
    allocate(bytes, true)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn free(user: *mut u8) {
    if user.is_null() {
        return;
    }
    let hdr = header(user);
    let layout_size = (*hdr).layout_size;
    let Ok(layout) = Layout::from_size_align(layout_size, ALIGN) else {
        return;
    };
    uncharge(layout_size);
    dealloc(hdr as *mut u8, layout);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn realloc(user: *mut u8, size: usize) -> *mut u8 {
    if user.is_null() {
        return malloc(size);
    }
    if size == 0 {
        free(user);
        return ptr::null_mut();
    }
    let hdr = header(user);
    let old_layout_size = (*hdr).layout_size;
    let Ok(old_layout) = Layout::from_size_align(old_layout_size, ALIGN) else {
        return ptr::null_mut();
    };
    let Some(new_layout) = layout_for(size) else {
        return ptr::null_mut();
    };
    let old_size = old_layout.size();
    let new_size = new_layout.size();
    if new_size > old_size && !try_charge(new_size - old_size) {
        return ptr::null_mut();
    }
    let raw = std::alloc::realloc(hdr as *mut u8, old_layout, new_size);
    if raw.is_null() {
        if new_size > old_size {
            uncharge(new_size - old_size);
        }
        return raw;
    }
    if new_size < old_size {
        uncharge(old_size - new_size);
    }
    ptr::write(
        raw as *mut Header,
        Header {
            layout_size: new_size,
        },
    );
    raw.add(size_of::<Header>())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn malloc_usable_size(user: *mut u8) -> usize {
    if user.is_null() {
        return 0;
    }
    let hdr = header(user);
    (*hdr).layout_size - size_of::<Header>()
}

/// Exercises the C heap symbols. Returns 1 when malloc, growth, and free agree.
#[unsafe(no_mangle)]
pub extern "C" fn qg_alloc_roundtrip() -> i32 {
    unsafe {
        let before = used();
        let first = malloc(64);
        if first.is_null() || malloc_usable_size(first) < 64 || used() <= before {
            return 0;
        }
        ptr::write_bytes(first, 0xab, 64);
        let grown = realloc(first, 256);
        if grown.is_null() || *grown != 0xab || malloc_usable_size(grown) < 256 {
            return 0;
        }
        let many = calloc(4, 32);
        if many.is_null() || *many != 0 {
            free(grown);
            return 0;
        }
        free(many);
        free(grown);
        if used() != before {
            0
        } else {
            1
        }
    }
}

/// Bytes currently charged to the C heap.
#[unsafe(no_mangle)]
pub extern "C" fn qg_heap_used() -> usize {
    used()
}
