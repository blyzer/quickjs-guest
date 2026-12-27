//! `Array` and `Array.prototype`.
//!
//! The methods are written against the abstract operations (`Get`, `Set`, `HasProperty`,
//! `DeleteProperty`), as the specification is, so they work on any array-like object. Indices
//! are `f64` because an array-like's length may reach 2^53 - 1; a key beyond the 2^32 - 2
//! array-index range is a name.
//!
//! Not here yet: `entries`, `keys`, `values` and `Array.from` over iterables (no iterators or
//! symbols yet), `Symbol.species` and `Symbol.isConcatSpreadable` (no symbols).

use super::desc::Desc;
use super::props::DENSE_GAP;
use super::props::PROP_BYTES;
use super::{Argv, Key, NativeFn, QuickFn, Vm, R};
use crate::arena::Handle;
use crate::budget::Budget;
use crate::shape::PropFlags;
use crate::value::{list, list_step, Class, Obj, Value, BIG_BASE, OBJ_BASE, SLOT_BYTES, STR_BASE};

const MAX_SAFE: f64 = 9007199254740991.0;
/// Deepest nesting `flat` follows before it gives up with a `RangeError`.
const MAX_FLATTEN_DEPTH: u32 = 100;

// ---- abstract operations ---------------------------------------------------------

pub(super) fn to_integer(vm: &mut Vm, v: Value) -> R<f64> {
    let n = vm.to_number(v)?;
    Ok(if n.is_nan() {
        0.0
    } else if n.is_infinite() {
        n
    } else {
        n.trunc() + 0.0
    })
}

pub(super) fn to_length(vm: &mut Vm, v: Value) -> R<f64> {
    let n = to_integer(vm, v)?;
    Ok(n.clamp(0.0, MAX_SAFE))
}

fn name_key(vm: &mut Vm, s: &str) -> R<Key> {
    Ok(Key::Atom(vm.heap.intern_permanent(s)?))
}

pub(super) fn len_of(vm: &mut Vm, o: Handle<Obj>) -> R<f64> {
    let v = vm.get_obj(o, Key::Atom(vm.atoms.length), Value::Object(o))?;
    to_length(vm, v)
}

/// The first number that is no index.
const INDEX_END: f64 = 4294967295.0;

/// The most that the name of an index takes: its text of 16 digits, and the atom.
const INDEX_NAME_BYTES: u64 = crate::atom::ATOM_BASE + STR_BASE + 2 * 16 + 8;

/// The name that a number past the last index is as a key, for one operation on an object, which could run script: `v`, the
/// value for the element, is all that the caller need not keep. A loop makes one after another, and they are garbage.
fn name_of_index(vm: &mut Vm, i: f64, v: Value) -> R<Key> {
    vm.heap.budget.charge(6)?;
    vm.room_each_beside(v, (i % 4294967296.0) as usize, INDEX_NAME_BYTES);
    vm.to_key_once(Value::Number(i))
}

/// What finding an element takes more where it is a property: the text of its index is made and hashed.
const BY_TEXT_FUEL: u64 = 2;

/// Whether `o` keeps its elements as properties. (A sparse array does too, for the price of the others.)
#[inline]
fn is_by_text(vm: &Vm, o: Handle<Obj>) -> bool {
    !matches!(
        vm.heap.class(o),
        Class::Array { .. } | Class::Typed { .. } | Class::Primitive(_) | Class::Proxy { .. } | Class::Namespace(_)
    )
}

#[inline]
pub(super) fn get_i(vm: &mut Vm, o: Handle<Obj>, i: f64) -> R<Value> {
    if i < INDEX_END {
        let v = vm.heap.array_dense_get(o, i as usize);
        if !matches!(v, Value::Empty) {
            vm.heap.budget.charge_each(2)?;
            return Ok(v);
        }
    }
    get_slow(vm, o, i)
}

#[inline(never)]
fn get_slow(vm: &mut Vm, o: Handle<Obj>, i: f64) -> R<Value> {
    if vm.heap.budget.is_tight() {
        room_to_read(vm, o);
    }
    let k = if i < INDEX_END {
        let more = if is_by_text(vm, o) { BY_TEXT_FUEL } else { 0 };
        vm.heap.budget.charge(1 + more)?;
        Key::Index(i as u32)
    } else {
        vm.heap.budget.charge(1)?;
        name_of_index(vm, i, Value::Undefined)?
    };
    vm.get_obj(o, k, Value::Object(o))
}

/// Reading an element of a string or a typed array can make its value. As a getter could run here, the caller keeps `o` and all
/// that it goes on with.
#[cold]
#[inline(never)]
fn room_to_read(vm: &mut Vm, o: Handle<Obj>) {
    if (vm.lacks_last_room(MADE_BYTES) || vm.is_eager()) && !matches!(vm.heap.class(o), Class::Array { .. }) {
        vm.collect_for(MADE_BYTES);
    }
}

#[inline]
fn has_i(vm: &mut Vm, o: Handle<Obj>, i: f64) -> R<bool> {
    if i < INDEX_END {
        return vm.has_property(o, Key::Index(i as u32));
    }
    has_named(vm, o, i)
}

/// `has_i`, and `get_i` if it has. An element that an array holds itself is found at once, for the same price.
#[inline]
fn at_i(vm: &mut Vm, o: Handle<Obj>, i: f64) -> R<Option<Value>> {
    if i < INDEX_END {
        let v = vm.heap.array_dense_get(o, i as usize);
        if !matches!(v, Value::Empty) {
            vm.heap.budget.charge_each(3)?;
            return Ok(Some(v));
        }
    }
    find_i(vm, o, i)
}

#[inline(never)]
fn find_i(vm: &mut Vm, o: Handle<Obj>, i: f64) -> R<Option<Value>> {
    let one_look = !matches!(
        vm.heap.class(o),
        Class::Proxy { .. } | Class::Typed { .. } | Class::Primitive(_) | Class::Namespace(_)
    );
    let found = if one_look && i < INDEX_END {
        // The same steps, but what the object has itself is looked up once. One that is no array finds it by the text
        // of the index, which is made and hashed.
        let k = Key::Index(i as u32);
        vm.heap
            .budget
            .charge(1 + if is_by_text(vm, o) { BY_TEXT_FUEL } else { 0 })?;
        match vm.own_prop_ordinary(o, k)? {
            Some(p) if !p.accessor => {
                vm.heap.budget.charge_each(2)?;
                return Ok(Some(p.value));
            }
            Some(_) => true,
            None => match vm.heap.proto_of(o) {
                Some(p) => vm.has_property(p, k)?,
                None => false,
            },
        }
    } else {
        has_i(vm, o, i)?
    };
    Ok(if found { Some(get_i(vm, o, i)?) } else { None })
}

#[cold]
#[inline(never)]
fn has_named(vm: &mut Vm, o: Handle<Obj>, i: f64) -> R<bool> {
    let k = name_of_index(vm, i, Value::Undefined)?;
    vm.has_property(o, k)
}

fn set_key(vm: &mut Vm, o: Handle<Obj>, k: Key, v: Value) -> R<()> {
    if vm.set_obj(o, k, v)? {
        Ok(())
    } else {
        let t = vm.key_text(k);
        Err(vm.type_error(&format!("Cannot assign to read only property '{t}' of object")))
    }
}

