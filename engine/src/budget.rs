//! Deterministic resource accounting.
//!
//! Fuel and memory are *computed*, never measured: the same program on any
//! platform spends the same fuel and the same bytes. Nothing here reads a clock,
//! `size_of`, or the allocator, so wasm32 and x86-64 agree.

/// Fuel charged for an allocation of `bytes`: one unit plus one per 64 bytes.
pub const ALLOC_FUEL_SHIFT: u32 = 6;
/// Fuel charged for copying or scanning `n` units of text or properties.
pub const COPY_FUEL_SHIFT: u32 = 4;

use crate::stack;
use std::cell::Cell;
use std::rc::Rc;

/// Why execution stopped before producing a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trap {
    OutOfFuel,
    OutOfMemory,
    /// Source nesting or call depth beyond the configured counter.
    TooDeep,
    StringTooLong,
}

impl Trap {
    pub fn name(self) -> &'static str {
        match self {
            Trap::OutOfFuel => "OutOfFuel",
            Trap::OutOfMemory => "OutOfMemory",
            Trap::TooDeep => "TooDeep",
            Trap::StringTooLong => "StringTooLong",
        }
    }
}

/// See `Budget::is_tight`.
pub(crate) const TIGHT: u64 = 4096;

/// Fuel and heap limits plus the counters that enforce them.
#[derive(Clone, Debug)]
pub struct Budget {
    fuel_limit: u64,
    fuel_used: u64,
    /// What `step` compares with: the fuel limit, or 0 when it has to look closer (`step_due`).
    stop: u64,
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
}

