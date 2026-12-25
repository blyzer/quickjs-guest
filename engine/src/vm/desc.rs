//! Property descriptors: `ToPropertyDescriptor`, `FromPropertyDescriptor`, and
//! `ValidateAndApplyPropertyDescriptor`, the rules behind `Object.defineProperty`.
//!
//! Arrays keep their elements densely with default attributes, so an element
//! given anything else, and a read-only `length`, end the run as unsupported
//! instead of being guessed.

use super::buffer::TaKey;
use super::props::OwnProp;
use super::{Key, Vm, R};
use crate::arena::Handle;
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Value};

/// A property descriptor whose fields may each be absent.
#[derive(Clone, Copy, Default, Debug)]
pub struct Desc {
    pub value: Option<Value>,
    /// `Undefined` or a callable.
    pub get: Option<Value>,
    pub set: Option<Value>,
    pub writable: Option<bool>,
    pub enumerable: Option<bool>,
    pub configurable: Option<bool>,
}

impl Desc {
    pub fn is_accessor(&self) -> bool {
        self.get.is_some() || self.set.is_some()
    }

    pub fn is_data(&self) -> bool {
        self.value.is_some() || self.writable.is_some()
    }

    /// A data descriptor with every field present.
    pub fn data(value: Value, flags: PropFlags) -> Desc {
        Desc {
            value: Some(value),
            writable: Some(flags.writable()),
            enumerable: Some(flags.enumerable()),
            configurable: Some(flags.configurable()),
            ..Desc::default()
        }
    }

    /// The values a collection must keep alive while the descriptor is held.
    pub fn values(&self) -> impl Iterator<Item = Value> {
        [self.value, self.get, self.set].into_iter().flatten()
    }
}

impl Vm {
    /// `ToPropertyDescriptor`. The caller roots what it holds (`Desc::values`) before script runs again.
    pub fn to_desc(&mut self, v: Value) -> R<Desc> {
        let Value::Object(h) = v else {
            let what = self.describe(v);
            return Err(self.type_error(&format!("Property description must be an object: {what}")));
        };
        // Each field may be a getter: a value read early must outlive the later ones, and so must `v`, which
        // can be fresh.
        let keep = self.temp_roots.len();
        self.temp_roots.push(v);
        let d = self.read_desc(h, v);
        self.temp_roots.truncate(keep);
        d
    }

    fn read_desc(&mut self, h: Handle<Obj>, v: Value) -> R<Desc> {
        let mut d = Desc::default();
        let a = self.atoms;
        if self.has_property(h, Key::Atom(a.enumerable))? {
            let x = self.get_obj(h, Key::Atom(a.enumerable), v)?;
            d.enumerable = Some(self.to_boolean(x));
        }
        if self.has_property(h, Key::Atom(a.configurable))? {
            let x = self.get_obj(h, Key::Atom(a.configurable), v)?;
            d.configurable = Some(self.to_boolean(x));
        }
        if self.has_property(h, Key::Atom(a.value))? {
            let x = self.get_obj(h, Key::Atom(a.value), v)?;
            self.temp_roots.push(x);
            d.value = Some(x);
        }
        if self.has_property(h, Key::Atom(a.writable))? {
            let x = self.get_obj(h, Key::Atom(a.writable), v)?;
            d.writable = Some(self.to_boolean(x));
        }
        if self.has_property(h, Key::Atom(a.get))? {
            let f = self.get_obj(h, Key::Atom(a.get), v)?;
            if !f.is_undefined() && !self.is_callable(f) {
                return Err(self.type_error("Getter must be a function"));
            }
            self.temp_roots.push(f);
            d.get = Some(f);
        }
        if self.has_property(h, Key::Atom(a.set))? {
            let f = self.get_obj(h, Key::Atom(a.set), v)?;
            if !f.is_undefined() && !self.is_callable(f) {
                return Err(self.type_error("Setter must be a function"));
            }
            d.set = Some(f);
        }
        if d.is_accessor() && d.is_data() {
            return Err(self.type_error(
                "Invalid property descriptor. Cannot both specify accessors and a value or writable attribute",
            ));
        }
        Ok(d)
    }

    /// `FromPropertyDescriptor` for an own property found by `own_prop`.
    pub(super) fn descriptor_object(&mut self, p: &OwnProp) -> R<Value> {
        let o = self.heap.new_object(Some(self.realm.object_proto))?;
        let keep = self.temp_roots.len();
        self.temp_roots.push(Value::Object(o));
        let r = self.fill_descriptor(o, p);
        self.temp_roots.truncate(keep);
        r?;
        Ok(Value::Object(o))
    }

