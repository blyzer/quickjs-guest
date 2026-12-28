//! For tests: say no to a request for memory though it is there. A limit is only met where a program uses more than ever
//! before, and a host is only asked about large blocks, so neither reaches every request. Not in release builds.

use std::cell::Cell;

/// Requests to let through, how many to refuse after them, and how many there were.
type Plan = Cell<(u64, u64, u64)>;

thread_local! {
    static COUNTED: Plan = const { Cell::new((0, 0, 0)) };
    static REAL: Plan = const { Cell::new((0, 0, 0)) };
}

/// Refuse to count bytes (`Budget::reserve`), as if the limit were met: `times` requests, after `n` others.
pub fn counted_after(n: u64, times: u64) {
    COUNTED.set((n, times, 0));
}

/// Refuse the storage itself, as if the machine had none left.
pub fn real_after(n: u64, times: u64) {
    REAL.set((n, times, 0));
}

/// How many requests of both kinds there were since the plan for each was made.
pub fn asked() -> (u64, u64) {
    (COUNTED.get().2, REAL.get().2)
}

fn next(plan: &'static std::thread::LocalKey<Plan>) -> bool {
    let (n, times, asked) = plan.get();
    let refused = n == 0 && times > 0;
    plan.set((n.saturating_sub(1), times - u64::from(refused), asked + 1));
    refused
}

pub(super) fn counted() -> bool {
    next(&COUNTED)
}

pub(super) fn real() -> bool {
    next(&REAL)
}
