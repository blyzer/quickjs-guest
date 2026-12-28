//! Hidden classes. Objects with the same keys added in the same order share a
//! shape; a property lookup is a search in the shape, and adding a property is a
//! transition to a child shape. Transitions are *weak*: the collector drops a
//! transition whose child nobody else holds.

use crate::arena::{move_to_room, Handle};
use crate::atom::Atom;
use crate::budget::{Budget, Trap};
use crate::index::Index;
use crate::value::Value;
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct PropFlags(pub u8);

impl PropFlags {
    pub const WRITABLE: u8 = 1;
    pub const ENUMERABLE: u8 = 2;
    pub const CONFIGURABLE: u8 = 4;
    /// The slot holds an `Accessor` object, not a value.
    pub const ACCESSOR: u8 = 8;
    /// Ordinary data property: all three set.
    pub const DEFAULT: PropFlags = PropFlags(7);
    /// Non-writable, non-enumerable, non-configurable (built-in constants).
    pub const FROZEN_HIDDEN: PropFlags = PropFlags(0);

    pub fn writable(self) -> bool {
        self.0 & Self::WRITABLE != 0
    }
    pub fn enumerable(self) -> bool {
        self.0 & Self::ENUMERABLE != 0
    }
    pub fn configurable(self) -> bool {
        self.0 & Self::CONFIGURABLE != 0
    }
    pub fn accessor(self) -> bool {
        self.0 & Self::ACCESSOR != 0
    }
}

/// Shapes with more keys than this get a hash index.
pub const INDEX_THRESHOLD: usize = 8;

pub const SHAPE_BASE: u64 = 176;
pub const SHAPE_KEY: u64 = 8;
pub const SHAPE_TRANSITION: u64 = 80;
pub const SHAPE_INDEX_ENTRY: u64 = 16;

/// Where each key of a shape is in its key list.
pub type KeyIndex = Index<Atom>;

