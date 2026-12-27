//! `RegExp`: the constructor, `exec`, the accessors, the string-protocol methods
//! (`@@match`, `@@matchAll`, `@@replace`, `@@search`, `@@split`) and the `matchAll` iterator.
//!
//! The matching itself is `crate::regexp`. This file is the object model around it: the
//! observable property reads and writes the specification lays down (`lastIndex`, `exec`,
//! `flags`, the result's `index` and `length`), kept in the order the specification gives them.
//! Anything a native holds across a call that can run script (a `lastIndex` coercion, a user
//! `exec`, a replacement function) is rooted for the call.

use super::array::{list_push, new_list, to_integer, to_length, with_external};
use super::code::Code;
use super::props::PROP_BYTES;
use super::string::{code_point_at_index, Text};
use super::{Argv, Ex, Key, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::budget::{Budget, Trap};
use crate::chars::Chars;
use crate::regexp::{self, Flags, UNSET};
use crate::shape::PropFlags;
use crate::value::{list, Class, Obj, ReData, ReIter, ReOrigin, Str, Value, OBJ_BASE, RE_BYTES, SLOT_BYTES, STR_BASE};
use std::rc::Rc;

/// `lastIndex` is writable and nothing else.
const LAST_INDEX_FLAGS: PropFlags = PropFlags(PropFlags::WRITABLE);
const CONFIG: PropFlags = PropFlags(PropFlags::CONFIGURABLE);

/// The most groups a match hands to a replacement function, each as an argument.
const MAX_ARGS: usize = 65536;
/// From so many groups on, what `exec` keeps of a match while it makes the result counts: two slots of 4 bytes and
/// two values for each.
const MANY_GROUPS: u64 = 400;
const GROUP_BYTES: u64 = 40;

/// What the start and the end of a group take for the `d` flag: an array of the two, and its place among them.
fn pair_bytes() -> u64 {
    OBJ_BASE + list(2, SLOT_BYTES) + SLOT_BYTES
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

    /// The units `start..end` of `c`, whose string is rooted, as a new string. A collection can run.
    pub(super) fn piece(&mut self, c: &Chars, start: usize, end: usize) -> R<Value> {
        let piece = c.slice(start, end);
        self.heap.budget.charge(Budget::copy_fuel(piece.len() as u64))?;
        Ok(Value::String(self.new_str_in_room(piece)?))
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
    fn regexp_initialize(&mut self, o: Handle<Obj>, pattern: Value, flags: Value, origin: ReOrigin) -> R<()> {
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
        let (pc, fc) = rooted(self, &[Value::String(p), Value::String(f)], |vm| {
            let pc = vm.flat_in_room(p)?;
            let fc = vm.flat_in_room(f)?;
            // The copies below, one of the pattern as UTF-16 and one for the message of an error.
            vm.make_room(4 * pc.len() as u64);
            Ok((pc, fc))
        })?;
        self.heap.budget.check_fits(4 * pc.len() as u64)?;
        self.heap.budget.charge(1 + Budget::copy_fuel(pc.len() as u64))?;
        let punits: Vec<u16> = pc.units().collect();
        // There are eight flags, and each may be there once.
        let flags = (fc.len() <= 8).then(|| Flags::parse(&fc.to_units()));
        let Some(fl) = flags.flatten() else {
            return Err(self.syntax_error("Invalid regular expression flags"));
        };
        let meter = self.open_meter();
        let mut compiled = regexp::compile_metered(&punits, fl, &meter);
        let mut closed = self.heap.budget.close_meter(&meter);
        if closed == Err(Trap::OutOfMemory) && self.with_root(Value::String(p), |vm| Ok(vm.collect_for_retry()))? {
            // The garbage was in the way (see `Vm::make_room`). Nobody can tell before how much a pattern needs.
            let meter = self.open_meter();
            compiled = regexp::compile_metered(&punits, fl, &meter);
            closed = self.heap.budget.close_meter(&meter);
        }
        closed?;
        let prog = match compiled {
            Ok(p) => p,
            Err(regexp::Error::Syntax(m)) => {
                let src = pc.excerpt();
                return Err(self.syntax_error(&format!("Invalid regular expression: /{src}/: {m}")));
            }
            Err(regexp::Error::Unsupported(w)) => return Err(Ex::Unsupported(w)),
            Err(regexp::Error::Stopped(Trap::TooDeep)) => {
                return Err(self.range_error("Maximum call stack size exceeded"))
            }
            Err(regexp::Error::Stopped(t)) => return Err(Ex::Trap(t)),
        };
        let bytes = RE_BYTES + prog.mem_bytes();
        let old = match self.heap.class(o) {
            Class::RegExp(r) => r.bytes(),
            _ => 0,
        };
        if bytes > old {
            self.room_beside(Value::String(p), bytes - old);
            self.heap.alloc_charge(bytes - old)?;
        } else {
            self.heap.budget.release(old - bytes);
        }
        *self.heap.class_mut(o) = Class::RegExp(Box::new(ReData {
            prog: Rc::new(prog),
            source: p,
            origin,
        }));
        self.set_last_index(o, 0.0)
    }

    /// A new `RegExp` for a literal in a program: the object only, around the program the
    /// compiler built when it read the script. Nothing is parsed or compiled here, so a literal
    /// inside a loop costs one object per evaluation, as in QuickJS.
    pub(super) fn regexp_from_literal(&mut self, code: &Code, site: u32, pattern: u32) -> R<Value> {
        self.make_room(OBJ_BASE + STR_BASE + code.strs[pattern as usize].mem_size());
        let o = self.regexp_alloc(self.realm.regexp_proto)?;
        let src = self.re_str(code.strs[pattern as usize].clone())?;
        let Value::String(source) = src else {
            unreachable!("re_str makes a string")
        };
        // The program is counted with the code.
        self.heap.alloc_charge(RE_BYTES)?;
        *self.heap.class_mut(o) = Class::RegExp(Box::new(ReData {
            prog: code.regexps[site as usize].clone(),
            source,
            origin: ReOrigin::Literal(self.heap.units.place(code.unit, 0)),
        }));
        Ok(Value::Object(o))
    }

    /// `RegExpCreate(pattern, flags)`, as `String.prototype.match` and its kin need it.
    pub(super) fn regexp_create(&mut self, pattern: Value, flags: Value) -> R<Handle<Obj>> {
        let o = self.regexp_alloc(self.realm.regexp_proto)?;
        rooted(self, &[Value::Object(o), pattern, flags], |vm| {
            vm.regexp_initialize(o, pattern, flags, ReOrigin::Own)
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

    fn is_of_subclass(&self, o: Handle<Obj>) -> bool {
        matches!(self.heap.class(o), Class::RegExp(r) if r.origin == ReOrigin::Subclass)
    }

    // ---- exec ------------------------------------------------------------------------------

    /// `RegExpBuiltinExec(r, s)`: `r` is a RegExp object and both are kept alive by the caller.
    fn builtin_exec(&mut self, r: Handle<Obj>, s: Handle<Str>) -> R<Value> {
        let li = self.get_last_index(r)?;
        // This can run a script, which can `compile` the object anew.
        let last_index = to_length(self, li)?;
        let (prog, _) = self.re_data(r).expect("a RegExp object");
        let (global, sticky) = (prog.flags.global, prog.flags.sticky);
        let chars = self.flat_in_room(s)?;
        let start = if global || sticky { last_index } else { 0.0 };
        if start > chars.len() as f64 {
            if global || sticky {
                self.set_last_index(r, 0.0)?;
            }
            return Ok(Value::Null);
        }
        let find = |vm: &mut Vm| regexp::find(&prog, &chars, start as usize, sticky, &mut vm.heap.budget);
        let caps = match find(self) {
            // The stack of the matcher took the room that garbage was in (see `Vm::make_room`).
            Err(Trap::OutOfMemory) if self.collect_for_retry() => find(self)?,
            r => r?,
        };
        let Some(caps) = caps else {
            if global || sticky {
                self.set_last_index(r, 0.0)?;
            }
            return Ok(Value::Null);
        };
        if global || sticky {
            self.set_last_index(r, caps[1] as f64)?;
        }
        let own = !self.is_of_subclass(r);
        self.note_match(own, s, &caps);
        // The groups can overlap, so they can be much longer than the text together.
        let units = caps
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|c| c[0] != UNSET && c[1] != UNSET);
        let texts = units.map(|c| Chars::most_mem_size(c[1].saturating_sub(c[0]) as usize, chars.is_wide()));
        let texts: u64 = texts.sum();
        // It keeps the slots and the values of the groups meanwhile.
        let groups = u64::from(prog.ncap);
        let held = if groups < MANY_GROUPS { 0 } else { groups * GROUP_BYTES };
        let mut made = groups * (STR_BASE + SLOT_BYTES);
        if prog.flags.has_indices && prog.names.is_empty() {
            made += groups * pair_bytes();
        }
        self.make_room(texts + 2 * held + made);
        with_external(self, held, |vm| vm.match_result(&prog, &caps, &chars, s))
    }

    /// The array `exec` returns: the match and its groups, with `index`, `input`, `groups` and,
    /// for `/d`, `indices`.
    fn match_result(&mut self, prog: &regexp::Program, caps: &[u32], chars: &Chars, s: Handle<Str>) -> R<Value> {
        // The arrays are held by nothing else while a group's name is made.
        let mark = self.temp_roots.len();
        let r = self.match_arrays(prog, caps, chars, s);
        self.temp_roots.truncate(mark);
        r
    }

    fn match_arrays(&mut self, prog: &regexp::Program, caps: &[u32], chars: &Chars, s: Handle<Str>) -> R<Value> {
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
        self.temp_roots.push(Value::Object(arr));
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
            if !prog.names.is_empty() {
                // `exec` left this to here, as the names take room as well.
                self.make_room((n as u64 + 1) * pair_bytes());
            }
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
            self.temp_roots.push(Value::Object(ia));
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

    /// The `groups` object: `undefined` when the pattern has no named group. It stays in `temp_roots`, and
    /// the values must be rooted.
    fn named_groups(&mut self, prog: &regexp::Program, values: &[Value]) -> R<Value> {
        if prog.names.is_empty() {
            return Ok(Value::Undefined);
        }
        let g = self.heap.new_object(None)?;
        self.temp_roots.push(Value::Object(g));
        for (name, idx) in &prog.names {
            // Not part of what `exec` asks for: the shapes are there already if another match is alive.
            self.last_room(PROP_BYTES);
            let k = self.new_str(name)?;
            // Nothing runs before `g` keeps the name.
            let key = self.to_key_once(k)?;
            // A name used by several groups (in different alternatives) gets one property, at
            // the first group's place, holding the value of whichever group took part.
            if let Key::Atom(a) = key {
                if self.heap.get_own(g, a).is_some_and(|(v, _)| !v.is_undefined()) {
                    continue;
                }
            }
            self.define_data(g, key, values[*idx as usize], PropFlags::DEFAULT)?;
        }
        Ok(Value::Object(g))
    }

    /// `RegExpExec(r, s)`: the user's `exec` if there is one, else the built-in.
    fn regexp_exec_generic(&mut self, r: Handle<Obj>, s: Handle<Str>) -> R<Value> {
        self.regexp_exec_noting(r, s, &mut false)
    }

    /// `regexp_exec_generic`, which sets `foreign` when the result comes from a user's `exec`: reading that
    /// one can run script.
    fn regexp_exec_noting(&mut self, r: Handle<Obj>, s: Handle<Str>, foreign: &mut bool) -> R<Value> {
        let exec = self.get_obj(r, Key::Atom(self.atoms.exec), Value::Object(r))?;
        if self.is_callable(exec) {
            let intrinsic = matches!((exec, self.realm.regexp_exec), (Value::Object(a), Value::Object(b)) if a == b);
            if intrinsic && self.re_data(r).is_some() {
                return self.builtin_exec(r, s);
            }
            *foreign = true;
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

    /// The `flags` property as a string, which is a root until the caller's scope ends, and which of the
    /// flags that decide something are in it.
    fn re_flags_of(&mut self, rx: Handle<Obj>) -> R<FlagText> {
        let f = self.get_obj(rx, Key::Atom(self.atoms.flags), Value::Object(rx))?;
        let string = self.to_string(f)?;
        self.temp_roots.push(Value::String(string));
        let text = self.flat_in_room(string)?;
        self.heap.budget.charge(Budget::copy_fuel(text.len() as u64))?;
        let has = |flag: u8| text.units().any(|u| u == flag as u16);
        Ok(FlagText {
            string,
            global: has(b'g'),
            unicode: has(b'u') || has(b'v'),
            sticky: has(b'y'),
        })
    }

    fn species_ctor(&mut self, rx: Handle<Obj>) -> R<Value> {
        let default = self.realm.regexp_ctor;
        self.species_constructor(rx, default)
    }
}

struct FlagText {
    string: Handle<Str>,
    global: bool,
    /// `u` or `v`.
    unicode: bool,
    sticky: bool,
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
    let nt = vm.take_new_target(construct);
    let origin = match (nt, vm.realm.regexp_ctor) {
        (Value::Object(a), Value::Object(b)) if a != b => ReOrigin::Subclass,
        _ => ReOrigin::Own,
    };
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
            vm.regexp_initialize(o, p, f, origin)
        })?;
        Ok(Value::Object(o))
    })
}

fn regexp_compile(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.this_regexp(this)?;
    if vm.is_of_subclass(o) {
        return Err(vm.type_error("RegExp.prototype.compile called on an object of a subclass"));
    }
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
        rooted(vm, &[p, f], |vm| vm.regexp_initialize(o, p, f, ReOrigin::Own))?;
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
        vm.temp_roots.push(Value::String(sh));
        let src_text = vm.flat_in_room(sh)?;
        let fl = vm.get_obj(r, Key::Atom(vm.atoms.flags), this)?;
        let fh = vm.to_string(fl)?;
        let fl_text = vm.flat_in_room(fh)?;
        let slash = Chars::from_text("/");
        Ok(Value::String(vm.join_in_room(&[&slash, &src_text, &slash, &fl_text])?))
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
fn escape_source(vm: &mut Vm, src: &Chars, out: &mut Text) -> R<()> {
    if src.is_empty() {
        let empty = Chars::from_text("(?:)");
        return out.push(vm, &empty, 0, empty.len());
    }
    let (mut in_class, mut escaped) = (false, false);
    for u in src.units() {
        let after_backslash = std::mem::take(&mut escaped);
        // A line terminator is written as an escape, with the backslash that is already there if one is.
        let name = match u {
            0x0A => "\\n",
            0x0D => "\\r",
            0x2028 => "\\u2028",
            0x2029 => "\\u2029",
            0x2F if !in_class && !after_backslash => "\\/",
            _ => {
                if !after_backslash {
                    match u {
                        0x5C => escaped = true,
                        0x5B => in_class = true,
                        0x5D => in_class = false,
                        _ => {}
                    }
                }
                out.push_units(vm, &[u])?;
                continue;
            }
        };
        let name = Chars::from_text(name);
        out.push(vm, &name, usize::from(after_backslash), name.len())?;
    }
    Ok(())
}

fn get_source(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let Value::Object(o) = this else {
        return Err(vm.type_error("RegExp.prototype.source getter called on a non-object"));
    };
    if let Some((_, src)) = vm.re_data(o) {
        let c = vm.flat_in_room(src)?;
        return Text::build_near(vm, 0, false, |vm, out| escape_source(vm, &c, out));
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
    let chars = vm.flat_in_room(s)?;
    vm.heap.budget.charge(Budget::copy_fuel(chars.len() as u64))?;
    Text::build_near(vm, chars.len(), false, |vm, out| escape_text(vm, &chars, out))
}

fn escape_text(vm: &mut Vm, chars: &Chars, text: &mut Text) -> R<()> {
    let hex = |out: &mut Vec<u16>, prefix: char, v: u32, width: usize| {
        out.push(b'\\' as u16);
        out.push(prefix as u16);
        for shift in (0..width).rev() {
            out.push(char::from_digit((v >> (4 * shift)) & 0xF, 16).expect("a hex digit") as u16);
        }
    };
    let mut i = 0;
    // What one character becomes.
    let mut out: Vec<u16> = Vec::with_capacity(8);
    while i < chars.len() {
        let first = i == 0;
        // A surrogate pair is one code point; a lone surrogate stays a surrogate.
        let (c, width) = code_point_at_index(chars, i);
        i += width;
        out.clear();
        match char::from_u32(c) {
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
        text.push_units(vm, &out)?;
    }
    Ok(())
}

// ---- @@match, @@matchAll, @@search ----------------------------------------------------------

fn regexp_match(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let rx = vm.this_object(this)?;
    let s = vm.to_string(vm.arg(args, 0))?;
    rooted(vm, &[this, Value::String(s)], |vm| {
        let FlagText { global, unicode, .. } = vm.re_flags_of(rx)?;
        if !global {
            return vm.regexp_exec_generic(rx, s);
        }
        vm.set_last_index(rx, 0.0)?;
        let mut found: Option<Handle<Obj>> = None;
        loop {
            let result = vm.regexp_exec_generic(rx, s)?;
            let Value::Object(ro) = result else {
                return Ok(found.map_or(Value::Null, Value::Object));
            };
            let list = match found {
                Some(list) => list,
                None => *found.insert(new_list(vm)?),
            };
            let ms = vm.with_root(result, |vm| {
                let m0 = vm.get_obj(ro, Key::Index(0), result)?;
                vm.to_string(m0)
            })?;
            list_push(vm, list, Value::String(ms))?;
            if vm.heap.str_len(ms) == 0 {
                let li = vm.get_last_index(rx)?;
                let this_index = to_length(vm, li)?;
                let c = vm.flat_in_room(s)?;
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
        let flags = vm.re_flags_of(r)?;
        let matcher = vm.construct_value(c, &[this, Value::String(flags.string)])?;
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
                global: flags.global,
                unicode: flags.unicode,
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
        if vm.heap.str_len(ms) == 0 {
            let li = vm.get_last_index(rx)?;
            let this_index = to_length(vm, li)?;
            let c = vm.flat_in_room(s)?;
            vm.set_last_index(rx, advance(&c, this_index, unicode))?;
        }
        vm.iter_result(m, false)
    })
}

// ---- @@replace --------------------------------------------------------------------------------

/// A match, as a replacement template sees it.
pub(super) struct Match<'a> {
    pub(super) matched: &'a Chars,
    pub(super) s: &'a Chars,
    pub(super) position: usize,
    /// The groups, each a string or undefined, in a list; `None` for no groups.
    pub(super) captures: Option<Handle<Obj>>,
    /// The object with the named groups, or undefined.
    pub(super) named: Value,
}

impl Match<'_> {
    /// `GetSubstitution`: append what the template `t` stands for.
    pub(super) fn substitute(&self, vm: &mut Vm, t: &Chars, out: &mut Text) -> R<()> {
        vm.heap.budget.charge(Budget::read_fuel(t.len() as u64))?;
        let (dollar, close) = (Chars::from_text("$"), Chars::from_text(">"));
        let m = self.captures.map_or(0, |c| vm.heap.array_len(c));
        // A search for `>` that found none finds none further on either.
        let mut names = !self.named.is_undefined();
        let mut i = 0;
        loop {
            let at = t.find(&dollar, i).unwrap_or(t.len());
            out.push(vm, t, i, at)?;
            i = at;
            if i + 1 >= t.len() {
                return out.push(vm, t, i, t.len());
            }
            // How much of the template this step used, and whether that is copied as it is.
            let (used, literal) = match t.unit(i + 1) {
                0x24 => {
                    out.push(vm, &dollar, 0, 1)?;
                    (2, false)
                }
                0x26 => {
                    out.push(vm, self.matched, 0, self.matched.len())?;
                    (2, false)
                }
                0x60 => {
                    out.push(vm, self.s, 0, self.position)?;
                    (2, false)
                }
                0x27 => {
                    let tail = (self.position + self.matched.len()).min(self.s.len());
                    out.push(vm, self.s, tail, self.s.len())?;
                    (2, false)
                }
                c @ 0x30..=0x39 => {
                    let digit = |c: u16| (0x30..=0x39).contains(&c).then(|| (c - 0x30) as usize);
                    let one = (c - 0x30) as usize;
                    let two = (i + 2 < t.len()).then(|| t.unit(i + 2)).and_then(digit);
                    // Two digits when there is such a group, or when they are `00`.
                    let (index, digits) = match two.map(|d| one * 10 + d) {
                        Some(n) if n <= m => (n, 2),
                        _ => (one, 1),
                    };
                    match self.captures {
                        Some(list) if (1..=m).contains(&index) => {
                            if let Value::String(h) = vm.heap.array_get(list, index - 1) {
                                let c = vm.flat_in_room(h)?;
                                out.push(vm, &c, 0, c.len())?;
                            }
                            (1 + digits, false)
                        }
                        _ => (1 + digits, true),
                    }
                }
                0x3C if names => match t.find(&close, i + 2) {
                    Some(end) => {
                        vm.last_room(STR_BASE + 32);
                        let name = vm.piece(t, i + 2, end)?;
                        // Not kept: the template can name any number.
                        let key = vm.to_key_once(name)?;
                        let cap = vm.get_value(self.named, key)?;
                        if !cap.is_undefined() {
                            let h = vm.to_string(cap)?;
                            out.push_str(vm, h)?;
                        }
                        (end + 1 - i, false)
                    }
                    None => {
                        names = false;
                        (2, true)
                    }
                },
                0x3C => (2, true),
                _ => (1, true),
            };
            if literal {
                out.push(vm, t, i, i + used)?;
            }
            i += used;
        }
    }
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
        let FlagText { global, unicode, .. } = vm.re_flags_of(rx)?;
        if global {
            vm.set_last_index(rx, 0.0)?;
        }
        let results = new_list(vm)?;
        let mut script = functional;
        loop {
            let result = vm.regexp_exec_noting(rx, s, &mut script)?;
            let Value::Object(ro) = result else { break };
            list_push(vm, results, result)?;
            if !global {
                break;
            }
            let m0 = vm.get_obj(ro, Key::Index(0), result)?;
            let ms = vm.to_string(m0)?;
            if vm.heap.str_len(ms) == 0 {
                let li = vm.get_last_index(rx)?;
                let this_index = to_length(vm, li)?;
                let c = vm.flat_in_room(s)?;
                vm.set_last_index(rx, advance(&c, this_index, unicode))?;
            }
        }
        let chars = vm.flat_in_room(s)?;
        // The list of a match's groups is used again for the next one. No script sees it.
        let captures = new_list(vm)?;
        Text::build_near(vm, chars.len(), script, |vm, out| {
            let mut next_source = 0usize;
            for i in 0..vm.heap.array_len(results) {
                let Value::Object(ro) = vm.heap.array_get(results, i) else {
                    continue;
                };
                let (mark, names) = (vm.temp_roots.len(), vm.key_mark());
                next_source = replace_one(vm, ro, s, &chars, replace_value, next_source, captures, out)?;
                vm.temp_roots.truncate(mark);
                vm.unroot_atoms(names);
            }
            out.push(vm, &chars, next_source.min(chars.len()), chars.len())
        })
    })
}

/// Append the text from `next_source` on up to the match `ro`, then its replacement. Returns where the text
/// after the match starts. A match that starts before `next_source` is evaluated and adds nothing. `list` is
/// where the groups go; what it holds from the match before is dropped.
#[allow(clippy::too_many_arguments)]
fn replace_one(
    vm: &mut Vm,
    ro: Handle<Obj>,
    s: Handle<Str>,
    chars: &Chars,
    replace_value: Value,
    next_source: usize,
    list: Handle<Obj>,
    out: &mut Text,
) -> R<usize> {
    let result = Value::Object(ro);
    let len_v = vm.get_obj(ro, Key::Atom(vm.atoms.length), result)?;
    let n_caps = (to_length(vm, len_v)? - 1.0).clamp(0.0, u32::MAX as f64) as u32;
    let m0 = vm.get_obj(ro, Key::Index(0), result)?;
    let matched_h = vm.to_string(m0)?;
    vm.temp_roots.push(Value::String(matched_h));
    let matched = vm.flat_in_room(matched_h)?;
    let pos_v = vm.get_obj(ro, Key::Atom(vm.atoms.index), result)?;
    let position = to_integer(vm, pos_v)?.clamp(0.0, chars.len() as f64) as usize;
    let mut captures = None;
    if n_caps > 0 {
        vm.heap.array_resize(list, 0)?;
        for n in 1..=n_caps {
            let mut cap = vm.get_obj(ro, Key::Index(n), result)?;
            if !cap.is_undefined() {
                cap = Value::String(vm.to_string(cap)?);
            }
            list_push(vm, list, cap)?;
        }
        captures = Some(list);
    }
    let mut named = vm.get_obj(ro, Key::Atom(vm.atoms.groups), result)?;
    vm.temp_roots.push(named);
    let after = position + matched.len();
    let Value::String(template) = replace_value else {
        let last = [Value::Number(position as f64), Value::String(s), named];
        let last = &last[..if named.is_undefined() { 2 } else { 3 }];
        let replacement = call_replacer(vm, replace_value, matched_h, captures, last)?;
        if position < next_source {
            return Ok(next_source);
        }
        vm.temp_roots.push(Value::String(replacement));
        out.push(vm, chars, next_source, position)?;
        out.push_str(vm, replacement)?;
        return Ok(after);
    };
    if !named.is_undefined() {
        named = Value::Object(vm.to_object(named)?);
        vm.temp_roots.push(named);
    }
    let template = vm.flat_in_room(template)?;
    let m = Match {
        matched: &matched,
        s: chars,
        position,
        captures,
        named,
    };
    let before = out.len();
    if position < next_source {
        m.substitute(vm, &template, out)?;
        out.truncate(before);
        return Ok(next_source);
    }
    out.push(vm, chars, next_source, position)?;
    m.substitute(vm, &template, out)?;
    Ok(after)
}

/// Call the replacement function with the match, its groups and the arguments in `last`.
fn call_replacer(
    vm: &mut Vm,
    f: Value,
    matched: Handle<Str>,
    captures: Option<Handle<Obj>>,
    last: &[Value],
) -> R<Handle<Str>> {
    let n = captures.map_or(0, |list| vm.heap.array_len(list));
    if n > MAX_ARGS {
        return Err(vm.range_error("too many arguments in function call"));
    }
    // The arguments here, and the copy of them on the machine's stack.
    let bytes = 2 * SLOT_BYTES * (1 + n + last.len()) as u64;
    // The caller holds roots of all of them.
    vm.make_room(bytes);
    let r = with_external(vm, bytes, |vm| {
        let mut args: Vec<Value> = Vec::with_capacity(1 + n + last.len());
        args.push(Value::String(matched));
        if let Some(list) = captures {
            args.extend((0..n).map(|i| vm.heap.array_get(list, i)));
        }
        args.extend_from_slice(last);
        vm.call_held(f, Value::Undefined, &args)
    })?;
    vm.to_string(r)
}

// ---- @@split ---------------------------------------------------------------------------------

fn regexp_split(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let rx = vm.this_object(this)?;
    let s = vm.to_string(vm.arg(args, 0))?;
    let limit = vm.arg(args, 1);
    rooted(vm, &[this, Value::String(s), limit], |vm| {
        let c = vm.species_ctor(rx)?;
        vm.temp_roots.push(c);
        let flags = vm.re_flags_of(rx)?;
        let unicode = flags.unicode;
        let nf = if flags.sticky {
            flags.string
        } else {
            let y = vm.heap.new_str(Chars::from_text("y"))?;
            vm.heap.concat(flags.string, y)?
        };
        let nf = Value::String(nf);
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
        let chars = vm.flat_in_room(s)?;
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
        let parts = new_list(vm)?;
        let full = |vm: &Vm| vm.heap.array_len(parts) as u32 == lim;
        let (mut p, mut q) = (0usize, 0usize);
        let mark = vm.temp_roots.len();
        while q < size {
            vm.temp_roots.truncate(mark);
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
            let t = vm.piece(&chars, p, q)?;
            list_push(vm, parts, t)?;
            if full(vm) {
                return Ok(Value::Object(parts));
            }
            p = e;
            let len_v = vm.get_obj(zo, Key::Atom(vm.atoms.length), z)?;
            let n_caps = (to_length(vm, len_v)? - 1.0).max(0.0) as usize;
            for i in 1..=n_caps {
                let v = vm.get_obj(zo, Key::Index(i as u32), z)?;
                list_push(vm, parts, v)?;
                if full(vm) {
                    return Ok(Value::Object(parts));
                }
            }
            q = p;
        }
        let t = vm.piece(&chars, p, size)?;
        list_push(vm, parts, t)?;
        Ok(Value::Object(parts))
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
        self.install_regexp_statics(ctor)?;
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
