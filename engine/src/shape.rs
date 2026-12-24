//! Hidden classes. Objects with the same keys added in the same order share a
//! shape; a property lookup is a search in the shape, and adding a property is a
//! transition to a child shape. Transitions are *weak*: the collector drops a
//! transition whose child nobody else holds.

use crate::arena::Handle;
use crate::atom::Atom;
use crate::index::Index;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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

pub const SHAPE_BASE: u64 = 48;
pub const SHAPE_KEY: u64 = 8;
pub const SHAPE_TRANSITION: u64 = 24;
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
    m.rebuild(0..keys.len() as u32, key_of(keys));
    m
}

pub struct Shape {
    pub keys: Vec<(Atom, PropFlags)>,
    /// The shape this one was a transition from. Held strongly so a live shape
    /// keeps its whole chain, and an identical key sequence built later finds
    /// the same transitions instead of creating a duplicate.
    pub parent: Option<Handle<Shape>>,
    pub transitions: Vec<(Atom, PropFlags, Handle<Shape>)>,
    pub index: Option<KeyIndex>,
    /// False for the private shape of an object that deleted a property
    /// ("dictionary mode"): it is not reachable from any transition table.
    pub shared: bool,
}

impl Shape {
    pub fn empty() -> Shape {
        Shape {
            keys: Vec::new(),
            parent: None,
            transitions: Vec::new(),
            index: None,
            shared: true,
        }
    }

    pub fn with_keys(keys: Vec<(Atom, PropFlags)>, parent: Option<Handle<Shape>>, shared: bool) -> Shape {
        let index = (keys.len() > INDEX_THRESHOLD).then(|| index_keys(&keys));
        Shape {
            keys,
            parent,
            transitions: Vec::new(),
            index,
            shared,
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
        self.transitions
            .iter()
            .find(|(a, f, _)| *a == atom && *f == flags)
            .map(|(_, _, h)| *h)
    }

    /// Bytes in the deterministic cost model.
    pub fn size(&self) -> u64 {
        SHAPE_BASE
            + SHAPE_KEY * self.keys.len() as u64
            + SHAPE_TRANSITION * self.transitions.len() as u64
            + SHAPE_INDEX_ENTRY * self.index.as_ref().map_or(0, |m| m.len() as u64)
    }
}