impl Budget {
    pub fn new(fuel_limit: u64, mem_limit: u64) -> Budget {
        Budget {
            fuel_limit,
            fuel_used: 0,
            stop: 0,
            mem_limit,
            mem_used: 0,
            mem_low: 0,
            ext_used: 0,
            mem_peak: 0,
            tight_from: mem_limit.saturating_sub(TIGHT),
            margin: TIGHT,
            soft_limit: u64::MAX,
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
        if self.fuel_used > self.fuel_limit {
            Err(Trap::OutOfFuel)
        } else {
            Ok(())
        }
    }

    /// Spend `n` fuel as `n` charges of one would: a run that ends here is one unit over the limit.
    #[inline]
    pub fn charge_each(&mut self, n: u64) -> Result<(), Trap> {
        let used = self.fuel_used.saturating_add(n);
        if used > self.fuel_limit {
            self.fuel_used = self.fuel_used.max(self.fuel_limit).saturating_add(1);
            return Err(Trap::OutOfFuel);
        }
        self.fuel_used = used;
        Ok(())
    }

    /// Spend one fuel: the dispatch loop's charge for every instruction. The counter cannot
    /// overflow in any run that could finish (2^64 instructions), so it adds without the
    /// saturation `charge` needs for the large charges.
    #[inline(always)]
    pub fn charge_one(&mut self) -> Result<(), Trap> {
        self.fuel_used = self.fuel_used.wrapping_add(1);
        if self.fuel_used > self.fuel_limit {
            Err(Trap::OutOfFuel)
        } else {
            Ok(())
        }
    }

    /// Spend `n` fuel if that much is left. The caller that is told no goes the slow way, which charges the same and fails.
    #[inline(always)]
    pub(crate) fn spend(&mut self, n: u64) -> bool {
        let used = self.fuel_used.wrapping_add(n);
        let fits = used <= self.fuel_limit;
        if fits {
            self.fuel_used = used;
        }
        fits
    }

    /// The dispatch loop's charge for every instruction, `charge_one` with the question whether a collection is due in the
    /// same comparison. On `true` the caller asks `step_due`: `stop` is 0 from the moment one of them can be so.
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

    /// After a `step` that said so: out of fuel, or whether to collect now.
    pub(crate) fn step_due(&mut self) -> Result<bool, Trap> {
        if self.fuel_used > self.fuel_limit {
            return Err(Trap::OutOfFuel);
        }
        let due = self.collection_due();
        if !due {
            self.stop = self.fuel_limit;
        }
        Ok(due)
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
    #[inline]
    pub fn reserve(&mut self, bytes: u64) -> Result<(), Trap> {
        let next = self.mem_used.saturating_add(bytes);
        let total = next.saturating_add(self.ext_used);
        if total > self.mem_limit {
            return Err(Trap::OutOfMemory);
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
    /// done, if one of them would fail: the caller then goes the way that charges step by step and stops where that stops.
    #[inline]
    pub(crate) fn take(&mut self, fuel: u64, bytes: u64) -> bool {
        self.fuel_limit.saturating_sub(self.fuel_used) >= fuel && self.reserve(bytes).is_ok() && {
            self.fuel_used += fuel;
            true
        }
    }

    /// Whether `bytes` more would fit, without accounting for them. Used before building a
    /// large temporary in Rust memory, so a too-large request fails before it allocates.
    #[inline]
    pub fn check_fits(&self, bytes: u64) -> Result<(), Trap> {
        let total = self.total_used().saturating_add(bytes);
        if total > self.mem_limit {
            Err(Trap::OutOfMemory)
        } else {
            Ok(())
        }
    }

    /// Account for `bytes` kept outside the heap until `release_external`.
    pub fn reserve_external(&mut self, bytes: u64) -> Result<(), Trap> {
        let total = self.total_used().saturating_add(bytes);
        if total > self.mem_limit {
            return Err(Trap::OutOfMemory);
        }
        self.ext_used += bytes;
        self.set_tight();
        if total > self.mem_peak {
            self.mem_peak = total;
        }
        Ok(())
    }

    /// An allowance for one compilation: what is left of the fuel and the memory now. Nothing it
    /// counts reaches the budget before `settle` or `close_meter`.
    pub fn open_meter(&self) -> Meter {
        let m = Meter::unlimited();
        m.0.counted.set(true);
        m.0.fuel_left.set(self.fuel_limit.saturating_sub(self.fuel_used));
        m.0.room.set(self.room());
        m
    }

    /// Bring the budget up to date with `m`: its fuel is spent here, and what it holds counts as
    /// memory outside the heap. Fails when `m` stopped or either limit is crossed.
    pub fn settle(&mut self, m: &Meter) -> Result<(), Trap> {
        let s = &*m.0;
        if !s.counted.get() {
            return Ok(());
        }
        let base = self.mem_used.saturating_add(self.ext_used - s.settled.get());
        self.mem_peak = self.mem_peak.max(base.saturating_add(s.peak.get()).min(self.mem_limit));
        self.ext_used = self.ext_used - s.settled.get() + s.held.get();
        self.set_tight();
        s.settled.set(s.held.get());
        s.peak.set(s.held.get());
        s.room.set(self.mem_limit.saturating_sub(base));
        let spent = self.charge(s.fuel.replace(0));
        s.fuel_left.set(self.fuel_limit.saturating_sub(self.fuel_used));
        spent?;
        match s.stopped.get() {
            Some(t) => Err(t),
            None if s.held.get() > s.room.get() => Err(Trap::OutOfMemory),
            None => Ok(()),
        }
    }

    /// The compilation is over: settle `m` and give back everything it holds. Always gives it
    /// back, whatever the result says.
    pub fn close_meter(&mut self, m: &Meter) -> Result<(), Trap> {
        let r = self.settle(m);
        self.ext_used -= m.0.settled.replace(0);
        self.set_tight();
        m.0.held.set(0);
        m.0.peak.set(0);
        r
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

/// The fuel and memory of one compilation, counted as it goes. The lexer, its look-ahead copies, the
/// parser and the compiler share one counter (a clone is the same meter), so text read twice is paid
/// for twice. Memory held here is temporary: `Budget::close_meter` gives it all back.
///
/// Once a limit is crossed the meter has stopped for good: every later call fails with the same trap,
/// so code that ignores one failure (a look-ahead that answers "no") cannot go on for long.
#[derive(Clone, Debug)]
pub struct Meter(Rc<MeterState>);

#[derive(Debug)]
struct MeterState {
    /// Spent since the last settlement, and what was left then.
    fuel: Cell<u64>,
    fuel_left: Cell<u64>,
    /// Bytes held now, the part of them the budget knows, the most there may be, and the most there
    /// were since the last settlement.
    held: Cell<u64>,
    settled: Cell<u64>,
    room: Cell<u64>,
    peak: Cell<u64>,
    stopped: Cell<Option<Trap>>,
    /// Opened from a budget: what it counts goes there. An unlimited meter counts for nobody.
    counted: Cell<bool>,
    /// Native stack in use (see `stack`), what was in use when the meter was opened included.
    stack: Cell<u32>,
}

impl Meter {
    /// A meter that never stops: for callers with no machine, such as a parse-only check.
    pub fn unlimited() -> Meter {
        Meter(Rc::new(MeterState {
            fuel: Cell::new(0),
            fuel_left: Cell::new(u64::MAX),
            held: Cell::new(0),
            settled: Cell::new(0),
            room: Cell::new(u64::MAX),
            peak: Cell::new(0),
            stopped: Cell::new(None),
            counted: Cell::new(false),
            stack: Cell::new(0),
        }))
    }

    /// The meter's work starts where `bytes` of the native stack are in use.
    pub fn at_stack(self, bytes: u32) -> Meter {
        self.0.stack.set(bytes);
        self
    }

    /// Go one level deeper in a recursion that takes `bytes` of the native stack a level, if there is
    /// room. Unlike the other limits this one does not stop the meter.
    #[inline]
    pub fn enter(&self, bytes: u32) -> Result<(), Trap> {
        self.check_stack(bytes)?;
        self.0.stack.set(self.0.stack.get() + bytes);
        Ok(())
    }

    /// Come back from `enter`.
    #[inline]
    pub fn leave(&self, bytes: u32) {
        self.0.stack.set(self.0.stack.get() - bytes);
    }

    /// Whether `bytes` more of the native stack are free.
    #[inline]
    pub fn check_stack(&self, bytes: u32) -> Result<(), Trap> {
        if self.0.stack.get().saturating_add(bytes) > stack::LIMIT {
            Err(Trap::TooDeep)
        } else {
            Ok(())
        }
    }

    /// The limit that stopped this meter, if one did.
    pub fn stopped(&self) -> Option<Trap> {
        self.0.stopped.get()
    }

    /// Fail if the meter has stopped.
    pub fn check(&self) -> Result<(), Trap> {
        self.stopped().map_or(Ok(()), Err)
    }

    /// Spend `n` fuel.
    #[inline]
    pub fn step(&self, n: u64) -> Result<(), Trap> {
        self.check()?;
        let s = &*self.0;
        let used = s.fuel.get().saturating_add(n);
        s.fuel.set(used);
        if used > s.fuel_left.get() && s.stopped.get().is_none() {
            s.stopped.set(Some(Trap::OutOfFuel));
        }
        self.check()
    }

    /// Count `bytes` more, before they are allocated.
    #[inline]
    pub fn hold(&self, bytes: u64) -> Result<(), Trap> {
        self.check()?;
        let s = &*self.0;
        let held = s.held.get().saturating_add(bytes);
        if held > s.room.get() {
            s.stopped.set(Some(Trap::OutOfMemory));
            return Err(Trap::OutOfMemory);
        }
        s.held.set(held);
        if held > s.peak.get() {
            s.peak.set(held);
        }
        Ok(())
    }

    /// Give `bytes` back.
    #[inline]
    pub fn free(&self, bytes: u64) {
        self.0.held.set(self.0.held.get().saturating_sub(bytes));
    }

    /// Bytes held now.
    pub fn held(&self) -> u64 {
        self.0.held.get()
    }

    /// Append `item` to `v`, whose items cost `unit` bytes each (a fixed number, never `size_of`).
    /// The meter decides how `v` grows, so its capacity, and what is counted for it, is the same on
    /// every target: it doubles, and while it does the old and the new storage both count.
    #[inline]
    pub fn push<T>(&self, v: &mut Vec<T>, item: T, unit: u64) -> Result<(), Trap> {
        if v.len() == v.capacity() {
            let old = v.capacity() as u64;
            let new = (old * 2).max(MIN_CAPACITY);
            self.hold(new * unit)?;
            v.reserve_exact((new - old) as usize);
            self.free(old * unit);
        }
        v.push(item);
        Ok(())
    }
}

/// The capacity of a list the meter grows, at its first item.
const MIN_CAPACITY: u64 = 2;
