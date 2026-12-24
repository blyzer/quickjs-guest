//! `JSON.parse` and `JSON.stringify`, following the specification's algorithms
//! (`InternalizeJSONProperty`, `SerializeJSONProperty` and friends).
//!
//! Two things are particular to a machine that meters everything it does:
//!
//! * The work is charged. Parsing charges for scanning the text (`copy_fuel` of its length);
//!   every object, array and string it builds is charged by the heap as usual. Serializing
//!   charges one unit per property visited and `copy_fuel` for every unit of output.
//! * Nesting is bounded by a counter, not by the native stack: past [`MAX_DEPTH`] levels both
//!   directions throw a `RangeError`, the same error a runaway recursion in script gets.
//!
//! Values and atoms that only a Rust local holds are rooted (`temp_roots`, `temp_atoms`) across
//! any call into script (`toJSON`, a replacer, a reviver), because such a call can collect.

use super::array::len_of;
use super::{Argv, Key, Vm, R};
use crate::arena::Handle;
use crate::budget::{Budget, Trap};
use crate::chars::Chars;
use crate::num::{number_to_string, string_to_number};
use crate::shape::PropFlags;
use crate::stack::JSON_VALUE;
use crate::value::{Class, Obj, Str, Value, MAX_STRING_LEN};

/// Levels of nesting `parse` and `stringify` accept.
const MAX_DEPTH: usize = 512;

impl Vm {
    pub(super) fn install_json(&mut self) -> R<()> {
        let json = self.heap.new_object(Some(self.realm.object_proto))?;
        let g = self.global;
        let name = self.heap.intern_permanent("JSON")?;
        self.heap.define(g, name, Value::Object(json), super::realm::HIDDEN)?;
        self.method(json, "parse", 2, json_parse)?;
        self.method(json, "stringify", 3, json_stringify)?;
        let tag = self.new_str("JSON")?;
        let key = self.realm.sym.to_string_tag;
        self.heap.define(json, key, tag, PropFlags(PropFlags::CONFIGURABLE))?;
        Ok(())
    }

    fn too_deep(&mut self) -> super::Ex {
        self.range_error("Maximum call stack size exceeded")
    }
}

/// Run `f` and drop whatever it rooted, on success and on error alike.
fn scope<T>(vm: &mut Vm, f: impl FnOnce(&mut Vm) -> R<T>) -> R<T> {
    let (roots, atoms) = (vm.temp_roots.len(), vm.temp_atoms.len());
    let r = f(vm);
    vm.temp_roots.truncate(roots);
    vm.temp_atoms.truncate(atoms);
    r
}

// ---- parse -----------------------------------------------------------------------------------

struct P<'a> {
    u: &'a [u16],
    i: usize,
    /// Bytes counted for the lists of elements that are being built (see `Vm::json_elem`).
    held: u64,
}

/// Fuel for a value or a key, on top of what the heap charges for what it makes.
const VALUE_FUEL: u64 = 4;
/// Bytes of an element in the list it is collected in.
const ELEM_BYTES: u64 = 16;

impl P<'_> {
    fn peek(&self) -> Option<u16> {
        self.u.get(self.i).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c == 0x20 || c == 0x09 || c == 0x0a || c == 0x0d {
                self.i += 1;
            } else {
                break;
            }
        }
    }
}

fn unit_text(c: u16) -> String {
    char::from_u32(c as u32).map_or_else(|| format!("\\u{c:04x}"), |c| c.to_string())
}

fn json_parse(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let (text, reviver) = (vm.arg(args, 0), vm.arg(args, 1));
    let s = vm.to_string(text)?;
    let chars = vm.heap.flat(s)?;
    vm.heap.budget.charge(Budget::read_fuel(chars.len() as u64))?;
    // The text in UTF-16.
    let text_bytes = 2 * chars.len() as u64;
    vm.heap.budget.reserve_external(text_bytes)?;
    let units = chars.to_units();
    let mut p = P {
        u: &units,
        i: 0,
        held: text_bytes,
    };
    let v = vm.json_value(&mut p, 0);
    vm.heap.budget.release_external(p.held);
    let v = v?;
    p.skip_ws();
    if let Some(c) = p.peek() {
        return Err(vm.syntax_error(&format!(
            "Unexpected token {} in JSON at position {}",
            unit_text(c),
            p.i
        )));
    }
    if !vm.is_callable(reviver) {
        return Ok(v);
    }
    scope(vm, |vm| {
        let root = vm.heap.new_object(Some(vm.realm.object_proto))?;
        vm.temp_roots.push(Value::Object(root));
        let empty = vm.json_empty_key()?;
        vm.define_data(root, empty, v, PropFlags::DEFAULT)?;
        vm.json_internalize(root, empty, reviver, 0)
    })
}

