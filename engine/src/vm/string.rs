//! `String`: the constructor, its statics and `String.prototype`.
//!
//! Every method is generic over `this` (it converts with `ToString`), as the specification
//! requires. The methods that take a pattern look up `@@match`, `@@replace`, `@@search`,
//! `@@split` and `@@matchAll` on it first (only when it is an object, as the current
//! specification says), so anything that implements the protocol works;
//! without a regular-expression engine the string-pattern fallbacks of `match`, `matchAll`
//! and `search` (which build a `RegExp`) are `Unsupported`, never guessed.

use super::array::{list_push, new_list, to_integer, to_length};
use super::regexp::Match;
use super::{Argv, Ex, Key, NativeFn, QuickFn, Vm, R};
use crate::arena::Handle;
use crate::budget::{Budget, Trap};
use crate::chars::Chars;
use crate::num::is_js_space;
use crate::value::{Class, Str, Value, MAX_STRING_LEN, STR_BASE};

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
            let quick = (name == "charCodeAt").then_some(quick_char_code_at as QuickFn);
            self.quick_method(sp, name, len, f, quick)?;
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
    pub(super) fn guard_units(&self, units: usize) -> R<()> {
        if units > MAX_STRING_LEN {
            return Err(Ex::Trap(Trap::StringTooLong));
        }
        self.heap.budget.check_fits(2 * units as u64)?;
        Ok(())
    }

    /// A new string value from `c`, charging for the copy. A collection can run here, so whatever the caller
    /// goes on with has to be rooted.
    fn chars_value(&mut self, c: Chars) -> R<Value> {
        self.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
        Ok(Value::String(self.new_str_in_room(c)?))
    }

    fn units_value(&mut self, units: Vec<u16>) -> R<Value> {
        self.heap.check_real(UNIT_BYTES * units.len() as u64)?;
        self.chars_value(Chars::from_vec(units))
    }

    /// A new string value of `units` units, which `fill` appends to an empty buffer: they have to fit, and
    /// are paid for, before it runs. A collection can run here, so whatever the caller goes on with has to be
    /// rooted, and so has the string whose text `fill` reads: it is counted only while that one is alive.
    fn filled_value(&mut self, units: usize, fill: impl FnOnce(&mut Vec<u16>)) -> R<Value> {
        // The buffer and the string are there together.
        self.make_room(2 * UNIT_BYTES * units as u64);
        self.guard_units(units)?;
        self.heap.budget.check_fits(2 * UNIT_BYTES * units as u64)?;
        self.heap.budget.charge(Budget::copy_fuel(units as u64))?;
        let mut out: Vec<u16> = Vec::with_capacity(units);
        fill(&mut out);
        self.heap.check_real(UNIT_BYTES * out.len() as u64)?;
        Ok(Value::String(self.heap.new_str(Chars::from_vec(out))?))
    }

    fn empty_value(&mut self) -> R<Value> {
        Ok(Value::String(self.heap.new_str(Chars::empty())?))
    }
}

// ---- a text made of pieces -----------------------------------------------------------------

/// Bytes of a unit in a [`Text`], and the smallest number of units it makes room for.
const UNIT_BYTES: u64 = 2;
const MIN_UNITS: usize = 16;

/// A text a method builds piece by piece. Each piece is paid for and has to fit before it is copied, and the
/// buffer counts as memory outside the heap, also while script runs between two pieces.
pub(super) struct Text {
    units: Vec<u16>,
    /// The units there is room for: what is counted. Not `Vec::capacity`, which the target could decide.
    room: usize,
    /// About how long the text is expected to become, and a few units more; 0 when nobody knows.
    near: usize,
    /// Script runs between the pieces.
    script: bool,
}