#[inline]
fn set_i(vm: &mut Vm, o: Handle<Obj>, i: f64, v: Value) -> R<()> {
    room_for_element(vm, o, i, v);
    vm.heap.budget.charge(1 + u64::from(is_by_text(vm, o)))?;
    if i < INDEX_END {
        return set_key(vm, o, Key::Index(i as u32), v);
    }
    set_named(vm, o, i, v)
}

#[cold]
#[inline(never)]
fn set_named(vm: &mut Vm, o: Handle<Obj>, i: f64, v: Value) -> R<()> {
    let k = name_of_index(vm, i, v)?;
    set_key(vm, o, k, v)
}

fn set_len(vm: &mut Vm, o: Handle<Obj>, n: f64) -> R<()> {
    set_key(vm, o, Key::Atom(vm.atoms.length), Value::Number(n))
}

fn del_i(vm: &mut Vm, o: Handle<Obj>, i: f64) -> R<()> {
    vm.heap.budget.charge(1)?;
    let k = if i < INDEX_END {
        Key::Index(i as u32)
    } else {
        name_of_index(vm, i, Value::Undefined)?
    };
    if vm.delete_property(o, k)? {
        Ok(())
    } else {
        let t = vm.key_text(k);
        Err(vm.type_error(&format!("Cannot delete property '{t}' of object")))
    }
}

/// `CreateDataPropertyOrThrow(o, i, v)`.
pub(super) fn create_i(vm: &mut Vm, o: Handle<Obj>, i: f64, v: Value) -> R<()> {
    // Any element that a dense array has can be redefined, and it takes the next one if it is extensible.
    if i < INDEX_END && vm.heap.array_put(o, i as usize, v, 1) {
        return Ok(());
    }
    vm.heap.budget.charge(1)?;
    if i < INDEX_END {
        return vm.define_or_throw(o, Key::Index(i as u32), &Desc::data(v, PropFlags::DEFAULT));
    }
    create_named(vm, o, i, v)
}

#[cold]
#[inline(never)]
fn create_named(vm: &mut Vm, o: Handle<Obj>, i: f64, v: Value) -> R<()> {
    let k = name_of_index(vm, i, v)?;
    vm.define_or_throw(o, k, &Desc::data(v, PropFlags::DEFAULT))
}

/// What a loop takes for each value that it gets from native code and puts in an array: a pair with its slot, and the
/// result object of the iterator it came from.
pub(super) const MADE_BYTES: u64 = 2 * OBJ_BASE + 11 * SLOT_BYTES;

/// A loop is about to give `o` an element `i` with the value `v`, which it only copies: now and then it asks for the room
/// of the next ones. All else that the caller goes on with has to be rooted.
#[inline(always)]
fn room_for_element(vm: &mut Vm, o: Handle<Obj>, i: f64, v: Value) {
    if vm.is_room_turn(i as u32 as usize) || vm.lacks_last_room(PROP_BYTES) {
        room_for_next(vm, o, i as usize, v);
    }
}

#[inline(never)]
fn room_for_next(vm: &mut Vm, o: Handle<Obj>, i: usize, v: Value) {
    let each = match vm.heap.class(o) {
        Class::Array { elems, sparse, .. } if !sparse && i <= elems.len() => {
            if i < elems.len() && !vm.is_eager() {
                return;
            }
            SLOT_BYTES
        }
        // Storing a boolean or a text can make a BigInt.
        Class::Typed { .. } if matches!(v, Value::Number(_) | Value::BigInt(_)) && !vm.is_eager() => return,
        Class::Typed { .. } => BIG_BASE + SLOT_BYTES,
        _ => PROP_BYTES,
    };
    vm.room_each_beside(v, i, each);
}

#[inline(never)]
fn room_for_made(vm: &mut Vm, o: Handle<Obj>, i: usize, v: Value) {
    vm.room_each_beside(v, i, MADE_BYTES);
    if vm.lacks_last_room(PROP_BYTES) {
        room_for_next(vm, o, i, v);
    }
}

/// `create_i` in a loop over all the elements.
#[inline(always)]
fn add_i(vm: &mut Vm, o: Handle<Obj>, i: f64, v: Value) -> R<()> {
    room_for_element(vm, o, i, v);
    create_i(vm, o, i, v)
}

/// `add_i` where native code makes the values.
#[inline(always)]
fn add_made_i(vm: &mut Vm, o: Handle<Obj>, i: f64, v: Value) -> R<()> {
    if vm.is_room_turn(i as u32 as usize) || vm.heap.budget.is_tight() {
        room_for_made(vm, o, i as usize, v);
    }
    create_i(vm, o, i, v)
}

/// The elements of `o` from some place on are about to move up by `by`, the last one first.
fn room_to_move_up(vm: &mut Vm, o: Handle<Obj>, by: usize) -> R<()> {
    vm.make_room(SLOT_BYTES * by as u64);
    let len = vm.heap.array_dense_len(o);
    if by > DENSE_GAP && plain_dense_array(vm, o) && len + by < (1 << 28) {
        // The first write is far past the end: without the holes in between the elements would become properties.
        vm.heap.array_resize(o, len + by)?;
    }
    Ok(())
}

/// `IsArray`, which sees through a proxy.
fn is_array(vm: &mut Vm, v: Value) -> R<bool> {
    vm.is_array(v)
}

pub(super) fn is_constructor(vm: &Vm, v: Value) -> bool {
    matches!(v, Value::Object(h) if vm.is_constructor(h))
}

/// `ArrayCreate(len)`.
pub(super) fn array_create(vm: &mut Vm, len: f64) -> R<Handle<Obj>> {
    if len > 4294967295.0 {
        return Err(vm.range_error("Invalid array length"));
    }
    vm.make_room(length_bytes(len as u32));
    let a = vm.new_array(Vec::new())?;
    new_length(vm, a, len as u32)?;
    Ok(a)
}

/// `ArraySpeciesCreate(original, len)`: `original.constructor[@@species]` decides the class
/// of the result. There is one realm, so the cross-realm `%Array%` rule does not arise.
fn species_create(vm: &mut Vm, o: Handle<Obj>, len: f64) -> R<Handle<Obj>> {
    if !is_array(vm, Value::Object(o))? {
        return array_create(vm, len);
    }
    let mut c = vm.get_obj(o, Key::Atom(vm.atoms.constructor), Value::Object(o))?;
    vm.temp_roots.push(c);
    if let Value::Object(co) = c {
        let species = Key::Atom(vm.realm.sym.species);
        c = vm.get_obj(co, species, c)?;
        if matches!(c, Value::Null) {
            c = Value::Undefined;
        }
        vm.temp_roots.push(c);
    }
    match c {
        Value::Undefined | Value::Empty => array_create(vm, len),
        _ if is_constructor(vm, c) => construct_with_len(vm, c, len),
        _ => Err(vm.type_error("object.constructor[Symbol.species] is not a constructor")),
    }
}

/// `IsConcatSpreadable(v)`.
fn is_concat_spreadable(vm: &mut Vm, v: Value) -> R<bool> {
    let Value::Object(h) = v else { return Ok(false) };
    let key = Key::Atom(vm.realm.sym.is_concat_spreadable);
    let s = vm.get_obj(h, key, v)?;
    if !matches!(s, Value::Undefined | Value::Empty) {
        return Ok(vm.to_boolean(s));
    }
    is_array(vm, v)
}

fn species_getter(_: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(this)
}