impl Vm {
    fn json_empty_key(&mut self) -> R<Key> {
        let a = self.heap.intern("")?;
        self.temp_atoms.push(a);
        Ok(self.key_of_atom(a))
    }

    fn json_unexpected(&mut self, p: &P) -> super::Ex {
        match p.peek() {
            None => self.syntax_error("Unexpected end of JSON input"),
            Some(c) => self.syntax_error(&format!(
                "Unexpected token {} in JSON at position {}",
                unit_text(c),
                p.i
            )),
        }
    }

    fn json_value(&mut self, p: &mut P, depth: usize) -> R<Value> {
        if depth > MAX_DEPTH {
            return Err(self.too_deep());
        }
        self.heap.budget.charge(VALUE_FUEL)?;
        p.skip_ws();
        match p.peek() {
            Some(0x7b) => self.deeper(JSON_VALUE, |vm| vm.json_object(p, depth)),
            Some(0x5b) => self.deeper(JSON_VALUE, |vm| vm.json_array(p, depth)),
            Some(0x22) => {
                let units = self.json_string(p)?;
                Ok(Value::String(self.heap.new_str(Chars::from_vec(units))?))
            }
            Some(0x74) => self.json_literal(p, "true", Value::Bool(true)),
            Some(0x66) => self.json_literal(p, "false", Value::Bool(false)),
            Some(0x6e) => self.json_literal(p, "null", Value::Null),
            Some(c) if c == 0x2d || (0x30..=0x39).contains(&c) => self.json_number(p),
            _ => Err(self.json_unexpected(p)),
        }
    }

    fn json_literal(&mut self, p: &mut P, word: &str, v: Value) -> R<Value> {
        for b in word.bytes() {
            if p.peek() != Some(b as u16) {
                return Err(self.json_unexpected(p));
            }
            p.i += 1;
        }
        Ok(v)
    }

    fn json_number(&mut self, p: &mut P) -> R<Value> {
        let start = p.i;
        let digits = |p: &mut P| {
            let from = p.i;
            while matches!(p.peek(), Some(0x30..=0x39)) {
                p.i += 1;
            }
            p.i - from
        };
        if p.peek() == Some(0x2d) {
            p.i += 1;
        }
        match p.peek() {
            Some(0x30) => p.i += 1,
            Some(0x31..=0x39) => {
                digits(p);
            }
            _ => return Err(self.json_unexpected(p)),
        }
        if p.peek() == Some(0x2e) {
            p.i += 1;
            if digits(p) == 0 {
                return Err(self.json_unexpected(p));
            }
        }
        if matches!(p.peek(), Some(0x65) | Some(0x45)) {
            p.i += 1;
            if matches!(p.peek(), Some(0x2b) | Some(0x2d)) {
                p.i += 1;
            }
            if digits(p) == 0 {
                return Err(self.json_unexpected(p));
            }
        }
        Ok(Value::Number(string_to_number(&p.u[start..p.i])))
    }

    /// A string literal, its units unescaped. `p` is at the opening quote.
    fn json_string(&mut self, p: &mut P) -> R<Vec<u16>> {
        p.i += 1;
        let mut out: Vec<u16> = Vec::new();
        loop {
            let Some(c) = p.peek() else {
                return Err(self.syntax_error("Unterminated string in JSON"));
            };
            p.i += 1;
            if out.len() == out.capacity() && out.len() >= 1024 {
                // It is about to double, and nothing is allocated while a string is read.
                self.heap.budget.check_fits(6 * out.len() as u64)?;
            }
            match c {
                0x22 => return Ok(out),
                0x5c => {
                    let Some(e) = p.peek() else {
                        return Err(self.syntax_error("Unterminated string in JSON"));
                    };
                    p.i += 1;
                    out.push(match e {
                        0x22 => 0x22,
                        0x5c => 0x5c,
                        0x2f => 0x2f,
                        0x62 => 0x08,
                        0x66 => 0x0c,
                        0x6e => 0x0a,
                        0x72 => 0x0d,
                        0x74 => 0x09,
                        0x75 => {
                            let mut v: u16 = 0;
                            for _ in 0..4 {
                                let d = match p.peek() {
                                    Some(h @ 0x30..=0x39) => h - 0x30,
                                    Some(h @ 0x61..=0x66) => h - 0x61 + 10,
                                    Some(h @ 0x41..=0x46) => h - 0x41 + 10,
                                    _ => return Err(self.json_unexpected(p)),
                                };
                                v = v * 16 + d;
                                p.i += 1;
                            }
                            v
                        }
                        _ => {
                            p.i -= 1;
                            return Err(self.json_unexpected(p));
                        }
                    });
                }
                0..=0x1f => {
                    p.i -= 1;
                    return Err(self.json_unexpected(p));
                }
                c => out.push(c),
            }
        }
    }