impl Text {
    /// The string that `f` builds. The buffer is given back however `f` ends. The text has about `len` units
    /// (0 when nobody knows): it is not held twice when it does become as long. `script` says that `f` can run
    /// script. That needs memory too, and the text can stay short, so then the room is not taken before the
    /// text gets long (see `grow`). Whatever `f` still uses when it adds a piece has to be rooted: a collection
    /// can run there.
    pub(super) fn build_near(
        vm: &mut Vm,
        len: usize,
        script: bool,
        f: impl FnOnce(&mut Vm, &mut Text) -> R<()>,
    ) -> R<Value> {
        let near = len + len / 16;
        let mut out = Text {
            units: Vec::new(),
            room: 0,
            near: if script { near } else { 0 },
            script,
        };
        if !script && len > MIN_UNITS {
            vm.make_room(UNIT_BYTES * near as u64);
            if vm.guard_units(near).is_ok() {
                out.grow(vm, near)?;
            }
        }
        let r = f(vm, &mut out);
        vm.heap.budget.release_external(UNIT_BYTES * out.room as u64);
        r?;
        vm.heap.check_real(UNIT_BYTES * out.units.len() as u64)?;
        Ok(Value::String(vm.heap.new_str(Chars::from_vec(out.units))?))
    }

    pub(super) fn len(&self) -> usize {
        self.units.len()
    }

    pub(super) fn truncate(&mut self, len: usize) {
        self.units.truncate(len);
    }

    /// Append the units `start..end` of `c`.
    pub(super) fn push(&mut self, vm: &mut Vm, c: &Chars, start: usize, end: usize) -> R<()> {
        self.pay(vm, end - start)?;
        c.append_to(&mut self.units, start, end);
        Ok(())
    }

    /// Append the whole string `h`, which stays alive until that is done.
    pub(super) fn push_str(&mut self, vm: &mut Vm, h: Handle<Str>) -> R<()> {
        let c = vm.flat_in_room(h)?;
        vm.with_root(Value::String(h), |vm| self.push(vm, &c, 0, c.len()))
    }

    pub(super) fn push_units(&mut self, vm: &mut Vm, units: &[u16]) -> R<()> {
        self.pay(vm, units.len())?;
        self.units.extend_from_slice(units);
        Ok(())
    }

    /// Pay for `more` units and make room for them. All the pieces together cost what one copy of the
    /// finished text does, however small each is.
    #[inline]
    fn pay(&mut self, vm: &mut Vm, more: usize) -> R<()> {
        let (old, new) = (self.units.len(), self.units.len() + more);
        vm.heap
            .budget
            .charge(Budget::copy_fuel(new as u64) - Budget::copy_fuel(old as u64))?;
        if new > self.room {
            self.grow(vm, new)?;
        }
        Ok(())
    }

    /// Make room for `need` units. The old and the new buffer both count while the text moves.
    #[inline(never)]
    fn grow(&mut self, vm: &mut Vm, need: usize) -> R<()> {
        if need > MAX_STRING_LEN {
            return Err(Ex::Trap(Trap::StringTooLong));
        }
        let room = if self.script {
            let room = self.scripted_room(need);
            vm.make_room(UNIT_BYTES * room as u64);
            room
        } else {
            // Nothing else needs memory meanwhile: twice the room there was, but no more than half of what is
            // left when the limit is near.
            vm.make_room(UNIT_BYTES * (2 * self.room).max(need) as u64);
            let left = vm.heap.budget.room() / UNIT_BYTES;
            let spare = left.saturating_sub(need as u64) / 2;
            let room = (2 * self.room).max(MIN_UNITS).max(need);
            room.min(need + spare.min(MAX_STRING_LEN as u64) as usize)
        };
        vm.heap.reserve_external(UNIT_BYTES * room as u64)?;
        self.units.reserve_exact(room - self.units.len());
        vm.heap.budget.release_external(UNIT_BYTES * self.room as u64);
        self.room = room;
        Ok(())
    }

    /// The room for `need` units of a text between whose pieces script runs: half as much again as there was,
    /// or all that is expected once half of it is there. It depends on the text alone and never on what
    /// is left. A limit that leaves more would give the text more, which the script can be short of later: a
    /// program would work, and stop working with a higher limit.
    fn scripted_room(&self, need: usize) -> usize {
        let near = if need > self.near / 2 { self.near } else { 0 };
        (self.room + self.room / 2)
            .max(MIN_UNITS)
            .max(need)
            .max(near)
            .min(MAX_STRING_LEN.max(need))
    }
}

