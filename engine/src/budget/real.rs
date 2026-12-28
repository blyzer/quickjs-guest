//! The machine's own memory. The limit of a budget is about counted bytes, which are the same everywhere. A host whose
//! memory can run out before that says so here: it is asked before anything large is made, now and then as the heap
//! grows, and now and then as a program runs (`Vm::attend`). Where there is no memory the program ends with
//! `OutOfMemory`. Without such a host nothing here does anything.

use super::{Budget, Trap};

/// What the machine has for a block of some size: the answer to a [`RoomFor`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    /// Enough, and more after it.
    Plenty,
    /// It is there, but little is left: a good time to collect.
    Low,
    /// It would fail.
    None,
}

/// The question: is there a block of so many bytes now? The host must not take one. 0 asks only whether little is left.
pub type RoomFor = fn(usize) -> Room;

/// A request of so many bytes is asked about before it is made. Smaller ones live off what the host keeps aside, and
/// `STEP` says how many of them there may be at most.
pub const LARGE: u64 = 32 * 1024;
/// How much the heap may grow between two questions.
pub(super) const STEP: u64 = LARGE;
/// How much fuel, and so how many instructions, may go by between two looks.
pub(crate) const LOOK_EVERY: u64 = 2_000;

/// Whether a test wants no storage to be there (`budget::refuse`).
#[inline(always)]
pub(crate) fn real_refused() -> bool {
    #[cfg(debug_assertions)]
    return super::refuse::real();
    #[cfg(not(debug_assertions))]
    false
}

/// The same for the memory limit.
#[inline(always)]
pub(super) fn counted_refused() -> bool {
    #[cfg(debug_assertions)]
    return super::refuse::counted();
    #[cfg(not(debug_assertions))]
    false
}

/// Make a list longer: by `want` items if there is memory for that, or by fewer, but not by less than `least`.
#[cold]
#[inline(never)]
pub(crate) fn grow_list<T>(list: &mut Vec<T>, least: usize, mut want: usize) -> Result<(), Trap> {
    if real_refused() {
        return Err(Trap::OutOfMemory);
    }
    while list.try_reserve_exact(want).is_err() {
        if want <= least {
            return Err(Trap::OutOfMemory);
        }
        want = (want / 2).max(least);
    }
    Ok(())
}

impl Budget {
    /// A budget that also asks `room_for` whether the memory is really there. Only where it is not can a result depend
    /// on more than the program and the limits.
    pub fn with_memory(fuel_limit: u64, mem_limit: u64, room_for: RoomFor) -> Budget {
        let mut b = Budget::new(fuel_limit, mem_limit);
        b.room_for = Some(room_for);
        (b.mark, b.look_at) = (0, 0);
        b
    }

    /// Whether the machine has a block of `bytes`.
    #[inline]
    pub(crate) fn is_real(&self, bytes: u64) -> bool {
        !real_refused() && (bytes < LARGE || self.is_large_real(bytes))
    }

    #[cold]
    #[inline(never)]
    fn is_large_real(&self, bytes: u64) -> bool {
        self.room_for.is_none_or(|f| self.ask_for(f, bytes) != Room::None)
    }

    fn ask_for(&self, room_for: RoomFor, bytes: u64) -> Room {
        self.asked.set(self.asked.get().max(bytes));
        room_for(bytes as usize)
    }

    /// Whether what was there when it was asked about is there now, after the host has used memory itself.
    pub(super) fn is_still_there(&self) -> bool {
        self.room_for.is_none_or(|f| f(self.asked.get() as usize) != Room::None)
    }

    /// The host was called, and may have used up the memory. Nothing large is about to be made where that is done.
    pub(crate) fn check_left(&mut self) -> Result<(), Trap> {
        match self.room_for.map(|f| f(0)) {
            Some(Room::None) => Err(self.run_out()),
            _ => Ok(()),
        }
    }

    /// The host has used up the memory: the program ends here.
    pub(super) fn run_out(&mut self) -> Trap {
        self.halt(Trap::OutOfMemory);
        self.starve();
        Trap::OutOfMemory
    }

    /// Room for one more item in a list that can get long, before the item is paid for: twice the room if there is memory
    /// for that, as `Vec::push` does, or less. `OutOfMemory` where `Vec::push` would end the process.
    #[inline(always)]
    pub(crate) fn one_more<T>(&self, list: &mut Vec<T>) -> Result<(), Trap> {
        if list.len() == list.capacity() {
            grow_list(list, 1, list.len().max(4))
        } else {
            Ok(())
        }
    }

    /// The same for `n` more.
    #[inline]
    pub(crate) fn more<T>(&self, list: &mut Vec<T>, n: usize) -> Result<(), Trap> {
        if list.capacity() - list.len() < n {
            grow_list(list, n, n.max(list.len()))
        } else {
            Ok(())
        }
    }

