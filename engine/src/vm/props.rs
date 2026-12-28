//! Objects: property lookup along the prototype chain with accessors, array and
//! string exotics, key conversion, and the errors the engine itself throws.

use super::buffer::TaKey;
use super::code::Code;
use super::desc::Desc;
use super::object::{look_fuel, KeyKind};
use super::{Ex, Key, Vm, R};
use crate::arena::Handle;
use crate::atom::{Atom, ATOM_BASE};
use crate::heap::{list_fuel, SetResult, DICT_THRESHOLD};
use crate::shape::{PropFlags, SHAPE_BASE, SHAPE_INDEX_ENTRY, SHAPE_KEY, SHAPE_TRANSITION};
use crate::value::{Class, Obj, Value, SLOT_BYTES, STR_BASE};

/// What an element counts for as a property: a name, a key with its place in the index, and a slot.
pub(super) const NAMED_ELEMENT_BYTES: u64 = ATOM_BASE + SHAPE_KEY + SHAPE_INDEX_ENTRY + SLOT_BYTES;

/// The most that one more property takes: its name, and a shape with all the keys up to `DICT_THRESHOLD`, after which it is far less.
pub(super) const PROP_BYTES: u64 =
    NAMED_ELEMENT_BYTES + SHAPE_BASE + SHAPE_TRANSITION + (DICT_THRESHOLD as u64 + 1) * (SHAPE_KEY + SHAPE_INDEX_ENTRY);

/// The most that `n` elements of an array need to become properties. Up to `DICT_THRESHOLD` keys each one also makes a shape,
/// with all the keys so far.
fn named_elements_bytes(n: usize) -> u64 {
    let (n, shapes) = (n as u64, n.min(DICT_THRESHOLD) as u64);
    n * NAMED_ELEMENT_BYTES
        + shapes * (SHAPE_BASE + SHAPE_TRANSITION)
        + shapes * (shapes + 1) / 2 * (SHAPE_KEY + SHAPE_INDEX_ENTRY)
}

/// An own property as seen through the exotic objects.
pub(super) struct OwnProp {
    pub value: Value,
    pub getter: Option<Handle<Obj>>,
    pub setter: Option<Handle<Obj>>,
    pub flags: PropFlags,
    pub accessor: bool,
}

impl OwnProp {
    pub(super) fn data(value: Value, flags: PropFlags) -> OwnProp {
        OwnProp {
            value,
            getter: None,
            setter: None,
            flags,
            accessor: false,
        }
    }
}

/// Largest array this engine builds densely.
pub const MAX_DENSE_LEN: usize = 1 << 24;
/// An element this far past the dense part is stored as a property instead, and a fresh
/// `new Array(n)` of at most this many is materialized as holes.
pub const DENSE_GAP: usize = 1 << 12;

/// Bytes a listed key takes: in the list, and to keep it alive.
pub(super) const KEY_BYTES: u64 = 16;
/// Copying a name of so many units is worth a look at the room for it.
const LONG_NAME: usize = 256;
/// A list of keys that takes no more bytes than this is not worth a look at the room for it.
const ROOMY_KEYS: u64 = 4096;
/// Array elements, typed array elements and characters of a string that are listed for one fuel.
/// They are not looked up, unlike the keys of a shape.
const ELEMENTS_PER_FUEL: u64 = 8;

/// What an array element holds when it is defined with attributes.
#[derive(Clone, Copy)]
pub(super) enum ElemSlot {
    Data(Value),
    Accessor(Option<Handle<Obj>>, Option<Handle<Obj>>),
}

impl Vm {
    // ---- errors -------------------------------------------------------------

    pub fn make_error(&mut self, proto: Handle<Obj>, msg: &str) -> R<Value> {
        let class = self.error_class()?;
        let o = self.heap.new_object_of(Some(proto), class)?;
        if !msg.is_empty() {
            // The parts a script chose are cut already, but a message of the parser can repeat what it read.
            const MAX_MESSAGE: usize = 4096;
            let cut = (0..=MAX_MESSAGE.min(msg.len()))
                .rev()
                .find(|&i| msg.is_char_boundary(i));
            let m = self.heap.new_str_from(&msg[..cut.unwrap_or(0)])?;
            let flags = PropFlags(PropFlags::WRITABLE | PropFlags::CONFIGURABLE);
            self.heap.define(o, self.atoms.message, Value::String(m), flags)?;
        }
        Ok(Value::Object(o))
    }

    fn error(&mut self, proto: Handle<Obj>, msg: &str) -> Ex {
        match self.make_error(proto, msg) {
            Ok(v) => Ex::Throw(v),
            Err(e) => e,
        }
    }

    pub fn type_error(&mut self, msg: &str) -> Ex {
        self.error(self.realm.type_error_proto, msg)
    }

    pub fn range_error(&mut self, msg: &str) -> Ex {
        self.error(self.realm.range_error_proto, msg)
    }

    /// The error for calls and other recursion nested too deeply, in the words of the host.
    #[cold]
    pub(super) fn stack_overflow(&mut self) -> Ex {
        self.range_error(self.overflow_text)
    }

    pub fn reference_error(&mut self, msg: &str) -> Ex {
        self.error(self.realm.reference_error_proto, msg)
    }

    pub fn syntax_error(&mut self, msg: &str) -> Ex {
        self.error(self.realm.syntax_error_proto, msg)
    }