    fn json_array(&mut self, p: &mut P, depth: usize) -> R<Value> {
        p.i += 1;
        let mut elems: Vec<Value> = Vec::new();
        p.skip_ws();
        if p.peek() == Some(0x5d) {
            p.i += 1;
        } else {
            loop {
                let v = self.json_value(p, depth + 1)?;
                self.json_elem(p, &mut elems, v)?;
                p.skip_ws();
                match p.peek() {
                    Some(0x2c) => p.i += 1,
                    Some(0x5d) => {
                        p.i += 1;
                        break;
                    }
                    _ => return Err(self.json_unexpected(p)),
                }
            }
        }
        let held = elems.capacity() as u64 * ELEM_BYTES;
        let array = self.new_array(elems)?;
        self.heap.budget.release_external(held);
        p.held -= held;
        Ok(Value::Object(array))
    }

    /// Collect an element of an array: the list doubles, and both copies count while it does.
    fn json_elem(&mut self, p: &mut P, elems: &mut Vec<Value>, v: Value) -> R<()> {
        if elems.len() == elems.capacity() {
            let old = elems.capacity();
            let new = (2 * old).max(4);
            self.heap.budget.reserve_external(new as u64 * ELEM_BYTES)?;
            elems.reserve_exact(new - old);
            self.heap.budget.release_external(old as u64 * ELEM_BYTES);
            p.held += (new - old) as u64 * ELEM_BYTES;
        }
        elems.push(v);
        Ok(())
    }

    fn json_object(&mut self, p: &mut P, depth: usize) -> R<Value> {
        p.i += 1;
        let obj = self.heap.new_object(Some(self.realm.object_proto))?;
        p.skip_ws();
        if p.peek() == Some(0x7d) {
            p.i += 1;
            return Ok(Value::Object(obj));
        }
        loop {
            p.skip_ws();
            if p.peek() != Some(0x22) {
                return Err(self.json_unexpected(p));
            }
            self.heap.budget.charge(VALUE_FUEL)?;
            let name = self.json_string(p)?;
            p.skip_ws();
            if p.peek() != Some(0x3a) {
                return Err(self.json_unexpected(p));
            }
            p.i += 1;
            let v = self.json_value(p, depth + 1)?;
            let atom = self.heap.intern_chars(&Chars::from_vec(name))?;
            let key = self.key_of_atom(atom);
            // CreateDataProperty: `__proto__` is an ordinary key here, and a repeated key keeps
            // its first position with the last value.
            self.define_data(obj, key, v, PropFlags::DEFAULT)?;
            p.skip_ws();
            match p.peek() {
                Some(0x2c) => p.i += 1,
                Some(0x7d) => {
                    p.i += 1;
                    return Ok(Value::Object(obj));
                }
                _ => return Err(self.json_unexpected(p)),
            }
        }
    }

    /// The own enumerable string-keyed properties of `h`, in order. Their atoms are pinned for as
    /// long as the caller's scope lasts.
    fn json_keys(&mut self, h: Handle<Obj>) -> R<Vec<Key>> {
        let mut out = Vec::new();
        // A proxy's trap lists the keys and each one's descriptor says whether it counts.
        if self.is_proxy(h) {
            for k in self.own_key_list(h, true, super::object::KeyKind::Strings)? {
                if let Key::Atom(a) = k {
                    self.temp_atoms.push(a);
                }
                out.push(k);
            }
            return Ok(out);
        }
        for (k, enumerable) in self.own_keys(h)? {
            if !enumerable {
                continue;
            }
            if let Key::Atom(a) = k {
                if self.heap.atoms.is_symbol(a) {
                    continue;
                }
                self.temp_atoms.push(a);
            }
            out.push(k);
        }
        Ok(out)
    }