/// Run `f` and drop whatever it rooted, on success and on error alike.
fn scope<T>(vm: &mut Vm, f: impl FnOnce(&mut Vm) -> R<T>) -> R<T> {
    let keep = vm.temp_roots.len();
    let r = f(vm);
    vm.temp_roots.truncate(keep);
    r
}

/// `ToObject(this)`, kept alive for the whole call.
fn with_this(vm: &mut Vm, this: Value, f: impl FnOnce(&mut Vm, Handle<Obj>) -> R<Value>) -> R<Value> {
    scope(vm, |vm| {
        let o = vm.to_object(this)?;
        vm.temp_roots.push(Value::Object(o));
        f(vm, o)
    })
}

/// A new list for values that native code collects: an array no script sees, which one root keeps until the
/// caller's scope ends. Its bytes count as it grows, and it grows the heap, so the collections that look
/// through it come less often the longer it is. A root for each value would do neither.
pub(super) fn new_list(vm: &mut Vm) -> R<Handle<Obj>> {
    let list = vm.new_array(Vec::new())?;
    vm.temp_roots.push(Value::Object(list));
    Ok(list)
}

/// Append to a list. A list filled this way costs what `new_array` charges for as many elements.
#[inline]
pub(super) fn list_push(vm: &mut Vm, list: Handle<Obj>, v: Value) -> R<()> {
    let n = vm.heap.array_len(list);
    let (bytes, step) = (OBJ_BASE + crate::value::list(n, SLOT_BYTES), list_step(n, SLOT_BYTES));
    let fuel = Budget::alloc_fuel(bytes + step) - Budget::alloc_fuel(bytes);
    vm.heap.budget.charge(fuel)?;
    vm.heap.budget.reserve(step)?;
    if let Class::Array { elems, len, .. } = vm.heap.class_mut(list) {
        elems.push(v);
        *len = elems.len() as u32;
    }
    Ok(())
}

/// Run `f` with `bytes` counted for what it keeps outside the heap, and give them back however it ends.
pub(super) fn with_external<T>(vm: &mut Vm, bytes: u64, f: impl FnOnce(&mut Vm) -> R<T>) -> R<T> {
    vm.heap.reserve_external(bytes)?;
    let r = f(vm);
    vm.heap.budget.release_external(bytes);
    r
}

fn callback(vm: &mut Vm, args: Argv) -> R<(Value, Value)> {
    let f = vm.arg(args, 0);
    if !vm.is_callable(f) {
        let what = vm.describe(f);
        return Err(vm.type_error(&format!("{what} is not a function")));
    }
    Ok((f, vm.arg(args, 1)))
}

/// A relative index argument (`start`, `end`, ...) clamped into `0..=len`.
fn rel_index(vm: &mut Vm, v: Value, len: f64, if_undefined: f64) -> R<f64> {
    if v.is_undefined() {
        return Ok(if_undefined);
    }
    let r = to_integer(vm, v)?;
    Ok(if r < 0.0 { (len + r).max(0.0) } else { r.min(len) })
}

/// The callback of `forEach` and its like, with `f`, `this_arg` and `o` the method's own, which are roots. So
/// is `a` if the caller goes on with it.
fn call3(vm: &mut Vm, f: Value, this_arg: Value, a: Value, i: f64, o: Handle<Obj>) -> R<Value> {
    vm.call_held(f, this_arg, &[a, Value::Number(i), Value::Object(o)])
}

pub(super) fn same_value_zero(vm: &mut Vm, a: Value, b: Value) -> R<bool> {
    if let (Value::Number(x), Value::Number(y)) = (a, b) {
        if x.is_nan() && y.is_nan() {
            return Ok(true);
        }
    }
    vm.strict_equals(a, b)
}

// ---- the constructor ---------------------------------------------------------------

/// Give a fresh, empty array the length `n`: holes are materialized only for a modest `n`,
/// since a huge length costs nothing until elements exist.
/// What `new_length` fills with holes.
fn length_bytes(n: u32) -> u64 {
    if n as usize <= DENSE_GAP {
        list(n as usize, SLOT_BYTES)
    } else {
        0
    }
}

fn new_length(vm: &mut Vm, a: Handle<Obj>, n: u32) -> R<()> {
    if n as usize <= DENSE_GAP {
        vm.heap.array_resize(a, n as usize)?;
    }
    vm.heap.array_set_length(a, n);
    Ok(())
}

fn array_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    let items = vm.args_vec(args);
    let o = match (construct, this) {
        (true, Value::Object(o)) => {
            vm.heap.set_class(o, Class::array(Vec::new()));
            o
        }
        _ => vm.new_array(Vec::new())?,
    };
    if let [Value::Number(n)] = items.as_slice() {
        let len = super::ops::to_uint32(*n);
        if len as f64 != *n {
            return Err(vm.range_error("Invalid array length"));
        }
        vm.room_beside(Value::Object(o), length_bytes(len));
        new_length(vm, o, len)?;
    } else {
        vm.room_beside(Value::Object(o), list(items.len(), SLOT_BYTES));
        vm.heap.array_resize(o, items.len())?;
        for (i, v) in items.iter().enumerate() {
            vm.heap.array_set(o, i, *v)?;
        }
    }
    Ok(Value::Object(o))
}

fn is_array_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    Ok(Value::Bool(is_array(vm, v)?))
}

/// `new C(len)` when `this` is a constructor, otherwise a plain array.
fn construct_with_len(vm: &mut Vm, c: Value, len: f64) -> R<Handle<Obj>> {
    if is_constructor(vm, c) {
        match vm.construct_value(c, &[Value::Number(len)])? {
            Value::Object(o) => Ok(o),
            _ => Err(vm.type_error("constructor did not return an object")),
        }
    } else {
        array_create(vm, len)
    }
}

fn array_of(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let items = vm.args_vec(args);
    scope(vm, |vm| {
        let a = construct_with_len(vm, this, items.len() as f64)?;
        vm.temp_roots.push(Value::Object(a));
        for (i, v) in items.iter().enumerate() {
            add_i(vm, a, i as f64, *v)?;
        }
        set_len(vm, a, items.len() as f64)?;
        Ok(Value::Object(a))
    })
}

fn array_from(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let items = vm.arg(args, 0);
    let mapfn = vm.arg(args, 1);
    let this_arg = vm.arg(args, 2);
    let mapping = !mapfn.is_undefined();
    if mapping && !vm.is_callable(mapfn) {
        let what = vm.describe(mapfn);
        return Err(vm.type_error(&format!("{what} is not a function")));
    }
    scope(vm, |vm| {
        let src = vm.to_object(items)?;
        vm.temp_roots.push(Value::Object(src));
        // An iterable: `C` is constructed with no arguments and the iterator is drained.
        // Anything else is an array-like: `new C(len)`.
        let method = vm.get_value(items, Key::Atom(vm.realm.sym.iterator))?;
        if !matches!(method, Value::Undefined | Value::Null) {
            // A getter can have made the method just now, and the constructor can run anything.
            vm.temp_roots.push(method);
            // The result object is made before the iterator is requested.
            let a = if is_constructor(vm, this) {
                match vm.construct_value(this, &[])? {
                    Value::Object(o) => o,
                    _ => return Err(vm.type_error("constructor did not return an object")),
                }
            } else {
                array_create(vm, 0.0)?
            };
            vm.temp_roots.push(Value::Object(a));
            let (it, next) = vm.get_iterator_with(items, method)?;
            vm.temp_roots.push(it);
            vm.temp_roots.push(next);
            let mut k = 0.0;
            vm.iterate_from(it, next, |vm, v| {
                let mut v = v;
                if mapping {
                    v = vm.call_value(mapfn, this_arg, &[v, Value::Number(k)])?;
                }
                add_made_i(vm, a, k, v)?;
                k += 1.0;
                Ok(())
            })?;
            set_len(vm, a, k)?;
            return Ok(Value::Object(a));
        }
        let len = len_of(vm, src)?;
        let a = construct_with_len(vm, this, len)?;
        vm.temp_roots.push(Value::Object(a));
        let mut k = 0.0;
        while k < len {
            let mut v = get_i(vm, src, k)?;
            if mapping {
                v = vm.call_value(mapfn, this_arg, &[v, Value::Number(k)])?;
            }
            add_made_i(vm, a, k, v)?;
            k += 1.0;
        }
        set_len(vm, a, len)?;
        Ok(Value::Object(a))
    })
}

