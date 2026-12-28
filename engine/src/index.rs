//! A hash index over items kept somewhere else: the atom table's by text, a shape's by atom.
//!
//! It holds only item numbers (four bytes each), so a lookup reads the item to compare. The hash
//! is fixed, so a script can choose keys that collide; the search is therefore bounded. An index
//! that would put an item more than `REACH` places from home turns into an ordered map, which no
//! choice of keys slows down, and `REACH` is further than chance ever pushes one.

use std::cell::Cell;
use std::collections::BTreeMap;

/// How far from its home place an item may be. At a load of at most one half, linear probing
/// passes this by chance about once in 10^10 items.
pub const REACH: usize = 128;

pub struct Index<K> {
    /// Item number + 1, or 0 for an empty place. Empty, or a power of two long and at most half
    /// full.
    places: Vec<u32>,
    len: usize,
    ordered: Option<BTreeMap<K, u32>>,
}

impl<K: Ord + Clone> Index<K> {
    pub fn new() -> Index<K> {
        Index {
            places: Vec::new(),
            len: 0,
            ordered: None,
        }
    }

    /// An empty index with a table for `n` items, or nothing where there is no memory for that.
    pub(crate) fn with_room(n: usize) -> Option<Index<K>> {
        let len = (2 * n).next_power_of_two().max(16);
        let mut places = Vec::new();
        places.try_reserve_exact(len).ok()?;
        places.resize(len, 0);
        Some(Index { places, ..Index::new() })
    }

    /// The items put in, those whose key was taken away since included.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Whether one more item makes the table grow, which looks at every item.
    pub fn is_full(&self) -> bool {
        self.ordered.is_none() && 2 * (self.len + 1) > self.places.len()
    }

    /// The bytes of the table that `insert` makes if this is full, or 0.
    pub(crate) fn growth(&self) -> u64 {
        if self.is_full() {
            4 * (2 * self.places.len() as u64).max(16)
        } else {
            0
        }
    }

    /// The number of the item with this key. An item is taken away by giving it a key that is
    /// never looked for: it keeps its place until the next `rebuild`. `item` gives an item's hash and key.
    #[inline]
    pub fn find<'a>(&self, hash: u32, key: &K, item: impl Fn(u32) -> (u32, &'a K)) -> Option<u32>
    where
        K: 'a,
    {
        if self.places.is_empty() {
            // The map can still hold an item whose key was taken away.
            let n = *self.ordered.as_ref()?.get(key)?;
            return (item(n).1 == key).then_some(n);
        }
        let mask = self.places.len() - 1;
        for i in 0..=REACH {
            let n = self.places[(hash as usize + i) & mask];
            if n == 0 {
                return None;
            }
            let (h, k) = item(n - 1);
            if h == hash && k == key {
                return Some(n - 1);
            }
        }
        None
    }

    /// `find` that looks at the home place first and then at item `last`, the one that was last found further away.
    /// No item may have lost its key.
    #[inline]
    pub fn find_or_last<'a>(
        &self,
        hash: u32,
        key: &K,
        last: &Cell<u32>,
        item: impl Fn(u32) -> (u32, &'a K),
    ) -> Option<u32>
    where
        K: 'a,
    {
        if !self.places.is_empty() {
            let n = self.places[hash as usize & (self.places.len() - 1)];
            if n == 0 {
                return None;
            }
            for n in [n - 1, last.get()] {
                if item(n).1 == key {
                    return Some(n);
                }
            }
        }
        let found = self.find(hash, key, item);
        last.set(found.unwrap_or(last.get()));
        found
    }

    /// Add item `n`, whose key is not there. When the table `is_full`, every item still has the key
    /// it was put in with.
    pub fn insert<'a>(&mut self, n: u32, item: impl Fn(u32) -> (u32, &'a K) + Copy)
    where
        K: 'a,
    {
        self.len += 1;
        if let Some(m) = &mut self.ordered {
            m.insert(item(n).1.clone(), n);
            return;
        }
        if 2 * self.len > self.places.len() {
            let bigger = vec![0; (2 * self.places.len()).max(16)];
            let old = std::mem::replace(&mut self.places, bigger);
            // All together: one that does not fit takes the others with it.
            let all = old.iter().filter(|&&n| n != 0).map(|&n| n - 1).chain([n]);
            self.fill(all, item);
        } else if !self.put(n, item(n).0) {
            let old = std::mem::take(&mut self.places);
            let all = old.iter().filter(|&&n| n != 0).map(|&n| n - 1).chain([n]);
            self.ordered = Some(all.map(|n| (item(n).1.clone(), n)).collect());
        }
    }

    /// Start over with these items, whose keys all differ, and room for `spare` more.
    pub fn rebuild<'a>(
        &mut self,
        len: usize,
        items: impl Iterator<Item = u32> + Clone,
        spare: usize,
        item: impl Fn(u32) -> (u32, &'a K) + Copy,
    ) where
        K: 'a,
    {
        self.len = len;
        self.ordered = None;
        // Without the old table first: there may be no memory for both.
        self.places = Vec::new();
        self.places = vec![0; (2 * (self.len + spare)).next_power_of_two().max(16)];
        self.fill(items, item);
    }

    /// Put these `len` items, whose keys all differ, in an index from `with_room` that has room for them.
    pub(crate) fn put_all<'a>(
        &mut self,
        len: usize,
        items: impl Iterator<Item = u32> + Clone,
        item: impl Fn(u32) -> (u32, &'a K) + Copy,
    ) where
        K: 'a,
    {
        self.len = len;
        self.fill(items, item);
    }

    /// Put the items in empty `places`, or in an ordered map when one lands out of reach.
    fn fill<'a>(&mut self, items: impl Iterator<Item = u32> + Clone, item: impl Fn(u32) -> (u32, &'a K) + Copy)
    where
        K: 'a,
    {
        if !items.clone().all(|n| self.put(n, item(n).0)) {
            self.places = Vec::new();
            self.ordered = Some(items.map(|n| (item(n).1.clone(), n)).collect());
        }
    }

    /// False, with nothing changed, when every place in reach is taken.
    #[inline]
    fn put(&mut self, n: u32, hash: u32) -> bool {
        let mask = self.places.len() - 1;
        for i in 0..=REACH {
            let place = &mut self.places[(hash as usize + i) & mask];
            if *place == 0 {
                *place = n + 1;
                return true;
            }
        }
        false
    }
}

