//! `Map` and `Set`, and their iterators.
//!
//! A collection keeps its entries in insertion order in a `Vec`, with an open-addressing index
//! (`Coll::table`) over them. Hashing and probing use only the key's contents (a string's code
//! units, a number's bits, an object's arena index), so the layout, the memory charged and the
//! order of iteration are the same on every platform and in every run. The hash is fixed, so a script
//! can choose keys that collide; the search is therefore bounded, and an ordered index
//! (`Coll::ordered`), which no choice of keys slows down, takes over when an entry lands too far from
//! its place in the table.
//!
//! Deleting an entry leaves a tombstone (an `Empty` key) in place; the entries are compacted when
//! the index fills up. An iterator holds no position into the entries. It holds the sequence
//! number of the first entry it has not produced (every entry gets a larger one than all before
//! it), plus a hint that is used while the collection has not been compacted. So deleting,
//! adding, clearing and compacting while iterating all behave as the specification says, and no
//! iterator has to be tracked by its collection.

use super::array::same_value_zero;
use super::iter::{ENTRIES, KEYS, VALUES};
use super::realm::HIDDEN;
use super::{Argv, Key, NativeFn, Vm, R};
use crate::arena::{move_to_room, Handle};
use crate::budget::Budget;
use crate::heap::shrink_spare;
use crate::index::REACH;
use crate::shape::PropFlags;
use crate::value::{exact, Class, Coll, CollEntry, CollKey, Obj, Value, COLL_EMPTY, COLL_ORDERED_BYTES};

/// How many deleted entries an iterator passes over for one fuel.
const SKIP: usize = 8;

/// Where a walk over a collection is, which goes on whatever happens to the collection meanwhile. It begins with
/// `default()`: no entry is older than 0, so a wrong hint or epoch does no harm.
#[derive(Default)]
pub(super) struct Walk {
    next_seq: u64,
    hint: u32,
    epoch: u32,
}

const CONFIG: PropFlags = PropFlags(PropFlags::CONFIGURABLE);

fn mix(mut x: u64) -> u32 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^= x >> 33;
    x as u32
}

impl Vm {
    /// A key as a collection stores it: `-0` becomes `+0`.
    fn coll_key(v: Value) -> Value {
        match v {
            Value::Number(0.0) => Value::Number(0.0),
            _ => v,
        }
    }

    fn hash_key(&mut self, v: Value) -> R<u32> {
        let x: u64 = match v {
            Value::Undefined => 1,
            Value::Null => 2,
            Value::Bool(b) => 3 + u64::from(b),
            Value::Number(n) => {
                let n = if n.is_nan() { f64::NAN } else { n };
                n.to_bits() ^ 0x9e37_79b9_7f4a_7c15
            }
            Value::Symbol(a) => (u64::from(a.id()) << 8) | 5,
            Value::BigInt(b) => {
                // Equal values hash alike, whatever cell they are in.
                let limbs = self.heap.big(b).limbs();
                self.heap.budget.charge(Budget::copy_fuel(limbs as u64))?;
                let big = self.heap.big(b);
                let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ u64::from(big.is_neg());
                for l in big.mag_limbs() {
                    h ^= u64::from(*l);
                    h = h.wrapping_mul(0x0000_0100_0000_01b3);
                }
                h ^ 8
            }
            Value::Object(h) => (u64::from(h.index()) << 8) | 6,
            Value::String(s) => {
                let c = self.flat_in_room(s)?;
                self.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
                let mut h: u64 = 0xcbf2_9ce4_8422_2325;
                for i in 0..c.len() {
                    h ^= u64::from(c.unit(i));
                    h = h.wrapping_mul(0x0000_0100_0000_01b3);
                }
                h ^ 7
            }
            Value::Empty => 0,
        };
        Ok(mix(x))
    }

    /// The position in `entries` of the live entry whose key is `key`.
    fn coll_find(&mut self, h: Handle<Obj>, key: Value, hash: u32) -> R<Option<usize>> {
        let (mut probe, mut work) = (0usize, 0u32);
        loop {
            let (slot, ek, eh) = {
                let Class::Collection(c) = self.heap.class(h) else {
                    return Ok(None);
                };
                if c.table.is_empty() {
                    return self.coll_find_ordered(h, key);
                }
                let i = (hash as usize).wrapping_add(probe) & (c.table.len() - 1);
                let s = c.table[i];
                if s == COLL_EMPTY {
                    return Ok(None);
                }
                let e = &c.entries[s as usize];
                (s as usize, e.key, e.hash)
            };
            if eh == hash && !ek.is_empty() && same_value_zero(self, ek, key)? {
                return Ok(Some(slot));
            }
            probe += 1;
            if probe > REACH {
                return Ok(None);
            }
            // Hardly any key lies far from home, unless it was chosen to or was deleted and added again and again. If the
            // hashes are equal, which is as rare, the keys themselves were compared, which takes longer.
            work += if eh == hash && !ek.is_empty() { 3 } else { 1 };
            if work >= 8 {
                work -= 8;
                self.heap.budget.charge(1)?;
            }
        }
    }

    /// `key` as the ordered index has it.
    fn ordered_key(&mut self, key: Value) -> R<CollKey> {
        let k = match key {
            Value::Empty => CollKey::Word(0, 0),
            Value::Undefined => CollKey::Word(1, 0),
            Value::Null => CollKey::Word(2, 0),
            Value::Bool(b) => CollKey::Word(3, u64::from(b)),
            Value::Number(n) => CollKey::Word(4, if n.is_nan() { f64::NAN } else { n }.to_bits()),
            Value::Symbol(a) => CollKey::Word(5, u64::from(a.id())),
            // The handles of two live objects differ in the index, and a dead key has no entry.
            Value::Object(h) => CollKey::Word(6, u64::from(h.index())),
            Value::String(s) => CollKey::Text(self.flat_in_room(s)?),
            Value::BigInt(b) => {
                let limbs = self.heap.big(b).limbs();
                self.heap.budget.charge(Budget::copy_fuel(limbs as u64))?;
                let big = self.heap.big(b);
                CollKey::Big(big.is_neg(), big.mag_limbs().to_vec())
            }
        };
        self.heap.budget.charge(k.fuel())?;
        Ok(k)
    }

