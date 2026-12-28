//! The allowance of a compilation, and what it counts.

use super::real::STEP;
use super::{Budget, Gate, Question, Room, RoomFor, Trap, LARGE};
use crate::stack;
use std::cell::Cell;
use std::rc::Rc;

impl Budget {
    /// An allowance for one compilation: what is left of the fuel and the memory now. Nothing it
    /// counts reaches the budget before `settle` or `close_meter`.
    pub fn open_meter(&self) -> Meter {
        let m = Meter::with(self.room_for);
        m.0.counted.set(true);
        m.0.stack.set(self.native_stack);
        m.0.used.set(self.total_used());
        self.lend_fuel(&m.0);
        m.0.room.set(self.room());
        m
    }

    /// What `m` may spend before it has to ask, and at all.
    fn lend_fuel(&self, m: &MeterState) {
        m.used_before.set(self.fuel_used);
        m.fuel_left.set(self.ask_at.saturating_sub(self.fuel_used));
        m.limit_left.set(self.fuel_limit.saturating_sub(self.fuel_used));
        m.gate.set(self.gate);
        m.over.set(self.over);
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
        s.used.set(base);
        // The meter may have asked the gate in the meantime.
        if s.stopped.get() == Some(Trap::Interrupted) {
            self.halt(Trap::Interrupted);
        } else {
            let next = self.fuel_used.saturating_add(s.fuel_left.get());
            self.ask_at = self.ask_at.max(next.min(self.fuel_limit));
        }
        let spent = self.charge(s.fuel.replace(0));
        self.lend_fuel(s);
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
    /// Spent since the last settlement, how much of it there may be before the gate is asked, and at all.
    fuel: Cell<u64>,
    fuel_left: Cell<u64>,
    limit_left: Cell<u64>,
    /// As in the budget, with the fuel it had used at the last settlement.
    gate: Cell<Option<Gate>>,
    over: Cell<Trap>,
    used_before: Cell<u64>,
    /// Bytes held now, the part of them the budget knows, the most there may be, and the most there
    /// were since the last settlement.
    held: Cell<u64>,
    settled: Cell<u64>,
    room: Cell<u64>,
    peak: Cell<u64>,
    /// Bytes the budget has in use for everything else.
    used: Cell<u64>,
    stopped: Cell<Option<Trap>>,
    /// Opened from a budget: what it counts goes there. An unlimited meter counts for nobody.
    counted: Cell<bool>,
    /// Native stack in use (see `stack`), what was in use when the meter was opened included.
    stack: Cell<u32>,
    /// As in the budget; `mark` is about `held`.
    room_for: Option<RoomFor>,
    mark: Cell<u64>,
}

impl Meter {
    /// A meter that never stops: for callers with no machine, such as a parse-only check.
    pub fn unlimited() -> Meter {
        Meter::with(None)
    }

    fn with(room_for: Option<RoomFor>) -> Meter {
        Meter(Rc::new(MeterState {
            room_for,
            mark: Cell::new(if room_for.is_some() { 0 } else { u64::MAX }),
            fuel: Cell::new(0),
            fuel_left: Cell::new(u64::MAX),
            limit_left: Cell::new(u64::MAX),
            gate: Cell::new(None),
            over: Cell::new(Trap::OutOfFuel),
            used_before: Cell::new(0),
            held: Cell::new(0),
            settled: Cell::new(0),
            room: Cell::new(u64::MAX),
            peak: Cell::new(0),
            used: Cell::new(0),
            stopped: Cell::new(None),
            counted: Cell::new(false),
            stack: Cell::new(0),
        }))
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

    /// Fail if the host said stop. The compiler lets go of some errors of the meter until later, and what it spends of the
    /// budget meanwhile would ask again. (After a limit it does no harm, and the fuel of a failed compilation shows.)
    #[inline]
    pub(crate) fn check_host(&self) -> Result<(), Trap> {
        match self.stopped() {
            Some(Trap::Interrupted) => Err(Trap::Interrupted),
            _ => Ok(()),
        }
    }

    /// Spend `n` fuel.
    #[inline]
    pub fn step(&self, n: u64) -> Result<(), Trap> {
        self.check()?;
        let s = &*self.0;
        let used = s.fuel.get().saturating_add(n);
        s.fuel.set(used);
        if used > s.fuel_left.get() {
            self.ask();
        }
        self.check()
    }

    /// `Budget::ask` for what the meter has spent.
    #[cold]
    #[inline(never)]
    fn ask(&self) {
        let s = &*self.0;
        let used = s.fuel.get();
        if used > s.limit_left.get() {
            s.stopped.set(Some(s.over.get()));
            return;
        }
        let gate = s.gate.get();
        let used_memory = Cell::new(false);
        let stop = gate.is_some_and(|g| {
            (g.should_stop)(&Question {
                id: g.id,
                fuel_used: s.used_before.get().saturating_add(used),
                used: s.used.get().saturating_add(s.held.get()),
                room: s.room.get().saturating_sub(s.held.get()),
                native_stack: s.stack.get(),
                used_memory: &used_memory,
            })
        });
        // A front end asks for room where it makes something, so only what is kept aside matters here.
        let ran_out = used_memory.get() && s.room_for.is_some_and(|f| f(0) == Room::None);
        if stop {
            s.stopped.set(Some(Trap::Interrupted));
        } else if ran_out {
            s.stopped.set(Some(Trap::OutOfMemory));
        } else {
            // Without a gate it is the turns that are compared there, and a compilation takes none.
            let every = gate.map_or(Gate::EVERY, |g| g.every);
            s.fuel_left.set(used.saturating_add(every).min(s.limit_left.get()));
        }
    }

    /// Count `bytes` more, before they are allocated.
    #[inline]
    pub fn hold(&self, bytes: u64) -> Result<(), Trap> {
        self.check()?;
        let s = &*self.0;
        let held = s.held.get().saturating_add(bytes);
        if held > s.room.get()
            || super::real::counted_refused()
            || ((held > s.mark.get() || bytes >= LARGE) && !self.is_real(held, bytes))
        {
            s.stopped.set(Some(Trap::OutOfMemory));
            return Err(Trap::OutOfMemory);
        }
        s.held.set(held);
        if held > s.peak.get() {
            s.peak.set(held);
        }
        Ok(())
    }

    /// Something of `bytes` is made next that nobody counts: whether there is memory for it.
    pub fn check_real(&self, bytes: usize) -> Result<(), Trap> {
        self.check()?;
        if super::real::real_refused() || self.0.room_for.is_some_and(|f| f(bytes) == Room::None) {
            self.0.stopped.set(Some(Trap::OutOfMemory));
        }
        self.check()
    }

    #[cold]
    #[inline(never)]
    fn is_real(&self, held: u64, bytes: u64) -> bool {
        let Some(room_for) = self.0.room_for else { return true };
        self.0.mark.set(held.saturating_add(STEP));
        // Of the lists that a front end makes some double on their own. Each is a part of what is held.
        let block = bytes.max(held / 4);
        room_for(if block < LARGE { 0 } else { block as usize }) != Room::None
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