    /// `InternalizeJSONProperty(holder, name, reviver)`.
    fn json_internalize(&mut self, holder: Handle<Obj>, name: Key, reviver: Value, depth: usize) -> R<Value> {
        if depth > MAX_DEPTH {
            return Err(self.too_deep());
        }
        self.heap.budget.charge(1)?;
        let val = self.get_value(Value::Object(holder), name)?;
        scope(self, |vm| {
            vm.temp_roots.push(val);
            if let Value::Object(o) = val {
                let is_array = vm.is_array(val)?;
                // Array indices are produced one at a time: the length can be enormous and the
                // fuel charged per element is what stops a run, not the memory of a key list.
                let (len, keys): (u64, Vec<Key>) = if is_array {
                    (len_of(vm, o)? as u64, Vec::new())
                } else {
                    let ks = vm.json_keys(o)?;
                    (ks.len() as u64, ks)
                };
                for i in 0..len {
                    let k = if is_array {
                        Key::Index(i as u32)
                    } else {
                        keys[i as usize]
                    };
                    let el = vm.deeper(JSON_VALUE, |vm| vm.json_internalize(o, k, reviver, depth + 1))?;
                    if matches!(el, Value::Undefined) {
                        vm.delete_property(o, k)?;
                    } else {
                        // CreateDataProperty: a refusal (a non-configurable property, a
                        // non-extensible object) is not an error.
                        let allowed = match vm.own_prop(o, k)? {
                            Some(p) => p.flags.0 & PropFlags::CONFIGURABLE != 0,
                            None => vm.heap.is_extensible(o),
                        };
                        if allowed {
                            vm.define_data(o, k, el, PropFlags::DEFAULT)?;
                        }
                    }
                }
            }
            let name_v = vm.key_value(name)?;
            vm.call_value(reviver, Value::Object(holder), &[name_v, val])
        })
    }
}

// ---- stringify -------------------------------------------------------------------------------

/// What a property turned into once `toJSON`, the replacer and the wrapper objects had their say.
enum Prep {
    Skip,
    Null,
    Bool(bool),
    Num(f64),
    Str(Handle<Str>),
    Object(Handle<Obj>),
}

struct Ser {
    out: Vec<u16>,
    gap: Vec<u16>,
    indent: Vec<u16>,
    stack: Vec<Handle<Obj>>,
    /// The replacer array's names, when there is one.
    names: Option<Vec<Key>>,
    replacer: Option<Value>,
    to_json: crate::atom::Atom,
}

fn json_stringify(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let (value, replacer, space) = (vm.arg(args, 0), vm.arg(args, 1), vm.arg(args, 2));
    scope(vm, |vm| {
        let to_json = vm.heap.intern("toJSON")?;
        vm.temp_atoms.push(to_json);
        let mut st = Ser {
            out: Vec::new(),
            gap: Vec::new(),
            indent: Vec::new(),
            stack: Vec::new(),
            names: None,
            replacer: None,
            to_json,
        };
        if let Value::Object(r) = replacer {
            if vm.is_callable(replacer) {
                st.replacer = Some(replacer);
            } else if vm.is_array(replacer)? {
                let len = len_of(vm, r)?;
                let mut names: Vec<Key> = Vec::new();
                let mut i = 0u64;
                while (i as f64) < len {
                    let v = vm.get_value(replacer, Key::Index(i as u32))?;
                    i += 1;
                    let name = match v {
                        Value::String(_) => Some(v),
                        Value::Number(_) => Some(Value::String(vm.to_string(v)?)),
                        Value::Object(o)
                            if matches!(
                                vm.heap.class(o),
                                Class::Primitive(Value::String(_)) | Class::Primitive(Value::Number(_))
                            ) =>
                        {
                            Some(Value::String(vm.to_string(v)?))
                        }
                        _ => None,
                    };
                    if let Some(n) = name {
                        vm.temp_roots.push(n);
                        let k = vm.to_key(n)?;
                        if let Key::Atom(a) = k {
                            vm.temp_atoms.push(a);
                        }
                        if !names.contains(&k) {
                            names.push(k);
                        }
                    }
                }
                st.names = Some(names);
            }
        }
        let mut space = space;
        if let Value::Object(o) = space {
            match vm.heap.class(o) {
                Class::Primitive(Value::Number(_)) => space = Value::Number(vm.to_number(space)?),
                Class::Primitive(Value::String(_)) => space = Value::String(vm.to_string(space)?),
                _ => {}
            }
        }
        match space {
            Value::Number(n) => {
                let n = if n.is_nan() { 0.0 } else { n.trunc().clamp(0.0, 10.0) };
                st.gap = vec![0x20; n as usize];
            }
            Value::String(s) => {
                let c = vm.heap.flat(s)?;
                st.gap = c.to_units().into_iter().take(10).collect();
            }
            _ => {}
        }
        let wrapper = vm.heap.new_object(Some(vm.realm.object_proto))?;
        vm.temp_roots.push(Value::Object(wrapper));
        let empty = vm.json_empty_key()?;
        vm.define_data(wrapper, empty, value, PropFlags::DEFAULT)?;
        let prep = vm.json_prep(&mut st, empty, wrapper)?;
        if matches!(prep, Prep::Skip) {
            return Ok(Value::Undefined);
        }
        vm.json_emit(&mut st, prep, 0)?;
        let units = std::mem::take(&mut st.out);
        Ok(Value::String(vm.heap.new_str(Chars::from_vec(units))?))
    })
}