    /// `coll_find` in a collection without a table: an empty one, or one whose keys collide.
    #[cold]
    #[inline(never)]
    fn coll_find_ordered(&mut self, h: Handle<Obj>, key: Value) -> R<Option<usize>> {
        if !matches!(self.heap.class(h), Class::Collection(c) if c.ordered.is_some()) {
            return Ok(None);
        }
        let k = self.ordered_key(key)?;
        let Class::Collection(c) = self.heap.class(h) else {
            return Ok(None);
        };
        let at = c.ordered.as_ref().and_then(|o| o.map.get(&k)).map(|&i| i as usize);
        // The collector empties entries without a word to the index.
        Ok(at.filter(|&i| !c.entries[i].key.is_empty()))
    }

    /// Put the entry at position `i` into the ordered index.
    fn coll_order_entry(&mut self, h: Handle<Obj>, key: Value, i: usize) -> R<()> {
        let k = self.ordered_key(key)?;
        self.heap.alloc_charge(k.bytes())?;
        let bytes = k.bytes();
        let mut again = 0;
        if let Class::Collection(c) = self.heap.class_mut(h) {
            let o = c.ordered.get_or_insert_default();
            // The index of a dead object is given to a new one, which takes its place here too.
            match o.map.insert(k, i as u32) {
                Some(_) => again = bytes,
                None => o.bytes += bytes,
            }
        }
        self.heap.budget.release(again);
        Ok(())
    }

    /// Give up the table: an entry does not fit in it.
    #[cold]
    #[inline(never)]
    fn coll_order(&mut self, h: Handle<Obj>) -> R<()> {
        let Class::Collection(c) = self.heap.class_mut(h) else {
            return Ok(());
        };
        let before = c.bytes();
        c.table = Vec::new();
        c.ordered = Some(Default::default());
        let after = c.bytes();
        let entries = c.entries.len();
        self.heap.budget.release(before);
        // Less than was there, so it fits.
        self.heap.budget.force_reserve(after);
        self.coll_order_room(h);
        for i in 0..entries {
            let key = match self.heap.class(h) {
                Class::Collection(c) => c.entries[i].key,
                _ => Value::Empty,
            };
            if !key.is_empty() {
                self.coll_order_entry(h, key, i).inspect_err(|_| self.coll_cut(h, i))?;
            }
        }
        Ok(())
    }

    /// A stop came before the entries from `n` on were in the ordered index. Without it they could be listed and not
    /// found, so they go.
    #[cold]
    fn coll_cut(&mut self, h: Handle<Obj>, n: usize) {
        let Class::Collection(c) = self.heap.class_mut(h) else {
            return;
        };
        let before = c.bytes();
        c.live -= c.entries[n..].iter().filter(|e| !e.key.is_empty()).count() as u32;
        c.entries.truncate(n);
        shrink_spare(&mut c.entries);
        c.first = c.first.min(n as u32);
        c.epoch = c.epoch.wrapping_add(1);
        let after = c.bytes();
        self.heap.budget.release(before - after);
    }

    /// Room for the ordered index that `h` is about to get. Its newest entry may be all that holds its key.
    fn coll_order_room(&mut self, h: Handle<Obj>) {
        let Class::Collection(c) = self.heap.class(h) else {
            return;
        };
        let Some(&CollEntry { key, val, .. }) = c.entries.last() else {
            return;
        };
        let bytes = c.entries.iter().map(|e| self.ordered_bytes(e.key)).sum();
        self.room_to_take(&[Value::Object(h), key, val], bytes);
    }

    /// Add a new entry (the key is known to be absent), making room first.
    fn coll_insert(&mut self, h: Handle<Obj>, key: Value, val: Value, hash: u32) -> R<()> {
        let (elen, tlen, live, before) = {
            let Class::Collection(c) = self.heap.class(h) else {
                return Ok(());
            };
            let (elen, live) = (c.entries.len(), c.live as usize);
            // The ordered index never fills up; it goes when half the entries are deleted ones.
            if c.ordered.is_some() && elen < 2 * live + 8 {
                return self.coll_insert_ordered(h, key, val, hash);
            }
            (elen, c.table.len(), live, c.bytes())
        };
        let rebuild = (elen + 1) * 2 > tlen;
        let (new_elen, new_tlen) = if rebuild {
            (live, Coll::grown_table(live))
        } else {
            (elen, tlen)
        };
        let after = Coll::price(new_elen + 1, new_tlen);
        self.heap.grow_in(h, |budget, class| match class {
            Class::Collection(c) => budget.one_more(&mut c.entries),
            _ => Ok(()),
        })?;
        if rebuild {
            // Last, so that nothing else takes the block.
            self.heap.check_real(4 * new_tlen as u64)?;
        }
        if rebuild {
            self.heap.budget.charge(Budget::copy_fuel(elen as u64))?;
        }
        if after > before {
            self.heap.alloc_charge(after - before)?;
        } else {
            self.heap.budget.release(before - after);
        }
        let Class::Collection(c) = self.heap.class_mut(h) else {
            return Ok(());
        };
        let mut fits = true;
        if rebuild {
            let had_tombstones = c.entries.len() != c.live as usize;
            c.entries.retain(|e| !e.key.is_empty());
            // Room for the entries this index takes, and no more: only live ones are counted now.
            if c.entries.capacity() > new_tlen / 2 {
                move_to_room(&mut c.entries, new_tlen / 2);
            }
            c.first = 0;
            if had_tombstones {
                c.epoch = c.epoch.wrapping_add(1);
            }
            c.ordered = None;
            match Coll::table_for(c.entries.iter().map(|e| e.hash), new_tlen) {
                Some(table) => c.table = table,
                // Of the size that is counted, until `coll_order` drops it.
                None => {
                    fits = false;
                    c.table = vec![COLL_EMPTY; new_tlen];
                }
            }
        }
        fits = fits && Coll::place(&mut c.table, hash, c.entries.len() as u32);
        let seq = c.next_seq;
        c.next_seq += 1;
        c.entries.push(CollEntry { key, val, hash, seq });
        c.live += 1;
        if fits {
            Ok(())
        } else {
            self.coll_order(h)
        }
    }

