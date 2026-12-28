//! The gate: the fuel at which a host is asked whether the program has to stop, and the count of loops and calls that
//! is compared with its limit there. Neither changes anything about a program that goes on.

use super::{Budget, Trap};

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
pub struct Question {
    pub id: u32,
    /// By all programs of the machine so far. What a compilation spends is known here only once in a while, so this can
    /// be a little less than the last time.
    pub fuel_used: u64,
    /// The bytes that the memory limit leaves.
    pub room: u64,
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

    /// Ask now, whenever it was asked last. A program that is over is not asked about again.
    pub fn poll(&mut self) -> Result<(), Trap> {
        if self.fuel_used > self.fuel_limit {
            return Err(self.over);
        }
        let question = |id| Question {
            id,
            fuel_used: self.fuel_used,
            room: self.room(),
        };
        let stop = self.gate.is_some_and(|g| (g.should_stop)(&question(g.id)));
        // A program that is past its turns has the same end whatever the host says.
        if self.turns > self.turn_limit {
            self.halt(Trap::OutOfFuel);
        } else if stop {
            self.halt(Trap::Interrupted);
        } else {
            self.move_gate();
            return Ok(());
        }
        Err(self.over)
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
}
