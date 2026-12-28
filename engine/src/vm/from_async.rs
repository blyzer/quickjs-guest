//! `Array.fromAsync`.
//!
//! The specification writes it as an async closure with eight places that wait, so the engine
//! writes it the same way: as an async function in script, compiled the first time it is called
//! and kept in `Realm::promise_fns[FROM_ASYNC]`. Nothing is paid until then; the cost of the first
//! call (compiling about seventy lines) is charged like any other code and is the same on every
//! target.
//!
//! The script reaches the language only through a handful of natives passed to it when it is
//! built, so a program that replaces `Array`, `Promise`, `Reflect` or `Symbol` cannot change what
//! `fromAsync` does. Each native is one abstract operation of the specification that script
//! cannot spell without an observable side effect (`IsConstructor`, `CreateDataPropertyOrThrow`,
//! `Call`, `ToObject`, `ArrayCreate`, `LengthOfArrayLike`, `GetIteratorFromMethod`).

use super::array::{array_create, create_i, is_constructor, len_of};
use super::compile::compile_program_metered;
use super::{Argv, Key, Vm, R};
use crate::syntax::ParseContext;
use crate::value::Value;

/// Index into `Realm::promise_fns`.
const FROM_ASYNC: usize = 24;

const SOURCE: &str = r#"(function (isCtor, makeA, defineProp, lengthOf, iterFrom, call, toObject, throwTE, asyncSym, syncSym) {
  'use strict';
  function getMethod(o, key) {
    var f = o[key];
    if (f === undefined || f === null) return undefined;
    if (typeof f !== 'function') throwTE('Array.fromAsync: an iterator method is not a function');
    return f;
  }
  async function closeAfterThrow(it) {
    try {
      var r = it.return;
      if (r !== undefined && r !== null) await call(r, it);
    } catch (ignored) {}
  }
  return async function fromAsync(C, asyncItems, mapfn, thisArg) {
    var mapping = false;
    if (mapfn !== undefined) {
      if (typeof mapfn !== 'function') throwTE('Array.fromAsync: the map function is not callable');
      mapping = true;
    }
    var usingAsync = getMethod(asyncItems, asyncSym);
    var usingSync = undefined;
    if (usingAsync === undefined) usingSync = getMethod(asyncItems, syncSym);
    if (usingAsync !== undefined || usingSync !== undefined) {
      var rec = usingAsync !== undefined ? iterFrom(asyncItems, usingAsync, false) : iterFrom(asyncItems, usingSync, true);
      var it = rec[0], next = rec[1];
      var A = makeA(C, false, 0);
      var k = 0;
      while (true) {
        if (k >= 9007199254740991) {
          await closeAfterThrow(it);
          throwTE('Array.fromAsync: too many elements');
        }
        var nextResult = await call(next, it);
        if ((typeof nextResult !== 'object' && typeof nextResult !== 'function') || nextResult === null) {
          throwTE('Array.fromAsync: an iterator result is not an object');
        }
        if (nextResult.done) {
          A.length = k;
          return A;
        }
        var value = nextResult.value;
        var mapped = value;
        if (mapping) {
          try {
            mapped = call(mapfn, thisArg, value, k);
          } catch (e) {
            await closeAfterThrow(it);
            throw e;
          }
          try {
            mapped = await mapped;
          } catch (e) {
            await closeAfterThrow(it);
            throw e;
          }
        }
        try {
          defineProp(A, k, mapped);
        } catch (e) {
          await closeAfterThrow(it);
          throw e;
        }
        k++;
      }
    }
    var arrayLike = toObject(asyncItems);
    var len = lengthOf(arrayLike);
    var B = makeA(C, true, len);
    for (var i = 0; i < len; i++) {
      var kValue = await arrayLike[i];
      var m = kValue;
      if (mapping) m = await call(mapfn, thisArg, kValue, i);
      defineProp(B, i, m);
    }
    B.length = len;
    return B;
  };
})"#;

/// `IsConstructor(C) ? Construct(C[, len]) : ArrayCreate(len)`.
fn make_a(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let c = vm.arg(args, 0);
    let with_len = vm.to_boolean(vm.arg(args, 1));
    let len = match vm.arg(args, 2) {
        Value::Number(n) => n,
        _ => 0.0,
    };
    if is_constructor(vm, c) {
        let r = if with_len {
            vm.construct_value(c, &[Value::Number(len)])?
        } else {
            vm.construct_value(c, &[])?
        };
        if !matches!(r, Value::Object(_)) {
            return Err(vm.type_error("constructor did not return an object"));
        }
        return Ok(r);
    }
    Ok(Value::Object(array_create(vm, if with_len { len } else { 0.0 })?))
}