    /// `coll_insert` in a collection with an ordered index.
    #[cold]
    #[inline(never)]
    fn coll_insert_ordered(&mut self, h: Handle<Obj>, key: Value, val: Value, hash: u32) -> R<()> {
        let n = match self.heap.class(h) {
            Class::Collection(c) => c.entries.len(),
            _ => 0,
        };
        self.heap.grow_in(h, |budget, class| match class {
            Class::Collection(c) => budget.one_more(&mut c.entries),
            _ => Ok(()),
        })?;
        self.heap.alloc_charge(Coll::price(n + 1, 0) - Coll::price(n, 0))?;
        let Class::Collection(c) = self.heap.class_mut(h) else {
            return Ok(());
        };
        let (seq, i) = (c.next_seq, c.entries.len());
        c.next_seq += 1;
        c.entries.push(CollEntry { key, val, hash, seq });
        c.live += 1;
        self.coll_order_entry(h, key, i).inspect_err(|_| self.coll_cut(h, i))
    }

    /// `Map.prototype.set` / `Set.prototype.add` on a checked receiver.
    pub(super) fn coll_put(&mut self, h: Handle<Obj>, key: Value, val: Value) -> R<()> {
        self.heap.budget.charge(2)?;
        let key = Vm::coll_key(key);
        let hash = self.hash_key(key)?;
        if let Some(i) = self.coll_find(h, key, hash)? {
            if let Class::Collection(c) = self.heap.class_mut(h) {
                c.entries[i].val = val;
            }
            return Ok(());
        }
        self.coll_room(h, key, val);
        self.coll_insert(h, key, val, hash)
    }

    /// Room for a new entry in `h`, if it takes much at once: the index has to grow, or the key goes into an ordered
    /// one. (A key can be a text that is put together in room of its own, so a collection here is nothing new
    /// to the callers.)
    fn coll_room(&mut self, h: Handle<Obj>, key: Value, val: Value) {
        let Class::Collection(c) = self.heap.class(h) else {
            return;
        };
        let (entries, live) = (c.entries.len(), c.live as usize);
        let bytes = if c.ordered.is_some() && entries < 2 * live + 8 {
            Coll::price(entries + 1, 0) - Coll::price(entries, 0) + self.ordered_bytes(key)
        } else if (entries + 1) * 2 > c.table.len() {
            Coll::price(live + 1, Coll::grown_table(live)).saturating_sub(c.bytes())
        } else {
            return;
        };
        self.room_to_take(&[Value::Object(h), key, val], bytes);
    }

    /// What `key` will cost in an ordered index: `CollKey::bytes`.
    fn ordered_bytes(&self, key: Value) -> u64 {
        match key {
            Value::BigInt(b) => COLL_ORDERED_BYTES + exact(self.heap.big(b).limbs(), 4),
            _ => COLL_ORDERED_BYTES,
        }
    }

    /// A new `Set` with the entries of the set `from`. The caller holds a root of `from`; the new one gets one in
    /// `temp_roots`.
    pub(super) fn set_copy(&mut self, from: Handle<Obj>) -> R<Handle<Obj>> {
        let (entries, live) = match self.heap.class(from) {
            Class::Collection(c) => (c.entries.len(), c.live as usize),
            _ => (0, 0),
        };
        let table = if live == 0 {
            0
        } else {
            (2 * live).max(8).next_power_of_two()
        };
        // Each entry is looked at, copied and put into the index.
        self.heap.budget.charge(entries as u64)?;
        let bytes = Coll::price(live, table);
        self.make_room(bytes);
        let proto = self.realm.set_proto;
        let to = self
            .heap
            .new_object_of(Some(proto), Class::Collection(Box::new(Coll::new(false))))?;
        self.temp_roots.push(Value::Object(to));
        if live == 0 {
            return Ok(to);
        }
        self.heap.alloc_charge(bytes - Coll::price(0, 0))?;
        // Room for the entries that the index takes, as `coll_insert` leaves it.
        let mut copy = Vec::with_capacity(table / 2);
        if let Class::Collection(c) = self.heap.class(from) {
            let kept = c.entries.iter().filter(|e| !e.key.is_empty());
            copy.extend(kept.zip(0..).map(|(e, seq)| CollEntry { seq, ..*e }));
        }
        let index = Coll::table_for(copy.iter().map(|e| e.hash), table);
        let fits = index.is_some();
        if let Class::Collection(c) = self.heap.class_mut(to) {
            c.live = copy.len() as u32;
            c.next_seq = copy.len() as u64;
            c.entries = copy;
            // Of the size that is counted, until `coll_order` drops it.
            c.table = index.unwrap_or_else(|| vec![COLL_EMPTY; table]);
        }
        if !fits {
            self.coll_order(to)?;
        }
        Ok(to)
    }

    pub(super) fn coll_get(&mut self, h: Handle<Obj>, key: Value) -> R<Option<Value>> {
        self.heap.budget.charge(2)?;
        let key = Vm::coll_key(key);
        let hash = self.hash_key(key)?;
        let Some(i) = self.coll_find(h, key, hash)? else {
            return Ok(None);
        };
        let Class::Collection(c) = self.heap.class(h) else {
            return Ok(None);
        };
        Ok(Some(c.entries[i].val))
    }

    pub(super) fn coll_delete(&mut self, h: Handle<Obj>, key: Value) -> R<bool> {
        self.heap.budget.charge(2)?;
        let key = Vm::coll_key(key);
        let hash = self.hash_key(key)?;
        let Some(i) = self.coll_find(h, key, hash)? else {
            return Ok(false);
        };
        let mut ordered = false;
        if let Class::Collection(c) = self.heap.class_mut(h) {
            c.entries[i].key = Value::Empty;
            c.entries[i].val = Value::Empty;
            c.live -= 1;
            if i == c.first as usize {
                c.first += 1;
            }
            ordered = c.ordered.is_some();
        }
        if ordered {
            self.coll_unorder(h, key)?;
        }
        Ok(true)
    }

    /// Take a deleted key out of the ordered index, which would keep its text alive.
    #[cold]
    #[inline(never)]
    fn coll_unorder(&mut self, h: Handle<Obj>, key: Value) -> R<()> {
        let k = self.ordered_key(key)?;
        if let Class::Collection(c) = self.heap.class_mut(h) {
            if let Some(o) = &mut c.ordered {
                if o.map.remove(&k).is_some() {
                    o.bytes -= k.bytes();
                    self.heap.budget.release(k.bytes());
                }
            }
        }
        Ok(())
    }

