//! `String`: the constructor, its statics and `String.prototype`.
//!
//! Every method is generic over `this` (it converts with `ToString`), as the specification
//! requires. The methods that take a pattern look up `@@match`, `@@replace`, `@@search`,
//! `@@split` and `@@matchAll` on it first (only when it is an object, as the current
//! specification says), so anything that implements the protocol works;
//! without a regular-expression engine the string-pattern fallbacks of `match`, `matchAll`
//! and `search` (which build a `RegExp`) are `Unsupported`, never guessed.

use super::array::{to_integer, to_length};
use super::{Argv, Ex, Key, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::budget::{Budget, Trap};
use crate::chars::Chars;
use crate::num::is_js_space;
use crate::value::{Class, Str, Value, MAX_STRING_LEN};

/// The contents of a string: cheap to copy, and safe to hold while the heap changes.
type Cs = Chars;

impl Vm {
    pub(super) fn install_string(&mut self) -> R<()> {
        let sp = self.realm.string_proto;
        // `String.prototype` is itself a String object whose value is "".
        let empty = self.heap.new_str_from("")?;
        self.heap.set_class(sp, Class::Primitive(Value::String(empty)));
        let string = self.constructor("String", 1, string_ctor, sp)?;
        self.mark_lazy(string);
        for (name, len, f) in [
            ("fromCharCode", 1, from_char_code as NativeFn),
            ("fromCodePoint", 1, from_code_point),
            ("raw", 1, raw),
        ] {
            self.method(string, name, len, f)?;
        }
        for (name, len, f) in [
            ("at", 1, at as NativeFn),
            ("charAt", 1, char_at),
            ("charCodeAt", 1, char_code_at),
            ("codePointAt", 1, code_point_at),
            ("concat", 1, concat),
            ("endsWith", 1, ends_with),
            ("includes", 1, includes),
            ("indexOf", 1, index_of),
            ("isWellFormed", 0, is_well_formed),
            ("lastIndexOf", 1, last_index_of),
            ("localeCompare", 1, locale_compare),
            ("match", 1, match_),
            ("matchAll", 1, match_all),
            ("normalize", 0, normalize),
            ("padEnd", 1, pad_end),
            ("padStart", 1, pad_start),
            ("repeat", 1, repeat),
            ("replace", 2, replace),
            ("replaceAll", 2, replace_all),
            ("search", 1, search),
            ("slice", 2, slice),
            ("split", 2, split),
            ("startsWith", 1, starts_with),
            ("substr", 2, substr),
            ("substring", 2, substring),
            ("toLocaleLowerCase", 0, to_lower),
            ("toLocaleUpperCase", 0, to_upper),
            ("toLowerCase", 0, to_lower),
            ("toString", 0, this_string_value),
            ("toUpperCase", 0, to_upper),
            ("toWellFormed", 0, to_well_formed),
            ("trim", 0, trim),
            ("valueOf", 0, this_string_value),
            // Annex B HTML methods.
            ("anchor", 1, html_anchor),
            ("big", 0, html_big),
            ("blink", 0, html_blink),
            ("bold", 0, html_bold),
            ("fixed", 0, html_fixed),
            ("fontcolor", 1, html_fontcolor),
            ("fontsize", 1, html_fontsize),
            ("italics", 0, html_italics),
            ("link", 1, html_link),
            ("small", 0, html_small),
            ("strike", 0, html_strike),
            ("sub", 0, html_sub),
            ("sup", 0, html_sup),
        ] {
            self.method(sp, name, len, f)?;
        }
        // trimStart/trimEnd, and trimLeft/trimRight as the very same function objects.
        let start = self.method(sp, "trimStart", 0, trim_start)?;
        let end = self.method(sp, "trimEnd", 0, trim_end)?;
        for (alias, f) in [("trimLeft", start), ("trimRight", end)] {
            let a = self.heap.intern_permanent(alias)?;
            self.heap.define(sp, a, Value::Object(f), super::realm::HIDDEN)?;
        }
        Ok(())
    }

    /// Fail before building a result of `units` units in Rust memory when it cannot fit.
    fn guard_units(&self, units: usize) -> R<()> {
        if units > MAX_STRING_LEN {
            return Err(Ex::Trap(Trap::StringTooLong));
        }
        self.heap.budget.check_fits(2 * units as u64)?;
        Ok(())
    }

    /// A new string value from `c`, charging for the copy.
    fn chars_value(&mut self, c: Chars) -> R<Value> {
        self.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
        Ok(Value::String(self.heap.new_str(c)?))
    }

    fn units_value(&mut self, units: Vec<u16>) -> R<Value> {
        self.chars_value(Chars::from_vec(units))
    }

    fn empty_value(&mut self) -> R<Value> {
        Ok(Value::String(self.heap.new_str(Chars::empty())?))
    }
}

// ---- abstract operations -----------------------------------------------------------------

/// `RequireObjectCoercible(this)` then `ToString`, with the handle and its contents.
fn this_str(vm: &mut Vm, this: Value) -> R<(Handle<Str>, Cs)> {
    if matches!(this, Value::Undefined | Value::Null | Value::Empty) {
        return Err(vm.type_error("String.prototype method called on null or undefined"));
    }
    let h = vm.to_string(this)?;
    let c = vm.heap.flat(h)?;
    Ok((h, c))
}

fn this_chars(vm: &mut Vm, this: Value) -> R<Cs> {
    Ok(this_str(vm, this)?.1)
}

/// `ToString(argument i)`, flattened.
fn arg_chars(vm: &mut Vm, args: Argv, i: usize) -> R<Cs> {
    let v = vm.arg(args, i);
    let h = vm.to_string(v)?;
    Ok(vm.heap.flat(h)?)
}

/// `ToIntegerOrInfinity(argument i)`.
fn arg_int(vm: &mut Vm, args: Argv, i: usize) -> R<f64> {
    let v = vm.arg(args, i);
    to_integer(vm, v)
}

/// A relative position clamped into `0..=len`: negative counts back from the end.
fn clamp_rel(r: f64, len: usize) -> usize {
    let len = len as f64;
    (if r < 0.0 { (len + r).max(0.0) } else { r.min(len) }) as usize
}

fn clamp_abs(r: f64, len: usize) -> usize {
    r.clamp(0.0, len as f64) as usize
}

fn is_surrogate_hi(u: u16) -> bool {
    (0xD800..0xDC00).contains(&u)
}

fn is_surrogate_lo(u: u16) -> bool {
    (0xDC00..0xE000).contains(&u)
}

/// The code point starting at `i` and how many units it spans.
fn code_point_at_index(c: &Chars, i: usize) -> (u32, usize) {
    let u = c.unit(i);
    if is_surrogate_hi(u) && i + 1 < c.len() {
        let v = c.unit(i + 1);
        if is_surrogate_lo(v) {
            return (0x10000 + (((u as u32) - 0xD800) << 10) + ((v as u32) - 0xDC00), 2);
        }
    }
    (u as u32, 1)
}

fn push_code_point(out: &mut Vec<u16>, cp: u32) {
    if cp >= 0x10000 {
        let c = cp - 0x10000;
        out.push(0xD800 + (c >> 10) as u16);
        out.push(0xDC00 + (c & 0x3FF) as u16);
    } else {
        out.push(cp as u16);
    }
}

/// `GetMethod(v, atom)`: `None` for undefined or null, a `TypeError` for a non-callable.
fn get_method(vm: &mut Vm, v: Value, atom: crate::atom::Atom) -> R<Option<Value>> {
    let m = vm.get_value(v, Key::Atom(atom))?;
    if matches!(m, Value::Undefined | Value::Null | Value::Empty) {
        return Ok(None);
    }
    if !vm.is_callable(m) {
        return Err(vm.type_error("Symbol method is not a function"));
    }
    Ok(Some(m))
}

/// `IsRegExp(v)`.
fn is_regexp(vm: &mut Vm, v: Value) -> R<bool> {
    vm.is_regexp(v)
}

/// The `flags` of a regexp-like value must contain `g` (for `replaceAll`/`matchAll`).
fn require_global_flag(vm: &mut Vm, v: Value) -> R<()> {
    let key = Key::Atom(vm.heap.intern_permanent("flags")?);
    let flags = vm.get_value(v, key)?;
    if matches!(flags, Value::Undefined | Value::Null | Value::Empty) {
        return Err(vm.type_error("flags is null or undefined"));
    }
    let h = vm.to_string(flags)?;
    let c = vm.heap.flat(h)?;
    if !c.units().any(|u| u == b'g' as u16) {
        return Err(vm.type_error("String.prototype method called with a non-global RegExp argument"));
    }
    Ok(())
}

fn substring_value(vm: &mut Vm, c: &Chars, from: usize, to: usize) -> R<Value> {
    vm.chars_value(c.slice(from, to))
}

// ---- the constructor and statics ---------------------------------------------------------

fn string_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    let nt = vm.take_new_target();
    let s = if args.len == 0 {
        vm.heap.new_str(Chars::empty())?
    } else {
        let v = vm.arg(args, 0);
        if !construct {
            if let Value::Symbol(a) = v {
                return vm.symbol_descriptive_string(a);
            }
        }
        vm.to_string(v)?
    };
    if construct {
        if let Value::Object(o) = this {
            vm.with_root(Value::String(s), |vm| {
                vm.proto_from_nt_for(o, nt, vm.realm.string_proto)
            })?;
            vm.heap.set_class(o, Class::Primitive(Value::String(s)));
            return Ok(this);
        }
    }
    Ok(Value::String(s))
}