/// A new string of `before`, then `c` over and over for `units` units, then `after`. It is written once, in
/// place, so it needs no room beside its own. A collection can run first, so a string that one of them is the
/// text of has to be rooted.
fn cycle(vm: &mut Vm, before: &Chars, c: &Chars, units: usize, after: &Chars) -> R<Value> {
    // A few times over at once, so that a short text is not copied one unit at a time.
    const PIECE: usize = 1024;
    let mut piece: Vec<u16> = Vec::new();
    c.append_to(&mut piece, 0, c.len().min(units));
    while piece.len() < PIECE.min(units) {
        let left = units - piece.len();
        piece.extend_from_within(..left.min(piece.len()));
    }
    let piece = if piece.len() == c.len() {
        c.clone()
    } else {
        Chars::from_vec(piece)
    };
    let rest = piece.slice(0, units % piece.len());
    let wide = before.is_wide() || piece.is_wide() || after.is_wide();
    let total = before.len() + units + after.len();
    vm.make_room(STR_BASE + 32 + ((total as u64) << u32::from(wide)));
    vm.guard_units(total >> u32::from(!wide))?;
    vm.heap.budget.charge(Budget::copy_fuel(total as u64))?;
    let mut last_first = [after, &rest]
        .into_iter()
        .chain(std::iter::repeat_n(&piece, units / piece.len()))
        .chain([before])
        .map(Chars::view);
    let text = Chars::join_back(|| last_first.next(), total, wide);
    Ok(Value::String(vm.heap.new_str(text.expect("the width is right"))?))
}

// ---- abstract operations -----------------------------------------------------------------

/// `RequireObjectCoercible(this)` then `ToString`, with the handle and its contents.
fn this_str(vm: &mut Vm, this: Value) -> R<(Handle<Str>, Cs)> {
    if matches!(this, Value::Undefined | Value::Null | Value::Empty) {
        return Err(vm.type_error("String.prototype method called on null or undefined"));
    }
    let h = vm.to_string(this)?;
    let c = vm.flat_in_room(h)?;
    Ok((h, c))
}

fn this_chars(vm: &mut Vm, this: Value) -> R<Cs> {
    Ok(this_str(vm, this)?.1)
}

/// Run `f` with the text of `this`. A text is counted only while its string is alive, and nothing else keeps
/// the string an object converts to; so that one, and those `arg_chars` makes in `f`, are roots until `f`
/// returns, whatever the conversions of the other arguments run.
fn with_text(vm: &mut Vm, this: Value, f: impl FnOnce(&mut Vm, Cs) -> R<Value>) -> R<Value> {
    let keep = vm.temp_roots.len();
    let r = match this_str(vm, this) {
        Ok((h, c)) => {
            if !matches!(this, Value::String(_)) {
                vm.temp_roots.push(Value::String(h));
            }
            f(vm, c)
        }
        Err(e) => Err(e),
    };
    vm.temp_roots.truncate(keep);
    r
}

