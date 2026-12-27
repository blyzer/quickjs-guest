//! Typed arrays: `%TypedArray%` and the constructors built on it (one per entry of
//! `buffer::KINDS`), their prototype methods, and `from`/`of`. The element codec and the
//! integer-indexed property behaviour are in `buffer.rs`; the property hooks are in `props.rs`.

use super::array::{get_i, len_of, list_push, new_list, to_integer, with_external, MADE_BYTES};
use super::buffer::{is_big_kind, relative, to_index, Raw, Ta, KINDS, MAX_BUFFER, N_KINDS};
use super::iter::{ENTRIES, KEYS, VALUES};
use super::realm::HIDDEN;
use super::{Argv, Key, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::budget::Budget;
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Str, Value, BIG_BASE, LEN_AUTO, SLOT_BYTES};

/// Run `f`, then drop whatever it rooted, on success and on error alike.
fn scoped<T>(vm: &mut Vm, f: impl FnOnce(&mut Vm) -> R<T>) -> R<T> {
    let keep = vm.temp_roots.len();
    let r = f(vm);
    vm.temp_roots.truncate(keep);
    r
}

impl Vm {
    /// A new typed array of `len` zeroed elements over a buffer of its own. A collection can run first.
    pub(super) fn make_typed(&mut self, kind: u8, len: usize, proto: Option<Handle<Obj>>) -> R<Ta> {
        let size = KINDS[kind as usize].1;
        if len > MAX_BUFFER / size {
            return Err(self.range_error("Invalid typed array length"));
        }
        let ab = self.realm.array_buffer_proto;
        let proto = proto.unwrap_or(self.realm.typed_protos[kind as usize]);
        let buf = self.with_root(Value::Object(proto), |vm| vm.new_buffer(ab, len * size))?;
        let obj = self.heap.new_object_of(
            Some(proto),
            Class::Typed {
                buf,
                kind,
                offset: 0,
                len: len as u32,
            },
        )?;
        Ok(Ta {
            obj,
            buf,
            kind,
            offset: 0,
            len,
            oob: false,
        })
    }

    pub(super) fn install_typed_arrays(&mut self) -> R<()> {
        let w = self.realm.sym;
        let proto = self.realm.typed_array_proto;
        // %TypedArray%: not on the global object.
        let base = self.native("TypedArray", 0, typed_array_abstract, true)?;
        self.mark_lazy(base);
        self.heap.define(
            base,
            self.atoms.prototype,
            Value::Object(proto),
            PropFlags::FROZEN_HIDDEN,
        )?;
        self.heap
            .define(proto, self.atoms.constructor, Value::Object(base), HIDDEN)?;
        self.realm.typed_array_ctor = Value::Object(base);
        self.method(base, "from", 1, typed_from)?;
        self.method(base, "of", 0, typed_of)?;
        self.getter(
            base,
            Key::Atom(w.species),
            "[Symbol.species]",
            super::buffer::species_getter,
        )?;
        for (name, f) in [
            ("buffer", ta_buffer as NativeFn),
            ("byteLength", ta_byte_length),
            ("byteOffset", ta_byte_offset),
            ("length", ta_length),
        ] {
            let k = self.heap.intern_permanent(name)?;
            self.getter(proto, Key::Atom(k), name, f)?;
        }
        self.getter(
            proto,
            Key::Atom(w.to_string_tag),
            "[Symbol.toStringTag]",
            ta_to_string_tag,
        )?;
        for (name, len, f) in [
            ("at", 1, ta_at as NativeFn),
            ("copyWithin", 2, ta_copy_within),
            ("entries", 0, ta_entries),
            ("every", 1, ta_every),
            ("fill", 1, ta_fill),
            ("filter", 1, ta_filter),
            ("find", 1, ta_find),
            ("findIndex", 1, ta_find_index),
            ("findLast", 1, ta_find_last),
            ("findLastIndex", 1, ta_find_last_index),
            ("forEach", 1, ta_for_each),
            ("includes", 1, ta_includes),
            ("indexOf", 1, ta_index_of),
            ("join", 1, ta_join),
            ("keys", 0, ta_keys),
            ("lastIndexOf", 1, ta_last_index_of),
            ("map", 1, ta_map),
            ("reduce", 1, ta_reduce),
            ("reduceRight", 1, ta_reduce_right),
            ("reverse", 0, ta_reverse),
            ("set", 1, ta_set),
            ("slice", 2, ta_slice),
            ("some", 1, ta_some),
            ("sort", 1, ta_sort),
            ("subarray", 2, ta_subarray),
            ("toLocaleString", 0, ta_to_locale_string),
            ("toReversed", 0, ta_to_reversed),
            ("toSorted", 1, ta_to_sorted),
            ("with", 2, ta_with),
        ] {
            self.method(proto, name, len, f)?;
        }
        let values = self.method(proto, "values", 0, ta_values)?;
        self.heap.define(proto, w.iterator, Value::Object(values), HIDDEN)?;
        // `toString` is the very function `Array.prototype.toString` is.
        let ts = self.heap.intern_permanent("toString")?;
        let ap = self.realm.array_proto;
        let array_to_string = self.get_obj(ap, Key::Atom(ts), Value::Object(ap))?;
        self.heap.define(proto, ts, array_to_string, HIDDEN)?;

        let ctors: [NativeFn; N_KINDS] = [
            ctor_0, ctor_1, ctor_2, ctor_3, ctor_4, ctor_5, ctor_6, ctor_7, ctor_8, ctor_9, ctor_10, ctor_11,
        ];
        for (k, f) in ctors.into_iter().enumerate() {
            let (name, size) = KINDS[k];
            let p = self.realm.typed_protos[k];
            let c = self.constructor(name, 3, f, p)?;
            self.mark_lazy(c);
            self.heap.set_proto(c, Some(base));
            let bytes = Value::Number(size as f64);
            let b = self.heap.intern_permanent("BYTES_PER_ELEMENT")?;
            self.heap.define(c, b, bytes, PropFlags::FROZEN_HIDDEN)?;
            self.heap.define(p, b, bytes, PropFlags::FROZEN_HIDDEN)?;
            self.realm.typed_ctors[k] = Value::Object(c);
        }
        self.install_bytes_text()
    }
}

