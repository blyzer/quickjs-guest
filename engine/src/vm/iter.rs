//! The iterator protocol (`GetIterator`, `IteratorStep`, `IteratorClose`), the array and
//! string iterators, and `%IteratorPrototype%`.

use super::array::{get_i, len_of};
use super::realm::HIDDEN;
use super::{Argv, Ex, Key, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Value};

pub(super) const KEYS: u8 = 0;
pub(super) const VALUES: u8 = 1;
pub(super) const ENTRIES: u8 = 2;
pub(super) const STRING: u8 = 3;
/// Iterator helper objects (`map`, `take`, ...) and the wrapper `Iterator.from` makes. Their
/// `target` is a state array (`iter_helpers.rs`), not an iterated object.
pub(super) const HELPER: u8 = 4;
pub(super) const WRAP: u8 = 5;

const CONFIG: PropFlags = PropFlags(PropFlags::CONFIGURABLE);

impl Vm {
    /// `{ value, done }`.
    pub(super) fn iter_result(&mut self, value: Value, done: bool) -> R<Value> {
        let o = self.heap.new_object(Some(self.realm.object_proto))?;
        let (v, d) = (self.atoms.value, self.atoms.done);
        self.heap.define(o, v, value, PropFlags::DEFAULT)?;
        self.heap.define(o, d, Value::Bool(done), PropFlags::DEFAULT)?;
        Ok(Value::Object(o))
    }

    /// `GetIterator(v, sync)`: the iterator and its `next` method.
    #[inline(never)]
    pub(crate) fn get_iterator(&mut self, v: Value) -> R<(Value, Value)> {
        let key = Key::Atom(self.realm.sym.iterator);
        let method = match v {
            Value::Undefined | Value::Null => Value::Undefined,
            _ => self.get_value(v, key)?,
        };
        self.get_iterator_with(v, method)
    }

    /// `GetIteratorFromMethod`: call `method` on `v` and read the result's `next`.
    pub(crate) fn get_iterator_with(&mut self, v: Value, method: Value) -> R<(Value, Value)> {
        if !self.is_callable(method) {
            let what = self.describe(v);
            return Err(self.type_error(&format!("{what} is not iterable")));
        }
        let it = self.call_value(method, v, &[])?;
        if !matches!(it, Value::Object(_)) {
            return Err(self.type_error("result of the Symbol.iterator method is not an object"));
        }
        let next = self.with_root(it, |vm| vm.get_value(it, Key::Atom(vm.atoms.next)))?;
        Ok((it, next))
    }

    /// `IteratorStep` + `IteratorValue`: the next value, or None when the iterator is done.
    pub(crate) fn iterator_step(&mut self, it: Value, next: Value) -> R<Option<Value>> {
        let r = self.call_iter_method(next, it, &[], false)?;
        self.iter_result_value(r)
    }

    /// `iterator_step` for an op of the interpreter loop: a generator is resumed on the frame
    /// stack (`Ex::Switch`), and its result comes back through `gen_deliver`.
    pub(super) fn iterator_step_inline(&mut self, it: Value, next: Value) -> R<Option<Value>> {
        let r = self.call_iter_method(next, it, &[], true)?;
        self.iter_result_value(r)
    }

    /// What the iterator result `r` holds: its value, or None when it says the iterator is done.
    pub(super) fn iter_result_value(&mut self, r: Value) -> R<Option<Value>> {
        let Value::Object(ro) = r else {
            let what = self.describe(r);
            return Err(self.type_error(&format!("iterator result {what} is not an object")));
        };
        self.with_root(r, |vm| {
            let done = vm.get_obj(ro, Key::Atom(vm.atoms.done), r)?;
            if vm.to_boolean(done) {
                return Ok(None);
            }
            Ok(Some(vm.get_obj(ro, Key::Atom(vm.atoms.value), r)?))
        })
    }

    /// `IteratorClose` after a normal completion: call `return`, which must give an object.
    pub(crate) fn iterator_close(&mut self, it: Value) -> R<()> {
        self.iterator_close_in(it, false)
    }