// ---- Array.prototype: reading ---------------------------------------------------------

fn at(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let rel = to_integer(vm, vm.arg(args, 0))?;
        let k = if rel >= 0.0 { rel } else { len + rel };
        if k < 0.0 || k >= len {
            return Ok(Value::Undefined);
        }
        get_i(vm, o, k)
    })
}

fn join_values(vm: &mut Vm, o: Handle<Obj>, sep: Value) -> R<Value> {
    let len = len_of(vm, o)?;
    let sep = if sep.is_undefined() {
        vm.heap.new_str_from(",")?
    } else {
        vm.to_string(sep)?
    };
    vm.temp_roots.push(Value::String(sep));
    let mut out = vm.heap.new_str_from("")?;
    vm.temp_roots.push(Value::String(out));
    let slot = vm.temp_roots.len() - 1;
    let mut k = 0.0;
    while k < len {
        vm.room_each(k as u32 as usize, MADE_BYTES);
        if k > 0.0 {
            out = vm.heap.concat(out, sep)?;
            vm.temp_roots[slot] = Value::String(out);
        }
        let v = get_i(vm, o, k)?;
        if !matches!(v, Value::Undefined | Value::Null | Value::Empty) {
            let s = vm.to_string(v)?;
            out = vm.heap.concat(out, s)?;
            vm.temp_roots[slot] = Value::String(out);
        }
        k += 1.0;
    }
    Ok(Value::String(out))
}

fn join(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| join_values(vm, o, vm.arg(args, 0)))
}

fn to_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let k = name_key(vm, "join")?;
        let f = vm.get_obj(o, k, Value::Object(o))?;
        if vm.is_callable(f) {
            vm.call_value(f, Value::Object(o), &[])
        } else {
            // The intrinsic `%Object.prototype.toString%`, whatever that property holds now.
            super::realm::object_to_string(vm, Value::Object(o), Argv { base: 0, len: 0 }, false)
        }
    })
}

fn to_locale_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let sep = vm.heap.new_str_from(",")?;
        vm.temp_roots.push(Value::String(sep));
        let mut out = vm.heap.new_str_from("")?;
        vm.temp_roots.push(Value::String(out));
        let slot = vm.temp_roots.len() - 1;
        let method = name_key(vm, "toLocaleString")?;
        let mut k = 0.0;
        while k < len {
            vm.room_each(k as u32 as usize, MADE_BYTES);
            if k > 0.0 {
                out = vm.heap.concat(out, sep)?;
                vm.temp_roots[slot] = Value::String(out);
            }
            let v = get_i(vm, o, k)?;
            if !matches!(v, Value::Undefined | Value::Null | Value::Empty) {
                let f = vm.get_value(v, method)?;
                let r = vm.call_value(f, v, &[])?;
                let s = vm.to_string(r)?;
                out = vm.heap.concat(out, s)?;
                vm.temp_roots[slot] = Value::String(out);
            }
            k += 1.0;
        }
        Ok(Value::String(out))
    })
}

fn index_of(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        if len == 0.0 {
            return Ok(Value::Number(-1.0));
        }
        let n = to_integer(vm, vm.arg(args, 1))?;
        if n == f64::INFINITY {
            return Ok(Value::Number(-1.0));
        }
        let mut k = if n >= 0.0 { n } else { (len + n).max(0.0) };
        let target = vm.arg(args, 0);
        while k < len {
            if let Some(v) = at_i(vm, o, k)? {
                if vm.strict_equals(v, target)? {
                    return Ok(Value::Number(k));
                }
            }
            k += 1.0;
        }
        Ok(Value::Number(-1.0))
    })
}

fn last_index_of(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        if len == 0.0 {
            return Ok(Value::Number(-1.0));
        }
        let n = if args.len > 1 {
            to_integer(vm, vm.arg(args, 1))?
        } else {
            len - 1.0
        };
        if n == f64::NEG_INFINITY {
            return Ok(Value::Number(-1.0));
        }
        let mut k = if n >= 0.0 { n.min(len - 1.0) } else { len + n };
        let target = vm.arg(args, 0);
        while k >= 0.0 {
            if let Some(v) = at_i(vm, o, k)? {
                if vm.strict_equals(v, target)? {
                    return Ok(Value::Number(k));
                }
            }
            k -= 1.0;
        }
        Ok(Value::Number(-1.0))
    })
}

fn includes(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        if len == 0.0 {
            return Ok(Value::Bool(false));
        }
        let n = to_integer(vm, vm.arg(args, 1))?;
        if n == f64::INFINITY {
            return Ok(Value::Bool(false));
        }
        let mut k = if n >= 0.0 { n } else { (len + n).max(0.0) };
        let target = vm.arg(args, 0);
        while k < len {
            let v = get_i(vm, o, k)?;
            if same_value_zero(vm, v, target)? {
                return Ok(Value::Bool(true));
            }
            k += 1.0;
        }
        Ok(Value::Bool(false))
    })
}

fn slice(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let start = rel_index(vm, vm.arg(args, 0), len, 0.0)?;
        let end = rel_index(vm, vm.arg(args, 1), len, len)?;
        let count = (end - start).max(0.0);
        let a = species_create(vm, o, count)?;
        vm.temp_roots.push(Value::Object(a));
        let mut n = 0.0;
        let mut k = start;
        while k < end {
            if let Some(v) = at_i(vm, o, k)? {
                add_i(vm, a, n, v)?;
            }
            k += 1.0;
            n += 1.0;
        }
        set_len(vm, a, n)?;
        Ok(Value::Object(a))
    })
}

fn concat(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let a = species_create(vm, o, 0.0)?;
        vm.temp_roots.push(Value::Object(a));
        let mut n = 0.0;
        let mut items = vec![Value::Object(o)];
        items.extend(vm.args_vec(args));
        for e in items {
            if is_concat_spreadable(vm, e)? {
                let Value::Object(eo) = e else { unreachable!() };
                let len = len_of(vm, eo)?;
                if n + len > MAX_SAFE {
                    return Err(vm.type_error("Invalid array length"));
                }
                let mut k = 0.0;
                while k < len {
                    if let Some(v) = at_i(vm, eo, k)? {
                        add_i(vm, a, n, v)?;
                    }
                    n += 1.0;
                    k += 1.0;
                }
            } else {
                if n >= MAX_SAFE {
                    return Err(vm.type_error("Invalid array length"));
                }
                add_i(vm, a, n, e)?;
                n += 1.0;
            }
        }
        set_len(vm, a, n)?;
        Ok(Value::Object(a))
    })
}

