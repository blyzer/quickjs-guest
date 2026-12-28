//! The gate: the fuel at which a host is asked whether the program has to stop, and the count of loops and calls that
//! is compared with its limit there. Neither changes anything about a program that goes on.

use super::{Budget, Trap};
use std::cell::Cell;

/// Whom a budget asks now and then whether the program has to stop.
#[derive(Clone, Copy, Debug)]
pub struct Gate {
    /// True ends the program with `Trap::Interrupted`. It is called in the middle of the work, natives and the compiler
    /// included.
    pub should_stop: fn(&Question) -> bool,
    /// Given back with every question.
    pub id: u32,
    /// The fuel after which it is asked again. A charge larger than this is asked about once.
    pub every: u64,
}

impl Gate {
    /// The usual distance. An endless loop spends at least one fuel a turn, so a host is asked twice in 10,000 turns.
    pub const EVERY: u64 = 5_000;
}

/// What a gate is asked with.
#[derive(Clone, Copy, Debug)]
pub struct Question<'a> {
    pub id: u32,
    /// By all programs of the machine so far. What a compilation spends is known here only once in a while, so this can
    /// be a little less than the last time.
    pub fuel_used: u64,
    /// The bytes in use, and those that the memory limit leaves.
    pub used: u64,
    pub room: u64,
    /// The native stack in use, as `stack` counts it: a host that runs another machine meanwhile starts it there.
    pub native_stack: u32,
    /// For the host to set, if it has used memory of the machine meanwhile: what `budget::real` said may not hold any more.
    pub used_memory: &'a Cell<bool>,
}

/// What a program had when `Budget::lend` set it aside.
#[must_use]
pub(crate) struct Loan {
    fuel_used: u64,
    fuel_limit: u64,
    ask_at: u64,
    over: Trap,
    gate: Option<Gate>,
    turns: u64,
    turn_limit: u64,
    mem_peak: u64,
}

impl Budget {
    /// Ask `gate` from here on, the first time after `gate.every` more fuel. `Vm::set_gate` is the way in: while a
    /// machine is made its host has no number to ask about yet.
    pub(crate) fn set_gate(&mut self, gate: Option<Gate>) {
        self.gate = gate;
        self.move_gate();
    }

    /// Start a program, whatever became of the one before: it may spend `fuel` and take `turns` loops and calls.
    /// `u64::MAX` is no limit. `fuel_used` goes on from where it was.
    ///
    /// Turns are compared only at the gate, so a program is stopped up to `Gate::every` fuel after its last one.
    pub fn begin(&mut self, fuel: u64, turns: u64) {
        self.over = Trap::OutOfFuel;
        self.fuel_limit = self.fuel_used.saturating_add(fuel);
        self.turns = 0;
        self.turn_limit = turns;
        self.move_gate();
    }

    fn move_gate(&mut self) {
        let every = match self.gate {
            Some(g) => g.every,
            None if self.turn_limit < u64::MAX => Gate::EVERY,
            None => u64::MAX,
        };
        self.ask_at = self.fuel_used.saturating_add(every).min(self.fuel_limit);
        self.aim();
    }

    /// Count one turn of a loop or one call. It costs an addition: the gate compares, and as each costs fuel, that is
    /// soon enough.
    #[inline(always)]
    pub(crate) fn turn(&mut self) {
        self.turns = self.turns.wrapping_add(1);
    }

    pub(crate) fn add_turns(&mut self, n: u64) {
        self.turns = self.turns.wrapping_add(n);
    }

    /// The loops and calls since `begin`.
    pub fn turns(&self) -> u64 {
        self.turns
    }

    /// More fuel is used than `ask_at`: over the limit, or time to ask.
    #[cold]
    #[inline(never)]
    pub(crate) fn ask(&mut self) -> Result<(), Trap> {
        if self.fuel_used > self.ask_at {
            self.poll()
        } else {
            Ok(())
        }
    }

    /// Ask the gate, if there is one, and give its answer. Nothing follows from it here.
    pub(crate) fn question(&self) -> bool {
        self.put_question(&Cell::new(false))
    }

