//! `Object` statics and the rest of `Object.prototype`.

use super::desc::Desc;
use super::{Argv, Key, Vm, R};
use crate::arena::Handle;
use crate::shape::PropFlags;
use crate::value::{Obj, Value};

impl Vm {
    /// Run `f` with `v` kept alive across any collection it triggers.
    pub(super) fn with_root<T>(&mut self, v: Value, f: impl FnOnce(&mut Vm) -> R<T>) -> R<T> {
        let keep = self.temp_roots.len();
        self.temp_roots.push(v);
        let r = f(self);
        self.temp_roots.truncate(keep);
        r
    }

    pub(super) fn install_object(&mut self, object: Handle<Obj>) -> R<()> {
        let op = self.realm.object_proto;
        for (name, len, f) in [
            ("getOwnPropertyNames", 1, get_own_property_names as super::NativeFn),
            ("getOwnPropertyDescriptor", 2, get_own_property_descriptor),
            ("getOwnPropertyDescriptors", 1, get_own_property_descriptors),
            ("getOwnPropertySymbols", 1, get_own_property_symbols),
            ("defineProperty", 3, define_property),
            ("defineProperties", 2, define_properties),
            ("create", 2, create),
            ("keys", 1, keys),
            ("values", 1, values),
            ("entries", 1, entries),
            ("assign", 2, assign),
            ("setPrototypeOf", 2, set_prototype_of),
            ("preventExtensions", 1, prevent_extensions),
            ("isExtensible", 1, is_extensible),
            ("freeze", 1, freeze),
            ("isFrozen", 1, is_frozen),
            ("seal", 1, seal),
            ("isSealed", 1, is_sealed),
            ("is", 2, is),
            ("hasOwn", 2, has_own),
            ("fromEntries", 1, from_entries),
            ("groupBy", 2, group_by),
        ] {
            self.method(object, name, len, f)?;
        }
        self.method(op, "propertyIsEnumerable", 1, property_is_enumerable)?;
        self.method(op, "toLocaleString", 0, to_locale_string)?;
        self.method(op, "__defineGetter__", 2, legacy_define_getter)?;
        self.method(op, "__defineSetter__", 2, legacy_define_setter)?;
        self.method(op, "__lookupGetter__", 1, legacy_lookup_getter)?;
        self.method(op, "__lookupSetter__", 1, legacy_lookup_setter)?;

        // `__proto__`: an accessor on Object.prototype.
        let getter = self.native("get __proto__", 0, proto_get, false)?;
        let setter = self.native("set __proto__", 1, proto_set, false)?;
        let a = self.atoms.proto;
        self.heap
            .define_accessor(op, a, Some(getter), Some(setter), PropFlags(PropFlags::CONFIGURABLE))?;
        Ok(())
    }

    /// Keep these keys' atoms alive across calls back into script, until `unroot_atoms`.
    pub(super) fn root_keys(&mut self, keys: &[Key]) -> usize {
        let mark = self.temp_atoms.len();
        for k in keys {
            if let Key::Atom(a) = k {
                self.temp_atoms.push(*a);
            }
        }
        mark
    }

    pub(super) fn unroot_atoms(&mut self, mark: usize) {
        self.temp_atoms.truncate(mark);
    }

    /// `CopyDataProperties`: the own enumerable properties of `src` (undefined and null have none)
    /// become plain data properties of `dst`, except those named in `excluded`.
    pub(super) fn copy_data_properties(&mut self, dst: Handle<Obj>, src: Value, excluded: &[Key]) -> R<()> {
        if matches!(src, Value::Undefined | Value::Null | Value::Empty) {
            return Ok(());
        }
        let from = self.to_object(src)?;
        let keys = self.own_key_list(from, false, KeyKind::All)?;
        let atoms = self.root_keys(&keys);
        let r: R<()> = (|| {
            for k in keys {
                if excluded.contains(&k) {
                    continue;
                }
                let Some(p) = self.own_prop(from, k)? else { continue };
                if !p.flags.enumerable() {
                    continue;
                }
                let v = self.get_obj(from, k, Value::Object(from))?;
                self.with_root(v, |vm| vm.define_data(dst, k, v, PropFlags::DEFAULT))?;
            }
            Ok(())
        })();
        self.unroot_atoms(atoms);
        r
    }

