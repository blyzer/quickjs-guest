//! Proxies: `new Proxy(target, handler)`, `Proxy.revocable`, and the thirteen internal methods
//! of a proxy object with the invariant checks the specification puts on each trap.
//!
//! A proxy is a `Class::Proxy` object that holds no properties and no prototype of its own.
//! The places that read or change an object (`get_obj`, `set_obj`, `has_property`,
//! `delete_property`, `own_keys`, `own_prop`, `define_own_property`, `get_prototype_of`,
//! `set_prototype`, `is_extensible_obj`, `prevent_extensions_obj`, and the call and construct
//! paths) send a proxy here instead of looking at its slots.
//!
//! Everything a trap hands back, and everything read from the target while a check runs, is
//! kept alive across the calls that follow it: a trap can revoke its own proxy, run any script,
//! and make the target a proxy too.

use super::desc::Desc;
use super::object::look_fuel;
use super::object::KEPT_STEP;
use super::props::{OwnProp, KEY_BYTES};
use super::realm::HIDDEN;
use super::{Argv, Key, KeyMark, Vm, R};
use crate::arena::Handle;
use crate::atom::ATOM_BASE;
use crate::chars::DetSet;
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Value};
use std::collections::BTreeSet;

const CONFIG: PropFlags = PropFlags(PropFlags::CONFIGURABLE);

/// Largest `ownKeys` result the engine reads.
const MAX_KEYS: f64 = 16_777_216.0;
/// Bytes of a key of that result while it is read: in the list, on `temp_atoms` and in the set of the keys
/// seen, all of which double.
const LISTED_BYTES: u64 = 40;

impl Vm {
    pub(super) fn install_proxy(&mut self) -> R<()> {
        let c = self.native("Proxy", 2, proxy_ctor, true)?;
        self.mark_lazy(c);
        let a = self.heap.intern_permanent("Proxy")?;
        self.heap.define(self.global, a, Value::Object(c), HIDDEN)?;
        self.method(c, "revocable", 2, proxy_revocable)?;
        let revoke = self.native("", 0, proxy_revoke, false)?;
        self.realm.proxy_revoke = Value::Object(revoke);
        Ok(())
    }

    pub(super) fn is_proxy(&self, h: Handle<Obj>) -> bool {
        matches!(self.heap.class(h), Class::Proxy { .. })
    }

    /// `ProxyCreate`.
    fn proxy_create(&mut self, target: Value, handler: Value) -> R<Handle<Obj>> {
        let (Value::Object(t), Value::Object(x)) = (target, handler) else {
            return Err(self.type_error("Cannot create proxy with a non-object as target or handler"));
        };
        let call = self.is_callable(target);
        let ctor = self.is_constructor(t);
        Ok(self.heap.new_object_of(
            None,
            Class::Proxy {
                target: Some(t),
                handler: Some(x),
                call,
                ctor,
            },
        )?)
    }

    /// Run `f` with the proxy's target and handler. They stay alive for the whole call (a trap may revoke
    /// the proxy), and so do `keys` and the proxy, which the caller may go on with and nobody else hold. A revoked proxy is a TypeError.
    fn with_proxy<T>(
        &mut self,
        h: Handle<Obj>,
        op: &str,
        keys: &[Key],
        f: impl FnOnce(&mut Vm, Handle<Obj>, Handle<Obj>) -> R<T>,
    ) -> R<T> {
        let (target, handler) = match self.heap.class(h) {
            Class::Proxy {
                target: Some(t),
                handler: Some(x),
                ..
            } => (*t, *x),
            _ => return Err(self.type_error(&format!("Cannot perform '{op}' on a proxy that has been revoked"))),
        };
        self.heap.budget.charge(1)?;
        if self.proxy_depth >= super::MAX_PROXY_DEPTH {
            return Err(self.stack_overflow());
        }
        let keep = self.temp_roots.len();
        self.temp_roots.extend([h, target, handler].map(Value::Object));
        let atoms = self.root_keys(keys);
        self.proxy_depth += 1;
        let r = self.deeper(crate::stack::PROXY, |vm| f(vm, target, handler));
        self.proxy_depth -= 1;
        self.unroot_atoms(atoms);
        self.temp_roots.truncate(keep);
        r
    }

