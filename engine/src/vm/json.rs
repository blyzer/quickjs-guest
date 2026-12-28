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
//! any call into script (`toJSON`, a replacer, a reviver, a getter, a proxy's trap, the conversion of a
//! wrapper object), because such a call can collect.
//!
//! Script can also start another `parse` or `stringify` while one is under way, so every buffer and list
//! is counted for as long as it is held, and given back however the call ends.

use super::array::{len_of, MADE_BYTES};
use super::desc::Desc;
use super::object::look_fuel;
use super::Ex;
use super::{Argv, Key, Vm, R};
use crate::arena::Handle;
use crate::atom::ATOM_BASE;
use crate::budget::{Budget, Trap};
use crate::chars::{Chars, Units};
use crate::heap::Heap;
use crate::num::{number_to_string, string_to_number};
use crate::shape::PropFlags;
use crate::stack::JSON_VALUE;
use crate::value::{Class, Obj, Str, Value, MAX_STRING_LEN, STR_BASE};
use std::collections::BTreeSet;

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
}

/// Run `f` and drop whatever it rooted, on success and on error alike.
fn scope<T>(vm: &mut Vm, f: impl FnOnce(&mut Vm) -> R<T>) -> R<T> {
    let (roots, atoms) = (vm.temp_roots.len(), vm.key_mark());
    let r = f(vm);
    vm.temp_roots.truncate(roots);
    vm.unroot_atoms(atoms);
    r
}

// ---- what is counted ---------------------------------------------------------------------------

/// The first capacity of a `Text`, in units.
const MIN_CHUNK: usize = 32;
/// The largest capacity of a chunk, in units: what the last one leaves unused is little next to a text of
/// many.
const MAX_CHUNK: usize = 1 << 16;
/// Bytes of a chunk itself, in the list of them.
const CHUNK_BYTES: u64 = 32;
/// Strings shorter than this many units are made before the heap counts them.
const SHORT: usize = 1024;

/// Escapes and runs of plain text up to `SHORT_RUN` between them are appended together, up to `GATHER` units.
const GATHER: usize = 64;
const SHORT_RUN: usize = 16;

/// Text in the making, in chunks that are never copied before the text is whole: Latin-1 until the first
/// unit that is not, UTF-16 from there on. A text whose own size fits twice next to what is alive can be
/// made. What the chunks take is counted, and whoever made the text ends it with `finish` or `release`.
#[derive(Default)]
pub(super) struct Text {
    /// The chunk that is being filled: `wide` says which of the two.
    narrow: Vec<u8>,
    units: Vec<u16>,
    wide: bool,
    /// Units that it has room for.
    room: usize,
    /// The chunks before it, all the Latin-1 ones first.
    full: Vec<Vec<u8>>,
    full_wide: Vec<Vec<u16>>,
    /// Units written.
    pub(super) len: usize,
    held: u64,
}

impl Text {
    /// Begin a chunk for the next `more` units or some of them. Chunks double up to `MAX_CHUNK`.
    #[inline(never)]
    fn chunk(&mut self, heap: &mut Heap, more: usize, wide: bool) -> Result<(), Trap> {
        if more > MAX_STRING_LEN - self.len {
            return Err(Trap::StringTooLong);
        }
        let units = self.len.max(more).clamp(MIN_CHUNK, MAX_CHUNK);
        let bytes = CHUNK_BYTES + ((units as u64) << wide as u32);
        heap.reserve_external(bytes)?;
        self.held += bytes;
        self.end_chunk();
        self.wide = wide;
        self.room = units;
        if wide {
            self.units = Vec::with_capacity(units);
        } else {
            self.narrow = Vec::with_capacity(units);
        }
        Ok(())
    }

    /// About what the chunks for `more` further units take, and no less. The units can come in pieces of any size: the
    /// chunks that get full hold no more than `more` units, and the last one is as long as the text at most.
    fn bytes_for(&self, more: usize, wide: bool) -> u64 {
        if more <= self.room && (self.wide || !wide) {
            return 0;
        }
        // A longer text is an error, and a longer number may not fit 32 bits.
        let more = more.min(MAX_STRING_LEN);
        let chunk = (self.len + more).clamp(MIN_CHUNK, MAX_CHUNK);
        // Chunks double until they are `chunk` long.
        let doubled = (chunk / self.len.clamp(MIN_CHUNK, MAX_CHUNK)).ilog2() as usize;
        let chunks = CHUNK_BYTES * (3 + doubled + more / MAX_CHUNK) as u64;
        // The first unit that is not Latin-1 leaves the rest of a Latin-1 chunk unused.
        let left = if wide && !self.wide {
            CHUNK_BYTES + chunk as u64
        } else {
            0
        };
        chunks + left + (((chunk + more) as u64) << (self.wide || wide) as u32)
    }

    fn end_chunk(&mut self) {
        if !self.narrow.is_empty() {
            self.full.push(std::mem::take(&mut self.narrow));
        }
        if !self.units.is_empty() {
            self.full_wide.push(std::mem::take(&mut self.units));
        }
    }

    #[inline]
    fn push(&mut self, heap: &mut Heap, unit: u16) -> Result<(), Trap> {
        if self.room == 0 || (unit > 0xff && !self.wide) {
            self.chunk(heap, 1, self.wide || unit > 0xff)?;
        }
        self.room -= 1;
        self.len += 1;
        if self.wide {
            self.units.push(unit);
        } else {
            self.narrow.push(unit as u8);
        }
        Ok(())
    }

    #[inline]
    fn push_latin1(&mut self, heap: &mut Heap, mut text: &[u8]) -> Result<(), Trap> {
        while text.len() > self.room {
            let (now, rest) = text.split_at(self.room);
            self.put_latin1(now);
            self.chunk(heap, rest.len(), self.wide)?;
            text = rest;
        }
        self.put_latin1(text);
        Ok(())
    }

