//! `RegExp`: the constructor, `exec`, the accessors, the string-protocol methods
//! (`@@match`, `@@matchAll`, `@@replace`, `@@search`, `@@split`) and the `matchAll` iterator.
//!
//! The matching itself is `crate::regexp`. This file is the object model around it: the
//! observable property reads and writes the specification lays down (`lastIndex`, `exec`,
//! `flags`, the result's `index` and `length`), kept in the order the specification gives them.
//! Anything a native holds across a call that can run script (a `lastIndex` coercion, a user
//! `exec`, a replacement function) is rooted for the call.

use super::array::{to_integer, to_length};
use super::{Argv, Ex, Key, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::budget::{Budget, Trap};
use crate::chars::Chars;
use crate::regexp::{self, Flags, UNSET};
use crate::shape::PropFlags;
use crate::value::{Class, Obj, ReData, ReIter, Str, Value, MAX_STRING_LEN};
use std::rc::Rc;

/// `lastIndex` is writable and nothing else.
const LAST_INDEX_FLAGS: PropFlags = PropFlags(PropFlags::WRITABLE);
const CONFIG: PropFlags = PropFlags(PropFlags::CONFIGURABLE);

/// A string longer than a result may be: fail before building it.
fn check_units(vm: &Vm, units: usize) -> R<()> {
    if units > MAX_STRING_LEN {
        return Err(Ex::Trap(Trap::StringTooLong));
    }
    vm.heap.budget.check_fits(2 * units as u64)?;
    Ok(())
}

/// Run `f` with `vals` kept alive, and drop them again whether it succeeds or not.
fn rooted<T>(vm: &mut Vm, vals: &[Value], f: impl FnOnce(&mut Vm) -> R<T>) -> R<T> {
    let keep = vm.temp_roots.len();
    vm.temp_roots.extend_from_slice(vals);
    let r = f(vm);
    vm.temp_roots.truncate(keep);
    r
}

impl Vm {
    fn re_str(&mut self, c: Chars) -> R<Value> {
        self.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
        Ok(Value::String(self.heap.new_str(c)?))
    }

    fn re_data(&self, o: Handle<Obj>) -> Option<(Rc<regexp::Program>, Handle<Str>)> {
        match self.heap.class(o) {
            Class::RegExp(r) => Some((r.prog.clone(), r.source)),
            _ => None,
        }
    }

    /// `IsRegExp(v)`.
    pub(super) fn is_regexp(&mut self, v: Value) -> R<bool> {
        let Value::Object(o) = v else { return Ok(false) };
        let m = self.get_obj(o, Key::Atom(self.realm.sym.match_), v)?;
        if !m.is_undefined() {
            return Ok(self.to_boolean(m));
        }
        Ok(matches!(self.heap.class(o), Class::RegExp(_)))
    }

    /// `RegExpAlloc`: an object with `lastIndex` and the class still to be filled in.
    fn regexp_alloc(&mut self, proto: Handle<Obj>) -> R<Handle<Obj>> {
        let o = self.heap.new_object(Some(proto))?;
        self.heap
            .define(o, self.atoms.last_index, Value::Number(0.0), LAST_INDEX_FLAGS)?;
        Ok(o)
    }

    /// `RegExpInitialize(o, pattern, flags)`.
    fn regexp_initialize(&mut self, o: Handle<Obj>, pattern: Value, flags: Value) -> R<()> {
        let p = if pattern.is_undefined() {
            self.heap.new_str(Chars::empty())?
        } else {
            self.to_string(pattern)?
        };
        let f = if flags.is_undefined() {
            self.heap.new_str(Chars::empty())?
        } else {
            // This may run a script, and so a collection.
            self.with_root(Value::String(p), |vm| vm.to_string(flags))?
        };
        let (pc, fc) = (self.heap.flat(p)?, self.heap.flat(f)?);
        // The copies below, one of the pattern as UTF-16 and one for the message of an error.
        self.heap.budget.check_fits(4 * pc.len() as u64)?;
        self.heap.budget.charge(1 + Budget::copy_fuel(pc.len() as u64))?;
        let punits: Vec<u16> = pc.units().collect();
        let Some(fl) = Flags::parse(&fc.units().collect::<Vec<u16>>()) else {
            return Err(self.syntax_error("Invalid regular expression flags"));
        };
        let meter = self.open_meter();
        let compiled = regexp::compile_metered(&punits, fl, &meter);
        self.heap.budget.close_meter(&meter)?;
        let prog = match compiled {
            Ok(p) => p,
            Err(regexp::Error::Syntax(m)) => {
                let src = String::from_utf16_lossy(&punits);
                return Err(self.syntax_error(&format!("Invalid regular expression: /{src}/: {m}")));
            }
            Err(regexp::Error::Unsupported(w)) => return Err(Ex::Unsupported(w)),
            Err(regexp::Error::Stopped(Trap::TooDeep)) => {
                return Err(self.range_error("Maximum call stack size exceeded"))
            }
            Err(regexp::Error::Stopped(t)) => return Err(Ex::Trap(t)),
        };
        let bytes = prog.mem_bytes();
        let old = match self.heap.class(o) {
            Class::RegExp(r) => r.prog.mem_bytes(),
            _ => 0,
        };
        if bytes > old {
            self.heap.alloc_charge(bytes - old)?;
        } else {
            self.heap.budget.release(old - bytes);
        }
        *self.heap.class_mut(o) = Class::RegExp(Box::new(ReData {
            prog: Rc::new(prog),
            source: p,
        }));
        self.set_last_index(o, 0.0)
    }

    /// A new `RegExp` for a literal in a program: the object only, around the program the
    /// compiler built when it read the script. Nothing is parsed or compiled here, so a literal
    /// inside a loop costs one object per evaluation, as in QuickJS.
    pub(super) fn regexp_from_program(&mut self, prog: Rc<regexp::Program>, pattern: Chars) -> R<Value> {
        let o = self.regexp_alloc(self.realm.regexp_proto)?;
        let src = self.re_str(pattern)?;
        let Value::String(source) = src else {
            unreachable!("re_str makes a string")
        };
        // The object is charged for the program it points at, as one made by the constructor is,
        // and gives the bytes back when it is collected.
        self.heap.alloc_charge(prog.mem_bytes())?;
        *self.heap.class_mut(o) = Class::RegExp(Box::new(ReData { prog, source }));
        Ok(Value::Object(o))
    }

    /// `RegExpCreate(pattern, flags)`, as `String.prototype.match` and its kin need it.
    pub(super) fn regexp_create(&mut self, pattern: Value, flags: Value) -> R<Handle<Obj>> {
        let o = self.regexp_alloc(self.realm.regexp_proto)?;
        rooted(self, &[Value::Object(o), pattern, flags], |vm| {
            vm.regexp_initialize(o, pattern, flags)
        })?;
        Ok(o)
    }

    fn set_last_index(&mut self, r: Handle<Obj>, n: f64) -> R<()> {
        self.put_value(
            Value::Object(r),
            Key::Atom(self.atoms.last_index),
            Value::Number(n),
            true,
        )
    }

    fn get_last_index(&mut self, r: Handle<Obj>) -> R<Value> {
        self.get_obj(r, Key::Atom(self.atoms.last_index), Value::Object(r))
    }

    fn get_named(&mut self, o: Handle<Obj>, name: &str) -> R<Value> {
        let a = self.heap.intern_permanent(name)?;
        self.get_obj(o, Key::Atom(a), Value::Object(o))
    }

    // ---- exec ------------------------------------------------------------------------------

    /// `RegExpBuiltinExec(r, s)`: `r` is a RegExp object and both are kept alive by the caller.
    fn builtin_exec(&mut self, r: Handle<Obj>, s: Handle<Str>) -> R<Value> {
        let (prog, _) = self.re_data(r).expect("a RegExp object");
        let li = self.get_last_index(r)?;
        let last_index = to_length(self, li)?;
        let (global, sticky) = (prog.flags.global, prog.flags.sticky);
        let chars = self.heap.flat(s)?;
        let start = if global || sticky { last_index } else { 0.0 };
        if start > chars.len() as f64 {
            if global || sticky {
                self.set_last_index(r, 0.0)?;
            }
            return Ok(Value::Null);
        }
        let caps = regexp::find(&prog, &chars, start as usize, sticky, &mut self.heap.budget)?;
        let Some(caps) = caps else {
            if global || sticky {
                self.set_last_index(r, 0.0)?;
            }
            return Ok(Value::Null);
        };
        if global || sticky {
            self.set_last_index(r, caps[1] as f64)?;
        }
        self.match_result(&prog, &caps, &chars, s)
    }

    /// The array `exec` returns: the match and its groups, with `index`, `input`, `groups` and,
    /// for `/d`, `indices`.
    fn match_result(&mut self, prog: &regexp::Program, caps: &[u32], chars: &Chars, s: Handle<Str>) -> R<Value> {
        let n = prog.ncap as usize;
        let mut elems: Vec<Value> = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let (a, b) = (caps[2 * i], caps[2 * i + 1]);
            elems.push(if a == UNSET || b == UNSET {
                Value::Undefined
            } else {
                self.re_str(chars.slice(a as usize, b as usize))?
            });
        }
        let arr = self.new_array(elems.clone())?;
        let groups = self.named_groups(prog, &elems)?;
        self.define_data(
            arr,
            Key::Atom(self.atoms.index),
            Value::Number(caps[0] as f64),
            PropFlags::DEFAULT,
        )?;
        self.define_data(arr, Key::Atom(self.atoms.input), Value::String(s), PropFlags::DEFAULT)?;
        self.define_data(arr, Key::Atom(self.atoms.groups), groups, PropFlags::DEFAULT)?;
        if prog.flags.has_indices {
            let mut pairs: Vec<Value> = Vec::with_capacity(n + 1);
            for i in 0..=n {
                let (a, b) = (caps[2 * i], caps[2 * i + 1]);
                pairs.push(if a == UNSET || b == UNSET {
                    Value::Undefined
                } else {
                    Value::Object(self.new_array(vec![Value::Number(a as f64), Value::Number(b as f64)])?)
                });
            }
            let ia = self.new_array(pairs.clone())?;
            let ig = self.named_groups(prog, &pairs)?;
            self.define_data(ia, Key::Atom(self.atoms.groups), ig, PropFlags::DEFAULT)?;
            self.define_data(
                arr,
                Key::Atom(self.atoms.indices),
                Value::Object(ia),
                PropFlags::DEFAULT,
            )?;
        }
        Ok(Value::Object(arr))
    }

    /// The `groups` object: `undefined` when the pattern has no named group.
    fn named_groups(&mut self, prog: &regexp::Program, values: &[Value]) -> R<Value> {
        if prog.names.is_empty() {
            return Ok(Value::Undefined);
        }
        let g = self.heap.new_object(None)?;
        for (i, (name, idx)) in prog.names.iter().enumerate() {
            // A name used by several groups (in different alternatives) gets one property, at
            // the first group's place, holding the value of whichever group took part.
            if prog.names[..i].iter().any(|(n, _)| n == name) {
                continue;
            }
            let value = prog
                .names
                .iter()
                .filter(|(n, _)| n == name)
                .map(|(_, j)| values[*j as usize])
                .find(|v| !v.is_undefined())
                .unwrap_or(values[*idx as usize]);
            let k = self.new_str(name)?;
            let key = self.to_key(k)?;
            self.define_data(g, key, value, PropFlags::DEFAULT)?;
        }
        Ok(Value::Object(g))
    }

    /// `RegExpExec(r, s)`: the user's `exec` if there is one, else the built-in.
    fn regexp_exec_generic(&mut self, r: Handle<Obj>, s: Handle<Str>) -> R<Value> {
        let exec = self.get_obj(r, Key::Atom(self.atoms.exec), Value::Object(r))?;
        if self.is_callable(exec) {
            let intrinsic = matches!((exec, self.realm.regexp_exec), (Value::Object(a), Value::Object(b)) if a == b);
            if intrinsic && self.re_data(r).is_some() {
                return self.builtin_exec(r, s);
            }
            let result = self.call_value(exec, Value::Object(r), &[Value::String(s)])?;
            return match result {
                Value::Object(_) | Value::Null => Ok(result),
                _ => Err(self.type_error("exec result is not an object or null")),
            };
        }
        if self.re_data(r).is_none() {
            return Err(self.type_error("RegExp.prototype method called on an incompatible receiver"));
        }
        self.builtin_exec(r, s)
    }

    fn this_object(&mut self, this: Value) -> R<Handle<Obj>> {
        match this {
            Value::Object(o) => Ok(o),
            _ => Err(self.type_error("RegExp.prototype method called on an incompatible receiver")),
        }
    }

    fn this_regexp(&mut self, this: Value) -> R<Handle<Obj>> {
        match this {
            Value::Object(o) if self.re_data(o).is_some() => Ok(o),
            _ => Err(self.type_error("RegExp.prototype method called on an incompatible receiver")),
        }
    }

    /// The text of the `flags` property: `(contains g, contains u or v)` and the string.
    fn re_flags_of(&mut self, rx: Handle<Obj>) -> R<(String, bool, bool)> {
        let f = self.get_obj(rx, Key::Atom(self.atoms.flags), Value::Object(rx))?;
        let h = self.to_string(f)?;
        let text = self.heap.to_rust_string(h)?;
        let (g, u) = (text.contains('g'), text.contains('u') || text.contains('v'));
        Ok((text, g, u))
    }

    fn species_ctor(&mut self, rx: Handle<Obj>) -> R<Value> {
        let default = self.realm.regexp_ctor;
        self.species_constructor(rx, default)
    }
}