impl Vm {
    /// The units of a property name, for output.
    fn json_key_units(&mut self, key: Key) -> Vec<u16> {
        match key {
            Key::Index(i) => i.to_string().encode_utf16().collect(),
            Key::Atom(a) => self.heap.atom_chars(a).to_units(),
        }
    }

    /// The first half of `SerializeJSONProperty`: fetch the value, apply `toJSON` and the replacer,
    /// unwrap the primitive wrapper objects, and decide what is to be written.
    fn json_prep(&mut self, st: &mut Ser, key: Key, holder: Handle<Obj>) -> R<Prep> {
        self.heap.budget.charge(1)?;
        let mut value = self.get_value(Value::Object(holder), key)?;
        if matches!(value, Value::Object(_) | Value::BigInt(_)) {
            let f = self.get_value(value, Key::Atom(st.to_json))?;
            if self.is_callable(f) {
                let k = self.key_value(key)?;
                value = self.call_value(f, value, &[k])?;
            }
        }
        if let Some(r) = st.replacer {
            let k = self.key_value(key)?;
            let keep = self.temp_roots.len();
            self.temp_roots.push(value);
            let called = self.call_value(r, Value::Object(holder), &[k, value]);
            self.temp_roots.truncate(keep);
            value = called?;
        }
        if let Value::Object(o) = value {
            match self.heap.class(o) {
                Class::Primitive(Value::Number(_)) => value = Value::Number(self.to_number(value)?),
                Class::Primitive(Value::String(_)) => value = Value::String(self.to_string(value)?),
                Class::Primitive(Value::Bool(b)) => value = Value::Bool(*b),
                Class::Primitive(Value::BigInt(h)) => value = Value::BigInt(*h),
                _ => {}
            }
        }
        if matches!(value, Value::BigInt(_)) {
            return Err(self.type_error("Do not know how to serialize a BigInt"));
        }
        Ok(match value {
            Value::Null => Prep::Null,
            Value::Bool(b) => Prep::Bool(b),
            Value::Number(n) => Prep::Num(n),
            Value::String(s) => Prep::Str(s),
            Value::Object(o) if !self.is_callable(value) => Prep::Object(o),
            _ => Prep::Skip,
        })
    }

    fn json_push(&mut self, st: &mut Ser, units: &[u16]) -> R<()> {
        self.heap.budget.charge(Budget::copy_fuel(units.len() as u64))?;
        st.out.extend_from_slice(units);
        if st.out.len() > MAX_STRING_LEN {
            return Err(Trap::StringTooLong.into());
        }
        self.heap.budget.check_fits(2 * st.out.len() as u64)?;
        Ok(())
    }

    fn json_push_ascii(&mut self, st: &mut Ser, s: &str) -> R<()> {
        let units: Vec<u16> = s.bytes().map(|b| b as u16).collect();
        self.json_push(st, &units)
    }