    /// Append what there is room for.
    #[inline]
    fn put_latin1(&mut self, text: &[u8]) {
        self.room -= text.len();
        self.len += text.len();
        if self.wide {
            self.units.extend(text.iter().map(|&b| b as u16));
        } else {
            self.narrow.extend_from_slice(text);
        }
    }

    #[inline]
    fn push_units(&mut self, heap: &mut Heap, mut text: &[u16]) -> Result<(), Trap> {
        if !self.wide {
            let at = text.iter().position(|&u| u > 0xff).unwrap_or(text.len());
            let (narrow, rest) = text.split_at(at);
            self.push_narrow(heap, narrow)?;
            if rest.is_empty() {
                return Ok(());
            }
            text = rest;
            self.chunk(heap, text.len(), true)?;
        }
        while text.len() > self.room {
            let (now, rest) = text.split_at(self.room);
            self.put_units(now);
            self.chunk(heap, rest.len(), true)?;
            text = rest;
        }
        self.put_units(text);
        Ok(())
    }

    fn put_units(&mut self, text: &[u16]) {
        self.room -= text.len();
        self.len += text.len();
        self.units.extend_from_slice(text);
    }

    /// Append units below 256 to a text that is still Latin-1.
    fn push_narrow(&mut self, heap: &mut Heap, mut text: &[u16]) -> Result<(), Trap> {
        loop {
            let (now, rest) = text.split_at(text.len().min(self.room));
            self.room -= now.len();
            self.len += now.len();
            self.narrow.extend(now.iter().map(|&u| u as u8));
            if rest.is_empty() {
                return Ok(());
            }
            self.chunk(heap, rest.len(), false)?;
            text = rest;
        }
    }

    /// The text as string contents. Both exist for a moment, and both count.
    fn finish(&mut self, heap: &mut Heap) -> Result<Chars, Trap> {
        let bytes = (self.len as u64) << self.wide as u32;
        heap.reserve_external(bytes)?;
        let chars = if self.full.is_empty() && !self.wide {
            Chars::from_latin1(&self.narrow)
        } else {
            self.end_chunk();
            let narrow = self.full.iter().map(|c| Units::Latin1(c));
            let mut chunks = narrow.chain(self.full_wide.iter().map(|c| Units::Utf16(c)));
            Chars::join_back(|| chunks.next_back(), self.len, self.wide).expect("the width is right")
        };
        heap.budget.release_external(bytes);
        self.release(heap);
        Ok(chars)
    }

    /// The text for the host. Both exist for a moment, and what the result takes stays counted: whoever gets it
    /// gives back its length. A surrogate is written only in a pair, which two chunks can share.
    pub(super) fn finish_utf8(&mut self, heap: &mut Heap) -> Result<String, Trap> {
        self.end_chunk();
        let narrow = self.full.iter().flatten().map(|&b| b as u16);
        let units = || narrow.clone().chain(self.full_wide.iter().flatten().copied());
        let bytes = utf8_len(units());
        heap.reserve_external(bytes as u64)?;
        let mut out = String::with_capacity(bytes);
        out.extend(char::decode_utf16(units()).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
        self.release(heap);
        Ok(out)
    }

    pub(super) fn release(&mut self, heap: &mut Heap) {
        heap.budget.release_external(self.held);
        *self = Text::default();
    }
}

/// Bytes of a text as `char::decode_utf16` reads it, in UTF-8.
pub(super) fn utf8_len(units: impl Iterator<Item = u16>) -> usize {
    char::decode_utf16(units).map(|c| c.map_or(3, char::len_utf8)).sum()
}

/// `Chars::byte_size` of the string with these units.
fn text_bytes(units: &[u16]) -> u64 {
    let wide = units.iter().fold(0, |a, &u| a | u) > 0xff;
    (units.len() as u64) << wide as u32
}

/// Append to a list whose items count `bytes` each: it doubles, and both copies count while it does.
/// What the list holds is part of `held`.
fn push_counted<T>(heap: &mut Heap, held: &mut u64, list: &mut Vec<T>, item: T, bytes: u64) -> Result<(), Trap> {
    if list.len() == list.capacity() {
        let old = list.capacity();
        let new = (2 * old).max(4);
        heap.reserve_external(new as u64 * bytes)?;
        list.reserve_exact(new - old);
        heap.budget.release_external(old as u64 * bytes);
        *held += (new - old) as u64 * bytes;
    }
    list.push(item);
    Ok(())
}

/// Bytes of a name in the list of a replacer's names.
const KEY_BYTES: u64 = 8;
/// Bytes of a name's atom on `temp_atoms`, a list that doubles.
const PIN_BYTES: u64 = 8;

// ---- parse -----------------------------------------------------------------------------------

struct P<'a> {
    u: &'a [u16],
    i: usize,
    /// For a reviver: the records of the values parsed and not yet put into their container's.
    recs: Option<Vec<Rec>>,
    /// Bytes counted for the text, the lists of elements that are being built (see `push_counted`)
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