fn from_char_code(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    vm.guard_units(args.len)?;
    let mut out = Vec::with_capacity(args.len);
    for i in 0..args.len {
        let n = vm.to_number(vm.arg(args, i))?;
        out.push(super::ops::to_uint32(n) as u16);
    }
    vm.units_value(out)
}

fn from_code_point(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    vm.guard_units(2 * args.len)?;
    let mut out = Vec::with_capacity(args.len);
    for i in 0..args.len {
        let n = vm.to_number(vm.arg(args, i))?;
        if n.fract() != 0.0 || !(0.0..=1114111.0).contains(&n) {
            return Err(vm.range_error("Invalid code point"));
        }
        push_code_point(&mut out, n as u32);
    }
    vm.units_value(out)
}

fn raw(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let cooked = vm.to_object(vm.arg(args, 0))?;
    let key = Key::Atom(vm.heap.intern_permanent("raw")?);
    let raw_v = vm.get_obj(cooked, key, Value::Object(cooked))?;
    let raw_o = vm.to_object(raw_v)?;
    vm.temp_roots.push(Value::Object(raw_o));
    let keep = vm.temp_roots.len() - 1;
    let r = (|| {
        let len_v = vm.get_obj(raw_o, Key::Atom(vm.atoms.length), Value::Object(raw_o))?;
        let len = to_length(vm, len_v)?;
        let mut out: Vec<u16> = Vec::new();
        let mut i = 0.0;
        while i < len {
            let seg = vm.get_obj(raw_o, Key::Index(i as u32), Value::Object(raw_o))?;
            let h = vm.to_string(seg)?;
            let c = vm.heap.flat(h)?;
            vm.guard_units(out.len() + c.len())?;
            c.append_to(&mut out, 0, c.len());
            if i + 1.0 < len && (i as usize) + 1 < args.len {
                let h = vm.to_string(vm.arg(args, i as usize + 1))?;
                let c = vm.heap.flat(h)?;
                vm.guard_units(out.len() + c.len())?;
                c.append_to(&mut out, 0, c.len());
            }
            i += 1.0;
        }
        vm.units_value(out)
    })();
    vm.temp_roots.truncate(keep);
    r
}