    fn coll_clear(&mut self, h: Handle<Obj>) {
        let Class::Collection(c) = self.heap.class_mut(h) else {
            return;
        };
        let bytes = c.bytes();
        c.entries = Vec::new();
        c.table = Vec::new();
        c.ordered = None;
        c.live = 0;
        c.first = 0;
        c.epoch = c.epoch.wrapping_add(1);
        let left = c.bytes();
        self.heap.budget.release(bytes - left);
    }

    /// The first live entry not older than `next_seq`: its position, key, value and sequence number.
    fn coll_next(
        &mut self,
        h: Handle<Obj>,
        next_seq: u64,
        hint: u32,
        epoch: u32,
    ) -> R<Option<(usize, Value, Value, u64)>> {
        let Class::Collection(c) = self.heap.class(h) else {
            return Ok(None);
        };
        let mut from = if c.epoch == epoch {
            hint as usize
        } else {
            c.entries.partition_point(|e| e.seq < next_seq)
        };
        // A walk for the oldest entry begins at the first that may be live, and what it passes over no
        // later one has to.
        from = from.max(c.first as usize);
        loop {
            let Class::Collection(c) = self.heap.class_mut(h) else {
                return Ok(None);
            };
            // Deleted entries stay in place, as many as there are live ones or more.
            let wanted = |e: &CollEntry| !e.key.is_empty() && e.seq >= next_seq;
            let found = c.entries.iter().skip(from).take(SKIP).position(wanted);
            let at = found.map_or(c.entries.len().min(from + SKIP), |i| from + i);
            if next_seq == 0 {
                c.first = at as u32;
            }
            if found.is_some() {
                let e = &c.entries[at];
                return Ok(Some((at, e.key, e.val, e.seq)));
            }
            if at == c.entries.len() {
                return Ok(None);
            }
            self.heap.budget.charge(1)?;
            from = at;
        }
    }

    /// The next entry of a walk over the live ones: its key and value.
    pub(super) fn coll_walk(&mut self, h: Handle<Obj>, at: &mut Walk) -> R<Option<(Value, Value)>> {
        self.heap.budget.charge(1)?;
        let Some((i, k, v, seq)) = self.coll_next(h, at.next_seq, at.hint, at.epoch)? else {
            return Ok(None);
        };
        *at = Walk {
            next_seq: seq + 1,
            hint: i as u32 + 1,
            epoch: self.coll_epoch(h),
        };
        Ok(Some((k, v)))
    }

    fn coll_epoch(&self, h: Handle<Obj>) -> u32 {
        match self.heap.class(h) {
            Class::Collection(c) => c.epoch,
            _ => 0,
        }
    }

    pub(super) fn this_coll(&mut self, this: Value, map: bool, method: &str) -> R<Handle<Obj>> {
        self.this_coll_of(this, map, false, method)
    }

    fn this_coll_of(&mut self, this: Value, map: bool, weak: bool, method: &str) -> R<Handle<Obj>> {
        if let Value::Object(h) = this {
            if let Class::Collection(c) = self.heap.class(h) {
                if c.map == map && c.weak == weak {
                    return Ok(h);
                }
            }
        }
        let what = self.describe(this);
        Err(self.type_error(&format!("Method {method} called on incompatible receiver {what}")))
    }

    fn make_coll_iter(&mut self, h: Handle<Obj>, kind: u8, map: bool) -> R<Value> {
        let epoch = self.coll_epoch(h);
        let proto = if map {
            self.realm.map_iter_proto
        } else {
            self.realm.set_iter_proto
        };
        let o = self.heap.new_object_of(
            Some(proto),
            Class::CollIter {
                target: Value::Object(h),
                next_seq: 0,
                hint: 0,
                epoch,
                kind,
                map,
            },
        )?;
        Ok(Value::Object(o))
    }

    pub(super) fn install_collections(&mut self) -> R<()> {
        let w = self.realm.sym;
        let species = Key::Atom(w.species);
        let tag = w.to_string_tag;

        // ---- Map -------------------------------------------------------------
        let mp = self.realm.map_proto;
        let map = self.constructor("Map", 0, map_ctor, mp)?;
        self.method(map, "groupBy", 2, map_group_by)?;
        self.getter(map, species, "[Symbol.species]", species_getter)?;
        for (name, len, f) in [
            ("get", 1, map_get as NativeFn),
            ("set", 2, map_set),
            ("has", 1, map_has),
            ("delete", 1, map_delete),
            ("getOrInsert", 2, map_get_or_insert),
            ("getOrInsertComputed", 2, map_get_or_insert_computed),
            ("clear", 0, map_clear),
            ("forEach", 1, map_for_each),
            ("keys", 0, map_keys),
            ("values", 0, map_values),
        ] {
            self.method(mp, name, len, f)?;
        }
        let entries = self.method(mp, "entries", 0, map_entries)?;
        self.heap.define(mp, w.iterator, Value::Object(entries), HIDDEN)?;
        let size = self.atoms_size()?;
        self.getter(mp, Key::Atom(size), "size", map_size)?;
        let t = self.new_str("Map")?;
        self.heap.define(mp, tag, t, CONFIG)?;

        // ---- Set -------------------------------------------------------------
        let sp = self.realm.set_proto;
        let set = self.constructor("Set", 0, set_ctor, sp)?;
        self.getter(set, species, "[Symbol.species]", species_getter)?;
        for (name, len, f) in [
            ("has", 1, set_has as NativeFn),
            ("add", 1, set_add),
            ("delete", 1, set_delete),
            ("clear", 0, set_clear),
            ("forEach", 1, set_for_each),
            ("entries", 0, set_entries),
        ] {
            self.method(sp, name, len, f)?;
        }
        self.install_set_methods(sp)?;
        let values = self.method(sp, "values", 0, set_values)?;
        let keys = self.heap.intern_permanent("keys")?;
        self.heap.define(sp, keys, Value::Object(values), HIDDEN)?;
        self.heap.define(sp, w.iterator, Value::Object(values), HIDDEN)?;
        let size = self.atoms_size()?;
        self.getter(sp, Key::Atom(size), "size", set_size)?;
        let t = self.new_str("Set")?;
        self.heap.define(sp, tag, t, CONFIG)?;

        // ---- WeakMap and WeakSet -----------------------------------------------
        let op = self.realm.object_proto;
        let wmp = self.heap.new_object(Some(op))?;
        self.constructor("WeakMap", 0, weak_map_ctor, wmp)?;
        for (name, len, f) in [
            ("delete", 1, weak_map_delete as NativeFn),
            ("get", 1, weak_map_get),
            ("set", 2, weak_map_set),
            ("has", 1, weak_map_has),
            ("getOrInsert", 2, weak_map_get_or_insert),
            ("getOrInsertComputed", 2, weak_map_get_or_insert_computed),
        ] {
            self.method(wmp, name, len, f)?;
        }
        let t = self.new_str("WeakMap")?;
        self.heap.define(wmp, tag, t, CONFIG)?;
        let wsp = self.heap.new_object(Some(op))?;
        self.constructor("WeakSet", 0, weak_set_ctor, wsp)?;
        for (name, len, f) in [
            ("delete", 1, weak_set_delete as NativeFn),
            ("has", 1, weak_set_has),
            ("add", 1, weak_set_add),
        ] {
            self.method(wsp, name, len, f)?;
        }
        let t = self.new_str("WeakSet")?;
        self.heap.define(wsp, tag, t, CONFIG)?;

        // ---- the iterators -----------------------------------------------------
        for (map, proto, name, f) in [
            (
                false,
                self.realm.set_iter_proto,
                "Set Iterator",
                set_iter_next as NativeFn,
            ),
            (true, self.realm.map_iter_proto, "Map Iterator", map_iter_next),
        ] {
            let next = self.method(proto, "next", 0, f)?;
            self.realm.coll_iter_next[usize::from(map)] = Value::Object(next);
            let t = self.new_str(name)?;
            self.heap.define(proto, tag, t, CONFIG)?;
        }
        Ok(())
    }