    /// Go to the next unit that a string literal cannot have as it is, or that ends it.
    fn skip_plain(&mut self) {
        let rest = &self.u[self.i..];
        self.i += rest
            .iter()
            .position(|&c| c == 0x22 || c == 0x5c || c < 0x20)
            .unwrap_or(rest.len());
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

/// Whether `units` are a text that `json_text` accepts. It makes nothing, so a host can be told before there is room
/// for the value.
pub(super) fn is_json(units: impl Iterator<Item = u16>) -> bool {
    let mut u = units.peekable();
    // For each level whether it is an object. A value may be inside of `MAX_DEPTH` others.
    let mut objects = [false; MAX_DEPTH + 1];
    let mut depth = 0;
    let digits = |u: &mut std::iter::Peekable<_>| {
        let mut n = 0;
        while u.next_if(|c| matches!(c, 0x30..=0x39)).is_some() {
            n += 1;
        }
        n > 0
    };
    let space =
        |u: &mut std::iter::Peekable<_>| while u.next_if(|c| matches!(c, 0x20 | 0x09 | 0x0a | 0x0d)).is_some() {};
    fn string(u: &mut impl Iterator<Item = u16>) -> bool {
        if u.next() != Some(0x22) {
            return false;
        }
        loop {
            match u.next() {
                Some(0x22) => return true,
                Some(0x5c) => match u.next() {
                    Some(0x22 | 0x5c | 0x2f | 0x62 | 0x66 | 0x6e | 0x72 | 0x74) => {}
                    Some(0x75) => {
                        for _ in 0..4 {
                            if !matches!(u.next(), Some(0x30..=0x39 | 0x61..=0x66 | 0x41..=0x46)) {
                                return false;
                            }
                        }
                    }
                    _ => return false,
                },
                Some(0x20..) => {}
                _ => return false,
            }
        }
    }
    // With its name, the next member of the object it is in.
    let mut named = false;
    loop {
        space(&mut u);
        if std::mem::take(&mut named) {
            if !string(&mut u) {
                return false;
            }
            space(&mut u);
            if u.next() != Some(0x3a) {
                return false;
            }
            space(&mut u);
        }
        let ok = match u.peek() {
            Some(&open @ (0x5b | 0x7b)) => {
                u.next();
                space(&mut u);
                // The same letter 2 further closes it.
                if u.next_if(|&c| c == open + 2).is_none() {
                    if depth == MAX_DEPTH {
                        return false;
                    }
                    depth += 1;
                    objects[depth] = open == 0x7b;
                    named = objects[depth];
                    continue;
                }
                true
            }
            Some(0x22) => string(&mut u),
            Some(0x2d | 0x30..=0x39) => {
                u.next_if(|&c| c == 0x2d);
                (u.next_if(|&c| c == 0x30).is_some() || digits(&mut u))
                    && (u.next_if(|&c| c == 0x2e).is_none() || digits(&mut u))
                    && (u.next_if(|c| matches!(c, 0x65 | 0x45)).is_none() || {
                        u.next_if(|c| matches!(c, 0x2b | 0x2d));
                        digits(&mut u)
                    })
            }
            Some(&c) => {
                let word = match c {
                    0x74 => "true",
                    0x66 => "false",
                    _ => "null",
                };
                word.bytes().all(|b| u.next() == Some(u16::from(b)))
            }
            None => false,
        };
        if !ok {
            return false;
        }
        // What follows a value.
        loop {
            space(&mut u);
            match (depth, u.next()) {
                (0, end) => return end.is_none(),
                (_, Some(0x2c)) => {
                    named = objects[depth];
                    break;
                }
                (_, Some(c)) if c == if objects[depth] { 0x7d } else { 0x5d } => depth -= 1,
                _ => return false,
            }
        }
    }
}

fn json_parse(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let (text, reviver) = (vm.arg(args, 0), vm.arg(args, 1));
    let s = vm.to_string(text)?;
    json_parse_text(vm, s, reviver)
}

fn json_parse_text(vm: &mut Vm, s: Handle<Str>, reviver: Value) -> R<Value> {
    let chars = vm.flat_in_room(s)?;
    vm.heap.budget.charge(Budget::read_fuel(chars.len() as u64))?;
    // The text in UTF-16.
    let text_bytes = 2 * chars.len() as u64;
    vm.room_beside(Value::String(s), text_bytes);
    vm.heap.reserve_external(text_bytes)?;
    let units = chars.to_units();
    // Nothing keeps the string itself while a reviver runs, so its text must not live on uncounted.
    drop(chars);
    let mut p = P {
        u: &units,
        i: 0,
        recs: None,
        held: text_bytes,
    };
    let r = if vm.is_callable(reviver) {
        scope(vm, |vm| json_revive(vm, &mut p, reviver))
    } else {
        vm.json_text_in_room(&mut p)
    };
    vm.heap.budget.release_external(p.held);
    r
}

/// What every step of the reviver's walk needs.
struct Revival<'a> {
    reviver: Value,
    text: &'a [u16],
}

/// `JSON.parse` with a reviver. The caller drops the roots.
fn json_revive(vm: &mut Vm, p: &mut P, reviver: Value) -> R<Value> {
    // The object around the value is whole before the text is read: nothing is asked for after that.
    let root = vm.heap.new_object(Some(vm.realm.object_proto))?;
    vm.temp_roots.push(Value::Object(root));
    let empty = vm.json_empty_key()?;
    vm.define_data(root, empty, Value::Undefined, PropFlags::DEFAULT)?;
    p.recs = Some(Vec::new());
    let v = vm.json_text_in_room(p)?;
    let rec = p.recs.take().and_then(|mut r| r.pop());
    vm.define_data(root, empty, v, PropFlags::DEFAULT)?;
    let w = Revival { reviver, text: p.u };
    vm.json_internalize(&w, root, empty, rec.as_ref(), 0)
}

/// `JSON.rawJSON(text)`: an object that `JSON.stringify` writes out as `text`, a JSON primitive.
fn json_raw(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let s = vm.to_string(vm.arg(args, 0))?;
    let chars = vm.flat_in_room(s)?;
    vm.heap.budget.charge(Budget::read_fuel(chars.len() as u64))?;
    // The text in UTF-16.
    let text_bytes = 2 * chars.len() as u64;
    vm.room_beside(Value::String(s), text_bytes);
    vm.heap.reserve_external(text_bytes)?;
    vm.temp_roots.push(Value::String(s));
    let r = json_check_raw(vm, &chars.to_units());
    vm.temp_roots.pop();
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
    vm.json_text_in_room(&mut P {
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

    /// The value of a JSON text whose UTF-16 is in `units` already, for the host. The caller counts those.
    pub(super) fn json_of_units(&mut self, units: &[u16]) -> R<Value> {
        self.heap.budget.charge(Budget::read_fuel(units.len() as u64))?;
        let mut p = P {
            u: units,
            i: 0,
            recs: None,
            held: 0,
        };
        let r = self.json_text_in_room(&mut p);
        self.heap.budget.release_external(p.held);
        r
    }

    /// What `JSON.stringify(v)` gives, for the host: `None` for undefined. Its bytes stay counted, outside the
    /// heap, until the caller gives them back.
    pub(super) fn json_for_host(&mut self, v: Value) -> R<Option<String>> {
        // `v` is a root there.
        let args = Argv {
            base: self.stack.len(),
            len: 1,
        };
        self.stack.push(v);
        let r = scope(self, |vm| {
            let to_json = vm.heap.intern("toJSON")?;
            vm.keep_atom(to_json)?;
            let mut st = Ser::new(to_json);
            let r = json_write(vm, &mut st, args).and_then(|any| {
                if !any {
                    return Ok(None);
                }
                // Three bytes for a unit are the most.
                vm.make_room(3 * st.out.len as u64);
                Ok(Some(st.out.finish_utf8(&mut vm.heap)?))
            });
            st.out.release(&mut vm.heap);
            vm.heap.budget.release_external(st.held);
            r
        });
        self.stack.truncate(args.base);
        r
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

    /// `json_text`, not refused for want of memory because garbage was in the way: then the text is read once
    /// more, and paid for once more, after a collection.
    fn json_text_in_room(&mut self, p: &mut P) -> R<Value> {
        let (roots, atoms, held) = (self.temp_roots.len(), self.key_mark(), p.held);
        let r = self.json_text(p);
        if !matches!(r, Err(Ex::Trap(Trap::OutOfMemory))) {
            return r;
        }
        self.temp_roots.truncate(roots);
        self.unroot_atoms(atoms);
        self.heap.budget.release_external(p.held - held);
        (p.held, p.i) = (held, 0);
        p.recs = p.recs.is_some().then(Vec::new);
        match self.collect_for_retry() {
            true => {
                self.heap.budget.charge(Budget::read_fuel(p.u.len() as u64))?;
                self.json_text(p)
            }
            false => r,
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
            return Err(self.stack_overflow());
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
        self.heap.budget.one_more(&mut self.temp_roots)?;
        self.temp_roots.push(value);
        if let Some(r) = &mut p.recs {
            self.heap.budget.one_more(r)?;
            r.push(Rec { value, src });
        }
        Ok(())
    }

    fn json_value_at(&mut self, p: &mut P, depth: usize) -> R<Value> {
        match p.peek() {
            Some(0x7b) => self.deeper(JSON_VALUE, |vm| vm.json_object(p, depth)),
            Some(0x5b) => self.deeper(JSON_VALUE, |vm| vm.json_array(p, depth)),
            Some(0x22) => {
                let chars = self.json_string(p)?;
                Ok(Value::String(self.heap.new_str(chars)?))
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
        // The digits are copied to be read.
        let copy = (p.i - start) as u64;
        self.heap.reserve_external(copy)?;
        let n = string_to_number(&p.u[start..p.i]);
        self.heap.budget.release_external(copy);
        let digits = p.u[start..p.i].iter().copied();
        self.heap.budget.charge(crate::num::digits_fuel(digits, n))?;
        Ok(Value::Number(n))
    }

    /// A string literal, its units unescaped. `p` is at the opening quote.
    fn json_string(&mut self, p: &mut P) -> R<Chars> {
        p.i += 1;
        let start = p.i;
        p.skip_plain();
        if p.peek() == Some(0x22) {
            p.i += 1;
            return self.json_slice(&p.u[start..p.i - 1]);
        }
        let mut out = Text::default();
        let r = self
            .json_escaped(p, &mut out, start)
            .and_then(|()| Ok(out.finish(&mut self.heap)?));
        out.release(&mut self.heap);
        r
    }

    /// A part of the text as string contents, which the caller puts into the heap at once.
    fn json_slice(&mut self, units: &[u16]) -> R<Chars> {
        if units.len() >= SHORT {
            self.heap.budget.check_fits(text_bytes(units))?;
        }
        Ok(Chars::from_units(units))
    }

    /// The rest of a string literal with an escape in it, or with an error. What is between `from` and
    /// where `p` is stands for itself.
    #[inline(never)]
    fn json_escaped(&mut self, p: &mut P, out: &mut Text, mut from: usize) -> R<()> {
        let mut near = [0u16; GATHER + 1];
        let mut n = 0;
        loop {
            let plain = &p.u[from..p.i];
            if n + plain.len() > GATHER {
                out.push_units(&mut self.heap, &near[..n])?;
                n = 0;
            }
            if plain.len() <= SHORT_RUN {
                near[n..n + plain.len()].copy_from_slice(plain);
                n += plain.len();
            } else {
                out.push_units(&mut self.heap, &near[..n])?;
                n = 0;
                out.push_units(&mut self.heap, plain)?;
            }
            match p.peek() {
                None => return Err(self.syntax_error("Unterminated string in JSON")),
                Some(0x22) => {
                    p.i += 1;
                    return Ok(out.push_units(&mut self.heap, &near[..n])?);
                }
                Some(0x5c) => p.i += 1,
                Some(_) => return Err(self.json_unexpected(p)),
            }
            let Some(e) = p.peek() else {
                return Err(self.syntax_error("Unterminated string in JSON"));
            };
            p.i += 1;
            let unit = match e {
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
            };
            near[n] = unit;
            n += 1;
            from = p.i;
            p.skip_plain();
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
                push_counted(&mut self.heap, &mut p.held, &mut elems, v, ELEM_BYTES)?;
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
            self.heap.check_real(((r.len() - mark) * size_of::<Rec>()) as u64)?;
            let items = r.split_off(mark);
            self.json_record(p, v, RecSrc::Array(items))?;
        }
        Ok(v)
    }

    /// Finish an object: record it with its entries, whose values' records are those past `mark`.
    fn json_object_done(&mut self, p: &mut P, obj: Handle<Obj>, mark: usize, names: Vec<u64>) -> R<Value> {
        let v = Value::Object(obj);
        if let Some(r) = &mut p.recs {
            // The records apart, with the names, and again while they are sorted.
            self.heap
                .check_real(((r.len() - mark) * (3 * size_of::<Rec>() + 16)) as u64)?;
            let mut entries: Vec<(u64, Rec)> = names.into_iter().zip(r.split_off(mark)).collect();
            entries.sort_by_key(|e| e.0);
            self.json_record(p, v, RecSrc::Object(entries))?;
        }
        Ok(v)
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
            // Nothing collects while a text is parsed.
            let atom = self.heap.intern_chars(&name)?;
            p.skip_ws();
            if p.peek() != Some(0x3a) {
                return Err(self.json_unexpected(p));
            }
            p.i += 1;
            let v = self.json_value(p, depth + 1)?;
            let key = self.key_of_atom(atom);
            // CreateDataProperty: `__proto__` is an ordinary key here, and a repeated key keeps
            // its first position with the last value.
            self.define_data(obj, key, v, PropFlags::DEFAULT)?;
            if p.recs.is_some() {
                self.heap.budget.one_more(&mut self.temp_atoms)?;
                self.temp_atoms.push(atom);
                self.heap.budget.one_more(&mut names)?;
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

    /// The own enumerable string-keyed properties of `h`, in order. Their atoms are pinned, and the list
    /// counts, for as long as the caller's scope lasts.
    fn json_keys(&mut self, h: Handle<Obj>) -> R<Vec<Key>> {
        self.own_key_list(h, true, super::object::KeyKind::Strings)
    }

    /// `InternalizeJSONProperty(holder, name, reviver, record)`. `rec` is what the text said about this
    /// place; it no longer counts once script has put another value there.
    ///
    /// This calls itself once for each level of nesting, so what does not need to stay on the stack
    /// meanwhile is in functions of its own, never inlined (`tools/stack.mjs`).
    fn json_internalize(
        &mut self,
        w: &Revival,
        holder: Handle<Obj>,
        name: Key,
        rec: Option<&Rec>,
        depth: usize,
    ) -> R<Value> {
        if depth > MAX_DEPTH {
            return Err(self.stack_overflow());
        }
        self.heap.budget.charge(1)?;
        let val = self.get_value(Value::Object(holder), name)?;
        scope(self, |vm| {
            vm.temp_roots.push(val);
            let rec = match rec {
                Some(r) if vm.same_value(r.value, val)? => Some(r),
                _ => None,
            };
            if let Value::Object(o) = val {
                let (len, keys) = vm.json_members(o)?;
                for i in 0..len {
                    let k = keys.as_ref().map_or(Key::Index(i as u32), |ks| ks[i as usize]);
                    let inner = rec.and_then(|r| r.member(k));
                    let el = vm.deeper(JSON_VALUE, |vm| vm.json_internalize(w, o, k, inner, depth + 1))?;
                    vm.json_put(o, k, el)?;
                }
            }
            vm.json_call_reviver(w, holder, name, val, rec)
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
        w: &Revival,
        holder: Handle<Obj>,
        name: Key,
        val: Value,
        rec: Option<&Rec>,
    ) -> R<Value> {
        let text = match rec.map(|r| &r.src) {
            Some(&RecSrc::Text(a, b)) => STR_BASE + text_bytes(&w.text[a..b]),
            _ => 0,
        };
        if text > SHORT as u64 {
            self.room_beside(val, MADE_BYTES + text);
        } else {
            self.last_room_beside(val, MADE_BYTES + text);
        }
        let context = self.heap.new_object(Some(self.realm.object_proto))?;
        self.temp_roots.push(Value::Object(context));
        if let Some(&Rec {
            src: RecSrc::Text(a, b),
            ..
        }) = rec
        {
            self.heap.budget.charge(Budget::copy_fuel((b - a) as u64))?;
            let source = self.json_slice(&w.text[a..b])?;
            let source = self.heap.new_str(source)?;
            let k = self.heap.intern_permanent("source")?;
            self.heap
                .define(context, k, Value::String(source), PropFlags::DEFAULT)?;
        }
        let name_v = self.with_root(val, |vm| vm.key_value_beside(name, Value::Object(context)))?;
        self.call_value(w.reviver, Value::Object(holder), &[name_v, val, Value::Object(context)])
    }
}

// ---- stringify -------------------------------------------------------------------------------

/// What a property turned into once `toJSON`, the replacer and the wrapper objects had their say.
pub(super) enum Prep {
    Skip,
    Null,
    Bool(bool),
    Num(f64),
    Str(Handle<Str>),
    /// The text of a `JSON.rawJSON` object.
    Raw(Handle<Str>),
    Object(Handle<Obj>),
}

///
/// The completion value of a program is written with one too (`Vm::render`).
pub(super) struct Ser {
    pub(super) out: Text,
    gap: Vec<u16>,
    indent: Vec<u16>,
    pub(super) stack: Vec<Handle<Obj>>,
    /// The replacer array's names, when there is one. Every level of nesting reads this list.
    names: Option<Vec<Key>>,
    replacer: Option<Value>,
    to_json: crate::atom::Atom,
    /// Bytes counted for the replacer's names. Whoever made this gives them back, and `out`.
    held: u64,
}

impl Ser {
    pub(super) fn new(to_json: crate::atom::Atom) -> Ser {
        Ser {
            out: Text::default(),
            gap: Vec::new(),
            indent: Vec::new(),
            stack: Vec::new(),
            names: None,
            replacer: None,
            to_json,
            held: 0,
        }
    }
}

fn json_stringify(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    scope(vm, |vm| {
        let to_json = vm.heap.intern("toJSON")?;
        vm.keep_atom(to_json)?;
        let mut st = Ser::new(to_json);
        let r = json_serialize(vm, &mut st, args);
        st.out.release(&mut vm.heap);
        vm.heap.budget.release_external(st.held);
        r
    })
}

fn json_serialize(vm: &mut Vm, st: &mut Ser, args: Argv) -> R<Value> {
    if !json_write(vm, st, args)? {
        return Ok(Value::Undefined);
    }
    vm.make_room((st.out.len as u64) << st.out.wide as u32);
    let text = st.out.finish(&mut vm.heap)?;
    Ok(Value::String(vm.heap.new_str(text)?))
}

/// Write the value into `st.out`. False if it has no JSON text.
fn json_write(vm: &mut Vm, st: &mut Ser, args: Argv) -> R<bool> {
    let (value, replacer, space) = (vm.arg(args, 0), vm.arg(args, 1), vm.arg(args, 2));
    if let Value::Object(r) = replacer {
        if vm.is_callable(replacer) {
            st.replacer = Some(replacer);
        } else if vm.is_array(replacer)? {
            json_names(vm, st, r)?;
        }
    }
    st.gap = json_gap(vm, space)?;
    let wrapper = vm.heap.new_object(Some(vm.realm.object_proto))?;
    vm.temp_roots.push(Value::Object(wrapper));
    let empty = vm.json_empty_key()?;
    vm.define_data(wrapper, empty, value, PropFlags::DEFAULT)?;
    let prep = vm.json_prep(st, empty, wrapper)?;
    if matches!(prep, Prep::Skip) {
        return Ok(false);
    }
    vm.json_emit(st, prep, 0)?;
    Ok(true)
}

/// Bytes of a name in the set of the names seen, whose nodes can be half empty.
const SEEN_BYTES: u64 = 32;
/// What a name that is a number takes: a text, an atom, and its places in the sets.
const NAME_BYTES: u64 = STR_BASE + ATOM_BASE + PIN_BYTES + SEEN_BYTES + 64;

/// The names in the replacer array `list`, each once, in order. Their atoms are pinned.
#[inline(never)]
fn json_names(vm: &mut Vm, st: &mut Ser, list: Handle<Obj>) -> R<()> {
    let len = len_of(vm, list)?;
    let mut names: Vec<Key> = Vec::new();
    // A tree, so that no choice of names makes a search long.
    let mut seen: BTreeSet<u64> = BTreeSet::new();
    let mut i = 0u64;
    while (i as f64) < len {
        vm.room_each(i as usize, NAME_BYTES);
        let v = vm.get_value(Value::Object(list), Key::Index(i as u32))?;
        i += 1;
        let name = match v {
            Value::String(_) => v,
            Value::Number(_) => Value::String(vm.to_string(v)?),
            Value::Object(o)
                if matches!(
                    vm.heap.class(o),
                    Class::Primitive(Value::String(_)) | Class::Primitive(Value::Number(_))
                ) =>
            {
                Value::String(vm.with_root(v, |vm| vm.to_string(v))?)
            }
            _ => continue,
        };
        let k = vm.to_key_once(name)?;
        if seen.contains(&rec_key(k)) {
            continue;
        }
        vm.heap.reserve_external(PIN_BYTES + SEEN_BYTES)?;
        st.held += PIN_BYTES + SEEN_BYTES;
        seen.insert(rec_key(k));
        vm.keep_key(k)?;
        if names.len() == names.capacity() {
            // The list doubles, beside the old one.
            vm.make_room(2 * KEY_BYTES * names.len() as u64);
        }
        push_counted(&mut vm.heap, &mut st.held, &mut names, k, KEY_BYTES)?;
    }
    let set = SEEN_BYTES * seen.len() as u64;
    drop(seen);
    vm.heap.budget.release_external(set);
    st.held -= set;
    st.names = Some(names);
    Ok(())
}

/// What one level of indentation is: at most ten units.
#[inline(never)]
fn json_gap(vm: &mut Vm, mut space: Value) -> R<Vec<u16>> {
    if let Value::Object(o) = space {
        match vm.heap.class(o) {
            Class::Primitive(Value::Number(_)) => space = Value::Number(vm.to_number(space)?),
            Class::Primitive(Value::String(_)) => space = Value::String(vm.to_string(space)?),
            _ => {}
        }
    }
    Ok(match space {
        Value::Number(n) => {
            let n = if n.is_nan() { 0.0 } else { n.trunc().clamp(0.0, 10.0) };
            vec![0x20; n as usize]
        }
        Value::String(s) => {
            let c = vm.flat_in_room(s)?;
            c.units_in(0, c.len().min(10)).collect()
        }
        _ => Vec::new(),
    })
}

/// How many units at the start of `s` stand for themselves in quotes. A surrogate does only in a pair.
fn plain_run<T: Copy + Into<u16>>(s: &[T]) -> usize {
    let mut i = 0;
    while let Some(&c) = s.get(i) {
        let c: u16 = c.into();
        if c < 0x20 || c == 0x22 || c == 0x5c {
            break;
        }
        if c & 0xf800 == 0xd800 {
            let next = s.get(i + 1).map_or(0, |&c| c.into());
            if c >= 0xdc00 || next & 0xfc00 != 0xdc00 {
                break;
            }
            i += 1;
        }
        i += 1;
    }
    i
}

/// How many units `s` has in quotes.
fn quoted_len<T: Copy + Into<u16>>(mut s: &[T]) -> usize {
    let mut n = s.len() + 2;
    loop {
        s = &s[plain_run(s)..];
        let Some((&c, rest)) = s.split_first() else { return n };
        s = rest;
        n = n.saturating_add(match c.into() {
            0x22 | 0x5c | 0x08 | 0x09 | 0x0a | 0x0c | 0x0d => 1,
            _ => 5,
        });
    }
}

/// Append `s` to `out` in quotes. `put` appends a part of `s` as it is. Escapes and the short parts between
/// them are gathered first, because each time that something is appended has a cost of its own.
fn quote<T: Copy + Into<u16>>(
    out: &mut Text,
    heap: &mut Heap,
    mut s: &[T],
    put: impl Fn(&mut Text, &mut Heap, &[T]) -> Result<(), Trap>,
) -> Result<(), Trap> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    const ESCAPE: usize = 6;
    let mut near = [0u8; GATHER + ESCAPE];
    near[0] = 0x22;
    let mut n = 1;
    loop {
        let plain;
        (plain, s) = s.split_at(plain_run(s));
        if plain.len() <= SHORT_RUN && plain.iter().all(|&c| c.into() <= 0xff) {
            for &c in plain {
                near[n] = c.into() as u8;
                n += 1;
            }
        } else {
            out.push_latin1(heap, &near[..n])?;
            n = 0;
            put(out, heap, plain)?;
        }
        let Some((&c, rest)) = s.split_first() else { break };
        s = rest;
        let c: u16 = c.into();
        let letter = match c {
            0x22 | 0x5c => c as u8,
            0x08 => 0x62,
            0x0c => 0x66,
            0x0a => 0x6e,
            0x0d => 0x72,
            0x09 => 0x74,
            _ => 0x75,
        };
        near[n] = 0x5c;
        near[n + 1] = letter;
        n += 2;
        if letter == 0x75 {
            for shift in [12, 8, 4, 0] {
                near[n] = HEX[((c >> shift) & 0xf) as usize];
                n += 1;
            }
        }
        if n > GATHER - SHORT_RUN {
            out.push_latin1(heap, &near[..n])?;
            n = 0;
        }
    }
    near[n] = 0x22;
    out.push_latin1(heap, &near[..n + 1])
}

impl Vm {
    /// The first half of `SerializeJSONProperty`: fetch the value, apply `toJSON` and the replacer,
    /// unwrap the primitive wrapper objects, and decide what is to be written.
    #[inline(never)]
    fn json_prep(&mut self, st: &mut Ser, key: Key, holder: Handle<Obj>) -> R<Prep> {
        self.heap.budget.charge(1)?;
        let value = self.get_value(Value::Object(holder), key)?;
        scope(self, |vm| vm.json_prep_value(st, key, holder, value))
    }

    /// `json_prep` for the `value` it read, which may be fresh, as may what `toJSON` and the replacer
    /// return: each is a root as long as script can run. The caller drops the roots.
    fn json_prep_value(&mut self, st: &mut Ser, key: Key, holder: Handle<Obj>, mut value: Value) -> R<Prep> {
        self.temp_roots.push(value);
        if matches!(value, Value::Object(_) | Value::BigInt(_)) {
            let f = self.get_value(value, Key::Atom(st.to_json))?;
            if self.is_callable(f) {
                let k = self.key_value_beside(key, f)?;
                value = self.call_value(f, value, &[k])?;
                self.temp_roots.push(value);
            }
        }
        if let Some(r) = st.replacer {
            let k = self.key_value_beside(key, r)?;
            value = self.call_value(r, Value::Object(holder), &[k, value])?;
            self.temp_roots.push(value);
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

    pub(super) fn json_push(&mut self, st: &mut Ser, unit: u16) -> R<()> {
        self.json_room(st, 1, false);
        Ok(st.out.push(&mut self.heap, unit)?)
    }

    fn json_push_ascii(&mut self, st: &mut Ser, s: &str) -> R<()> {
        self.heap.budget.charge(Budget::copy_fuel(s.len() as u64))?;
        self.json_room(st, s.len(), false);
        Ok(st.out.push_latin1(&mut self.heap, s.as_bytes())?)
    }

    /// Make room for `more` units if they begin a chunk (see `Vm::make_room`).
    #[inline]
    fn json_room(&mut self, st: &Ser, more: usize, wide: bool) {
        let bytes = st.out.bytes_for(more, wide);
        if bytes > 0 {
            self.make_room(bytes);
        }
    }

    /// A line break and the indentation of this level.
    fn json_push_line(&mut self, st: &mut Ser) -> R<()> {
        let n = 1 + st.indent.len();
        self.heap.budget.charge(Budget::copy_fuel(n as u64))?;
        self.json_room(st, n, false);
        st.out.push(&mut self.heap, 0x0a)?;
        Ok(st.out.push_units(&mut self.heap, &st.indent)?)
    }

    fn json_quote(&mut self, st: &mut Ser, s: &Chars) -> R<()> {
        // Reading the text is paid for first, and what the escapes add when their number is known.
        let n = s.len() + 2;
        let read = Budget::copy_fuel(n as u64);
        self.heap.budget.charge(read)?;
        let from = st.out.len;
        match s.view() {
            Units::Latin1(b) => quote(&mut st.out, &mut self.heap, b, Text::push_latin1)?,
            Units::Utf16(u) => quote(&mut st.out, &mut self.heap, u, Text::push_units)?,
        }
        let written = Budget::copy_fuel((st.out.len - from) as u64);
        self.heap.budget.charge(written - read)?;
        Ok(())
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

    /// What the chunks for `s` in quotes take, or 0 if there is room for them whatever its escapes are.
    fn json_quoted_bytes(&self, st: &Ser, s: &Chars) -> u64 {
        let most = st
            .out
            .bytes_for(s.len().saturating_mul(6).saturating_add(2), s.is_wide());
        if most == 0 || !self.lacks_room(most, true) {
            return 0;
        }
        let n = match s.view() {
            Units::Latin1(b) => quoted_len(b),
            Units::Utf16(u) => quoted_len(u),
        };
        st.out.bytes_for(n, s.is_wide())
    }

    /// The contents of `s`, which is about to be written, with room for what that takes.
    fn json_piece(&mut self, st: &Ser, s: Handle<Str>, quoted: bool) -> R<Chars> {
        let c = self.flat_in_room(s)?;
        let bytes = if quoted {
            self.json_quoted_bytes(st, &c)
        } else {
            st.out.bytes_for(c.len(), c.is_wide())
        };
        if bytes > 0 {
            self.room_beside(Value::String(s), bytes);
        }
        Ok(c)
    }

    #[inline(never)]
    pub(super) fn json_emit_primitive(&mut self, st: &mut Ser, prep: Prep) -> R<()> {
        match prep {
            Prep::Skip | Prep::Object(_) => Ok(()),
            Prep::Null => self.json_push_ascii(st, "null"),
            Prep::Bool(b) => self.json_push_ascii(st, if b { "true" } else { "false" }),
            Prep::Num(n) => {
                if n.is_finite() {
                    self.heap.budget.charge(crate::num::text_fuel(n))?;
                    self.json_push_ascii(st, &number_to_string(n))
                } else {
                    self.json_push_ascii(st, "null")
                }
            }
            Prep::Str(s) => {
                let c = self.json_piece(st, s, true)?;
                self.json_quote(st, &c)
            }
            Prep::Raw(s) => {
                let c = self.json_piece(st, s, false)?;
                self.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
                match c.view() {
                    Units::Latin1(b) => st.out.push_latin1(&mut self.heap, b)?,
                    Units::Utf16(u) => st.out.push_units(&mut self.heap, u)?,
                }
                Ok(())
            }
        }
    }

    /// What comes before a member: the comma, the line break, and the name `k` if there is one.
    #[inline(never)]
    pub(super) fn json_member_head(&mut self, st: &mut Ser, first: bool, k: Option<Key>) -> R<()> {
        if !first {
            self.json_push(st, 0x2c)?;
        }
        if !st.gap.is_empty() {
            self.json_push_line(st)?;
        }
        if let Some(k) = k {
            let name = match k {
                Key::Index(i) => Chars::from_text(&i.to_string()),
                Key::Atom(a) => self.heap.atom_chars(a).clone(),
            };
            let bytes = self.json_quoted_bytes(st, &name);
            if bytes > 0 {
                self.make_room(bytes);
            }
            self.json_quote(st, &name)?;
            self.json_push(st, 0x3a)?;
            if !st.gap.is_empty() {
                self.json_push(st, 0x20)?;
            }
        }
        Ok(())
    }

    fn json_emit_object(&mut self, st: &mut Ser, o: Handle<Obj>, depth: usize) -> R<()> {
        if depth > MAX_DEPTH {
            return Err(self.stack_overflow());
        }
        // The search for `o` among the objects it is in.
        self.heap.budget.charge(Budget::copy_fuel(depth as u64))?;
        if st.stack.contains(&o) {
            return Err(self.type_error("Converting circular structure to JSON"));
        }
        st.stack.push(o);
        st.indent.extend_from_slice(&st.gap);
        let is_array = self.is_array(Value::Object(o))?;
        // The object's own names, unless the replacer has a list of them.
        let mut keys: Vec<Key> = Vec::new();
        let len = if is_array {
            len_of(self, o)? as u64
        } else if let Some(names) = &st.names {
            names.len() as u64
        } else {
            keys = self.json_keys(o)?;
            keys.len() as u64
        };
        self.json_push(st, if is_array { 0x5b } else { 0x7b })?;
        let mut any = false;
        for i in 0..len {
            let k = if is_array {
                self.pay_index_text(o, i as u32)?;
                Key::Index(i as u32)
            } else {
                let k = st.names.as_ref().unwrap_or(&keys)[i as usize];
                // `json_prep` pays for one lookup, but the text of an index is made and hashed too.
                self.heap.budget.charge(look_fuel(k) - 1)?;
                k
            };
            let prep = self.json_prep(st, k, o)?;
            if matches!(prep, Prep::Skip) && !is_array {
                continue;
            }
            // Nothing else may keep it while room is made. On an error the caller drops the root.
            self.temp_roots.push(match prep {
                Prep::Str(s) | Prep::Raw(s) => Value::String(s),
                Prep::Object(o) => Value::Object(o),
                _ => Value::Undefined,
            });
            self.json_member_head(st, !any, (!is_array).then_some(k))?;
            any = true;
            if matches!(prep, Prep::Skip) {
                self.json_push_ascii(st, "null")?;
            } else {
                self.json_emit(st, prep, depth + 1)?;
            }
            self.temp_roots.pop();
        }
        st.indent.truncate(st.indent.len() - st.gap.len());
        if any && !st.gap.is_empty() {
            self.json_push_line(st)?;
        }
        self.json_push(st, if is_array { 0x5d } else { 0x7d })?;
        st.stack.pop();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::Budget;

    #[test]
    fn is_json_says_what_the_reader_does() {
        let mut vm = Vm::new(Budget::unlimited()).unwrap();
        let mut check = |text: &str| {
            let units: Vec<u16> = text.encode_utf16().collect();
            let read = vm.json_of_units(&units).is_ok();
            assert_eq!(is_json(units.iter().copied()), read, "{text}");
            read
        };
        let parts = [
            "{",
            "}",
            "[",
            "]",
            ",",
            ":",
            "\"a\"",
            "\"\\u00e9\\n\"",
            "\"\\x\"",
            "\"\\u12g4\"",
            "\"a\nb\"",
            "\"",
            "1",
            "0",
            "01",
            "-0.5e+7",
            "-",
            "1.",
            ".5",
            "2E",
            "true",
            "tru",
            "false",
            "null",
            "nul",
            " ",
            "\t\r\n",
            "\u{b}",
            "\u{a0}",
            "\u{e9}",
            "[1,",
            "{\"k\":",
            "{\"k\" :[",
            "]}",
            "1}",
            "[[",
            "]]",
        ];
        // The same texts every time.
        let mut seed = 1u32;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as usize % n
        };
        let mut good = 0;
        for _ in 0..200_000 {
            let text: String = (0..1 + next(7)).map(|_| parts[next(parts.len())]).collect();
            good += usize::from(check(&text));
        }
        assert!(good > 2_000, "{good} are JSON");
        for depth in [MAX_DEPTH - 1, MAX_DEPTH, MAX_DEPTH + 1, MAX_DEPTH + 2] {
            for (open, value, close) in [
                ("[", "1", "]"),
                ("[", "[]", "]"),
                ("{\"a\":", "{}", "}"),
                ("[", "", "]"),
            ] {
                check(&(open.repeat(depth) + value + &close.repeat(depth)));
            }
        }
    }
}