    /// `iterator_close`. `inline` says an op of the interpreter loop runs it with nothing left to
    /// do after it, so a generator's `return` can run on the frame stack (`Ex::Switch`): it always
    /// gives an object.
    pub(super) fn iterator_close_in(&mut self, it: Value, inline: bool) -> R<()> {
        let ret = self.with_root(it, |vm| vm.get_value(it, Key::Atom(vm.atoms.ret)))?;
        if matches!(ret, Value::Undefined | Value::Null) {
            return Ok(());
        }
        if !self.is_callable(ret) {
            let what = self.describe(ret);
            return Err(self.type_error(&format!("{what} is not a function")));
        }
        let r = self.with_root(it, |vm| vm.call_iter_method(ret, it, &[], inline))?;
        if !matches!(r, Value::Object(_)) {
            return Err(self.type_error("iterator return result is not an object"));
        }
        Ok(())
    }

    /// `IteratorClose` while an exception is propagating: errors from `return` are dropped.
    pub(crate) fn iterator_close_throw(&mut self, it: Value, exc: Value) -> R<()> {
        self.iterator_close_throw_in(it, exc, false)
    }

    /// `iterator_close_throw`, with `inline` as in `iterator_close_in`. The op that asks keeps
    /// `exc` on its stack.
    pub(super) fn iterator_close_throw_in(&mut self, it: Value, exc: Value, inline: bool) -> R<()> {
        let keep = self.temp_roots.len();
        self.temp_roots.push(exc);
        let r = (|| {
            let ret = self.with_root(it, |vm| vm.get_value(it, Key::Atom(vm.atoms.ret)))?;
            if matches!(ret, Value::Undefined | Value::Null) {
                return Ok(());
            }
            self.with_root(it, |vm| vm.call_iter_method(ret, it, &[], inline))
                .map(|_| ())
        })();
        self.temp_roots.truncate(keep);
        match r {
            // Only a trap (fuel, memory, depth) or an unsupported feature outranks the exception.
            // A switch is no error: the close goes on in the generator's frame.
            Err(e @ (Ex::Trap(_) | Ex::Unsupported(_) | Ex::Switch)) => Err(e),
            _ => Ok(()),
        }
    }

    /// Run `f` on every value `iterable` yields, closing the iterator if `f` fails.
    pub(crate) fn iterate(&mut self, iterable: Value, f: impl FnMut(&mut Vm, Value) -> R<()>) -> R<()> {
        let (it, next) = self.get_iterator(iterable)?;
        self.iterate_from(it, next, f)
    }

    /// `iterate` over an iterator already obtained.
    pub(crate) fn iterate_from(&mut self, it: Value, next: Value, mut f: impl FnMut(&mut Vm, Value) -> R<()>) -> R<()> {
        let keep = self.temp_roots.len();
        self.temp_roots.push(it);
        self.temp_roots.push(next);
        let r = (|| loop {
            let Some(v) = self.iterator_step(it, next)? else {
                return Ok(());
            };
            let vk = self.temp_roots.len();
            self.temp_roots.push(v);
            let r = f(self, v);
            self.temp_roots.truncate(vk);
            if let Err(e) = r {
                if let Ex::Throw(exc) = e {
                    self.iterator_close_throw(it, exc)?;
                }
                return Err(e);
            }
        })();
        self.temp_roots.truncate(keep);
        r
    }

    pub(super) fn install_iterators(&mut self) -> R<()> {
        let w = self.realm.sym;
        let ip = self.realm.iterator_proto;
        let me = self.native("[Symbol.iterator]", 0, iterator_self, false)?;
        self.heap.define(ip, w.iterator, Value::Object(me), HIDDEN)?;
        for (proto, tag, f) in [
            (
                self.realm.array_iter_proto,
                "Array Iterator",
                array_iter_next as NativeFn,
            ),
            (self.realm.string_iter_proto, "String Iterator", string_iter_next),
        ] {
            self.method(proto, "next", 0, f)?;
            let t = self.new_str(tag)?;
            self.heap.define(proto, w.to_string_tag, t, CONFIG)?;
        }
        let ap = self.realm.array_proto;
        self.method(ap, "keys", 0, array_keys)?;
        self.method(ap, "entries", 0, array_entries)?;
        let values = self.method(ap, "values", 0, array_values)?;
        self.heap.define(ap, w.iterator, Value::Object(values), HIDDEN)?;
        self.realm.array_values = Value::Object(values);
        let sp = self.realm.string_proto;
        let si = self.native("[Symbol.iterator]", 0, string_iterator, false)?;
        self.heap.define(sp, w.iterator, Value::Object(si), HIDDEN)?;
        Ok(())
    }

