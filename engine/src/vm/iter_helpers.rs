//! The `Iterator` constructor and the iterator helpers (ES2025 `Iterator.prototype.map` and
//! its siblings, `Iterator.from`), with the closing rules of the current specification.
//!
//! A helper object (`%IteratorHelperPrototype%`) is a `Class::Iter` of kind `HELPER` whose
//! `target` is a hidden state array, so the collector reaches everything through the existing
//! edge and no new object class is needed. A generator is a suspended closure in the
//! specification; here the closure is a small state machine: the state array holds the
//! underlying iterator record, the callback, the counters and (for `flatMap`) the inner iterator,
//! and each `next` runs the loop body up to the next yield. The state is one of
//! suspended-start, suspended-yield, executing and completed, and a call that finds it executing
//! is a `TypeError`, as for a generator.
//!
//! Everything here that runs script (the callback, the iterator's own `next` and `return`)
//! happens while the values it needs are rooted: the receiver is on the stack for the whole
//! call, the state array hangs off the receiver, and a value between steps is pushed to
//! `temp_roots`.

use super::desc::Desc;
use super::iter::{HELPER, WRAP};
use super::realm::HIDDEN;
use super::{Argv, Ex, Key, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Value};

const CONFIG: PropFlags = PropFlags(PropFlags::CONFIGURABLE);

// ---- the state array -----------------------------------------------------------------------

const S_KIND: usize = 0;
const S_STATE: usize = 1;
const S_ITER: usize = 2;
const S_NEXT: usize = 3;
const S_FN: usize = 4;
const S_COUNT: usize = 5;
const S_REMAIN: usize = 6;
const S_INNER: usize = 7;
const S_INNER_NEXT: usize = 8;
const S_BUF: usize = 9;
const S_LEN: usize = 10;

const MAP: u8 = 0;
const FILTER: u8 = 1;
const TAKE: u8 = 2;
const DROP: u8 = 3;
const FLAT_MAP: u8 = 4;
const CHUNKS: u8 = 5;
const WINDOWS: u8 = 6;

const START: f64 = 0.0;
const YIELDED: f64 = 1.0;
const RUNNING: f64 = 2.0;
const DONE: f64 = 3.0;

fn sget(vm: &Vm, s: Handle<Obj>, i: usize) -> Value {
    vm.heap.array_get(s, i)
}

fn sset(vm: &mut Vm, s: Handle<Obj>, i: usize, v: Value) -> R<()> {
    vm.heap.array_set(s, i, v)?;
    Ok(())
}

fn snum(vm: &Vm, s: Handle<Obj>, i: usize) -> f64 {
    match sget(vm, s, i) {
        Value::Number(n) => n,
        _ => 0.0,
    }
}

/// The helper or wrapper behind `this`, checked to be of kind `want`: its object and state array.
fn state_of(vm: &mut Vm, this: Value, want: u8) -> R<(Handle<Obj>, Handle<Obj>)> {
    if let Value::Object(h) = this {
        if let Class::Iter {
            target: Value::Object(s),
            kind,
            ..
        } = vm.heap.class(h)
        {
            if *kind == want {
                return Ok((h, *s));
            }
        }
    }
    let what = if want == HELPER {
        "Iterator Helper"
    } else {
        "wrapped iterator"
    };
    Err(vm.type_error(&format!("method called on an incompatible receiver (not an {what})")))
}

// ---- shared steps --------------------------------------------------------------------------

/// `IteratorClose(iterated, throwCompletion)` for an error already produced: the iterator's
/// `return` is called and its own errors are dropped, then `e` goes on. A trap or an unsupported
/// feature outranks it (`iterator_close_throw`).
fn close_err<T>(vm: &mut Vm, it: Value, e: Ex) -> R<T> {
    if let Ex::Throw(exc) = e {
        vm.iterator_close_throw(it, exc)?;
    }
    Err(e)
}

/// The argument is callable, or the receiver is closed and a `TypeError` thrown.
fn check_callable(vm: &mut Vm, o: Value, f: Value) -> R<()> {
    if vm.is_callable(f) {
        return Ok(());
    }
    let what = vm.describe(f);
    let e = vm.type_error(&format!("{what} is not a function"));
    close_err(vm, o, e)
}

