//! `Map` and `Set`, and their iterators.
//!
//! A collection keeps its entries in insertion order in a `Vec`, with an open-addressing index
//! (`Coll::table`) over them. Hashing and probing use only the key's contents (a string's code
//! units, a number's bits, an object's arena index), so the layout, the memory charged and the
//! order of iteration are the same on every platform and in every run.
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
use crate::arena::Handle;
use crate::budget::Budget;
use crate::shape::PropFlags;
use crate::value::{Class, Coll, CollEntry, Obj, Value, COLL_EMPTY, COLL_ENTRY_BYTES, COLL_SLOT_BYTES};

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
                let c = self.heap.flat(s)?;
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
        let mut probe = 0usize;
        loop {
            let (slot, ek, eh) = {
                let Class::Collection(c) = self.heap.class(h) else {
                    return Ok(None);
                };
                if c.table.is_empty() {
                    return Ok(None);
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
        }
    }

    /// Add a new entry (the key is known to be absent), making room first.
    fn coll_insert(&mut self, h: Handle<Obj>, key: Value, val: Value, hash: u32) -> R<()> {
        let (elen, tlen, live) = {
            let Class::Collection(c) = self.heap.class(h) else {
                return Ok(());
            };
            (c.entries.len(), c.table.len(), c.live as usize)
        };
        let rebuild = (elen + 1) * 2 > tlen;
        let (new_elen, new_tlen) = if rebuild {
            (live, (4 * (live + 1)).max(8).next_power_of_two())
        } else {
            (elen, tlen)
        };
        let before = COLL_ENTRY_BYTES * elen as u64 + COLL_SLOT_BYTES * tlen as u64;
        let after = COLL_ENTRY_BYTES * (new_elen as u64 + 1) + COLL_SLOT_BYTES * new_tlen as u64;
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
        if rebuild {
            let had_tombstones = c.entries.len() != c.live as usize;
            c.entries.retain(|e| !e.key.is_empty());
            // Room for the entries this index takes, and no more: only live ones are counted now.
            c.entries.shrink_to(new_tlen / 2);
            if had_tombstones {
                c.epoch = c.epoch.wrapping_add(1);
            }
            c.table.clear();
            c.table.shrink_to(new_tlen);
            c.table.resize(new_tlen, COLL_EMPTY);
            let mask = new_tlen - 1;
            for (i, e) in c.entries.iter().enumerate() {
                let mut at = e.hash as usize & mask;
                while c.table[at] != COLL_EMPTY {
                    at = (at + 1) & mask;
                }
                c.table[at] = i as u32;
            }
        }
        let mask = c.table.len() - 1;
        let mut at = hash as usize & mask;
        while c.table[at] != COLL_EMPTY {
            at = (at + 1) & mask;
        }
        c.table[at] = c.entries.len() as u32;
        let seq = c.next_seq;
        c.next_seq += 1;
        c.entries.push(CollEntry { key, val, hash, seq });
        c.live += 1;
        Ok(())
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
        self.coll_insert(h, key, val, hash)
    }

    fn coll_get(&mut self, h: Handle<Obj>, key: Value) -> R<Option<Value>> {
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

    fn coll_delete(&mut self, h: Handle<Obj>, key: Value) -> R<bool> {
        self.heap.budget.charge(2)?;
        let key = Vm::coll_key(key);
        let hash = self.hash_key(key)?;
        let Some(i) = self.coll_find(h, key, hash)? else {
            return Ok(false);
        };
        if let Class::Collection(c) = self.heap.class_mut(h) {
            c.entries[i].key = Value::Empty;
            c.entries[i].val = Value::Empty;
            c.live -= 1;
        }
        Ok(true)
    }

    fn coll_clear(&mut self, h: Handle<Obj>) {
        let Class::Collection(c) = self.heap.class_mut(h) else {
            return;
        };
        let bytes = COLL_ENTRY_BYTES * c.entries.len() as u64 + COLL_SLOT_BYTES * c.table.len() as u64;
        c.entries = Vec::new();
        c.table = Vec::new();
        c.live = 0;
        c.epoch = c.epoch.wrapping_add(1);
        self.heap.budget.release(bytes);
    }

    /// The first live entry not older than `next_seq`: its position, key, value and sequence number.
    fn coll_next(&self, h: Handle<Obj>, next_seq: u64, hint: u32, epoch: u32) -> Option<(usize, Value, Value, u64)> {
        let Class::Collection(c) = self.heap.class(h) else {
            return None;
        };
        let mut i = if c.epoch == epoch {
            hint as usize
        } else {
            c.entries.partition_point(|e| e.seq < next_seq)
        };
        while i < c.entries.len() {
            let e = &c.entries[i];
            if !e.key.is_empty() && e.seq >= next_seq {
                return Some((i, e.key, e.val, e.seq));
            }
            i += 1;
        }
        None
    }

    fn coll_epoch(&self, h: Handle<Obj>) -> u32 {
        match self.heap.class(h) {
            Class::Collection(c) => c.epoch,
            _ => 0,
        }
    }

    fn this_coll(&mut self, this: Value, map: bool, method: &str) -> R<Handle<Obj>> {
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
        for (proto, name, f) in [
            (self.realm.map_iter_proto, "Map Iterator", map_iter_next as NativeFn),
            (self.realm.set_iter_proto, "Set Iterator", set_iter_next),
        ] {
            self.method(proto, "next", 0, f)?;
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
    vm.heap.set_class(o, Class::Collection(Box::new(Coll::with(map, weak))));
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
    let r = vm.iterate(iterable, |vm, item| {
        if !map {
            vm.call_value(adder, this, &[item])?;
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
        r.map(|_| ())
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
    let (mut next_seq, mut hint, mut epoch) = (0u64, 0u32, vm.coll_epoch(h));
    loop {
        vm.heap.budget.charge(1)?;
        let Some((i, k, v, seq)) = vm.coll_next(h, next_seq, hint, epoch) else {
            return Ok(Value::Undefined);
        };
        epoch = vm.coll_epoch(h);
        next_seq = seq + 1;
        hint = i as u32 + 1;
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
    let Value::Object(h) = target else {
        return vm.iter_result(Value::Undefined, true);
    };
    vm.heap.budget.charge(1)?;
    let Some((i, k, v, seq)) = vm.coll_next(h, next_seq, hint, epoch) else {
        if let Class::CollIter { target, .. } = vm.heap.class_mut(it) {
            *target = Value::Undefined;
        }
        return vm.iter_result(Value::Undefined, true);
    };
    let new_epoch = vm.coll_epoch(h);
    if let Class::CollIter {
        next_seq, hint, epoch, ..
    } = vm.heap.class_mut(it)
    {
        *next_seq = seq + 1;
        *hint = i as u32 + 1;
        *epoch = new_epoch;
    }
    let out = match (kind, map) {
        (KEYS, _) => k,
        (VALUES, true) => v,
        (VALUES, false) => k,
        (_, true) => vm.with_root(k, |vm| {
            vm.with_root(v, |vm| Ok(Value::Object(vm.new_array(vec![k, v])?)))
        })?,
        (_, false) => vm.with_root(k, |vm| Ok(Value::Object(vm.new_array(vec![k, k])?)))?,
    };
    vm.with_root(out, |vm| vm.iter_result(out, false))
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
            Value::Symbol(a) => !self.symbol_registry.contains(&a),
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