/// `AdvanceStringIndex(s, index, unicode)`.
fn advance(s: &Chars, index: f64, unicode: bool) -> f64 {
    if !unicode || index + 1.0 >= s.len() as f64 {
        return index + 1.0;
    }
    let i = index as usize;
    let (a, b) = (s.unit(i), s.unit(i + 1));
    if (0xD800..0xDC00).contains(&a) && (0xDC00..0xE000).contains(&b) {
        index + 2.0
    } else {
        index + 1.0
    }
}

// ---- the constructor -------------------------------------------------------------------

fn regexp_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    let nt = vm.take_new_target();
    let (pattern, flags) = (vm.arg(args, 0), vm.arg(args, 1));
    let pattern_is_regexp = vm.is_regexp(pattern)?;
    let o = if !construct {
        if pattern_is_regexp && flags.is_undefined() {
            let c = vm.get_value(pattern, Key::Atom(vm.atoms.constructor))?;
            if vm.same_value(c, vm.realm.regexp_ctor)? {
                return Ok(pattern);
            }
        }
        vm.regexp_alloc(vm.realm.regexp_proto)?
    } else {
        let Value::Object(t) = this else {
            return Err(vm.type_error("RegExp constructor called on a non-object"));
        };
        vm.heap
            .define(t, vm.atoms.last_index, Value::Number(0.0), LAST_INDEX_FLAGS)?;
        t
    };
    rooted(vm, &[Value::Object(o), pattern, flags], |vm| {
        let existing = match pattern {
            Value::Object(po) => vm.re_data(po),
            _ => None,
        };
        let (p, f) = if let Some((prog, src)) = existing {
            let f = if flags.is_undefined() {
                vm.new_str(&prog.flags.text())?
            } else {
                flags
            };
            (Value::String(src), f)
        } else if pattern_is_regexp {
            let p = vm.get_value(pattern, Key::Atom(vm.atoms.source))?;
            vm.temp_roots.push(p);
            let f = if flags.is_undefined() {
                vm.get_value(pattern, Key::Atom(vm.atoms.flags))?
            } else {
                flags
            };
            (p, f)
        } else {
            (pattern, flags)
        };
        rooted(vm, &[p, f], |vm| {
            if construct {
                vm.proto_from_nt_for(o, nt, vm.realm.regexp_proto)?;
            }
            vm.regexp_initialize(o, p, f)
        })?;
        Ok(Value::Object(o))
    })
}