/// `IteratorStep` without `IteratorValue`: whether the iterator produced a result. A dropped
/// result's `value` is never read.
fn step_not_done(vm: &mut Vm, it: Value, next: Value) -> R<bool> {
    let r = vm.call_value(next, it, &[])?;
    let Value::Object(ro) = r else {
        let what = vm.describe(r);
        return Err(vm.type_error(&format!("iterator result {what} is not an object")));
    };
    vm.with_root(r, |vm| {
        let done = vm.get_obj(ro, Key::Atom(vm.atoms.done), r)?;
        Ok(!vm.to_boolean(done))
    })
}

/// `GetIteratorDirect`'s `next`: read once, never checked until it is called.
fn next_of(vm: &mut Vm, o: Value) -> R<Value> {
    vm.with_root(o, |vm| vm.get_value(o, Key::Atom(vm.atoms.next)))
}

/// The receiver of an `Iterator.prototype` method: an object, or a `TypeError`.
fn receiver(vm: &mut Vm, this: Value, name: &str) -> R<Value> {
    if matches!(this, Value::Object(_)) {
        return Ok(this);
    }
    let what = vm.describe(this);
    Err(vm.type_error(&format!(
        "Iterator.prototype.{name} called on {what}, which is not an object"
    )))
}

/// `GetIteratorFlattenable(v, primitiveHandling)`: the iterator and its `next`. A string is
/// accepted only when `strings` (`Iterator.from`); `flatMap` rejects every primitive.
fn flattenable(vm: &mut Vm, v: Value, strings: bool) -> R<(Value, Value)> {
    match v {
        Value::Object(_) => {}
        Value::String(_) if strings => {}
        _ => {
            let what = vm.describe(v);
            return Err(vm.type_error(&format!("{what} is not an object")));
        }
    }
    let key = Key::Atom(vm.realm.sym.iterator);
    let method = vm.with_root(v, |vm| vm.get_value(v, key))?;
    let it = if matches!(method, Value::Undefined | Value::Null) {
        v
    } else {
        if !vm.is_callable(method) {
            let what = vm.describe(method);
            return Err(vm.type_error(&format!("{what} is not a function")));
        }
        vm.with_root(v, |vm| vm.with_root(method, |vm| vm.call_value(method, v, &[])))?
    };
    if !matches!(it, Value::Object(_)) {
        let what = vm.describe(it);
        return Err(vm.type_error(&format!("{what} is not an object")));
    }
    let next = next_of(vm, it)?;
    Ok((it, next))
}

// ---- the Iterator constructor --------------------------------------------------------------

fn iterator_ctor(vm: &mut Vm, _: Value, _: Argv, construct: bool) -> R<Value> {
    let nt = vm.take_new_target();
    if !construct {
        return Err(vm.type_error("Constructor Iterator requires 'new'"));
    }
    if let (Value::Object(n), Value::Object(c)) = (nt, vm.realm.iterator_ctor) {
        if n == c {
            return Err(vm.type_error("Abstract class Iterator not directly constructable"));
        }
    }
    let default = vm.realm.iterator_proto;
    let proto = vm.proto_from_nt(nt, default)?;
    let o = vm.heap.new_object(Some(proto))?;
    Ok(Value::Object(o))
}

fn iterator_get_constructor(vm: &mut Vm, _: Value, _: Argv, _: bool) -> R<Value> {
    Ok(vm.realm.iterator_ctor)
}

fn iterator_get_tag(vm: &mut Vm, _: Value, _: Argv, _: bool) -> R<Value> {
    vm.new_str("Iterator")
}

/// `SetterThatIgnoresPrototypeProperties(this, home, p, v)`.
fn ignoring_prototype_setter(vm: &mut Vm, this: Value, key: Key, v: Value) -> R<Value> {
    let Value::Object(o) = this else {
        return Err(vm.type_error("setter called on a value that is not an object"));
    };
    if o == vm.realm.iterator_proto {
        return Err(vm.type_error("cannot assign to a property of Iterator.prototype"));
    }
    if vm.own_prop(o, key)?.is_none() {
        vm.define_or_throw(o, key, &Desc::data(v, PropFlags::DEFAULT))?;
    } else {
        vm.put_value(this, key, v, true)?;
    }
    Ok(Value::Undefined)
}

fn iterator_set_constructor(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    let key = Key::Atom(vm.atoms.constructor);
    ignoring_prototype_setter(vm, this, key, v)
}

fn iterator_set_tag(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    let key = Key::Atom(vm.realm.sym.to_string_tag);
    ignoring_prototype_setter(vm, this, key, v)
}

// ---- Iterator.from -------------------------------------------------------------------------

