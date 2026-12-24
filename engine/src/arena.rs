//! Generational arena: typed handles into a slot vector, with mark bits.
//!
//! A `Handle` is an index plus a generation. When a slot is freed its
//! generation advances, so a stale handle is detected instead of aliasing a new
//! object. The collector never moves objects, so handles stay valid for as long
//! as the object is reachable.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;

pub struct Handle<T> {
    index: u32,
    gen: u32,
    _marker: PhantomData<fn() -> T>,
}

impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Handle<T> {}
impl<T> PartialEq for Handle<T> {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index && self.gen == other.gen
    }
}
impl<T> Eq for Handle<T> {}
impl<T> Hash for Handle<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.index.hash(state);
        self.gen.hash(state);
    }
}
impl<T> fmt::Debug for Handle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}.{}", self.index, self.gen)
    }
}

impl<T> Handle<T> {
    /// Slot index; stable for the life of the object and used for identity
    /// ordering in the deterministic fingerprint.
    pub fn index(self) -> u32 {
        self.index
    }
}

struct Slot<T> {
    gen: u32,
    marked: bool,
    value: Option<T>,
}

pub struct Arena<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
    live: u32,
}

impl<T> Arena<T> {
    pub fn new() -> Arena<T> {
        Arena {
            slots: Vec::new(),
            free: Vec::new(),
            live: 0,
        }
    }

    pub fn len(&self) -> u32 {
        self.live
    }

    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// Every slot, those that are free included.
    pub fn slot_count(&self) -> u64 {
        self.slots.len() as u64
    }

    pub fn alloc(&mut self, value: T) -> Handle<T> {
        self.live += 1;
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.value = Some(value);
            slot.marked = false;
            Handle {
                index,
                gen: slot.gen,
                _marker: PhantomData,
            }
        } else {
            let index = self.slots.len() as u32;
            self.slots.push(Slot {
                gen: 0,
                marked: false,
                value: Some(value),
            });
            Handle {
                index,
                gen: 0,
                _marker: PhantomData,
            }
        }
    }

    pub fn get(&self, h: Handle<T>) -> Option<&T> {
        let slot = self.slots.get(h.index as usize)?;
        if slot.gen == h.gen {
            slot.value.as_ref()
        } else {
            None
        }
    }

    pub fn get_mut(&mut self, h: Handle<T>) -> Option<&mut T> {
        let slot = self.slots.get_mut(h.index as usize)?;
        if slot.gen == h.gen {
            slot.value.as_mut()
        } else {
            None
        }
    }

    /// Mark `h`; true when it was not marked before (so the caller traces it).
    pub fn mark(&mut self, h: Handle<T>) -> bool {
        match self.slots.get_mut(h.index as usize) {
            Some(slot) if slot.gen == h.gen && slot.value.is_some() && !slot.marked => {
                slot.marked = true;
                true
            }
            _ => false,
        }
    }

    pub fn is_marked(&self, h: Handle<T>) -> bool {
        match self.slots.get(h.index as usize) {
            Some(slot) => slot.gen == h.gen && slot.value.is_some() && slot.marked,
            None => false,
        }
    }

    /// Iterate live values with their handles, in slot order.
    pub fn iter(&self) -> impl Iterator<Item = (Handle<T>, &T)> {
        self.slots.iter().enumerate().filter_map(|(i, slot)| {
            slot.value.as_ref().map(|v| {
                (
                    Handle {
                        index: i as u32,
                        gen: slot.gen,
                        _marker: PhantomData,
                    },
                    v,
                )
            })
        })
    }

    /// Handles of every live value, in slot order.
    pub fn handles(&self) -> Vec<Handle<T>> {
        self.iter().map(|(h, _)| h).collect()
    }

    /// Free every unmarked value, clear the marks, and return how many values
    /// were freed and the sum of `size` over them. Slots are visited in index
    /// order and pushed on the free list, so reuse order is deterministic.
    pub fn sweep(&mut self, size: impl Fn(&T) -> u64) -> (u32, u64) {
        let mut freed = 0u32;
        let mut bytes = 0u64;
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if slot.value.is_none() {
                continue;
            }
            if slot.marked {
                slot.marked = false;
            } else {
                if let Some(v) = slot.value.take() {
                    bytes += size(&v);
                }
                slot.gen = slot.gen.wrapping_add(1);
                self.free.push(i as u32);
                freed += 1;
            }
        }
        self.live -= freed;
        (freed, bytes)
    }
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Arena::new()
    }
}