// ---- Array.prototype: callbacks ---------------------------------------------------------

fn for_each(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let (f, t) = callback(vm, args)?;
        let mut k = 0.0;
        while k < len {
            if let Some(v) = at_i(vm, o, k)? {
                call3(vm, f, t, v, k, o)?;
            }
            k += 1.0;
        }
        Ok(Value::Undefined)
    })
}

fn map(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let (f, t) = callback(vm, args)?;
        let a = species_create(vm, o, len)?;
        vm.temp_roots.push(Value::Object(a));
        let mut k = 0.0;
        while k < len {
            if let Some(v) = at_i(vm, o, k)? {
                let r = call3(vm, f, t, v, k, o)?;
                add_made_i(vm, a, k, r)?;
            }
            k += 1.0;
        }
        Ok(Value::Object(a))
    })
}

fn filter(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let (f, t) = callback(vm, args)?;
        let a = species_create(vm, o, 0.0)?;
        vm.temp_roots.push(Value::Object(a));
        // The callback can drop the last other reference to the element, which is still stored after.
        let slot = vm.temp_roots.len();
        vm.temp_roots.push(Value::Undefined);
        let mut k = 0.0;
        let mut to = 0.0;
        while k < len {
            if let Some(v) = at_i(vm, o, k)? {
                vm.temp_roots[slot] = v;
                let r = call3(vm, f, t, v, k, o)?;
                if vm.to_boolean(r) {
                    add_i(vm, a, to, v)?;
                    to += 1.0;
                }
            }
            k += 1.0;
        }
        Ok(Value::Object(a))
    })
}

fn every(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let (f, t) = callback(vm, args)?;
        let mut k = 0.0;
        while k < len {
            if let Some(v) = at_i(vm, o, k)? {
                let r = call3(vm, f, t, v, k, o)?;
                if !vm.to_boolean(r) {
                    return Ok(Value::Bool(false));
                }
            }
            k += 1.0;
        }
        Ok(Value::Bool(true))
    })
}

fn some(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let (f, t) = callback(vm, args)?;
        let mut k = 0.0;
        while k < len {
            if let Some(v) = at_i(vm, o, k)? {
                let r = call3(vm, f, t, v, k, o)?;
                if vm.to_boolean(r) {
                    return Ok(Value::Bool(true));
                }
            }
            k += 1.0;
        }
        Ok(Value::Bool(false))
    })
}

/// `find`, `findIndex`, `findLast`, `findLastIndex`: holes are visited as undefined.
fn find_generic(vm: &mut Vm, this: Value, args: Argv, from_end: bool, want_index: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let (f, t) = callback(vm, args)?;
        // The callback can drop the last other reference to the element, which is still returned.
        let slot = vm.temp_roots.len();
        vm.temp_roots.push(Value::Undefined);
        let mut n = 0.0;
        while n < len {
            let k = if from_end { len - 1.0 - n } else { n };
            let v = get_i(vm, o, k)?;
            vm.temp_roots[slot] = v;
            let r = call3(vm, f, t, v, k, o)?;
            if vm.to_boolean(r) {
                return Ok(if want_index { Value::Number(k) } else { v });
            }
            n += 1.0;
        }
        Ok(if want_index {
            Value::Number(-1.0)
        } else {
            Value::Undefined
        })
    })
}

fn find(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    find_generic(vm, this, args, false, false)
}
fn find_index(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    find_generic(vm, this, args, false, true)
}
fn find_last(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    find_generic(vm, this, args, true, false)
}
fn find_last_index(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    find_generic(vm, this, args, true, true)
}

fn reduce_generic(vm: &mut Vm, this: Value, args: Argv, right: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let f = vm.arg(args, 0);
        if !vm.is_callable(f) {
            let what = vm.describe(f);
            return Err(vm.type_error(&format!("{what} is not a function")));
        }
        let at = |n: f64| if right { len - 1.0 - n } else { n };
        let mut n = 0.0;
        let mut acc = Value::Undefined;
        if args.len >= 2 {
            acc = vm.arg(args, 1);
        } else {
            let mut found = false;
            while n < len && !found {
                let k = at(n);
                n += 1.0;
                if let Some(v) = at_i(vm, o, k)? {
                    acc = v;
                    found = true;
                }
            }
            if !found {
                return Err(vm.type_error("Reduce of empty array with no initial value"));
            }
        }
        vm.temp_roots.push(acc);
        let slot = vm.temp_roots.len() - 1;
        while n < len {
            let k = at(n);
            n += 1.0;
            if let Some(v) = at_i(vm, o, k)? {
                acc = vm.call_held(f, Value::Undefined, &[acc, v, Value::Number(k), Value::Object(o)])?;
                vm.temp_roots[slot] = acc;
            }
        }
        Ok(acc)
    })
}

fn reduce(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    reduce_generic(vm, this, args, false)
}
fn reduce_right(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    reduce_generic(vm, this, args, true)
}

// ---- Array.prototype: mutating ------------------------------------------------------------

/// `push` on a plain dense array whose prototypes cannot intercept an index write: append the
/// elements directly. Anything else (holes, sparse, read-only length, frozen, exotic
/// prototypes) takes the generic algorithm below.
fn plain_dense_array(vm: &Vm, o: Handle<Obj>) -> bool {
    match vm.heap.class(o) {
        Class::Array {
            elems,
            len,
            sparse: false,
            len_ro: false,
        } => elems.len() == *len as usize && vm.heap.is_extensible(o) && vm.protos_inert_for_index(o),
        _ => false,
    }
}

fn push(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    if let Value::Object(o) = this {
        if plain_dense_array(vm, o) && vm.heap.array_len(o) + args.len < (1 << 28) {
            for k in 0..args.len {
                if k > 0 {
                    vm.room_each(k, SLOT_BYTES);
                }
                let v = vm.stack[args.base + k];
                vm.heap.budget.charge(1)?;
                let i = vm.heap.array_len(o);
                vm.array_store(o, i as u32, v)?;
            }
            return Ok(Value::Number(vm.heap.array_len(o) as f64));
        }
    }
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let items = vm.args_vec(args);
        if len + items.len() as f64 > MAX_SAFE {
            return Err(vm.type_error("Invalid array length"));
        }
        let mut n = len;
        for v in items {
            set_i(vm, o, n, v)?;
            n += 1.0;
        }
        set_len(vm, o, n)?;
        Ok(Value::Number(n))
    })
}

/// `push` of one value on a plain dense array, for the same charges.
fn quick_push(vm: &mut Vm, argc: usize) -> Option<Value> {
    let [.., Value::Object(o), v] = vm.stack[..] else {
        return None;
    };
    if argc != 1 || !vm.has_plain_array_protos(o) {
        return None;
    }
    vm.heap.array_append(o, v, 1).map(|n| Value::Number(f64::from(n)))
}

/// `pop` of a plain dense array, for the same charge.
fn quick_pop(vm: &mut Vm, argc: usize) -> Option<Value> {
    let [.., Value::Object(o)] = vm.stack[..] else {
        return None;
    };
    if argc != 0 || !vm.has_plain_array_protos(o) {
        return None;
    }
    vm.heap.array_take_last(o, 1)
}

