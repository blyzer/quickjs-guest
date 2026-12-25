//! The runtime steps of a `with` statement (`Op::With`): an object environment record. The compiler
//! side is the lookup in `compile_eval.rs`. Each step asks the object in the order the specification
//! gives, which a `Proxy` can see.

use super::code::*;
use super::{Key, Vm, R};
use crate::arena::Handle;
use crate::atom::Atom;
use crate::value::{Obj, Value};

impl Vm {
    /// The object stays on the stack while it is asked: it may be held by nothing else.
    pub(super) fn with_step(&mut self, name: Atom, kind: u8) -> R<()> {
        let key = Key::Atom(name);
        let n = self.stack.len();
        if kind == WITH_TO_OBJECT {
            let o = self.to_object(self.stack[n - 1])?;
            self.stack[n - 1] = Value::Object(o);
            return Ok(());
        }
        let below = if matches!(kind, WITH_SET | WITH_SET_STRICT) {
            2
        } else {
            1
        };
        let Value::Object(object) = self.stack[n - below] else {
            unreachable!("a `with` scope holds an object");
        };
        let strict = matches!(kind, WITH_GET_STRICT | WITH_SET_STRICT);
        let has = self.has_property(object, key)?;
        match kind {
            WITH_HAS => {
                let takes = has && !self.unscopable(object, key)?;
                self.stack[n - 1] = Value::Bool(takes);
            }
            _ if !has && strict => {
                let n = self.heap.atom_chars(name).to_rust_string();
                return Err(self.reference_error(&format!("{n} is not defined")));
            }
            WITH_GET | WITH_GET_STRICT => {
                let v = if has {
                    self.get_obj(object, key, Value::Object(object))?
                } else {
                    Value::Undefined
                };
                self.stack[n - 1] = v;
            }
            _ => {
                let v = self.stack[n - 1];
                self.put_value(Value::Object(object), key, v, strict)?;
                self.stack.truncate(n - 1);
                self.stack[n - 2] = v;
            }
        }
        Ok(())
    }

    fn unscopable(&mut self, object: Handle<Obj>, key: Key) -> R<bool> {
        let k = self.realm.sym.unscopables;
        let Value::Object(list) = self.get_obj(object, Key::Atom(k), Value::Object(object))? else {
            return Ok(false);
        };
        let blocked = self.with_root(Value::Object(list), |vm| vm.get_obj(list, key, Value::Object(list)))?;
        Ok(self.to_boolean(blocked))
    }
}
