//! Interned property names.
//!
//! An atom is a small id for a string; two equal strings have one atom, so key
//! comparison is an integer compare. Atoms are collected: one that no shape,
//! root or loaded code keeps alive, and that is not permanent, is freed, so untrusted code cannot grow
//! the table without bound by inventing keys.

use crate::arena::{grow, shrink_to_double};
use crate::budget::{Budget, Trap};
use crate::chars::{Chars, Fnv};
use crate::index::Index;
use std::cell::Cell;
use std::collections::BTreeMap;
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

/// Bytes of one place of the table on this target.
#[cfg(test)]
pub const PLACE: usize = std::mem::size_of::<Place>();
/// Fixed cost of an atom in the cost model: its place, and its part of the index by text.
pub const ATOM_BASE: u64 = 56;

struct Entry {
    chars: Chars,
    /// `text_hash(chars)`, which only a string atom needs.
    hash: u32,
    marked: Cell<bool>,
    permanent: bool,
    /// How many times loaded code names it (`vm::units`): it stays as long as that code does.
    pins: u32,
    /// A symbol: unique, never in `texts`, and `chars` is its description (empty for none).
    symbol: bool,
    /// For a symbol: it was given a description (which may be empty).
    has_description: bool,
    /// A class's private name (`#x`): a symbol no script can name, and never listed as a key.
    private: bool,
}

/// A place of the table. An atom has no generation, so nothing may keep one that is not marked.
enum Place {
    Used(Entry),
    /// The next free place.
    Free(u32),
}

impl Place {
    #[inline]
    fn entry(&self) -> Option<&Entry> {
        match self {
            Place::Used(e) => Some(e),
            Place::Free(_) => None,
        }
    }
}

/// The end of the list of free places: a number that no atom has.
const NO_PLACE: u32 = u32::MAX;