    /// Own keys as property keys, optionally only the enumerable ones, filtered by kind.
    pub(super) fn own_key_list(&mut self, h: Handle<Obj>, only_enumerable: bool, kind: KeyKind) -> R<Vec<Key>> {
        if only_enumerable && self.is_proxy(h) {
            return self.proxy_enumerable_keys(h, kind);
        }
        let all = self.own_keys(h)?;
        Ok(all
            .into_iter()
            .filter(|(_, e)| *e || !only_enumerable)
            .map(|(k, _)| k)
            .filter(|k| {
                let sym = matches!(k, Key::Atom(a) if self.heap.atoms.is_symbol(*a));
                match kind {
                    KeyKind::All => true,
                    KeyKind::Strings => !sym,
                    KeyKind::Symbols => sym,
                }
            })
            .collect())
    }

    fn require_object(&mut self, v: Value, what: &str) -> R<Handle<Obj>> {
        match v {
            Value::Object(h) => Ok(h),
            _ => Err(self.type_error(&format!("{what} called on non-object"))),
        }
    }

    /// Build an array of key strings, keeping the array alive as it grows.
    pub(super) fn keys_array(&mut self, keys: &[Key]) -> R<Value> {
        let arr = self.new_array(Vec::new())?;
        self.with_root(Value::Object(arr), |vm| {
            for (i, k) in keys.iter().enumerate() {
                let s = vm.key_value(*k)?;
                vm.heap.array_set(arr, i, s)?;
            }
            Ok(Value::Object(arr))
        })
    }

    /// `ObjectDefineProperties`: validate every descriptor, then define them all.
    fn define_all(&mut self, o: Handle<Obj>, props: Value) -> R<()> {
        let p = self.to_object(props)?;
        self.with_root(Value::Object(p), |vm| {
            let keys = vm.own_key_list(p, false, KeyKind::All)?;
            let keep = vm.temp_roots.len();
            let atoms = vm.root_keys(&keys);
            let mut descs: Vec<(Key, Desc)> = Vec::new();
            let r = (|| {
                for k in keys {
                    let Some(own) = vm.own_prop(p, k)? else { continue };
                    if !own.flags.enumerable() {
                        continue;
                    }
                    let v = vm.get_obj(p, k, Value::Object(p))?;
                    let d = vm.to_desc(v)?;
                    for x in d.values() {
                        vm.temp_roots.push(x);
                    }
                    descs.push((k, d));
                }
                for (k, d) in &descs {
                    vm.define_or_throw(o, *k, d)?;
                }
                Ok(())
            })();
            vm.temp_roots.truncate(keep);
            vm.unroot_atoms(atoms);
            r
        })
    }

    /// `SetIntegrityLevel`: `frozen` also makes data properties read-only.
    pub(super) fn set_integrity(&mut self, o: Handle<Obj>, frozen: bool) -> R<()> {
        if !self.prevent_extensions_obj(o)? {
            return Err(self.type_error("Cannot prevent extensions of this object"));
        }
        let keys = self.own_key_list(o, false, KeyKind::All)?;
        let atoms = self.root_keys(&keys);
        let r = (|| {
            for k in keys {
                let Some(cur) = self.own_prop(o, k)? else { continue };
                let mut d = Desc {
                    configurable: Some(false),
                    ..Desc::default()
                };
                if frozen && !cur.accessor {
                    d.writable = Some(false);
                }
                self.define_or_throw(o, k, &d)?;
            }
            Ok(())
        })();
        self.unroot_atoms(atoms);
        r
    }

