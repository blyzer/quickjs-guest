//! A thread for tests that nest as deep as the engine allows. The limits (`src/stack.rs`) are measured on
//! optimized code: a release build must stay within the 2 MiB these tests give it, and CI runs
//! `cargo test --release --test nesting` for that. The frames of a debug build are several times as large and
//! not what the limits promise anything about, so it gets more.

const STACK: usize = if cfg!(debug_assertions) { 64 << 20 } else { 2 << 20 };

pub fn on_test_stack<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .stack_size(STACK)
            .spawn_scoped(s, f)
            .unwrap()
            .join()
            .unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}