// ---- characters and positions ------------------------------------------------------------

fn this_string_value(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    match this {
        Value::String(_) => Ok(this),
        Value::Object(h) => match vm.heap.class(h) {
            Class::Primitive(v @ Value::String(_)) => Ok(*v),
            _ => Err(vm.type_error("not a string")),
        },
        _ => Err(vm.type_error("not a string")),
    }
}

fn at(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let c = this_chars(vm, this)?;
    let rel = arg_int(vm, args, 0)?;
    let len = c.len() as f64;
    let k = if rel >= 0.0 { rel } else { len + rel };
    if k < 0.0 || k >= len {
        return Ok(Value::Undefined);
    }
    let k = k as usize;
    substring_value(vm, &c, k, k + 1)
}

fn char_at(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let c = this_chars(vm, this)?;
    let pos = arg_int(vm, args, 0)?;
    if pos < 0.0 || pos >= c.len() as f64 {
        return vm.empty_value();
    }
    let k = pos as usize;
    substring_value(vm, &c, k, k + 1)
}

fn char_code_at(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    // A string and a number: nothing to convert, so nothing can run while the text is borrowed.
    if let (Value::String(h), Value::Number(n)) = (this, vm.arg(args, 0)) {
        let c = vm.heap.flat_ref(h)?;
        let i = n as u32;
        if i as f64 == n && (i as usize) < c.len() {
            return Ok(Value::Number(c.unit(i as usize) as f64));
        }
    }
    let c = this_chars(vm, this)?;
    let pos = arg_int(vm, args, 0)?;
    if pos < 0.0 || pos >= c.len() as f64 {
        return Ok(Value::Number(f64::NAN));
    }
    Ok(Value::Number(c.unit(pos as usize) as f64))
}