fn regexp_compile(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.this_regexp(this)?;
    let (pattern, flags) = (vm.arg(args, 0), vm.arg(args, 1));
    rooted(vm, &[pattern, flags], |vm| {
        let existing = match pattern {
            Value::Object(po) => vm.re_data(po),
            _ => None,
        };
        let (p, f) = if let Some((prog, src)) = existing {
            if !flags.is_undefined() {
                return Err(vm.type_error("flags must be undefined when the pattern is a RegExp"));
            }
            (Value::String(src), vm.new_str(&prog.flags.text())?)
        } else {
            (pattern, flags)
        };
        rooted(vm, &[p, f], |vm| vm.regexp_initialize(o, p, f))?;
        Ok(Value::Object(o))
    })
}

// ---- exec, test, toString -----------------------------------------------------------------

fn regexp_exec(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let r = vm.this_regexp(this)?;
    let s = vm.to_string(vm.arg(args, 0))?;
    rooted(vm, &[Value::Object(r), Value::String(s)], |vm| vm.builtin_exec(r, s))
}

fn regexp_test(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let r = vm.this_object(this)?;
    let s = vm.to_string(vm.arg(args, 0))?;
    rooted(vm, &[Value::Object(r), Value::String(s)], |vm| {
        let m = vm.regexp_exec_generic(r, s)?;
        Ok(Value::Bool(!matches!(m, Value::Null)))
    })
}