    /// `TestIntegrityLevel`.
    fn test_integrity(&mut self, o: Handle<Obj>, frozen: bool) -> R<bool> {
        if self.is_extensible_obj(o)? {
            return Ok(false);
        }
        let keys = self.own_key_list(o, false, KeyKind::All)?;
        let atoms = self.root_keys(&keys);
        let r = (|| {
            for k in keys {
                let Some(cur) = self.own_prop(o, k)? else { continue };
                if cur.flags.configurable() {
                    return Ok(false);
                }
                if frozen && !cur.accessor && cur.flags.writable() {
                    return Ok(false);
                }
            }
            Ok(true)
        })();
        self.unroot_atoms(atoms);
        r
    }

    /// `[[SetPrototypeOf]]`: false when the change is refused.
    pub(super) fn set_prototype(&mut self, o: Handle<Obj>, proto: Option<Handle<Obj>>) -> R<bool> {
        if self.is_proxy(o) {
            return self.proxy_set_prototype_of(o, proto);
        }
        if self.heap.proto_of(o) == proto {
            return Ok(true);
        }
        // Object.prototype is an immutable-prototype exotic object.
        if o == self.realm.object_proto {
            return Ok(false);
        }
        if !self.heap.is_extensible(o) {
            return Ok(false);
        }
        let mut p = proto;
        while let Some(x) = p {
            if x == o {
                return Ok(false);
            }
            // The walk stops at a proxy, whose prototype is not an ordinary one.
            if self.is_proxy(x) {
                break;
            }
            p = self.heap.proto_of(x);
        }
        self.heap.set_proto(o, proto);
        Ok(true)
    }
}

// ---- reading ----------------------------------------------------------------------

/// Which own keys a built-in wants.
#[derive(Clone, Copy)]
pub(super) enum KeyKind {
    All,
    Strings,
    Symbols,
}

fn get_own_property_names(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.to_object(vm.arg(args, 0))?;
    let keys = vm.own_key_list(o, false, KeyKind::Strings)?;
    vm.keys_array(&keys)
}

fn get_own_property_symbols(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.to_object(vm.arg(args, 0))?;
    let keys = vm.own_key_list(o, false, KeyKind::Symbols)?;
    vm.keys_array(&keys)
}

fn get_own_property_descriptor(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.to_object(vm.arg(args, 0))?;
    let key = vm.to_key(vm.arg(args, 1))?;
    match vm.own_prop(o, key)? {
        Some(p) => vm.descriptor_object(&p),
        None => Ok(Value::Undefined),
    }
}

fn get_own_property_descriptors(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.to_object(vm.arg(args, 0))?;
    let result = vm.heap.new_object(Some(vm.realm.object_proto))?;
    vm.with_root(Value::Object(result), |vm| {
        let keys = vm.own_key_list(o, false, KeyKind::All)?;
        let atoms = vm.root_keys(&keys);
        let r = (|| {
            for k in keys {
                if let Some(p) = vm.own_prop(o, k)? {
                    let d = vm.descriptor_object(&p)?;
                    vm.define_data(result, k, d, PropFlags::DEFAULT)?;
                }
            }
            Ok(Value::Object(result))
        })();
        vm.unroot_atoms(atoms);
        r
    })
}

fn keys(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.to_object(vm.arg(args, 0))?;
    let ks = vm.own_key_list(o, true, KeyKind::Strings)?;
    vm.keys_array(&ks)
}