    fn put_question(&self, used_memory: &Cell<bool>) -> bool {
        self.gate.is_some_and(|g| {
            (g.should_stop)(&Question {
                used_memory,
                id: g.id,
                fuel_used: self.fuel_used,
                used: self.total_used(),
                room: self.room(),
                native_stack: self.native_stack,
            })
        })
    }

    /// Ask now, whenever it was asked last. A program that is over is not asked about again.
    pub fn poll(&mut self) -> Result<(), Trap> {
        if self.fuel_used > self.fuel_limit {
            return Err(self.over);
        }
        let used_memory = Cell::new(false);
        let stop = self.put_question(&used_memory);
        // A program that is past its turns has the same end whatever the host says.
        if self.turns > self.turn_limit {
            self.halt(Trap::OutOfFuel);
        } else if stop {
            self.halt(Trap::Interrupted);
        } else if used_memory.get() && !self.is_still_there() {
            self.run_out();
        } else {
            self.move_gate();
            return Ok(());
        }
        Err(self.over)
    }

    /// Another number of loops and calls for the program that runs or waits. Those it took count.
    pub(crate) fn set_turn_limit(&mut self, turns: u64) {
        self.turn_limit = turns;
        // The next question comes no later for this.
        let asked = self.ask_at;
        self.move_gate();
        self.ask_at = self.ask_at.min(asked);
        self.aim();
    }

    /// The host ends the program, but not by the answer to a question.
    pub(crate) fn interrupt(&mut self) -> Trap {
        if self.check_stop().is_ok() {
            self.halt(Trap::Interrupted);
        }
        self.over
    }

    /// The program ends here. Every later charge fails with `why`, so native code that lets go of an error cannot lose
    /// the stop.
    pub(super) fn halt(&mut self, why: Trap) {
        self.over = why;
        self.fuel_limit = 0;
        self.fuel_used = self.fuel_used.max(1);
        self.move_gate();
    }

    /// Fail if the program was stopped here. The stop may have come before its last instruction, with nothing charged since.
    pub fn check_stop(&self) -> Result<(), Trap> {
        if self.fuel_limit == 0 && self.fuel_used > 0 {
            Err(self.over)
        } else {
            Ok(())
        }
    }

    /// Set the program aside for work that is not its own, such as what comes between two programs: until `give_back`
    /// nothing is limited but memory, no turn counts and nobody is asked.
    pub(crate) fn lend(&mut self) -> Loan {
        let own = Loan {
            fuel_used: self.fuel_used,
            fuel_limit: self.fuel_limit,
            ask_at: self.ask_at,
            over: self.over,
            gate: self.gate.take(),
            turns: self.turns,
            turn_limit: self.turn_limit,
            mem_peak: self.mem_peak,
        };
        self.begin(u64::MAX, u64::MAX);
        own
    }

    /// Go on as before `lend`. The fuel that was spent since is added to the limits, not taken back: `fuel_used` only
    /// rises, and what was noted of it stays right. Memory that was taken since and given back is not in the peak.
    pub(crate) fn give_back(&mut self, own: Loan) {
        let spent = self.fuel_used - own.fuel_used;
        // 0 says that the program was stopped, and stays.
        self.fuel_limit = match own.fuel_limit {
            0 => 0,
            n => n.saturating_add(spent),
        };
        self.ask_at = own.ask_at.saturating_add(spent).min(self.fuel_limit);
        (self.over, self.gate) = (own.over, own.gate);
        (self.turns, self.turn_limit) = (own.turns, own.turn_limit);
        self.mem_peak = own.mem_peak.max(self.total_used());
        self.aim();
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Room, LARGE};
    use super::*;

    thread_local! {
        static ASKED: Cell<u32> = const { Cell::new(0) };
        static STOP: Cell<bool> = const { Cell::new(false) };
    }

    fn should_stop(_: &Question) -> bool {
        ASKED.set(ASKED.get() + 1);
        STOP.get()
    }

    fn gated() -> Budget {
        ASKED.set(0);
        STOP.set(false);
        let mut b = Budget::unlimited();
        b.set_gate(Some(Gate {
            should_stop,
            id: 1,
            every: 100,
        }));
        b
    }