fn pop(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    if let Value::Object(o) = this {
        if plain_dense_array(vm, o) {
            let n = vm.heap.array_len(o);
            if n > 0 && !vm.heap.array_get(o, n - 1).is_empty() {
                vm.heap.budget.charge(1)?;
                let v = vm.heap.array_get(o, n - 1);
                vm.array_truncate(o, (n - 1) as u32)?;
                return Ok(v);
            }
        }
    }
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        if len == 0.0 {
            set_len(vm, o, 0.0)?;
            return Ok(Value::Undefined);
        }
        let k = len - 1.0;
        let v = get_i(vm, o, k)?;
        vm.temp_roots.push(v);
        del_i(vm, o, k)?;
        set_len(vm, o, k)?;
        Ok(v)
    })
}

fn shift(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        if len == 0.0 {
            set_len(vm, o, 0.0)?;
            return Ok(Value::Undefined);
        }
        let first = get_i(vm, o, 0.0)?;
        vm.temp_roots.push(first);
        let mut k = 1.0;
        while k < len {
            if let Some(v) = at_i(vm, o, k)? {
                set_i(vm, o, k - 1.0, v)?;
            } else {
                del_i(vm, o, k - 1.0)?;
            }
            k += 1.0;
        }
        del_i(vm, o, len - 1.0)?;
        set_len(vm, o, len - 1.0)?;
        Ok(first)
    })
}

fn unshift(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let items = vm.args_vec(args);
        let count = items.len() as f64;
        if count > 0.0 {
            if len + count > MAX_SAFE {
                return Err(vm.type_error("Invalid array length"));
            }
            room_to_move_up(vm, o, items.len())?;
            let mut k = len;
            while k > 0.0 {
                let from = k - 1.0;
                let to = k + count - 1.0;
                if let Some(v) = at_i(vm, o, from)? {
                    set_i(vm, o, to, v)?;
                } else {
                    del_i(vm, o, to)?;
                }
                k -= 1.0;
            }
            for (j, v) in items.iter().enumerate() {
                set_i(vm, o, j as f64, *v)?;
            }
        }
        set_len(vm, o, len + count)?;
        Ok(Value::Number(len + count))
    })
}

fn reverse(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let middle = (len / 2.0).floor();
        let mut lower = 0.0;
        let mark = vm.temp_roots.len();
        while lower != middle {
            // Only the pair at hand is kept.
            vm.temp_roots.truncate(mark);
            let upper = len - lower - 1.0;
            let lower_exists = has_i(vm, o, lower)?;
            let lower_v = if lower_exists {
                get_i(vm, o, lower)?
            } else {
                Value::Undefined
            };
            vm.temp_roots.push(lower_v);
            let upper_exists = has_i(vm, o, upper)?;
            let upper_v = if upper_exists {
                get_i(vm, o, upper)?
            } else {
                Value::Undefined
            };
            vm.temp_roots.push(upper_v);
            match (lower_exists, upper_exists) {
                (true, true) => {
                    set_i(vm, o, lower, upper_v)?;
                    set_i(vm, o, upper, lower_v)?;
                }
                (false, true) => {
                    set_i(vm, o, lower, upper_v)?;
                    del_i(vm, o, upper)?;
                }
                (true, false) => {
                    del_i(vm, o, lower)?;
                    set_i(vm, o, upper, lower_v)?;
                }
                (false, false) => {}
            }
            lower += 1.0;
        }
        Ok(Value::Object(o))
    })
}

fn fill(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let v = vm.arg(args, 0);
        let start = rel_index(vm, vm.arg(args, 1), len, 0.0)?;
        let end = rel_index(vm, vm.arg(args, 2), len, len)?;
        let mut k = start;
        while k < end {
            set_i(vm, o, k, v)?;
            k += 1.0;
        }
        Ok(Value::Object(o))
    })
}

fn copy_within(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let mut to = rel_index(vm, vm.arg(args, 0), len, 0.0)?;
        let mut from = rel_index(vm, vm.arg(args, 1), len, 0.0)?;
        let fin = rel_index(vm, vm.arg(args, 2), len, len)?;
        let mut count = (fin - from).min(len - to);
        let dir = if from < to && to < from + count {
            from += count - 1.0;
            to += count - 1.0;
            -1.0
        } else {
            1.0
        };
        while count > 0.0 {
            if let Some(v) = at_i(vm, o, from)? {
                set_i(vm, o, to, v)?;
            } else {
                del_i(vm, o, to)?;
            }
            from += dir;
            to += dir;
            count -= 1.0;
        }
        Ok(Value::Object(o))
    })
}

fn splice(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let start = rel_index(vm, vm.arg(args, 0), len, 0.0)?;
        let items = vm.args_vec(args);
        let item_count = items.len().saturating_sub(2) as f64;
        let delete = match items.len() {
            0 => 0.0,
            1 => len - start,
            _ => to_integer(vm, items[1])?.clamp(0.0, len - start),
        };
        if len + item_count - delete > MAX_SAFE {
            return Err(vm.type_error("Invalid array length"));
        }
        let a = species_create(vm, o, delete)?;
        vm.temp_roots.push(Value::Object(a));
        let mut k = 0.0;
        while k < delete {
            let from = start + k;
            if let Some(v) = at_i(vm, o, from)? {
                add_i(vm, a, k, v)?;
            }
            k += 1.0;
        }
        set_len(vm, a, delete)?;
        if item_count < delete {
            let mut k = start;
            while k < len - delete {
                let (from, to) = (k + delete, k + item_count);
                if let Some(v) = at_i(vm, o, from)? {
                    set_i(vm, o, to, v)?;
                } else {
                    del_i(vm, o, to)?;
                }
                k += 1.0;
            }
            let mut k = len;
            while k > len - delete + item_count {
                del_i(vm, o, k - 1.0)?;
                k -= 1.0;
            }
        } else if item_count > delete {
            room_to_move_up(vm, o, (item_count - delete) as usize)?;
            let mut k = len - delete;
            while k > start {
                let (from, to) = (k + delete - 1.0, k + item_count - 1.0);
                if let Some(v) = at_i(vm, o, from)? {
                    set_i(vm, o, to, v)?;
                } else {
                    del_i(vm, o, to)?;
                }
                k -= 1.0;
            }
        }
        for (j, v) in items.iter().skip(2).enumerate() {
            set_i(vm, o, start + j as f64, *v)?;
        }
        set_len(vm, o, len - delete + item_count)?;
        Ok(Value::Object(a))
    })
}

// ---- sort -----------------------------------------------------------------------------------

/// Whether a script's comparator puts `b` strictly before `a`: all a stable merge sort asks.
fn comes_first(vm: &mut Vm, cmp: Value, b: Value, a: Value) -> R<bool> {
    // Both are in the list that is sorted.
    let r = vm.call_held(cmp, Value::Undefined, &[a, b])?;
    Ok(vm.to_number(r)? > 0.0)
}

/// Bytes of an item being sorted: a value, or the start of a text and its place in the list.
const SORT_ITEM_BYTES: u64 = 16;

