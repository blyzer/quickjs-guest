//! The clock of a machine. Without a host it stands still at a time that is a field of the machine, so a run
//! repeats exactly. A host can answer for it instead: then it is asked at every reading, and a run repeats if its
//! answers do.

use super::{Vm, R};

/// Fuel of a question to the host, on top of the call that asks it.
const ASK_FUEL: u64 = 16;

/// The first and the last time a `Date` can hold, in microseconds.
const MAX_US: f64 = 8.64e18;

/// Where the time comes from.
pub(crate) enum Clock {
    /// It is always this time, in milliseconds since the epoch, which is one a `Date` can hold.
    Fixed(i64),
    /// Asked at every reading for microseconds since the epoch. Whatever it answers is taken for some time
    /// (`time_of`), also an earlier one than before.
    Host(Box<dyn FnMut() -> f64>),
    /// The same, answered by the host of the session (`vm::host`).
    Session,
}

/// The microseconds a host meant: whole ones in the range of a `Date`, and 0 for NaN.
fn time_of(us: f64) -> i64 {
    us.clamp(-MAX_US, MAX_US) as i64
}

impl Vm {
    /// Have `Date.now()`, `new Date()` and `performance.now()` ask `now` for the microseconds since the epoch.
    pub fn set_clock(&mut self, now: impl FnMut() -> f64 + 'static) {
        self.clock = Clock::Host(Box::new(now));
    }

    /// The time in microseconds since the epoch. The only place that asks the host. No script runs in here, so
    /// callers need no roots.
    fn read_clock(&mut self) -> R<i64> {
        Ok(match &mut self.clock {
            Clock::Fixed(ms) => *ms * 1000,
            Clock::Host(now) => {
                self.heap.budget.charge(ASK_FUEL)?;
                time_of(now())
            }
            // What the host does meanwhile to the session is not done here, as no script may run: it waits for the next
            // call of a host function, or the next job.
            Clock::Session => {
                self.heap.budget.charge(ASK_FUEL)?;
                time_of(self.ask_host(|h| h.now_us())?)
            }
        })
    }

    /// The time as a `Date` has it: whole milliseconds.
    pub(super) fn now_ms(&mut self) -> R<f64> {
        Ok((self.read_clock()? / 1000) as f64)
    }

    /// The time in milliseconds with the microseconds as a fraction. The two parts are added in this order because
    /// QuickJS does, which can show in the last bit.
    pub(super) fn precise_now(&mut self) -> R<f64> {
        let us = self.read_clock()?;
        Ok((us / 1000) as f64 + (us % 1000) as f64 / 1000.0)
    }

    /// Reseed `Math.random` from the time and the number of the session, so that two sessions differ even if the
    /// clock does not move.
    pub fn seed_random_from_clock(&mut self, session: u32) -> R<()> {
        let time = self.read_clock()? as u64;
        let a = mix(mix(time) ^ u64::from(session));
        self.seed_random([a, mix(a)]);
        Ok(())
    }
}

/// A step of splitmix64: another number for every number, with all bits changed.
fn mix(n: u64) -> u64 {
    let n = n.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let n = (n ^ (n >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let n = (n ^ (n >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    n ^ (n >> 31)
}