fn code_point_at(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let c = this_chars(vm, this)?;
    let pos = arg_int(vm, args, 0)?;
    if pos < 0.0 || pos >= c.len() as f64 {
        return Ok(Value::Undefined);
    }
    Ok(Value::Number(code_point_at_index(&c, pos as usize).0 as f64))
}

fn concat(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    if matches!(this, Value::Undefined | Value::Null | Value::Empty) {
        return Err(vm.type_error("String.prototype method called on null or undefined"));
    }
    // Through the rope-aware concatenation, so a long chain stays cheap.
    let mut acc = vm.to_string(this)?;
    for i in 0..args.len {
        let next = vm.with_root(Value::String(acc), |vm| vm.to_string(vm.arg(args, i)))?;
        acc = vm.heap.concat(acc, next)?;
    }
    Ok(Value::String(acc))
}

// ---- searching ---------------------------------------------------------------------------

fn search_arg(vm: &mut Vm, args: Argv) -> R<Cs> {
    let v = vm.arg(args, 0);
    if is_regexp(vm, v)? {
        return Err(vm.type_error("First argument must not be a regular expression"));
    }
    arg_chars(vm, args, 0)
}

fn includes(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let c = this_chars(vm, this)?;
    let pat = search_arg(vm, args)?;
    let pos = clamp_abs(arg_int(vm, args, 1)?, c.len());
    vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
    Ok(Value::Bool(c.find(&pat, pos).is_some()))
}

fn starts_with(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let c = this_chars(vm, this)?;
    let pat = search_arg(vm, args)?;
    let start = clamp_abs(arg_int(vm, args, 1)?, c.len());
    if pat.len() > c.len() - start {
        return Ok(Value::Bool(false));
    }
    vm.heap.budget.charge(Budget::copy_fuel(pat.len() as u64))?;
    Ok(Value::Bool((0..pat.len()).all(|j| c.unit(start + j) == pat.unit(j))))
}

fn ends_with(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let c = this_chars(vm, this)?;
    let pat = search_arg(vm, args)?;
    let end = if vm.arg(args, 1).is_undefined() {
        c.len()
    } else {
        clamp_abs(arg_int(vm, args, 1)?, c.len())
    };
    if pat.len() > end {
        return Ok(Value::Bool(false));
    }
    let start = end - pat.len();
    vm.heap.budget.charge(Budget::copy_fuel(pat.len() as u64))?;
    Ok(Value::Bool((0..pat.len()).all(|j| c.unit(start + j) == pat.unit(j))))
}

fn index_of(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let c = this_chars(vm, this)?;
    let pat = arg_chars(vm, args, 0)?;
    let pos = clamp_abs(arg_int(vm, args, 1)?, c.len());
    vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
    Ok(Value::Number(c.find(&pat, pos).map_or(-1.0, |i| i as f64)))
}

fn last_index_of(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let c = this_chars(vm, this)?;
    let pat = arg_chars(vm, args, 0)?;
    let n = vm.to_number(vm.arg(args, 1))?;
    let pos = if n.is_nan() { f64::INFINITY } else { n.trunc() };
    let start = clamp_abs(pos, c.len());
    vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
    Ok(Value::Number(c.rfind(&pat, start).map_or(-1.0, |i| i as f64)))
}

fn locale_compare(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let a = this_chars(vm, this)?;
    let b = arg_chars(vm, args, 0)?;
    // Only ASCII is compared here: anything else needs normalisation, which is not built.
    if a.units().any(|u| u >= 128) || b.units().any(|u| u >= 128) {
        return Err(Ex::Unsupported("String.prototype.localeCompare on non-ASCII text"));
    }
    vm.heap.budget.charge(Budget::copy_fuel(a.len().min(b.len()) as u64))?;
    Ok(Value::Number(match a.cmp_units(&b) {
        std::cmp::Ordering::Less => -1.0,
        std::cmp::Ordering::Equal => 0.0,
        std::cmp::Ordering::Greater => 1.0,
    }))
}

fn normalize(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let (h, c) = this_str(vm, this)?;
    let form = if vm.arg(args, 0).is_undefined() {
        "NFC".to_string()
    } else {
        vm.with_root(Value::String(h), |vm| arg_chars(vm, args, 0))?
            .to_rust_string()
    };
    if !matches!(form.as_str(), "NFC" | "NFD" | "NFKC" | "NFKD") {
        return Err(vm.range_error("The normalization form should be one of NFC, NFD, NFKC, NFKD."));
    }
    if c.units().any(|u| u >= 128) {
        return Err(Ex::Unsupported("String.prototype.normalize on non-ASCII text"));
    }
    Ok(Value::String(h))
}