fn iterator_from(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.arg(args, 0);
    let (it, next) = flattenable(vm, o, true)?;
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(it);
    vm.temp_roots.push(next);
    let r = (|| {
        // `OrdinaryHasInstance(%Iterator%, iterator)`: is %Iterator.prototype% on its chain?
        let Value::Object(mut cur) = it else {
            unreachable!("checked an object")
        };
        let target = vm.realm.iterator_proto;
        loop {
            match vm.get_prototype_of(cur)? {
                Some(p) if p == target => return Ok(it),
                Some(p) => cur = p,
                None => break,
            }
        }
        let state = vm.new_array(vec![it, next])?;
        let proto = match vm.realm.wrap_iter_proto {
            Value::Object(p) => p,
            _ => unreachable!("installed"),
        };
        let w = vm.heap.new_object_of(
            Some(proto),
            Class::Iter {
                target: Value::Object(state),
                pos: 0,
                kind: WRAP,
            },
        )?;
        Ok(Value::Object(w))
    })();
    vm.temp_roots.truncate(keep);
    r
}

fn wrap_next(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let (_, s) = state_of(vm, this, WRAP)?;
    let (it, next) = (sget(vm, s, 0), sget(vm, s, 1));
    vm.call_value(next, it, &[])
}

fn wrap_return(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let (_, s) = state_of(vm, this, WRAP)?;
    let it = sget(vm, s, 0);
    let ret = vm.with_root(it, |vm| vm.get_value(it, Key::Atom(vm.atoms.ret)))?;
    if matches!(ret, Value::Undefined | Value::Null) {
        return vm.iter_result(Value::Undefined, true);
    }
    if !vm.is_callable(ret) {
        let what = vm.describe(ret);
        return Err(vm.type_error(&format!("{what} is not a function")));
    }
    vm.with_root(it, |vm| vm.call_value(ret, it, &[]))
}

// ---- the lazy helpers ----------------------------------------------------------------------

/// A helper object over the receiver `o`, whose `next` has been read.
fn make_helper(vm: &mut Vm, kind: u8, o: Value, next: Value, f: Value, remaining: f64) -> R<Value> {
    let mut st = vec![Value::Undefined; S_LEN];
    st[S_KIND] = Value::Number(f64::from(kind));
    st[S_STATE] = Value::Number(START);
    st[S_ITER] = o;
    st[S_NEXT] = next;
    st[S_FN] = f;
    st[S_COUNT] = Value::Number(0.0);
    st[S_REMAIN] = Value::Number(remaining);
    let state = vm.new_array(st)?;
    let proto = match vm.realm.iterator_helper_proto {
        Value::Object(p) => p,
        _ => unreachable!("installed"),
    };
    let h = vm.heap.new_object_of(
        Some(proto),
        Class::Iter {
            target: Value::Object(state),
            pos: 0,
            kind: HELPER,
        },
    )?;
    Ok(Value::Object(h))
}

fn map_like(vm: &mut Vm, this: Value, args: Argv, kind: u8, name: &str) -> R<Value> {
    let o = receiver(vm, this, name)?;
    let f = vm.arg(args, 0);
    check_callable(vm, o, f)?;
    let next = next_of(vm, o)?;
    make_helper(vm, kind, o, next, f, 0.0)
}

fn iter_map(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    map_like(vm, this, args, MAP, "map")
}

fn iter_filter(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    map_like(vm, this, args, FILTER, "filter")
}

fn iter_flat_map(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    map_like(vm, this, args, FLAT_MAP, "flatMap")
}

/// `take` and `drop`: the limit is a non-negative integer or infinity, else `RangeError`.
fn limit_like(vm: &mut Vm, this: Value, args: Argv, kind: u8, name: &str) -> R<Value> {
    let o = receiver(vm, this, name)?;
    let limit = vm.arg(args, 0);
    let n = match vm.to_number(limit) {
        Ok(n) => n,
        Err(e) => return close_err(vm, o, e),
    };
    if n.is_nan() {
        let e = vm.range_error(&format!("{name} limit must be a number"));
        return close_err(vm, o, e);
    }
    if n.is_finite() && n > 9_007_199_254_740_991.0 {
        let e = vm.range_error(&format!("{name} limit is too large"));
        return close_err(vm, o, e);
    }
    let n = n.trunc();
    if n < 0.0 {
        let e = vm.range_error(&format!("{name} limit must not be negative"));
        return close_err(vm, o, e);
    }
    let next = next_of(vm, o)?;
    make_helper(vm, kind, o, next, Value::Undefined, n)
}

fn iter_take(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    limit_like(vm, this, args, TAKE, "take")
}

fn iter_drop(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    limit_like(vm, this, args, DROP, "drop")
}