/// `values` and `entries`: the enumerable own properties, read at the time.
fn enumerate(vm: &mut Vm, args: Argv, entries: bool) -> R<Value> {
    let o = vm.to_object(vm.arg(args, 0))?;
    // The keys first: on a proxy that runs its `ownKeys` trap, and a collection in there would
    // free an array only this function holds.
    let keys = vm.own_key_list(o, false, KeyKind::Strings)?;
    let atoms = vm.root_keys(&keys);
    let r = (|| {
        let out = vm.new_array(Vec::new())?;
        vm.with_root(Value::Object(out), |vm| {
            let mut n = 0;
            for k in keys {
                let Some(p) = vm.own_prop(o, k)? else { continue };
                if !p.flags.enumerable() {
                    continue;
                }
                let v = vm.get_obj(o, k, Value::Object(o))?;
                let item = if entries {
                    let pair = vm.new_array(Vec::new())?;
                    vm.with_root(Value::Object(pair), |vm| {
                        let ks = vm.key_value(k)?;
                        vm.heap.array_set(pair, 0, ks)?;
                        vm.heap.array_set(pair, 1, v)?;
                        Ok(())
                    })?;
                    Value::Object(pair)
                } else {
                    v
                };
                vm.heap.array_set(out, n, item)?;
                n += 1;
            }
            Ok(Value::Object(out))
        })
    })();
    vm.unroot_atoms(atoms);
    r
}

fn values(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    enumerate(vm, args, false)
}

fn entries(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    enumerate(vm, args, true)
}

fn has_own(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.to_object(vm.arg(args, 0))?;
    let key = vm.to_key(vm.arg(args, 1))?;
    Ok(Value::Bool(vm.own_prop(o, key)?.is_some()))
}

fn property_is_enumerable(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let key = vm.to_key(vm.arg(args, 0))?;
    let o = vm.to_object(this)?;
    Ok(Value::Bool(vm.own_prop(o, key)?.is_some_and(|p| p.flags.enumerable())))
}

fn to_locale_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let f = vm.get_value(this, Key::Atom(vm.atoms.to_string))?;
    vm.call_value(f, this, &[])
}

// ---- the accessor methods of Annex B ------------------------------------------------------------

fn legacy_define(vm: &mut Vm, this: Value, args: Argv, name: &str, desc: fn(Value) -> Desc) -> R<Value> {
    let o = vm.to_object(this)?;
    let f = vm.arg(args, 1);
    if !vm.is_callable(f) {
        return Err(vm.type_error(&format!("Object.prototype.{name}: the accessor is not a function")));
    }
    vm.with_root(Value::Object(o), |vm| {
        let key = vm.to_key(vm.arg(args, 0))?;
        let mark = vm.root_keys(&[key]);
        let r = vm.define_or_throw(o, key, &desc(f));
        vm.unroot_atoms(mark);
        r.map(|_| Value::Undefined)
    })
}

/// `Object.prototype.__defineGetter__(name, getter)`.
fn legacy_define_getter(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    legacy_define(vm, this, args, "__defineGetter__", |f| Desc {
        get: Some(f),
        enumerable: Some(true),
        configurable: Some(true),
        ..Desc::default()
    })
}

/// `Object.prototype.__defineSetter__(name, setter)`.
fn legacy_define_setter(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    legacy_define(vm, this, args, "__defineSetter__", |f| Desc {
        set: Some(f),
        enumerable: Some(true),
        configurable: Some(true),
        ..Desc::default()
    })
}

/// The accessor half of the nearest property of that name, or `undefined` if it is a data property.
fn legacy_lookup(vm: &mut Vm, this: Value, args: Argv, getter: bool) -> R<Value> {
    let o = vm.to_object(this)?;
    vm.with_root(Value::Object(o), |vm| {
        let key = vm.to_key(vm.arg(args, 0))?;
        let mark = vm.root_keys(&[key]);
        let mut cur = o;
        let r = loop {
            if let Err(t) = vm.heap.budget.charge(1) {
                break Err(t.into());
            }
            // A proxy's traps can drop the last reference to what they returned.
            let step = vm.with_root(Value::Object(cur), |vm| match vm.own_prop(cur, key)? {
                Some(p) => Ok(Err(if getter { p.getter } else { p.setter })),
                None => vm.get_prototype_of(cur).map(Ok),
            });
            match step {
                Err(e) => break Err(e),
                Ok(Ok(Some(p))) => cur = p,
                Ok(Ok(None)) | Ok(Err(None)) => break Ok(Value::Undefined),
                Ok(Err(Some(f))) => break Ok(Value::Object(f)),
            }
        };
        vm.unroot_atoms(mark);
        r
    })
}