    #[test]
    fn a_loan_is_nobodys_expense() {
        let mut b = gated();
        b.begin(1000, 10);
        b.charge(50).unwrap();
        b.add_turns(3);
        b.reserve(100).unwrap();
        let own = b.lend();
        b.reserve(500).unwrap();
        b.release(400);
        STOP.set(true);
        b.charge(5000).unwrap();
        b.add_turns(5000);
        b.poll().unwrap();
        b.give_back(own);
        STOP.set(false);
        assert_eq!((ASKED.get(), b.turns(), b.fuel_used()), (0, 3, 5050));
        assert_eq!((b.mem_used(), b.mem_peak()), (200, 200));
        // The next question comes as far away as it was, and so does the end.
        b.charge(50).unwrap();
        assert_eq!(ASKED.get(), 0);
        b.charge(1).unwrap();
        assert_eq!(ASKED.get(), 1);
        for _ in 0..899 {
            b.charge(1).unwrap();
        }
        assert_eq!(b.charge(1), Err(Trap::OutOfFuel));
    }

    #[test]
    fn a_stop_outlasts_a_loan_and_ends_at_the_next_program() {
        for turns in [u64::MAX, 0] {
            let mut b = gated();
            b.begin(u64::MAX, turns);
            b.turn();
            STOP.set(true);
            let why = b.charge(101).unwrap_err();
            assert_eq!(why, if turns == 0 { Trap::OutOfFuel } else { Trap::Interrupted });
            let own = b.lend();
            b.charge(777).unwrap();
            b.check_stop().unwrap();
            b.give_back(own);
            assert_eq!((b.check_stop(), b.charge(1), b.poll()), (Err(why), Err(why), Err(why)));
            assert!(b.step() && b.step_due() == Err(why));
            assert!(!b.spend(1) && !b.take(1, 0) && !b.step_ahead(1));
            assert_eq!(ASKED.get(), 1);
            STOP.set(false);
            b.begin(u64::MAX, turns);
            assert_eq!((b.check_stop(), b.charge(100), b.turns()), (Ok(()), Ok(()), 0));
            b.charge(1).unwrap();
            assert_eq!(ASKED.get(), 2);
        }
    }

    /// A host that is asked may use the memory that native code was just told about.
    #[test]
    fn what_was_there_before_a_question_is_asked_about_after_it() {
        thread_local! {
            static LEFT: Cell<usize> = const { Cell::new(0) };
        }
        fn room_for(bytes: usize) -> Room {
            if bytes < LEFT.get() {
                Room::Plenty
            } else {
                Room::None
            }
        }
        fn take(q: &Question) -> bool {
            LEFT.set(LEFT.get() / 2);
            q.used_memory.set(true);
            STOP.get()
        }
        let gate = Gate {
            should_stop: take,
            id: 1,
            every: 100,
        };
        let budget = |left| {
            LEFT.set(left);
            STOP.set(false);
            let mut b = Budget::with_memory(u64::MAX, 1 << 30, room_for);
            b.set_gate(Some(gate));
            b
        };
        let large = 3 * LARGE;
        let mut b = budget(4 * large as usize);
        b.check_fits(large).unwrap();
        b.charge(101).unwrap();
        b.check_fits(LARGE).unwrap();
        assert_eq!(b.charge(101), Err(Trap::OutOfMemory));
        // It is the end of this program, as with other limits, and a look is the end of what native code was told.
        assert_eq!(
            (b.check_stop(), b.charge(1)),
            (Err(Trap::OutOfMemory), Err(Trap::OutOfMemory))
        );
        b.begin(u64::MAX, u64::MAX);
        b.look();
        b.charge(101).unwrap();
        // The host that says stop is heard first.
        b.check_fits(LARGE).unwrap();
        STOP.set(true);
        assert_eq!(b.charge(101), Err(Trap::Interrupted));
        // A compilation has the same questions, and its lists are made as soon as there is room for them.
        let b = budget(2);
        let m = b.open_meter();
        m.step(101).unwrap();
        assert_eq!(m.step(101), Err(Trap::OutOfMemory));
    }
}