// ---- slicing -----------------------------------------------------------------------------

fn slice(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let c = this_chars(vm, this)?;
    let from = clamp_rel(arg_int(vm, args, 0)?, c.len());
    let to = if vm.arg(args, 1).is_undefined() {
        c.len()
    } else {
        clamp_rel(arg_int(vm, args, 1)?, c.len())
    };
    if from >= to {
        return vm.empty_value();
    }
    substring_value(vm, &c, from, to)
}

fn substring(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let c = this_chars(vm, this)?;
    let start = clamp_abs(arg_int(vm, args, 0)?, c.len());
    let end = if vm.arg(args, 1).is_undefined() {
        c.len()
    } else {
        clamp_abs(arg_int(vm, args, 1)?, c.len())
    };
    substring_value(vm, &c, start.min(end), start.max(end))
}

fn substr(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let c = this_chars(vm, this)?;
    let size = c.len();
    let mut start = arg_int(vm, args, 0)?;
    if start == f64::NEG_INFINITY {
        start = 0.0;
    } else if start < 0.0 {
        start = (size as f64 + start).max(0.0);
    } else {
        start = start.min(size as f64);
    }
    let length = if vm.arg(args, 1).is_undefined() {
        size as f64
    } else {
        arg_int(vm, args, 1)?
    };
    let length = length.clamp(0.0, size as f64);
    let end = (start + length).min(size as f64);
    if start >= end {
        return vm.empty_value();
    }
    substring_value(vm, &c, start as usize, end as usize)
}

// ---- padding and repetition --------------------------------------------------------------

fn pad(vm: &mut Vm, this: Value, args: Argv, at_start: bool) -> R<Value> {
    let (h, c) = this_str(vm, this)?;
    vm.with_root(Value::String(h), |vm| pad_text(vm, h, c, args, at_start))
}

fn pad_text(vm: &mut Vm, h: Handle<Str>, c: Cs, args: Argv, at_start: bool) -> R<Value> {
    let max_v = vm.arg(args, 0);
    let max = to_length(vm, max_v)?;
    if max <= c.len() as f64 {
        return Ok(Value::String(h));
    }
    let filler: Cs = if vm.arg(args, 1).is_undefined() {
        Chars::from_text(" ")
    } else {
        arg_chars(vm, args, 1)?
    };
    if filler.is_empty() {
        return Ok(Value::String(h));
    }
    if max > MAX_STRING_LEN as f64 {
        return Err(Ex::Trap(Trap::StringTooLong));
    }
    let max = max as usize;
    vm.guard_units(max)?;
    let fill_len = max - c.len();
    let mut fill: Vec<u16> = Vec::with_capacity(fill_len);
    let mut i = 0;
    while fill.len() < fill_len {
        fill.push(filler.unit(i % filler.len()));
        i += 1;
    }
    let mut out: Vec<u16> = Vec::with_capacity(max);
    if at_start {
        out.extend(fill);
        c.append_to(&mut out, 0, c.len());
    } else {
        c.append_to(&mut out, 0, c.len());
        out.extend(fill);
    }
    vm.units_value(out)
}

fn pad_start(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    pad(vm, this, args, true)
}

fn pad_end(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    pad(vm, this, args, false)
}

fn repeat(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let (h, c) = this_str(vm, this)?;
    let n = vm.with_root(Value::String(h), |vm| arg_int(vm, args, 0))?;
    if n < 0.0 || n == f64::INFINITY {
        return Err(vm.range_error("Invalid count value"));
    }
    if n == 0.0 || c.is_empty() {
        return vm.empty_value();
    }
    if n == 1.0 {
        return Ok(Value::String(h));
    }
    let total = n * c.len() as f64;
    if total > MAX_STRING_LEN as f64 {
        return Err(Ex::Trap(Trap::StringTooLong));
    }
    let total = total as usize;
    vm.guard_units(total)?;
    let mut out: Vec<u16> = Vec::with_capacity(total);
    for _ in 0..n as usize {
        c.append_to(&mut out, 0, c.len());
    }
    vm.units_value(out)
}

// ---- case and whitespace -----------------------------------------------------------------