    /// `GetMethod(handler, name)`: the trap, or none when the handler does not define it.
    fn proxy_trap(&mut self, handler: Handle<Obj>, name: crate::atom::Atom) -> R<Option<Value>> {
        let f = self.get_obj(handler, Key::Atom(name), Value::Object(handler))?;
        match f {
            Value::Undefined | Value::Null => Ok(None),
            _ if self.is_callable(f) => Ok(Some(f)),
            _ => {
                let n = self.key_text(Key::Atom(name));
                Err(self.type_error(&format!("proxy trap '{n}' is not a function")))
            }
        }
    }

    fn trap_call(&mut self, trap: Value, handler: Handle<Obj>, args: &[Value]) -> R<Value> {
        self.call_value(trap, Value::Object(handler), args)
    }

    fn proxy_invariant(&mut self, msg: &str) -> super::Ex {
        self.type_error(&format!("proxy invariant violated: {msg}"))
    }

    /// Keep an own property's values alive while more script runs.
    fn root_own(&mut self, p: &Option<OwnProp>) {
        if let Some(p) = p {
            self.temp_roots.push(p.value);
            if let Some(g) = p.getter {
                self.temp_roots.push(Value::Object(g));
            }
            if let Some(s) = p.setter {
                self.temp_roots.push(Value::Object(s));
            }
        }
    }

    // ---- [[GetPrototypeOf]] / [[SetPrototypeOf]] ------------------------------------------

    /// `O.[[GetPrototypeOf]]()`.
    pub(super) fn get_prototype_of(&mut self, h: Handle<Obj>) -> R<Option<Handle<Obj>>> {
        if !self.is_proxy(h) {
            return Ok(self.heap.proto_of(h));
        }
        self.with_proxy(h, "getPrototypeOf", &[], |vm, target, handler| {
            let Some(trap) = vm.proxy_trap(handler, vm.atoms.t_get_prototype_of)? else {
                return vm.get_prototype_of(target);
            };
            let r = vm.trap_call(trap, handler, &[Value::Object(target)])?;
            let hp = match r {
                Value::Object(p) => Some(p),
                Value::Null => None,
                _ => return Err(vm.proxy_invariant("getPrototypeOf trap must return an object or null")),
            };
            // The result may be an object only this local holds, and the target may be a proxy
            // whose traps run script: keep it alive through both checks.
            vm.with_root(r, |vm| {
                if vm.is_extensible_obj(target)? {
                    return Ok(hp);
                }
                let tp = vm.get_prototype_of(target)?;
                if hp != tp {
                    return Err(vm.proxy_invariant("getPrototypeOf trap result differs from the target's prototype"));
                }
                Ok(hp)
            })
        })
    }

    pub(super) fn proxy_set_prototype_of(&mut self, h: Handle<Obj>, proto: Option<Handle<Obj>>) -> R<bool> {
        self.with_proxy(h, "setPrototypeOf", &[], |vm, target, handler| {
            let pv = proto.map_or(Value::Null, Value::Object);
            // `with_proxy` drops the root.
            vm.temp_roots.push(pv);
            let Some(trap) = vm.proxy_trap(handler, vm.atoms.t_set_prototype_of)? else {
                return vm.set_prototype(target, proto);
            };
            let r = vm.trap_call(trap, handler, &[Value::Object(target), pv])?;
            if !vm.to_boolean(r) {
                return Ok(false);
            }
            if vm.is_extensible_obj(target)? {
                return Ok(true);
            }
            if vm.get_prototype_of(target)? != proto {
                return Err(vm.proxy_invariant("setPrototypeOf trap accepted a change on a non-extensible target"));
            }
            Ok(true)
        })
    }

    // ---- [[IsExtensible]] / [[PreventExtensions]] -----------------------------------------