/// Run one step of a helper's loop: `Some(value)` is a yield, `None` is the end.
fn step(vm: &mut Vm, s: Handle<Obj>) -> R<Option<Value>> {
    let kind = snum(vm, s, S_KIND) as u8;
    let (it, next, f) = (sget(vm, s, S_ITER), sget(vm, s, S_NEXT), sget(vm, s, S_FN));
    match kind {
        MAP | FILTER => loop {
            let Some(value) = vm.iterator_step(it, next)? else {
                return Ok(None);
            };
            let counter = snum(vm, s, S_COUNT);
            let r = vm.with_root(value, |vm| {
                vm.call_value(f, Value::Undefined, &[value, Value::Number(counter)])
            });
            let mapped = match r {
                Ok(v) => v,
                Err(e) => return close_err(vm, it, e),
            };
            sset(vm, s, S_COUNT, Value::Number(counter + 1.0))?;
            if kind == MAP {
                return Ok(Some(mapped));
            }
            if vm.to_boolean(mapped) {
                return Ok(Some(value));
            }
        },
        TAKE => {
            let remaining = snum(vm, s, S_REMAIN);
            if remaining == 0.0 {
                vm.iterator_close(it)?;
                return Ok(None);
            }
            if remaining != f64::INFINITY {
                sset(vm, s, S_REMAIN, Value::Number(remaining - 1.0))?;
            }
            vm.iterator_step(it, next)
        }
        DROP => {
            let mut remaining = snum(vm, s, S_REMAIN);
            while remaining > 0.0 {
                if remaining != f64::INFINITY {
                    remaining -= 1.0;
                    sset(vm, s, S_REMAIN, Value::Number(remaining))?;
                }
                if !step_not_done(vm, it, next)? {
                    return Ok(None);
                }
            }
            vm.iterator_step(it, next)
        }
        CHUNKS => chunks_step(vm, s, it, next),
        WINDOWS => windows_step(vm, s, it, next),
        _ => flat_map_step(vm, s, it, next, f),
    }
}

/// `chunks(size)`: arrays of `size` values, the last one possibly shorter. `S_BUF` holds the chunk
/// being filled (a heap array, so the collector sees it while the iterator runs script), and
/// `S_COUNT` is 1 once the underlying iterator has finished: it is never stepped again, and a
/// `return` is not forwarded to it.
fn chunks_step(vm: &mut Vm, s: Handle<Obj>, it: Value, next: Value) -> R<Option<Value>> {
    if snum(vm, s, S_COUNT) == 1.0 {
        return Ok(None);
    }
    let size = snum(vm, s, S_REMAIN) as usize;
    loop {
        let buf = match sget(vm, s, S_BUF) {
            Value::Object(b) => b,
            _ => {
                let b = vm.new_array(Vec::new())?;
                sset(vm, s, S_BUF, Value::Object(b))?;
                b
            }
        };
        match vm.iterator_step(it, next)? {
            Some(v) => {
                let len = vm.heap.array_len(buf);
                vm.heap.array_set(buf, len, v)?;
                if len + 1 == size {
                    let fresh = vm.new_array(Vec::new())?;
                    sset(vm, s, S_BUF, Value::Object(fresh))?;
                    return Ok(Some(Value::Object(buf)));
                }
            }
            None => {
                sset(vm, s, S_COUNT, Value::Number(1.0))?;
                sset(vm, s, S_BUF, Value::Undefined)?;
                return Ok((vm.heap.array_len(buf) > 0).then_some(Value::Object(buf)));
            }
        }
    }
}