    /// `bytes` more make `total`, which is over `mark`: whether they fit in the limit, and really.
    #[cold]
    #[inline(never)]
    pub(super) fn look_closer(&mut self, total: u64, bytes: u64) -> Result<(), Trap> {
        if total > self.mem_limit || self.starved {
            return Err(Trap::OutOfMemory);
        }
        if let Some(room_for) = self.room_for {
            let large = if bytes < LARGE { 0 } else { bytes };
            match self.ask_for(room_for, large) {
                Room::Plenty => {}
                Room::Low => self.look_soon(),
                Room::None => return Err(Trap::OutOfMemory),
            }
            self.mark = total.saturating_add(STEP - 1).min(self.mem_limit);
        }
        Ok(())
    }

    /// After fewer bytes are in use: `mark` is never `STEP` above them, so that whatever is `LARGE` is asked about.
    #[inline]
    pub(super) fn lower_mark(&mut self) {
        if self.room_for.is_some() {
            self.mark = self.mark.min(self.total_used().saturating_add(STEP - 1));
        }
    }

    /// The next instruction takes a look, and decides whether to collect.
    fn look_soon(&mut self) {
        (self.look_at, self.stop) = (0, 0);
    }

    /// Whether it is time for a look (`Vm::look_around`). Never without a host to ask.
    #[inline]
    pub(crate) fn is_look_due(&self) -> bool {
        self.fuel_used > self.look_at
    }

    /// The end of a look: whether to collect for want of real memory. The next look is `LOOK_EVERY` from here.
    pub(crate) fn look(&mut self) -> bool {
        self.look_at = self.fuel_used.saturating_add(LOOK_EVERY);
        self.asked.set(0);
        match self.room_for.map(|f| f(0)) {
            None | Some(Room::Plenty) => false,
            Some(Room::Low) => self.is_worth_it(),
            Some(Room::None) => {
                let worth_it = self.is_worth_it();
                if !worth_it {
                    self.starve();
                }
                worth_it
            }
        }
    }

    /// Whether a collection for want of real memory could gain something. What was let go of since the last one does not
    /// show in the bytes, so time counts as well.
    fn is_worth_it(&self) -> bool {
        self.mem_used.saturating_sub(self.collected) > LARGE.max(self.collected / 8)
            || self.fuel_used - self.collected_at > 16 * LOOK_EVERY
    }

    /// A list cannot grow, and what is free in it is almost used up: collect at the end of this look if that is worth it.
    pub(crate) fn cramped(&mut self) {
        if self.is_worth_it() {
            self.set_soft_limit(0);
        }
    }

    /// There is no memory for something that cannot be done without. The next instruction ends the program.
    pub(crate) fn starve(&mut self) {
        self.starved = true;
        (self.mark, self.stop) = (0, 0);
    }

    pub(crate) fn is_starved(&self) -> bool {
        self.starved
    }

    /// The program was told that it starved. The next one collects before anything else, and then all may be well.
    pub(super) fn end_starved(&mut self) -> Trap {
        self.starved = false;
        self.set_soft_limit(0);
        Trap::OutOfMemory
    }

    /// After a collection.
    pub(crate) fn has_collected(&mut self) {
        self.starved = false;
        self.collected = self.mem_used;
        self.collected_at = self.fuel_used;
        if self.room_for.is_some() {
            self.mark = self.total_used().min(self.mem_limit);
        }
    }

    /// Another memory limit from now on. What is in use may be above it: then nothing more fits. `Heap::set_mem_limit`
    /// is the way in.
    pub(crate) fn set_mem_limit(&mut self, bytes: u64) {
        self.mem_limit = bytes;
        // Anything may have been let go of, so when little is left the next collection is worth it.
        self.collected = 0;
        self.mark = if self.room_for.is_some() { 0 } else { bytes };
        self.set_tight();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        static LARGEST: Cell<usize> = const { Cell::new(0) };
    }

    fn room_for(bytes: usize) -> Room {
        LARGEST.set(LARGEST.get().max(bytes));
        if bytes > 100 * LARGE as usize {
            Room::None
        } else {
            Room::Plenty
        }
    }

    #[test]
    fn whatever_is_large_is_asked_about() {
        let mut b = Budget::with_memory(u64::MAX, u64::MAX, room_for);
        // Much is in use, then little, and much may be asked for at once: in the heap and outside.
        for large in [LARGE, 10 * LARGE] {
            for before in [0, 1, LARGE - 1, LARGE, 50 * LARGE] {
                for (outside, outside_before) in [(false, false), (false, true), (true, false), (true, true)] {
                    if outside_before {
                        b.reserve_external(before).unwrap();
                        b.release_external(before);
                    } else {
                        b.reserve(before).unwrap();
                        b.release(before);
                    }
                    LARGEST.set(0);
                    if outside {
                        b.reserve_external(large).unwrap();
                        b.release_external(large);
                    } else {
                        b.reserve(large).unwrap();
                        b.release(large);
                    }
                    assert_eq!(LARGEST.get() as u64, large, "after {before}");
                }
            }
        }
        assert_eq!(b.reserve(101 * LARGE), Err(Trap::OutOfMemory));
        assert_eq!(b.total_used(), 0);
    }
}