    pub(super) fn make_iter(&mut self, proto: Handle<Obj>, target: Value, kind: u8) -> R<Value> {
        let o = self
            .heap
            .new_object_of(Some(proto), Class::Iter { target, pos: 0, kind })?;
        Ok(Value::Object(o))
    }
}

fn iterator_self(_: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(this)
}

fn array_iter(vm: &mut Vm, this: Value, kind: u8) -> R<Value> {
    let o = vm.to_object(this)?;
    let proto = vm.realm.array_iter_proto;
    vm.make_iter(proto, Value::Object(o), kind)
}

fn array_keys(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    array_iter(vm, this, KEYS)
}

fn array_values(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    array_iter(vm, this, VALUES)
}

fn array_entries(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    array_iter(vm, this, ENTRIES)
}

fn string_iterator(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    if matches!(this, Value::Undefined | Value::Null) {
        return Err(vm.type_error("String.prototype[Symbol.iterator] called on null or undefined"));
    }
    let s = vm.to_string(this)?;
    let proto = vm.realm.string_iter_proto;
    vm.make_iter(proto, Value::String(s), STRING)
}

/// The iterator behind `this`, checked to be of the wanted family.
fn iter_state(vm: &mut Vm, this: Value, string: bool) -> R<(Handle<Obj>, Value, u32, u8)> {
    if let Value::Object(h) = this {
        if let Class::Iter { target, pos, kind } = vm.heap.class(h) {
            if (*kind == STRING) == string && *kind <= STRING {
                return Ok((h, *target, *pos, *kind));
            }
        }
    }
    let what = if string { "String" } else { "Array" };
    Err(vm.type_error(&format!(
        "next method called on an incompatible receiver (not a {what} Iterator)"
    )))
}

fn array_iter_next(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let (h, target, pos, kind) = iter_state(vm, this, false)?;
    let Value::Object(o) = target else {
        return vm.iter_result(Value::Undefined, true);
    };
    // A getter can run this iterator to its end, and then it lets go of the target.
    vm.with_root(target, |vm| array_iter_step(vm, h, o, pos, kind))
}

fn array_iter_step(vm: &mut Vm, h: Handle<Obj>, o: Handle<Obj>, pos: u32, kind: u8) -> R<Value> {
    let len = match vm.ta_of(o) {
        Some(t) => {
            if t.oob {
                return Err(vm.type_error("the typed array is detached or out of bounds"));
            }
            t.len as f64
        }
        None => len_of(vm, o)?,
    };
    if f64::from(pos) >= len {
        set_iter(vm, h, Value::Undefined, pos);
        return vm.iter_result(Value::Undefined, true);
    }
    set_iter(vm, h, Value::Object(o), pos + 1);
    let index = Value::Number(f64::from(pos));
    let v = match kind {
        KEYS => index,
        VALUES => get_i(vm, o, f64::from(pos))?,
        _ => {
            let e = get_i(vm, o, f64::from(pos))?;
            vm.with_root(e, |vm| Ok(Value::Object(vm.new_array(vec![index, e])?)))?
        }
    };
    vm.with_root(v, |vm| vm.iter_result(v, false))
}

fn string_iter_next(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let (h, target, pos, _) = iter_state(vm, this, true)?;
    let Value::String(s) = target else {
        return vm.iter_result(Value::Undefined, true);
    };
    let c = vm.flat_in_room(s)?;
    let at = pos as usize;
    if at >= c.len() {
        set_iter(vm, h, Value::Undefined, pos);
        return vm.iter_result(Value::Undefined, true);
    }
    let first = c.unit(at);
    let take = if (0xD800..0xDC00).contains(&first) && at + 1 < c.len() && (0xDC00..0xE000).contains(&c.unit(at + 1)) {
        2
    } else {
        1
    };
    set_iter(vm, h, target, pos + take as u32);
    let piece = vm.heap.new_str(c.slice(at, at + take))?;
    vm.with_root(Value::String(piece), |vm| vm.iter_result(Value::String(piece), false))
}

fn set_iter(vm: &mut Vm, h: Handle<Obj>, target: Value, pos: u32) {
    if let Class::Iter { target: t, pos: p, .. } = vm.heap.class_mut(h) {
        *t = target;
        *p = pos;
    }
}
