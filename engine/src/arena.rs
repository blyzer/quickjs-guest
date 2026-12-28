//! Generational arena: typed handles into a slot vector, with mark bits.
//!
//! A `Handle` is an index plus a generation. When a slot is freed its
//! generation advances, so a stale handle is detected instead of aliasing a new
//! object. The collector never moves objects, so handles stay valid for as long
//! as the object is reachable.
//!
//! A sweep drops the free slots at the end and their storage. The other free slots are used again from
//! the lowest up, so that the end comes free sooner.

use crate::budget::{grow_list, Budget, Trap};
use std::cell::Cell;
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
impl<T> Default for Handle<T> {
    fn default() -> Self {
        Handle::NONE
    }
}
impl<T> PartialEq for Handle<T> {
    fn eq(&self, other: &Self) -> bool {
        // Both halves at once.
        self.bits() == other.bits()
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
    /// A handle to no slot.
    pub const NONE: Handle<T> = Handle {
        index: u32::MAX,
        gen: 0,
        _marker: PhantomData,
    };

    #[inline(always)]
    fn bits(self) -> u64 {
        u64::from(self.index) | u64::from(self.gen) << 32
    }

    /// Slot index; stable for the life of the object and used for identity
    /// ordering in the deterministic fingerprint.
    pub fn index(self) -> u32 {
        self.index
    }
}

struct Slot<T> {
    gen: u32,
    /// `UNMARKED` or `MARKED` with a value, and the next free slot without one.
    link: Cell<u32>,
    value: Option<T>,
}

const UNMARKED: u32 = 0;
const MARKED: u32 = 1;
/// The end of the list of free slots: an index that no slot has.
const NO_SLOT: u32 = u32::MAX;
/// Storage for this many slots is not given back: a small heap would ask for it again after every collection.
const FEW_SLOTS: usize = 64;

pub struct Arena<T> {
    slots: Vec<Slot<T>>,
    /// The lowest free slot. Its `link` leads to the others.
    first_free: u32,
    free: u32,
    /// The generation of a slot that is added. No handle to a slot that was dropped has it.
    fresh_gen: u32,
}

/// Move a list to storage for `room` items, or for all it has if that is more. `Vec::shrink_to` cuts the end off the
/// block instead, and that leaves a gap that no other block of the old size fits in: a program that makes lists
/// long and then short would take new memory for each, though the short ones are all that is counted.
pub(crate) fn move_to_room<T>(list: &mut Vec<T>, room: usize) {
    let mut small = Vec::new();
    if small.try_reserve_exact(room.max(list.len())).is_err() {
        // No memory for both at once.
        list.shrink_to(room);
        return;
    }
    small.append(list);
    *list = small;
}

/// Give storage back when more than half of it is unused: as much as doubling a full list leaves.
pub(crate) fn shrink_to_double<T>(list: &mut Vec<T>) {
    let room = 2 * list.len().max(FEW_SLOTS / 2);
    if list.capacity() > room {
        list.shrink_to(room);
    }
}

/// Make a full list longer: twice as long, or for one item and `more` if that is less. What the memory limit
/// has no room for needs no storage either, which is up to half of it. The least step keeps the copies few.
#[cold]
#[inline(never)]
pub(crate) fn grow<T>(list: &mut Vec<T>, more: u64) -> Result<(), Trap> {
    let len = list.len().max(4);
    let more = usize::try_from(more).unwrap_or(len).saturating_add(1);
    let least = len.div_ceil(8);
    grow_list(list, least, more.clamp(least, len))
}

impl<T> Arena<T> {
    /// Bytes of one slot on this target.
    pub const SLOT: usize = std::mem::size_of::<Slot<T>>();

    pub fn new() -> Arena<T> {
        Arena {
            slots: Vec::new(),
            first_free: NO_SLOT,
            free: 0,
            fresh_gen: 0,
        }
    }