    /// `O.[[IsExtensible]]()`.
    pub(super) fn is_extensible_obj(&mut self, h: Handle<Obj>) -> R<bool> {
        if !self.is_proxy(h) {
            return Ok(self.heap.is_extensible(h));
        }
        self.with_proxy(h, "isExtensible", &[], |vm, target, handler| {
            let Some(trap) = vm.proxy_trap(handler, vm.atoms.t_is_extensible)? else {
                return vm.is_extensible_obj(target);
            };
            let r = vm.trap_call(trap, handler, &[Value::Object(target)])?;
            let b = vm.to_boolean(r);
            if b != vm.is_extensible_obj(target)? {
                return Err(vm.proxy_invariant("isExtensible trap result differs from the target"));
            }
            Ok(b)
        })
    }

    /// `O.[[PreventExtensions]]()`: false when the object refuses.
    pub(super) fn prevent_extensions_obj(&mut self, h: Handle<Obj>) -> R<bool> {
        if !self.is_proxy(h) {
            // A typed array over a resizable buffer may gain elements, so it stays extensible.
            if self.ta_of(h).is_some_and(|t| self.buffer_max(t.buf).is_some()) {
                return Ok(false);
            }
            self.heap.set_extensible(h, false);
            return Ok(true);
        }
        self.with_proxy(h, "preventExtensions", &[], |vm, target, handler| {
            let Some(trap) = vm.proxy_trap(handler, vm.atoms.t_prevent_extensions)? else {
                return vm.prevent_extensions_obj(target);
            };
            let r = vm.trap_call(trap, handler, &[Value::Object(target)])?;
            let b = vm.to_boolean(r);
            if b && vm.is_extensible_obj(target)? {
                return Err(vm.proxy_invariant("preventExtensions trap returned true for an extensible target"));
            }
            Ok(b)
        })
    }

    // ---- [[GetOwnProperty]] / [[DefineOwnProperty]] ---------------------------------------