    fn fill_descriptor(&mut self, o: Handle<Obj>, p: &OwnProp) -> R<()> {
        let a = self.atoms;
        let d = PropFlags::DEFAULT;
        if p.accessor {
            let g = p.getter.map_or(Value::Undefined, Value::Object);
            let s = p.setter.map_or(Value::Undefined, Value::Object);
            self.define_data(o, Key::Atom(a.get), g, d)?;
            self.define_data(o, Key::Atom(a.set), s, d)?;
        } else {
            self.define_data(o, Key::Atom(a.value), p.value, d)?;
            self.define_data(o, Key::Atom(a.writable), Value::Bool(p.flags.writable()), d)?;
        }
        self.define_data(o, Key::Atom(a.enumerable), Value::Bool(p.flags.enumerable()), d)?;
        self.define_data(o, Key::Atom(a.configurable), Value::Bool(p.flags.configurable()), d)?;
        Ok(())
    }

    /// `SameValue`: like `===` except NaN equals NaN and +0 differs from -0.
    pub fn same_value(&mut self, a: Value, b: Value) -> R<bool> {
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => Ok(if x.is_nan() {
                y.is_nan()
            } else {
                x == y && x.is_sign_negative() == y.is_sign_negative()
            }),
            _ => self.strict_equals(a, b),
        }
    }

    pub(super) fn handle_of(v: Value) -> Option<Handle<Obj>> {
        match v {
            Value::Object(h) => Some(h),
            _ => None,
        }
    }

    /// `[[DefineOwnProperty]]`: false when the rules refuse the change.
    pub fn define_own_property(&mut self, h: Handle<Obj>, key: Key, d: &Desc) -> R<bool> {
        if self.is_proxy(h) {
            return self.proxy_define_own_property(h, key, d);
        }
        if matches!(self.heap.class(h), Class::Arguments { .. }) {
            return self.arguments_define(h, key, d);
        }
        if let Class::Namespace(m) = self.heap.class(h) {
            let m = *m;
            if self.ns_has(m, key) {
                return self.ns_define(m, key, d);
            }
        }
        if matches!(self.heap.class(h), Class::Typed { .. }) {
            match self.ta_key(h, key)? {
                TaKey::Ordinary => {}
                TaKey::Invalid => return Ok(false),
                TaKey::Index(i) if self.ta_immutable(h) => {
                    // Only a descriptor that changes nothing is accepted.
                    if d.configurable == Some(true)
                        || d.enumerable == Some(false)
                        || d.is_accessor()
                        || d.writable == Some(true)
                    {
                        return Ok(false);
                    }
                    let Some(v) = d.value else { return Ok(true) };
                    let now = self.ta_element(h, i)?;
                    return self.same_value(v, now);
                }
                TaKey::Index(_) => {
                    if d.configurable == Some(false)
                        || d.enumerable == Some(false)
                        || d.is_accessor()
                        || d.writable == Some(false)
                    {
                        return Ok(false);
                    }
                    if let Some(v) = d.value {
                        self.ta_set_element(h, key, v)?;
                    }
                    return Ok(true);
                }
            }
        }
        self.define_own_property_core(h, key, d)
    }

    /// The ordinary `ValidateAndApplyPropertyDescriptor`, with the exotic arrays and strings.
    pub(super) fn define_own_property_core(&mut self, h: Handle<Obj>, key: Key, d: &Desc) -> R<bool> {
        let is_array = matches!(self.heap.class(h), Class::Array { .. });
        if is_array && key == Key::Atom(self.atoms.length) {
            return self.array_define_length(h, d);
        }
        let cur = self.own_prop(h, key)?;
        let Some(cur) = cur else {
            if !self.heap.is_extensible(h) {
                return Ok(false);
            }
            if let (true, Key::Index(i)) = (is_array, key) {
                // A new element past a read-only `length` is refused.
                if i >= self.heap.array_length(h) && self.heap.array_len_ro(h) {
                    return Ok(false);
                }
            }
            return self.create_with(h, key, d);
        };

        // ValidateAndApplyPropertyDescriptor, for a property that exists.
        let cur_enum = cur.flags.enumerable();
        let cur_conf = cur.flags.configurable();
        if !cur_conf {
            if d.configurable == Some(true) {
                return Ok(false);
            }
            if d.enumerable.is_some_and(|e| e != cur_enum) {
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
        }

        // What the property becomes.
        let kind_change = (d.is_accessor() && !cur.accessor) || (d.is_data() && cur.accessor);
        let enumerable = d.enumerable.unwrap_or(cur_enum);
        let configurable = d.configurable.unwrap_or(cur_conf);
        let to_accessor = d.is_accessor() || (cur.accessor && !kind_change);

        // The exotic properties that live outside the shape.
        if let Class::Primitive(Value::String(s)) = self.heap.class(h) {
            let len = self.heap.str_len(*s);
            let own = match key {
                Key::Index(i) => i < len,
                Key::Atom(a) => a == self.atoms.length,
            };
            if own {
                // Non-configurable and non-writable: validation said the request changes nothing.
                return Ok(true);
            }
        }
        if to_accessor {
            let getter = match d.get {
                Some(g) => Self::handle_of(g),
                None if kind_change => None,
                None => cur.getter,
            };
            let setter = match d.set {
                Some(s) => Self::handle_of(s),
                None if kind_change => None,
                None => cur.setter,
            };
            let flags = Self::flags_of(false, enumerable, configurable);
            self.define_accessor_prop(h, key, getter, setter, flags)?;
        } else {
            let value = match d.value {
                Some(v) => v,
                None if kind_change => Value::Undefined,
                None => cur.value,
            };
            let writable = d
                .writable
                .unwrap_or(if kind_change { false } else { cur.flags.writable() });
            self.define_data(h, key, value, Self::flags_of(writable, enumerable, configurable))?;
        }
        Ok(true)
    }

    pub(super) fn flags_of(writable: bool, enumerable: bool, configurable: bool) -> PropFlags {
        let mut f = 0;
        if writable {
            f |= PropFlags::WRITABLE;
        }
        if enumerable {
            f |= PropFlags::ENUMERABLE;
        }
        if configurable {
            f |= PropFlags::CONFIGURABLE;
        }
        PropFlags(f)
    }

    /// Create a property that does not exist yet; absent fields default to false.
    fn create_with(&mut self, h: Handle<Obj>, key: Key, d: &Desc) -> R<bool> {
        let enumerable = d.enumerable.unwrap_or(false);
        let configurable = d.configurable.unwrap_or(false);
        if d.is_accessor() {
            let flags = Self::flags_of(false, enumerable, configurable);
            let get = d.get.and_then(Self::handle_of);
            let set = d.set.and_then(Self::handle_of);
            self.define_accessor_prop(h, key, get, set, flags)?;
        } else {
            let writable = d.writable.unwrap_or(false);
            let flags = Self::flags_of(writable, enumerable, configurable);
            self.define_data(h, key, d.value.unwrap_or(Value::Undefined), flags)?;
        }
        Ok(true)
    }

    /// `ArraySetLength`, which is how an array's `length` is defined and assigned.
    pub(super) fn array_define_length(&mut self, h: Handle<Obj>, d: &Desc) -> R<bool> {
        // The conversions run script, and in `a.length = v` nobody else holds the array or the value.
        let keep = self.temp_roots.len();
        self.temp_roots.push(Value::Object(h));
        self.temp_roots.extend(d.value);
        let r = self.array_set_length_held(h, d);
        self.temp_roots.truncate(keep);
        r
    }

    fn array_set_length_held(&mut self, h: Handle<Obj>, d: &Desc) -> R<bool> {
        // The value is converted twice, as the specification says, before anything is checked.
        let new_len = match d.value {
            Some(v) => {
                let n32 = super::ops::to_uint32(self.to_number(v)?);
                let num = self.to_number(v)?;
                if n32 as f64 != num {
                    return Err(self.range_error("Invalid array length"));
                }
                Some(n32)
            }
            None => None,
        };
        if d.configurable == Some(true) || d.enumerable == Some(true) || d.is_accessor() {
            return Ok(false);
        }
        if self.heap.array_len_ro(h) {
            if d.writable == Some(true) {
                return Ok(false);
            }
            return Ok(new_len.is_none_or(|n| n == self.heap.array_length(h)));
        }
        let mut ok = true;
        if let Some(n) = new_len {
            ok = self.array_truncate(h, n)?;
        }
        if d.writable == Some(false) {
            self.heap.array_make_len_ro(h);
        }
        Ok(ok)
    }

    /// `Object.defineProperty` semantics: refused changes are a `TypeError`.
    pub fn define_or_throw(&mut self, h: Handle<Obj>, key: Key, d: &Desc) -> R<()> {
        if self.define_own_property(h, key, d)? {
            Ok(())
        } else {
            let k = self.key_text(key);
            Err(self.type_error(&format!("Cannot redefine property: {k}")))
        }
    }
}