/// Case-map `c` with the pinned Unicode tables (`SpecialCasing` unconditional entries plus the
/// simple mappings, and the Final_Sigma rule for lower-casing). A lone surrogate is a code point
/// that is neither cased nor case-ignorable and maps to itself.
fn case_map(c: &Chars, upper: bool) -> Vec<u16> {
    let cps: Vec<u32> = char::decode_utf16(c.units())
        .map(|r| match r {
            Ok(ch) => ch as u32,
            Err(e) => e.unpaired_surrogate() as u32,
        })
        .collect();
    let mut out: Vec<u16> = Vec::with_capacity(cps.len());
    let push = |cp: u32, out: &mut Vec<u16>| match char::from_u32(cp) {
        Some(ch) => {
            let mut b = [0u16; 2];
            out.extend_from_slice(ch.encode_utf16(&mut b));
        }
        None => out.push(cp as u16),
    };
    for (i, &cp) in cps.iter().enumerate() {
        if upper {
            let (m, n) = crate::unicode::full_upper(cp);
            for &x in &m[..n] {
                push(x, &mut out);
            }
        } else if cp == 0x3a3 && final_sigma(&cps, i) {
            push(0x3c2, &mut out);
        } else {
            let (m, n) = crate::unicode::full_lower(cp);
            for &x in &m[..n] {
                push(x, &mut out);
            }
        }
    }
    out
}

/// Unicode's Final_Sigma condition at `i`: a cased letter before it (skipping case-ignorable
/// characters) and none after it.
fn final_sigma(cps: &[u32], i: usize) -> bool {
    let before = cps[..i]
        .iter()
        .rev()
        .find(|&&c| !crate::unicode::is_case_ignorable(c))
        .is_some_and(|&c| crate::unicode::is_cased(c));
    let after = cps[i + 1..]
        .iter()
        .find(|&&c| !crate::unicode::is_case_ignorable(c))
        .is_some_and(|&c| crate::unicode::is_cased(c));
    before && !after
}

fn case(vm: &mut Vm, this: Value, upper: bool) -> R<Value> {
    let (h, c) = this_str(vm, this)?;
    let mapped = if c.is_ascii() {
        // One unit maps to one unit, with no special cases; nothing to change keeps the string.
        match c.ascii_case(upper) {
            Some(m) => m,
            None => return Ok(Value::String(h)),
        }
    } else {
        vm.guard_units(c.len().saturating_mul(3))?;
        Chars::from_units(&case_map(&c, upper))
    };
    vm.chars_value(mapped)
}

fn to_lower(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    case(vm, this, false)
}

fn to_upper(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    case(vm, this, true)
}

fn trim_where(vm: &mut Vm, this: Value, start: bool, end: bool) -> R<Value> {
    let (h, c) = this_str(vm, this)?;
    let (mut a, mut b) = (0, c.len());
    if start {
        while a < b && is_js_space(c.unit(a)) {
            a += 1;
        }
    }
    if end {
        while b > a && is_js_space(c.unit(b - 1)) {
            b -= 1;
        }
    }
    if a == 0 && b == c.len() {
        return Ok(Value::String(h));
    }
    substring_value(vm, &c, a, b)
}

fn trim(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    trim_where(vm, this, true, true)
}

fn trim_start(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    trim_where(vm, this, true, false)
}

fn trim_end(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    trim_where(vm, this, false, true)
}

fn is_well_formed(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let c = this_chars(vm, this)?;
    vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
    let ok = char::decode_utf16(c.units()).all(|r| r.is_ok());
    Ok(Value::Bool(ok))
}

fn to_well_formed(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let (h, c) = this_str(vm, this)?;
    if char::decode_utf16(c.units()).all(|r| r.is_ok()) {
        return Ok(Value::String(h));
    }
    vm.guard_units(c.len())?;
    let out: Vec<u16> = {
        let mut out = Vec::with_capacity(c.len());
        for r in char::decode_utf16(c.units()) {
            match r {
                Ok(ch) => {
                    let mut buf = [0u16; 2];
                    out.extend_from_slice(ch.encode_utf16(&mut buf));
                }
                Err(_) => out.push(0xFFFD),
            }
        }
        out
    };
    vm.units_value(out)
}

// ---- split, replace and the pattern protocols --------------------------------------------