impl<K: Ord + Clone> Default for Index<K> {
    fn default() -> Self {
        Index::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Items are `(hash, key)`; every key is found, no other is, in the table and in the ordered
    /// map that colliding hashes turn it into.
    fn check(items: &[(u32, u32)], ordered: bool) {
        let item = |n: u32| (items[n as usize].0, &items[n as usize].1);
        let mut one_by_one = Index::new();
        for n in 0..items.len() as u32 {
            assert_eq!(one_by_one.find(item(n).0, item(n).1, item), None);
            one_by_one.insert(n, item);
        }
        let mut at_once = Index::new();
        at_once.rebuild(items.len(), 0..items.len() as u32, 0, item);
        for index in [&one_by_one, &at_once] {
            // Whatever item was found last, in reach or in the ordered map.
            let last = Cell::new(0);
            for n in (0..items.len() as u32).flat_map(|n| [n, n / 2, n]) {
                assert_eq!(index.find_or_last(item(n).0, item(n).1, &last, item), Some(n));
                assert_eq!(
                    index.find_or_last(item(n).0, &(*item(n).1 + 1_000_000), &last, item),
                    None
                );
            }
            assert_eq!(index.len(), items.len());
            assert_eq!(index.ordered.is_some(), ordered);
            for n in 0..items.len() as u32 {
                assert_eq!(index.find(item(n).0, item(n).1, item), Some(n));
                assert_eq!(index.find(item(n).0, &(*item(n).1 + 1_000_000), item), None);
            }
        }
    }

    #[test]
    fn spread_hashes_stay_in_the_table() {
        let items: Vec<_> = (0..5000).map(|n: u32| (n.wrapping_mul(0x9e37_79b9) >> 7, n)).collect();
        check(&items, false);
        check(&items[..1], false);
    }

    #[test]
    fn colliding_hashes_become_an_ordered_map() {
        // The same hash for all, then different hashes with one home at every size.
        check(&(0..3000).map(|n| (7, n)).collect::<Vec<_>>(), true);
        check(&(0..3000).map(|n| (n << 16, n)).collect::<Vec<_>>(), true);
        // Few enough to stay in reach.
        check(&(0..100).map(|n| (7, n)).collect::<Vec<_>>(), false);
    }

    #[test]
    fn an_item_whose_key_was_taken_away_is_not_found() {
        for spread in [0x9e37_79b9u32, 0] {
            const GONE: u32 = u32::MAX;
            let mut keys: Vec<u32> = (0..1000).collect();
            let hash = |k: u32| if k == GONE { 1 } else { k.wrapping_mul(spread) };
            let mut index = Index::new();
            index.rebuild(1000, 0..1000, 200, |n| (hash(keys[n as usize]), &keys[n as usize]));
            assert_eq!(index.ordered.is_some(), spread == 0);
            for k in 0..100 {
                let n = index.find(hash(k), &k, |n| (hash(keys[n as usize]), &keys[n as usize]));
                keys[n.expect("it is there") as usize] = GONE;
                let item = |n: u32| (hash(keys[n as usize]), &keys[n as usize]);
                assert_eq!(index.find(hash(k), &k, item), None);
                assert_eq!(index.find(hash(k + 1), &(k + 1), item), Some(k + 1));
                // The same key again, as a new item.
                keys.push(k);
                let item = |n: u32| (hash(keys[n as usize]), &keys[n as usize]);
                assert!(!index.is_full());
                index.insert(1000 + k, item);
                assert_eq!(index.find(hash(k), &k, item), Some(1000 + k));
            }
        }
    }

    #[test]
    fn a_long_run_does_not_slow_a_miss() {
        // Every place of a run is some item's own home, so the run is long but nothing is far.
        let items: Vec<_> = (0..4096).map(|n| (n, n)).collect();
        check(&items, false);
    }
}
