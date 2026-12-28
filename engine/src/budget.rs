//! Deterministic resource accounting.
//!
//! Fuel and memory are *computed*, never measured: the same program on any
//! platform spends the same fuel and the same bytes. Nothing here reads a clock,
//! `size_of`, or the allocator, so wasm32 and x86-64 agree.

/// Fuel charged for an allocation of `bytes`: one unit plus one per 64 bytes.
pub const ALLOC_FUEL_SHIFT: u32 = 6;
/// Fuel charged for copying or scanning `n` units of text or properties.
pub const COPY_FUEL_SHIFT: u32 = 4;

mod gate;
mod meter;
mod real;
#[cfg(debug_assertions)]
pub mod refuse;

pub use gate::{Gate, Question};
pub use meter::Meter;
pub(crate) use real::{grow_list, real_refused, LOOK_EVERY};
pub use real::{Room, RoomFor, LARGE};
use std::cell::Cell;

/// Why execution stopped before producing a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trap {
    OutOfFuel,
    OutOfMemory,
    /// Source nesting or call depth beyond the configured counter.
    TooDeep,
    StringTooLong,
    /// The host said stop (`Gate`).
    Interrupted,
}

impl Trap {
    pub fn name(self) -> &'static str {
        match self {
            Trap::OutOfFuel => "OutOfFuel",
            Trap::OutOfMemory => "OutOfMemory",
            Trap::TooDeep => "TooDeep",
            Trap::StringTooLong => "StringTooLong",
            Trap::Interrupted => "Interrupted",
        }
    }
}

/// See `Budget::is_tight`.
pub(crate) const TIGHT: u64 = 4096;

/// Fuel and heap limits plus the counters that enforce them.
#[derive(Clone, Debug)]
pub struct Budget {
    /// What every charge compares with: the fuel at which the gate is asked next, or the limit if that comes first.
    /// Whatever needs more goes to `ask`.
    ask_at: u64,
    /// Only rises, through all programs of a machine.
    fuel_used: u64,
    /// What `step` compares with, never more than `ask_at` or `look_at`. Only `aim` raises it. To set it to 0 is always
    /// right: the next instruction then looks closer (`step_due`).
    stop: u64,
    /// 0 once the program was stopped for another reason than its fuel, until `begin`.
    fuel_limit: u64,
    /// What a charge over `fuel_limit` is told.
    over: Trap,
    gate: Option<Gate>,
    /// Loops and calls (`turn`), and how many there may be. Compared only at the gate.
    turns: u64,
    turn_limit: u64,
    mem_limit: u64,
    mem_used: u64,
    /// The least `mem_used` was since `start_taking`.
    mem_low: u64,
    /// Bytes held outside the heap (lists of native code, module records). They count
    /// against the limit and the peak, but not against `mem_used`, which the
    /// heap's own accounting must equal.
    ext_used: u64,
    mem_peak: u64,
    /// `is_tight` from more than so many bytes in use, and what it leaves free below the limit.
    tight_from: u64,
    margin: u64,
    /// Bytes in use at which the next collection is due.
    soft_limit: u64,
    /// The machine's own memory (`budget::real`), and the bytes in use from which on `reserve` has to look closer: the
    /// limit, or less when there is something to ask.
    room_for: Option<RoomFor>,
    mark: u64,
    /// The largest block it was asked about since the last look. Native code may be about to make it.
    asked: Cell<u64>,
    /// The fuel after which a program looks how much memory is left. Without `room_for` it never does.
    look_at: u64,
    /// Bytes in use after the last collection, and the fuel used then.
    collected: u64,
    collected_at: u64,
    /// See `starve`.
    starved: bool,
    /// Native stack in use, as `stack` counts it. It is no limit of a budget, but whoever is asked something from here
    /// has to know it (`Question`).
    pub(crate) native_stack: u32,
}

impl Budget {
    pub fn new(fuel_limit: u64, mem_limit: u64) -> Budget {
        Budget {
            ask_at: fuel_limit,
            fuel_used: 0,
            stop: 0,
            fuel_limit,
            over: Trap::OutOfFuel,
            gate: None,
            turns: 0,
            turn_limit: u64::MAX,
            mem_limit,
            mem_used: 0,
            mem_low: 0,
            ext_used: 0,
            mem_peak: 0,
            tight_from: mem_limit.saturating_sub(TIGHT),
            margin: TIGHT,
            soft_limit: u64::MAX,
            room_for: None,
            mark: mem_limit,
            asked: Cell::new(0),
            look_at: u64::MAX,
            collected: 0,
            collected_at: 0,
            starved: false,
            native_stack: 0,
        }
    }

    pub fn unlimited() -> Budget {
        Budget::new(u64::MAX, u64::MAX)
    }

