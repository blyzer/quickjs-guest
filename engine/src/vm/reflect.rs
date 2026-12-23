//! `Reflect`: the object internal methods as functions.

use super::buffer::TaKey;
use super::desc::Desc;
use super::object::KeyKind;
use super::realm::HIDDEN;
use super::{Argv, Key, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Value};

/// The most arguments `Reflect.apply` and `Reflect.construct` take from an array-like.
const MAX_ARGS: f64 = 65536.0;

impl Vm {
    pub(super) fn install_reflect(&mut self) -> R<()> {
        let r = self.heap.new_object(Some(self.realm.object_proto))?;
        let name = self.heap.intern_permanent("Reflect")?;
        self.heap.define(self.global, name, Value::Object(r), HIDDEN)?;
        for (n, len, f) in [
            ("apply", 3, reflect_apply as NativeFn),
            ("construct", 2, reflect_construct),
            ("defineProperty", 3, reflect_define_property),
            ("deleteProperty", 2, reflect_delete_property),
            ("get", 2, reflect_get),
            ("getOwnPropertyDescriptor", 2, reflect_get_own_property_descriptor),
            ("getPrototypeOf", 1, reflect_get_prototype_of),
            ("has", 2, reflect_has),
            ("isExtensible", 1, reflect_is_extensible),
            ("ownKeys", 1, reflect_own_keys),
            ("preventExtensions", 1, reflect_prevent_extensions),
            ("set", 3, reflect_set),
            ("setPrototypeOf", 2, reflect_set_prototype_of),
        ] {
            self.method(r, n, len, f)?;
        }
        let tag = self.new_str("Reflect")?;
        self.heap
            .define(r, self.realm.sym.to_string_tag, tag, PropFlags(PropFlags::CONFIGURABLE))?;
        Ok(())
    }

    fn reflect_target(&mut self, v: Value, what: &str) -> R<Handle<Obj>> {
        match v {
            Value::Object(h) => Ok(h),
            _ => {
                let d = self.describe(v);
                Err(self.type_error(&format!("Reflect.{what} called on non-object {d}")))
            }
        }
    }

    /// `CreateListFromArrayLike`.
    fn list_from_array_like(&mut self, list: Value) -> R<Vec<Value>> {
        let Value::Object(h) = list else {
            return Err(self.type_error("CreateListFromArrayLike called on non-object"));
        };
        let len = self.get_obj(h, Key::Atom(self.atoms.length), list)?;
        let n = self.to_number(len)?;
        let n = if n.is_nan() || n < 0.0 { 0.0 } else { n.trunc() };
        if n > MAX_ARGS {
            return Err(self.range_error("too many arguments in function call"));
        }
        let keep = self.temp_roots.len();
        let mut v = Vec::with_capacity(n as usize);
        for i in 0..n as u32 {
            self.heap.budget.charge(1)?;
            let x = self.get_obj(h, Key::Index(i), list);
            let x = match x {
                Ok(x) => x,
                Err(e) => {
                    self.temp_roots.truncate(keep);
                    return Err(e);
                }
            };
            self.temp_roots.push(x);
            v.push(x);
        }
        self.temp_roots.truncate(keep);
        Ok(v)
    }

    /// `OrdinarySet` with a receiver other than the target.
    pub(super) fn set_with_receiver(&mut self, target: Handle<Obj>, key: Key, v: Value, receiver: Value) -> R<bool> {
        if matches!(receiver, Value::Object(r) if r == target) {
            return self.set_obj(target, key, v);
        }
        let mut cur = target;
        loop {
            self.heap.budget.charge(1)?;
            // A typed array takes a numeric key itself when it is the receiver, and ignores a
            // key that names no element when it is not.
            if let Class::Typed { .. } = self.heap.class(cur) {
                match self.ta_key(cur, key) {
                    TaKey::Ordinary => {}
                    TaKey::Index(_) if !matches!(receiver, Value::Object(r) if r == cur) => {}
                    k => {
                        if matches!(receiver, Value::Object(r) if r == cur) {
                            let index = if let TaKey::Index(i) = k { Some(i) } else { None };
                            self.ta_set_element(cur, index, v)?;
                        }
                        return Ok(true);
                    }
                }
            }
            if self.is_proxy(cur) {
                return self.proxy_set(cur, key, v, receiver);
            }
            match self.own_prop(cur, key)? {
                Some(p) if p.accessor => {
                    return match p.setter {
                        Some(s) => {
                            self.call_value(Value::Object(s), receiver, &[v])?;
                            Ok(true)
                        }
                        None => Ok(false),
                    };
                }
                Some(p) => {
                    if !p.flags.writable() {
                        return Ok(false);
                    }
                    break;
                }
                None => match self.heap.proto_of(cur) {
                    Some(p) => cur = p,
                    None => break,
                },
            }
        }
        let Value::Object(r) = receiver else {
            return Ok(false);
        };
        match self.own_prop(r, key)? {
            Some(p) => {
                if p.accessor || !p.flags.writable() {
                    return Ok(false);
                }
                let d = Desc {
                    value: Some(v),
                    ..Desc::default()
                };
                self.with_root(v, |vm| vm.define_own_property(r, key, &d))
            }
            None => self.with_root(v, |vm| {
                vm.define_own_property(r, key, &Desc::data(v, PropFlags::DEFAULT))
            }),
        }
    }
}

