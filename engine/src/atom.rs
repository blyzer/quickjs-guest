//! Interned property names.
//!
//! An atom is a small id for a string; two equal strings have one atom, so key
//! comparison is an integer compare. Atoms are collected: one that no shape,
//! root, or permanent entry keeps alive is freed, so untrusted code cannot grow
//! the table without bound by inventing keys.

use crate::budget::{Budget, Trap};
use crate::chars::{Chars, FnvBuild};
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Atom(u32);

impl Atom {
    pub fn id(self) -> u32 {
        self.0
    }
}

/// Fixed cost of an atom entry in the deterministic cost model.
pub const ATOM_BASE: u64 = 24;

struct Entry {
    chars: Rc<Chars>,
    marked: bool,
    permanent: bool,
}

pub struct AtomTable {
    entries: Vec<Option<Entry>>,
    free: Vec<u32>,
    map: HashMap<Rc<Chars>, u32, FnvBuild>,
}

impl AtomTable {
    pub fn new() -> AtomTable {
        AtomTable {
            entries: Vec::new(),
            free: Vec::new(),
            map: HashMap::default(),
        }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn lookup(&self, chars: &Chars) -> Option<Atom> {
        // HashMap<Rc<Chars>, _> can be probed with &Chars through Borrow.
        self.map.get(chars).map(|&i| Atom(i))
    }

    /// Intern `chars`, charging `budget` for a new entry.
    pub fn intern(&mut self, chars: &Chars, permanent: bool, budget: &mut Budget) -> Result<Atom, Trap> {
        if let Some(&i) = self.map.get(chars) {
            if permanent {
                if let Some(Some(e)) = self.entries.get_mut(i as usize) {
                    e.permanent = true;
                }
            }
            return Ok(Atom(i));
        }
        budget.reserve(ATOM_BASE + chars.byte_size())?;
        let rc = Rc::new(chars.clone());
        let entry = Entry {
            chars: rc.clone(),
            marked: false,
            permanent,
        };
        let index = if let Some(i) = self.free.pop() {
            self.entries[i as usize] = Some(entry);
            i
        } else {
            self.entries.push(Some(entry));
            (self.entries.len() - 1) as u32
        };
        self.map.insert(rc, index);
        Ok(Atom(index))
    }

    pub fn chars(&self, a: Atom) -> &Chars {
        match self.entries.get(a.0 as usize) {
            Some(Some(e)) => &e.chars,
            _ => panic!("stale atom {}", a.0),
        }
    }

    pub fn is_live(&self, a: Atom) -> bool {
        matches!(self.entries.get(a.0 as usize), Some(Some(_)))
    }

    pub fn mark(&mut self, a: Atom) {
        if let Some(Some(e)) = self.entries.get_mut(a.0 as usize) {
            e.marked = true;
        }
    }

    /// Free every atom that is neither marked nor permanent. Returns the number
    /// freed and their cost-model bytes.
    pub fn sweep(&mut self) -> (u32, u64) {
        let mut freed = 0u32;
        let mut bytes = 0u64;
        for i in 0..self.entries.len() {
            let drop_it = match &mut self.entries[i] {
                Some(e) if e.marked || e.permanent => {
                    e.marked = false;
                    false
                }
                Some(_) => true,
                None => false,
            };
            if drop_it {
                if let Some(e) = self.entries[i].take() {
                    bytes += ATOM_BASE + e.chars.byte_size();
                    self.map.remove(&e.chars);
                }
                self.free.push(i as u32);
                freed += 1;
            }
        }
        (freed, bytes)
    }

    /// Cost-model bytes of every live entry.
    pub fn total_bytes(&self) -> u64 {
        self.entries
            .iter()
            .flatten()
            .map(|e| ATOM_BASE + e.chars.byte_size())
            .sum()
    }
}

impl Default for AtomTable {
    fn default() -> Self {
        AtomTable::new()
    }
}