fn split(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    if matches!(this, Value::Undefined | Value::Null | Value::Empty) {
        return Err(vm.type_error("String.prototype method called on null or undefined"));
    }
    let sep = vm.arg(args, 0);
    let limit = vm.arg(args, 1);
    if matches!(sep, Value::Object(_)) {
        if let Some(m) = get_method(vm, sep, vm.realm.sym.split)? {
            return vm.call_value(m, sep, &[this, limit]);
        }
    }
    let s = this_chars(vm, this)?;
    let lim = if limit.is_undefined() {
        u32::MAX
    } else {
        let n = vm.to_number(limit)?;
        super::ops::to_uint32(n)
    };
    let r = arg_chars(vm, args, 0)?;
    if lim == 0 {
        return Ok(Value::Object(vm.new_array(Vec::new())?));
    }
    if sep.is_undefined() {
        let v = vm.chars_value(s.clone())?;
        return Ok(Value::Object(vm.new_array(vec![v])?));
    }
    if s.is_empty() {
        if !r.is_empty() {
            let v = vm.chars_value(s.clone())?;
            return Ok(Value::Object(vm.new_array(vec![v])?));
        }
        return Ok(Value::Object(vm.new_array(Vec::new())?));
    }
    vm.heap.budget.charge(Budget::copy_fuel(s.len() as u64))?;
    let mut parts: Vec<Value> = Vec::new();
    if r.is_empty() {
        let n = s.len().min(lim as usize);
        for i in 0..n {
            parts.push(substring_value(vm, &s, i, i + 1)?);
        }
        return Ok(Value::Object(vm.new_array(parts)?));
    }
    let mut p = 0;
    while let Some(q) = s.find(&r, p) {
        parts.push(substring_value(vm, &s, p, q)?);
        if parts.len() as u32 == lim {
            return Ok(Value::Object(vm.new_array(parts)?));
        }
        p = q + r.len();
    }
    parts.push(substring_value(vm, &s, p, s.len())?);
    Ok(Value::Object(vm.new_array(parts)?))
}