    fn atoms_size(&mut self) -> R<crate::atom::Atom> {
        Ok(self.heap.intern_permanent("size")?)
    }
}

fn species_getter(_: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(this)
}

/// About what one item of a list takes on its way into a new collection: a result of `next`, a pair, an entry.
pub(super) const ITEM_BYTES: u64 = 512;

/// `new Map(iterable)` / `new Set(iterable)`: adopt the object `new` made, then feed the
/// iterable through the (possibly overridden) `set` / `add`.
fn coll_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool, map: bool, weak: bool) -> R<Value> {
    let name = match (weak, map) {
        (false, true) => "Map",
        (false, false) => "Set",
        (true, true) => "WeakMap",
        (true, false) => "WeakSet",
    };
    let (true, Value::Object(o)) = (construct, this) else {
        return Err(vm.type_error(&format!("Constructor {name} requires 'new'")));
    };
    vm.heap
        .set_class_charged(o, Class::Collection(Box::new(Coll::with(map, weak))))?;
    let iterable = vm.arg(args, 0);
    if matches!(iterable, Value::Undefined | Value::Null) {
        return Ok(this);
    }
    let adder_name = vm.heap.intern_permanent(if map { "set" } else { "add" })?;
    let adder = vm.get_value(this, Key::Atom(adder_name))?;
    if !vm.is_callable(adder) {
        let what = vm.describe(adder);
        return Err(vm.type_error(&format!("{what} is not a function")));
    }
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(adder);
    let mut i = 0;
    let r = vm.iterate(iterable, |vm, item| {
        vm.room_each(i, ITEM_BYTES);
        i += 1;
        if !map {
            vm.call_value(adder, this, &[item])?;
            vm.room_after_growth(ITEM_BYTES);
            return Ok(());
        }
        let Value::Object(io) = item else {
            let what = vm.describe(item);
            return Err(vm.type_error(&format!("iterator value {what} is not an entry object")));
        };
        let k = vm.get_obj(io, Key::Index(0), item)?;
        let mark = vm.temp_roots.len();
        vm.temp_roots.push(k);
        let v = vm.get_obj(io, Key::Index(1), item);
        vm.temp_roots.truncate(mark);
        let v = v?;
        vm.temp_roots.push(k);
        vm.temp_roots.push(v);
        let r = vm.call_value(adder, this, &[k, v]);
        vm.temp_roots.truncate(mark);
        r?;
        vm.room_after_growth(ITEM_BYTES);
        Ok(())
    });
    vm.temp_roots.truncate(keep);
    r?;
    Ok(this)
}

fn map_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    coll_ctor(vm, this, args, construct, true, false)
}

fn set_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    coll_ctor(vm, this, args, construct, false, false)
}

/// `Map.groupBy(items, callback)`.
fn map_group_by(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let items = vm.arg(args, 0);
    let cb = vm.arg(args, 1);
    if matches!(items, Value::Undefined | Value::Null) {
        let what = vm.describe(items);
        return Err(vm.type_error(&format!("{what} is not iterable")));
    }
    if !vm.is_callable(cb) {
        let what = vm.describe(cb);
        return Err(vm.type_error(&format!("{what} is not a function")));
    }
    let proto = vm.realm.map_proto;
    let m = vm
        .heap
        .new_object_of(Some(proto), Class::Collection(Box::new(Coll::new(true))))?;
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(Value::Object(m));
    let mut k = 0f64;
    let r = vm.iterate(items, |vm, item| {
        vm.room_each(k as usize, ITEM_BYTES);
        let key = vm.call_value(cb, Value::Undefined, &[item, Value::Number(k)])?;
        k += 1.0;
        let mark = vm.temp_roots.len();
        vm.temp_roots.push(key);
        let group = match vm.coll_get(m, key)? {
            Some(Value::Object(g)) => g,
            _ => {
                let g = vm.new_array(Vec::new())?;
                vm.temp_roots.push(Value::Object(g));
                vm.coll_put(m, key, Value::Object(g))?;
                vm.room_after_growth(ITEM_BYTES);
                g
            }
        };
        let n = vm.heap.array_len(group);
        vm.heap.array_set(group, n, item)?;
        vm.temp_roots.truncate(mark);
        Ok(())
    });
    vm.temp_roots.truncate(keep);
    r?;
    Ok(Value::Object(m))
}