/// The places of the texts in `keys` in the order of their UTF-16 code units. The start of each text is
/// compared as one number, and only a tie reads the strings, so the fuel for a tie grows with what it reads.
fn sort_by_text(vm: &mut Vm, keys: Handle<Obj>) -> R<Vec<(u64, u32)>> {
    let n = vm.heap.array_len(keys);
    let key = |vm: &Vm, i: u32| match vm.heap.array_get(keys, i as usize) {
        Value::String(s) => s,
        _ => unreachable!("every key is a string"),
    };
    // Every key is compared at least once, so flattening them all first costs nothing extra.
    let mut narrow = true;
    for i in 0..n as u32 {
        let k = key(vm, i);
        vm.flatten_in_room(k)?;
        narrow &= !vm.heap.flat_ref(k)?.is_wide();
    }
    let mut order: Vec<(u64, u32)> = Vec::with_capacity(n);
    for i in 0..n as u32 {
        let k = key(vm, i);
        order.push((vm.heap.flat_ref(k)?.sort_prefix(narrow), i));
    }
    merge_sort(vm, &mut order, |vm, b, a| {
        if a.0 != b.0 {
            return Ok(b.0 < a.0);
        }
        let (x, y) = (key(vm, a.1), key(vm, b.1));
        Ok(x != y && vm.heap.str_cmp(x, y)? == std::cmp::Ordering::Greater)
    })?;
    Ok(order)
}

/// Put `items`, the elements of `list` in another order, in their places.
fn replace_list(vm: &mut Vm, list: Handle<Obj>, items: &[Value]) {
    if let Class::Array { elems, .. } = vm.heap.class_mut(list) {
        elems.copy_from_slice(items);
    }
}

/// A stable merge sort. `first(b, a)` says that `b`, which came later, goes strictly before `a`;
/// it can throw, and run anything.
fn merge_sort<T: Copy>(vm: &mut Vm, items: &mut Vec<T>, mut first: impl FnMut(&mut Vm, T, T) -> R<bool>) -> R<()> {
    let n = items.len();
    let mut buf = items.clone();
    let mut width = 1;
    while width < n {
        let mut i = 0;
        while i < n {
            let mid = (i + width).min(n);
            let hi = (i + 2 * width).min(n);
            let (left, right, out) = (&items[i..mid], &items[mid..hi], &mut buf[i..hi]);
            let (mut l, mut r) = (0, 0);
            while l < left.len() && r < right.len() {
                vm.heap.budget.charge(1)?;
                let (a, b) = (left[l], right[r]);
                let to = l + r;
                out[to] = if first(vm, b, a)? {
                    r += 1;
                    b
                } else {
                    l += 1;
                    a
                };
            }
            // One of the two is used up.
            let (rest_l, rest_r) = out[l + r..].split_at_mut(left.len() - l);
            rest_l.copy_from_slice(&left[l..]);
            rest_r.copy_from_slice(&right[r..]);
            i += 2 * width;
        }
        std::mem::swap(items, &mut buf);
        width *= 2;
    }
    Ok(())
}

/// Sort the values of `list` with a script's comparator.
fn sort_with(vm: &mut Vm, list: Handle<Obj>, cmp: Value) -> R<()> {
    let n = vm.heap.array_len(list);
    vm.make_room(2 * SORT_ITEM_BYTES * n as u64);
    // Copies to sort and to merge into: the comparator is called from a tight loop over plain values.
    with_external(vm, 2 * SORT_ITEM_BYTES * n as u64, |vm| {
        let mut items: Vec<Value> = (0..n).map(|i| vm.heap.array_get(list, i)).collect();
        merge_sort(vm, &mut items, |vm, b, a| comes_first(vm, cmp, b, a))?;
        replace_list(vm, list, &items);
        Ok(())
    })
}

/// Collect the defined values (skipping holes when asked) and sort them. Returns their list, which stays
/// rooted until the caller's scope ends, and how many undefined values belong after them.
fn sorted_values(vm: &mut Vm, o: Handle<Obj>, len: f64, cmp: Value, skip_holes: bool) -> R<(Handle<Obj>, f64)> {
    let list = new_list(vm)?;
    let mut undefined = 0.0;
    let mut strings = true;
    let mut k = 0.0;
    while k < len {
        if !skip_holes || has_i(vm, o, k)? {
            let v = get_i(vm, o, k)?;
            if v.is_undefined() {
                undefined += 1.0;
            } else {
                strings &= matches!(v, Value::String(_));
                vm.room_each_beside(v, vm.heap.array_len(list), SLOT_BYTES);
                list_push(vm, list, v)?;
            }
        }
        k += 1.0;
    }
    let n = vm.heap.array_len(list);
    if n < 2 {
        return Ok((list, undefined));
    }
    if !cmp.is_undefined() {
        sort_with(vm, list, cmp)?;
        return Ok((list, undefined));
    }
    let mut keys = list;
    if !strings {
        keys = new_list(vm)?;
        for i in 0..n {
            vm.room_each(i, MADE_BYTES);
            let s = vm.to_string(vm.heap.array_get(list, i))?;
            list_push(vm, keys, Value::String(s))?;
        }
    }
    vm.make_room(2 * SORT_ITEM_BYTES * n as u64);
    with_external(vm, 2 * SORT_ITEM_BYTES * n as u64, |vm| {
        let order = sort_by_text(vm, keys)?;
        let sorted: Vec<Value> = order.iter().map(|o| vm.heap.array_get(list, o.1 as usize)).collect();
        replace_list(vm, list, &sorted);
        Ok(())
    })?;
    Ok((list, undefined))
}

/// Element `j` of a sorted result: the `n` values of the list, then the undefined ones.
fn sorted_at(vm: &Vm, sorted: Handle<Obj>, n: usize, j: f64) -> Value {
    if j < n as f64 {
        vm.heap.array_get(sorted, j as usize)
    } else {
        Value::Undefined
    }
}

fn check_comparator(vm: &mut Vm, cmp: Value) -> R<()> {
    if !cmp.is_undefined() && !vm.is_callable(cmp) {
        return Err(vm.type_error("The comparison function must be either a function or undefined"));
    }
    Ok(())
}

fn sort(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let cmp = vm.arg(args, 0);
    check_comparator(vm, cmp)?;
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let (sorted, undefined) = sorted_values(vm, o, len, cmp, true)?;
        let n = vm.heap.array_len(sorted);
        let end = n as f64 + undefined;
        let mut j = 0.0;
        while j < end {
            let v = sorted_at(vm, sorted, n, j);
            set_i(vm, o, j, v)?;
            j += 1.0;
        }
        // The holes the sort left out are deleted, each one asked for no matter what is there.
        while j < len {
            del_i(vm, o, j)?;
            j += 1.0;
        }
        Ok(Value::Object(o))
    })
}

fn to_sorted(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let cmp = vm.arg(args, 0);
    check_comparator(vm, cmp)?;
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let a = array_create(vm, len)?;
        vm.temp_roots.push(Value::Object(a));
        let (sorted, _) = sorted_values(vm, o, len, cmp, false)?;
        let n = vm.heap.array_len(sorted);
        let mut j = 0.0;
        while j < len {
            let v = sorted_at(vm, sorted, n, j);
            add_i(vm, a, j, v)?;
            j += 1.0;
        }
        Ok(Value::Object(a))
    })
}

fn to_reversed(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let a = array_create(vm, len)?;
        vm.temp_roots.push(Value::Object(a));
        let mut k = 0.0;
        while k < len {
            let v = get_i(vm, o, len - k - 1.0)?;
            add_i(vm, a, k, v)?;
            k += 1.0;
        }
        Ok(Value::Object(a))
    })
}

