//! What destructuring needs at run time. Array patterns keep their iterator, its `next` and a
//! "done" flag in three local slots of the frame; the compiler wraps the whole pattern in a
//! handler that closes the iterator unless it finished. The flag follows `IteratorStep`: it is
//! set before `next` is called, so an error from `next` itself (or from reading the result) leaves
//! the iterator marked done and it is not closed, while an error from storing a value or running a
//! default leaves it open and it is.

use super::{Ex, Key, Vm, R};
use crate::value::Value;

impl Vm {
    fn frame_base(&self) -> usize {
        self.frames.last().expect("a frame").base
    }

    fn slot(&self, s: u32) -> Value {
        self.stack[self.frame_base() + s as usize]
    }

    fn set_slot(&mut self, s: u32, v: Value) {
        let at = self.frame_base() + s as usize;
        self.stack[at] = v;
    }

    fn is_done(&self, dn: u32) -> bool {
        matches!(self.slot(dn), Value::Bool(true))
    }

    /// The iterator's next value, or `undefined` once it is done.
    pub(super) fn d_step(&mut self, it: u32, nx: u32, dn: u32) -> R<Value> {
        if self.is_done(dn) {
            return Ok(Value::Undefined);
        }
        self.set_slot(dn, Value::Bool(true));
        let (iter, next) = (self.slot(it), self.slot(nx));
        match self.iterator_step(iter, next)? {
            Some(v) => {
                self.set_slot(dn, Value::Bool(false));
                Ok(v)
            }
            None => Ok(Value::Undefined),
        }
    }

    /// A new array of everything the iterator has left.
    pub(super) fn d_rest(&mut self, it: u32, nx: u32, dn: u32) -> R<Value> {
        let arr = self.new_array(Vec::new())?;
        let av = Value::Object(arr);
        // The array is not on any stack yet: keep it alive while `next` runs script.
        self.with_root(av, |vm| {
            while !vm.is_done(dn) {
                vm.set_slot(dn, Value::Bool(true));
                let (iter, next) = (vm.slot(it), vm.slot(nx));
                match vm.iterator_step(iter, next)? {
                    Some(v) => {
                        vm.set_slot(dn, Value::Bool(false));
                        let n = vm.heap.array_len(arr);
                        vm.heap.array_set(arr, n, v).map_err(Ex::from)?;
                    }
                    None => break,
                }
            }
            Ok(())
        })?;
        Ok(av)
    }

    /// Close the iterator after a normal end of the pattern, unless it ran out.
    #[inline(never)]
    pub(super) fn d_close(&mut self, it: u32, dn: u32) -> R<()> {
        if self.is_done(dn) {
            return Ok(());
        }
        self.set_slot(dn, Value::Bool(true));
        let iter = self.slot(it);
        self.iterator_close(iter)
    }

    /// An exception is passing through the pattern: close the iterator unless it ran out.
    #[inline(never)]
    pub(super) fn d_abort(&mut self, it: u32, dn: u32, exc: Value) -> R<()> {
        if self.is_done(dn) {
            return Ok(());
        }
        self.set_slot(dn, Value::Bool(true));
        let iter = self.slot(it);
        self.iterator_close_throw(iter, exc)
    }

    /// `{...rest}` of an object pattern: the own enumerable properties of `from` that the
    /// pattern did not name.
    pub(super) fn obj_rest(&mut self, from: Value, excluded: &[Value]) -> R<Value> {
        let mut keys: Vec<Key> = Vec::with_capacity(excluded.len());
        for k in excluded {
            keys.push(self.to_key_once(*k)?);
        }
        let mark = self.root_keys(&keys);
        let out = match self.heap.new_object(Some(self.realm.object_proto)) {
            Ok(o) => o,
            Err(t) => {
                self.unroot_atoms(mark);
                return Err(t.into());
            }
        };
        let r = self.with_root(Value::Object(out), |vm| vm.copy_data_properties(out, from, &keys));
        self.unroot_atoms(mark);
        r?;
        Ok(Value::Object(out))
    }
}