fn reflect_apply(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let f = vm.arg(args, 0);
    if !vm.is_callable(f) {
        let d = vm.describe(f);
        return Err(vm.type_error(&format!("{d} is not a function")));
    }
    let items = vm.list_from_array_like(vm.arg(args, 2))?;
    let keep = vm.temp_roots.len();
    vm.temp_roots.extend_from_slice(&items);
    let r = vm.call_value(f, vm.arg(args, 1), &items);
    vm.temp_roots.truncate(keep);
    r
}

fn reflect_construct(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let f = vm.arg(args, 0);
    let is_ctor = |vm: &Vm, v: Value| matches!(v, Value::Object(h) if vm.is_constructor(h));
    if !is_ctor(vm, f) {
        let d = vm.describe(f);
        return Err(vm.type_error(&format!("{d} is not a constructor")));
    }
    let nt = if args.len > 2 { vm.arg(args, 2) } else { f };
    if !is_ctor(vm, nt) {
        let d = vm.describe(nt);
        return Err(vm.type_error(&format!("{d} is not a constructor")));
    }
    let items = vm.list_from_array_like(vm.arg(args, 1))?;
    // A bound function constructs through its target, and a new target equal to the bound
    // function means the target too.
    let (mut f, mut nt) = (f, nt);
    let mut items = items;
    while let Value::Object(h) = f {
        let crate::value::Class::Bound {
            target, args: bound, ..
        } = vm.heap.class(h)
        else {
            break;
        };
        let same = matches!(nt, Value::Object(n) if n == h);
        let mut all = bound.clone();
        all.extend_from_slice(&items);
        items = all;
        f = Value::Object(*target);
        if same {
            nt = f;
        }
    }
    let keep = vm.temp_roots.len();
    vm.temp_roots.extend_from_slice(&items);
    let r = vm.construct_with(f, &items, nt);
    vm.temp_roots.truncate(keep);
    r
}

fn reflect_define_property(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.reflect_target(vm.arg(args, 0), "defineProperty")?;
    let key = vm.to_key(vm.arg(args, 1))?;
    let d = vm.to_desc(vm.arg(args, 2))?;
    let keep = vm.temp_roots.len();
    vm.temp_roots.extend(d.values());
    let r = vm.define_own_property(o, key, &d);
    vm.temp_roots.truncate(keep);
    Ok(Value::Bool(r?))
}

fn reflect_delete_property(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.reflect_target(vm.arg(args, 0), "deleteProperty")?;
    let key = vm.to_key(vm.arg(args, 1))?;
    Ok(Value::Bool(vm.delete_property(o, key)?))
}

fn reflect_get(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let t = vm.arg(args, 0);
    let o = vm.reflect_target(t, "get")?;
    let key = vm.to_key(vm.arg(args, 1))?;
    let receiver = if args.len > 2 { vm.arg(args, 2) } else { t };
    vm.get_obj(o, key, receiver)
}

fn reflect_get_own_property_descriptor(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.reflect_target(vm.arg(args, 0), "getOwnPropertyDescriptor")?;
    let key = vm.to_key(vm.arg(args, 1))?;
    match vm.own_prop(o, key)? {
        Some(p) => vm.descriptor_object(&p),
        None => Ok(Value::Undefined),
    }
}

fn reflect_get_prototype_of(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.reflect_target(vm.arg(args, 0), "getPrototypeOf")?;
    Ok(vm.get_prototype_of(o)?.map_or(Value::Null, Value::Object))
}

fn reflect_has(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.reflect_target(vm.arg(args, 0), "has")?;
    let key = vm.to_key(vm.arg(args, 1))?;
    Ok(Value::Bool(vm.has_property(o, key)?))
}

fn reflect_is_extensible(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.reflect_target(vm.arg(args, 0), "isExtensible")?;
    Ok(Value::Bool(vm.is_extensible_obj(o)?))
}

fn reflect_own_keys(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.reflect_target(vm.arg(args, 0), "ownKeys")?;
    let keys = vm.own_key_list(o, false, KeyKind::All)?;
    vm.keys_array(&keys)
}

fn reflect_prevent_extensions(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.reflect_target(vm.arg(args, 0), "preventExtensions")?;
    Ok(Value::Bool(vm.prevent_extensions_obj(o)?))
}

fn reflect_set(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let t = vm.arg(args, 0);
    let o = vm.reflect_target(t, "set")?;
    let key = vm.to_key(vm.arg(args, 1))?;
    let receiver = if args.len > 3 { vm.arg(args, 3) } else { t };
    let v = vm.arg(args, 2);
    Ok(Value::Bool(vm.set_with_receiver(o, key, v, receiver)?))
}

fn reflect_set_prototype_of(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.reflect_target(vm.arg(args, 0), "setPrototypeOf")?;
    let proto = match vm.arg(args, 1) {
        Value::Object(p) => Some(p),
        Value::Null => None,
        _ => return Err(vm.type_error("Object prototype may only be an Object or null")),
    };
    Ok(Value::Bool(vm.set_prototype(o, proto)?))
}