    /// Spend `n` fuel. The counter keeps counting past the limit so the caller
    /// can report how far it got, but every later charge fails too.
    #[inline]
    pub fn charge(&mut self, n: u64) -> Result<(), Trap> {
        self.fuel_used = self.fuel_used.saturating_add(n);
        if self.fuel_used > self.ask_at {
            self.ask()
        } else {
            Ok(())
        }
    }

    /// `charge` without a question: whoever is due to be asked is so at the next charge.
    pub(crate) fn charge_unasked(&mut self, n: u64) -> Result<(), Trap> {
        self.fuel_used = self.fuel_used.saturating_add(n);
        if self.fuel_used > self.fuel_limit {
            Err(self.over)
        } else {
            Ok(())
        }
    }

    /// Spend `n` fuel as `n` charges of one would: a run that ends here is one unit over the limit.
    #[inline]
    pub fn charge_each(&mut self, n: u64) -> Result<(), Trap> {
        let used = self.fuel_used.saturating_add(n);
        if used > self.ask_at {
            return self.ask_each(used);
        }
        self.fuel_used = used;
        Ok(())
    }

    #[cold]
    #[inline(never)]
    fn ask_each(&mut self, used: u64) -> Result<(), Trap> {
        self.fuel_used = if used > self.fuel_limit {
            self.fuel_used.max(self.fuel_limit).saturating_add(1)
        } else {
            used
        };
        self.ask()
    }

    /// Spend one fuel: the dispatch loop's charge for every instruction. The counter cannot
    /// overflow in any run that could finish (2^64 instructions), so it adds without the
    /// saturation `charge` needs for the large charges.
    #[inline(always)]
    pub fn charge_one(&mut self) -> Result<(), Trap> {
        self.fuel_used = self.fuel_used.wrapping_add(1);
        if self.fuel_used > self.ask_at {
            self.ask()
        } else {
            Ok(())
        }
    }

    /// Spend `n` fuel if that much is left before the next question. The caller that is told no goes the slow way, which
    /// charges the same, asks, and fails or goes on: both ways must do the same.
    #[inline(always)]
    pub(crate) fn spend(&mut self, n: u64) -> bool {
        let used = self.fuel_used.wrapping_add(n);
        let fits = used <= self.ask_at;
        if fits {
            self.fuel_used = used;
        }
        fits
    }

    /// The dispatch loop's charge for every instruction, `charge_one` with everything else that can be due in the same
    /// comparison. On `true` the caller asks `step_due`.
    #[inline(always)]
    pub(crate) fn step(&mut self) -> bool {
        self.fuel_used = self.fuel_used.wrapping_add(1);
        self.fuel_used > self.stop
    }

    /// `step` for `n` more units at once, if none of them ends the run and no collection is due: for an op that also does
    /// what the next ones would. False, with nothing charged, otherwise.
    #[inline(always)]
    pub(crate) fn step_ahead(&mut self, n: u64) -> bool {
        let used = self.fuel_used.wrapping_add(n);
        let fits = used <= self.stop;
        if fits {
            self.fuel_used = used;
        }
        fits
    }

    /// After a `step` that said so: whether the program is over, or there is something to do before the instruction
    /// (`Vm::attend`). It must not ask the gate itself: a call to the host in here costs the instruction loop 1 to 2%.
    pub(crate) fn step_due(&mut self) -> Result<bool, Trap> {
        if self.fuel_used > self.fuel_limit {
            return Err(self.over);
        }
        if self.starved {
            return Err(self.end_starved());
        }
        let due = self.has_work() || self.fuel_used > self.ask_at;
        if !due {
            self.aim();
        }
        Ok(due)
    }

    /// Set `stop` for the instructions that follow: to the first point where one of them has something to do.
    pub(crate) fn aim(&mut self) {
        self.stop = if self.collection_due() || self.starved {
            0
        } else {
            self.ask_at.min(self.look_at)
        };
    }

    /// Whether there is a collection to make, or a look to take.
    #[inline]
    pub(crate) fn has_work(&self) -> bool {
        self.collection_due() || self.is_look_due()
    }

    #[inline]
    pub(crate) fn collection_due(&self) -> bool {
        self.mem_used >= self.soft_limit
    }

    pub(crate) fn soft_limit(&self) -> u64 {
        self.soft_limit
    }

    pub(crate) fn set_soft_limit(&mut self, bytes: u64) {
        self.soft_limit = bytes;
        self.stop = 0;
    }

    /// Fuel for allocating `bytes`.
    #[inline]
    pub fn alloc_fuel(bytes: u64) -> u64 {
        1 + (bytes >> ALLOC_FUEL_SHIFT)
    }

    /// Fuel for copying or scanning `units` items.
    #[inline]
    pub fn copy_fuel(units: u64) -> u64 {
        units >> COPY_FUEL_SHIFT
    }

    /// Fuel for reading `units` characters of a text as a number, a date or JSON: more work for each
    /// than a copy.
    #[inline]
    pub fn read_fuel(units: u64) -> u64 {
        units >> 2
    }