macro_rules! ctor_fns {
    ($($name:ident, $kind:expr;)*) => {$(
        fn $name(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
            typed_ctor(vm, this, args, construct, $kind)
        }
    )*};
}

ctor_fns! {
    ctor_0, 0; ctor_1, 1; ctor_2, 2; ctor_3, 3; ctor_4, 4; ctor_5, 5; ctor_6, 6; ctor_7, 7; ctor_8, 8;
    ctor_9, 9; ctor_10, 10; ctor_11, 11;
}

fn typed_array_abstract(vm: &mut Vm, _: Value, _: Argv, _: bool) -> R<Value> {
    vm.take_new_target(true);
    Err(vm.type_error("Abstract class TypedArray not directly constructable"))
}

// ---- construction --------------------------------------------------------------------

fn typed_ctor(vm: &mut Vm, _: Value, args: Argv, construct: bool, kind: u8) -> R<Value> {
    let nt = vm.take_new_target(construct);
    let name = KINDS[kind as usize].0;
    if !construct {
        return Err(vm.type_error(&format!("Constructor {name} requires 'new'")));
    }
    let default = vm.realm.typed_protos[kind as usize];
    let size = KINDS[kind as usize].1;
    let first = vm.arg(args, 0);
    let Value::Object(src) = first else {
        let n = to_index(vm, first)?;
        let proto = vm.proto_from_nt(nt, default)?;
        if n > (MAX_BUFFER / size) as f64 {
            return Err(vm.range_error("Invalid typed array length"));
        }
        return Ok(Value::Object(vm.make_typed(kind, n as usize, Some(proto))?.obj));
    };
    // A typed array.
    if let Some(s) = vm.ta_of(src) {
        if s.oob {
            return Err(vm.type_error("the source typed array is detached or out of bounds"));
        }
        let proto = vm.proto_from_nt(nt, default)?;
        let s = vm.ta_of(src).unwrap_or(s);
        if s.oob {
            return Err(vm.type_error("the source typed array is detached or out of bounds"));
        }
        if is_big_kind(s.kind) != is_big_kind(kind) {
            return Err(vm.type_error("Cannot mix BigInt and other types, use explicit conversions"));
        }
        let t = vm.make_typed(kind, s.len, Some(proto))?;
        vm.ta_copy(&s, &t, 0)?;
        return Ok(Value::Object(t.obj));
    }
    let proto = vm.proto_from_nt(nt, default)?;
    // Script runs before the array is there, and the new target need not keep its prototype.
    vm.with_root(Value::Object(proto), |vm| typed_from_object(vm, args, kind, src, proto))
}

/// `new TypedArray(src, ...)` for an ArrayBuffer, an iterable or an array-like.
fn typed_from_object(vm: &mut Vm, args: Argv, kind: u8, src: Handle<Obj>, proto: Handle<Obj>) -> R<Value> {
    let (name, size) = KINDS[kind as usize];
    let first = Value::Object(src);
    if matches!(vm.heap.class(src), Class::ArrayBuffer(_)) {
        let offset = to_index(vm, vm.arg(args, 1))?;
        if offset % size as f64 != 0.0 {
            return Err(vm.range_error(&format!("start offset of {name} should be a multiple of {size}")));
        }
        let length = vm.arg(args, 2);
        let new_len = if length.is_undefined() {
            None
        } else {
            Some(to_index(vm, length)?)
        };
        if vm.is_detached(src) {
            return Err(vm.type_error("the ArrayBuffer is detached"));
        }
        let buf_len = vm.buffer_len(src) as f64;
        let growable = vm.buffer_max(src).is_some();
        let len = match new_len {
            None if growable => {
                // A resizable buffer and no length: the array follows the buffer's size.
                if offset > buf_len {
                    return Err(vm.range_error(&format!("start offset {offset} is outside the bounds of the buffer")));
                }
                LEN_AUTO
            }
            None => {
                if buf_len % size as f64 != 0.0 {
                    return Err(vm.range_error(&format!("byte length of {name} should be a multiple of {size}")));
                }
                if buf_len - offset < 0.0 {
                    return Err(vm.range_error(&format!("start offset {offset} is outside the bounds of the buffer")));
                }
                ((buf_len - offset) / size as f64) as u32
            }
            Some(l) => {
                if offset + l * size as f64 > buf_len {
                    return Err(vm.range_error(&format!("invalid typed array length: {l}")));
                }
                l as u32
            }
        };
        let o = vm.heap.new_object_of(
            Some(proto),
            Class::Typed {
                buf: src,
                kind,
                offset: offset as u32,
                len,
            },
        )?;
        return Ok(Value::Object(o));
    }
    // An iterable, or an array-like.
    let key = Key::Atom(vm.realm.sym.iterator);
    let using = vm.get_obj(src, key, first)?;
    scoped(vm, |vm| {
        if matches!(using, Value::Undefined | Value::Null) {
            // An array-like: each element is read and stored before the next one is read.
            let len = len_of(vm, src)?;
            if len > (MAX_BUFFER / size) as f64 {
                return Err(vm.range_error("Invalid typed array length"));
            }
            let t = vm.make_typed(kind, len as usize, Some(proto))?;
            vm.temp_roots.push(Value::Object(t.obj));
            for k in 0..len as u32 {
                let v = get_i(vm, src, f64::from(k))?;
                room_to_store(vm, v);
                vm.ta_set_element(t.obj, Key::Index(k), v)?;
            }
            return Ok(Value::Object(t.obj));
        }
        let (it, next) = vm.get_iterator_with(first, using)?;
        let values = iterator_list(vm, it, next)?;
        let n = vm.heap.array_len(values);
        let t = vm.make_typed(kind, n, Some(proto))?;
        vm.temp_roots.push(Value::Object(t.obj));
        for i in 0..n {
            vm.heap.budget.charge(1)?;
            let v = vm.heap.array_get(values, i);
            room_to_store(vm, v);
            vm.ta_set_element(t.obj, Key::Index(i as u32), v)?;
        }
        Ok(Value::Object(t.obj))
    })
}