pub struct AtomTable {
    entries: Vec<Place>,
    /// The lowest free place, which leads to the others (see `Arena`).
    first_free: u32,
    free: u32,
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
fn text_of<'a>(entries: &'a [Place]) -> impl Fn(u32) -> (u32, &'a Chars) + Copy + 'a {
    move |i| {
        let e = entries[i as usize].entry().expect("a live atom");
        (e.hash, &e.chars)
    }
}

impl AtomTable {
    pub fn new() -> AtomTable {
        AtomTable {
            entries: Vec::new(),
            first_free: NO_PLACE,
            free: 0,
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
                if let Some(Place::Used(e)) = self.entries.get_mut(i as usize) {
                    e.permanent = true;
                }
            }
            return Ok(Atom(i));
        }
        self.make_room(budget)?;
        budget.reserve(ATOM_BASE + chars.mem_size())?;
        let entry = Entry {
            chars: chars.clone(),
            hash,
            marked: Cell::new(false),
            permanent,
            pins: 0,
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

    /// Memory for one more entry, before it is paid for.
    fn make_room(&mut self, budget: &Budget) -> Result<(), Trap> {
        if self.first_free as usize >= self.entries.len() && self.entries.len() == self.entries.capacity() {
            grow(&mut self.entries, budget.room() / ATOM_BASE)?;
        }
        if budget.is_real(self.texts.growth()) {
            Ok(())
        } else {
            Err(Trap::OutOfMemory)
        }
    }

    fn place(&mut self, entry: Entry) -> u32 {
        let i = self.first_free;
        if let Some(place) = self.entries.get_mut(i as usize) {
            if let Place::Free(next) = *place {
                self.first_free = next;
                self.free -= 1;
            }
            *place = Place::Used(entry);
            i
        } else {
            self.entries.push(Place::Used(entry));
            (self.entries.len() - 1) as u32
        }
    }

    /// The places that are free.
    pub fn free_count(&self) -> u64 {
        self.free as u64
    }

    /// A new symbol: an atom no string equals. `description` is `None` for `Symbol()`.
    pub fn new_symbol(
        &mut self,
        description: Option<&Chars>,
        permanent: bool,
        budget: &mut Budget,
    ) -> Result<Atom, Trap> {
        let chars = description.cloned().unwrap_or_else(Chars::empty);
        self.make_room(budget)?;
        budget.reserve(ATOM_BASE + chars.mem_size())?;
        let entry = Entry {
            chars,
            hash: 0,
            marked: Cell::new(false),
            permanent,
            pins: 0,
            symbol: true,
            has_description: description.is_some(),
            private: false,
        };
        let index = self.place(entry);
        self.symbols += 1;
        Ok(Atom(index))
    }

    /// A fresh private name `#x` (`description` is `#x`): a symbol that own-key listing skips.
    pub fn new_private(&mut self, description: &Chars, budget: &mut Budget) -> Result<Atom, Trap> {
        self.make_room(budget)?;
        budget.reserve(ATOM_BASE + description.mem_size())?;
        let entry = Entry {
            chars: description.clone(),
            hash: 0,
            marked: Cell::new(false),
            permanent: false,
            pins: 0,
            symbol: true,
            has_description: true,
            private: true,
        };
        let index = self.place(entry);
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
            Some(Place::Used(e)) => e,
            _ => panic!("stale atom {}", a.0),
        }
    }

    /// Every place of the table, those that are free included.
    pub fn slot_count(&self) -> u64 {
        self.entries.len() as u64
    }

    pub fn is_live(&self, a: Atom) -> bool {
        matches!(self.entries.get(a.0 as usize), Some(Place::Used(_)))
    }

    pub fn mark(&self, a: Atom) {
        if let Some(Place::Used(e)) = self.entries.get(a.0 as usize) {
            e.marked.set(true);
        }
    }

    /// Keep `a` until as many calls of `unpin`.
    pub(crate) fn pin(&mut self, a: Atom) {
        self.entry_mut(a).pins += 1;
    }

    /// The atom itself stays until the next `sweep`, even if nothing else keeps it.
    pub(crate) fn unpin(&mut self, a: Atom) {
        self.entry_mut(a).pins -= 1;
    }

    fn entry_mut(&mut self, a: Atom) -> &mut Entry {
        match self.entries.get_mut(a.0 as usize) {
            Some(Place::Used(e)) => e,
            _ => panic!("stale atom {}", a.0),
        }
    }

    /// Check that `pins` are all there are. For tests.
    pub(crate) fn verify_pins(&self, pins: &BTreeMap<Atom, u32>) -> Result<(), String> {
        let used = self.entries.iter().enumerate();
        let found = used.filter_map(|(i, p)| Some((Atom(i as u32), p.entry()?.pins)));
        if found.filter(|(_, n)| *n != 0).eq(pins.iter().map(|(&a, &n)| (a, n))) {
            Ok(())
        } else {
            Err("the names of the loaded code are miscounted".into())
        }
    }

    /// Forget the marks and free nothing.
    pub(crate) fn unmark(&self) {
        self.entries
            .iter()
            .filter_map(Place::entry)
            .for_each(|e| e.marked.set(false));
    }

    /// Free every atom that is not marked, pinned or permanent. Returns the number
    /// freed and their cost-model bytes. Free places are treated as `Arena::sweep` does.
    /// Nothing else frees one: native code relies on that where it holds an atom it did not root and nothing can
    /// collect.
    pub fn sweep(&mut self) -> (u32, u64) {
        let (mut freed, mut bytes) = (0u32, 0u64);
        let (mut first, mut free, mut end) = (NO_PLACE, 0u32, 0usize);
        for (i, place) in self.entries.iter_mut().enumerate().rev() {
            if let Place::Used(e) = place {
                if e.marked.get() || e.permanent || e.pins != 0 {
                    e.marked.set(false);
                    end = end.max(i + 1);
                    continue;
                }
                bytes += ATOM_BASE + e.chars.mem_size();
                if e.symbol {
                    self.symbols -= 1;
                } else if e.chars.array_index().is_some() {
                    self.index_atoms -= 1;
                }
                freed += 1;
            }
            *place = Place::Free(first);
            if end != 0 {
                first = i as u32;
                free += 1;
            }
        }
        if !self.keep_free {
            self.first_free = first;
            self.free = free;
            self.entries.truncate(end);
            shrink_to_double(&mut self.entries);
        }
        if freed != 0 {
            let live = |p: &Place| matches!(p, Place::Used(e) if !e.symbol);
            let left = (0..self.entries.len() as u32).filter(|&i| live(&self.entries[i as usize]));
            self.texts
                .rebuild(left.clone().count(), left, 0, text_of(&self.entries));
        }
        (freed, bytes)
    }

    /// Cost-model bytes of every live entry.
    pub fn total_bytes(&self) -> u64 {
        self.entries
            .iter()
            .filter_map(Place::entry)
            .map(|e| ATOM_BASE + e.chars.mem_size())
            .sum()
    }
}

impl Default for AtomTable {
    fn default() -> Self {
        AtomTable::new()
    }
}
