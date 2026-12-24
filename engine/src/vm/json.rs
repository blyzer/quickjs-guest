//! `JSON.parse` and `JSON.stringify`, following the specification's algorithms
//! (`InternalizeJSONProperty`, `SerializeJSONProperty` and friends).
//!
//! Two things are particular to a machine that meters everything it does:
//!
//! * The work is charged. Parsing charges for scanning the text (`read_fuel` of its length);
//!   every object, array and string it builds is charged by the heap as usual. Serializing
//!   charges one unit per property visited and `copy_fuel` for every unit of output.
//! * Nesting is bounded by a counter, not by the native stack: past [`MAX_DEPTH`] levels both
//!   directions throw a `RangeError`, the same error a runaway recursion in script gets.
//!
//! Values and atoms that only a Rust local holds are rooted (`temp_roots`, `temp_atoms`) across
//! any call into script (`toJSON`, a replacer, a reviver), because such a call can collect.

use super::array::len_of;
use super::desc::Desc;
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
        self.method(json, "isRawJSON", 1, json_is_raw)?;
        self.method(json, "parse", 2, json_parse)?;
        self.method(json, "rawJSON", 1, json_raw)?;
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
    /// For a reviver: the records of the values parsed and not yet put into their container's.
    recs: Option<Vec<Rec>>,
    /// Bytes counted for the text, the lists of elements that are being built (see `Vm::json_elem`)
    /// and the records. Whoever made this gives them back.
    held: u64,
}

/// What the text said about one value, so that a reviver can be given its source: the value as
/// parsed, and where it came from. The values are rooted for as long as the records are used.
struct Rec {
    value: Value,
    src: RecSrc,
}

enum RecSrc {
    /// A primitive: its range in the text.
    Text(usize, usize),
    Array(Vec<Rec>),
    /// Sorted by `rec_key`. A repeated name has several entries, and the last one counts.
    Object(Vec<(u64, Rec)>),
}

/// What one record is accounted as: itself, in lists that double while they grow, its key, and the roots
/// of its value and name (`tests/text_memory.rs` measures it).
const REC_BYTES: u64 = 224;

fn rec_key(k: Key) -> u64 {
    match k {
        Key::Index(i) => i as u64,
        Key::Atom(a) => 1 << 32 | a.id() as u64,
    }
}

impl Rec {
    /// The record of the element or property `k`.
    fn member(&self, k: Key) -> Option<&Rec> {
        match (&self.src, k) {
            (RecSrc::Array(v), Key::Index(i)) => v.get(i as usize),
            (RecSrc::Object(v), _) => {
                let k = rec_key(k);
                let end = v.partition_point(|e| e.0 <= k);
                v[..end].last().filter(|e| e.0 == k).map(|e| &e.1)
            }
            _ => None,
        }
    }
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
    json_parse_text(vm, s, reviver)
}

fn json_parse_text(vm: &mut Vm, s: Handle<Str>, reviver: Value) -> R<Value> {
    let chars = vm.heap.flat(s)?;
    vm.heap.budget.charge(Budget::read_fuel(chars.len() as u64))?;
    // The text in UTF-16.
    let text_bytes = 2 * chars.len() as u64;
    vm.heap.reserve_external(text_bytes)?;
    let units = chars.to_units();
    let mut p = P {
        u: &units,
        i: 0,
        recs: None,
        held: text_bytes,
    };
    let r = if vm.is_callable(reviver) {
        json_revive(vm, &mut p, reviver)
    } else {
        vm.json_text(&mut p)
    };
    vm.heap.budget.release_external(p.held);
    r
}

/// `JSON.parse` with a reviver.
fn json_revive(vm: &mut Vm, p: &mut P, reviver: Value) -> R<Value> {
    scope(vm, |vm| {
        p.recs = Some(Vec::new());
        let v = vm.json_text(p)?;
        let rec = p.recs.take().and_then(|mut r| r.pop());
        let root = vm.heap.new_object(Some(vm.realm.object_proto))?;
        vm.temp_roots.push(Value::Object(root));
        let empty = vm.json_empty_key()?;
        vm.define_data(root, empty, v, PropFlags::DEFAULT)?;
        vm.json_internalize(root, empty, reviver, rec.as_ref().map(|r| (r, p.u)), 0)
    })
}