fn regexp_to_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let r = vm.this_object(this)?;
    rooted(vm, &[this], |vm| {
        let src = vm.get_obj(r, Key::Atom(vm.atoms.source), this)?;
        let sh = vm.to_string(src)?;
        let src_text = vm.heap.flat(sh)?;
        let fl = vm.get_obj(r, Key::Atom(vm.atoms.flags), this)?;
        let fh = vm.to_string(fl)?;
        let fl_text = vm.heap.flat(fh)?;
        let mut out: Vec<u16> = vec![b'/' as u16];
        out.extend(src_text.units());
        out.push(b'/' as u16);
        out.extend(fl_text.units());
        check_units(vm, out.len())?;
        vm.re_str(Chars::from_vec(out))
    })
}

// ---- the accessors ---------------------------------------------------------------------------

fn flag_value(vm: &mut Vm, this: Value, pick: fn(&Flags) -> bool) -> R<Value> {
    let Value::Object(o) = this else {
        return Err(vm.type_error("RegExp.prototype flag getter called on a non-object"));
    };
    if let Some((prog, _)) = vm.re_data(o) {
        return Ok(Value::Bool(pick(&prog.flags)));
    }
    if o == vm.realm.regexp_proto {
        return Ok(Value::Undefined);
    }
    Err(vm.type_error("RegExp.prototype flag getter called on an incompatible receiver"))
}

macro_rules! flag_getter {
    ($name:ident, $field:ident) => {
        fn $name(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
            flag_value(vm, this, |f| f.$field)
        }
    };
}

flag_getter!(get_has_indices, has_indices);
flag_getter!(get_global, global);
flag_getter!(get_ignore_case, ignore_case);
flag_getter!(get_multiline, multiline);
flag_getter!(get_dot_all, dot_all);
flag_getter!(get_unicode, unicode);
flag_getter!(get_unicode_sets, unicode_sets);
flag_getter!(get_sticky, sticky);

fn get_flags(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let r = vm.this_object(this)?;
    rooted(vm, &[this], |vm| {
        let mut out = String::new();
        for (name, ch) in [
            ("hasIndices", 'd'),
            ("global", 'g'),
            ("ignoreCase", 'i'),
            ("multiline", 'm'),
            ("dotAll", 's'),
            ("unicode", 'u'),
            ("unicodeSets", 'v'),
            ("sticky", 'y'),
        ] {
            let v = vm.get_named(r, name)?;
            if vm.to_boolean(v) {
                out.push(ch);
            }
        }
        vm.new_str(&out)
    })
}

/// `EscapeRegExpPattern`: source text that reads back as the same pattern between slashes.
fn escape_source(src: &Chars) -> Vec<u16> {
    if src.is_empty() {
        return "(?:)".encode_utf16().collect();
    }
    let mut out: Vec<u16> = Vec::with_capacity(src.len());
    let (mut in_class, mut escaped) = (false, false);
    for u in src.units() {
        if escaped {
            escaped = false;
            // A backslash and a line terminator is that character: write it as an escape.
            match u {
                0x0A => out.push(b'n' as u16),
                0x0D => out.push(b'r' as u16),
                0x2028 => out.extend("u2028".encode_utf16()),
                0x2029 => out.extend("u2029".encode_utf16()),
                _ => out.push(u),
            }
            continue;
        }
        match u {
            0x5C => {
                escaped = true;
                out.push(u);
            }
            0x5B => {
                in_class = true;
                out.push(u);
            }
            0x5D => {
                in_class = false;
                out.push(u);
            }
            0x2F if !in_class => out.extend("\\/".encode_utf16()),
            0x0A => out.extend("\\n".encode_utf16()),
            0x0D => out.extend("\\r".encode_utf16()),
            0x2028 => out.extend("\\u2028".encode_utf16()),
            0x2029 => out.extend("\\u2029".encode_utf16()),
            _ => out.push(u),
        }
    }
    out
}