/// `windows(size)`: arrays of the last `size` values, one new value at a time; nothing when the
/// iterator ends before the first window is full. Each window is a new array.
fn windows_step(vm: &mut Vm, s: Handle<Obj>, it: Value, next: Value) -> R<Option<Value>> {
    if snum(vm, s, S_COUNT) == 1.0 {
        return Ok(None);
    }
    let size = snum(vm, s, S_REMAIN) as usize;
    let buf = match sget(vm, s, S_BUF) {
        Value::Object(b) => b,
        _ => {
            let b = vm.new_array(Vec::new())?;
            sset(vm, s, S_BUF, Value::Object(b))?;
            b
        }
    };
    let mut len = vm.heap.array_len(buf);
    // The first window is filled; after that one value is taken in and the oldest dropped.
    let slide = len == size;
    let need = if slide { 1 } else { size - len };
    for _ in 0..need {
        let Some(v) = vm.iterator_step(it, next)? else {
            sset(vm, s, S_COUNT, Value::Number(1.0))?;
            sset(vm, s, S_BUF, Value::Undefined)?;
            // `allow-partial`: a short iterator still gives one window of what it had.
            if !slide && len > 0 && matches!(sget(vm, s, S_FN), Value::Bool(true)) {
                let part: Vec<Value> = (0..len).map(|i| vm.heap.array_get(buf, i)).collect();
                return Ok(Some(Value::Object(vm.new_array(part)?)));
            }
            return Ok(None);
        };
        if slide {
            let mut vals: Vec<Value> = (1..len).map(|i| vm.heap.array_get(buf, i)).collect();
            vals.push(v);
            let nb = vm.with_root(v, |vm| vm.new_array(vals))?;
            sset(vm, s, S_BUF, Value::Object(nb))?;
            len = size;
        } else {
            vm.heap.array_set(buf, len, v)?;
            len += 1;
        }
    }
    let buf = match sget(vm, s, S_BUF) {
        Value::Object(b) => b,
        _ => unreachable!("set above"),
    };
    let copy: Vec<Value> = (0..size).map(|i| vm.heap.array_get(buf, i)).collect();
    let w = vm.new_array(copy)?;
    Ok(Some(Value::Object(w)))
}

/// The size of `chunks` and `windows`: a finite integral Number (`TypeError` otherwise) from 1 to
/// 2^32 - 1 (`RangeError` otherwise); the receiver is closed on either error.
fn size_arg(vm: &mut Vm, o: Value, v: Value, name: &str) -> R<f64> {
    let bad = |vm: &mut Vm, range: bool, msg: &str| {
        let e = if range { vm.range_error(msg) } else { vm.type_error(msg) };
        close_err(vm, o, e)
    };
    let Value::Number(n) = v else {
        return bad(vm, false, &format!("{name} size must be a number"));
    };
    if !n.is_finite() || n.trunc() != n {
        return bad(vm, false, &format!("{name} size must be an integer"));
    }
    if !(1.0..=4_294_967_295.0).contains(&n) {
        return bad(vm, true, &format!("{name} size is out of range"));
    }
    Ok(n)
}

fn sized_like(vm: &mut Vm, this: Value, args: Argv, kind: u8, name: &str) -> R<Value> {
    let o = receiver(vm, this, name)?;
    let size = size_arg(vm, o, vm.arg(args, 0), name)?;
    let next = next_of(vm, o)?;
    make_helper(vm, kind, o, next, Value::Undefined, size)
}

fn iter_chunks(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    sized_like(vm, this, args, CHUNKS, "chunks")
}

/// `windows(size, undersized)`: `undersized` is `undefined`, `'only-full'` or `'allow-partial'`,
/// checked after the size and before `next` is read; anything else is a `TypeError` that closes
/// the receiver.
fn iter_windows(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let o = receiver(vm, this, "windows")?;
    let size = size_arg(vm, o, vm.arg(args, 0), "windows")?;
    let allow_partial = match vm.arg(args, 1) {
        Value::Undefined => false,
        Value::String(h) => {
            let c = vm.heap.flat(h)?;
            match c.to_rust_string().as_str() {
                "only-full" => false,
                "allow-partial" => true,
                _ => {
                    let e = vm.type_error("windows: undersized must be 'only-full' or 'allow-partial'");
                    return close_err(vm, o, e);
                }
            }
        }
        _ => {
            let e = vm.type_error("windows: undersized must be 'only-full' or 'allow-partial'");
            return close_err(vm, o, e);
        }
    };
    let next = next_of(vm, o)?;
    let flag = if allow_partial { Value::Bool(true) } else { Value::Undefined };
    make_helper(vm, WINDOWS, o, next, flag, size)
}

/// `flatMap`: values of the inner iterator until it ends, then the next outer value is mapped.
fn flat_map_step(vm: &mut Vm, s: Handle<Obj>, it: Value, next: Value, f: Value) -> R<Option<Value>> {
    loop {
        let inner = sget(vm, s, S_INNER);
        if matches!(inner, Value::Object(_)) {
            let inner_next = sget(vm, s, S_INNER_NEXT);
            match vm.iterator_step(inner, inner_next) {
                Err(e) => return close_err(vm, it, e),
                Ok(Some(v)) => return Ok(Some(v)),
                Ok(None) => {
                    sset(vm, s, S_INNER, Value::Undefined)?;
                    sset(vm, s, S_INNER_NEXT, Value::Undefined)?;
                }
            }
        }
        let Some(value) = vm.iterator_step(it, next)? else {
            return Ok(None);
        };
        let counter = snum(vm, s, S_COUNT);
        let r = vm.with_root(value, |vm| {
            vm.call_value(f, Value::Undefined, &[value, Value::Number(counter)])
        });
        let mapped = match r {
            Ok(v) => v,
            Err(e) => return close_err(vm, it, e),
        };
        sset(vm, s, S_COUNT, Value::Number(counter + 1.0))?;
        let flat = vm.with_root(mapped, |vm| flattenable(vm, mapped, false));
        let (inner, inner_next) = match flat {
            Ok(p) => p,
            Err(e) => return close_err(vm, it, e),
        };
        sset(vm, s, S_INNER, inner)?;
        sset(vm, s, S_INNER_NEXT, inner_next)?;
    }
}