    fn json_quote(&mut self, st: &mut Ser, units: &[u16]) -> R<()> {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut q: Vec<u16> = Vec::with_capacity(units.len() + 2);
        q.push(0x22);
        let mut i = 0;
        while i < units.len() {
            let c = units[i];
            i += 1;
            match c {
                0x22 => q.extend([0x5c, 0x22]),
                0x5c => q.extend([0x5c, 0x5c]),
                0x08 => q.extend([0x5c, 0x62]),
                0x0c => q.extend([0x5c, 0x66]),
                0x0a => q.extend([0x5c, 0x6e]),
                0x0d => q.extend([0x5c, 0x72]),
                0x09 => q.extend([0x5c, 0x74]),
                c if c < 0x20 || (0xd800..=0xdfff).contains(&c) => {
                    let pair =
                        (0xd800..=0xdbff).contains(&c) && i < units.len() && (0xdc00..=0xdfff).contains(&units[i]);
                    if pair {
                        q.push(c);
                        q.push(units[i]);
                        i += 1;
                    } else {
                        q.extend([0x5c, 0x75]);
                        for shift in [12, 8, 4, 0] {
                            q.push(HEX[((c >> shift) & 0xf) as usize] as u16);
                        }
                    }
                }
                c => q.push(c),
            }
        }
        q.push(0x22);
        self.json_push(st, &q)
    }

    /// The second half: write what `json_prep` decided on, objects and arrays recursively.
    fn json_emit(&mut self, st: &mut Ser, prep: Prep, depth: usize) -> R<()> {
        match prep {
            Prep::Skip => Ok(()),
            Prep::Null => self.json_push_ascii(st, "null"),
            Prep::Bool(b) => self.json_push_ascii(st, if b { "true" } else { "false" }),
            Prep::Num(n) => {
                if n.is_finite() {
                    self.json_push_ascii(st, &number_to_string(n))
                } else {
                    self.json_push_ascii(st, "null")
                }
            }
            Prep::Str(s) => {
                let c = self.heap.flat(s)?;
                self.json_quote(st, &c.to_units())
            }
            Prep::Object(o) => scope(self, |vm| {
                vm.temp_roots.push(Value::Object(o));
                vm.deeper(JSON_VALUE, |vm| vm.json_emit_object(st, o, depth))
            }),
        }
    }

    fn json_emit_object(&mut self, st: &mut Ser, o: Handle<Obj>, depth: usize) -> R<()> {
        if depth > MAX_DEPTH {
            return Err(self.too_deep());
        }
        if st.stack.contains(&o) {
            return Err(self.type_error("Converting circular structure to JSON"));
        }
        st.stack.push(o);
        let stepback = st.indent.clone();
        st.indent.extend_from_slice(&st.gap.clone());
        let is_array = self.is_array(Value::Object(o))?;
        let (open, close) = if is_array { (0x5b, 0x5d) } else { (0x7b, 0x7d) };
        let (len, keys): (u64, Vec<Key>) = if is_array {
            (len_of(self, o)? as u64, Vec::new())
        } else {
            let ks = match &st.names {
                Some(names) => names.clone(),
                None => self.json_keys(o)?,
            };
            (ks.len() as u64, ks)
        };
        self.json_push(st, &[open])?;
        let mut any = false;
        for i in 0..len {
            let k = if is_array {
                Key::Index(i as u32)
            } else {
                keys[i as usize]
            };
            let prep = self.json_prep(st, k, o)?;
            if matches!(prep, Prep::Skip) && !is_array {
                continue;
            }
            if any {
                self.json_push(st, &[0x2c])?;
            }
            any = true;
            if !st.gap.is_empty() {
                let mut nl = vec![0x0a];
                nl.extend_from_slice(&st.indent);
                self.json_push(st, &nl)?;
            }
            if !is_array {
                let name = self.json_key_units(k);
                self.json_quote(st, &name)?;
                self.json_push(st, &[0x3a])?;
                if !st.gap.is_empty() {
                    self.json_push(st, &[0x20])?;
                }
            }
            if matches!(prep, Prep::Skip) {
                self.json_push_ascii(st, "null")?;
            } else {
                // The value a replacer or `toJSON` returned may be fresh: keep it alive while its own
                // properties are read.
                self.json_emit(st, prep, depth + 1)?;
            }
        }
        if any && !st.gap.is_empty() {
            let mut nl = vec![0x0a];
            nl.extend_from_slice(&stepback);
            self.json_push(st, &nl)?;
        }
        self.json_push(st, &[close])?;
        st.indent = stepback;
        st.stack.pop();
        Ok(())
    }
}