/// Before a loop stores `v`: a boolean or a text becomes a BigInt first in an array of those.
#[inline]
fn room_to_store(vm: &mut Vm, v: Value) {
    if !matches!(v, Value::Number(_) | Value::BigInt(_)) {
        vm.last_room_beside(v, BIG_BASE + SLOT_BYTES);
    }
}

/// `IteratorToList`. The iterator, its `next` and the values stay rooted until the caller's `scoped` ends.
fn iterator_list(vm: &mut Vm, it: Value, next: Value) -> R<Handle<Obj>> {
    vm.temp_roots.push(it);
    vm.temp_roots.push(next);
    let values = new_list(vm)?;
    let mut n = 0;
    while let Some(v) = vm.iterator_step(it, next)? {
        vm.room_each_beside(v, n, MADE_BYTES);
        vm.heap.budget.charge(1)?;
        list_push(vm, values, v)?;
        n += 1;
    }
    Ok(values)
}

/// Whether the caller will write into the array it asks a constructor for.
#[derive(Clone, Copy)]
enum Access {
    Read,
    Write,
}

/// `TypedArrayCreateFromConstructor`: construct, then check the result is a typed array (and
/// long enough, when asked for one length).
fn create_from(vm: &mut Vm, ctor: Value, args: &[Value], access: Access) -> R<Ta> {
    let made = vm.construct_value(ctor, args)?;
    let t = vm.with_root(made, |vm| match access {
        Access::Read => vm.validate_ta(made),
        Access::Write => vm.validate_ta_write(made),
    })?;
    if let [Value::Number(n)] = args {
        if (t.len as f64) < *n {
            return Err(vm.type_error("the new typed array is too short"));
        }
    }
    Ok(t)
}

/// `TypedArraySpeciesCreate`.
fn species_create(vm: &mut Vm, o: &Ta, args: &[Value], access: Access) -> R<Ta> {
    let default = vm.realm.typed_ctors[o.kind as usize];
    let ctor = vm.species_constructor(o.obj, default)?;
    let made = vm.with_root(ctor, |vm| create_from(vm, ctor, args, access))?;
    if is_big_kind(made.kind) != is_big_kind(o.kind) {
        return Err(vm.type_error("Cannot mix BigInt and other types, use explicit conversions"));
    }
    Ok(made)
}

fn is_ctor(vm: &Vm, v: Value) -> bool {
    matches!(v, Value::Object(h) if vm.is_constructor(h))
}

fn typed_from(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    if !is_ctor(vm, this) {
        return Err(vm.type_error("TypedArray.from: this is not a constructor"));
    }
    let source = vm.arg(args, 0);
    let mapfn = vm.arg(args, 1);
    let this_arg = vm.arg(args, 2);
    if !mapfn.is_undefined() && !vm.is_callable(mapfn) {
        return Err(vm.type_error("TypedArray.from: the map function is not callable"));
    }
    let mapping = !mapfn.is_undefined();
    scoped(vm, |vm| {
        let using = match source {
            Value::Undefined | Value::Null => Value::Undefined,
            _ => vm.get_value(source, Key::Atom(vm.realm.sym.iterator))?,
        };
        // An array-like, or the list of what an iterable gave.
        let (list, src_obj) = if !matches!(using, Value::Undefined | Value::Null) {
            if !vm.is_callable(using) {
                return Err(vm.type_error("TypedArray.from: the iterator method is not callable"));
            }
            let (it, next) = vm.get_iterator_with(source, using)?;
            (Some(iterator_list(vm, it, next)?), None)
        } else {
            let o = vm.to_object(source)?;
            vm.temp_roots.push(Value::Object(o));
            (None, Some(o))
        };
        let len = match (list, src_obj) {
            (_, Some(o)) => len_of(vm, o)?,
            (values, _) => values.map_or(0, |l| vm.heap.array_len(l)) as f64,
        };
        let target = create_from(vm, this, &[Value::Number(len)], Access::Write)?;
        vm.temp_roots.push(Value::Object(target.obj));
        let roots = vm.temp_roots.len();
        for k in 0..len as usize {
            let kv = match (list, src_obj) {
                (Some(l), _) => vm.heap.array_get(l, k),
                (_, Some(o)) => get_i(vm, o, k as f64)?,
                _ => Value::Undefined,
            };
            let mapped = if mapping {
                vm.temp_roots.push(kv);
                vm.call_value(mapfn, this_arg, &[kv, Value::Number(k as f64)])?
            } else {
                kv
            };
            vm.temp_roots.push(mapped);
            room_to_store(vm, mapped);
            vm.put_value(Value::Object(target.obj), Key::Index(k as u32), mapped, true)?;
            vm.temp_roots.truncate(roots);
        }
        Ok(Value::Object(target.obj))
    })
}

fn typed_of(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    if !is_ctor(vm, this) {
        return Err(vm.type_error("TypedArray.of: this is not a constructor"));
    }
    let items = vm.args_vec(args);
    scoped(vm, |vm| {
        let target = create_from(vm, this, &[Value::Number(items.len() as f64)], Access::Write)?;
        vm.temp_roots.push(Value::Object(target.obj));
        for (k, v) in items.into_iter().enumerate() {
            room_to_store(vm, v);
            vm.put_value(Value::Object(target.obj), Key::Index(k as u32), v, true)?;
        }
        Ok(Value::Object(target.obj))
    })
}