/// The hash and atom of a key, for the index.
#[inline]
pub(crate) fn key_of<'a>(keys: &'a [(Atom, PropFlags)]) -> impl Fn(u32) -> (u32, &'a Atom) + Copy + 'a {
    move |i| {
        let a = &keys[i as usize].0;
        (atom_hash(*a), a)
    }
}

/// Atoms are numbered in the order they are made; this spreads runs with a common stride.
#[inline]
fn atom_hash(a: Atom) -> u32 {
    let h = a.id().wrapping_mul(0x9e37_79b9);
    h ^ (h >> 16)
}

pub(crate) fn index_keys(keys: &[(Atom, PropFlags)]) -> KeyIndex {
    let mut m = Index::new();
    m.rebuild(keys.len(), 0..keys.len() as u32, 0, key_of(keys));
    m
}

/// The key a child shape adds, and the child.
pub type Transition = ((Atom, PropFlags), Handle<Shape>);

/// The hash and key of a transition, for the index.
#[inline]
fn transition_of<'a>(ts: &'a [Transition]) -> impl Fn(u32) -> (u32, &'a (Atom, PropFlags)) + Copy + 'a {
    move |i| {
        let k = &ts[i as usize].0;
        (transition_hash(k), k)
    }
}

#[inline]
fn transition_hash(k: &(Atom, PropFlags)) -> u32 {
    atom_hash(k.0) ^ ((k.1 .0 as u32) << 8)
}

/// The index of a shape with many transitions.
struct Wide {
    index: Index<(Atom, PropFlags)>,
    /// The transition that was last found away from its home in the index. Most often it is the next such one too,
    /// and then it does not matter how far away it is, which any new name in the realm can change.
    last: Cell<u32>,
}

pub struct Shape {
    /// In the order they were added. In a private shape with an index a deleted key leaves
    /// `Atom::NONE` here, and `Undefined` in the object's slot, so that the later keys stay where
    /// they are; `dead` counts these and `compact` takes them out.
    pub keys: Vec<(Atom, PropFlags)>,
    dead: usize,
    /// The shape this one was a transition from. Held strongly so a live shape
    /// keeps its whole chain, and an identical key sequence built later finds
    /// the same transitions instead of creating a duplicate.
    pub parent: Option<Handle<Shape>>,
    pub transitions: Vec<Transition>,
    /// Where each transition is, once there are more than `INDEX_THRESHOLD` (one-key objects with
    /// a key each do that to the empty shape).
    wide: Option<Box<Wide>>,
    pub index: Option<KeyIndex>,
    /// False for the private shape of an object that deleted a property
    /// ("dictionary mode"): it is not reachable from any transition table.
    pub shared: bool,
    /// The global object has or had this shape. Its values have copies (`Heap::note_global`), which a cached write
    /// to a slot of an object of this shape has to look after.
    pub global: bool,
}

impl Shape {
    pub fn empty() -> Shape {
        Shape {
            keys: Vec::new(),
            dead: 0,
            parent: None,
            transitions: Vec::new(),
            wide: None,
            index: None,
            shared: true,
            global: false,
        }
    }

    pub fn with_keys(keys: Vec<(Atom, PropFlags)>, parent: Option<Handle<Shape>>, shared: bool) -> Shape {
        let index = (keys.len() > INDEX_THRESHOLD).then(|| index_keys(&keys));
        Shape {
            keys,
            dead: 0,
            parent,
            transitions: Vec::new(),
            wide: None,
            index,
            shared,
            global: false,
        }
    }

    pub fn find(&self, atom: Atom) -> Option<usize> {
        if let Some(index) = &self.index {
            index
                .find(atom_hash(atom), &atom, key_of(&self.keys))
                .map(|i| i as usize)
        } else {
            self.keys.iter().position(|(a, _)| *a == atom)
        }
    }

    pub fn find_transition(&self, atom: Atom, flags: PropFlags) -> Option<Handle<Shape>> {
        let key = (atom, flags);
        if let Some(wide) = &self.wide {
            let item = transition_of(&self.transitions);
            let at = wide.index.find_or_last(transition_hash(&key), &key, &wide.last, item)?;
            return Some(self.transitions[at as usize].1);
        }
        self.transitions.iter().find(|(k, _)| *k == key).map(|(_, h)| *h)
    }

    /// Remember a transition that is not there yet.
    pub(crate) fn add_transition(&mut self, atom: Atom, flags: PropFlags, child: Handle<Shape>) {
        let at = self.transitions.len() as u32;
        self.transitions.push(((atom, flags), child));
        match &mut self.wide {
            Some(wide) => wide.index.insert(at, transition_of(&self.transitions)),
            None => self.index_transitions(),
        }
    }

    /// Put `keep`, some of the transitions, in the place of all.
    pub(crate) fn set_transitions(&mut self, keep: Vec<Transition>) {
        self.transitions = keep;
        self.wide = None;
        self.index_transitions();
    }

    /// Memory for one more key of a private shape, or for one more transition.
    pub(crate) fn make_room(&mut self, key: bool, budget: &Budget) -> Result<(), Trap> {
        let growth = if key {
            budget.one_more(&mut self.keys)?;
            self.index.as_ref().map_or(0, Index::growth)
        } else {
            budget.one_more(&mut self.transitions)?;
            self.wide.as_ref().map_or(0, |w| w.index.growth())
        };
        if budget.is_real(growth) {
            Ok(())
        } else {
            Err(Trap::OutOfMemory)
        }
    }

    fn index_transitions(&mut self) {
        if self.transitions.len() > INDEX_THRESHOLD {
            let mut index = Index::new();
            let n = self.transitions.len();
            index.rebuild(n, 0..n as u32, 0, transition_of(&self.transitions));
            let last = Cell::new(0);
            self.wide = Some(Box::new(Wide { index, last }));
        }
    }

    /// The number of keys, deleted ones not counted.
    pub fn len(&self) -> usize {
        self.keys.len() - self.dead
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The keys in the order they were added, without the deleted ones.
    pub fn live_keys(&self) -> impl Iterator<Item = Atom> + '_ {
        self.keys.iter().map(|(a, _)| *a).filter(|a| *a != Atom::NONE)
    }

    /// Delete the key at `at` of a private shape. True when the caller must `compact` now: the
    /// index goes, or more keys are deleted than left. Each compaction is thus paid for by as many
    /// deletions as it moves keys, and `dead` never exceeds `len`.
    pub(crate) fn delete_key(&mut self, at: usize) -> bool {
        self.keys[at] = (Atom::NONE, PropFlags(0));
        self.dead += 1;
        self.len() <= INDEX_THRESHOLD || self.dead > self.len()
    }

    /// Whether adding a key has to `compact` first: the index would grow, and deleted keys fill it.
    pub(crate) fn must_compact_to_grow(&self) -> bool {
        self.dead > 0 && self.index.as_ref().is_some_and(|m| m.is_full())
    }

    /// Take the deleted keys out, and their slots out of `slots`. The new index has room for half
    /// as many keys again, so that adding and deleting in turn does not compact every time. It is made first: where there
    /// is no memory for it nothing changes.
    pub(crate) fn compact(&mut self, slots: &mut Vec<Value>) -> Result<(), Trap> {
        let n = self.len();
        let index = if n > INDEX_THRESHOLD {
            Some(Index::with_room(n + n / 2).ok_or(Trap::OutOfMemory)?)
        } else {
            None
        };
        let mut i = 0;
        slots.retain(|_| {
            i += 1;
            self.keys[i - 1].0 != Atom::NONE
        });
        self.keys.retain(|(a, _)| *a != Atom::NONE);
        // The deleted keys are no longer counted, so their storage goes too.
        let room = self.keys.len() + self.keys.len() / 2;
        move_to_room(&mut self.keys, room);
        move_to_room(slots, room);
        self.dead = 0;
        self.index = index;
        if let Some(m) = &mut self.index {
            m.put_all(n, 0..n as u32, key_of(&self.keys));
        }
        Ok(())
    }

    /// Bytes in the deterministic cost model. A deleted key counts, like its slot in the object, until `compact`
    /// takes it out: that is how long they hold their storage.
    pub fn size(&self) -> u64 {
        let len = self.keys.len() as u64;
        SHAPE_BASE
            + SHAPE_KEY * len
            + SHAPE_TRANSITION * self.transitions.len() as u64
            + SHAPE_INDEX_ENTRY * if self.index.is_some() { len } else { 0 }
    }
}