fn get_source(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let Value::Object(o) = this else {
        return Err(vm.type_error("RegExp.prototype.source getter called on a non-object"));
    };
    if let Some((_, src)) = vm.re_data(o) {
        let c = vm.heap.flat(src)?;
        let units = escape_source(&c);
        check_units(vm, units.len())?;
        return vm.re_str(Chars::from_vec(units));
    }
    if o == vm.realm.regexp_proto {
        return vm.new_str("(?:)");
    }
    Err(vm.type_error("RegExp.prototype.source getter called on an incompatible receiver"))
}

fn species_getter(_: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(this)
}

/// `RegExp.escape(string)`: the string as text a pattern can contain literally.
fn regexp_escape(vm: &mut Vm, _this: Value, args: Argv, _: bool) -> R<Value> {
    let Value::String(s) = vm.arg(args, 0) else {
        return Err(vm.type_error("RegExp.escape requires a string"));
    };
    let chars = vm.heap.flat(s)?;
    vm.heap.budget.charge(Budget::copy_fuel(chars.len() as u64))?;
    let units: Vec<u16> = chars.units().collect();
    let mut out: Vec<u16> = Vec::with_capacity(units.len());
    let hex = |out: &mut Vec<u16>, prefix: char, v: u32, width: usize| {
        out.push(b'\\' as u16);
        out.push(prefix as u16);
        for shift in (0..width).rev() {
            out.push(char::from_digit((v >> (4 * shift)) & 0xF, 16).expect("a hex digit") as u16);
        }
    };
    let mut i = 0;
    while i < units.len() {
        let mut c = u32::from(units[i]);
        i += 1;
        // A surrogate pair is one code point; a lone surrogate stays a surrogate.
        if (0xD800..0xDC00).contains(&c) && i < units.len() && (0xDC00..0xE000).contains(&u32::from(units[i])) {
            c = 0x10000 + ((c - 0xD800) << 10) + (u32::from(units[i]) - 0xDC00);
            i += 1;
        }
        let first = out.is_empty();
        let ch = char::from_u32(c);
        match ch {
            // The first character cannot be a digit or a letter, or an earlier escape such as
            // `\1` or `\k` could join it into something else.
            Some(a) if first && a.is_ascii_alphanumeric() => hex(&mut out, 'x', c, 2),
            Some('^' | '$' | '\\' | '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '/') => {
                out.push(b'\\' as u16);
                out.push(c as u16);
            }
            Some(a @ ('\t' | '\n' | '\u{B}' | '\u{C}' | '\r')) => {
                out.push(b'\\' as u16);
                out.push(match a {
                    '\t' => b't',
                    '\n' => b'n',
                    '\u{B}' => b'v',
                    '\u{C}' => b'f',
                    _ => b'r',
                } as u16);
            }
            Some(a) if ",-=<>#&!%:;@~'`\"".contains(a) || crate::regexp::charset::is_space(c) => {
                if c <= 0xFF {
                    hex(&mut out, 'x', c, 2);
                } else {
                    hex(&mut out, 'u', c, 4);
                }
            }
            // A lone surrogate.
            None => hex(&mut out, 'u', c, 4),
            Some(_) => {
                let mut buf = [0u16; 2];
                out.extend_from_slice(char::from_u32(c).expect("a scalar value").encode_utf16(&mut buf));
            }
        }
    }
    vm.re_str(Chars::from_vec(out))
}

// ---- @@match, @@matchAll, @@search ----------------------------------------------------------

fn regexp_match(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let rx = vm.this_object(this)?;
    let s = vm.to_string(vm.arg(args, 0))?;
    rooted(vm, &[this, Value::String(s)], |vm| {
        let (_, global, unicode) = vm.re_flags_of(rx)?;
        if !global {
            return vm.regexp_exec_generic(rx, s);
        }
        vm.set_last_index(rx, 0.0)?;
        let mut found: Vec<Value> = Vec::new();
        loop {
            let result = vm.regexp_exec_generic(rx, s)?;
            let Value::Object(ro) = result else {
                if found.is_empty() {
                    return Ok(Value::Null);
                }
                let a = vm.new_array(found)?;
                return Ok(Value::Object(a));
            };
            let keep = vm.temp_roots.len();
            vm.temp_roots.push(result);
            let m0 = vm.get_obj(ro, Key::Index(0), result)?;
            let ms = vm.to_string(m0)?;
            vm.temp_roots.truncate(keep);
            found.push(Value::String(ms));
            vm.temp_roots.push(Value::String(ms));
            if vm.heap.flat(ms)?.is_empty() {
                let li = vm.get_last_index(rx)?;
                let this_index = to_length(vm, li)?;
                let c = vm.heap.flat(s)?;
                vm.set_last_index(rx, advance(&c, this_index, unicode))?;
            }
        }
    })
}