/// `Object.prototype.__lookupGetter__(name)`.
fn legacy_lookup_getter(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    legacy_lookup(vm, this, args, true)
}

/// `Object.prototype.__lookupSetter__(name)`.
fn legacy_lookup_setter(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    legacy_lookup(vm, this, args, false)
}

fn is(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let (a, b) = (vm.arg(args, 0), vm.arg(args, 1));
    Ok(Value::Bool(vm.same_value(a, b)?))
}

// ---- defining ---------------------------------------------------------------------

fn define_property(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.require_object(vm.arg(args, 0), "Object.defineProperty")?;
    let key = vm.to_key(vm.arg(args, 1))?;
    let d = vm.to_desc(vm.arg(args, 2))?;
    let keep = vm.temp_roots.len();
    for x in d.values() {
        vm.temp_roots.push(x);
    }
    let r = vm.define_or_throw(o, key, &d);
    vm.temp_roots.truncate(keep);
    r?;
    Ok(Value::Object(o))
}

fn define_properties(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.require_object(vm.arg(args, 0), "Object.defineProperties")?;
    let props = vm.arg(args, 1);
    vm.define_all(o, props)?;
    Ok(Value::Object(o))
}

fn create(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let proto = match vm.arg(args, 0) {
        Value::Object(p) => Some(p),
        Value::Null => None,
        _ => return Err(vm.type_error("Object prototype may only be an Object or null")),
    };
    let o = vm.heap.new_object(proto)?;
    let props = vm.arg(args, 1);
    if !props.is_undefined() {
        vm.with_root(Value::Object(o), |vm| vm.define_all(o, props))?;
    }
    Ok(Value::Object(o))
}

fn assign(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let target = vm.to_object(vm.arg(args, 0))?;
    let t = Value::Object(target);
    for i in 1..args.len {
        let src = vm.arg(args, i);
        if matches!(src, Value::Undefined | Value::Null) {
            continue;
        }
        let from = vm.to_object(src)?;
        let keys = vm.own_key_list(from, false, KeyKind::All)?;
        let atoms = vm.root_keys(&keys);
        let r: R<()> = (|| {
            for k in keys {
                let Some(p) = vm.own_prop(from, k)? else { continue };
                if !p.flags.enumerable() {
                    continue;
                }
                let v = vm.get_obj(from, k, Value::Object(from))?;
                vm.with_root(v, |vm| vm.put_value(t, k, v, true))?;
            }
            Ok(())
        })();
        vm.unroot_atoms(atoms);
        r?;
    }
    Ok(t)
}

fn from_entries(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let iterable = vm.arg(args, 0);
    if matches!(iterable, Value::Undefined | Value::Null) {
        return Err(vm.type_error("Object.fromEntries requires an iterable"));
    }
    let out = vm.heap.new_object(Some(vm.realm.object_proto))?;
    vm.with_root(Value::Object(out), |vm| {
        vm.with_root(iterable, |vm| {
            let (it, next) = vm.get_iterator(iterable)?;
            // `iterate_from` roots the iterator and closes it when the body fails.
            vm.iterate_from(it, next, |vm, item| {
                let Value::Object(pair) = item else {
                    return Err(vm.type_error("Iterator value is not an entry object"));
                };
                let k = vm.get_obj(pair, Key::Index(0), item)?;
                vm.with_root(k, |vm| {
                    let v = vm.get_obj(pair, Key::Index(1), item)?;
                    vm.with_root(v, |vm| {
                        let key = vm.to_key(k)?;
                        vm.define_data(out, key, v, PropFlags::DEFAULT)
                    })
                })
            })?;
            Ok(Value::Object(out))
        })
    })
}