    /// The name `key` for a message.
    pub fn key_text(&self, key: Key) -> String {
        match key {
            Key::Index(i) => i.to_string(),
            Key::Atom(a) if self.heap.atoms.is_symbol(a) => {
                format!("Symbol({})", self.heap.symbol_description_text(a))
            }
            Key::Atom(a) => self.heap.atom_chars(a).excerpt(),
        }
    }

    // ---- keys ---------------------------------------------------------------

    pub fn key_atom(&mut self, key: Key) -> R<Atom> {
        match key {
            Key::Atom(a) => Ok(a),
            Key::Index(i) => Ok(self.heap.intern(&i.to_string())?),
        }
    }

    /// The atom of `key` if there is one: `None` says that no ordinary object has the property. To make a name
    /// for the question would fill the memory while a method looks at the places of an array-like that has
    /// few: names are freed by a collection, and none runs before the method returns.
    #[inline(always)]
    fn known_atom(&self, key: Key) -> Option<Atom> {
        match key {
            Key::Atom(a) => Some(a),
            Key::Index(i) => self.known_index(i),
        }
    }

    #[inline(never)]
    fn known_index(&self, i: u32) -> Option<Atom> {
        if !self.heap.atoms.has_index_atoms() {
            return None;
        }
        self.heap.atoms.lookup(&crate::chars::Chars::from_text(&i.to_string()))
    }

    /// `key` as a value, with room made for the copy of a long name: a collection can run first, and nothing
    /// but `v` is kept for the caller.
    pub(super) fn key_value_beside(&mut self, key: Key, v: Value) -> R<Value> {
        if let Key::Atom(a) = key {
            let long = !self.heap.atoms.is_symbol(a) && self.heap.atom_chars(a).len() >= LONG_NAME;
            if long || (cfg!(debug_assertions) && self.heap.is_stressed()) {
                let bytes = 2 * self.heap.atom_chars(a).len() as u64;
                self.room_beside(v, bytes);
            }
        }
        // The text of an index, or of a short name.
        self.last_room_beside(v, 2 * (STR_BASE + LONG_NAME as u64));
        self.key_value(key)
    }

    /// `key` as a value. Nothing is collected for it.
    pub fn key_value(&mut self, key: Key) -> R<Value> {
        let a = match key {
            Key::Atom(a) => a,
            // The string alone will do.
            Key::Index(i) => {
                self.heap.budget.charge(1)?;
                let c = crate::chars::Chars::from_text(&i.to_string());
                return Ok(Value::String(self.heap.new_str(c)?));
            }
        };
        if self.heap.atoms.is_symbol(a) {
            return Ok(Value::Symbol(a));
        }
        let c = self.heap.atom_chars(a).clone();
        Ok(Value::String(self.heap.new_str(c)?))
    }

    // ---- own properties -------------------------------------------------------

    /// `[[GetOwnProperty]]`: a proxy asks its trap, everything else looks in its own table.
    #[inline]
    pub(super) fn own_prop(&mut self, h: Handle<Obj>, key: Key) -> R<Option<OwnProp>> {
        self.own_prop_impl::<true>(h, key)
    }

    /// The own property of an object that is not a proxy. A proxy has no table of its own, so
    /// this finds nothing on one; the lookup loops that use it check for a proxy only when they
    /// step on to a prototype, which keeps the common hit free of the test.
    #[inline]
    pub(super) fn own_prop_ordinary(&mut self, h: Handle<Obj>, key: Key) -> R<Option<OwnProp>> {
        self.own_prop_impl::<false>(h, key)
    }