fn map_get(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, true, "Map.prototype.get")?;
    let key = vm.arg(args, 0);
    Ok(vm.coll_get(h, key)?.unwrap_or(Value::Undefined))
}

fn map_set(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, true, "Map.prototype.set")?;
    let (k, v) = (vm.arg(args, 0), vm.arg(args, 1));
    vm.coll_put(h, k, v)?;
    Ok(this)
}

/// `Map.prototype.getOrInsert(key, value)`.
fn map_get_or_insert(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, true, "Map.prototype.getOrInsert")?;
    let (key, v) = (vm.arg(args, 0), vm.arg(args, 1));
    if let Some(found) = vm.coll_get(h, key)? {
        return Ok(found);
    }
    vm.coll_put(h, key, v)?;
    Ok(v)
}

/// `Map.prototype.getOrInsertComputed(key, callback)`: the callback runs only for a missing key,
/// and what it returns replaces anything the callback itself stored under that key.
fn map_get_or_insert_computed(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, true, "Map.prototype.getOrInsertComputed")?;
    let (key, cb) = (vm.arg(args, 0), vm.arg(args, 1));
    if !vm.is_callable(cb) {
        let what = vm.describe(cb);
        return Err(vm.type_error(&format!("{what} is not a function")));
    }
    if let Some(found) = vm.coll_get(h, key)? {
        return Ok(found);
    }
    let key = Vm::coll_key(key);
    let v = vm.with_root(key, |vm| vm.call_value(cb, Value::Undefined, &[key]))?;
    vm.with_root(v, |vm| vm.coll_put(h, key, v))?;
    Ok(v)
}

fn map_has(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, true, "Map.prototype.has")?;
    let key = vm.arg(args, 0);
    Ok(Value::Bool(vm.coll_get(h, key)?.is_some()))
}

fn map_delete(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, true, "Map.prototype.delete")?;
    let key = vm.arg(args, 0);
    Ok(Value::Bool(vm.coll_delete(h, key)?))
}

fn map_clear(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, true, "Map.prototype.clear")?;
    vm.coll_clear(h);
    Ok(Value::Undefined)
}

fn map_size(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, true, "get Map.prototype.size")?;
    Ok(coll_size(vm, h))
}

fn set_size(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, false, "get Set.prototype.size")?;
    Ok(coll_size(vm, h))
}

fn coll_size(vm: &Vm, h: Handle<Obj>) -> Value {
    match vm.heap.class(h) {
        Class::Collection(c) => Value::Number(f64::from(c.live)),
        _ => Value::Number(0.0),
    }
}

fn coll_for_each(vm: &mut Vm, this: Value, args: Argv, map: bool, name: &str) -> R<Value> {
    let h = vm.this_coll(this, map, name)?;
    let cb = vm.arg(args, 0);
    if !vm.is_callable(cb) {
        let what = vm.describe(cb);
        return Err(vm.type_error(&format!("{what} is not a function")));
    }
    let this_arg = vm.arg(args, 1);
    let mut at = Walk::default();
    loop {
        let Some((k, v)) = vm.coll_walk(h, &mut at)? else {
            return Ok(Value::Undefined);
        };
        let (a, b) = if map { (v, k) } else { (k, k) };
        let mark = vm.temp_roots.len();
        vm.temp_roots.push(a);
        vm.temp_roots.push(b);
        let r = vm.call_value(cb, this_arg, &[a, b, this]);
        vm.temp_roots.truncate(mark);
        r?;
    }
}

fn map_for_each(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    coll_for_each(vm, this, args, true, "Map.prototype.forEach")
}

fn set_for_each(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    coll_for_each(vm, this, args, false, "Set.prototype.forEach")
}

fn map_keys(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, true, "Map.prototype.keys")?;
    vm.make_coll_iter(h, KEYS, true)
}

fn map_values(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, true, "Map.prototype.values")?;
    vm.make_coll_iter(h, VALUES, true)
}

fn map_entries(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, true, "Map.prototype.entries")?;
    vm.make_coll_iter(h, ENTRIES, true)
}

fn set_has(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, false, "Set.prototype.has")?;
    let key = vm.arg(args, 0);
    Ok(Value::Bool(vm.coll_get(h, key)?.is_some()))
}

fn set_add(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, false, "Set.prototype.add")?;
    let k = vm.arg(args, 0);
    vm.coll_put(h, k, Value::Undefined)?;
    Ok(this)
}

fn set_delete(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, false, "Set.prototype.delete")?;
    let key = vm.arg(args, 0);
    Ok(Value::Bool(vm.coll_delete(h, key)?))
}

fn set_clear(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, false, "Set.prototype.clear")?;
    vm.coll_clear(h);
    Ok(Value::Undefined)
}

fn set_values(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, false, "Set.prototype.values")?;
    vm.make_coll_iter(h, VALUES, false)
}

fn set_entries(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll(this, false, "Set.prototype.entries")?;
    vm.make_coll_iter(h, ENTRIES, false)
}

fn coll_iter_next(vm: &mut Vm, this: Value, map: bool) -> R<Value> {
    let which = if map { "Map" } else { "Set" };
    let state = match this {
        Value::Object(it) => match vm.heap.class(it) {
            Class::CollIter {
                target,
                next_seq,
                hint,
                epoch,
                kind,
                map: m,
            } if *m == map => Some((it, *target, *next_seq, *hint, *epoch, *kind)),
            _ => None,
        },
        _ => None,
    };
    let Some((it, target, next_seq, hint, epoch, kind)) = state else {
        return Err(vm.type_error(&format!(
            "next method called on an incompatible receiver (not a {which} Iterator)"
        )));
    };
    let at = Walk { next_seq, hint, epoch };
    match coll_iter_step(vm, it, target, at, kind, map)? {
        Some(out) => vm.with_root(out, |vm| vm.iter_result(out, false)),
        None => vm.iter_result(Value::Undefined, true),
    }
}

