//! The backtracking matcher.
//!
//! It runs a [`Program`] with an explicit stack, so a pattern cannot overflow the native stack
//! however deep it backtracks: the stack is charged to the memory budget instead. Every 128
//! instructions it charges 128 fuel, so a pattern that backtracks without end runs out of fuel
//! at the same point on every platform.

use super::charset;
use super::compile::Inst;
use super::Program;
use crate::budget::{Budget, Trap};
use crate::chars::{Chars, Units};

/// A capture slot that holds no position.
pub const UNSET: u32 = u32::MAX;
/// Entries of the backtrack stack that one memory charge covers, and the bytes it charges.
const STACK_CHUNK: usize = 1024;
const STACK_CHUNK_BYTES: u64 = 16 * STACK_CHUNK as u64;
const FUEL_CHUNK: u64 = 128;
/// A match takes turns as well (`Budget::turns`), or a pattern that goes back for ever would not end by them. QuickJS
/// counts one each time its matcher goes back; for nested loops that is after five steps of ours or more.
const STEPS_PER_TURN: u64 = 5;
/// Bytes of a capture slot or a counter.
const SLOT_BYTES: u64 = 4;
/// Slots, or entries of the backtrack stack, that are set or moved for one step.
const SLOTS_PER_STEP: u64 = 16;

trait Unit: Copy {
    fn u(self) -> u32;
}
impl Unit for u8 {
    #[inline]
    fn u(self) -> u32 {
        self as u32
    }
}
impl Unit for u16 {
    #[inline]
    fn u(self) -> u32 {
        self as u32
    }
}

#[derive(Clone, Copy)]
enum Bt {
    Branch {
        pc: u32,
        pos: u32,
    },
    Cap {
        slot: u32,
        old: u32,
    },
    Reg {
        reg: u32,
        old: u32,
    },
    Look {
        pc: u32,
        pos: u32,
        neg: bool,
    },
    /// The rest of a greedy run (`Inst::Run`): resume at `pc` one character shorter each time,
    /// from `pos` down to `lo`.
    Run {
        pc: u32,
        lo: u32,
        pos: u32,
    },
    /// The rest of a lazy run: resume at `pc` after one more character, `count` taken so far.
    /// `at` is where the run's own instruction is.
    Lazy {
        at: u32,
        pos: u32,
        count: u32,
    },
}

struct M<'a, U: Unit> {
    prog: &'a Program,
    s: &'a [U],
    unicode: bool,
    caps: Vec<u32>,
    regs: Vec<u32>,
    stack: Vec<Bt>,
    steps: u64,
    charged: u64,
    reserved: u64,
    eq: Vec<u32>,
}

/// Find the first match at or after `from` (only at `from` when `sticky`): the capture slots
/// (`start, end` pairs, group 0 first), or `None`.
pub fn find(
    prog: &Program,
    input: &Chars,
    from: usize,
    sticky: bool,
    budget: &mut Budget,
) -> Result<Option<Vec<u32>>, Trap> {
    match input.view() {
        Units::Latin1(b) => run(prog, b, from, sticky, budget),
        Units::Utf16(u) => run(prog, u, from, sticky, budget),
    }
}

fn run<U: Unit>(
    prog: &Program,
    s: &[U],
    from: usize,
    sticky: bool,
    budget: &mut Budget,
) -> Result<Option<Vec<u32>>, Trap> {
    let (ncaps, nregs) = (2 * (prog.ncap as usize + 1), prog.nregs as usize);
    // The slots of a large pattern count while it runs, as whole chunks of the stack do.
    let slots = SLOT_BYTES * (ncaps + nregs) as u64;
    let slots = if slots < STACK_CHUNK_BYTES { 0 } else { slots };
    budget.reserve(slots)?;
    let mut m = M {
        prog,
        s,
        unicode: prog.flags.unicode || prog.flags.unicode_sets,
        caps: vec![UNSET; ncaps],
        regs: vec![0; nregs],
        stack: Vec::new(),
        // `search` pays for the captures.
        steps: nregs as u64 / SLOTS_PER_STEP,
        charged: 0,
        reserved: 0,
        eq: Vec::new(),
    };
    let out = m.search(from, sticky, budget);
    let rest = m.steps - m.charged;
    m.charged += rest;
    let settled = budget.charge(rest);
    budget.release(m.reserved + slots);
    settled?;
    out
}