// ---- accessors ---------------------------------------------------------------------------

fn this_ta_any(vm: &mut Vm, this: Value) -> R<Ta> {
    if let Value::Object(h) = this {
        if let Some(t) = vm.ta_of(h) {
            return Ok(t);
        }
    }
    Err(vm.type_error("this is not a typed array"))
}

fn ta_buffer(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(Value::Object(this_ta_any(vm, this)?.buf))
}

fn ta_byte_length(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let t = this_ta_any(vm, this)?;
    Ok(Value::Number((t.len * t.size()) as f64))
}

fn ta_byte_offset(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let t = this_ta_any(vm, this)?;
    Ok(Value::Number(if t.oob { 0.0 } else { t.offset as f64 }))
}

fn ta_length(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(Value::Number(this_ta_any(vm, this)?.len as f64))
}

fn ta_to_string_tag(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    if let Value::Object(h) = this {
        if let Some(t) = vm.ta_of(h) {
            return vm.new_str(KINDS[t.kind as usize].0);
        }
    }
    Ok(Value::Undefined)
}

// ---- iteration ---------------------------------------------------------------------------

fn ta_iter(vm: &mut Vm, this: Value, kind: u8) -> R<Value> {
    vm.validate_ta(this)?;
    let proto = vm.realm.array_iter_proto;
    vm.make_iter(proto, this, kind)
}

fn ta_entries(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    ta_iter(vm, this, ENTRIES)
}
fn ta_keys(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    ta_iter(vm, this, KEYS)
}
fn ta_values(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    ta_iter(vm, this, VALUES)
}

/// The callback and `thisArg` of a method that takes `(callbackfn, thisArg)`.
fn callback(vm: &mut Vm, this: Value, args: Argv) -> R<(Ta, Value, Value)> {
    let t = vm.validate_ta(this)?;
    let f = vm.arg(args, 0);
    if !vm.is_callable(f) {
        let what = vm.describe(f);
        return Err(vm.type_error(&format!("{what} is not a function")));
    }
    Ok((t, f, vm.arg(args, 1)))
}

/// Element `k`, or `undefined` when the array no longer reaches it. It costs what
/// `Array.prototype` pays to read one element: one for the step and one for the object asked. As in `get_i`, all that the
/// caller goes on with is rooted.
fn element(vm: &mut Vm, t: &Ta, k: usize) -> R<Value> {
    vm.heap.budget.charge(2)?;
    if is_big_kind(t.kind) {
        vm.last_room(MADE_BYTES);
    }
    vm.ta_element(t.obj, k)
}

fn ta_for_each(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let (t, f, th) = callback(vm, this, args)?;
    for k in 0..t.len {
        let v = element(vm, &t, k)?;
        vm.call_value(f, th, &[v, Value::Number(k as f64), this])?;
    }
    Ok(Value::Undefined)
}

fn ta_every(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let (t, f, th) = callback(vm, this, args)?;
    for k in 0..t.len {
        let v = element(vm, &t, k)?;
        let r = vm.call_value(f, th, &[v, Value::Number(k as f64), this])?;
        if !vm.to_boolean(r) {
            return Ok(Value::Bool(false));
        }
    }
    Ok(Value::Bool(true))
}

fn ta_some(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let (t, f, th) = callback(vm, this, args)?;
    for k in 0..t.len {
        let v = element(vm, &t, k)?;
        let r = vm.call_value(f, th, &[v, Value::Number(k as f64), this])?;
        if vm.to_boolean(r) {
            return Ok(Value::Bool(true));
        }
    }
    Ok(Value::Bool(false))
}

/// `find`, `findIndex`, `findLast`, `findLastIndex`.
fn find_impl(vm: &mut Vm, this: Value, args: Argv, last: bool, want_index: bool) -> R<Value> {
    let (t, f, th) = callback(vm, this, args)?;
    let none = if want_index {
        Value::Number(-1.0)
    } else {
        Value::Undefined
    };
    for n in 0..t.len {
        let k = if last { t.len - 1 - n } else { n };
        let v = element(vm, &t, k)?;
        // The callback may drop its argument, and `v` is still the result.
        let r = vm.with_root(v, |vm| vm.call_value(f, th, &[v, Value::Number(k as f64), this]))?;
        if vm.to_boolean(r) {
            return Ok(if want_index { Value::Number(k as f64) } else { v });
        }
    }
    Ok(none)
}

fn ta_find(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    find_impl(vm, this, args, false, false)
}
fn ta_find_index(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    find_impl(vm, this, args, false, true)
}
fn ta_find_last(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    find_impl(vm, this, args, true, false)
}
fn ta_find_last_index(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    find_impl(vm, this, args, true, true)
}

fn reduce_impl(vm: &mut Vm, this: Value, args: Argv, right: bool) -> R<Value> {
    let t = vm.validate_ta(this)?;
    let f = vm.arg(args, 0);
    if !vm.is_callable(f) {
        let what = vm.describe(f);
        return Err(vm.type_error(&format!("{what} is not a function")));
    }
    let mut n = 0;
    let mut acc = if args.len >= 2 {
        vm.arg(args, 1)
    } else {
        if t.len == 0 {
            return Err(vm.type_error("Reduce of empty array with no initial value"));
        }
        n = 1;
        let k = if right { t.len - 1 } else { 0 };
        element(vm, &t, k)?
    };
    scoped(vm, |vm| {
        while n < t.len {
            let k = if right { t.len - 1 - n } else { n };
            vm.temp_roots.push(acc);
            let v = element(vm, &t, k)?;
            acc = vm.call_value(f, Value::Undefined, &[acc, v, Value::Number(k as f64), this])?;
            vm.temp_roots.pop();
            n += 1;
        }
        Ok(acc)
    })
}

fn ta_reduce(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    reduce_impl(vm, this, args, false)
}
fn ta_reduce_right(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    reduce_impl(vm, this, args, true)
}

