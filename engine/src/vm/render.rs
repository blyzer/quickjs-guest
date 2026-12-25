//! The completion value of a program, rendered like `JSON.stringify` (and `""`
//! for `undefined`): that is what the differential oracle prints.
//!
//! The text is written with the builder that `JSON.stringify` has, so it is paid for as it is there, counts as
//! memory while it grows, and ends the run in `OutOfMemory` or `StringTooLong` when it gets too long. What is
//! written differs: there is no `toJSON`, and a wrapper object is an object like any other.

use super::json::{Prep, Ser};
use super::object::{look_fuel, KeyKind};
use super::{Ex, Key, Vm, R};
use crate::arena::Handle;
use crate::budget::{Budget, Trap};
use crate::stack::JSON_VALUE;
use crate::value::{Class, Obj, Value};

const MAX_SHOW_DEPTH: usize = 1000;

impl Vm {
    /// The text for the value `v`, which is a root. Its bytes stay counted, outside the heap, until the caller
    /// gives them back.
    pub(super) fn render(&mut self, v: Value) -> R<String> {
        let mut st = Ser::new(self.atoms.length);
        let (roots, atoms) = (self.temp_roots.len(), self.key_mark());
        let mut r = self.render_value(v, &mut st, None).map(|_| String::new());
        self.temp_roots.truncate(roots);
        self.unroot_atoms(atoms);
        if r.is_ok() {
            // Three bytes for a unit are the most.
            self.make_room(3 * st.out.len as u64);
            r = st.out.finish_utf8(&mut self.heap).map_err(Ex::from);
        }
        st.out.release(&mut self.heap);
        r
    }

    /// Append `v`, with what comes before it as a member: whether it is the first one, and its key unless it
    /// is in an array. False, and nothing appended, when JSON would omit it (undefined, functions).
    ///
    /// This calls itself for each level of nesting: what does not need to stay on the stack meanwhile is in
    /// functions of its own, never inlined, as in `json.rs`.
    fn render_value(&mut self, v: Value, st: &mut Ser, member: Option<(bool, Option<Key>)>) -> R<bool> {
        self.heap.budget.charge(1)?;
        let in_array = matches!(member, Some((_, None)));
        let prep = match v {
            Value::Undefined | Value::Empty | Value::Symbol(_) if in_array => Prep::Null,
            Value::Undefined | Value::Empty | Value::Symbol(_) => return Ok(false),
            Value::Null => Prep::Null,
            Value::Bool(b) => Prep::Bool(b),
            Value::Number(n) => Prep::Num(n),
            Value::BigInt(_) => return Err(self.type_error("Do not know how to serialize a BigInt")),
            Value::String(s) => Prep::Str(s),
            Value::Object(_) if self.is_callable(v) && in_array => Prep::Null,
            Value::Object(_) if self.is_callable(v) => return Ok(false),
            Value::Object(h) => Prep::Object(h),
        };
        // What a getter gave is held by nothing else. On an error the caller drops the root.
        self.temp_roots.push(v);
        if let Some((first, key)) = member {
            self.json_member_head(st, first, key)?;
        }
        if let Prep::Object(h) = prep {
            // The search for `h` among the objects it is in.
            self.heap.budget.charge(Budget::copy_fuel(st.stack.len() as u64))?;
            if st.stack.contains(&h) {
                return Err(self.type_error("circular structure"));
            }
            if st.stack.len() >= MAX_SHOW_DEPTH {
                return Err(Ex::Trap(Trap::TooDeep));
            }
            self.deeper(JSON_VALUE, |vm| vm.render_object(h, st))?;
        } else {
            self.json_emit_primitive(st, prep)?;
        }
        self.temp_roots.pop();
        Ok(true)
    }

    fn render_object(&mut self, h: Handle<Obj>, st: &mut Ser) -> R<()> {
        let v = Value::Object(h);
        st.stack.push(h);
        if let Class::Array { .. } = self.heap.class(h) {
            self.json_push(st, 0x5b)?;
            let mut i = 0;
            while i < self.heap.array_length(h) {
                let e = self.get_obj(h, Key::Index(i), v)?;
                self.render_value(e, st, Some((i == 0, None)))?;
                i += 1;
            }
            self.json_push(st, 0x5d)?;
        } else {
            self.json_push(st, 0x7b)?;
            let atoms = self.key_mark();
            let keys = self.rendered_keys(h)?;
            let mut first = true;
            for (k, enumerable) in keys {
                if enumerable {
                    self.heap.budget.charge(look_fuel(k) - 1)?;
                    let pv = self.get_obj(h, k, v)?;
                    first &= !self.render_value(pv, st, Some((first, Some(k))))?;
                }
            }
            self.unroot_atoms(atoms);
            self.json_push(st, 0x7d)?;
        }
        st.stack.pop();
        Ok(())
    }

    #[inline(never)]
    fn rendered_keys(&mut self, h: Handle<Obj>) -> R<Vec<(Key, bool)>> {
        if !self.is_proxy(h) {
            return self.own_keys_of(h, KeyKind::Strings);
        }
        let keys = self.own_key_list(h, true, KeyKind::Strings)?;
        Ok(keys.into_iter().map(|k| (k, true)).collect())
    }
}
