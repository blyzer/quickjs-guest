//! A regular-expression engine for the machine.
//!
//! The pattern is parsed to a tree (`parse`: ES2023 with the Annex B syntax a pattern without
//! the `u` flag gets), compiled to a small instruction set (`compile`), and run by a
//! backtracking matcher (`exec`) that keeps its choice points on an explicit stack and charges
//! the fuel and memory budgets, so no pattern can run the native stack out or spin forever.
//!
//! Strings are matched as UTF-16 code units, or as code points when the pattern has the `u` or
//! `v` flag. Something the engine has no implementation of is `Unsupported`, never guessed.

pub mod charset;
mod compile;
mod exec;
mod parse;

pub use exec::{find, UNSET};

use crate::budget::{Budget, Meter, Trap};
use compile::Inst;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub has_indices: bool,
    pub global: bool,
    pub ignore_case: bool,
    pub multiline: bool,
    pub dot_all: bool,
    pub unicode: bool,
    pub unicode_sets: bool,
    pub sticky: bool,
}

impl Flags {
    /// The flags written in `text`: `None` when one is unknown or repeated.
    pub fn parse(text: &[u16]) -> Option<Flags> {
        let mut f = Flags::default();
        for &u in text {
            let slot = match u8::try_from(u).ok()? {
                b'd' => &mut f.has_indices,
                b'g' => &mut f.global,
                b'i' => &mut f.ignore_case,
                b'm' => &mut f.multiline,
                b's' => &mut f.dot_all,
                b'u' => &mut f.unicode,
                b'v' => &mut f.unicode_sets,
                b'y' => &mut f.sticky,
                _ => return None,
            };
            if *slot {
                return None;
            }
            *slot = true;
        }
        if f.unicode && f.unicode_sets {
            return None;
        }
        Some(f)
    }

    /// The flags in the order `RegExp.prototype.flags` gives them.
    pub fn text(&self) -> String {
        let mut s = String::new();
        for (on, c) in [
            (self.has_indices, 'd'),
            (self.global, 'g'),
            (self.ignore_case, 'i'),
            (self.multiline, 'm'),
            (self.dot_all, 's'),
            (self.unicode, 'u'),
            (self.unicode_sets, 'v'),
            (self.sticky, 'y'),
        ] {
            if on {
                s.push(c);
            }
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The pattern is not valid: a `SyntaxError`.
    Syntax(String),
    /// The pattern uses something this engine has no implementation of.
    Unsupported(&'static str),
    /// The meter ran out of fuel or memory.
    Stopped(Trap),
}

impl From<Trap> for Error {
    fn from(t: Trap) -> Error {
        Error::Stopped(t)
    }
}

/// What the pattern's tree costs while it exists, in fixed bytes: a node (in its list or its box) and a
/// range of a character set.
const NODE_BYTES: u64 = 64;
const RANGE_BYTES: u64 = 8;
/// An instruction of the compiled program.
const INST_BYTES: u64 = 20;

/// A compiled pattern.
#[derive(Debug)]
pub struct Program {
    pub(crate) insts: Vec<Inst>,
    pub(crate) sets: Vec<(charset::Set, bool)>,
    /// The tables of `Inst::Switch`, each sorted by character.
    pub(crate) switches: Vec<Vec<(u32, u32)>>,
    pub(crate) nregs: u32,
    /// The number of capture groups, not counting the whole match.
    pub ncap: u32,
    /// The names of the named groups and their numbers, in the order the groups were opened.
    pub names: Vec<(String, u32)>,
    pub flags: Flags,
}

impl Program {
    /// Bytes this program is accounted as: fixed constants, never `size_of`.
    pub fn mem_bytes(&self) -> u64 {
        let list = |n: usize, bytes: u64| if n == 0 { 0 } else { 16 + bytes };
        let sets: u64 = self
            .sets
            .iter()
            .map(|(s, _)| 32 + 16 + 8 * s.len_ranges().max(2) as u64)
            .sum();
        let switches: u64 = self.switches.iter().map(|t| 24 + 16 + 8 * t.len() as u64).sum();
        let names: u64 = self.names.iter().map(|(n, _)| 32 + 16 + n.len().max(16) as u64).sum();
        144 + 16
            + INST_BYTES * self.insts.len() as u64
            + list(self.sets.len(), sets)
            + list(self.switches.len(), switches)
            + list(self.names.len(), names)
    }
}

/// Compile with no limits: for tests and tools.
pub fn compile(pattern: &[u16], flags: Flags) -> Result<Program, Error> {
    compile_metered(pattern, flags, &Meter::unlimited())
}

/// Compile `pattern`, charging `meter` for the work and for the memory held on the way. What it holds
/// at the end is the caller's to free, with the meter; the program itself is `mem_bytes`.
pub fn compile_metered(pattern: &[u16], flags: Flags, meter: &Meter) -> Result<Program, Error> {
    let parsed = parse::parse(pattern, flags, meter)?;
    let mut parsed = parsed;
    let mut out = compile::compile(&parsed.node, parsed.ncap, &parsed.names, flags, meter)?;
    out.insts.shrink_to_fit();
    out.sets.shrink_to_fit();
    out.sets.iter_mut().for_each(|(s, _)| s.ranges.shrink_to_fit());
    out.switches.shrink_to_fit();
    parsed.names.shrink_to_fit();
    parsed.names.iter_mut().for_each(|(n, _)| n.shrink_to_fit());
    Ok(Program {
        insts: out.insts,
        sets: out.sets,
        switches: out.switches,
        nregs: out.nregs,
        ncap: parsed.ncap,
        names: parsed.names,
        flags,
    })
}

/// Run `prog` on `input` from `from` with an unlimited budget: for tests and tools.
pub fn exec_unlimited(prog: &Program, input: &crate::chars::Chars, from: usize) -> Option<Vec<u32>> {
    let mut b = Budget::unlimited();
    find(prog, input, from, prog.flags.sticky, &mut b).expect("an unlimited budget")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::size_of;

    #[test]
    fn the_cost_constants_are_not_under_estimates() {
        assert!(size_of::<Inst>() as u64 <= INST_BYTES, "Inst is {}", size_of::<Inst>());
        let node = size_of::<parse::Node>() as u64;
        assert!(node <= NODE_BYTES, "Node is {node}");
        assert_eq!(size_of::<(u32, u32)>() as u64, RANGE_BYTES);
    }
}