fn ta_map(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let (t, f, th) = callback(vm, this, args)?;
    scoped(vm, |vm| {
        let a = species_create(vm, &t, &[Value::Number(t.len as f64)], Access::Write)?;
        vm.temp_roots.push(Value::Object(a.obj));
        for k in 0..t.len {
            let v = element(vm, &t, k)?;
            let m = vm.call_value(f, th, &[v, Value::Number(k as f64), this])?;
            vm.temp_roots.push(m);
            vm.put_value(Value::Object(a.obj), Key::Index(k as u32), m, true)?;
            vm.temp_roots.pop();
        }
        Ok(Value::Object(a.obj))
    })
}

fn ta_filter(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let (t, f, th) = callback(vm, this, args)?;
    scoped(vm, |vm| {
        let kept = new_list(vm)?;
        for k in 0..t.len {
            let v = element(vm, &t, k)?;
            let r = vm.with_root(v, |vm| vm.call_value(f, th, &[v, Value::Number(k as f64), this]))?;
            if vm.to_boolean(r) {
                list_push(vm, kept, v)?;
            }
        }
        let n = vm.heap.array_len(kept);
        let a = species_create(vm, &t, &[Value::Number(n as f64)], Access::Write)?;
        vm.temp_roots.push(Value::Object(a.obj));
        for n in 0..n {
            let v = vm.heap.array_get(kept, n);
            vm.put_value(Value::Object(a.obj), Key::Index(n as u32), v, true)?;
        }
        Ok(Value::Object(a.obj))
    })
}

// ---- reading -----------------------------------------------------------------------------

fn ta_at(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let t = vm.validate_ta(this)?;
    let rel = to_integer(vm, vm.arg(args, 0))?;
    let k = if rel >= 0.0 { rel } else { t.len as f64 + rel };
    if k < 0.0 || k >= t.len as f64 {
        return Ok(Value::Undefined);
    }
    element(vm, &t, k as usize)
}

/// `fromIndex` for the searches: where to start, or None if there is nothing to search.
fn search_start(vm: &mut Vm, t: &Ta, args: Argv, last: bool) -> R<Option<f64>> {
    let len = t.len as f64;
    if t.len == 0 {
        return Ok(None);
    }
    let given = args.len >= 2;
    if !last {
        let n = to_integer(vm, vm.arg(args, 1))?;
        if n == f64::INFINITY {
            return Ok(None);
        }
        return Ok(Some(if n >= 0.0 { n } else { (len + n).max(0.0) }));
    }
    let n = if given {
        to_integer(vm, vm.arg(args, 1))?
    } else {
        len - 1.0
    };
    if n == f64::NEG_INFINITY {
        return Ok(None);
    }
    Ok(Some(if n >= 0.0 { n.min(len - 1.0) } else { len + n }))
}

/// `===` for the two kinds of element: a Number against a Number, a BigInt against a BigInt.
fn strictly_equal(vm: &mut Vm, v: Value, target: Value) -> R<bool> {
    match (v, target) {
        (Value::Number(a), Value::Number(b)) => Ok(a == b),
        (Value::BigInt(_), Value::BigInt(_)) => vm.strict_equals(v, target),
        _ => Ok(false),
    }
}

fn ta_includes(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let t = vm.validate_ta(this)?;
    let Some(from) = search_start(vm, &t, args, false)? else {
        return Ok(Value::Bool(false));
    };
    let target = vm.arg(args, 0);
    let mut k = from as usize;
    while k < t.len {
        let v = element(vm, &t, k)?;
        let hit = match (v, target) {
            (Value::Number(a), Value::Number(b)) => a == b || (a.is_nan() && b.is_nan()),
            (Value::Undefined, Value::Undefined) => true,
            (Value::BigInt(_), Value::BigInt(_)) => vm.strict_equals(v, target)?,
            _ => false,
        };
        if hit {
            return Ok(Value::Bool(true));
        }
        k += 1;
    }
    Ok(Value::Bool(false))
}

fn ta_index_of(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let t = vm.validate_ta(this)?;
    let Some(from) = search_start(vm, &t, args, false)? else {
        return Ok(Value::Number(-1.0));
    };
    let target = vm.arg(args, 0);
    if !matches!(target, Value::Number(_) | Value::BigInt(_)) {
        return Ok(Value::Number(-1.0));
    }
    let mut k = from as usize;
    // Elements past the current end (the buffer may have been detached) are not there.
    while k < t.len {
        let v = element(vm, &t, k)?;
        if strictly_equal(vm, v, target)? {
            return Ok(Value::Number(k as f64));
        }
        k += 1;
    }
    Ok(Value::Number(-1.0))
}

fn ta_last_index_of(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let t = vm.validate_ta(this)?;
    let Some(from) = search_start(vm, &t, args, true)? else {
        return Ok(Value::Number(-1.0));
    };
    let target = vm.arg(args, 0);
    if !matches!(target, Value::Number(_) | Value::BigInt(_)) {
        return Ok(Value::Number(-1.0));
    }
    if from < 0.0 {
        return Ok(Value::Number(-1.0));
    }
    let mut k = from as i64;
    while k >= 0 {
        let v = element(vm, &t, k as usize)?;
        if strictly_equal(vm, v, target)? {
            return Ok(Value::Number(k as f64));
        }
        k -= 1;
    }
    Ok(Value::Number(-1.0))
}

fn ta_join(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let t = vm.validate_ta(this)?;
    scoped(vm, |vm| {
        let sep = match vm.arg(args, 0) {
            Value::Undefined => vm.heap.new_str_from(",")?,
            s => vm.to_string(s)?,
        };
        join_elements(vm, &t, sep, |_, v| Ok(v))
    })
}

