//! The arguments object.
//!
//! A function that mentions `arguments` gets the array of all its arguments in a hidden local
//! slot when the frame is made (the extra ones are cut from the stack right after). `MakeArguments`
//! turns that array into the object. A sloppy function with simple parameters gets a *mapped* one:
//! its parameters then live in the function's scope in the heap, and the object remembers which
//! slot of that scope stands for which index, so writing either side changes the other. Every
//! other function gets an unmapped one, a plain copy. The exotic part is small: reading, writing,
//! defining and deleting a mapped index (`own_prop`, `write_own`, `define_own_property`,
//! `delete_property` call in here).

use super::desc::Desc;
use super::realm::HIDDEN;
use super::{Key, Vm, R};
use crate::arena::Handle;
use crate::budget::Budget;
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Value, ARG_UNMAPPED};

/// Room for the next arguments is asked for before each group of so many.
const ARG_TURNS: usize = 8;
/// What an argument takes at most as a property: the name of its index, a shape, and the tables as they grow.
const ARG_ROOM: u64 = 2000;

impl Vm {
    /// `CreateMappedArgumentsObject` / `CreateUnmappedArgumentsObject` for the running frame.
    #[inline(never)]
    pub(super) fn make_arguments(&mut self, list: Value, mapped: bool) -> R<Value> {
        let Value::Object(lh) = list else {
            unreachable!("the arguments array is made by the frame");
        };
        let items: Vec<Value> = match self.heap.class(lh) {
            Class::Array { elems, .. } => elems.clone(),
            _ => Vec::new(),
        };
        let (callee, env, mut map) = {
            let f = self.frames.last().expect("a frame");
            let map = if mapped {
                f.code.args_map.iter().copied().take(items.len()).collect()
            } else {
                Vec::new()
            };
            (f.callee, f.env, map)
        };
        // An argument without a parameter (or a duplicate parameter) is not mapped.
        map.truncate(items.len());
        self.heap.budget.charge(Budget::copy_fuel(items.len() as u64))?;
        let class = Class::Arguments {
            env: if mapped { env } else { None },
            map,
        };
        let o = self.heap.new_object_of(Some(self.realm.object_proto), class)?;
        let keep = self.temp_roots.len();
        self.temp_roots.push(Value::Object(o));
        let r = (|| {
            for (i, v) in items.iter().enumerate() {
                if (i % ARG_TURNS == 0 && items.len() >= ARG_TURNS) || self.is_eager() {
                    self.expect_room(ARG_TURNS as u64 * ARG_ROOM);
                }
                self.last_room(ARG_ROOM);
                let a = self.key_atom(Key::Index(i as u32))?;
                self.heap.define(o, a, *v, PropFlags::DEFAULT)?;
            }
            self.heap
                .define(o, self.atoms.length, Value::Number(items.len() as f64), HIDDEN)?;
            if mapped {
                let a = self.heap.intern_permanent("callee")?;
                self.heap.define(o, a, callee, HIDDEN)?;
            } else if let Value::Object(t) = self.realm.thrower {
                let a = self.heap.intern_permanent("callee")?;
                self.heap.define_accessor(o, a, Some(t), Some(t), PropFlags(0))?;
            }
            let values = self.realm.array_values;
            self.heap.define(o, self.realm.sym.iterator, values, HIDDEN)?;
            Ok(Value::Object(o))
        })();
        self.temp_roots.truncate(keep);
        r
    }

    /// The scope and slot a mapped index reads and writes, if it is still mapped.
    fn arg_slot(&self, h: Handle<Obj>, key: Key) -> Option<(Handle<Obj>, usize)> {
        let (Class::Arguments { env: Some(env), map }, Key::Index(i)) = (self.heap.class(h), key) else {
            return None;
        };
        match map.get(i as usize) {
            Some(&s) if s != ARG_UNMAPPED => Some((*env, s as usize)),
            _ => None,
        }
    }

    /// The current value of a mapped index.
    pub(super) fn arg_mapped_value(&self, h: Handle<Obj>, key: Key) -> Option<Value> {
        let (env, slot) = self.arg_slot(h, key)?;
        match self.heap.class(env) {
            Class::Env { vars, .. } => vars.get(slot).copied(),
            _ => None,
        }
    }

    /// Write through a mapped index to its parameter.
    pub(super) fn arg_write(&mut self, h: Handle<Obj>, key: Key, v: Value) {
        if let Some((env, slot)) = self.arg_slot(h, key) {
            if let Class::Env { vars, .. } = self.heap.class_mut(env) {
                if let Some(x) = vars.get_mut(slot) {
                    *x = v;
                }
            }
        }
    }

    /// Cut the link between an index and its parameter.
    pub(super) fn arg_unmap(&mut self, h: Handle<Obj>, key: Key) {
        if let (Class::Arguments { map, .. }, Key::Index(i)) = (self.heap.class_mut(h), key) {
            if let Some(s) = map.get_mut(i as usize) {
                *s = ARG_UNMAPPED;
            }
        }
    }

    /// `[[DefineOwnProperty]]` of a mapped arguments object (10.4.4.2); the ordinary rules are `core`.
    pub(super) fn arguments_define(&mut self, h: Handle<Obj>, key: Key, d: &Desc) -> R<bool> {
        let mapped = self.arg_slot(h, key).is_some();
        let mut nd = *d;
        if mapped && d.is_data() && d.value.is_none() && d.writable == Some(false) {
            nd.value = self.arg_mapped_value(h, key);
        }
        if !self.define_own_property_core(h, key, &nd)? {
            return Ok(false);
        }
        if mapped {
            if d.is_accessor() {
                self.arg_unmap(h, key);
            } else {
                if let Some(v) = d.value {
                    self.arg_write(h, key, v);
                }
                if d.writable == Some(false) {
                    self.arg_unmap(h, key);
                }
            }
        }
        Ok(true)
    }
}