fn regexp_search(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let rx = vm.this_object(this)?;
    let s = vm.to_string(vm.arg(args, 0))?;
    rooted(vm, &[this, Value::String(s)], |vm| {
        let previous = vm.get_last_index(rx)?;
        vm.temp_roots.push(previous);
        if !vm.same_value(previous, Value::Number(0.0))? {
            vm.set_last_index(rx, 0.0)?;
        }
        let result = vm.regexp_exec_generic(rx, s)?;
        vm.temp_roots.push(result);
        let current = vm.get_last_index(rx)?;
        if !vm.same_value(current, previous)? {
            vm.put_value(Value::Object(rx), Key::Atom(vm.atoms.last_index), previous, true)?;
        }
        match result {
            Value::Object(ro) => vm.get_obj(ro, Key::Atom(vm.atoms.index), result),
            _ => Ok(Value::Number(-1.0)),
        }
    })
}

fn regexp_match_all(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let r = vm.this_object(this)?;
    let s = vm.to_string(vm.arg(args, 0))?;
    rooted(vm, &[this, Value::String(s)], |vm| {
        let c = vm.species_ctor(r)?;
        vm.temp_roots.push(c);
        let (flags_text, global, unicode) = vm.re_flags_of(r)?;
        let flags_v = vm.new_str(&flags_text)?;
        vm.temp_roots.push(flags_v);
        let matcher = vm.construct_value(c, &[this, flags_v])?;
        vm.temp_roots.push(matcher);
        let li = vm.get_last_index(r)?;
        let last_index = to_length(vm, li)?;
        let Value::Object(mo) = matcher else {
            return Err(vm.type_error("RegExp species constructor did not return an object"));
        };
        vm.set_last_index(mo, last_index)?;
        let it = vm.heap.new_object_of(
            Some(vm.realm.regexp_iter_proto),
            Class::ReIter(Box::new(ReIter {
                matcher,
                string: Value::String(s),
                global,
                unicode,
                done: false,
            })),
        )?;
        Ok(Value::Object(it))
    })
}

fn re_iter_next(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let Value::Object(it) = this else {
        return Err(vm.type_error("not a RegExp String Iterator"));
    };
    let (matcher, string, global, unicode, done) = match vm.heap.class(it) {
        Class::ReIter(r) => (r.matcher, r.string, r.global, r.unicode, r.done),
        _ => return Err(vm.type_error("not a RegExp String Iterator")),
    };
    if done {
        return vm.iter_result(Value::Undefined, true);
    }
    let finish = |vm: &mut Vm| {
        if let Class::ReIter(r) = vm.heap.class_mut(it) {
            r.done = true;
        }
    };
    let (Value::Object(rx), Value::String(s)) = (matcher, string) else {
        unreachable!()
    };
    rooted(vm, &[this], |vm| {
        let m = match vm.regexp_exec_generic(rx, s) {
            Ok(m) => m,
            Err(e) => {
                finish(vm);
                return Err(e);
            }
        };
        let Value::Object(mo) = m else {
            finish(vm);
            return vm.iter_result(Value::Undefined, true);
        };
        if !global {
            finish(vm);
            return vm.iter_result(m, false);
        }
        vm.temp_roots.push(m);
        let m0 = vm.get_obj(mo, Key::Index(0), m)?;
        let ms = vm.to_string(m0)?;
        if vm.heap.flat(ms)?.is_empty() {
            let li = vm.get_last_index(rx)?;
            let this_index = to_length(vm, li)?;
            let c = vm.heap.flat(s)?;
            vm.set_last_index(rx, advance(&c, this_index, unicode))?;
        }
        vm.iter_result(m, false)
    })
}

// ---- @@replace --------------------------------------------------------------------------------

/// `GetSubstitution`: expand a replacement template for a match of `matched` at `position`.
#[allow(clippy::too_many_arguments)]
fn get_substitution(
    vm: &mut Vm,
    matched: &Chars,
    s: &Chars,
    position: usize,
    captures: &[Value],
    named: Value,
    template: &Chars,
) -> R<Vec<u16>> {
    let mut out: Vec<u16> = Vec::with_capacity(template.len());
    let t: Vec<u16> = template.units().collect();
    let m = captures.len();
    let mut i = 0;
    while i < t.len() {
        if t[i] != b'$' as u16 || i + 1 >= t.len() {
            out.push(t[i]);
            i += 1;
            continue;
        }
        let c = t[i + 1];
        match c {
            0x24 => {
                out.push(0x24);
                i += 2;
            }
            0x26 => {
                out.extend(matched.units());
                i += 2;
            }
            0x60 => {
                out.extend(s.units().take(position));
                i += 2;
            }
            0x27 => {
                let tail = (position + matched.len()).min(s.len());
                out.extend(s.units().skip(tail));
                i += 2;
            }
            0x30..=0x39 => {
                let d1 = (c - 0x30) as usize;
                let two = i + 2 < t.len() && (0x30..=0x39).contains(&t[i + 2]);
                let mut digits = 1;
                let mut index = d1;
                if two {
                    let n2 = d1 * 10 + (t[i + 2] - 0x30) as usize;
                    if n2 <= m {
                        digits = 2;
                        index = n2;
                    } else if n2 == 0 {
                        digits = 2;
                        index = 0;
                    }
                }
                if (1..=m).contains(&index) {
                    match captures[index - 1] {
                        Value::Undefined => {}
                        Value::String(h) => out.extend(vm.heap.flat(h)?.units()),
                        _ => {}
                    }
                } else {
                    out.extend_from_slice(&t[i..i + 1 + digits]);
                }
                i += 1 + digits;
            }
            0x3C => {
                if named.is_undefined() {
                    out.extend_from_slice(&t[i..i + 2]);
                    i += 2;
                    continue;
                }
                let Some(close) = t[i + 2..].iter().position(|&u| u == b'>' as u16) else {
                    out.extend_from_slice(&t[i..i + 2]);
                    i += 2;
                    continue;
                };
                let name = Chars::from_units(&t[i + 2..i + 2 + close]);
                let nv = vm.re_str(name)?;
                let key = vm.to_key(nv)?;
                let cap = vm.get_value(named, key)?;
                if !cap.is_undefined() {
                    let h = vm.to_string(cap)?;
                    out.extend(vm.heap.flat(h)?.units());
                }
                i += 3 + close;
            }
            _ => {
                out.push(t[i]);
                i += 1;
            }
        }
        check_units(vm, out.len())?;
    }
    Ok(out)
}