fn helper_next(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let (_, s) = state_of(vm, this, HELPER)?;
    let state = snum(vm, s, S_STATE);
    if state == RUNNING {
        return Err(vm.type_error("Iterator Helper is already running"));
    }
    if state == DONE {
        return vm.iter_result(Value::Undefined, true);
    }
    sset(vm, s, S_STATE, Value::Number(RUNNING))?;
    match step(vm, s) {
        Ok(Some(v)) => {
            sset(vm, s, S_STATE, Value::Number(YIELDED))?;
            vm.with_root(v, |vm| vm.iter_result(v, false))
        }
        Ok(None) => {
            sset(vm, s, S_STATE, Value::Number(DONE))?;
            vm.iter_result(Value::Undefined, true)
        }
        Err(e) => {
            sset(vm, s, S_STATE, Value::Number(DONE))?;
            Err(e)
        }
    }
}

fn helper_return(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let (_, s) = state_of(vm, this, HELPER)?;
    let state = snum(vm, s, S_STATE);
    if state == RUNNING {
        return Err(vm.type_error("Iterator Helper is already running"));
    }
    if state == DONE {
        return vm.iter_result(Value::Undefined, true);
    }
    let it = sget(vm, s, S_ITER);
    if matches!(snum(vm, s, S_KIND) as u8, CHUNKS | WINDOWS) && snum(vm, s, S_COUNT) == 1.0 {
        // The underlying iterator has finished; there is nothing left to close.
        sset(vm, s, S_STATE, Value::Number(DONE))?;
        return vm.iter_result(Value::Undefined, true);
    }
    // Suspended at the start or at a yield, a return completion goes into the loop, which closes
    // the iterators it holds. It is `executing` while their `return` methods run.
    sset(vm, s, S_STATE, Value::Number(RUNNING))?;
    let r = (|| {
        let inner = sget(vm, s, S_INNER);
        if state == YIELDED && matches!(inner, Value::Object(_)) {
            // flatMap: close the inner iterator first; if that throws, the outer one is closed
            // with that error and the error goes on.
            if let Err(e) = vm.iterator_close(inner) {
                return close_err(vm, it, e);
            }
        }
        vm.iterator_close(it)
    })();
    sset(vm, s, S_STATE, Value::Number(DONE))?;
    r?;
    vm.iter_result(Value::Undefined, true)
}

// ---- the eager consumers -------------------------------------------------------------------

fn iter_reduce(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let o = receiver(vm, this, "reduce")?;
    let f = vm.arg(args, 0);
    check_callable(vm, o, f)?;
    let next = next_of(vm, o)?;
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(o);
    vm.temp_roots.push(next);
    let slot = vm.temp_roots.len();
    vm.temp_roots.push(Value::Undefined);
    let r = (|| {
        let mut counter = 0.0;
        let mut acc = if args.len >= 2 {
            vm.arg(args, 1)
        } else {
            let Some(first) = vm.iterator_step(o, next)? else {
                return Err(vm.type_error("Reduce of an empty iterator with no initial value"));
            };
            counter = 1.0;
            first
        };
        loop {
            vm.temp_roots[slot] = acc;
            let Some(value) = vm.iterator_step(o, next)? else {
                return Ok(acc);
            };
            let r = vm.with_root(value, |vm| {
                vm.call_value(f, Value::Undefined, &[acc, value, Value::Number(counter)])
            });
            acc = match r {
                Ok(v) => v,
                Err(e) => return close_err(vm, o, e),
            };
            counter += 1.0;
        }
    })();
    vm.temp_roots.truncate(keep);
    r
}