/// `Object.groupBy(items, callback)`.
fn group_by(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let (items, cb) = (vm.arg(args, 0), vm.arg(args, 1));
    if matches!(items, Value::Undefined | Value::Null) {
        let what = vm.describe(items);
        return Err(vm.type_error(&format!("{what} is not iterable")));
    }
    if !vm.is_callable(cb) {
        let what = vm.describe(cb);
        return Err(vm.type_error(&format!("{what} is not a function")));
    }
    // Script never sees this object before it is returned, and it has no prototype, so its own
    // properties can hold the groups while they grow.
    let out = vm.heap.new_object(None)?;
    vm.with_root(Value::Object(out), |vm| {
        let mut k = 0f64;
        vm.iterate(items, |vm, item| {
            let key = vm.call_value(cb, Value::Undefined, &[item, Value::Number(k)])?;
            k += 1.0;
            let key = vm.with_root(key, |vm| vm.to_key(key))?;
            let group = match vm.get_obj(out, key, Value::Object(out))? {
                Value::Object(g) => g,
                _ => {
                    let g = vm.new_array(Vec::new())?;
                    vm.define_data(out, key, Value::Object(g), PropFlags::DEFAULT)?;
                    g
                }
            };
            let n = vm.heap.array_len(group);
            vm.heap.array_set(group, n, item)?;
            Ok(())
        })?;
        Ok(Value::Object(out))
    })
}

// ---- prototypes and extensibility -----------------------------------------------------

fn set_prototype_of(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.arg(args, 0);
    if matches!(o, Value::Undefined | Value::Null) {
        return Err(vm.type_error("Object.setPrototypeOf called on null or undefined"));
    }
    let proto = match vm.arg(args, 1) {
        Value::Object(p) => Some(p),
        Value::Null => None,
        _ => return Err(vm.type_error("Object prototype may only be an Object or null")),
    };
    if let Value::Object(h) = o {
        if !vm.set_prototype(h, proto)? {
            return Err(vm.type_error("Cannot set the prototype of this object"));
        }
    }
    Ok(o)
}

fn proto_get(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let o = vm.to_object(this)?;
    Ok(vm.get_prototype_of(o)?.map_or(Value::Null, Value::Object))
}

fn proto_set(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    if matches!(this, Value::Undefined | Value::Null) {
        return Err(vm.type_error("Object.prototype.__proto__ called on null or undefined"));
    }
    let proto = match vm.arg(args, 0) {
        Value::Object(p) => Some(p),
        Value::Null => None,
        _ => return Ok(Value::Undefined),
    };
    if let Value::Object(h) = this {
        if !vm.set_prototype(h, proto)? {
            return Err(vm.type_error("Cannot set the prototype of this object"));
        }
    }
    Ok(Value::Undefined)
}

fn prevent_extensions(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    if let Value::Object(h) = v {
        if !vm.prevent_extensions_obj(h)? {
            return Err(vm.type_error("Cannot prevent extensions of this object"));
        }
    }
    Ok(v)
}

fn is_extensible(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    match vm.arg(args, 0) {
        Value::Object(h) => Ok(Value::Bool(vm.is_extensible_obj(h)?)),
        _ => Ok(Value::Bool(false)),
    }
}

fn freeze(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    if let Value::Object(h) = v {
        vm.set_integrity(h, true)?;
    }
    Ok(v)
}

fn seal(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    if let Value::Object(h) = v {
        vm.set_integrity(h, false)?;
    }
    Ok(v)
}

fn is_frozen(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    match vm.arg(args, 0) {
        Value::Object(h) => Ok(Value::Bool(vm.test_integrity(h, true)?)),
        _ => Ok(Value::Bool(true)),
    }
}

fn is_sealed(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    match vm.arg(args, 0) {
        Value::Object(h) => Ok(Value::Bool(vm.test_integrity(h, false)?)),
        _ => Ok(Value::Bool(true)),
    }
}