/// `JSON.rawJSON(text)`: an object that `JSON.stringify` writes out as `text`, a JSON primitive.
fn json_raw(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let s = vm.to_string(vm.arg(args, 0))?;
    let chars = vm.heap.flat(s)?;
    vm.heap.budget.charge(Budget::read_fuel(chars.len() as u64))?;
    // The text in UTF-16, and a string in it as it is collected in a list that doubles.
    let text_bytes = 8 * chars.len() as u64;
    vm.heap.reserve_external(text_bytes)?;
    let r = json_check_raw(vm, &chars.to_units());
    vm.heap.budget.release_external(text_bytes);
    r?;
    let o = vm.heap.new_object_of(None, Class::RawJson)?;
    let k = vm.heap.intern_permanent("rawJSON")?;
    vm.heap
        .define(o, k, Value::String(s), PropFlags(PropFlags::ENUMERABLE))?;
    vm.heap.set_extensible(o, false);
    Ok(Value::Object(o))
}

/// Refuse text that is not one JSON primitive with nothing around it.
fn json_check_raw(vm: &mut Vm, units: &[u16]) -> R<()> {
    let space = |c: Option<&u16>| matches!(c, None | Some(0x09 | 0x0a | 0x0d | 0x20));
    if space(units.first()) || space(units.last()) || matches!(units[0], 0x5b | 0x7b) {
        return Err(vm.syntax_error("JSON.rawJSON requires the JSON text of a primitive value"));
    }
    vm.json_text(&mut P {
        u: units,
        i: 0,
        recs: None,
        held: 0,
    })?;
    Ok(())
}

/// `JSON.isRawJSON(v)`.
fn json_is_raw(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    Ok(Value::Bool(
        matches!(v, Value::Object(h) if matches!(vm.heap.class(h), Class::RawJson)),
    ))
}

impl Vm {
    /// The value of a JSON text.
    pub(super) fn json_of(&mut self, text: Value) -> R<Value> {
        let s = self.to_string(text)?;
        json_parse_text(self, s, Value::Undefined)
    }