fn iter_to_array(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let o = receiver(vm, this, "toArray")?;
    let next = next_of(vm, o)?;
    let out = vm.new_array(Vec::new())?;
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(o);
    vm.temp_roots.push(next);
    vm.temp_roots.push(Value::Object(out));
    let r = (|| {
        let mut n = 0;
        while let Some(v) = vm.iterator_step(o, next)? {
            vm.heap.array_set(out, n, v)?;
            n += 1;
        }
        Ok(Value::Object(out))
    })();
    vm.temp_roots.truncate(keep);
    r
}

/// The loop of `forEach`, `some`, `every` and `find`: `test` sees each value and its index and
/// may end the loop with a result, in which case the iterator is closed.
fn consume(
    vm: &mut Vm,
    this: Value,
    args: Argv,
    name: &str,
    mut test: impl FnMut(&mut Vm, Value, Value) -> R<Option<Value>>,
    end: Value,
) -> R<Value> {
    let o = receiver(vm, this, name)?;
    let f = vm.arg(args, 0);
    check_callable(vm, o, f)?;
    let next = next_of(vm, o)?;
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(o);
    vm.temp_roots.push(next);
    let r = (|| {
        let mut counter = 0.0;
        loop {
            let Some(value) = vm.iterator_step(o, next)? else {
                return Ok(end);
            };
            let r = vm.with_root(value, |vm| {
                vm.call_value(f, Value::Undefined, &[value, Value::Number(counter)])
            });
            let result = match r {
                Ok(v) => v,
                Err(e) => return close_err(vm, o, e),
            };
            if let Some(out) = vm.with_root(value, |vm| test(vm, value, result))? {
                vm.with_root(out, |vm| vm.iterator_close(o))?;
                return Ok(out);
            }
            counter += 1.0;
        }
    })();
    vm.temp_roots.truncate(keep);
    r
}

fn iter_for_each(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    consume(vm, this, args, "forEach", |_, _, _| Ok(None), Value::Undefined)
}

fn iter_some(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    consume(
        vm,
        this,
        args,
        "some",
        |vm, _, r| Ok(vm.to_boolean(r).then_some(Value::Bool(true))),
        Value::Bool(false),
    )
}

fn iter_every(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    consume(
        vm,
        this,
        args,
        "every",
        |vm, _, r| Ok((!vm.to_boolean(r)).then_some(Value::Bool(false))),
        Value::Bool(true),
    )
}

fn iter_find(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    consume(
        vm,
        this,
        args,
        "find",
        |vm, v, r| Ok(vm.to_boolean(r).then_some(v)),
        Value::Undefined,
    )
}

/// `includes(value, skippedElements)`: whether the iterator produces `value` (SameValueZero)
/// after the first `skippedElements` values. Closes the iterator on a match.
fn iter_includes(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let o = receiver(vm, this, "includes")?;
    let target = vm.arg(args, 0);
    let skip = vm.arg(args, 1);
    let mut skipped = match skip {
        Value::Undefined => 0.0,
        Value::Number(n) if n.is_nan() => {
            let e = vm.type_error("includes: skippedElements must not be NaN");
            return close_err(vm, o, e);
        }
        Value::Number(n) if n == f64::INFINITY => n,
        Value::Number(n) if n == f64::NEG_INFINITY => {
            let e = vm.range_error("includes: skippedElements must not be negative");
            return close_err(vm, o, e);
        }
        Value::Number(n) if n.trunc() != n => {
            let e = vm.type_error("includes: skippedElements must be an integer");
            return close_err(vm, o, e);
        }
        Value::Number(n) if n < 0.0 || n > 9_007_199_254_740_991.0 => {
            let e = vm.range_error("includes: skippedElements is out of range");
            return close_err(vm, o, e);
        }
        Value::Number(n) => n,
        _ => {
            let e = vm.type_error("includes: skippedElements must be a number");
            return close_err(vm, o, e);
        }
    };
    let next = next_of(vm, o)?;
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(o);
    vm.temp_roots.push(next);
    vm.temp_roots.push(target);
    let r = (|| {
        while skipped > 0.0 {
            if skipped != f64::INFINITY {
                skipped -= 1.0;
            }
            if !step_not_done(vm, o, next)? {
                return Ok(Value::Bool(false));
            }
        }
        loop {
            let Some(value) = vm.iterator_step(o, next)? else {
                return Ok(Value::Bool(false));
            };
            if super::array::same_value_zero(vm, value, target)? {
                vm.iterator_close(o)?;
                return Ok(Value::Bool(true));
            }
        }
    })();
    vm.temp_roots.truncate(keep);
    r
}