fn to_spliced(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let start = rel_index(vm, vm.arg(args, 0), len, 0.0)?;
        let items = vm.args_vec(args);
        let insert = items.len().saturating_sub(2);
        let skip = match items.len() {
            0 => 0.0,
            1 => len - start,
            _ => to_integer(vm, items[1])?.clamp(0.0, len - start),
        };
        let new_len = len + insert as f64 - skip;
        if new_len > MAX_SAFE {
            return Err(vm.type_error("Invalid array length"));
        }
        let a = array_create(vm, new_len)?;
        vm.temp_roots.push(Value::Object(a));
        let mut i = 0.0;
        while i < start {
            let v = get_i(vm, o, i)?;
            add_i(vm, a, i, v)?;
            i += 1.0;
        }
        for v in items.iter().skip(2) {
            add_i(vm, a, i, *v)?;
            i += 1.0;
        }
        let mut r = start + skip;
        while i < new_len {
            let v = get_i(vm, o, r)?;
            add_i(vm, a, i, v)?;
            i += 1.0;
            r += 1.0;
        }
        Ok(Value::Object(a))
    })
}

fn with(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let rel = to_integer(vm, vm.arg(args, 0))?;
        let at = if rel >= 0.0 { rel } else { len + rel };
        if at >= len || at < 0.0 {
            return Err(vm.range_error("Invalid index"));
        }
        let v = vm.arg(args, 1);
        let a = array_create(vm, len)?;
        vm.temp_roots.push(Value::Object(a));
        let mut k = 0.0;
        while k < len {
            let item = if k == at { v } else { get_i(vm, o, k)? };
            add_i(vm, a, k, item)?;
            k += 1.0;
        }
        Ok(Value::Object(a))
    })
}

// ---- flat, flatMap ---------------------------------------------------------------------------

/// Where `flat` and `flatMap` write, and the mapper (with its `this`) for the top level.
struct Flatten {
    target: Handle<Obj>,
    mapper: Option<(Value, Value)>,
}

fn flatten_into(
    vm: &mut Vm,
    cx: &Flatten,
    source: Handle<Obj>,
    source_len: f64,
    start: f64,
    depth: f64,
    level: u32,
) -> R<f64> {
    if level > MAX_FLATTEN_DEPTH {
        return Err(vm.range_error("Maximum call stack size exceeded"));
    }
    let mut target_index = start;
    let mut si = 0.0;
    while si < source_len {
        if let Some(mut el) = at_i(vm, source, si)? {
            if let Some((f, t)) = cx.mapper {
                el = call3(vm, f, t, el, si, source)?;
            }
            if depth > 0.0 && is_array(vm, el)? {
                let Value::Object(eo) = el else { unreachable!() };
                let keep = vm.temp_roots.len();
                vm.temp_roots.push(el);
                let elen = len_of(vm, eo)?;
                let inner = Flatten {
                    target: cx.target,
                    mapper: None,
                };
                let r = vm.deeper(crate::stack::FLATTEN, |vm| {
                    flatten_into(vm, &inner, eo, elen, target_index, depth - 1.0, level + 1)
                });
                vm.temp_roots.truncate(keep);
                target_index = r?;
            } else {
                if target_index >= MAX_SAFE {
                    return Err(vm.type_error("Invalid array length"));
                }
                add_made_i(vm, cx.target, target_index, el)?;
                target_index += 1.0;
            }
        }
        si += 1.0;
    }
    Ok(target_index)
}

fn flat(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let d = vm.arg(args, 0);
        let depth = if d.is_undefined() {
            1.0
        } else {
            let n = to_integer(vm, d)?;
            if n < 0.0 {
                0.0
            } else {
                n
            }
        };
        let a = species_create(vm, o, 0.0)?;
        vm.temp_roots.push(Value::Object(a));
        let cx = Flatten {
            target: a,
            mapper: None,
        };
        flatten_into(vm, &cx, o, len, 0.0, depth, 0)?;
        Ok(Value::Object(a))
    })
}

fn flat_map(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    with_this(vm, this, |vm, o| {
        let len = len_of(vm, o)?;
        let (f, t) = callback(vm, args)?;
        let a = species_create(vm, o, 0.0)?;
        vm.temp_roots.push(Value::Object(a));
        let cx = Flatten {
            target: a,
            mapper: Some((f, t)),
        };
        flatten_into(vm, &cx, o, len, 0.0, 1.0, 0)?;
        Ok(Value::Object(a))
    })
}

// ---- installation ---------------------------------------------------------------------------------

impl Vm {
    pub(super) fn install_array(&mut self) -> R<()> {
        let ap = self.realm.array_proto;
        let array = self.constructor("Array", 1, array_ctor, ap)?;
        for (name, len, f) in [
            ("isArray", 1, is_array_fn as NativeFn),
            ("of", 0, array_of),
            ("from", 1, array_from),
            ("fromAsync", 1, super::from_async::array_from_async),
        ] {
            self.method(array, name, len, f)?;
        }
        let species = Key::Atom(self.realm.sym.species);
        self.getter(array, species, "[Symbol.species]", species_getter)?;
        for (name, len, f) in [
            ("at", 1, at as NativeFn),
            ("concat", 1, concat),
            ("copyWithin", 2, copy_within),
            ("every", 1, every),
            ("fill", 1, fill),
            ("filter", 1, filter),
            ("find", 1, find),
            ("findIndex", 1, find_index),
            ("findLast", 1, find_last),
            ("findLastIndex", 1, find_last_index),
            ("flat", 0, flat),
            ("flatMap", 1, flat_map),
            ("forEach", 1, for_each),
            ("includes", 1, includes),
            ("indexOf", 1, index_of),
            ("join", 1, join),
            ("lastIndexOf", 1, last_index_of),
            ("map", 1, map),
            ("pop", 0, pop),
            ("push", 1, push),
            ("reduce", 1, reduce),
            ("reduceRight", 1, reduce_right),
            ("reverse", 0, reverse),
            ("shift", 0, shift),
            ("slice", 2, slice),
            ("some", 1, some),
            ("sort", 1, sort),
            ("splice", 2, splice),
            ("toLocaleString", 0, to_locale_string),
            ("toReversed", 0, to_reversed),
            ("toSorted", 1, to_sorted),
            ("toSpliced", 2, to_spliced),
            ("toString", 0, to_string),
            ("unshift", 1, unshift),
            ("with", 2, with),
        ] {
            let quick = match name {
                "pop" => Some(quick_pop as QuickFn),
                "push" => Some(quick_push as QuickFn),
                _ => None,
            };
            self.quick_method(ap, name, len, f, quick)?;
        }
        // The names a `with (array)` does not see.
        let hidden = self.heap.new_object(None)?;
        for name in [
            "at",
            "copyWithin",
            "entries",
            "fill",
            "find",
            "findIndex",
            "findLast",
            "findLastIndex",
            "flat",
            "flatMap",
            "includes",
            "keys",
            "toReversed",
            "toSorted",
            "toSpliced",
            "values",
        ] {
            let k = self.heap.intern_permanent(name)?;
            self.heap.define(hidden, k, Value::Bool(true), PropFlags::DEFAULT)?;
        }
        let k = self.realm.sym.unscopables;
        self.heap
            .define(ap, k, Value::Object(hidden), PropFlags(PropFlags::CONFIGURABLE))?;
        Ok(())
    }
}