/// `GetSubstitution` for a string match (there are no captures, so `$1` and `$<n>` stay
/// literal).
fn substitution(matched: &Chars, s: &Chars, pos: usize, template: &Chars) -> Vec<u16> {
    let mut out: Vec<u16> = Vec::with_capacity(template.len());
    let mut i = 0;
    while i < template.len() {
        let u = template.unit(i);
        if u == b'$' as u16 && i + 1 < template.len() {
            match template.unit(i + 1) as u8 as char {
                '$' if template.unit(i + 1) < 128 => {
                    out.push(b'$' as u16);
                    i += 2;
                    continue;
                }
                '&' if template.unit(i + 1) < 128 => {
                    matched.append_to(&mut out, 0, matched.len());
                    i += 2;
                    continue;
                }
                '`' if template.unit(i + 1) < 128 => {
                    s.append_to(&mut out, 0, pos);
                    i += 2;
                    continue;
                }
                '\'' if template.unit(i + 1) < 128 => {
                    let tail = (pos + matched.len()).min(s.len());
                    s.append_to(&mut out, tail, s.len());
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        out.push(u);
        i += 1;
    }
    out
}

fn replace(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    replace_impl(vm, this, args, false)
}

fn replace_all(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    replace_impl(vm, this, args, true)
}

fn replace_impl(vm: &mut Vm, this: Value, args: Argv, all: bool) -> R<Value> {
    if matches!(this, Value::Undefined | Value::Null | Value::Empty) {
        return Err(vm.type_error("String.prototype method called on null or undefined"));
    }
    let search = vm.arg(args, 0);
    let replace_v = vm.arg(args, 1);
    if matches!(search, Value::Object(_)) {
        if all && is_regexp(vm, search)? {
            require_global_flag(vm, search)?;
        }
        if let Some(m) = get_method(vm, search, vm.realm.sym.replace)? {
            return vm.call_value(m, search, &[this, replace_v]);
        }
    }
    let (h, s) = this_str(vm, this)?;
    vm.with_root(Value::String(h), |vm| replace_text(vm, h, s, args, all))
}

/// `replace` and `replaceAll` with a string pattern in the text `s` of `h`, which the caller roots:
/// the arguments' conversions and the replacer can run anything.
fn replace_text(vm: &mut Vm, h: Handle<Str>, s: Cs, args: Argv, all: bool) -> R<Value> {
    let replace_v = vm.arg(args, 1);
    let pat = arg_chars(vm, args, 0)?;
    let functional = vm.is_callable(replace_v);
    let template: Option<Cs> = if functional {
        None
    } else {
        Some(arg_chars(vm, args, 1)?)
    };
    vm.heap.budget.charge(Budget::copy_fuel(s.len() as u64))?;
    // Where the matches are.
    let mut positions: Vec<usize> = Vec::new();
    let advance = pat.len().max(1);
    let mut from = 0;
    while let Some(p) = s.find(&pat, from) {
        positions.push(p);
        if !all {
            break;
        }
        from = p + advance;
    }
    if positions.is_empty() {
        return Ok(Value::String(h));
    }
    let mut out: Vec<u16> = Vec::new();
    let mut end_of_last = 0;
    for p in positions {
        s.append_to(&mut out, end_of_last, p);
        match &template {
            Some(t) => out.extend(substitution(&pat, &s, p, t)),
            None => {
                let pat_v = vm.chars_value(pat.clone())?;
                let r = vm.call_value(
                    replace_v,
                    Value::Undefined,
                    &[pat_v, Value::Number(p as f64), Value::String(h)],
                )?;
                let rh = vm.to_string(r)?;
                let rc = vm.heap.flat(rh)?;
                rc.append_to(&mut out, 0, rc.len());
            }
        }
        vm.guard_units(out.len())?;
        end_of_last = p + pat.len();
    }
    s.append_to(&mut out, end_of_last.min(s.len()), s.len());
    vm.guard_units(out.len())?;
    vm.units_value(out)
}

/// The shared front of `match`, `matchAll` and `search`: hand a regexp-like argument its own
/// symbol method. Without a built-in regular expression, anything else is `Unsupported`.
fn pattern_method(vm: &mut Vm, this: Value, args: Argv, method: crate::atom::Atom, needs_global: bool) -> R<Value> {
    if matches!(this, Value::Undefined | Value::Null | Value::Empty) {
        return Err(vm.type_error("String.prototype method called on null or undefined"));
    }
    let re = vm.arg(args, 0);
    if matches!(re, Value::Object(_)) {
        if needs_global && is_regexp(vm, re)? {
            require_global_flag(vm, re)?;
        }
        if let Some(m) = get_method(vm, re, method)? {
            return vm.call_value(m, re, &[this]);
        }
    }
    // Not a regexp-like object: make a `RegExp` of it (global for `matchAll`) and hand it the
    // string.
    let s = vm.to_string(this)?;
    vm.with_root(Value::String(s), |vm| {
        let flags = if needs_global {
            vm.new_str("g")?
        } else {
            Value::Undefined
        };
        let rx = vm.regexp_create(re, flags)?;
        vm.with_root(Value::Object(rx), |vm| {
            let f = vm.get_obj(rx, Key::Atom(method), Value::Object(rx))?;
            vm.call_value(f, Value::Object(rx), &[Value::String(s)])
        })
    })
}

fn match_(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let m = vm.realm.sym.match_;
    pattern_method(vm, this, args, m, false)
}

fn match_all(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let m = vm.realm.sym.match_all;
    pattern_method(vm, this, args, m, true)
}

fn search(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let m = vm.realm.sym.search;
    pattern_method(vm, this, args, m, false)
}

// ---- Annex B HTML methods ----------------------------------------------------------------

fn create_html(vm: &mut Vm, this: Value, args: Argv, tag: &str, attr: Option<&str>) -> R<Value> {
    let c = this_chars(vm, this)?;
    let mut out: Vec<u16> = format!("<{tag}").encode_utf16().collect();
    if let Some(a) = attr {
        let v = arg_chars(vm, args, 0)?;
        out.extend(format!(" {a}=\"").encode_utf16());
        for u in v.units() {
            if u == b'"' as u16 {
                out.extend("&quot;".encode_utf16());
            } else {
                out.push(u);
            }
        }
        out.push(b'"' as u16);
    }
    out.push(b'>' as u16);
    vm.guard_units(out.len() + c.len() + tag.len() + 3)?;
    c.append_to(&mut out, 0, c.len());
    out.extend(format!("</{tag}>").encode_utf16());
    vm.units_value(out)
}

macro_rules! html {
    ($name:ident, $tag:expr, $attr:expr) => {
        fn $name(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
            create_html(vm, this, args, $tag, $attr)
        }
    };
}

html!(html_anchor, "a", Some("name"));
html!(html_big, "big", None);
html!(html_blink, "blink", None);
html!(html_bold, "b", None);
html!(html_fixed, "tt", None);
html!(html_fontcolor, "font", Some("color"));
html!(html_fontsize, "font", Some("size"));
html!(html_italics, "i", None);
html!(html_link, "a", Some("href"));
html!(html_small, "small", None);
html!(html_strike, "strike", None);
html!(html_sub, "sub", None);
html!(html_sup, "sup", None);