fn regexp_replace(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let rx = vm.this_object(this)?;
    let s = vm.to_string(vm.arg(args, 0))?;
    let mut replace_value = vm.arg(args, 1);
    rooted(vm, &[this, Value::String(s), replace_value], |vm| {
        let functional = vm.is_callable(replace_value);
        if !functional {
            let h = vm.to_string(replace_value)?;
            replace_value = Value::String(h);
            vm.temp_roots.push(replace_value);
        }
        let (_, global, unicode) = vm.re_flags_of(rx)?;
        if global {
            vm.set_last_index(rx, 0.0)?;
        }
        let mut results: Vec<Value> = Vec::new();
        let slot = vm.temp_roots.len();
        loop {
            let result = vm.regexp_exec_generic(rx, s)?;
            let Value::Object(ro) = result else { break };
            results.push(result);
            vm.temp_roots.push(result);
            if !global {
                break;
            }
            let m0 = vm.get_obj(ro, Key::Index(0), result)?;
            let ms = vm.to_string(m0)?;
            if vm.heap.flat(ms)?.is_empty() {
                let li = vm.get_last_index(rx)?;
                let this_index = to_length(vm, li)?;
                let c = vm.heap.flat(s)?;
                vm.set_last_index(rx, advance(&c, this_index, unicode))?;
            }
        }
        let _ = slot;
        let chars = vm.heap.flat(s)?;
        let len_s = chars.len();
        let mut out: Vec<u16> = Vec::new();
        let mut next_source = 0usize;
        for result in results {
            let Value::Object(ro) = result else { continue };
            let len_v = vm.get_obj(ro, Key::Atom(vm.atoms.length), result)?;
            let n_caps = (to_length(vm, len_v)? - 1.0).max(0.0) as usize;
            let m0 = vm.get_obj(ro, Key::Index(0), result)?;
            let matched_h = vm.to_string(m0)?;
            vm.temp_roots.push(Value::String(matched_h));
            let matched = vm.heap.flat(matched_h)?;
            let pos_v = vm.get_obj(ro, Key::Atom(vm.atoms.index), result)?;
            let position = to_integer(vm, pos_v)?.clamp(0.0, len_s as f64) as usize;
            let mut captures: Vec<Value> = Vec::new();
            let caps_mark = vm.temp_roots.len();
            for n in 1..=n_caps {
                let key = if n <= u32::MAX as usize {
                    Key::Index(n as u32)
                } else {
                    break;
                };
                let mut cap = vm.get_obj(ro, key, result)?;
                if !cap.is_undefined() {
                    cap = Value::String(vm.to_string(cap)?);
                }
                vm.temp_roots.push(cap);
                captures.push(cap);
            }
            let mut named = vm.get_obj(ro, Key::Atom(vm.atoms.groups), result)?;
            vm.temp_roots.push(named);
            let replacement: Vec<u16> = if functional {
                let mut call_args: Vec<Value> = vec![Value::String(matched_h)];
                call_args.extend(captures.iter().copied());
                call_args.push(Value::Number(position as f64));
                call_args.push(Value::String(s));
                if !named.is_undefined() {
                    call_args.push(named);
                }
                let r = vm.call_value(replace_value, Value::Undefined, &call_args)?;
                let rh = vm.to_string(r)?;
                vm.heap.flat(rh)?.units().collect()
            } else {
                if !named.is_undefined() {
                    named = Value::Object(vm.to_object(named)?);
                    vm.temp_roots.push(named);
                }
                let Value::String(th) = replace_value else {
                    unreachable!()
                };
                let template = vm.heap.flat(th)?;
                get_substitution(vm, &matched, &chars, position, &captures, named, &template)?
            };
            if position >= next_source {
                out.extend(chars.units().skip(next_source).take(position - next_source));
                out.extend(replacement);
                next_source = position + matched.len();
                check_units(vm, out.len())?;
            }
            vm.temp_roots.truncate(caps_mark);
        }
        if next_source < len_s {
            out.extend(chars.units().skip(next_source));
        }
        check_units(vm, out.len())?;
        vm.re_str(Chars::from_vec(out))
    })
}

// ---- @@split ---------------------------------------------------------------------------------