impl<U: Unit> M<'_, U> {
    fn search(&mut self, from: usize, sticky: bool, budget: &mut Budget) -> Result<Option<Vec<u32>>, Trap> {
        let len = self.s.len();
        let mut start = from;
        // In unicode mode a position in the middle of a surrogate pair is the pair: a match that
        // starts there starts at the pair (as in QuickJS and the other engines; the
        // specification's text would start the matcher there and report the middle).
        if self.unicode && start > 0 && start < len && self.pair_at(start - 1) {
            start -= 1;
        }
        while start <= len {
            self.caps.iter_mut().for_each(|c| *c = UNSET);
            self.stack.clear();
            // Resetting the captures costs a step per few slots, so a pattern with many groups
            // cannot make a long input cheap.
            self.steps += self.caps.len() as u64 / SLOTS_PER_STEP;
            if let Some(end) = self.attempt(start, budget)? {
                let mut caps = std::mem::take(&mut self.caps);
                caps[0] = start as u32;
                caps[1] = end as u32;
                return Ok(Some(caps));
            }
            if sticky {
                break;
            }
            // Step over a whole code point in Unicode mode.
            start += if self.unicode && self.pair_at(start) { 2 } else { 1 };
            self.steps += 1;
        }
        Ok(None)
    }

    #[inline]
    fn pair_at(&self, i: usize) -> bool {
        i + 1 < self.s.len()
            && (0xD800..0xDC00).contains(&self.s[i].u())
            && (0xDC00..0xE000).contains(&self.s[i + 1].u())
    }

    /// The character at `pos` going forward: it and the position after it.
    #[inline]
    fn read_fwd(&self, pos: usize) -> Option<(u32, usize)> {
        let c = self.s.get(pos)?.u();
        if self.unicode && (0xD800..0xDC00).contains(&c) && self.pair_at(pos) {
            let t = self.s[pos + 1].u();
            return Some((0x10000 + ((c - 0xD800) << 10) + (t - 0xDC00), pos + 2));
        }
        Some((c, pos + 1))
    }

    /// The character before `pos`: it and the position before it.
    #[inline]
    fn read_back(&self, pos: usize) -> Option<(u32, usize)> {
        if pos == 0 {
            return None;
        }
        let c = self.s[pos - 1].u();
        if self.unicode && (0xDC00..0xE000).contains(&c) && pos >= 2 && (0xD800..0xDC00).contains(&self.s[pos - 2].u())
        {
            let l = self.s[pos - 2].u();
            return Some((0x10000 + ((l - 0xD800) << 10) + (c - 0xDC00), pos - 2));
        }
        Some((c, pos - 1))
    }

    #[inline]
    fn read(&self, pos: usize, back: bool) -> Option<(u32, usize)> {
        if back {
            self.read_back(pos)
        } else {
            self.read_fwd(pos)
        }
    }

    #[inline]
    fn canon(&self, c: u32) -> u32 {
        if self.unicode {
            charset::canon_unicode(c)
        } else {
            charset::canon_unit(c)
        }
    }

    fn word_at(&self, i: Option<usize>, ic: bool) -> bool {
        let Some(i) = i else { return false };
        let Some(u) = self.s.get(i) else { return false };
        let c = u.u();
        matches!(c, 0x30..=0x39 | 0x41..=0x5A | 0x5F | 0x61..=0x7A)
            || (self.unicode && ic && (c == 0x17F || c == 0x212A))
    }

    fn class_hit(&mut self, set: u32, c: u32, ic: bool) -> bool {
        let (s, neg) = &self.prog.sets[set as usize];
        let hit = if ic {
            charset::equivalents(c, self.unicode, &mut self.eq);
            self.eq.iter().any(|&x| s.contains(x))
        } else {
            s.contains(c)
        };
        hit != *neg
    }

    #[inline]
    fn push(&mut self, e: Bt, budget: &mut Budget) -> Result<(), Trap> {
        budget.one_more(&mut self.stack)?;
        self.stack.push(e);
        if self.stack.len().is_multiple_of(STACK_CHUNK)
            && self.stack.len() / STACK_CHUNK * (STACK_CHUNK_BYTES as usize) > self.reserved as usize
        {
            budget.reserve(STACK_CHUNK_BYTES)?;
            self.reserved += STACK_CHUNK_BYTES;
        }
        Ok(())
    }

    #[inline]
    fn set_cap(&mut self, slot: u32, val: u32, budget: &mut Budget) -> Result<(), Trap> {
        let old = self.caps[slot as usize];
        self.push(Bt::Cap { slot, old }, budget)?;
        self.caps[slot as usize] = val;
        Ok(())
    }

    #[inline]
    fn set_reg(&mut self, reg: u32, val: u32, budget: &mut Budget) -> Result<(), Trap> {
        let old = self.regs[reg as usize];
        self.push(Bt::Reg { reg, old }, budget)?;
        self.regs[reg as usize] = val;
        Ok(())
    }

    /// Undo back to the last choice point and resume there. `false` when there is none.
    fn fail(&mut self, pc: &mut usize, pos: &mut usize) -> bool {
        while let Some(e) = self.stack.pop() {
            match e {
                Bt::Branch { pc: p, pos: q } => {
                    *pc = p as usize;
                    *pos = q as usize;
                    return true;
                }
                Bt::Cap { slot, old } => self.caps[slot as usize] = old,
                Bt::Reg { reg, old } => self.regs[reg as usize] = old,
                Bt::Look { pc: p, pos: q, neg } => {
                    if neg {
                        *pc = p as usize;
                        *pos = q as usize;
                        return true;
                    }
                }
                Bt::Run { pc: p, lo, pos: q } => {
                    // Give back one character. Reading back from the end of the run finds the same
                    // characters the run took going forward, except at its start, where a surrogate
                    // pair can straddle `lo`: the run is never shortened past it.
                    let np = self.read_back(q as usize).map_or(lo, |(_, b)| (b as u32).max(lo));
                    self.steps += 1;
                    if np > lo {
                        self.stack.push(Bt::Run { pc: p, lo, pos: np });
                    }
                    *pc = p as usize;
                    *pos = np as usize;
                    return true;
                }
                Bt::Lazy { at, pos: q, count } => {
                    // Take one more character, if there is one that fits and the run may be longer.
                    self.steps += 1;
                    let Inst::Run { max, .. } = self.prog.insts[at as usize] else {
                        unreachable!("a lazy entry points at its run")
                    };
                    if count < max {
                        if let Some(next) = self.atom(at as usize + 1, q as usize) {
                            self.stack.push(Bt::Lazy {
                                at,
                                pos: next as u32,
                                count: count + 1,
                            });
                            *pc = at as usize + 2;
                            *pos = next;
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    /// Match the single-character instruction at `pc` (forward) at `pos`: the position after it.
    #[inline]
    fn atom(&mut self, pc: usize, pos: usize) -> Option<usize> {
        let prog = self.prog;
        match prog.insts[pc] {
            Inst::Char { c, .. } => match self.read_fwd(pos) {
                Some((ch, next)) if ch == c => Some(next),
                _ => None,
            },
            Inst::CharI { c, .. } => match self.read_fwd(pos) {
                Some((ch, next)) if ch == c || self.canon(ch) == c => Some(next),
                _ => None,
            },
            Inst::Any { dotall, .. } => match self.read_fwd(pos) {
                Some((ch, next)) if dotall || !charset::is_line_terminator(ch) => Some(next),
                _ => None,
            },
            Inst::Class { set, ic, .. } => match self.read_fwd(pos) {
                Some((ch, next)) if self.class_hit(set, ch, ic) => Some(next),
                _ => None,
            },
            _ => unreachable!("a run holds a single-character instruction"),
        }
    }

    /// One attempt to match at `start`: the end position of the match.
    fn attempt(&mut self, start: usize, budget: &mut Budget) -> Result<Option<usize>, Trap> {
        let prog = self.prog;
        let (mut pc, mut pos) = (0usize, start);
        loop {
            self.steps += 1;
            let due = self.steps - self.charged;
            if due >= FUEL_CHUNK {
                // All of it: one instruction can take many steps, and the limit has to see them.
                let due = due - due % FUEL_CHUNK;
                budget.charge(due)?;
                budget.add_turns(due / STEPS_PER_TURN);
                self.charged += due;
            }
            let ok = match prog.insts[pc] {
                Inst::Char { c, back } => match self.read(pos, back) {
                    Some((ch, next)) if ch == c => {
                        pos = next;
                        pc += 1;
                        true
                    }
                    _ => false,
                },
                Inst::CharI { c, back } => match self.read(pos, back) {
                    Some((ch, next)) if ch == c || self.canon(ch) == c => {
                        pos = next;
                        pc += 1;
                        true
                    }
                    _ => false,
                },
                Inst::Any { dotall, back } => match self.read(pos, back) {
                    Some((ch, next)) if dotall || !charset::is_line_terminator(ch) => {
                        pos = next;
                        pc += 1;
                        true
                    }
                    _ => false,
                },
                Inst::Class { set, back, ic } => match self.read(pos, back) {
                    Some((ch, next)) if self.class_hit(set, ch, ic) => {
                        pos = next;
                        pc += 1;
                        true
                    }
                    _ => false,
                },
                Inst::Split { first, second } => {
                    self.push(
                        Bt::Branch {
                            pc: second,
                            pos: pos as u32,
                        },
                        budget,
                    )?;
                    pc = first as usize;
                    true
                }
                Inst::Jmp(t) => {
                    pc = t as usize;
                    true
                }
                Inst::Save(slot) => {
                    self.set_cap(slot, pos as u32, budget)?;
                    pc += 1;
                    true
                }
                Inst::ResetCaps { from, to } => {
                    self.steps += u64::from(to - from) / 4;
                    for slot in from..to {
                        if self.caps[slot as usize] != UNSET {
                            self.set_cap(slot, UNSET, budget)?;
                        }
                    }
                    pc += 1;
                    true
                }
                Inst::SetReg { reg, val } => {
                    self.set_reg(reg, val, budget)?;
                    pc += 1;
                    true
                }
                Inst::MarkPos(r) => {
                    self.set_reg(r, pos as u32, budget)?;
                    pc += 1;
                    true
                }
                Inst::CheckProgress(r) => {
                    if self.regs[r as usize] == pos as u32 {
                        false
                    } else {
                        pc += 1;
                        true
                    }
                }
                Inst::Loop {
                    counter,
                    min,
                    max,
                    greedy,
                    exit,
                } => {
                    let n = self.regs[counter as usize];
                    if n < min {
                        pc += 1;
                    } else if n >= max {
                        pc = exit as usize;
                    } else if greedy {
                        self.push(
                            Bt::Branch {
                                pc: exit,
                                pos: pos as u32,
                            },
                            budget,
                        )?;
                        pc += 1;
                    } else {
                        self.push(
                            Bt::Branch {
                                pc: pc as u32 + 1,
                                pos: pos as u32,
                            },
                            budget,
                        )?;
                        pc = exit as usize;
                    }
                    true
                }
                Inst::Next {
                    counter,
                    mark,
                    head,
                    min,
                } => {
                    let n = self.regs[counter as usize];
                    if n >= min && self.regs[mark as usize] == pos as u32 {
                        false
                    } else {
                        self.set_reg(counter, n.saturating_add(1), budget)?;
                        pc = head as usize;
                        true
                    }
                }
                Inst::Bol { multi } => {
                    let ok = pos == 0 || (multi && charset::is_line_terminator(self.s[pos - 1].u()));
                    if ok {
                        pc += 1;
                    }
                    ok
                }
                Inst::Eol { multi } => {
                    let ok = pos == self.s.len() || (multi && charset::is_line_terminator(self.s[pos].u()));
                    if ok {
                        pc += 1;
                    }
                    ok
                }
                Inst::WordB { neg, ic } => {
                    let a = self.word_at(pos.checked_sub(1), ic);
                    let b = self.word_at(Some(pos), ic);
                    if (a != b) != neg {
                        pc += 1;
                        true
                    } else {
                        false
                    }
                }
                Inst::BackRef { group, back, ic } => {
                    let (s0, e0) = (self.caps[2 * group as usize], self.caps[2 * group as usize + 1]);
                    if s0 == UNSET || e0 == UNSET {
                        pc += 1;
                        true
                    } else {
                        // The comparison reads the whole capture: charge a step per four units.
                        self.steps += u64::from(e0.saturating_sub(s0)) / 4;
                        match self.backref(s0 as usize, e0 as usize, pos, back, ic) {
                            Some(next) => {
                                pos = next;
                                pc += 1;
                                true
                            }
                            None => false,
                        }
                    }
                }
                Inst::LookStart { neg, end, .. } => {
                    self.push(
                        Bt::Look {
                            pc: end,
                            pos: pos as u32,
                            neg,
                        },
                        budget,
                    )?;
                    pc += 1;
                    true
                }
                Inst::LookEnd => {
                    let k = self
                        .stack
                        .iter()
                        .rposition(|e| matches!(e, Bt::Look { .. }))
                        .expect("a lookaround is open");
                    let Bt::Look { pos: p0, neg, .. } = self.stack[k] else {
                        unreachable!()
                    };
                    if neg {
                        // The body matched, so the lookaround fails: undo it and backtrack.
                        while self.stack.len() > k {
                            match self.stack.pop().expect("an entry") {
                                Bt::Cap { slot, old } => self.caps[slot as usize] = old,
                                Bt::Reg { reg, old } => self.regs[reg as usize] = old,
                                _ => {}
                            }
                        }
                        false
                    } else {
                        // Commit to the first way the body matched: its choice points go, its
                        // undo records stay, so a later failure still restores the captures.
                        // Lookarounds nested in each other go through the same records again.
                        self.steps += (self.stack.len() - k) as u64 / SLOTS_PER_STEP;
                        let mut kept = k;
                        for i in k + 1..self.stack.len() {
                            let e = self.stack[i];
                            if matches!(e, Bt::Cap { .. } | Bt::Reg { .. }) {
                                self.stack[kept] = e;
                                kept += 1;
                            }
                        }
                        self.stack.truncate(kept);
                        pos = p0 as usize;
                        pc += 1;
                        true
                    }
                }
                Inst::Run { min, max, greedy } => {
                    let at = pc;
                    let (mut n, mut p, mut lo) = (0u32, pos, pos);
                    // The characters the run must take, and then, greedily, as many as it can.
                    let stop = if greedy { max } else { min };
                    while n < stop {
                        match self.atom(at + 1, p) {
                            Some(next) => {
                                p = next;
                                n += 1;
                                if n == min {
                                    lo = p;
                                }
                            }
                            None => break,
                        }
                    }
                    // A run of any length is charged for what it read, as the loop it replaces was.
                    self.steps += u64::from(n);
                    if n < min {
                        false
                    } else {
                        if greedy {
                            if p > lo {
                                self.push(
                                    Bt::Run {
                                        pc: at as u32 + 2,
                                        lo: lo as u32,
                                        pos: p as u32,
                                    },
                                    budget,
                                )?;
                            }
                        } else if n < max {
                            self.push(
                                Bt::Lazy {
                                    at: at as u32,
                                    pos: p as u32,
                                    count: n,
                                },
                                budget,
                            )?;
                        }
                        pos = p;
                        pc = at + 2;
                        true
                    }
                }
                Inst::Switch { table, fallback, ic } => {
                    let found = match self.read_fwd(pos) {
                        Some((ch, _)) => {
                            let key = if ic { self.canon(ch) } else { ch };
                            let t = &prog.switches[table as usize];
                            t.binary_search_by_key(&key, |&(k, _)| k).ok().map(|i| t[i].1)
                        }
                        None => None,
                    };
                    match found {
                        Some(target) => {
                            self.push(
                                Bt::Branch {
                                    pc: fallback,
                                    pos: pos as u32,
                                },
                                budget,
                            )?;
                            pc = target as usize;
                        }
                        None => pc = fallback as usize,
                    }
                    true
                }
                Inst::Match => return Ok(Some(pos)),
            };
            if !ok && !self.fail(&mut pc, &mut pos) {
                return Ok(None);
            }
        }
    }

    /// Match the text of a capture again at `pos`: the position after it, or `None`.
    fn backref(&self, s0: usize, e0: usize, pos: usize, back: bool, ic: bool) -> Option<usize> {
        let n = e0.checked_sub(s0)?;
        let at = if back { pos.checked_sub(n)? } else { pos };
        if at + n > self.s.len() {
            return None;
        }
        if !ic {
            for i in 0..n {
                if self.s[s0 + i].u() != self.s[at + i].u() {
                    return None;
                }
            }
        } else {
            let (mut i, mut j) = (s0, at);
            while i < e0 {
                let (a, ni) = self.read_fwd(i)?;
                let (b, nj) = self.read_fwd(j)?;
                if a != b && self.canon(a) != self.canon(b) {
                    return None;
                }
                i = ni;
                j = nj;
            }
            if j != at + n {
                return None;
            }
        }
        Some(if back { at } else { at + n })
    }
}