fn ta_to_locale_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let t = vm.validate_ta(this)?;
    let name = vm.heap.intern_permanent("toLocaleString")?;
    scoped(vm, |vm| {
        let sep = vm.heap.new_str_from(",")?;
        join_elements(vm, &t, sep, |vm, v| {
            let f = vm.get_value(v, Key::Atom(name))?;
            vm.call_value(f, v, &[])
        })
    })
}

/// The elements as text (what `f` makes of each, then `ToString`) with `sep` between them. An element
/// the array no longer reaches is empty. The caller's `scoped` drops the roots.
fn join_elements(vm: &mut Vm, t: &Ta, sep: Handle<Str>, mut f: impl FnMut(&mut Vm, Value) -> R<Value>) -> R<Value> {
    vm.temp_roots.push(Value::String(sep));
    let mut out = vm.heap.new_str_from("")?;
    vm.temp_roots.push(Value::String(out));
    let slot = vm.temp_roots.len() - 1;
    for k in 0..t.len {
        vm.room_each(k, MADE_BYTES);
        if k > 0 {
            out = vm.heap.concat(out, sep)?;
            vm.temp_roots[slot] = Value::String(out);
        }
        let v = element(vm, t, k)?;
        if !v.is_undefined() {
            let v = f(vm, v)?;
            let s = vm.to_string(v)?;
            // Making the digits is the larger part of the work.
            vm.heap.budget.charge(u64::from(vm.heap.str_len(s)))?;
            out = vm.heap.concat(out, s)?;
            vm.temp_roots[slot] = Value::String(out);
        }
    }
    Ok(Value::String(out))
}

// ---- writing in place ------------------------------------------------------------------------

fn ta_fill(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let t = vm.validate_ta_write(this)?;
    let n = vm.coerce_element(t.kind, vm.arg(args, 0))?;
    let len = t.len as f64;
    let start = relative(vm, vm.arg(args, 1), len, 0.0)?;
    let end = relative(vm, vm.arg(args, 2), len, len)?;
    let t = vm.validate_ta(this)?;
    let end = end.min(t.len as f64);
    if start < end {
        vm.heap.budget.charge((end - start) as u64)?;
        for k in start as usize..end as usize {
            vm.ta_write(&t, k, n);
        }
    }
    Ok(this)
}

fn ta_reverse(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let t = vm.validate_ta_write(this)?;
    vm.heap.budget.charge(t.len as u64)?;
    let (mut lo, mut hi) = (0usize, t.len);
    while lo + 1 < hi {
        hi -= 1;
        let (a, b) = (vm.ta_read(&t, lo), vm.ta_read(&t, hi));
        vm.ta_write(&t, lo, b);
        vm.ta_write(&t, hi, a);
        lo += 1;
    }
    Ok(this)
}

fn ta_copy_within(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let t = vm.validate_ta_write(this)?;
    let len = t.len as f64;
    let to = relative(vm, vm.arg(args, 0), len, 0.0)?;
    let from = relative(vm, vm.arg(args, 1), len, 0.0)?;
    let fin = relative(vm, vm.arg(args, 2), len, len)?;
    let count = (fin - from).min(len - to);
    if count > 0.0 {
        let t = vm.validate_ta(this)?;
        let len = t.len as f64;
        // The array may have shrunk while the arguments were read.
        let count = count.min(len - from).min(len - to);
        if count > 0.0 {
            let s = t.size();
            let (src, dst, n) = (
                t.offset + from as usize * s,
                t.offset + to as usize * s,
                count as usize * s,
            );
            vm.copy_bytes(t.buf, src, t.buf, dst, n)?;
        }
    }
    Ok(this)
}

fn ta_set(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let Value::Object(target_obj) = this else {
        return Err(vm.type_error("this is not a typed array"));
    };
    if vm.ta_of(target_obj).is_none() {
        return Err(vm.type_error("this is not a typed array"));
    }
    if vm.ta_immutable(target_obj) {
        return Err(vm.type_error("the ArrayBuffer is immutable"));
    }
    let offset = to_integer(vm, vm.arg(args, 1))?;
    if offset < 0.0 {
        return Err(vm.range_error("offset is out of bounds"));
    }
    let source = vm.arg(args, 0);
    let target = vm.ta_of(target_obj).unwrap();
    if target.oob {
        return Err(vm.type_error("the typed array is detached or out of bounds"));
    }
    if let Value::Object(so) = source {
        if let Some(s) = vm.ta_of(so) {
            if s.oob {
                return Err(vm.type_error("the source typed array is detached or out of bounds"));
            }
            if is_big_kind(s.kind) != is_big_kind(target.kind) {
                return Err(vm.type_error("Cannot mix BigInt and other types, use explicit conversions"));
            }
            if offset == f64::INFINITY || s.len as f64 + offset > target.len as f64 {
                return Err(vm.range_error("offset is out of bounds"));
            }
            vm.ta_copy(&s, &target, offset as usize)?;
            return Ok(Value::Undefined);
        }
    }
    let src = vm.to_object(source)?;
    vm.temp_roots.push(Value::Object(src));
    let r = (|| {
        let len = len_of(vm, src)?;
        if offset == f64::INFINITY || len + offset > target.len as f64 {
            return Err(vm.range_error("offset is out of bounds"));
        }
        for k in 0..len as usize {
            let v = get_i(vm, src, k as f64)?;
            room_to_store(vm, v);
            vm.ta_set_element(target.obj, Key::Index((offset as usize + k) as u32), v)?;
        }
        Ok(Value::Undefined)
    })();
    vm.temp_roots.pop();
    r
}

// ---- making new arrays ---------------------------------------------------------------------------