    /// Both lookups, compiled twice: `PROXY` decides whether a proxy asks its trap or reads as
    /// an object with nothing in it. The test is one more arm of the match on the class, so it
    /// costs an ordinary object nothing.
    fn own_prop_impl<const PROXY: bool>(&mut self, h: Handle<Obj>, key: Key) -> R<Option<OwnProp>> {
        match self.heap.class(h) {
            Class::Proxy { .. } if PROXY => return self.proxy_get_own_property(h, key),
            Class::Array {
                elems,
                len,
                sparse,
                len_ro,
            } => match key {
                Key::Index(i) if (i as usize) < elems.len() => {
                    return Ok(match elems[i as usize] {
                        v if !v.is_empty() => Some(OwnProp::data(v, PropFlags::DEFAULT)),
                        _ => None,
                    });
                }
                // Past the dense part and nothing is stored as a property: a hole.
                Key::Index(_) if !*sparse => return Ok(None),
                Key::Atom(a) if a == self.atoms.length => {
                    let flags = if *len_ro {
                        PropFlags::FROZEN_HIDDEN
                    } else {
                        PropFlags(PropFlags::WRITABLE)
                    };
                    return Ok(Some(OwnProp::data(Value::Number(*len as f64), flags)));
                }
                _ => {}
            },
            Class::Typed { .. } => match self.ta_key(h, key)? {
                TaKey::Index(i) => {
                    let v = self.ta_element(h, i)?;
                    let flags = if self.ta_immutable(h) {
                        PropFlags(PropFlags::ENUMERABLE)
                    } else {
                        PropFlags::DEFAULT
                    };
                    return Ok(Some(OwnProp::data(v, flags)));
                }
                TaKey::Invalid => return Ok(None),
                TaKey::Ordinary => {}
            },
            Class::Namespace(m) => {
                if let Some(p) = self.ns_own_prop(*m, key)? {
                    return Ok(Some(p));
                }
            }
            Class::Primitive(Value::String(s)) => {
                let s = *s;
                match key {
                    Key::Index(i) if i < self.heap.str_len(s) => {
                        let c = self.flat_in_room(s)?;
                        let ch = crate::chars::Chars::from_units(&[c.unit(i as usize)]);
                        let v = Value::String(self.heap.new_str(ch)?);
                        return Ok(Some(OwnProp::data(v, PropFlags(PropFlags::ENUMERABLE))));
                    }
                    Key::Atom(a) if a == self.atoms.length => {
                        let n = Value::Number(self.heap.str_len(s) as f64);
                        return Ok(Some(OwnProp::data(n, PropFlags::FROZEN_HIDDEN)));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        let Some(atom) = self.known_atom(key) else {
            return Ok(None);
        };
        let Some((v, flags)) = self.heap.get_own(h, atom) else {
            return Ok(None);
        };
        if !flags.accessor() {
            // A mapped argument reads its parameter.
            let v = match self.heap.class(h) {
                Class::Arguments { .. } => self.arg_mapped_value(h, key).unwrap_or(v),
                _ => v,
            };
            return Ok(Some(OwnProp::data(v, flags)));
        }
        let (getter, setter) = match v {
            Value::Object(p) => match self.heap.class(p) {
                Class::Accessor { get, set } => (*get, *set),
                _ => (None, None),
            },
            _ => (None, None),
        };
        Ok(Some(OwnProp {
            value: Value::Undefined,
            getter,
            setter,
            flags,
            accessor: true,
        }))
    }

    /// True when nothing on `h`'s prototype chain can intercept an index write: every prototype
    /// is a dense array (its elements are plain writable data) or an ordinary object while no
    /// atom spells an index. A chain longer than a class hierarchy ever is gives false: the general
    /// path walks it, and is charged for it.
    pub(super) fn protos_inert_for_index(&self, h: Handle<Obj>) -> bool {
        const LONG: usize = 32;
        let mut cur = h;
        let mut hops = 0;
        while let Some(p) = self.heap.proto_of(cur) {
            hops += 1;
            if hops > LONG {
                return false;
            }
            match self.heap.class(p) {
                Class::Array { sparse: false, .. } => {}
                Class::Ordinary | Class::Function { .. } | Class::Native(_) if !self.heap.atoms.has_index_atoms() => {}
                _ => return false,
            }
            cur = p;
        }
        true
    }

    /// `protos_inert_for_index` for an array with the prototypes it was made with, `Array.prototype` and
    /// `Object.prototype`, whose own prototype never changes. False for any other.
    #[inline(always)]
    pub(super) fn has_plain_array_protos(&self, h: Handle<Obj>) -> bool {
        let ap = self.realm.array_proto;
        self.heap.proto_of(h) == Some(ap)
            && self.heap.is_bare_array_under(ap, self.realm.object_proto)
            && !self.heap.atoms.has_index_atoms()
    }

    // ---- get ----------------------------------------------------------------

    /// `[[Get]]` on an object, with `receiver` as `this` for getters.
    pub fn get_obj(&mut self, h: Handle<Obj>, key: Key, receiver: Value) -> R<Value> {
        let mut cur = h;
        loop {
            self.heap.budget.charge(1)?;
            // A typed array answers every numeric key itself, and never asks its prototypes.
            if let Class::Typed { .. } = self.heap.class(cur) {
                match self.ta_key(cur, key)? {
                    TaKey::Index(i) => return self.ta_element(cur, i),
                    TaKey::Invalid => return Ok(Value::Undefined),
                    TaKey::Ordinary => {}
                }
            }
            if let Some(p) = self.own_prop_ordinary(cur, key)? {
                if !p.accessor {
                    return Ok(p.value);
                }
                return match p.getter {
                    Some(g) => self.call_value(Value::Object(g), receiver, &[]),
                    None => Ok(Value::Undefined),
                };
            }
            // Nothing here. A proxy has no table, so this is where one is told apart.
            if let Class::Proxy { .. } = self.heap.class(cur) {
                return self.proxy_get(cur, key, receiver);
            }
            match self.heap.proto_of(cur) {
                Some(p) => cur = p,
                None => return Ok(Value::Undefined),
            }
        }
    }

    /// `base[key]` for any base value.
    pub fn get_value(&mut self, base: Value, key: Key) -> R<Value> {
        let proto = match base {
            Value::Object(h) => return self.get_obj(h, key, base),
            Value::String(s) => {
                match key {
                    Key::Index(i) if i < self.heap.str_len(s) => {
                        let c = self.flat_in_room(s)?;
                        let ch = crate::chars::Chars::from_units(&[c.unit(i as usize)]);
                        return Ok(Value::String(self.heap.new_str(ch)?));
                    }
                    Key::Atom(a) if a == self.atoms.length => {
                        return Ok(Value::Number(self.heap.str_len(s) as f64));
                    }
                    _ => {}
                }
                self.realm.string_proto
            }
            Value::Number(_) => self.realm.number_proto,
            Value::Bool(_) => self.realm.boolean_proto,
            Value::Symbol(_) => self.realm.symbol_proto,
            Value::BigInt(_) => self.realm.bigint_proto,
            Value::Undefined | Value::Null | Value::Empty => {
                let what = if matches!(base, Value::Null) {
                    "null"
                } else {
                    "undefined"
                };
                let k = self.key_text(key);
                return Err(self.type_error(&format!("Cannot read properties of {what} (reading '{k}')")));
            }
        };
        self.get_obj(proto, key, base)
    }

    // ---- set ----------------------------------------------------------------

    fn write_own(&mut self, h: Handle<Obj>, key: Key, v: Value) -> R<bool> {
        if matches!(self.heap.class(h), Class::Array { .. }) {
            match key {
                Key::Index(i) => {
                    self.array_store(h, i, v)?;
                    return Ok(true);
                }
                Key::Atom(a) if a == self.atoms.length => return self.set_array_length(h, v),
                _ => {}
            }
        }
        let a = self.key_atom(key)?;
        let r = self.heap.set(h, a, v)?;
        if matches!(self.heap.class(h), Class::Arguments { .. }) {
            self.arg_write(h, key, v);
        }
        match r {
            SetResult::Done | SetResult::ReadOnly | SetResult::NotExtensible => Ok(true),
        }
    }

    /// Store a plain element (writable, enumerable, configurable), which exists already or
    /// may be created. The caller has checked `length` is writable if `i` is past it.
    pub(super) fn array_store(&mut self, h: Handle<Obj>, i: u32, v: Value) -> R<()> {
        self.array_store_as::<false>(h, i, v)
    }

    /// `array_store`; with `REDEFINE`, an element that has attributes of its own gets the plain ones.
    fn array_store_as<const REDEFINE: bool>(&mut self, h: Handle<Obj>, i: u32, v: Value) -> R<()> {
        let iu = i as usize;
        if self.heap.array_put(h, iu, v, 0) {
            return Ok(());
        }
        let dense = self.heap.array_len(h);
        if iu < dense {
            self.heap.array_set(h, iu, v)?;
            return Ok(());
        }
        let sparse = self.heap.array_is_sparse(h);
        if sparse {
            let a = self.key_atom(Key::Index(i))?;
            if self.heap.find_own(h, a).is_some() {
                if REDEFINE {
                    self.heap.define(h, a, v, PropFlags::DEFAULT)?;
                } else {
                    self.heap.set(h, a, v)?;
                }
                return Ok(());
            }
        }
        let near = iu == dense || (!sparse && iu - dense <= DENSE_GAP);
        if near && iu < MAX_DENSE_LEN {
            self.heap.array_set(h, iu, v)?;
        } else {
            self.heap.array_mark_sparse(h);
            let a = self.key_atom(Key::Index(i))?;
            self.heap.define(h, a, v, PropFlags::DEFAULT)?;
            if i >= self.heap.array_length(h) {
                self.heap.array_set_length(h, i + 1);
            }
        }
        Ok(())
    }

    /// Define element `i` with these attributes, keeping every index below the dense length
    /// in the dense part and every other one in the properties.
    pub(super) fn array_define_element(&mut self, h: Handle<Obj>, i: u32, slot: ElemSlot, flags: PropFlags) -> R<()> {
        if let ElemSlot::Data(v) = slot {
            if flags == PropFlags::DEFAULT {
                return self.array_store_as::<true>(h, i, v);
            }
        }
        let iu = i as usize;
        if iu < self.heap.array_len(h) {
            // Everything from here on leaves the dense part: its elements become properties, each with a name.
            let keep = self.temp_roots.len();
            self.temp_roots.push(Value::Object(h));
            match slot {
                ElemSlot::Data(v) => self.temp_roots.push(v),
                ElemSlot::Accessor(g, s) => self.temp_roots.extend([g, s].into_iter().flatten().map(Value::Object)),
            }
            // The names and shapes may be there already, the slots are not.
            let n = self.heap.array_dense_count(h, iu);
            self.expect_room(named_elements_bytes(n));
            self.make_room(n as u64 * SLOT_BYTES);
            // The elements twice for a moment, the second time in a list that may double.
            let moved = self.heap.array_len(h) - iu;
            let more = self.heap.budget.more(&mut self.temp_roots, moved);
            let checked = more.and_then(|()| self.heap.check_real((moved * size_of::<Value>()) as u64));
            if let Err(t) = checked {
                self.temp_roots.truncate(keep);
                return Err(t.into());
            }
            let tail = self.heap.array_split_off(h, iu);
            self.heap.array_mark_sparse(h);
            let at = self.temp_roots.len();
            self.temp_roots.extend(tail);
            let r = self.name_elements(h, i, at);
            self.temp_roots.truncate(keep);
            r?;
        }
        self.heap.array_mark_sparse(h);
        let a = self.key_atom(Key::Index(i))?;
        match slot {
            ElemSlot::Data(v) => self.heap.define(h, a, v, flags)?,
            ElemSlot::Accessor(g, s) => self.heap.define_accessor(h, a, g, s, flags)?,
        }
        if i >= self.heap.array_length(h) {
            self.heap.array_set_length(h, i + 1);
        }
        Ok(())
    }

    /// Make the elements of `h` after `i` properties. They are on `temp_roots`, with number `i` at `at`.
    fn name_elements(&mut self, h: Handle<Obj>, i: u32, at: usize) -> R<()> {
        for off in 1..self.temp_roots.len() - at {
            let v = self.temp_roots[at + off];
            if !v.is_empty() {
                self.last_room(PROP_BYTES);
                let a = self.key_atom(Key::Index(i + off as u32))?;
                self.heap.define(h, a, v, PropFlags::DEFAULT)?;
            }
        }
        Ok(())
    }

    /// Cut or extend an array to `n`. False when a non-configurable element stopped the cut,
    /// in which case `length` is left just above it.
    pub(super) fn array_truncate(&mut self, h: Handle<Obj>, n: u32) -> R<bool> {
        if n >= self.heap.array_length(h) {
            self.heap.array_set_length(h, n);
            return Ok(true);
        }
        if self.heap.array_is_sparse(h) {
            let mut idx: Vec<(u32, Atom)> = Vec::new();
            for a in self.heap.own_keys(h)? {
                if let Key::Index(i) = self.key_of_atom(a) {
                    if i >= n {
                        self.heap.budget.one_more(&mut idx)?;
                        idx.push((i, a));
                    }
                }
            }
            // The sort copies them.
            self.heap.check_real(8 * idx.len() as u64)?;
            idx.sort_by_key(|x| std::cmp::Reverse(x.0));
            for (i, a) in idx {
                if !self.heap.delete(h, a)? {
                    self.heap.array_set_length(h, i + 1);
                    return Ok(false);
                }
            }
        }
        if (n as usize) < self.heap.array_len(h) {
            self.heap.array_resize(h, n as usize)?;
        }
        self.heap.array_set_length(h, n);
        Ok(true)
    }

    /// `array.length = v`: false when the change is refused.
    pub(super) fn set_array_length(&mut self, h: Handle<Obj>, v: Value) -> R<bool> {
        let d = Desc {
            value: Some(v),
            ..Desc::default()
        };
        self.array_define_length(h, &d)
    }

    /// `[[Set]]` with the object itself as receiver. False when it did not take. The caller may go on with `v`
    /// even then, so `v` is kept wherever a collection can run.
    pub fn set_obj(&mut self, h: Handle<Obj>, key: Key, v: Value) -> R<bool> {
        let mut cur = h;
        loop {
            self.heap.budget.charge(1)?;
            if let Class::Typed { .. } = self.heap.class(cur) {
                // A numeric key of an immutable array takes no value, whoever receives it.
                if self.ta_immutable(cur) && !matches!(self.ta_key(cur, key)?, TaKey::Ordinary) {
                    return Ok(false);
                }
                if cur == h && matches!(key, Key::Index(_)) {
                    self.ta_set_element(h, key, v)?;
                    return Ok(true);
                }
                match self.ta_key(cur, key)? {
                    TaKey::Ordinary => {}
                    // The value is converted before the index is checked, so that is done there.
                    _ if cur == h => {
                        self.ta_set_element(h, key, v)?;
                        return Ok(true);
                    }
                    // Found on a prototype: an ordinary set, which makes a property on `h`.
                    TaKey::Index(_) => {}
                    TaKey::Invalid => return Ok(true),
                }
            } else if let Class::Namespace(_) = self.heap.class(cur) {
                return Ok(false);
            }
            let found = match self.heap.class(cur) {
                // Its text is made flat for a look at one of the characters.
                Class::Primitive(Value::String(_)) => self.with_root(v, |vm| vm.own_prop_ordinary(cur, key))?,
                _ => self.own_prop_ordinary(cur, key)?,
            };
            match found {
                Some(p) if p.accessor => {
                    return match p.setter {
                        Some(s) => {
                            self.call_setter(s, Value::Object(h), v)?;
                            Ok(true)
                        }
                        None => Ok(false),
                    };
                }
                Some(p) => {
                    if !p.flags.writable() {
                        return Ok(false);
                    }
                    if cur == h {
                        return self.write_own(h, key, v);
                    }
                    break;
                }
                // Nothing here. A proxy has no table, so this is where one is told apart.
                None => {
                    if let Class::Proxy { .. } = self.heap.class(cur) {
                        return self.proxy_set(cur, key, v, Value::Object(h));
                    }
                    match self.heap.proto_of(cur) {
                        Some(p) => cur = p,
                        None => break,
                    }
                }
            }
        }
        if !self.heap.is_extensible(h) {
            return Ok(false);
        }
        if let (Class::Array { .. }, Key::Index(i)) = (self.heap.class(h), key) {
            if i >= self.heap.array_length(h) && self.heap.array_len_ro(h) {
                return Ok(false);
            }
        }
        self.create_own(h, key, v)?;
        Ok(true)
    }

    /// Call a setter. The value stays rooted (`call_value`): it is what an assignment evaluates to, the
    /// interpreter has taken it off its stack, and the setter may give its parameter another value.
    #[inline(never)]
    pub(super) fn call_setter(&mut self, setter: Handle<Obj>, receiver: Value, v: Value) -> R<()> {
        self.call_value(Value::Object(setter), receiver, &[v])?;
        Ok(())
    }

    fn create_own(&mut self, h: Handle<Obj>, key: Key, v: Value) -> R<()> {
        if let (Class::Array { .. }, Key::Index(i)) = (self.heap.class(h), key) {
            return self.array_store(h, i, v);
        }
        let a = self.key_atom(key)?;
        self.heap.define(h, a, v, PropFlags::DEFAULT)?;
        Ok(())
    }

    /// `base[key] = v` for any base value.
    pub fn put_value(&mut self, base: Value, key: Key, v: Value, strict: bool) -> R<()> {
        match base {
            Value::Object(h) => {
                if !self.set_obj(h, key, v)? && strict {
                    let k = self.key_text(key);
                    return Err(self.type_error(&format!("Cannot assign to read only property '{k}' of object")));
                }
                Ok(())
            }
            Value::Undefined | Value::Null | Value::Empty => {
                let what = if matches!(base, Value::Null) {
                    "null"
                } else {
                    "undefined"
                };
                let k = self.key_text(key);
                Err(self.type_error(&format!("Cannot set properties of {what} (setting '{k}')")))
            }
            _ => {
                if !self.set_on_primitive(base, key, v)? && strict {
                    let k = self.key_text(key);
                    return Err(self.type_error(&format!("Cannot create property '{k}' on a primitive value")));
                }
                Ok(())
            }
        }
    }

    /// `base[key] = v` for a number, string, boolean, symbol or BigInt: an ordinary set that
    /// starts at its prototype, so a setter or a proxy there sees `base` as the receiver.
    /// Nothing can be created on `base` itself, so the answer is whether a setter or trap took it.
    #[inline(never)]
    fn set_on_primitive(&mut self, base: Value, key: Key, v: Value) -> R<bool> {
        let proto = match base {
            Value::String(s) => {
                // The string's own properties are read-only and hide the prototype's.
                match key {
                    Key::Index(i) if i < self.heap.str_len(s) => return Ok(false),
                    Key::Atom(a) if a == self.atoms.length => return Ok(false),
                    _ => self.realm.string_proto,
                }
            }
            Value::Number(_) => self.realm.number_proto,
            Value::Bool(_) => self.realm.boolean_proto,
            Value::Symbol(_) => self.realm.symbol_proto,
            Value::BigInt(_) => self.realm.bigint_proto,
            _ => return Ok(false),
        };
        // The caller may have taken both off the stack, and a trap or setter can collect.
        let keep = self.temp_roots.len();
        self.temp_roots.extend_from_slice(&[base, v]);
        let r = self.set_with_receiver(proto, key, v, base);
        self.temp_roots.truncate(keep);
        r
    }

    // ---- define, delete, has, keys ------------------------------------------------

    /// Create or replace an own data property (object literals, `defineProperty`).
    pub fn define_data(&mut self, h: Handle<Obj>, key: Key, v: Value, flags: PropFlags) -> R<()> {
        if let (Class::Array { .. }, Key::Index(i)) = (self.heap.class(h), key) {
            return self.array_define_element(h, i, ElemSlot::Data(v), flags);
        }
        let a = self.key_atom(key)?;
        self.heap.define(h, a, v, flags)?;
        Ok(())
    }

    /// Define an accessor property, on an array element too.
    pub fn define_accessor_prop(
        &mut self,
        h: Handle<Obj>,
        key: Key,
        get: Option<Handle<Obj>>,
        set: Option<Handle<Obj>>,
        flags: PropFlags,
    ) -> R<()> {
        if let (Class::Array { .. }, Key::Index(i)) = (self.heap.class(h), key) {
            return self.array_define_element(h, i, ElemSlot::Accessor(get, set), flags);
        }
        let a = self.key_atom(key)?;
        self.heap.define_accessor(h, a, get, set, flags)?;
        Ok(())
    }

    pub fn has_property(&mut self, h: Handle<Obj>, key: Key) -> R<bool> {
        let mut cur = h;
        loop {
            self.heap.budget.charge(1)?;
            if let Class::Typed { .. } = self.heap.class(cur) {
                match self.ta_key(cur, key)? {
                    TaKey::Index(_) => return Ok(true),
                    TaKey::Invalid => return Ok(false),
                    TaKey::Ordinary => {}
                }
            } else if let Class::Namespace(m) = self.heap.class(cur) {
                // Also of a variable that is not initialized yet, which has no descriptor.
                if self.ns_has(*m, key) {
                    return Ok(true);
                }
            }
            if self.own_prop_ordinary(cur, key)?.is_some() {
                return Ok(true);
            }
            if let Class::Proxy { .. } = self.heap.class(cur) {
                return self.proxy_has(cur, key);
            }
            match self.heap.proto_of(cur) {
                Some(p) => cur = p,
                None => return Ok(false),
            }
        }
    }

    pub fn delete_property(&mut self, h: Handle<Obj>, key: Key) -> R<bool> {
        if self.is_proxy(h) {
            return self.proxy_delete(h, key);
        }
        if let Class::Typed { .. } = self.heap.class(h) {
            match self.ta_key(h, key)? {
                TaKey::Index(_) => return Ok(false),
                TaKey::Invalid => return Ok(true),
                TaKey::Ordinary => {}
            }
        }
        match (self.heap.class(h), key) {
            (Class::Array { elems, sparse, .. }, Key::Index(i)) => {
                if (i as usize) < elems.len() {
                    self.heap.array_set(h, i as usize, Value::Empty)?;
                    return Ok(true);
                }
                if !*sparse {
                    return Ok(true);
                }
            }
            (Class::Array { .. }, Key::Atom(a)) if a == self.atoms.length => return Ok(false),
            (Class::Namespace(m), _) if self.ns_has(*m, key) => return Ok(false),
            (Class::Primitive(Value::String(_)), _) => {
                if let Some(p) = self.own_prop(h, key)? {
                    if !p.flags.configurable() {
                        return Ok(false);
                    }
                }
            }
            _ => {}
        }
        let Some(a) = self.known_atom(key) else {
            self.heap.budget.charge(2)?;
            return Ok(true);
        };
        if let Key::Index(_) = key {
            // The text of the index was made and hashed.
            self.heap.budget.charge(1)?;
        }
        let done = self.heap.delete(h, a)?;
        if done && matches!(self.heap.class(h), Class::Arguments { .. }) {
            self.arg_unmap(h, key);
        }
        Ok(done)
    }

    /// Own keys in spec order (indices ascending, then names in creation order),
    /// each with whether it is enumerable. The names stay alive as those of `to_key` do; an operator, or a
    /// loop over many objects, drops them with `unroot_atoms`.
    pub fn own_keys(&mut self, h: Handle<Obj>) -> R<Vec<(Key, bool)>> {
        self.own_keys_of(h, KeyKind::All)
    }

    /// `own_keys`, of one kind. A proxy gives every key, whatever the kind.
    pub(super) fn own_keys_of(&mut self, h: Handle<Obj>, kind: KeyKind) -> R<Vec<(Key, bool)>> {
        // A proxy answers in its trap's order, and enumerability is asked of the property.
        if self.is_proxy(h) {
            let keys = self.proxy_own_keys(h)?;
            self.heap.budget.charge(list_fuel(keys.len()))?;
            // Nothing keeps the names before `keep_listed`, so nothing may collect here.
            self.heap.budget.check_fits(KEY_BYTES * keys.len() as u64)?;
            let keys: Vec<(Key, bool)> = keys.into_iter().map(|k| (k, true)).collect();
            self.keep_listed(0, &keys)?;
            return Ok(keys);
        }
        if let Class::Namespace(m) = self.heap.class(h) {
            let m = *m;
            return self.ns_own_keys(h, m, kind);
        }
        let strings = !matches!(kind, KeyKind::Symbols);
        let symbols = !matches!(kind, KeyKind::Strings);
        let (elements, has_length) = match self.heap.class(h) {
            _ if !strings => (0, false),
            Class::Array { elems, .. } => (elems.len(), true),
            Class::Primitive(Value::String(_)) if matches!(kind, KeyKind::Changeable) => (0, true),
            // Asked only when `has_plain_element` found none: these are over an immutable buffer.
            Class::Typed { .. } if matches!(kind, KeyKind::Changeable) => (0, false),
            Class::Primitive(Value::String(s)) => (self.heap.str_len(*s) as usize, true),
            Class::Typed { .. } => (self.ta_of(h).map_or(0, |t| t.len), false),
            _ => (0, false),
        };
        // The keys of the shape are charged for in `list_keys`.
        self.heap.budget.charge(elements as u64 / ELEMENTS_PER_FUEL)?;
        let named = self.heap.shape(self.heap.shape_of(h)).len();
        let bytes = KEY_BYTES * (elements + named) as u64;
        if bytes > ROOMY_KEYS || self.heap.is_stressed() {
            self.room_beside(Value::Object(h), 2 * bytes);
        }
        self.heap.budget.check_fits(bytes)?;
        let keys = self.heap.list_keys(h, strings, symbols)?;
        let len = elements + keys.indices.len() + keys.named.len() + 1;
        // Beside the lists that `keys` has.
        self.heap.check_real((len * size_of::<(Key, bool)>()) as u64)?;
        let mut out: Vec<(Key, bool)> = Vec::with_capacity(len);
        match self.heap.class(h) {
            Class::Array { elems, .. } if strings => {
                let present = elems.iter().enumerate().filter(|(_, v)| !v.is_empty());
                out.extend(present.map(|(i, _)| (Key::Index(i as u32), true)));
            }
            _ => out.extend((0..elements as u32).map(|i| (Key::Index(i), true))),
        }
        out.extend(keys.indices.iter().map(|&(i, _, e)| (Key::Index(i), e)));
        if has_length {
            out.push((Key::Atom(self.atoms.length), false));
        }
        out.extend(keys.named.iter().map(|&(a, e)| (Key::Atom(a), e)));
        self.keep_listed(out.len() - keys.named.len(), &out)?;
        Ok(out)
    }

    /// `own_prop` of a key that `own_keys` listed. An index that is not an element is found by its text,
    /// which has to be made and hashed, and that costs more than the read that follows is charged.
    pub(super) fn listed_prop(&mut self, h: Handle<Obj>, key: Key) -> R<Option<OwnProp>> {
        if let Key::Index(i) = key {
            self.pay_index_text(h, i)?;
        }
        self.own_prop(h, key)
    }

    /// Pay for the text of index `i` of `h` when a lookup needs it: when no element can answer.
    pub(super) fn pay_index_text(&mut self, h: Handle<Obj>, i: u32) -> R<()> {
        let element = match self.heap.class(h) {
            Class::Array { elems, sparse, .. } => !*sparse || (i as usize) < elems.len(),
            Class::Primitive(Value::String(s)) => i < self.heap.str_len(*s),
            Class::Typed { .. } | Class::Proxy { .. } => true,
            _ => false,
        };
        if !element {
            self.heap.budget.charge(look_fuel(Key::Index(i)) - 1)?;
        }
        Ok(())
    }

    /// Whether an array or a typed array has an element that is configurable: as every one is that is not a
    /// property, but not over an immutable buffer. The price is that of a look at all the elements, as there can be any number of holes in
    /// front, and of a String object's characters, none of which is configurable.
    pub(super) fn has_plain_element(&mut self, h: Handle<Obj>) -> R<bool> {
        let n = match self.heap.class(h) {
            Class::Array { elems, .. } => elems.len(),
            Class::Typed { .. } => self.ta_of(h).map_or(0, |t| t.len),
            Class::Primitive(Value::String(s)) => self.heap.str_len(*s) as usize,
            _ => 0,
        };
        self.heap.budget.charge(n as u64 / ELEMENTS_PER_FUEL)?;
        Ok(match self.heap.class(h) {
            Class::Array { elems, .. } => elems.iter().any(|v| !v.is_empty()),
            Class::Typed { .. } => n > 0 && !self.ta_immutable(h),
            _ => false,
        })
    }

    /// Keep the atoms of `keys` alive, and count the indices. The first `skip` keys are indices, or `length`,
    /// whose atom is permanent.
    pub(super) fn keep_listed(&mut self, skip: usize, keys: &[(Key, bool)]) -> R<()> {
        let before = self.temp_atoms.len();
        self.heap.budget.more(&mut self.temp_atoms, keys.len() - skip)?;
        self.temp_atoms.extend(keys[skip..].iter().filter_map(|(k, _)| match k {
            Key::Atom(a) => Some(*a),
            Key::Index(_) => None,
        }));
        self.listed_indices += keys.len() - (self.temp_atoms.len() - before);
        self.count_kept(KEY_BYTES * keys.len() as u64)
    }

    // ---- constructing -------------------------------------------------------------

    pub fn new_array(&mut self, elems: Vec<Value>) -> R<Handle<Obj>> {
        Ok(self
            .heap
            .new_object_of(Some(self.realm.array_proto), Class::array(elems))?)
    }

    /// A closure over `env` for the code at `place` (`Units::code`). `env` is rooted, as this makes room for a
    /// long name.
    pub(super) fn make_closure(&mut self, place: u32, env: Option<Handle<Obj>>) -> R<Value> {
        let c = self.heap.units.code(place);
        let common = !c.is_generator && !c.is_async && !c.long_name && c.class_kind == 0;
        if common {
            let name = c
                .name
                .map_or_else(crate::chars::Chars::empty, |a| self.heap.atom_chars(a).clone());
            let (length, constructor) = (Value::Number(c.length as f64), !c.is_method);
            let protos = (
                self.realm.function_proto,
                constructor.then_some(self.realm.object_proto),
            );
            let class = Class::Function { code: place, env };
            if let Some(f) = self.heap.new_function(protos, class, length, name) {
                return Ok(Value::Object(f));
            }
        }
        let code = self.heap.units.code(place).clone();
        if code.long_name {
            self.room_for_name(&code);
        }
        let f = self.closure_of(&code, place, env)?;
        if let (true, Value::Object(h)) = (common, f) {
            self.heap.remember_function(h, self.atoms.prototype);
        }
        Ok(f)
    }

    /// Make room for the name of a function of `code`.
    #[cold]
    #[inline(never)]
    pub(super) fn room_for_name(&mut self, code: &Code) {
        if let Some(name) = code.name {
            self.make_room(STR_BASE + self.heap.atom_chars(name).mem_size());
        }
    }

    /// `make_closure` where nothing may collect.
    #[inline]
    pub(super) fn closure_of(&mut self, code: &Code, place: u32, env: Option<Handle<Obj>>) -> R<Value> {
        let fproto = if code.is_generator && code.is_async {
            self.realm.async_generator_function_proto
        } else if code.is_generator {
            self.realm.generator_function_proto
        } else if code.is_async {
            self.realm.async_function_proto
        } else {
            self.realm.function_proto
        };
        let f = self
            .heap
            .new_object_of(Some(fproto), Class::Function { code: place, env })?;
        let configurable = PropFlags(PropFlags::CONFIGURABLE);
        self.heap
            .define(f, self.atoms.length, Value::Number(code.length as f64), configurable)?;
        let name = match code.name {
            Some(a) => self.heap.atom_chars(a).clone(),
            None => crate::chars::Chars::empty(),
        };
        let name = self.heap.new_str(name)?;
        self.heap
            .define(f, self.atoms.name, Value::String(name), configurable)?;
        if code.is_generator {
            // Each generator function has its own prototype for its generator objects. It has
            // no `constructor`.
            let parent = if code.is_async {
                self.realm.async_generator_proto
            } else {
                self.realm.generator_proto
            };
            let proto = self.heap.new_object(Some(parent))?;
            self.heap.define(
                f,
                self.atoms.prototype,
                Value::Object(proto),
                PropFlags(PropFlags::WRITABLE),
            )?;
        } else if !code.is_method && code.class_kind == 0 {
            let proto = self.heap.new_object(Some(self.realm.object_proto))?;
            let hidden = PropFlags(PropFlags::WRITABLE | PropFlags::CONFIGURABLE);
            self.heap
                .define(proto, self.atoms.constructor, Value::Object(f), hidden)?;
            self.heap.define(
                f,
                self.atoms.prototype,
                Value::Object(proto),
                PropFlags(PropFlags::WRITABLE),
            )?;
        }
        Ok(Value::Object(f))
    }
}