/// `ToString(argument i)`, flattened. What an object converts to stays a root: call this only where the
/// roots are dropped again, inside `with_text` or `with_root`.
fn arg_chars(vm: &mut Vm, args: Argv, i: usize) -> R<Cs> {
    let v = vm.arg(args, i);
    let h = vm.to_string(v)?;
    if !matches!(v, Value::String(_)) {
        vm.temp_roots.push(Value::String(h));
    }
    Ok(vm.flat_in_room(h)?)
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
pub(super) fn code_point_at_index(c: &Chars, i: usize) -> (u32, usize) {
    let u = c.unit(i);
    if is_surrogate_hi(u) && i + 1 < c.len() {
        let v = c.unit(i + 1);
        if is_surrogate_lo(v) {
            return (0x10000 + (((u as u32) - 0xD800) << 10) + ((v as u32) - 0xDC00), 2);
        }
    }
    (u as u32, 1)
}

/// The units of a code point, and how many there are.
fn units_of(cp: u32) -> ([u16; 2], usize) {
    if cp >= 0x10000 {
        let c = cp - 0x10000;
        ([0xD800 + (c >> 10) as u16, 0xDC00 + (c & 0x3FF) as u16], 2)
    } else {
        ([cp as u16, 0], 1)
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
    let c = vm.flat_in_room(h)?;
    vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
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
    let nt = vm.take_new_target(construct);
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

/// The text of a number, or a node of a rope.
const PIECE_BYTES: u64 = STR_BASE + 32;

fn from_char_code(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    vm.make_room(STR_BASE + UNIT_BYTES * args.len as u64);
    vm.guard_units(args.len)?;
    let mut out = Vec::with_capacity(args.len);
    for i in 0..args.len {
        let n = vm.to_number(vm.arg(args, i))?;
        out.push(super::ops::to_uint32(n) as u16);
    }
    vm.units_value(out)
}

fn from_code_point(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    vm.make_room(STR_BASE + 2 * UNIT_BYTES * args.len as u64);
    vm.guard_units(2 * args.len)?;
    let mut out = Vec::with_capacity(args.len);
    for i in 0..args.len {
        let n = vm.to_number(vm.arg(args, i))?;
        if n.fract() != 0.0 || !(0.0..=1114111.0).contains(&n) {
            return Err(vm.range_error("Invalid code point"));
        }
        let (units, n) = units_of(n as u32);
        out.extend_from_slice(&units[..n]);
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
        Text::build_near(vm, 0, true, |vm, out| {
            let mut i = 0.0;
            while i < len {
                vm.room_each(i as u32 as usize, 2 * PIECE_BYTES);
                let seg = vm.get_obj(raw_o, Key::Index(i as u32), Value::Object(raw_o))?;
                let h = vm.to_string(seg)?;
                out.push_str(vm, h)?;
                if i + 1.0 < len && (i as usize) + 1 < args.len {
                    let h = vm.to_string(vm.arg(args, i as usize + 1))?;
                    out.push_str(vm, h)?;
                }
                i += 1.0;
            }
            Ok(())
        })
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
    with_text(vm, this, |vm, c| {
        let rel = arg_int(vm, args, 0)?;
        let len = c.len() as f64;
        let k = if rel >= 0.0 { rel } else { len + rel };
        if k < 0.0 || k >= len {
            return Ok(Value::Undefined);
        }
        let k = k as usize;
        substring_value(vm, &c, k, k + 1)
    })
}

fn char_at(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_text(vm, this, |vm, c| {
        let pos = arg_int(vm, args, 0)?;
        if pos < 0.0 || pos >= c.len() as f64 {
            return vm.empty_value();
        }
        let k = pos as usize;
        substring_value(vm, &c, k, k + 1)
    })
}

/// `charCodeAt` of a flat string and an index in it.
fn quick_char_code_at(vm: &mut Vm, argc: usize) -> Option<Value> {
    let [.., Value::String(h), Value::Number(n)] = vm.stack[..] else {
        return None;
    };
    // A stress run of a debug build collects on the long way.
    if argc != 1 || vm.is_eager() {
        return None;
    }
    let i = n as u32;
    let c = vm.heap.flat_chars(h)?;
    (f64::from(i) == n && (i as usize) < c.len()).then(|| Value::Number(f64::from(c.unit(i as usize))))
}

fn char_code_at(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    // A string and a number: nothing to convert, so no script can run.
    if let (Value::String(h), Value::Number(n)) = (this, vm.arg(args, 0)) {
        // Both are arguments of this call, and so on the stack.
        if vm.heap.flat_chars(h).is_none() || cfg!(debug_assertions) {
            vm.flatten_in_room(h)?;
        }
        let c = vm.heap.flat_chars(h).expect("just made flat");
        let i = n as u32;
        if i as f64 == n && (i as usize) < c.len() {
            return Ok(Value::Number(c.unit(i as usize) as f64));
        }
    }
    with_text(vm, this, |vm, c| {
        let pos = arg_int(vm, args, 0)?;
        if pos < 0.0 || pos >= c.len() as f64 {
            return Ok(Value::Number(f64::NAN));
        }
        Ok(Value::Number(c.unit(pos as usize) as f64))
    })
}

fn code_point_at(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_text(vm, this, |vm, c| {
        let pos = arg_int(vm, args, 0)?;
        if pos < 0.0 || pos >= c.len() as f64 {
            return Ok(Value::Undefined);
        }
        Ok(Value::Number(code_point_at_index(&c, pos as usize).0 as f64))
    })
}

fn concat(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    if matches!(this, Value::Undefined | Value::Null | Value::Empty) {
        return Err(vm.type_error("String.prototype method called on null or undefined"));
    }
    // Through the rope-aware concatenation, so a long chain stays cheap.
    let mut acc = vm.to_string(this)?;
    for i in 0..args.len {
        vm.room_each_beside(Value::String(acc), i, 2 * PIECE_BYTES);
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
    with_text(vm, this, |vm, c| {
        let pat = search_arg(vm, args)?;
        let pos = clamp_abs(arg_int(vm, args, 1)?, c.len());
        vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
        Ok(Value::Bool(c.find(&pat, pos).is_some()))
    })
}

fn starts_with(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_text(vm, this, |vm, c| {
        let pat = search_arg(vm, args)?;
        let start = clamp_abs(arg_int(vm, args, 1)?, c.len());
        if pat.len() > c.len() - start {
            return Ok(Value::Bool(false));
        }
        vm.heap.budget.charge(Budget::copy_fuel(pat.len() as u64))?;
        Ok(Value::Bool((0..pat.len()).all(|j| c.unit(start + j) == pat.unit(j))))
    })
}

fn ends_with(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_text(vm, this, |vm, c| {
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
    })
}

fn index_of(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_text(vm, this, |vm, c| {
        let pat = arg_chars(vm, args, 0)?;
        let pos = clamp_abs(arg_int(vm, args, 1)?, c.len());
        vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
        Ok(Value::Number(c.find(&pat, pos).map_or(-1.0, |i| i as f64)))
    })
}

fn last_index_of(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_text(vm, this, |vm, c| {
        let pat = arg_chars(vm, args, 0)?;
        let n = vm.to_number(vm.arg(args, 1))?;
        let pos = if n.is_nan() { f64::INFINITY } else { n.trunc() };
        let start = clamp_abs(pos, c.len());
        vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
        Ok(Value::Number(c.rfind(&pat, start).map_or(-1.0, |i| i as f64)))
    })
}

fn locale_compare(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_text(vm, this, |vm, a| {
        let b = arg_chars(vm, args, 0)?;
        vm.heap
            .budget
            .charge(Budget::copy_fuel(a.len() as u64) + Budget::copy_fuel(b.len() as u64))?;
        // Only ASCII is compared here: anything else needs normalisation, which is not built.
        if !a.is_ascii() || !b.is_ascii() {
            return Err(Ex::Unsupported("String.prototype.localeCompare on non-ASCII text"));
        }
        Ok(Value::Number(match a.cmp_units(&b) {
            std::cmp::Ordering::Less => -1.0,
            std::cmp::Ordering::Equal => 0.0,
            std::cmp::Ordering::Greater => 1.0,
        }))
    })
}

fn normalize(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let (h, c) = this_str(vm, this)?;
    if !vm.arg(args, 0).is_undefined() {
        let form = vm.with_root(Value::String(h), |vm| arg_chars(vm, args, 0))?;
        let forms = ["NFC", "NFD", "NFKC", "NFKD"];
        if !forms.iter().any(|f| Chars::from_text(f) == form) {
            return Err(vm.range_error("The normalization form should be one of NFC, NFD, NFKC, NFKD."));
        }
    }
    vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
    if !c.is_ascii() {
        return Err(Ex::Unsupported("String.prototype.normalize on non-ASCII text"));
    }
    Ok(Value::String(h))
}

// ---- slicing -----------------------------------------------------------------------------

fn slice(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_text(vm, this, |vm, c| {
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
    })
}

fn substring(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_text(vm, this, |vm, c| {
        let start = clamp_abs(arg_int(vm, args, 0)?, c.len());
        let end = if vm.arg(args, 1).is_undefined() {
            c.len()
        } else {
            clamp_abs(arg_int(vm, args, 1)?, c.len())
        };
        substring_value(vm, &c, start.min(end), start.max(end))
    })
}

fn substr(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_text(vm, this, |vm, c| {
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
    })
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
    let fill = max - c.len();
    let none = Chars::empty();
    if at_start {
        cycle(vm, &none, &filler, fill, &c)
    } else {
        cycle(vm, &c, &filler, fill, &none)
    }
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
    vm.with_root(Value::String(h), |vm| {
        cycle(vm, &Chars::empty(), &c, total, &Chars::empty())
    })
}

// ---- case and whitespace -----------------------------------------------------------------

/// How many times `read_fuel` a character costs to look up in the case tables.
const CASE_FUEL: u64 = 2;

/// Append `c` in the other case with the pinned Unicode tables (`SpecialCasing` unconditional entries plus
/// the simple mappings, and the Final_Sigma rule for lower-casing). A lone surrogate is a code point that is
/// neither cased nor case-ignorable and maps to itself.
fn case_map(vm: &mut Vm, c: &Chars, upper: bool, out: &mut Text) -> R<()> {
    let mut i = 0;
    while i < c.len() {
        let (cp, width) = code_point_at_index(c, i);
        let (mapped, n) = if upper {
            crate::unicode::full_upper(cp)
        } else if cp == 0x3a3 && final_sigma(c, i) {
            ([0x3c2, 0, 0], 1)
        } else {
            crate::unicode::full_lower(cp)
        };
        for &cp in &mapped[..n] {
            let (units, n) = units_of(cp);
            out.push_units(vm, &units[..n])?;
        }
        i += width;
    }
    Ok(())
}

/// Unicode's Final_Sigma condition for the sigma at `i`: a cased letter before it (skipping case-ignorable
/// characters) and none after it. A sigma is not case-ignorable, so all of them together read the text
/// between two of them twice at most.
fn final_sigma(c: &Chars, i: usize) -> bool {
    use crate::unicode::{is_case_ignorable, is_cased};
    let mut at = i;
    let before = loop {
        if at == 0 {
            break false;
        }
        at -= 1;
        if at > 0 && is_surrogate_lo(c.unit(at)) && is_surrogate_hi(c.unit(at - 1)) {
            at -= 1;
        }
        let (cp, _) = code_point_at_index(c, at);
        if !is_case_ignorable(cp) {
            break is_cased(cp);
        }
    };
    let mut at = i + 1;
    before
        && loop {
            if at >= c.len() {
                break true;
            }
            let (cp, width) = code_point_at_index(c, at);
            if !is_case_ignorable(cp) {
                break !is_cased(cp);
            }
            at += width;
        }
}

fn case(vm: &mut Vm, this: Value, upper: bool) -> R<Value> {
    let (h, c) = this_str(vm, this)?;
    vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
    if c.is_ascii() {
        // One unit maps to one unit, with no special cases; nothing to change keeps the string.
        return Ok(Value::String(match c.ascii_case(upper) {
            Some(mapped) => vm.new_str_in_room(mapped)?,
            None => h,
        }));
    }
    // Looking a character up is more work than copying it.
    vm.heap.budget.charge(CASE_FUEL * Budget::read_fuel(c.len() as u64))?;
    vm.with_root(Value::String(h), |vm| {
        Text::build_near(vm, c.len(), false, |vm, out| case_map(vm, &c, upper, out))
    })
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
    // What is kept is paid for with its copy, the rest here.
    vm.heap.budget.charge(Budget::copy_fuel((c.len() - (b - a)) as u64))?;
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

/// No surrogate is alone.
pub(super) fn well_formed(c: &Chars) -> bool {
    !c.is_wide() || char::decode_utf16(c.units()).all(|r| r.is_ok())
}

fn is_well_formed(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let c = this_chars(vm, this)?;
    vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
    Ok(Value::Bool(well_formed(&c)))
}

fn to_well_formed(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let (h, c) = this_str(vm, this)?;
    vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
    if well_formed(&c) {
        return Ok(Value::String(h));
    }
    vm.with_root(Value::String(h), |vm| {
        vm.filled_value(c.len(), |out| {
            for r in char::decode_utf16(c.units()) {
                match r {
                    Ok(ch) => out.extend_from_slice(ch.encode_utf16(&mut [0; 2])),
                    Err(_) => out.push(0xFFFD),
                }
            }
        })
    })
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
    with_text(vm, this, |vm, s| split_text(vm, s, args))
}

/// `split` of the text `s` by a string.
fn split_text(vm: &mut Vm, s: Cs, args: Argv) -> R<Value> {
    let (sep, limit) = (vm.arg(args, 0), vm.arg(args, 1));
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
    // The result itself: a collection can run while it is filled.
    let parts = new_list(vm)?;
    let piece = |vm: &mut Vm, from: usize, to: usize| -> R<()> {
        let v = substring_value(vm, &s, from, to)?;
        list_push(vm, parts, v)
    };
    if r.is_empty() {
        for i in 0..s.len().min(lim as usize) {
            piece(vm, i, i + 1)?;
        }
        return Ok(Value::Object(parts));
    }
    let mut p = 0;
    while let Some(q) = s.find(&r, p) {
        piece(vm, p, q)?;
        if vm.heap.array_len(parts) as u32 == lim {
            return Ok(Value::Object(parts));
        }
        p = q + r.len();
    }
    piece(vm, p, s.len())?;
    Ok(Value::Object(parts))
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
    // A template with no `$` in it stands for itself.
    let plain = template
        .as_ref()
        .is_some_and(|t| t.find(&Chars::from_text("$"), 0).is_none());
    vm.heap.budget.charge(Budget::copy_fuel(s.len() as u64))?;
    let mut next = s.find(&pat, 0);
    if next.is_none() {
        return Ok(Value::String(h));
    }
    let len = s.len() + template.as_ref().map_or(0, |t| t.len());
    Text::build_near(vm, len, functional, |vm, out| {
        let mut end_of_last = 0;
        while let Some(p) = next {
            next = None;
            if all {
                vm.heap.budget.charge(1)?;
                next = s.find(&pat, p + pat.len().max(1));
            }
            out.push(vm, &s, end_of_last, p)?;
            match &template {
                Some(t) if plain => out.push(vm, t, 0, t.len())?,
                Some(t) => {
                    let m = Match {
                        matched: &pat,
                        s: &s,
                        position: p,
                        captures: None,
                        named: Value::Undefined,
                    };
                    m.substitute(vm, t, out)?;
                }
                None => {
                    let pat_v = vm.chars_value(pat.clone())?;
                    let r = vm.call_value(
                        replace_v,
                        Value::Undefined,
                        &[pat_v, Value::Number(p as f64), Value::String(h)],
                    )?;
                    let rh = vm.to_string(r)?;
                    out.push_str(vm, rh)?;
                }
            }
            end_of_last = p + pat.len();
        }
        out.push(vm, &s, end_of_last, s.len())
    })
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
    with_text(vm, this, |vm, c| {
        let value = match attr {
            Some(_) => arg_chars(vm, args, 0)?,
            None => Chars::empty(),
        };
        let open = match attr {
            Some(a) => format!("<{tag} {a}=\""),
            None => format!("<{tag}"),
        };
        let close = format!("</{tag}>");
        // Each quote in the attribute becomes six units.
        vm.heap.budget.charge(Budget::copy_fuel(value.len() as u64))?;
        let quotes = value.units().filter(|&u| u == b'"' as u16).count();
        let ends = open.len() + usize::from(attr.is_some()) + 1 + close.len();
        // More than a `usize` holds, where that has 32 bits, is too long as well.
        let units = quotes.saturating_mul(5).saturating_add(ends + value.len() + c.len());
        vm.filled_value(units, |out| {
            out.extend(open.encode_utf16());
            for u in value.units() {
                if u == b'"' as u16 {
                    out.extend("&quot;".encode_utf16());
                } else {
                    out.push(u);
                }
            }
            if attr.is_some() {
                out.push(b'"' as u16);
            }
            out.push(b'>' as u16);
            c.append_to(out, 0, c.len());
            out.extend(close.encode_utf16());
        })
    })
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