/// `CreateDataPropertyOrThrow(A, k, v)`.
fn define_prop(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let Value::Object(a) = vm.arg(args, 0) else {
        return Err(vm.type_error("Array.fromAsync: the result is not an object"));
    };
    let Value::Number(k) = vm.arg(args, 1) else {
        return Err(vm.type_error("Array.fromAsync: bad index"));
    };
    create_i(vm, a, k, vm.arg(args, 2))?;
    Ok(Value::Undefined)
}

fn length_of(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let Value::Object(o) = vm.arg(args, 0) else {
        return Err(vm.type_error("Array.fromAsync: not an object"));
    };
    Ok(Value::Number(len_of(vm, o)?))
}

/// `GetIteratorFromMethod(obj, method)`, wrapped by `CreateAsyncFromSyncIterator` for a sync
/// iterable: the pair `[iterator, next]`.
fn iter_from(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let obj = vm.arg(args, 0);
    let method = vm.arg(args, 1);
    let wrap = vm.to_boolean(vm.arg(args, 2));
    let (it, next) = if wrap {
        let (it, next) = vm.get_iterator_with(obj, method)?;
        vm.create_async_from_sync(it, next)?
    } else {
        let it = vm.call_value(method, obj, &[])?;
        if !matches!(it, Value::Object(_)) {
            return Err(vm.type_error("result of the Symbol.asyncIterator method is not an object"));
        }
        let next = vm.with_root(it, |vm| vm.get_value(it, Key::Atom(vm.atoms.next)))?;
        (it, next)
    };
    let a = vm.with_root(it, |vm| vm.with_root(next, |vm| vm.new_array(vec![it, next])))?;
    Ok(Value::Object(a))
}

/// `Call(f, thisArg, args...)`.
fn call(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    vm.room_for_args(args.len)?;
    let all = vm.args_vec(args);
    let f = all.first().copied().unwrap_or(Value::Undefined);
    let this = all.get(1).copied().unwrap_or(Value::Undefined);
    let rest: Vec<Value> = all.get(2..).unwrap_or(&[]).to_vec();
    if !vm.is_callable(f) {
        let what = vm.describe(f);
        return Err(vm.type_error(&format!("{what} is not a function")));
    }
    vm.call_value(f, this, &rest)
}

fn to_object(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    Ok(Value::Object(vm.to_object(v)?))
}

fn throw_te(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let m = vm.arg(args, 0);
    let msg = match m {
        Value::String(h) => vm.heap.to_rust_string(h)?,
        _ => String::from("Array.fromAsync failed"),
    };
    Err(vm.type_error(&msg))
}

fn is_ctor(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    Ok(Value::Bool(is_constructor(vm, v)))
}

/// Compile the script and build the function from it, rooting what is half built.
fn build(vm: &mut Vm) -> R<Value> {
    let (compiled, ()) = vm.compile_text(
        SOURCE.chars().collect(),
        ParseContext::default(),
        "the Array.fromAsync source",
        |heap, program, meter| Ok((compile_program_metered(heap, program, meter)?, ())),
    )?;
    let factory = vm.exec_module(compiled)?;
    let known = vm.natives.len();
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(factory);
    let r = (|| {
        let mut natives = Vec::new();
        for (name, len, f) in [
            ("isConstructor", 1, is_ctor as super::NativeFn),
            ("makeArray", 3, make_a),
            ("defineProperty", 3, define_prop),
            ("lengthOf", 1, length_of),
            ("iteratorFrom", 3, iter_from),
            ("call", 2, call),
            ("toObject", 1, to_object),
            ("throwTypeError", 1, throw_te),
        ] {
            let n = Value::Object(vm.native(name, len, f, false)?);
            vm.temp_roots.push(n);
            natives.push(n);
        }
        natives.push(Value::Symbol(vm.realm.sym.async_iterator));
        natives.push(Value::Symbol(vm.realm.sym.iterator));
        vm.call_value(factory, Value::Undefined, &natives)
    })();
    if r.is_err() {
        // They were for the function that was not made.
        vm.natives.truncate(known);
    }
    vm.temp_roots.truncate(keep);
    r
}

pub(super) fn array_from_async(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let inner = match vm.realm.promise_fns[FROM_ASYNC] {
        Value::Undefined => {
            let f = build(vm)?;
            vm.realm.promise_fns[FROM_ASYNC] = f;
            f
        }
        f => f,
    };
    vm.call_value(
        inner,
        Value::Undefined,
        &[this, vm.arg(args, 0), vm.arg(args, 1), vm.arg(args, 2)],
    )
}