    pub fn len(&self) -> u32 {
        self.slots.len() as u32 - self.free
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Every slot, those that are free included.
    pub fn slot_count(&self) -> u64 {
        self.slots.len() as u64
    }

    /// The slots that are free.
    pub fn free_count(&self) -> u64 {
        self.free as u64
    }

    /// The slots there is storage for. Differs between targets, so for tests only.
    pub fn capacity(&self) -> usize {
        self.slots.capacity()
    }

    /// Put `value` in the lowest free slot, or in a new one. `more` says how many others may follow at most: it
    /// is asked when the storage has to grow.
    /// Fails, with nothing done, only when there is no memory for the storage.
    #[inline(always)]
    pub fn alloc(&mut self, value: T, more: impl FnOnce() -> u64) -> Result<Handle<T>, Trap> {
        let index = self.first_free;
        if let Some(slot) = self.slots.get_mut(index as usize) {
            self.first_free = slot.link.get();
            self.free -= 1;
            slot.link.set(UNMARKED);
            slot.value = Some(value);
            Ok(Handle {
                index,
                gen: slot.gen,
                _marker: PhantomData,
            })
        } else {
            if self.slots.len() == self.slots.capacity() {
                grow(&mut self.slots, more())?;
            }
            let (index, gen) = (self.slots.len() as u32, self.fresh_gen);
            self.slots.push(Slot {
                gen,
                link: Cell::new(UNMARKED),
                value: Some(value),
            });
            Ok(Handle {
                index,
                gen,
                _marker: PhantomData,
            })
        }
    }

    /// Whether there are few places left and no memory for more.
    pub(crate) fn is_cramped(&self, budget: &Budget) -> bool {
        const FEW: usize = 4096;
        let places = self.free as usize + self.slots.capacity() - self.slots.len();
        places < FEW && !budget.is_real((self.slots.capacity() / 8 * 9 * Self::SLOT) as u64)
    }

    /// Storage for `n` more values, so that the next `n` calls of `alloc` succeed.
    #[inline]
    pub(crate) fn make_places(&mut self, n: usize, more: impl FnOnce() -> u64) -> Result<(), Trap> {
        if self.free as usize >= n || self.slots.capacity() - self.slots.len() >= n {
            Ok(())
        } else {
            grow(&mut self.slots, more().max(n as u64))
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

    /// Mark `h`. Its value when it was not marked before, so that the caller goes on with what it refers to.
    #[inline(always)]
    pub fn mark(&self, h: Handle<T>) -> Option<&T> {
        let slot = self.slots.get(h.index as usize)?;
        if slot.gen != h.gen || slot.link.get() != UNMARKED {
            return None;
        }
        let value = slot.value.as_ref()?;
        slot.link.set(MARKED);
        Some(value)
    }

    pub fn is_marked(&self, h: Handle<T>) -> bool {
        match self.slots.get(h.index as usize) {
            Some(slot) => slot.gen == h.gen && slot.value.is_some() && slot.link.get() == MARKED,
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

    /// The value at place `i`, if one is there.
    pub fn handle_at(&self, i: usize) -> Option<Handle<T>> {
        let slot = self.slots.get(i).filter(|s| s.value.is_some())?;
        Some(Handle {
            index: i as u32,
            gen: slot.gen,
            _marker: PhantomData,
        })
    }

    /// Forget the marks and free nothing.
    pub fn unmark(&mut self) {
        for slot in self.slots.iter_mut().filter(|s| s.value.is_some()) {
            slot.link.set(UNMARKED);
        }
    }

    /// Free every unmarked value, clear the marks, and return how many values were freed and the sum
    /// of `size` over them. The free slots after the last value are dropped, and the others are listed
    /// from the lowest up: both depend only on which values are alive.
    pub fn sweep(&mut self, size: impl Fn(&T) -> u64) -> (u32, u64) {
        let (mut freed, mut bytes) = (0u32, 0u64);
        let (mut end, mut gen) = (self.slots.len(), self.fresh_gen);
        while let Some(slot) = self.slots[..end].last() {
            if let Some(v) = &slot.value {
                if slot.link.get() == MARKED {
                    break;
                }
                bytes += size(v);
                freed += 1;
            }
            gen = gen.max(slot.gen.wrapping_add(1));
            end -= 1;
        }
        self.fresh_gen = gen;
        self.slots.truncate(end);
        let (mut first, mut free) = (NO_SLOT, 0u32);
        for (i, slot) in self.slots.iter_mut().enumerate().rev() {
            if let Some(v) = &slot.value {
                if slot.link.get() == MARKED {
                    slot.link.set(UNMARKED);
                    continue;
                }
                bytes += size(v);
                slot.value = None;
                slot.gen = slot.gen.wrapping_add(1);
                freed += 1;
            }
            slot.link.set(first);
            first = i as u32;
            free += 1;
        }
        self.first_free = first;
        self.free = free;
        shrink_to_double(&mut self.slots);
        (freed, bytes)
    }
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Arena::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Collect with only `alive` marked.
    fn keep(a: &mut Arena<u32>, alive: &[Handle<u32>]) {
        for &h in alive {
            a.mark(h);
        }
        a.sweep(|_| 1);
        for &h in alive {
            assert!(a.get(h).is_some() && !a.is_marked(h));
        }
    }

    #[test]
    fn a_handle_to_a_dropped_slot_stays_stale() {
        let mut a = Arena::new();
        let mut old: Vec<Handle<u32>> = Vec::new();
        for round in 0..20 {
            // Different numbers of slots are dropped, and a few that were free before go with them.
            let fresh: Vec<_> = (0..100 + round * 37 % 90)
                .map(|i| a.alloc(i, || 1 << 20).unwrap())
                .collect();
            for &h in &old {
                assert!(a.get(h).is_none() && a.get_mut(h).is_none() && a.mark(h).is_none() && !fresh.contains(&h));
            }
            keep(&mut a, &fresh[..round as usize % 3]);
            old.extend(&fresh[round as usize % 3..]);
            keep(&mut a, &[]);
            old.extend(&fresh[..round as usize % 3]);
            assert_eq!((a.len(), a.slot_count(), a.free_count()), (0, 0, 0));
        }
    }

    #[test]
    fn storage_is_not_made_for_more_than_can_come() {
        let mut a = Arena::new();
        let mut grown = 0;
        for i in 0..1000u32 {
            let before = a.capacity();
            a.alloc(i, || 999 - u64::from(i)).unwrap();
            grown += u32::from(a.capacity() != before);
        }
        assert!(a.capacity() < 1010 && grown < 12, "{} {grown}", a.capacity());
        // Not one at a time where that is all there seems to be room for.
        let mut a = Arena::new();
        for i in 0..1000u32 {
            let before = a.capacity();
            a.alloc(i, || 0).unwrap();
            grown += u32::from(a.capacity() != before);
        }
        assert!(grown < 80, "{grown}");
    }

    #[test]
    fn free_slots_at_the_end_go_with_their_storage() {
        let mut a = Arena::new();
        let all: Vec<_> = (0..10_000).map(|i| a.alloc(i, || 1 << 20).unwrap()).collect();
        keep(&mut a, &[all[9_999]]);
        assert_eq!((a.slot_count(), a.free_count()), (10_000, 9_999));
        keep(&mut a, &[all[9_999]]);
        assert_eq!((a.slot_count(), a.free_count()), (10_000, 9_999));
        // The lowest is used first, and a value in it does not keep the rest.
        let low: Vec<_> = (0..200).map(|i| a.alloc(i, || 1 << 20).unwrap()).collect();
        assert!(low.iter().enumerate().all(|(i, h)| h.index() == i as u32));
        keep(&mut a, &[low[100], low[150]]);
        assert_eq!((a.slot_count(), a.free_count()), (151, 149));
        assert!(a.capacity() <= 302, "{}", a.capacity());
        // The list of free slots names none of those that were dropped.
        let more: Vec<_> = (0..200).map(|i| a.alloc(i, || 1 << 20).unwrap().index()).collect();
        let want: Vec<u32> = (0..100).chain(101..150).chain(151..202).collect();
        assert_eq!(more, want);
        keep(&mut a, &[]);
        assert!(a.is_empty() && a.capacity() <= FEW_SLOTS);
    }
}
