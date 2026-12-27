//! `Set.prototype.union`, `intersection`, `difference`, `symmetricDifference`, `isSubsetOf`, `isSupersetOf` and
//! `isDisjointFrom`.
//!
//! Each takes any object with a `size`, a `has` and a `keys` (a "set record"), so script can run at every step and
//! change the receiver. The walks go on then as the specification's do (`collection.rs`), and the new set is out of
//! reach until it is returned. A loop here can go through many values with no instruction between them, where the
//! interpreter would collect, so it asks for room itself.

use super::collection::{coll_iter_value, Walk};
use super::{Argv, Key, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::value::{Class, Coll, Obj, Value};

/// About what one value takes on its way: what `next` or `has` makes, and an entry in the new set.
const EACH_BYTES: u64 = 256;

/// `GetSetRecord(other)`: its parts are roots in `temp_roots`.
struct SetRecord {
    object: Value,
    size: f64,
    has: Value,
    keys: Value,
}

/// The iterator of a set record's keys, and its `next`. Both are roots in `temp_roots`.
struct Keys {
    it: Value,
    next: Value,
    /// It is a `Set` or `Map` iterator with its own `next`.
    direct: Option<Handle<Obj>>,
}

/// Add `v` to a new set.
fn add(vm: &mut Vm, set: Handle<Obj>, v: Value) -> R<()> {
    vm.heap.budget.charge(1)?;
    vm.coll_put(set, v, Value::Undefined)
}

impl Vm {
    pub(super) fn install_set_methods(&mut self, proto: Handle<Obj>) -> R<()> {
        for (name, f) in [
            ("union", union as NativeFn),
            ("intersection", intersection),
            ("difference", difference),
            ("symmetricDifference", symmetric_difference),
            ("isSubsetOf", is_subset_of),
            ("isSupersetOf", is_superset_of),
            ("isDisjointFrom", is_disjoint_from),
        ] {
            self.method(proto, name, 1, f)?;
        }
        Ok(())
    }

    /// Run a method: `f` gets the receiver and the set record of the argument. What it pushes on `temp_roots`
    /// goes when it is done.
    fn set_method(
        &mut self,
        this: Value,
        args: Argv,
        name: &str,
        f: impl FnOnce(&mut Vm, Handle<Obj>, SetRecord) -> R<Value>,
    ) -> R<Value> {
        let own = self.this_coll(this, false, name)?;
        let other = self.arg(args, 0);
        let keep = self.temp_roots.len();
        let r = self.set_record(other).and_then(|other| f(self, own, other));
        self.temp_roots.truncate(keep);
        r
    }

    fn set_record(&mut self, object: Value) -> R<SetRecord> {
        let Value::Object(h) = object else {
            let what = self.describe(object);
            return Err(self.type_error(&format!("{what} is not a set or an object like one")));
        };
        let size = self.heap.intern_permanent("size")?;
        let size = self.get_obj(h, Key::Atom(size), object)?;
        let size = self.to_number(size)?;
        if size.is_nan() {
            return Err(self.type_error("the size of the other set is not a number"));
        }
        let size = size.trunc();
        if size < 0.0 {
            return Err(self.range_error("the size of the other set is negative"));
        }
        let mut method = |name: &str| {
            let atom = self.heap.intern_permanent(name)?;
            let f = self.get_obj(h, Key::Atom(atom), object)?;
            if !self.is_callable(f) {
                let what = self.describe(f);
                return Err(self.type_error(&format!("the {name} of the other set is {what} and not a function")));
            }
            self.temp_roots.push(f);
            Ok(f)
        };
        let (has, keys) = (method("has")?, method("keys")?);
        Ok(SetRecord {
            object,
            size,
            has,
            keys,
        })
    }

    /// Whether the other set says that it has `v`, which the caller need not hold.
    fn other_has(&mut self, other: &SetRecord, v: Value) -> R<bool> {
        let r = self.call_value(other.has, other.object, &[v])?;
        Ok(self.to_boolean(r))
    }

    fn keys_of(&mut self, other: &SetRecord) -> R<Keys> {
        let it = self.call_value(other.keys, other.object, &[])?;
        let Value::Object(h) = it else {
            return Err(self.type_error("the keys method of the other set did not return an object"));
        };
        self.temp_roots.push(it);
        let next = self.get_obj(h, Key::Atom(self.atoms.next), it)?;
        self.temp_roots.push(next);
        let direct = match (self.heap.class(h), next) {
            (Class::CollIter { map, .. }, Value::Object(n)) => {
                matches!(self.realm.coll_iter_next[usize::from(*map)], Value::Object(own) if own == n)
            }
            _ => false,
        };
        Ok(Keys {
            it,
            next,
            direct: direct.then_some(h),
        })
    }

    /// Give `f` every key, until it returns false. It runs no script, and its key is a root meanwhile. True if
    /// it never did.
    fn each_key(&mut self, keys: &Keys, mut f: impl FnMut(&mut Vm, Value) -> R<bool>) -> R<bool> {
        let keep = self.temp_roots.len();
        for i in 0.. {
            self.room_after_growth(EACH_BYTES);
            self.room_each(i, EACH_BYTES);
            let v = match keys.direct {
                Some(it) => coll_iter_value(self, it)?,
                None => self.iterator_step(keys.it, keys.next)?,
            };
            let Some(v) = v else { break };
            self.temp_roots.push(v);
            let more = f(self, v)?;
            self.temp_roots.truncate(keep);
            if !more {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Whether the other set's `has` answers `want` to every value of `own`.
    fn each_own_is(&mut self, own: Handle<Obj>, other: &SetRecord, want: bool) -> R<bool> {
        let mut at = Walk::default();
        for i in 0.. {
            let Some(v) = self.next_in(own, &mut at, i)? else { break };
            if self.other_has(other, v)? != want {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The value of turn `i` of a walk over `set`, with room for what the turn makes. The value of the turn
    /// before is no longer needed.
    fn next_in(&mut self, set: Handle<Obj>, at: &mut Walk, i: usize) -> R<Option<Value>> {
        self.room_after_growth(EACH_BYTES);
        self.room_each(i, EACH_BYTES);
        Ok(self.coll_walk(set, at)?.map(|(v, _)| v))
    }

    fn new_set(&mut self) -> R<Handle<Obj>> {
        let proto = self.realm.set_proto;
        let set = Class::Collection(Box::new(Coll::new(false)));
        let set = self.heap.new_object_of(Some(proto), set)?;
        self.temp_roots.push(Value::Object(set));
        Ok(set)
    }

    fn set_size(&self, h: Handle<Obj>) -> f64 {
        match self.heap.class(h) {
            Class::Collection(c) => f64::from(c.live),
            _ => 0.0,
        }
    }

    /// A set that values were taken out of, without the places of many of them.
    fn set_without_gaps(&mut self, set: Handle<Obj>) -> R<Value> {
        let sparse = match self.heap.class(set) {
            Class::Collection(c) => c.entries.len() > 2 * c.live as usize + 8,
            _ => false,
        };
        Ok(Value::Object(if sparse { self.set_copy(set)? } else { set }))
    }
}

fn union(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    vm.set_method(this, args, "Set.prototype.union", |vm, own, other| {
        let keys = vm.keys_of(&other)?;
        let out = vm.set_copy(own)?;
        vm.each_key(&keys, |vm, v| add(vm, out, v).map(|()| true))?;
        Ok(Value::Object(out))
    })
}

fn intersection(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    vm.set_method(this, args, "Set.prototype.intersection", |vm, own, other| {
        let out = vm.new_set()?;
        if vm.set_size(own) <= other.size {
            let mut at = Walk::default();
            for i in 0.. {
                let Some(v) = vm.next_in(own, &mut at, i)? else { break };
                // `has` can take the value out of the receiver, which then holds it no more.
                vm.with_root(v, |vm| {
                    if vm.other_has(&other, v)? {
                        add(vm, out, v)?;
                    }
                    Ok(())
                })?;
            }
        } else {
            let keys = vm.keys_of(&other)?;
            vm.each_key(&keys, |vm, v| {
                if vm.coll_get(own, v)?.is_some() {
                    add(vm, out, v)?;
                }
                Ok(true)
            })?;
        }
        Ok(Value::Object(out))
    })
}

fn difference(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    vm.set_method(this, args, "Set.prototype.difference", |vm, own, other| {
        let by_has = vm.set_size(own) <= other.size;
        let out = vm.set_copy(own)?;
        if by_has {
            // Over the copy, so what `has` does to the receiver changes nothing.
            let mut at = Walk::default();
            for i in 0.. {
                let Some(v) = vm.next_in(out, &mut at, i)? else { break };
                if vm.other_has(&other, v)? {
                    vm.coll_delete(out, v)?;
                }
            }
        } else {
            let keys = vm.keys_of(&other)?;
            vm.each_key(&keys, |vm, v| vm.coll_delete(out, v).map(|_| true))?;
        }
        vm.set_without_gaps(out)
    })
}

fn symmetric_difference(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    vm.set_method(this, args, "Set.prototype.symmetricDifference", |vm, own, other| {
        let keys = vm.keys_of(&other)?;
        let out = vm.set_copy(own)?;
        vm.each_key(&keys, |vm, v| {
            // The receiver as it is now: a value that it has is never added, even the second time.
            if vm.coll_get(own, v)?.is_some() {
                vm.coll_delete(out, v)?;
            } else {
                add(vm, out, v)?;
            }
            Ok(true)
        })?;
        vm.set_without_gaps(out)
    })
}

fn is_subset_of(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    vm.set_method(this, args, "Set.prototype.isSubsetOf", |vm, own, other| {
        Ok(Value::Bool(
            vm.set_size(own) <= other.size && vm.each_own_is(own, &other, true)?,
        ))
    })
}

fn is_superset_of(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    vm.set_method(this, args, "Set.prototype.isSupersetOf", |vm, own, other| {
        if vm.set_size(own) < other.size {
            return Ok(Value::Bool(false));
        }
        vm.keys_are(own, &other, true)
    })
}

fn is_disjoint_from(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    vm.set_method(this, args, "Set.prototype.isDisjointFrom", |vm, own, other| {
        if vm.set_size(own) <= other.size {
            return Ok(Value::Bool(vm.each_own_is(own, &other, false)?));
        }
        vm.keys_are(own, &other, false)
    })
}

impl Vm {
    /// Whether each key of the other set is in `own` (`want`), or none is. The first other one ends the iterator.
    fn keys_are(&mut self, own: Handle<Obj>, other: &SetRecord, want: bool) -> R<Value> {
        let keys = self.keys_of(other)?;
        let all = self.each_key(&keys, |vm, v| Ok(vm.coll_get(own, v)?.is_some() == want))?;
        if !all {
            self.iterator_close(keys.it)?;
        }
        Ok(Value::Bool(all))
    }
}