    fn json_empty_key(&mut self) -> R<Key> {
        let a = self.heap.intern("")?;
        self.keep_atom(a)?;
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

    /// A whole text: one value and nothing after it.
    fn json_text(&mut self, p: &mut P) -> R<Value> {
        let v = self.json_value(p, 0)?;
        p.skip_ws();
        if p.peek().is_some() {
            return Err(self.json_unexpected(p));
        }
        Ok(v)
    }

    fn json_value(&mut self, p: &mut P, depth: usize) -> R<Value> {
        if depth > MAX_DEPTH {
            return Err(self.too_deep());
        }
        self.heap.budget.charge(VALUE_FUEL)?;
        p.skip_ws();
        let start = p.i;
        let v = self.json_value_at(p, depth)?;
        // An array or object has recorded itself, with what is in it.
        if p.recs.is_some() && !matches!(v, Value::Object(_)) {
            self.json_record(p, v, RecSrc::Text(start, p.i))?;
        }
        Ok(v)
    }

    fn json_record(&mut self, p: &mut P, value: Value, src: RecSrc) -> R<()> {
        self.heap.reserve_external(REC_BYTES)?;
        p.held += REC_BYTES;
        self.temp_roots.push(value);
        if let Some(r) = &mut p.recs {
            r.push(Rec { value, src });
        }
        Ok(())
    }

    fn json_value_at(&mut self, p: &mut P, depth: usize) -> R<Value> {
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
        let mark = p.recs.as_ref().map_or(0, Vec::len);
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
        let v = Value::Object(self.new_array(elems)?);
        self.heap.budget.release_external(held);
        p.held -= held;
        if let Some(r) = &mut p.recs {
            let items = r.split_off(mark);
            self.json_record(p, v, RecSrc::Array(items))?;
        }
        Ok(v)
    }

    /// Finish an object: record it with its entries, whose values' records are those past `mark`.
    fn json_object_done(&mut self, p: &mut P, obj: Handle<Obj>, mark: usize, names: Vec<u64>) -> R<Value> {
        let v = Value::Object(obj);
        if let Some(r) = &mut p.recs {
            let mut entries: Vec<(u64, Rec)> = names.into_iter().zip(r.split_off(mark)).collect();
            entries.sort_by_key(|e| e.0);
            self.json_record(p, v, RecSrc::Object(entries))?;
        }
        Ok(v)
    }

    /// Collect an element of an array: the list doubles, and both copies count while it does.
    fn json_elem(&mut self, p: &mut P, elems: &mut Vec<Value>, v: Value) -> R<()> {
        if elems.len() == elems.capacity() {
            let old = elems.capacity();
            let new = (2 * old).max(4);
            self.heap.reserve_external(new as u64 * ELEM_BYTES)?;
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
        let mark = p.recs.as_ref().map_or(0, Vec::len);
        let mut names: Vec<u64> = Vec::new();
        p.skip_ws();
        if p.peek() == Some(0x7d) {
            p.i += 1;
            return self.json_object_done(p, obj, mark, names);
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
            if p.recs.is_some() {
                self.temp_atoms.push(atom);
                names.push(rec_key(key));
            }
            p.skip_ws();
            match p.peek() {
                Some(0x2c) => p.i += 1,
                Some(0x7d) => {
                    p.i += 1;
                    return self.json_object_done(p, obj, mark, names);
                }
                _ => return Err(self.json_unexpected(p)),
            }
        }
    }

    /// The own enumerable string-keyed properties of `h`, in order. Their atoms are pinned for as
    /// long as the caller's scope lasts.
    fn json_keys(&mut self, h: Handle<Obj>) -> R<Vec<Key>> {
        self.own_key_list(h, true, super::object::KeyKind::Strings)
    }

    /// `InternalizeJSONProperty(holder, name, reviver, record)`. `rec` is what the text said about this
    /// place, with the text; it no longer counts once script has put another value there.
    ///
    /// This calls itself once for each level of nesting, so what does not need to stay on the stack
    /// meanwhile is in functions of its own, never inlined (`tools/stack.mjs`).
    fn json_internalize(
        &mut self,
        holder: Handle<Obj>,
        name: Key,
        reviver: Value,
        rec: Option<(&Rec, &[u16])>,
        depth: usize,
    ) -> R<Value> {
        if depth > MAX_DEPTH {
            return Err(self.too_deep());
        }
        self.heap.budget.charge(1)?;
        let val = self.get_value(Value::Object(holder), name)?;
        scope(self, |vm| {
            vm.temp_roots.push(val);
            let rec = match rec {
                Some((r, text)) if vm.same_value(r.value, val)? => Some((r, text)),
                _ => None,
            };
            if let Value::Object(o) = val {
                let (len, keys) = vm.json_members(o)?;
                for i in 0..len {
                    let k = keys.as_ref().map_or(Key::Index(i as u32), |ks| ks[i as usize]);
                    let inner = rec.and_then(|(r, text)| r.member(k).map(|r| (r, text)));
                    let el = vm.deeper(JSON_VALUE, |vm| vm.json_internalize(o, k, reviver, inner, depth + 1))?;
                    vm.json_put(o, k, el)?;
                }
            }
            vm.json_call_reviver(holder, name, reviver, val, rec)
        })
    }

    /// How many members of `o` a reviver visits, and their names unless `o` is an array. Array indices
    /// are produced one at a time: the length can be enormous and the fuel charged per element is what
    /// stops a run, not the memory of a key list.
    #[inline(never)]
    fn json_members(&mut self, o: Handle<Obj>) -> R<(u64, Option<Vec<Key>>)> {
        if self.is_array(Value::Object(o))? {
            return Ok((len_of(self, o)? as u64, None));
        }
        let keys = self.json_keys(o)?;
        Ok((keys.len() as u64, Some(keys)))
    }

    /// Put what the reviver returned for `o[k]` in its place, or remove the property.
    #[inline(never)]
    fn json_put(&mut self, o: Handle<Obj>, k: Key, el: Value) -> R<()> {
        if matches!(el, Value::Undefined) {
            self.delete_property(o, k)?;
        } else {
            // CreateDataProperty: a refusal (a non-configurable property, a non-extensible object) is
            // not an error. A proxy's trap may throw.
            self.with_root(el, |vm| {
                vm.define_own_property(o, k, &Desc::data(el, PropFlags::DEFAULT))
            })?;
        }
        Ok(())
    }

    /// Call the reviver for `holder[name]`, which is `val`. The third argument has the source of a
    /// primitive.
    #[inline(never)]
    fn json_call_reviver(
        &mut self,
        holder: Handle<Obj>,
        name: Key,
        reviver: Value,
        val: Value,
        rec: Option<(&Rec, &[u16])>,
    ) -> R<Value> {
        let context = self.heap.new_object(Some(self.realm.object_proto))?;
        self.temp_roots.push(Value::Object(context));
        if let Some((
            &Rec {
                src: RecSrc::Text(a, b),
                ..
            },
            text,
        )) = rec
        {
            self.heap.budget.charge(Budget::copy_fuel((b - a) as u64))?;
            let source = self.heap.new_str(Chars::from_vec(text[a..b].to_vec()))?;
            let k = self.heap.intern_permanent("source")?;
            self.heap
                .define(context, k, Value::String(source), PropFlags::DEFAULT)?;
        }
        let name_v = self.key_value(name)?;
        self.call_value(reviver, Value::Object(holder), &[name_v, val, Value::Object(context)])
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
    /// The text of a `JSON.rawJSON` object.
    Raw(Handle<Str>),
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
        vm.keep_atom(to_json)?;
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
                        let k = vm.to_key_once(n)?;
                        if !names.contains(&k) {
                            vm.keep_key(k)?;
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
    #[inline(never)]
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
                Class::RawJson => {
                    let k = self.heap.intern_permanent("rawJSON")?;
                    if let Value::String(s) = self.get_value(value, Key::Atom(k))? {
                        return Ok(Prep::Raw(s));
                    }
                }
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

    /// The second half: write what `json_prep` decided on, objects and arrays recursively. As in
    /// `json_internalize`, only what a level of nesting needs is in the two functions that recurse.
    fn json_emit(&mut self, st: &mut Ser, prep: Prep, depth: usize) -> R<()> {
        let Prep::Object(o) = prep else {
            return self.json_emit_primitive(st, prep);
        };
        scope(self, |vm| {
            vm.temp_roots.push(Value::Object(o));
            vm.deeper(JSON_VALUE, |vm| vm.json_emit_object(st, o, depth))
        })
    }

    #[inline(never)]
    fn json_emit_primitive(&mut self, st: &mut Ser, prep: Prep) -> R<()> {
        match prep {
            Prep::Skip | Prep::Object(_) => Ok(()),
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
            Prep::Raw(s) => {
                let c = self.heap.flat(s)?;
                self.json_push(st, &c.to_units())
            }
        }
    }

    /// What comes before a member: the comma, the line break, and the name `k` if there is one.
    #[inline(never)]
    fn json_member_head(&mut self, st: &mut Ser, first: bool, k: Option<Key>) -> R<()> {
        if !first {
            self.json_push(st, &[0x2c])?;
        }
        if !st.gap.is_empty() {
            let mut nl = vec![0x0a];
            nl.extend_from_slice(&st.indent);
            self.json_push(st, &nl)?;
        }
        if let Some(k) = k {
            let name = self.json_key_units(k);
            self.json_quote(st, &name)?;
            self.json_push(st, &[0x3a])?;
            if !st.gap.is_empty() {
                self.json_push(st, &[0x20])?;
            }
        }
        Ok(())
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
            self.json_member_head(st, !any, (!is_array).then_some(k))?;
            any = true;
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
