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

use crate::budget::Budget;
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
}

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
        let ranges: usize = self.sets.iter().map(|(s, _)| s.len_ranges()).sum();
        let names: usize = self.names.iter().map(|(n, _)| n.len() + 16).sum();
        let switched: usize = self.switches.iter().map(Vec::len).sum();
        64 + 16 * self.insts.len() as u64
            + 8 * ranges as u64
            + 24 * self.sets.len() as u64
            + 8 * switched as u64
            + names as u64
    }
}

pub fn compile(pattern: &[u16], flags: Flags) -> Result<Program, Error> {
    let parsed = parse::parse(pattern, flags)?;
    let out = compile::compile(&parsed.node, parsed.ncap, &parsed.names, flags)?;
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