/// `join(separator)`: the values as text, `undefined` and `null` as nothing, joined by the
/// separator (a comma when it is `undefined`). The separator is converted before `next` is read;
/// a conversion that throws closes the iterator.
fn iter_join(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    use crate::budget::Budget;
    let o = receiver(vm, this, "join")?;
    let sep_arg = vm.arg(args, 0);
    let sep: Vec<u16> = if matches!(sep_arg, Value::Undefined) {
        vec![b',' as u16]
    } else {
        match vm.to_string(sep_arg) {
            Ok(h) => {
                let c = vm.heap.flat(h)?;
                c.to_units()
            }
            Err(e) => return close_err(vm, o, e),
        }
    };
    let next = next_of(vm, o)?;
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(o);
    vm.temp_roots.push(next);
    let r = (|| {
        let mut out: Vec<u16> = Vec::new();
        let mut first = true;
        while let Some(value) = vm.iterator_step(o, next)? {
            if !first {
                out.extend_from_slice(&sep);
            }
            first = false;
            if !matches!(value, Value::Undefined | Value::Null) {
                let h = match vm.with_root(value, |vm| vm.to_string(value)) {
                    Ok(h) => h,
                    Err(e) => return close_err(vm, o, e),
                };
                let c = vm.heap.flat(h)?;
                vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
                out.extend_from_slice(&c.to_units());
            }
            if out.len() > crate::value::MAX_STRING_LEN {
                let e = vm.range_error("Invalid string length");
                return close_err(vm, o, e);
            }
            // The text built so far is held outside the heap: it must still fit the budget.
            vm.heap.budget.check_fits(2 * out.len() as u64)?;
        }
        let h = vm.heap.new_str(crate::chars::Chars::from_vec(out))?;
        Ok(Value::String(h))
    })();
    vm.temp_roots.truncate(keep);
    r
}

// ---- installation --------------------------------------------------------------------------

impl Vm {
    pub(super) fn install_iterator_helpers(&mut self) -> R<()> {
        let ip = self.realm.iterator_proto;
        let c = self.native("Iterator", 0, iterator_ctor, true)?;
        self.mark_lazy(c);
        self.heap
            .define(c, self.atoms.prototype, Value::Object(ip), PropFlags::FROZEN_HIDDEN)?;
        let a = self.heap.intern_permanent("Iterator")?;
        self.heap.define(self.global, a, Value::Object(c), HIDDEN)?;
        self.realm.iterator_ctor = Value::Object(c);
        self.method(c, "from", 1, iterator_from)?;

        // `constructor` and `@@toStringTag` are accessors whose setters write an own property of
        // the receiver instead of the prototype.
        let tag = self.realm.sym.to_string_tag;
        for (key, name, get, set) in [
            (
                self.atoms.constructor,
                "constructor",
                iterator_get_constructor as NativeFn,
                iterator_set_constructor as NativeFn,
            ),
            (tag, "[Symbol.toStringTag]", iterator_get_tag, iterator_set_tag),
        ] {
            let g = self.native(&format!("get {name}"), 0, get, false)?;
            let s = self.native(&format!("set {name}"), 1, set, false)?;
            self.heap.define_accessor(ip, key, Some(g), Some(s), CONFIG)?;
        }

        for (name, len, f) in [
            ("reduce", 1, iter_reduce as NativeFn),
            ("toArray", 0, iter_to_array),
            ("forEach", 1, iter_for_each),
            ("some", 1, iter_some),
            ("every", 1, iter_every),
            ("find", 1, iter_find),
            ("map", 1, iter_map),
            ("filter", 1, iter_filter),
            ("take", 1, iter_take),
            ("drop", 1, iter_drop),
            ("flatMap", 1, iter_flat_map),
            ("includes", 1, iter_includes),
            ("join", 1, iter_join),
            ("chunks", 1, iter_chunks),
            ("windows", 1, iter_windows),
        ] {
            self.method(ip, name, len, f)?;
        }

        // %IteratorHelperPrototype% and %WrapForValidIteratorPrototype%.
        let hp = self.heap.new_object(Some(ip))?;
        self.realm.iterator_helper_proto = Value::Object(hp);
        self.method(hp, "next", 0, helper_next)?;
        self.method(hp, "return", 0, helper_return)?;
        let t = self.new_str("Iterator Helper")?;
        self.heap.define(hp, tag, t, CONFIG)?;
        let wp = self.heap.new_object(Some(ip))?;
        self.realm.wrap_iter_proto = Value::Object(wp);
        self.method(wp, "next", 0, wrap_next)?;
        self.method(wp, "return", 0, wrap_return)?;
        Ok(())
    }
}
