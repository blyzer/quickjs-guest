//! Interned property names.
//!
//! An atom is a small id for a string; two equal strings have one atom, so key
//! comparison is an integer compare. Atoms are collected: one that no shape,
//! root, or permanent entry keeps alive is freed, so untrusted code cannot grow
//! the table without bound by inventing keys.

use crate::budget::{Budget, Trap};
use crate::chars::{Chars, Fnv};
use crate::index::Index;
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Atom(u32);

impl Atom {
    /// No atom: what a deleted key leaves in the key list of a large object. The table never gives
    /// it out, so no lookup finds it.
    pub(crate) const NONE: Atom = Atom(u32::MAX);

    pub fn id(self) -> u32 {
        self.0
    }
}

/// Fixed cost of an atom entry in the deterministic cost model.
pub const ATOM_BASE: u64 = 24;

struct Entry {
    chars: Chars,
    /// `text_hash(chars)`, which only a string atom needs.
    hash: u32,
    marked: bool,
    permanent: bool,
    /// A symbol: unique, never in `texts`, and `chars` is its description (empty for none).
    symbol: bool,
    /// For a symbol: it was given a description (which may be empty).
    has_description: bool,
    /// A class's private name (`#x`): a symbol no script can name, and never listed as a key.
    private: bool,
}

pub struct AtomTable {
    entries: Vec<Option<Entry>>,
    free: Vec<u32>,
    /// Every string atom, by its text.
    texts: Index<Chars>,
    symbols: usize,
    /// Live atoms whose text is a canonical array index ("0", "17", never "07" or "1.5").
    /// While there are none, no ordinary object has an index-keyed property.
    index_atoms: usize,
    /// Leave the slots of freed atoms empty (`Heap::stress_gc`): an atom has no generation, so a stale
    /// one could otherwise name whatever took its place.
    keep_free: bool,
}

fn text_hash(c: &Chars) -> u32 {
    let mut h = Fnv::default();
    c.hash(&mut h);
    h.finish() as u32
}

/// The hash and text of a string atom, for the index.
#[inline]
fn text_of<'a>(entries: &'a [Option<Entry>]) -> impl Fn(u32) -> (u32, &'a Chars) + Copy + 'a {
    move |i| {
        let e = entries[i as usize].as_ref().expect("a live atom");
        (e.hash, &e.chars)
    }
}

impl AtomTable {
    pub fn new() -> AtomTable {
        AtomTable {
            entries: Vec::new(),
            free: Vec::new(),
            texts: Index::new(),
            symbols: 0,
            index_atoms: 0,
            keep_free: false,
        }
    }

    pub fn never_reuse(&mut self) {
        self.keep_free = true;
    }

    /// True when some live atom is a canonical array index.
    pub fn has_index_atoms(&self) -> bool {
        self.index_atoms != 0
    }

    pub fn len(&self) -> usize {
        self.texts.len() + self.symbols
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn lookup(&self, chars: &Chars) -> Option<Atom> {
        self.texts
            .find(text_hash(chars), chars, text_of(&self.entries))
            .map(Atom)
    }

    /// Intern `chars`, charging `budget` for a new entry.
    pub fn intern(&mut self, chars: &Chars, permanent: bool, budget: &mut Budget) -> Result<Atom, Trap> {
        let hash = text_hash(chars);
        if let Some(i) = self.texts.find(hash, chars, text_of(&self.entries)) {
            if permanent {
                if let Some(Some(e)) = self.entries.get_mut(i as usize) {
                    e.permanent = true;
                }
            }
            return Ok(Atom(i));
        }
        budget.reserve(ATOM_BASE + chars.byte_size())?;
        let entry = Entry {
            chars: chars.clone(),
            hash,
            marked: false,
            permanent,
            symbol: false,
            has_description: false,
            private: false,
        };
        if chars.array_index().is_some() {
            self.index_atoms += 1;
        }
        let index = self.place(entry);
        self.texts.insert(index, text_of(&self.entries));
        Ok(Atom(index))
    }

    fn place(&mut self, entry: Entry) -> u32 {
        if let Some(i) = self.free.pop() {
            self.entries[i as usize] = Some(entry);
            i
        } else {
            self.entries.push(Some(entry));
            (self.entries.len() - 1) as u32
        }
    }

    /// A new symbol: an atom no string equals. `description` is `None` for `Symbol()`.
    pub fn new_symbol(
        &mut self,
        description: Option<&Chars>,
        permanent: bool,
        budget: &mut Budget,
    ) -> Result<Atom, Trap> {
        let chars = description.cloned().unwrap_or_else(Chars::empty);
        budget.reserve(ATOM_BASE + chars.byte_size())?;
        let index = self.place(Entry {
            chars,
            hash: 0,
            marked: false,
            permanent,
            symbol: true,
            has_description: description.is_some(),
            private: false,
        });
        self.symbols += 1;
        Ok(Atom(index))
    }

    /// A fresh private name `#x` (`description` is `#x`): a symbol that own-key listing skips.
    pub fn new_private(&mut self, description: &Chars, budget: &mut Budget) -> Result<Atom, Trap> {
        budget.reserve(ATOM_BASE + description.byte_size())?;
        let index = self.place(Entry {
            chars: description.clone(),
            hash: 0,
            marked: false,
            permanent: false,
            symbol: true,
            has_description: true,
            private: true,
        });
        self.symbols += 1;
        Ok(Atom(index))
    }

    pub fn is_private(&self, a: Atom) -> bool {
        self.entry(a).private
    }

    pub fn is_symbol(&self, a: Atom) -> bool {
        self.entry(a).symbol
    }

    /// A symbol's description, or `None` when it has none (or `a` is not a symbol).
    pub fn symbol_description(&self, a: Atom) -> Option<&Chars> {
        let e = self.entry(a);
        (e.symbol && e.has_description).then_some(&e.chars)
    }

    pub fn chars(&self, a: Atom) -> &Chars {
        &self.entry(a).chars
    }

    fn entry(&self, a: Atom) -> &Entry {
        match self.entries.get(a.0 as usize) {
            Some(Some(e)) => e,
            _ => panic!("stale atom {}", a.0),
        }
    }

    /// Every place of the table, those that are free included.
    pub fn slot_count(&self) -> u64 {
        self.entries.len() as u64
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
                    if e.symbol {
                        self.symbols -= 1;
                    } else {
                        if e.chars.array_index().is_some() {
                            self.index_atoms -= 1;
                        }
                    }
                }
                if !self.keep_free {
                    self.free.push(i as u32);
                }
                freed += 1;
            }
        }
        if freed != 0 {
            let live = |e: &Option<Entry>| matches!(e, Some(e) if !e.symbol);
            let left: Vec<u32> = (0..self.entries.len() as u32)
                .filter(|&i| live(&self.entries[i as usize]))
                .collect();
            self.texts.rebuild(left.iter().copied(), 0, text_of(&self.entries));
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