    /// `IsCompatiblePropertyDescriptor`: `ValidateAndApplyPropertyDescriptor` without an object.
    pub(super) fn is_compatible(&mut self, extensible: bool, d: &Desc, cur: Option<&OwnProp>) -> R<bool> {
        let Some(cur) = cur else {
            return Ok(extensible);
        };
        if cur.flags.configurable() {
            return Ok(true);
        }
        if d.configurable == Some(true) {
            return Ok(false);
        }
        if d.enumerable.is_some_and(|e| e != cur.flags.enumerable()) {
            return Ok(false);
        }
        if (d.is_accessor() || d.is_data()) && d.is_accessor() != cur.accessor {
            return Ok(false);
        }
        if cur.accessor {
            if let Some(g) = d.get {
                if Self::handle_of(g) != cur.getter {
                    return Ok(false);
                }
            }
            if let Some(s) = d.set {
                if Self::handle_of(s) != cur.setter {
                    return Ok(false);
                }
            }
        } else if !cur.flags.writable() {
            if d.writable == Some(true) {
                return Ok(false);
            }
            if let Some(v) = d.value {
                if !self.same_value(v, cur.value)? {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// `FromPropertyDescriptor` for a descriptor whose fields may be absent.
    fn desc_to_object(&mut self, d: &Desc) -> R<Value> {
        let o = self.heap.new_object(Some(self.realm.object_proto))?;
        let keep = self.temp_roots.len();
        self.temp_roots.push(Value::Object(o));
        let a = self.atoms;
        let flags = PropFlags::DEFAULT;
        let r: R<()> = (|| {
            if let Some(v) = d.value {
                self.define_data(o, Key::Atom(a.value), v, flags)?;
            }
            if let Some(w) = d.writable {
                self.define_data(o, Key::Atom(a.writable), Value::Bool(w), flags)?;
            }
            if let Some(g) = d.get {
                self.define_data(o, Key::Atom(a.get), g, flags)?;
            }
            if let Some(s) = d.set {
                self.define_data(o, Key::Atom(a.set), s, flags)?;
            }
            if let Some(e) = d.enumerable {
                self.define_data(o, Key::Atom(a.enumerable), Value::Bool(e), flags)?;
            }
            if let Some(c) = d.configurable {
                self.define_data(o, Key::Atom(a.configurable), Value::Bool(c), flags)?;
            }
            Ok(())
        })();
        self.temp_roots.truncate(keep);
        r?;
        Ok(Value::Object(o))
    }

    /// `CompletePropertyDescriptor`, as the own property it describes.
    fn complete_desc(d: &Desc) -> OwnProp {
        let accessor = d.is_accessor();
        let flags = Self::flags_of(
            !accessor && d.writable.unwrap_or(false),
            d.enumerable.unwrap_or(false),
            d.configurable.unwrap_or(false),
        );
        OwnProp {
            value: if accessor {
                Value::Undefined
            } else {
                d.value.unwrap_or(Value::Undefined)
            },
            getter: d.get.and_then(Self::handle_of),
            setter: d.set.and_then(Self::handle_of),
            flags,
            accessor,
        }
    }

    pub(super) fn proxy_get_own_property(&mut self, h: Handle<Obj>, key: Key) -> R<Option<OwnProp>> {
        self.with_proxy(h, "getOwnPropertyDescriptor", &[key], |vm, target, handler| {
            let Some(trap) = vm.proxy_trap(handler, vm.atoms.t_get_own_property_descriptor)? else {
                return vm.own_prop(target, key);
            };
            let k = vm.key_value_beside(key, trap)?;
            let r = vm.trap_call(trap, handler, &[Value::Object(target), k])?;
            if !matches!(r, Value::Object(_) | Value::Undefined) {
                return Err(vm.proxy_invariant("getOwnPropertyDescriptor trap must return an object or undefined"));
            }
            let keep = vm.temp_roots.len();
            vm.temp_roots.push(r);
            let out = (|| {
                let td = vm.own_prop(target, key)?;
                vm.root_own(&td);
                if r.is_undefined() {
                    let Some(td) = td else { return Ok(None) };
                    if !td.flags.configurable() {
                        return Err(vm.proxy_invariant("cannot report a non-configurable property as missing"));
                    }
                    if !vm.is_extensible_obj(target)? {
                        return Err(
                            vm.proxy_invariant("cannot report a property of a non-extensible target as missing")
                        );
                    }
                    return Ok(None);
                }
                let ext = vm.is_extensible_obj(target)?;
                let rd = vm.to_desc(r)?;
                vm.temp_roots.extend(rd.values());
                let res = Self::complete_desc(&rd);
                if !vm.is_compatible(ext, &Desc::from_own(&res), td.as_ref())? {
                    return Err(vm.proxy_invariant("getOwnPropertyDescriptor trap result is incompatible"));
                }
                if !res.flags.configurable() {
                    match &td {
                        Some(t) if !t.flags.configurable() => {}
                        _ => {
                            return Err(vm.proxy_invariant("cannot report a configurable property as non-configurable"));
                        }
                    }
                    if !res.accessor && !res.flags.writable() {
                        if let Some(t) = &td {
                            if !t.accessor && t.flags.writable() {
                                return Err(vm.proxy_invariant("cannot report a writable property as non-writable"));
                            }
                        }
                    }
                }
                Ok(Some(res))
            })();
            vm.temp_roots.truncate(keep);
            out
        })
    }

    pub(super) fn proxy_define_own_property(&mut self, h: Handle<Obj>, key: Key, d: &Desc) -> R<bool> {
        self.with_proxy(h, "defineProperty", &[key], |vm, target, handler| {
            // The first script to run can be a getter of the trap. `with_proxy` drops the roots.
            vm.temp_roots.extend(d.values());
            let Some(trap) = vm.proxy_trap(handler, vm.atoms.t_define_property)? else {
                return vm.define_own_property(target, key, d);
            };
            let k = vm.key_value_beside(key, trap)?;
            let obj = vm.desc_to_object(d)?;
            let r = vm.trap_call(trap, handler, &[Value::Object(target), k, obj])?;
            if !vm.to_boolean(r) {
                return Ok(false);
            }
            let td = vm.own_prop(target, key)?;
            vm.root_own(&td);
            let ext = vm.is_extensible_obj(target)?;
            let setting_config_false = d.configurable == Some(false);
            match &td {
                None => {
                    if !ext {
                        return Err(vm.proxy_invariant("cannot add a property to a non-extensible target"));
                    }
                    if setting_config_false {
                        return Err(vm.proxy_invariant("cannot define a missing property as non-configurable"));
                    }
                }
                Some(t) => {
                    if !vm.is_compatible(ext, d, Some(t))? {
                        return Err(vm.proxy_invariant("defineProperty trap result is incompatible"));
                    }
                    if setting_config_false && t.flags.configurable() {
                        return Err(vm.proxy_invariant("cannot define a configurable property as non-configurable"));
                    }
                    if !t.accessor && !t.flags.configurable() && t.flags.writable() && d.writable == Some(false) {
                        return Err(vm.proxy_invariant("cannot make a non-configurable writable property read-only"));
                    }
                }
            }
            Ok(true)
        })
    }

    // ---- [[HasProperty]] / [[Get]] / [[Set]] / [[Delete]] ---------------------------------

    pub(super) fn proxy_has(&mut self, h: Handle<Obj>, key: Key) -> R<bool> {
        self.with_proxy(h, "has", &[key], |vm, target, handler| {
            let Some(trap) = vm.proxy_trap(handler, vm.atoms.t_has)? else {
                return vm.has_property(target, key);
            };
            let k = vm.key_value_beside(key, trap)?;
            let r = vm.trap_call(trap, handler, &[Value::Object(target), k])?;
            let b = vm.to_boolean(r);
            if !b {
                if let Some(t) = vm.own_prop(target, key)? {
                    if !t.flags.configurable() {
                        return Err(vm.proxy_invariant("cannot hide a non-configurable property"));
                    }
                    if !vm.is_extensible_obj(target)? {
                        return Err(vm.proxy_invariant("cannot hide a property of a non-extensible target"));
                    }
                }
            }
            Ok(b)
        })
    }

    pub(super) fn proxy_get(&mut self, h: Handle<Obj>, key: Key, receiver: Value) -> R<Value> {
        self.with_proxy(h, "get", &[key], |vm, target, handler| {
            // Not the proxy when that is a prototype. `with_proxy` drops the root.
            vm.temp_roots.push(receiver);
            let Some(trap) = vm.proxy_trap(handler, vm.atoms.get)? else {
                return vm.get_obj(target, key, receiver);
            };
            let k = vm.key_value_beside(key, trap)?;
            let v = vm.trap_call(trap, handler, &[Value::Object(target), k, receiver])?;
            vm.with_root(v, |vm| {
                if let Some(t) = vm.own_prop(target, key)? {
                    if !t.flags.configurable() {
                        if !t.accessor && !t.flags.writable() {
                            if !vm.same_value(v, t.value)? {
                                return Err(vm.proxy_invariant("get trap must report a read-only property's value"));
                            }
                        } else if t.accessor && t.getter.is_none() && !v.is_undefined() {
                            return Err(
                                vm.proxy_invariant("get trap must report undefined for a property with no getter")
                            );
                        }
                    }
                }
                Ok(v)
            })
        })
    }

    pub(super) fn proxy_set(&mut self, h: Handle<Obj>, key: Key, v: Value, receiver: Value) -> R<bool> {
        self.with_proxy(h, "set", &[key], |vm, target, handler| {
            // What an assignment evaluates to (see `call_setter`); `with_proxy` drops the root.
            vm.temp_roots.extend([v, receiver]);
            let Some(trap) = vm.proxy_trap(handler, vm.atoms.set)? else {
                return vm.set_with_receiver(target, key, v, receiver);
            };
            let k = vm.key_value_beside(key, trap)?;
            let r = vm.trap_call(trap, handler, &[Value::Object(target), k, v, receiver])?;
            if !vm.to_boolean(r) {
                return Ok(false);
            }
            vm.with_root(v, |vm| {
                if let Some(t) = vm.own_prop(target, key)? {
                    if !t.flags.configurable() {
                        if !t.accessor && !t.flags.writable() {
                            if !vm.same_value(v, t.value)? {
                                return Err(vm.proxy_invariant("set trap cannot change a read-only property"));
                            }
                        } else if t.accessor && t.setter.is_none() {
                            return Err(vm.proxy_invariant("set trap cannot succeed for a property with no setter"));
                        }
                    }
                }
                Ok(true)
            })
        })
    }

    pub(super) fn proxy_delete(&mut self, h: Handle<Obj>, key: Key) -> R<bool> {
        self.with_proxy(h, "deleteProperty", &[key], |vm, target, handler| {
            let Some(trap) = vm.proxy_trap(handler, vm.atoms.t_delete_property)? else {
                return vm.delete_property(target, key);
            };
            let k = vm.key_value_beside(key, trap)?;
            let r = vm.trap_call(trap, handler, &[Value::Object(target), k])?;
            if !vm.to_boolean(r) {
                return Ok(false);
            }
            let Some(t) = vm.own_prop(target, key)? else {
                return Ok(true);
            };
            if !t.flags.configurable() {
                return Err(vm.proxy_invariant("cannot delete a non-configurable property"));
            }
            if !vm.is_extensible_obj(target)? {
                return Err(vm.proxy_invariant("cannot delete a property of a non-extensible target"));
            }
            Ok(true)
        })
    }

    // ---- [[OwnPropertyKeys]] --------------------------------------------------------------

    /// `CreateListFromArrayLike(v, « String, Symbol »)`, with no duplicates allowed. The atoms
    /// of the keys stay rooted until `unroot_atoms` with the mark this returns. The list, and the sets
    /// that find a duplicate, are counted in `held`, and the caller gives them back.
    fn proxy_key_list(&mut self, v: Value, held: &mut u64) -> R<(Vec<Key>, KeyMark)> {
        let Value::Object(o) = v else {
            return Err(self.proxy_invariant("ownKeys trap must return an array-like object"));
        };
        let len = self.get_obj(o, Key::Atom(self.atoms.length), v)?;
        let n = self.to_number(len)?;
        let n = if n.is_nan() || n < 0.0 { 0.0 } else { n.trunc() };
        if n > MAX_KEYS {
            return Err(self.range_error("ownKeys result is too long"));
        }
        let mark = self.key_mark();
        // `own_keys` lists them once more.
        self.make_room((LISTED_BYTES + KEY_BYTES) * n as u64);
        let mut keys: Vec<Key> = Vec::new();
        let mut seen_atoms: DetSet<crate::atom::Atom> = DetSet::default();
        let mut seen_index: DetSet<u32> = DetSet::default();
        let r: R<()> = (|| {
            for i in 0..n as u32 {
                self.heap.budget.charge(1)?;
                self.last_room(LISTED_BYTES + ATOM_BASE + KEPT_STEP);
                self.heap.reserve_external(LISTED_BYTES)?;
                *held += LISTED_BYTES;
                let e = self.get_obj(o, Key::Index(i), v)?;
                let k = match e {
                    Value::String(s) => {
                        let a = self.atom_in_room(s)?;
                        self.keep_atom(a)?;
                        self.key_of_atom(a)
                    }
                    Value::Symbol(a) => {
                        self.keep_atom(a)?;
                        Key::Atom(a)
                    }
                    _ => return Err(self.proxy_invariant("ownKeys trap result must contain only strings and symbols")),
                };
                if seen_atoms.len() == seen_atoms.capacity() {
                    self.heap.check_real(4 * 9 * seen_atoms.len() as u64)?;
                }
                let fresh = match k {
                    Key::Atom(a) => seen_atoms.insert(a),
                    Key::Index(i) => seen_index.insert(i),
                };
                if !fresh {
                    return Err(self.proxy_invariant("ownKeys trap result contains a duplicate"));
                }
                self.heap.budget.one_more(&mut keys)?;
                keys.push(k);
            }
            Ok(())
        })();
        if let Err(e) = r {
            self.unroot_atoms(mark);
            return Err(e);
        }
        Ok((keys, mark))
    }

    pub(super) fn proxy_own_keys(&mut self, h: Handle<Obj>) -> R<Vec<Key>> {
        self.with_proxy(h, "ownKeys", &[], |vm, target, handler| {
            let Some(trap) = vm.proxy_trap(handler, vm.atoms.t_own_keys)? else {
                return Ok(vm.own_keys(target)?.into_iter().map(|(k, _)| k).collect());
            };
            let arr = vm.trap_call(trap, handler, &[Value::Object(target)])?;
            let keep = vm.temp_roots.len();
            vm.temp_roots.push(arr);
            let mut held = 0;
            let out = (|| {
                let (result, mark) = vm.proxy_key_list(arr, &mut held)?;
                let checked = vm.check_own_keys(target, &result);
                vm.unroot_atoms(mark);
                checked?;
                Ok(result)
            })();
            vm.heap.budget.release_external(held);
            vm.temp_roots.truncate(keep);
            out
        })
    }

    /// The invariants of an `ownKeys` result against the target's own keys.
    fn check_own_keys(&mut self, target: Handle<Obj>, result: &[Key]) -> R<()> {
        let ext = self.is_extensible_obj(target)?;
        let mut keys: Vec<Key> = self.own_keys(target)?.into_iter().map(|(k, _)| k).collect();
        // The keys that cannot be removed go to the front.
        let mut n = 0;
        for i in 0..keys.len() {
            self.heap.budget.charge(look_fuel(keys[i]))?;
            if self.own_prop(target, keys[i])?.is_some_and(|p| !p.flags.configurable()) {
                keys.swap(n, i);
                n += 1;
            }
        }
        let (fixed, configurable) = keys.split_at(n);
        if ext && fixed.is_empty() {
            return Ok(());
        }
        // A node has room for eleven keys and at least five of them.
        self.heap.check_real(32 * result.len() as u64)?;
        let mut unchecked: BTreeSet<Key> = result.iter().copied().collect();
        for k in fixed {
            if !unchecked.remove(k) {
                return Err(self.proxy_invariant("ownKeys trap result must include every non-configurable key"));
            }
        }
        if ext {
            return Ok(());
        }
        for k in configurable {
            if !unchecked.remove(k) {
                return Err(
                    self.proxy_invariant("ownKeys trap result must include every key of a non-extensible target")
                );
            }
        }
        if !unchecked.is_empty() {
            return Err(self.proxy_invariant("ownKeys trap result adds keys to a non-extensible target"));
        }
        Ok(())
    }

    // ---- [[Call]] / [[Construct]] ---------------------------------------------------------

    pub(super) fn proxy_call(&mut self, h: Handle<Obj>, this: Value, args: &[Value]) -> R<Value> {
        self.with_proxy(h, "apply", &[], |vm, target, handler| {
            // `with_proxy` drops the root.
            vm.temp_roots.push(this);
            let Some(trap) = vm.proxy_trap(handler, vm.atoms.t_apply)? else {
                // The arguments are still on the stack below, where the proxy was called.
                return vm.call_held(Value::Object(target), this, args);
            };
            let arr = vm.new_array(args.to_vec())?;
            vm.trap_call(trap, handler, &[Value::Object(target), this, Value::Object(arr)])
        })
    }

    pub(super) fn proxy_construct(&mut self, h: Handle<Obj>, args: &[Value], nt: Value) -> R<Value> {
        self.with_proxy(h, "construct", &[], |vm, target, handler| {
            // No longer in `pending_nt`; `with_proxy` drops the root.
            vm.temp_roots.push(nt);
            let Some(trap) = vm.proxy_trap(handler, vm.atoms.t_construct)? else {
                return vm.construct_with(Value::Object(target), args, nt);
            };
            let arr = vm.new_array(args.to_vec())?;
            let r = vm.trap_call(trap, handler, &[Value::Object(target), Value::Object(arr), nt])?;
            if !matches!(r, Value::Object(_)) {
                return Err(vm.proxy_invariant("construct trap must return an object"));
            }
            Ok(r)
        })
    }

    // ---- IsArray --------------------------------------------------------------------------

    /// `IsArray`: an array, or a proxy for one. A revoked proxy is a TypeError.
    pub(super) fn is_array(&mut self, v: Value) -> R<bool> {
        let Value::Object(mut h) = v else { return Ok(false) };
        loop {
            match self.heap.class(h) {
                Class::Array { .. } => return Ok(true),
                Class::Proxy { target, .. } => match target {
                    Some(t) => {
                        h = *t;
                        self.heap.budget.charge(1)?;
                    }
                    None => return Err(self.type_error("Cannot perform 'IsArray' on a proxy that has been revoked")),
                },
                _ => return Ok(false),
            }
        }
    }
}

impl Desc {
    /// A complete descriptor for an own property.
    fn from_own(p: &OwnProp) -> Desc {
        if p.accessor {
            Desc {
                get: Some(p.getter.map_or(Value::Undefined, Value::Object)),
                set: Some(p.setter.map_or(Value::Undefined, Value::Object)),
                enumerable: Some(p.flags.enumerable()),
                configurable: Some(p.flags.configurable()),
                ..Desc::default()
            }
        } else {
            Desc::data(p.value, p.flags)
        }
    }
}

// ---- the Proxy constructor ---------------------------------------------------------------

fn proxy_ctor(vm: &mut Vm, _: Value, args: Argv, construct: bool) -> R<Value> {
    // A proxy has no prototype of its own, so `new.target.prototype` is never read.
    vm.take_new_target(construct);
    if !construct {
        return Err(vm.type_error("Constructor Proxy requires 'new'"));
    }
    let p = vm.proxy_create(vm.arg(args, 0), vm.arg(args, 1))?;
    Ok(Value::Object(p))
}

fn proxy_revocable(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let p = vm.proxy_create(vm.arg(args, 0), vm.arg(args, 1))?;
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(Value::Object(p));
    let r = (|| {
        let Value::Object(native) = vm.realm.proxy_revoke else {
            unreachable!("installed")
        };
        let f = vm.heap.new_object_of(
            Some(vm.realm.function_proto),
            Class::Bound {
                target: native,
                this: Value::Object(p),
                args: Box::default(),
                ctor: false,
            },
        )?;
        vm.temp_roots.push(Value::Object(f));
        vm.heap.define(f, vm.atoms.length, Value::Number(0.0), CONFIG)?;
        let empty = vm.heap.new_str_from("")?;
        vm.heap.define(f, vm.atoms.name, Value::String(empty), CONFIG)?;
        let o = vm.heap.new_object(Some(vm.realm.object_proto))?;
        vm.temp_roots.push(Value::Object(o));
        let proxy = vm.heap.intern_permanent("proxy")?;
        let revoke = vm.heap.intern_permanent("revoke")?;
        vm.heap.define(o, proxy, Value::Object(p), PropFlags::DEFAULT)?;
        vm.heap.define(o, revoke, Value::Object(f), PropFlags::DEFAULT)?;
        Ok(Value::Object(o))
    })();
    vm.temp_roots.truncate(keep);
    r
}

/// The function `Proxy.revocable` hands out: `this` is its proxy.
fn proxy_revoke(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    if let Value::Object(h) = this {
        if let Class::Proxy { target, handler, .. } = vm.heap.class_mut(h) {
            *target = None;
            *handler = None;
        }
    }
    Ok(Value::Undefined)
}

impl Vm {
    /// Whether each key's descriptor has to be read to know if it is enumerable: that of a proxy runs a
    /// trap, and that of a namespace fails for a variable that is not initialized yet.
    pub(super) fn keys_need_asking(&self, h: Handle<Obj>) -> bool {
        matches!(self.heap.class(h), Class::Proxy { .. } | Class::Namespace(_))
    }

    /// `EnumerableOwnProperties`'s keys for such an object: its keys of the wanted kind, each asked for
    /// its descriptor.
    pub(super) fn proxy_enumerable_keys(&mut self, h: Handle<Obj>, kind: super::object::KeyKind) -> R<Vec<Key>> {
        use super::object::KeyKind;
        let mut out = Vec::new();
        for (k, _) in self.own_keys(h)? {
            let sym = matches!(k, Key::Atom(a) if self.heap.atoms.is_symbol(a));
            let wanted = match kind {
                KeyKind::All | KeyKind::Changeable => true,
                KeyKind::Strings => !sym,
                KeyKind::Symbols => sym,
            };
            if wanted && self.own_prop(h, k)?.is_some_and(|p| p.flags.enumerable()) {
                out.push(k);
            }
        }
        Ok(out)
    }
}