/// The next value of the iterator `it`, whose state the other arguments are.
fn coll_iter_step(vm: &mut Vm, it: Handle<Obj>, target: Value, mut at: Walk, kind: u8, map: bool) -> R<Option<Value>> {
    let Value::Object(h) = target else {
        return Ok(None);
    };
    let Some((k, v)) = vm.coll_walk(h, &mut at)? else {
        if let Class::CollIter { target, .. } = vm.heap.class_mut(it) {
            *target = Value::Undefined;
        }
        return Ok(None);
    };
    if let Class::CollIter {
        next_seq, hint, epoch, ..
    } = vm.heap.class_mut(it)
    {
        *next_seq = at.next_seq;
        *hint = at.hint;
        *epoch = at.epoch;
    }
    Ok(Some(match (kind, map) {
        (KEYS, _) => k,
        (VALUES, true) => v,
        (VALUES, false) => k,
        (_, true) => vm.with_root(k, |vm| {
            vm.with_root(v, |vm| Ok(Value::Object(vm.new_array(vec![k, v])?)))
        })?,
        (_, false) => vm.with_root(k, |vm| Ok(Value::Object(vm.new_array(vec![k, k])?)))?,
    }))
}

/// `IteratorStepValue` of the `Map` or `Set` iterator `it` with its own `next`, without the object that `next`
/// would make for each value.
pub(super) fn coll_iter_value(vm: &mut Vm, it: Handle<Obj>) -> R<Option<Value>> {
    let Class::CollIter {
        target,
        next_seq,
        hint,
        epoch,
        kind,
        map,
    } = vm.heap.class(it)
    else {
        return Ok(None);
    };
    let (target, kind, map) = (*target, *kind, *map);
    let at = Walk {
        next_seq: *next_seq,
        hint: *hint,
        epoch: *epoch,
    };
    coll_iter_step(vm, it, target, at, kind, map)
}

fn map_iter_next(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    coll_iter_next(vm, this, true)
}

fn set_iter_next(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    coll_iter_next(vm, this, false)
}

// ---- WeakMap and WeakSet ---------------------------------------------------------------
//
// The same tables as `Map` and `Set`, without size, iteration or `forEach`. The collector treats
// an entry as a reference to its value only while its key is reachable, and drops the entry when
// the key is not (`Heap::collect`). A non-registered symbol can be a key too; it is held strongly.

fn weak_map_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    coll_ctor(vm, this, args, construct, true, true)
}

fn weak_set_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    coll_ctor(vm, this, args, construct, false, true)
}

impl Vm {
    /// `CanBeHeldWeakly`: an object, or a symbol that is not in the global registry.
    pub(super) fn held_weakly(&self, v: Value) -> bool {
        match v {
            Value::Object(_) => true,
            Value::Symbol(a) => !self.symbol_registry.contains(a),
            _ => false,
        }
    }
}

fn weak_map_get(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll_of(this, true, true, "WeakMap.prototype.get")?;
    let key = vm.arg(args, 0);
    if !vm.held_weakly(key) {
        return Ok(Value::Undefined);
    }
    Ok(vm.coll_get(h, key)?.unwrap_or(Value::Undefined))
}

fn weak_map_set(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll_of(this, true, true, "WeakMap.prototype.set")?;
    let (k, v) = (vm.arg(args, 0), vm.arg(args, 1));
    if !vm.held_weakly(k) {
        let what = vm.describe(k);
        return Err(vm.type_error(&format!("invalid value used as weak map key: {what}")));
    }
    vm.coll_put(h, k, v)?;
    Ok(this)
}

/// `WeakMap.prototype.getOrInsert(key, value)`: as for `Map`, with a key that must be held weakly.
fn weak_map_get_or_insert(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll_of(this, true, true, "WeakMap.prototype.getOrInsert")?;
    let (key, v) = (vm.arg(args, 0), vm.arg(args, 1));
    if !vm.held_weakly(key) {
        let what = vm.describe(key);
        return Err(vm.type_error(&format!("invalid value used as weak map key: {what}")));
    }
    if let Some(found) = vm.coll_get(h, key)? {
        return Ok(found);
    }
    vm.coll_put(h, key, v)?;
    Ok(v)
}

/// `WeakMap.prototype.getOrInsertComputed(key, callback)`: the key is checked before the callback.
fn weak_map_get_or_insert_computed(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll_of(this, true, true, "WeakMap.prototype.getOrInsertComputed")?;
    let (key, cb) = (vm.arg(args, 0), vm.arg(args, 1));
    if !vm.held_weakly(key) {
        let what = vm.describe(key);
        return Err(vm.type_error(&format!("invalid value used as weak map key: {what}")));
    }
    if !vm.is_callable(cb) {
        let what = vm.describe(cb);
        return Err(vm.type_error(&format!("{what} is not a function")));
    }
    if let Some(found) = vm.coll_get(h, key)? {
        return Ok(found);
    }
    let v = vm.with_root(key, |vm| vm.call_value(cb, Value::Undefined, &[key]))?;
    vm.with_root(v, |vm| vm.coll_put(h, key, v))?;
    Ok(v)
}

fn weak_map_has(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll_of(this, true, true, "WeakMap.prototype.has")?;
    let key = vm.arg(args, 0);
    if !vm.held_weakly(key) {
        return Ok(Value::Bool(false));
    }
    Ok(Value::Bool(vm.coll_get(h, key)?.is_some()))
}

fn weak_map_delete(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll_of(this, true, true, "WeakMap.prototype.delete")?;
    let key = vm.arg(args, 0);
    if !vm.held_weakly(key) {
        return Ok(Value::Bool(false));
    }
    Ok(Value::Bool(vm.coll_delete(h, key)?))
}

fn weak_set_add(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll_of(this, false, true, "WeakSet.prototype.add")?;
    let k = vm.arg(args, 0);
    if !vm.held_weakly(k) {
        let what = vm.describe(k);
        return Err(vm.type_error(&format!("invalid value used in weak set: {what}")));
    }
    vm.coll_put(h, k, Value::Undefined)?;
    Ok(this)
}

fn weak_set_has(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll_of(this, false, true, "WeakSet.prototype.has")?;
    let key = vm.arg(args, 0);
    if !vm.held_weakly(key) {
        return Ok(Value::Bool(false));
    }
    Ok(Value::Bool(vm.coll_get(h, key)?.is_some()))
}

