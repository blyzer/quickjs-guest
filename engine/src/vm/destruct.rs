//! What destructuring needs at run time. Array patterns keep their iterator, its `next` and a
//! "done" flag in three local slots of the frame; the compiler wraps the whole pattern in a
//! handler that closes the iterator unless it finished. The flag follows `IteratorStep`: it is
//! set before `next` is called, so an error from `next` itself (or from reading the result) leaves
//! the iterator marked done and it is not closed, while an error from storing a value or running a
//! default leaves it open and it is.

use super::array::MADE_BYTES;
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
        let v = self.iterator_step_inline(iter, next)?;
        Ok(self.d_stepped(dn, v))
    }

    /// The end of a `DStep`: what the iterator gave, with the done flag set to match.
    pub(super) fn d_stepped(&mut self, dn: u32, v: Option<Value>) -> Value {
        match v {
            Some(v) => {
                self.set_slot(dn, Value::Bool(false));
                v
            }
            None => Value::Undefined,
        }
    }

    /// Append everything the iterator has left to the array on top of the stack. The op runs again
    /// after every value a generator gives (`gen_deliver`), and goes on from there.
    pub(super) fn d_rest(&mut self, it: u32, nx: u32, dn: u32) -> R<()> {
        while !self.is_done(dn) {
            self.room_to_append(0);
            self.set_slot(dn, Value::Bool(true));
            let (iter, next) = (self.slot(it), self.slot(nx));
            let v = self.iterator_step_inline(iter, next)?;
            self.d_rest_stepped(dn, v)?;
        }
        Ok(())
    }

    /// One value of a `DRest`, or the end of the iterator.
    pub(super) fn d_rest_stepped(&mut self, dn: u32, v: Option<Value>) -> R<()> {
        if let Some(v) = v {
            self.set_slot(dn, Value::Bool(false));
            self.append_at(0, v)?;
        }
        Ok(())
    }

    /// Now and then ask for the room of the next values of an array on the stack (see `append_at`). All else is there too.
    #[inline]
    fn room_to_append(&mut self, above: usize) {
        if let Value::Object(arr) = self.stack[self.stack.len() - 1 - above] {
            self.room_each(self.heap.array_len(arr), MADE_BYTES);
        }
    }

    /// Append `v` to the array that has `above` values above it on the stack.
    pub(super) fn append_at(&mut self, above: usize, v: Value) -> R<()> {
        let Value::Object(arr) = self.stack[self.stack.len() - 1 - above] else {
            unreachable!("an array")
        };
        let n = self.heap.array_len(arr);
        self.heap.array_set(arr, n, v).map_err(Ex::from)
    }

    /// The `ArraySpread` op, `array iterator next -> array`: append everything the iterator yields.
    /// Like `d_rest`, it runs again after every value a generator gives.
    pub(super) fn array_spread(&mut self) -> R<()> {
        loop {
            self.room_to_append(2);
            let n = self.stack.len();
            let (it, next) = (self.stack[n - 2], self.stack[n - 1]);
            let v = self.iterator_step_inline(it, next)?;
            if !self.array_spread_stepped(v)? {
                return Ok(());
            }
        }
    }

    /// One value of an `ArraySpread`, or its end; true when there may be more.
    pub(super) fn array_spread_stepped(&mut self, v: Option<Value>) -> R<bool> {
        match v {
            Some(v) => self.append_at(2, v).map(|()| true),
            None => {
                self.stack.truncate(self.stack.len() - 2);
                Ok(false)
            }
        }
    }

    /// Close the iterator after a normal end of the pattern, unless it ran out.
    #[inline(never)]
    pub(super) fn d_close(&mut self, it: u32, dn: u32) -> R<()> {
        if self.is_done(dn) {
            return Ok(());
        }
        self.set_slot(dn, Value::Bool(true));
        let iter = self.slot(it);
        self.iterator_close_in(iter, true)
    }

    /// An exception is passing through the pattern: close the iterator unless it ran out.
    #[inline(never)]
    pub(super) fn d_abort(&mut self, it: u32, dn: u32, exc: Value) -> R<()> {
        if self.is_done(dn) {
            return Ok(());
        }
        self.set_slot(dn, Value::Bool(true));
        let iter = self.slot(it);
        self.iterator_close_throw_in(iter, exc, true)
    }

    /// `{...rest}` of an object pattern: the own enumerable properties of `from` that the
    /// pattern did not name.
    pub(super) fn obj_rest(&mut self, from: Value, excluded: &[Value]) -> R<Value> {
        let mark = self.key_mark();
        let r = (|| {
            let mut keys: Vec<Key> = Vec::with_capacity(excluded.len());
            for k in excluded {
                let k = self.to_key_once(*k)?;
                self.keep_key(k)?;
                keys.push(k);
            }
            let out = self.heap.new_object(Some(self.realm.object_proto))?;
            self.with_root(Value::Object(out), |vm| vm.copy_data_properties(out, from, &keys))?;
            Ok(Value::Object(out))
        })();
        self.unroot_atoms(mark);
        r
    }
}
