//! `Object` statics and the rest of `Object.prototype`.

use super::array::MADE_BYTES;
use super::collection::ITEM_BYTES;
use super::desc::Desc;
use super::props::{NAMED_ELEMENT_BYTES, PROP_BYTES};
use super::{Argv, Key, KeyMark, Vm, R};
use crate::arena::Handle;
use crate::atom::Atom;
use crate::budget::Budget;
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Value, STR_BASE};

/// Bytes a name on `temp_atoms` takes.
const ATOM_BYTES: u64 = 8;
/// Bytes a descriptor that waits to be defined takes: in the list, which can have twice the room, and the
/// roots of its values.
const DESC_BYTES: u64 = 224;
/// Bytes of a key and its string in the array that `Object.keys` and the like make.
const KEY_ITEM_BYTES: u64 = 80;
/// What natives keep for keys counts as memory in steps of so many bytes, so a few keys count as nothing.
pub(super) const KEPT_STEP: u64 = 4096;
/// What one of them takes beside its descriptor, at most: a name, a shape and a slot.
const LEAST_KEPT: u64 = 512;

/// Fuel of looking at a property to test or change its attributes. The text of an index has to be
/// made and hashed to find it.
pub(super) fn look_fuel(k: Key) -> u64 {
    1 + 3 * u64::from(matches!(k, Key::Index(_)))
}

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

    /// Keep `a` alive until the native that script called returns, or until `unroot_atoms`. Whoever takes
    /// an atom from the heap itself (`intern`, `atom_of_str`) and runs script before using it calls this.
    #[inline]
    pub(super) fn keep_atom(&mut self, a: Atom) -> R<()> {
        self.temp_atoms.push(a);
        self.count_kept(ATOM_BYTES)
    }

    /// Count `bytes` more that a native keeps in Rust memory for the keys it works on, until `unroot_atoms`.
    #[inline]
    pub(super) fn count_kept(&mut self, bytes: u64) -> R<()> {
        self.kept_bytes += bytes;
        if self.kept_bytes - self.kept_counted >= KEPT_STEP {
            self.reserve_kept()?;
        }
        Ok(())
    }

    #[cold]
    #[inline(never)]
    fn reserve_kept(&mut self) -> R<()> {
        let more = (self.kept_bytes - self.kept_counted) / KEPT_STEP * KEPT_STEP;
        self.heap.reserve_external(more)?;
        self.kept_counted += more;
        Ok(())
    }

    #[cold]
    #[inline(never)]
    fn release_kept(&mut self) {
        let count = self.kept_bytes / KEPT_STEP * KEPT_STEP;
        self.heap.budget.release_external(self.kept_counted - count);
        self.kept_counted = count;
        // A long list of names is not kept for the next call.
        if self.temp_atoms.len() < self.temp_atoms.capacity() / 4 {
            self.temp_atoms.shrink_to(2 * self.temp_atoms.len());
        }
    }

    #[inline]
    pub(super) fn keep_key(&mut self, k: Key) -> R<()> {
        match k {
            Key::Atom(a) => self.keep_atom(a),
            Key::Index(_) => Ok(()),
        }
    }

    /// Keep these keys' atoms alive across calls back into script, until `unroot_atoms`.
    pub(super) fn root_keys(&mut self, keys: &[Key]) -> KeyMark {
        let mark = self.key_mark();
        for k in keys {
            if let Key::Atom(a) = k {
                self.temp_atoms.push(*a);
            }
        }
        mark
    }

    /// The keys kept now, for `unroot_atoms` to go back to.
    #[inline]
    pub(super) fn key_mark(&self) -> KeyMark {
        KeyMark {
            atoms: self.temp_atoms.len(),
            indices: self.listed_indices,
            bytes: self.kept_bytes,
        }
    }

    #[inline]
    pub(super) fn unroot_atoms(&mut self, mark: KeyMark) {
        self.temp_atoms.truncate(mark.atoms);
        self.listed_indices = mark.indices;
        self.kept_bytes = mark.bytes;
        if self.kept_counted > self.kept_bytes {
            self.release_kept();
        }
    }

    /// `CopyDataProperties`: the own enumerable properties of `src` (undefined and null have none)
    /// become plain data properties of `dst`, except those named in `excluded`.
    pub(super) fn copy_data_properties(&mut self, dst: Handle<Obj>, src: Value, excluded: &[Key]) -> R<()> {
        if matches!(src, Value::Undefined | Value::Null | Value::Empty) {
            return Ok(());
        }
        let from = self.to_object(src)?;
        let keep = self.temp_roots.len();
        self.temp_roots.push(Value::Object(from));
        let atoms = self.key_mark();
        let r: R<()> = (|| {
            let keys = self.own_key_list(from, false, KeyKind::All)?;
            for k in keys {
                // The search for `k` in the pattern's names.
                self.heap.budget.charge(Budget::copy_fuel(excluded.len() as u64))?;
                self.last_room(PROP_BYTES);
                if excluded.contains(&k) {
                    continue;
                }
                let Some(p) = self.listed_prop(from, k)? else { continue };
                if !p.flags.enumerable() {
                    self.heap.budget.charge(1)?;
                    continue;
                }
                let v = self.get_obj(from, k, Value::Object(from))?;
                self.with_root(v, |vm| vm.define_data(dst, k, v, PropFlags::DEFAULT))?;
            }
            Ok(())
        })();
        self.unroot_atoms(atoms);
        self.temp_roots.truncate(keep);
        r
    }

    /// Own keys as property keys, optionally only the enumerable ones, filtered by kind.
    pub(super) fn own_key_list(&mut self, h: Handle<Obj>, only_enumerable: bool, kind: KeyKind) -> R<Vec<Key>> {
        if only_enumerable && self.keys_need_asking(h) {
            return self.proxy_enumerable_keys(h, kind);
        }
        let all = self.own_keys_of(h, kind)?;
        // Only a proxy gives keys of another kind.
        let sift = self.is_proxy(h) && matches!(kind, KeyKind::Strings | KeyKind::Symbols);
        let symbols = matches!(kind, KeyKind::Symbols);
        let mut keys: Vec<Key> = all
            .into_iter()
            .filter(|(_, e)| *e || !only_enumerable)
            .map(|(k, _)| k)
            .filter(|k| !sift || symbols == matches!(k, Key::Atom(a) if self.heap.atoms.is_symbol(*a)))
            .collect();
        // The list still has the storage of the longer one it was made from.
        keys.shrink_to_fit();
        Ok(keys)
    }

    fn require_object(&mut self, v: Value, what: &str) -> R<Handle<Obj>> {
        match v {
            Value::Object(h) => Ok(h),
            _ => Err(self.type_error(&format!("{what} called on non-object"))),
        }
    }

    /// Build an array of key strings, keeping the array alive as it grows.
    pub(super) fn keys_array(&mut self, keys: &[Key]) -> R<Value> {
        self.make_room(KEY_ITEM_BYTES * keys.len() as u64);
        let arr = self.new_array(Vec::new())?;
        self.with_root(Value::Object(arr), |vm| {
            for (i, k) in keys.iter().enumerate() {
                let s = vm.key_value_beside(*k, Value::Undefined)?;
                vm.heap.array_set(arr, i, s)?;
            }
            Ok(Value::Object(arr))
        })
    }

    /// Read the descriptor `attributes` and run `f` on it with its values alive throughout.
    pub(super) fn with_desc<T>(&mut self, attributes: Value, f: impl FnOnce(&mut Vm, &Desc) -> R<T>) -> R<T> {
        let keep = self.temp_roots.len();
        let r = self.to_desc(attributes).and_then(|d| {
            self.temp_roots.extend(d.values());
            f(self, &d)
        });
        self.temp_roots.truncate(keep);
        r
    }

    /// `ObjectDefineProperties`: validate every descriptor, then define them all.
    fn define_all(&mut self, o: Handle<Obj>, props: Value) -> R<()> {
        let p = self.to_object(props)?;
        self.with_root(Value::Object(p), |vm| {
            let keys = vm.own_key_list(p, false, KeyKind::All)?;
            let (keep, kept) = (vm.temp_roots.len(), vm.key_mark());
            let mut descs: Vec<(Key, Desc)> = Vec::new();
            let r = (|| {
                for k in keys {
                    let Some(own) = vm.listed_prop(p, k)? else { continue };
                    if !own.flags.enumerable() {
                        vm.heap.budget.charge(1)?;
                        continue;
                    }
                    let v = vm.get_obj(p, k, Value::Object(p))?;
                    let d = vm.to_desc(v)?;
                    for x in d.values() {
                        vm.temp_roots.push(x);
                    }
                    vm.expect_room(KEPT_STEP);
                    vm.last_room(DESC_BYTES + LEAST_KEPT);
                    vm.count_kept(DESC_BYTES)?;
                    descs.push((k, d));
                }
                for (k, d) in &descs {
                    vm.expect_room(KEPT_STEP);
                    vm.last_room(DESC_BYTES + LEAST_KEPT);
                    vm.define_or_throw(o, *k, d)?;
                }
                Ok(())
            })();
            vm.temp_roots.truncate(keep);
            vm.unroot_atoms(kept);
            r
        })
    }

    /// `SetIntegrityLevel`: `frozen` also makes data properties read-only.
    pub(super) fn set_integrity(&mut self, o: Handle<Obj>, frozen: bool) -> R<()> {
        if !self.prevent_extensions_obj(o)? {
            return Err(self.type_error("Cannot prevent extensions of this object"));
        }
        let atoms = self.key_mark();
        let r = (|| {
            // An element of a typed array refuses, so the first one ends this.
            let refused = matches!(self.heap.class(o), Class::Typed { .. }) && self.has_plain_element(o)?;
            let keys = if refused {
                vec![Key::Index(0)]
            } else {
                self.own_key_list(o, false, KeyKind::All)?
            };
            for (i, k) in keys.into_iter().enumerate() {
                self.room_each(i, NAMED_ELEMENT_BYTES);
                self.heap.budget.charge(look_fuel(k))?;
                let mut d = Desc {
                    configurable: Some(false),
                    ..Desc::default()
                };
                if frozen {
                    let Some(cur) = self.own_prop(o, k)? else { continue };
                    if !cur.accessor {
                        d.writable = Some(false);
                    }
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
        // One such element decides, and no list is made of them all.
        if self.has_plain_element(o)? {
            return Ok(false);
        }
        for k in self.own_key_list(o, false, KeyKind::Changeable)? {
            self.heap.budget.charge(look_fuel(k))?;
            let Some(cur) = self.own_prop(o, k)? else { continue };
            if cur.flags.configurable() || (frozen && !cur.accessor && cur.flags.writable()) {
                return Ok(false);
            }
        }
        Ok(true)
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
            // The chain can be as long as the script makes it.
            self.heap.budget.charge(1)?;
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
    /// All that can be other than frozen: not the characters of a String object, however many.
    Changeable,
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
    let key = vm.with_root(Value::Object(o), |vm| vm.to_key(vm.arg(args, 1)))?;
    match vm.own_prop(o, key)? {
        Some(p) => vm.descriptor_object(&p),
        None => Ok(Value::Undefined),
    }
}

fn get_own_property_descriptors(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.to_object(vm.arg(args, 0))?;
    // A wrapper of a string has no other root, and reading its text can collect.
    vm.with_root(Value::Object(o), |vm| {
        let result = vm.heap.new_object(Some(vm.realm.object_proto))?;
        vm.with_root(Value::Object(result), |vm| {
            for (i, k) in vm.own_key_list(o, false, KeyKind::All)?.into_iter().enumerate() {
                vm.room_each(i, MADE_BYTES);
                vm.last_room(MADE_BYTES + PROP_BYTES);
                if let Some(p) = vm.listed_prop(o, k)? {
                    let d = vm.descriptor_object(&p)?;
                    vm.define_data(result, k, d, PropFlags::DEFAULT)?;
                }
            }
            Ok(Value::Object(result))
        })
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
    // A wrapper of a string has no other root, and reading its text can collect.
    vm.with_root(Value::Object(o), |vm| enumerate_object(vm, o, entries))
}

fn enumerate_object(vm: &mut Vm, o: Handle<Obj>, entries: bool) -> R<Value> {
    // The keys first: on a proxy that runs its `ownKeys` trap, and a collection in there would
    // free an array only this function holds.
    let keys = vm.own_key_list(o, false, KeyKind::Strings)?;
    let out = vm.new_array(Vec::new())?;
    vm.with_root(Value::Object(out), |vm| {
        let mut n = 0;
        // An entry has the text of its key as well.
        let each = MADE_BYTES + u64::from(entries) * (STR_BASE + 32);
        for (i, k) in keys.into_iter().enumerate() {
            vm.room_each(i, each);
            let Some(p) = vm.listed_prop(o, k)? else { continue };
            if !p.flags.enumerable() {
                vm.heap.budget.charge(1)?;
                continue;
            }
            let v = vm.get_obj(o, k, Value::Object(o))?;
            let item = if entries {
                let pair = vm.new_array(Vec::new())?;
                vm.with_root(Value::Object(pair), |vm| {
                    let ks = vm.key_value_beside(k, v)?;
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
}

fn values(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    enumerate(vm, args, false)
}

fn entries(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    enumerate(vm, args, true)
}

fn has_own(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.to_object(vm.arg(args, 0))?;
    let key = vm.with_root(Value::Object(o), |vm| vm.to_key(vm.arg(args, 1)))?;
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
        vm.define_or_throw(o, key, &desc(f))?;
        Ok(Value::Undefined)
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
        let mut cur = o;
        loop {
            vm.heap.budget.charge(1)?;
            // A proxy's traps can drop the last reference to what they returned.
            let next = vm.with_root(Value::Object(cur), |vm| match vm.own_prop(cur, key)? {
                Some(p) => Ok(Err(if getter { p.getter } else { p.setter })),
                None => vm.get_prototype_of(cur).map(Ok),
            })?;
            match next {
                Ok(Some(p)) => cur = p,
                Ok(None) | Err(None) => return Ok(Value::Undefined),
                Err(Some(f)) => return Ok(Value::Object(f)),
            }
        }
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
    vm.with_desc(vm.arg(args, 2), |vm, d| vm.define_or_throw(o, key, d))?;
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
        let keep = vm.temp_roots.len();
        vm.temp_roots.push(t);
        vm.temp_roots.push(Value::Object(from));
        let atoms = vm.key_mark();
        let r: R<()> = (|| {
            let keys = vm.own_key_list(from, false, KeyKind::All)?;
            for k in keys {
                vm.last_room(PROP_BYTES);
                let Some(p) = vm.listed_prop(from, k)? else { continue };
                if !p.flags.enumerable() {
                    vm.heap.budget.charge(1)?;
                    continue;
                }
                let v = vm.get_obj(from, k, Value::Object(from))?;
                vm.with_root(v, |vm| vm.put_value(t, k, v, true))?;
            }
            Ok(())
        })();
        vm.unroot_atoms(atoms);
        vm.temp_roots.truncate(keep);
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
                        vm.last_room(PROP_BYTES);
                        let key = vm.to_key_once(k)?;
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
            vm.room_each(k as usize, ITEM_BYTES);
            let key = vm.call_value(cb, Value::Undefined, &[item, Value::Number(k)])?;
            k += 1.0;
            // No script runs until the key is a name of `out`, which keeps it.
            let key = vm.with_root(key, |vm| {
                vm.last_room(ITEM_BYTES + PROP_BYTES);
                vm.to_key_once(key)
            })?;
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

#[cfg(test)]
mod tests {
    use crate::budget::Budget;
    use crate::lang::Outcome;
    use crate::value::Value;
    use crate::vm::Vm;

    /// Run `src` and return its value with the largest number of names the machine had to keep.
    fn run(src: &str) -> (String, usize) {
        let mut vm = Vm::new(Budget::new(u64::MAX, 1 << 30)).unwrap();
        let value = match vm.run_source(src) {
            Outcome::Ok { value } => value,
            other => format!("{other:?}"),
        };
        let left = (vm.temp_atoms.len(), vm.listed_indices, vm.temp_roots.len());
        assert_eq!(left, (0, 0, 0), "{src}");
        (value, vm.temp_atoms.capacity())
    }

    #[test]
    fn one_call_that_makes_a_million_names_does_not_keep_them() {
        let n = if cfg!(debug_assertions) { 50_000 } else { 1_000_000 };
        let (value, kept) = run(&format!(
            "var a = []; for (var i = 0; i < {n}; i++) a.push(['n' + i, i]);
             var o = Object.fromEntries(a); a = 0; o['n' + {n} / 2]"
        ));
        assert_eq!(value, (n / 2).to_string());
        assert!(kept < 100, "{kept}");
        // A list of names that is still in use is kept, once.
        let (value, kept) = run("var o = {}; for (var i = 0; i < 100000; i++) o['n' + i] = i;
            var p = Object.assign({}, o, o, o, o, o); p.n99999");
        assert_eq!(value, "99999");
        assert!(kept < 300_000, "{kept}");
    }

    #[test]
    fn names_are_dropped_on_every_way_out() {
        for src in [
            "var o = {}; for (var i = 0; i < 9999; i++) { 'a' + i in o; o['b' + i % 9] = delete o['c' + i]; } 1",
            "var p = new Proxy({ a: 1, b: 2 }, {}); for (var i = 0; i < 99; i++) { for (var k in p); ({ ...p }); var { a, ...r } = p } 1",
            "var p = new Proxy({}, { ownKeys() { return ['a', 'b', 'a'] } }), n = 0;
             for (var i = 0; i < 99; i++) { try { for (var k in p); } catch (e) { n++ } try { ({ ...p }) } catch (e) { n++ } try { var { z, ...r } = p } catch (e) { n++ } } n === 297 ? 1 : n",
            "var n = 0; for (var i = 0; i < 99; i++) try { Object.defineProperty({}, 'k' + i, { get value() { throw 1 } }) } catch (e) { n++ } n === 99 ? 1 : n",
            "var n = 0; for (var i = 0; i < 99; i++) try { Reflect.get({ get x() { throw 1 } }, 'x') } catch (e) { n++ } n === 99 ? 1 : n",
            "function f(s) { return s`a${1}b` } for (var i = 0; i < 99; i++) f(x => 1); 1",
            "class A { ['m' + 1]() {} get ['g' + 1]() { return 1 } ['f' + 1] = 1; static ['s' + 1] = 2 } new A().g1",
        ] {
            let (value, kept) = run(src);
            assert_eq!(value, "1", "{src}");
            assert!(kept < 100, "{src}: {kept}");
        }
    }

    #[test]
    fn index_keys_are_counted_and_not_kept() {
        // Every collection walks what is kept. Script runs, and names are made, while the list is held.
        for list in [
            "new String('x'.repeat(100000))",
            "new Array(100000).fill(1)",
            "new Uint8Array(100000)",
        ] {
            let (value, kept) = run(&format!(
                "var n = 0, o = new Proxy({list}, {{ getOwnPropertyDescriptor(t, k) {{ n++; throw k }} }});
                 try {{ Object.keys(o) }} catch (e) {{ e + n }}"
            ));
            assert_eq!(value, "\"01\"", "{list}");
            assert!(kept < 100, "{list}: {kept}");
        }
        let mut vm = Vm::new(Budget::new(u64::MAX, 1 << 30)).unwrap();
        let elems = vec![Value::Null; 3];
        let a = vm.new_array(elems).unwrap();
        let mark = vm.key_mark();
        for n in 1..4 {
            vm.own_keys(a).unwrap();
            // `length` has a permanent atom.
            assert_eq!((vm.temp_atoms.len(), vm.listed_indices), (0, 4 * n));
        }
        vm.unroot_atoms(mark);
        assert_eq!((vm.temp_atoms.len(), vm.listed_indices), (0, 0));
    }

    #[test]
    fn a_list_of_names_needs_room() {
        let mut vm = Vm::new(Budget::new(u64::MAX, 1 << 20)).unwrap();
        let (a, room) = (vm.atoms.length, (1 << 20) - vm.heap.budget.mem_used());
        while vm.keep_atom(a).is_ok() {}
        let kept = vm.temp_atoms.len() as u64 * super::ATOM_BYTES;
        assert!(kept > room && kept <= room + 4096, "{kept} {room}");
    }
}