fn ta_slice(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let t = vm.validate_ta(this)?;
    let len = t.len as f64;
    let start = relative(vm, vm.arg(args, 0), len, 0.0)?;
    let end = relative(vm, vm.arg(args, 1), len, len)?;
    let count = (end - start).max(0.0);
    scoped(vm, |vm| {
        let a = species_create(vm, &t, &[Value::Number(count)], Access::Write)?;
        vm.temp_roots.push(Value::Object(a.obj));
        if count > 0.0 {
            let t = vm.validate_ta(this)?;
            let end = end.min(t.len as f64);
            let mut n = 0usize;
            let mut k = start as usize;
            if a.kind == t.kind {
                // Same element type: the bytes move as they are.
                let s = t.size();
                let end = end.max(start) as usize;
                let (from, at) = (t.offset + k * s, a.offset);
                let bytes = (end - k.min(end)) * s;
                if a.buf == t.buf {
                    // One byte at a time, forward: a species array may overlap this one, and then a
                    // byte already written is read again.
                    vm.heap.budget.charge(Budget::copy_fuel(bytes as u64))?;
                    if let Class::ArrayBuffer(b) = vm.heap.class_mut(a.buf) {
                        for i in 0..bytes.min(b.data.len().saturating_sub(at)) {
                            b.data[at + i] = b.data[from + i];
                        }
                    }
                } else {
                    let n = bytes.min(vm.buffer_len(a.buf).saturating_sub(at));
                    vm.copy_bytes(t.buf, from, a.buf, at, n)?;
                }
            } else {
                while (k as f64) < end {
                    let v = element(vm, &t, k)?;
                    vm.put_value(Value::Object(a.obj), Key::Index(n as u32), v, true)?;
                    k += 1;
                    n += 1;
                }
            }
        }
        Ok(Value::Object(a.obj))
    })
}

fn ta_subarray(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let t = this_ta_any(vm, this)?;
    let len = t.len as f64;
    let begin = relative(vm, vm.arg(args, 0), len, 0.0)?;
    let end_arg = vm.arg(args, 1);
    let end = relative(vm, end_arg, len, len)?;
    let new_len = (end - begin).max(0.0);
    let byte_offset = t.offset as f64 + begin * t.size() as f64;
    // A length-tracking array with no `end` makes a length-tracking subarray.
    let tracking = matches!(vm.heap.class(t.obj), Class::Typed { len, .. } if *len == LEN_AUTO);
    scoped(vm, |vm| {
        let a = if tracking && end_arg.is_undefined() {
            species_create(
                vm,
                &t,
                &[Value::Object(t.buf), Value::Number(byte_offset)],
                Access::Read,
            )?
        } else {
            species_create(
                vm,
                &t,
                &[Value::Object(t.buf), Value::Number(byte_offset), Value::Number(new_len)],
                Access::Read,
            )?
        };
        Ok(Value::Object(a.obj))
    })
}

fn ta_to_reversed(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let t = vm.validate_ta(this)?;
    vm.heap.budget.charge(t.len as u64)?;
    let a = vm.make_typed(t.kind, t.len, None)?;
    for i in 0..t.len {
        let n = vm.ta_read(&t, t.len - 1 - i);
        vm.ta_write(&a, i, n);
    }
    Ok(Value::Object(a.obj))
}

fn ta_with(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let t = vm.validate_ta(this)?;
    let rel = to_integer(vm, vm.arg(args, 0))?;
    let idx = if rel >= 0.0 { rel } else { t.len as f64 + rel };
    let n = vm.coerce_element(t.kind, vm.arg(args, 1))?;
    let live = vm.ta_of(t.obj).map_or(0, |x| x.len);
    if idx < 0.0 || idx >= live as f64 {
        return Err(vm.range_error("Invalid typed array index"));
    }
    vm.heap.budget.charge(t.len as u64)?;
    let a = vm.make_typed(t.kind, t.len, None)?;
    for i in 0..t.len {
        let n = if i == idx as usize {
            n
        } else {
            vm.ta_element_raw(&t, i)?
        };
        vm.ta_write(&a, i, n);
    }
    Ok(Value::Object(a.obj))
}

impl Vm {
    /// Element `i`; once the array has shrunk or been detached it reads as `undefined`, which a
    /// numeric array stores as NaN (0 in an integer one) and a BigInt array refuses.
    fn ta_element_raw(&mut self, t: &Ta, i: usize) -> R<Raw> {
        match self.ta_of(t.obj) {
            Some(now) if i < now.len => Ok(self.ta_read(&now, i)),
            _ if is_big_kind(t.kind) => Err(self.type_error("Cannot convert undefined to a BigInt")),
            _ => Ok(Raw::N(f64::NAN)),
        }
    }
}

// ---- sorting ----------------------------------------------------------------------------------------

/// Sort elements of an integer type whose order is the order wanted, after `key` and before `back`.
macro_rules! sort_as {
    ($t:ty, $bytes:expr, $key:expr, $back:expr) => {{
        const SIZE: usize = <$t>::BITS as usize / 8;
        let key: fn($t) -> $t = $key;
        let back: fn($t) -> $t = $back;
        let read = |b: &[u8]| key(<$t>::from_le_bytes(b.try_into().expect("one element")));
        let mut v: Vec<$t> = $bytes.chunks_exact(SIZE).map(read).collect();
        v.sort_unstable();
        for (b, x) in $bytes.chunks_exact_mut(SIZE).zip(v) {
            b.copy_from_slice(&back(x).to_le_bytes());
        }
    }};
}

/// `sort_as` for a floating-point type: with the sign bit flipped, and all bits of a negative number, the
/// patterns order as the numbers do, -0 before +0. `$nan` is the pattern a NaN is stored as, above Infinity.
macro_rules! sort_floats {
    ($t:ty, $bytes:expr, $nan:expr, $inf:expr) => {{
        const SIGN: $t = 1 << (<$t>::BITS - 1);
        sort_as!(
            $t,
            $bytes,
            |x| {
                let x = if x & !SIGN > $inf { $nan } else { x };
                if x & SIGN != 0 {
                    !x
                } else {
                    x | SIGN
                }
            },
            |x| if x & SIGN != 0 { x & !SIGN } else { !x }
        )
    }};
}