fn weak_set_delete(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_coll_of(this, false, true, "WeakSet.prototype.delete")?;
    let key = vm.arg(args, 0);
    if !vm.held_weakly(key) {
        return Ok(Value::Bool(false));
    }
    Ok(Value::Bool(vm.coll_delete(h, key)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vm() -> Vm {
        Vm::new(Budget::new(u64::MAX, 1 << 30)).unwrap_or_else(|_| panic!("a machine"))
    }

    fn unwrap<T>(r: R<T>) -> T {
        r.unwrap_or_else(|_| panic!("no limit is near"))
    }

    fn coll(vm: &mut Vm, weak: bool) -> Handle<Obj> {
        let h = vm
            .heap
            .new_object_of(None, Class::Collection(Box::new(Coll::with(true, weak))));
        h.expect("a collection")
    }

    fn state(vm: &Vm, h: Handle<Obj>) -> &Coll {
        match vm.heap.class(h) {
            Class::Collection(c) => c,
            _ => panic!("a collection"),
        }
    }

    /// `n` keys with one home place in every table of up to 512 places, which has room for 256.
    fn colliding(vm: &mut Vm, n: usize, make: impl Fn(&mut Vm, u32) -> Value) -> Vec<Value> {
        let mut out = Vec::new();
        for i in 0.. {
            let v = make(vm, i);
            if unwrap(vm.hash_key(v)) & 511 == 7 {
                out.push(v);
                if out.len() == n {
                    break;
                }
            }
        }
        out
    }

    fn number(_: &mut Vm, i: u32) -> Value {
        Value::Number(f64::from(i) + 0.5)
    }

    fn text(vm: &mut Vm, i: u32) -> Value {
        unwrap(vm.new_str(&format!("a key of some length {i}")))
    }

    fn big(vm: &mut Vm, i: u32) -> Value {
        let b = crate::bigint::Big::from_f64(f64::from(i) * 2f64.powi(100)).expect("an integer");
        unwrap(vm.make_big(b))
    }

    fn object(vm: &mut Vm, _: u32) -> Value {
        Value::Object(vm.heap.new_object(None).expect("an object"))
    }

    fn check(vm: &mut Vm, h: Handle<Obj>, model: &[(Value, f64)], absent: &[Value]) {
        assert_eq!(vm.heap.recount(), vm.heap.budget.mem_used());
        assert_eq!(state(vm, h).live as usize, model.len());
        let (mut seq, mut at) = (0, 0);
        while let Some((_, k, v, s)) = unwrap(vm.coll_next(h, seq, 0, 0)) {
            assert!(unwrap(vm.strict_equals(k, model[at].0)), "the order of insertion");
            assert!(matches!(v, Value::Number(n) if n == model[at].1));
            (seq, at) = (s + 1, at + 1);
        }
        assert_eq!(at, model.len());
        for &(k, n) in model {
            assert!(matches!(unwrap(vm.coll_get(h, k)), Some(Value::Number(m)) if m == n));
        }
        for &k in absent {
            assert!(unwrap(vm.coll_get(h, k)).is_none());
        }
    }

    #[test]
    fn keys_that_collide_behave_like_any_others() {
        for make in [number, text, big, object] {
            let vm = &mut vm();
            let keys = colliding(vm, 200, make);
            let h = coll(vm, false);
            let mut model: Vec<(Value, f64)> = Vec::new();
            for (i, &k) in keys.iter().enumerate() {
                unwrap(vm.coll_put(h, k, Value::Number(i as f64)));
                model.push((k, i as f64));
                // The table does while every key is in reach.
                assert_eq!(state(vm, h).ordered.is_some(), i > REACH);
            }
            check(vm, h, &model, &[Value::Number(0.25), Value::Undefined]);
            // Every other key goes, and comes back with another value.
            for i in (0..200).step_by(2) {
                assert!(unwrap(vm.coll_delete(h, keys[i])));
                assert!(!unwrap(vm.coll_delete(h, keys[i])));
            }
            let gone: Vec<Value> = keys.iter().step_by(2).copied().collect();
            model.retain(|(_, n)| *n as usize % 2 == 1);
            check(vm, h, &model, &gone);
            for &k in &gone {
                unwrap(vm.coll_put(h, k, Value::Number(-1.0)));
                model.push((k, -1.0));
            }
            check(vm, h, &model, &[]);
            // Few enough left, and a new key: the table is back.
            for (k, _) in model.drain(40..) {
                assert!(unwrap(vm.coll_delete(h, k)));
            }
            unwrap(vm.coll_put(h, Value::Null, Value::Number(5.0)));
            model.push((Value::Null, 5.0));
            assert!(state(vm, h).ordered.is_none());
            check(vm, h, &model, &keys[..1]);
            vm.coll_clear(h);
            check(vm, h, &[], &keys);
        }
    }

    #[test]
    fn a_weak_map_whose_keys_collide_drops_the_dead_ones() {
        let vm = &mut vm();
        let keys = colliding(vm, 200, object);
        let h = coll(vm, true);
        for &k in &keys {
            unwrap(vm.coll_put(h, k, Value::Number(1.0)));
        }
        assert!(state(vm, h).ordered.is_some());
        vm.temp_roots.push(Value::Object(h));
        vm.temp_roots.extend_from_slice(&keys[..50]);
        vm.collect();
        assert_eq!(state(vm, h).live, 50);
        assert_eq!(vm.heap.recount(), vm.heap.budget.mem_used());
        for (i, &k) in keys.iter().enumerate().take(50) {
            assert!(unwrap(vm.coll_get(h, k)).is_some(), "key {i}");
        }
        // The new objects get the places of the dead ones.
        let fresh: Vec<Value> = (0..5000).map(|i| object(vm, i)).collect();
        assert!(fresh.iter().all(|&k| unwrap(vm.coll_get(h, k)).is_none()));
        for &k in &fresh {
            unwrap(vm.coll_put(h, k, Value::Number(2.0)));
        }
        assert_eq!(state(vm, h).live, 5050);
        assert_eq!(vm.heap.recount(), vm.heap.budget.mem_used());
        for (k, n) in keys[..50]
            .iter()
            .map(|k| (k, 1.0))
            .chain(fresh.iter().map(|k| (k, 2.0)))
        {
            assert!(matches!(unwrap(vm.coll_get(h, *k)), Some(Value::Number(m)) if m == n));
        }
    }
}