    /// Give back what `reserve_external` counted.
    pub fn release_external(&mut self, bytes: u64) {
        self.ext_used -= bytes;
        self.set_tight();
        self.lower_mark();
    }

    /// Whether `TIGHT` bytes more might not fit. One comparison, for what is asked before every small thing.
    #[inline(always)]
    pub(crate) fn is_tight(&self) -> bool {
        self.mem_used > self.tight_from
    }

    /// `is_tight` from now on whatever is in use, for a stress run.
    pub(crate) fn always_tight(&mut self) {
        self.margin = u64::MAX;
        self.set_tight();
    }

    /// After every change of `ext_used`.
    fn set_tight(&mut self) {
        self.tight_from = self.mem_limit.saturating_sub(self.ext_used.saturating_add(self.margin));
    }

    /// Account `bytes` of new heap. Fails without changing anything when the
    /// limit would be crossed.
    #[inline(always)]
    pub fn reserve(&mut self, bytes: u64) -> Result<(), Trap> {
        if real::counted_refused() {
            return Err(Trap::OutOfMemory);
        }
        let next = self.mem_used.saturating_add(bytes);
        let total = next.saturating_add(self.ext_used);
        if total > self.mark {
            self.look_closer(total, bytes)?;
        }
        self.mem_used = next;
        if next >= self.soft_limit {
            self.stop = 0;
        }
        if total > self.mem_peak {
            self.mem_peak = total;
        }
        Ok(())
    }

    /// Spend `fuel` and account `bytes` at once for several steps that do so one after the other. False, and nothing
    /// done, if one of them would fail or ask the gate: the caller then goes the way that charges step by step and stops
    /// where that stops.
    #[inline]
    pub(crate) fn take(&mut self, fuel: u64, bytes: u64) -> bool {
        self.ask_at.saturating_sub(self.fuel_used) >= fuel && self.reserve(bytes).is_ok() && {
            self.fuel_used += fuel;
            true
        }
    }

    /// Whether `bytes` more would fit, without accounting for them. Used before building a
    /// large temporary in Rust memory, so a too-large request fails before it allocates.
    #[inline]
    pub fn check_fits(&self, bytes: u64) -> Result<(), Trap> {
        let total = self.total_used().saturating_add(bytes);
        if total > self.mem_limit || (bytes >= LARGE && !self.is_real(bytes)) {
            Err(Trap::OutOfMemory)
        } else {
            Ok(())
        }
    }

    /// Account for `bytes` kept outside the heap until `release_external`.
    pub fn reserve_external(&mut self, bytes: u64) -> Result<(), Trap> {
        if real::counted_refused() {
            return Err(Trap::OutOfMemory);
        }
        let total = self.total_used().saturating_add(bytes);
        if total > self.mark {
            self.look_closer(total, bytes)?;
        }
        self.ext_used += bytes;
        self.set_tight();
        if total > self.mem_peak {
            self.mem_peak = total;
        }
        Ok(())
    }

    /// Bytes held outside the heap.
    pub fn ext_used(&self) -> u64 {
        self.ext_used
    }

    /// Everything that counts against the limit.
    pub fn total_used(&self) -> u64 {
        self.mem_used.saturating_add(self.ext_used)
    }

    /// What the limit leaves.
    pub fn room(&self) -> u64 {
        self.mem_limit.saturating_sub(self.total_used())
    }

    /// Account `bytes` that were allocated before limits applied (the realm's
    /// own base objects). Never fails.
    pub(crate) fn force_reserve(&mut self, bytes: u64) {
        self.mem_used = self.mem_used.saturating_add(bytes);
        self.stop = 0;
        if self.mem_used > self.mem_peak {
            self.mem_peak = self.mem_used;
        }
    }

    #[inline]
    pub fn release(&mut self, bytes: u64) {
        self.mem_used = self.mem_used.saturating_sub(bytes);
        self.mem_low = self.mem_low.min(self.mem_used);
        self.lower_mark();
    }

    /// Count `taken` from here.
    pub(crate) fn start_taking(&mut self) {
        self.mem_low = self.mem_used;
    }

    /// The heap bytes that were taken since `start_taking`, or since the point after it where the fewest were in use:
    /// what was given back and taken again counts as taken.
    pub(crate) fn taken(&self) -> u64 {
        self.mem_used - self.mem_low
    }

    pub fn fuel_used(&self) -> u64 {
        self.fuel_used
    }
    pub fn fuel_limit(&self) -> u64 {
        self.fuel_limit
    }
    pub fn mem_used(&self) -> u64 {
        self.mem_used
    }
    pub fn mem_limit(&self) -> u64 {
        self.mem_limit
    }
    pub fn mem_peak(&self) -> u64 {
        self.mem_peak
    }
}