/// Sort the elements in `bytes` in the order `sort` has without a comparator: by value, -0 before +0, NaN
/// last. Equal elements are the same bytes, so the sort need not be stable.
fn sort_bytes(kind: u8, bytes: &mut [u8]) {
    const TOP32: u32 = 1 << 31;
    const TOP64: u64 = 1 << 63;
    match kind {
        0 => sort_as!(u8, bytes, |x| x ^ 0x80, |x| x ^ 0x80),
        1 | 2 => bytes.sort_unstable(),
        3 => sort_as!(u16, bytes, |x| x ^ 0x8000, |x| x ^ 0x8000),
        4 => sort_as!(u16, bytes, |x| x, |x| x),
        5 => sort_as!(u32, bytes, |x| x ^ TOP32, |x| x ^ TOP32),
        6 => sort_as!(u32, bytes, |x| x, |x| x),
        7 => sort_floats!(u32, bytes, 0x7fc0_0000, 0x7f80_0000),
        9 => sort_as!(u64, bytes, |x| x ^ TOP64, |x| x ^ TOP64),
        10 => sort_as!(u64, bytes, |x| x, |x| x),
        11 => sort_floats!(u16, bytes, crate::float16::NAN, 0x7c00),
        _ => sort_floats!(u64, bytes, 0x7ff8_0000_0000_0000, 0x7ff0_0000_0000_0000),
    }
}

/// What `sort_bytes` costs for `n` elements: one for each, which is read and written back, and a scan of
/// one unit for each comparison the sort may make.
fn sort_fuel(n: usize) -> u64 {
    let n = n as u64;
    n + Budget::copy_fuel(n * u64::from(n.checked_ilog2().unwrap_or(0) + 1))
}

/// Sort the elements of `t` in place, with no comparator.
fn sort_default(vm: &mut Vm, t: &Ta) -> R<()> {
    vm.heap.budget.charge(sort_fuel(t.len))?;
    let n = t.len * t.size();
    vm.room_beside(Value::Object(t.obj), n as u64);
    vm.heap.budget.check_fits(n as u64)?;
    let mut bytes = vm.take_bytes(t.buf);
    sort_bytes(t.kind, &mut bytes[t.offset..t.offset + n]);
    vm.put_bytes(t.buf, bytes);
    Ok(())
}

/// Bytes per element of the two lists a sort with a comparator works in.
const SORT_ENTRY: u64 = 32;

/// The elements of `t` in the order `cmp` gives: a stable merge sort, since the comparator can throw. It can
/// sort something itself as well, so the lists count until this is done; then the result is to be used at once.
fn sorted_by(vm: &mut Vm, cmp: Value, t: &Ta) -> R<Vec<Raw>> {
    vm.heap.budget.charge(t.len as u64)?;
    let bytes = SORT_ENTRY * t.len as u64;
    vm.make_room(bytes);
    with_external(vm, bytes, |vm| merge_elements(vm, cmp, t))
}

fn merge_elements(vm: &mut Vm, cmp: Value, t: &Ta) -> R<Vec<Raw>> {
    let n = t.len;
    let mut items: Vec<Raw> = (0..n).map(|i| vm.ta_read(t, i)).collect();
    let mut buf = items.clone();
    let mut width = 1;
    while width < n {
        let mut i = 0;
        while i < n {
            let mid = (i + width).min(n);
            let hi = (i + 2 * width).min(n);
            let (mut l, mut r, mut o) = (i, mid, i);
            while l < mid && r < hi {
                vm.heap.budget.charge(1)?;
                // Making a value never collects, and the call roots its arguments.
                vm.last_room(MADE_BYTES);
                let x = vm.raw_value(items[l])?;
                let y = vm.raw_value(items[r])?;
                let c = vm.call_value(cmp, Value::Undefined, &[x, y])?;
                let c = vm.to_number(c)?;
                if c > 0.0 {
                    buf[o] = items[r];
                    r += 1;
                } else {
                    buf[o] = items[l];
                    l += 1;
                }
                o += 1;
            }
            while l < mid {
                buf[o] = items[l];
                l += 1;
                o += 1;
            }
            while r < hi {
                buf[o] = items[r];
                r += 1;
                o += 1;
            }
            i += 2 * width;
        }
        std::mem::swap(&mut items, &mut buf);
        width *= 2;
    }
    Ok(items)
}

fn sort_comparator(vm: &mut Vm, args: Argv) -> R<Value> {
    let cmp = vm.arg(args, 0);
    if !cmp.is_undefined() && !vm.is_callable(cmp) {
        return Err(vm.type_error("The comparison function must be either a function or undefined"));
    }
    Ok(cmp)
}

fn ta_sort(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let cmp = sort_comparator(vm, args)?;
    let t = vm.validate_ta_write(this)?;
    if cmp.is_undefined() {
        sort_default(vm, &t)?;
        return Ok(this);
    }
    let items = sorted_by(vm, cmp, &t)?;
    // The comparator may have shrunk or detached the array: write what still fits.
    if let Some(now) = vm.ta_of(t.obj) {
        for (i, n) in items.into_iter().enumerate().take(now.len) {
            vm.ta_write(&now, i, n);
        }
    }
    Ok(this)
}

fn ta_to_sorted(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let cmp = sort_comparator(vm, args)?;
    let t = vm.validate_ta(this)?;
    let a = vm.make_typed(t.kind, t.len, None)?;
    if cmp.is_undefined() {
        vm.ta_copy(&t, &a, 0)?;
        sort_default(vm, &a)?;
        return Ok(Value::Object(a.obj));
    }
    let items = vm.with_root(Value::Object(a.obj), |vm| sorted_by(vm, cmp, &t))?;
    for (i, n) in items.into_iter().enumerate() {
        vm.ta_write(&a, i, n);
    }
    Ok(Value::Object(a.obj))
}