fn regexp_split(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let rx = vm.this_object(this)?;
    let s = vm.to_string(vm.arg(args, 0))?;
    let limit = vm.arg(args, 1);
    rooted(vm, &[this, Value::String(s), limit], |vm| {
        let c = vm.species_ctor(rx)?;
        vm.temp_roots.push(c);
        let (flags_text, _, unicode) = vm.re_flags_of(rx)?;
        let new_flags = if flags_text.contains('y') {
            flags_text
        } else {
            format!("{flags_text}y")
        };
        let nf = vm.new_str(&new_flags)?;
        vm.temp_roots.push(nf);
        let splitter_v = vm.construct_value(c, &[this, nf])?;
        vm.temp_roots.push(splitter_v);
        let Value::Object(splitter) = splitter_v else {
            return Err(vm.type_error("RegExp species constructor did not return an object"));
        };
        let lim: u32 = if limit.is_undefined() {
            u32::MAX
        } else {
            let n = vm.to_number(limit)?;
            super::ops::to_uint32(n)
        };
        if lim == 0 {
            return Ok(Value::Object(vm.new_array(Vec::new())?));
        }
        let chars = vm.heap.flat(s)?;
        let size = chars.len();
        if size == 0 {
            let z = vm.regexp_exec_generic(splitter, s)?;
            let parts = if matches!(z, Value::Null) {
                vec![Value::String(s)]
            } else {
                Vec::new()
            };
            return Ok(Value::Object(vm.new_array(parts)?));
        }
        let mut parts: Vec<Value> = Vec::new();
        let (mut p, mut q) = (0usize, 0usize);
        let mark = vm.temp_roots.len();
        while q < size {
            vm.set_last_index(splitter, q as f64)?;
            let z = vm.regexp_exec_generic(splitter, s)?;
            let Value::Object(zo) = z else {
                q = advance(&chars, q as f64, unicode) as usize;
                continue;
            };
            vm.temp_roots.push(z);
            let li = vm.get_last_index(splitter)?;
            let e = (to_length(vm, li)? as usize).min(size);
            if e == p {
                q = advance(&chars, q as f64, unicode) as usize;
                continue;
            }
            let t = vm.re_str(chars.slice(p, q))?;
            vm.temp_roots.push(t);
            parts.push(t);
            if parts.len() as u32 == lim {
                return Ok(Value::Object(vm.new_array(parts)?));
            }
            p = e;
            let len_v = vm.get_obj(zo, Key::Atom(vm.atoms.length), z)?;
            let n_caps = (to_length(vm, len_v)? - 1.0).max(0.0) as usize;
            for i in 1..=n_caps {
                let v = vm.get_obj(zo, Key::Index(i as u32), z)?;
                vm.temp_roots.push(v);
                parts.push(v);
                if parts.len() as u32 == lim {
                    return Ok(Value::Object(vm.new_array(parts)?));
                }
            }
            q = p;
            let _ = mark;
        }
        let t = vm.re_str(chars.slice(p, size))?;
        parts.push(t);
        Ok(Value::Object(vm.new_array(parts)?))
    })
}

impl Vm {
    pub(super) fn install_regexp(&mut self) -> R<()> {
        let proto = self.realm.regexp_proto;
        let w = self.realm.sym;
        let ctor = self.constructor("RegExp", 2, regexp_ctor, proto)?;
        self.mark_lazy(ctor);
        self.realm.regexp_ctor = Value::Object(ctor);
        self.getter(ctor, Key::Atom(w.species), "[Symbol.species]", species_getter)?;
        self.method(ctor, "escape", 1, regexp_escape)?;
        let exec = self.method(proto, "exec", 1, regexp_exec)?;
        self.realm.regexp_exec = Value::Object(exec);
        for (name, len, f) in [
            ("test", 1, regexp_test as NativeFn),
            ("toString", 0, regexp_to_string),
            ("compile", 2, regexp_compile),
        ] {
            self.method(proto, name, len, f)?;
        }
        for (name, f) in [
            ("dotAll", get_dot_all as NativeFn),
            ("flags", get_flags),
            ("global", get_global),
            ("hasIndices", get_has_indices),
            ("ignoreCase", get_ignore_case),
            ("multiline", get_multiline),
            ("source", get_source),
            ("sticky", get_sticky),
            ("unicode", get_unicode),
            ("unicodeSets", get_unicode_sets),
        ] {
            let key = self.heap.intern_permanent(name)?;
            self.getter(proto, Key::Atom(key), name, f)?;
        }
        for (name, len, key, f) in [
            ("[Symbol.match]", 1, w.match_, regexp_match as NativeFn),
            ("[Symbol.matchAll]", 1, w.match_all, regexp_match_all),
            ("[Symbol.replace]", 2, w.replace, regexp_replace),
            ("[Symbol.search]", 1, w.search, regexp_search),
            ("[Symbol.split]", 2, w.split, regexp_split),
        ] {
            let m = self.native(name, len, f, false)?;
            self.heap.define(proto, key, Value::Object(m), super::realm::HIDDEN)?;
        }
        let ip = self.realm.regexp_iter_proto;
        self.method(ip, "next", 0, re_iter_next)?;
        let tag = self.new_str("RegExp String Iterator")?;
        self.heap.define(ip, w.to_string_tag, tag, CONFIG)?;
        Ok(())
    }
}
