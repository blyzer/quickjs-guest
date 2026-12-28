//! Explicit resource management: what `using` does when it runs (`Op::Dispose`), `DisposableStack`,
//! `AsyncDisposableStack` and `SuppressedError`.
//!
//! What a scope or a stack has to dispose is a `Class::Disposables`. The scope's is made with its first resource and
//! never seen by a script. The loop that disposes is compiled code for a scope (`compile_dispose.rs`), and native
//! for `DisposableStack.prototype.dispose`. `disposeAsync` has to wait between two calls, so it is an async function in
//! script whose one scope takes over what the stack holds.

use super::array::MADE_BYTES;
use super::code::*;
use super::compile::compile_program_metered;
use super::realm::HIDDEN;
use super::{Argv, Ex, Key, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::atom::Atom;
use crate::heap::shrink_spare;
use crate::shape::PropFlags;
use crate::syntax::ParseContext;
use crate::value::{list_step, Class, Disposables, Obj, Resource, Value, RESOURCE_BYTES};

/// Indices into `Realm::promise_fns`: the native over which a `Symbol.dispose` method is bound when an async scope
/// uses it, and the function of `disposeAsync`, compiled the first time it is called.
const F_SYNC_METHOD: usize = 26;
const DISPOSE_ASYNC: usize = 27;

/// The value is the stack itself, and the scope takes over what it holds (`Disposables::handed`).
const DISPOSE_ASYNC_SOURCE: &str = "(async function disposeAsync(s) { 'use strict'; await using held = s; })";

const CONFIG: PropFlags = PropFlags(PropFlags::CONFIGURABLE);

/// What a `Disposables` belongs to: a scope, or an object of one of the two constructors.
const SCOPE: u8 = 2;
const SYNC: u8 = 0;
const ASYNC: u8 = 1;

const NAMES: [&str; 2] = ["DisposableStack", "AsyncDisposableStack"];

impl Vm {
    pub(super) fn install_dispose(&mut self) -> R<()> {
        let w = self.realm.sym;
        // SuppressedError
        let sp = self.realm.suppressed_error_proto;
        let error = self.heap.intern_permanent("Error")?;
        let error = self.get_obj(self.global, Key::Atom(error), Value::Undefined)?;
        for (name, text) in [(self.atoms.name, "SuppressedError"), (self.atoms.message, "")] {
            let text = self.new_str(text)?;
            self.heap.define(sp, name, text, HIDDEN)?;
        }
        let c = self.constructor("SuppressedError", 3, suppressed_error_ctor, sp)?;
        if let Value::Object(e) = error {
            self.heap.set_proto(c, Some(e));
        }

        self.install_stack::<SYNC>("dispose", stack_dispose, stack_ctor::<SYNC>, w.dispose)?;
        self.install_stack::<ASYNC>(
            "disposeAsync",
            stack_dispose_async,
            stack_ctor::<ASYNC>,
            w.async_dispose,
        )?;

        let f = self.native("[Symbol.dispose]", 0, iterator_dispose, false)?;
        self.heap
            .define(self.realm.iterator_proto, w.dispose, Value::Object(f), HIDDEN)?;
        let f = self.native("[Symbol.asyncDispose]", 0, async_iterator_dispose, false)?;
        self.heap.define(
            self.realm.async_iterator_proto,
            w.async_dispose,
            Value::Object(f),
            HIDDEN,
        )?;
        let f = self.native("", 0, sync_method_fn, false)?;
        self.realm.promise_fns[F_SYNC_METHOD] = Value::Object(f);
        Ok(())
    }

    fn install_stack<const K: u8>(&mut self, name: &str, dispose: NativeFn, ctor: NativeFn, symbol: Atom) -> R<()> {
        let proto = self.realm.disposable_protos[K as usize];
        self.method(proto, "adopt", 2, stack_adopt::<K>)?;
        self.method(proto, "defer", 1, stack_defer::<K>)?;
        let f = self.method(proto, name, 0, dispose)?;
        self.method(proto, "move", 0, stack_move::<K>)?;
        self.method(proto, "use", 1, stack_use::<K>)?;
        let disposed = self.heap.intern_permanent("disposed")?;
        self.getter(proto, Key::Atom(disposed), "disposed", stack_disposed::<K>)?;
        let c = self.constructor(NAMES[K as usize], 0, ctor, proto)?;
        self.mark_lazy(c);
        self.heap.define(proto, symbol, Value::Object(f), HIDDEN)?;
        let tag = self.new_str(NAMES[K as usize])?;
        self.heap.define(proto, self.realm.sym.to_string_tag, tag, CONFIG)?;
        Ok(())
    }

    /// `Op::Dispose`.
    #[inline(never)]
    pub(super) fn dispose_step(&mut self, step: u8) -> R<()> {
        let n = self.stack.len();
        let top = self.stack[n - 1];
        match step {
            DISPOSE_ADD | DISPOSE_ADD_ASYNC => {
                let list = self.use_in_scope(top, self.stack[n - 2], step == DISPOSE_ADD_ASYNC)?;
                self.stack[n - 1] = list;
            }
            DISPOSE_NEXT => {
                let next = match top {
                    Value::Object(h) => self.next_disposal(h)?,
                    _ => None,
                };
                let (method, this) = next.unwrap_or((Value::Undefined, Value::Undefined));
                self.stack[n - 1] = method;
                self.stack.push(this);
                self.stack.push(Value::Bool(next.is_some()));
            }
            DISPOSE_AWAITS => {
                let awaits = match top {
                    Value::Object(h) => {
                        let d = self.disposables_mut(h);
                        d.has_awaited |= d.awaits && d.counts;
                        std::mem::take(&mut d.awaits)
                    }
                    _ => false,
                };
                self.stack[n - 1] = Value::Bool(awaits);
            }
            _ => {
                let (before, kind) = (self.stack[n - 3], self.stack[n - 2]);
                if matches!(kind, Value::Number(k) if k == KIND_THROW as f64) {
                    let e = self.suppressed_error(top, before)?;
                    self.stack[n - 3] = Value::Object(e);
                } else {
                    self.stack[n - 3] = top;
                    self.stack[n - 2] = Value::Number(KIND_THROW as f64);
                }
                self.stack.pop();
            }
        }
        Ok(())
    }

    fn disposables_mut(&mut self, h: Handle<Obj>) -> &mut Disposables {
        match self.heap.class_mut(h) {
            Class::Disposables(d) => d,
            _ => unreachable!("only this file makes them"),
        }
    }

    /// `AddDisposableResource` to what a scope holds, `list` (`undefined` while that is nothing).
    fn use_in_scope(&mut self, list: Value, v: Value, is_async: bool) -> R<Value> {
        if let Value::Object(h) = v {
            if let Class::Disposables(d) = self.heap.class_mut(h) {
                if std::mem::take(&mut d.handed) {
                    return Ok(v);
                }
            }
        }
        if !is_async && matches!(v, Value::Undefined | Value::Null) {
            return Ok(list);
        }
        let method = self.dispose_method(v, is_async)?;
        let h = match list {
            Value::Object(h) => h,
            _ => self
                .heap
                .new_object_of(None, Class::Disposables(Box::new(Disposables::new(SCOPE))))?,
        };
        self.add_disposable(h, v, method, is_async)?;
        Ok(Value::Object(h))
    }

    /// `GetDisposeMethod`, `undefined` for a value that is nothing.
    fn dispose_method(&mut self, v: Value, is_async: bool) -> R<Value> {
        if matches!(v, Value::Undefined | Value::Null) {
            return Ok(Value::Undefined);
        }
        if !matches!(v, Value::Object(_)) {
            let what = self.describe(v);
            return Err(self.type_error(&format!("{what} is not an object to dispose")));
        }
        let w = self.realm.sym;
        if is_async {
            if let Some(m) = self.method_to_dispose(v, w.async_dispose)? {
                return Ok(m);
            }
        }
        let Some(m) = self.method_to_dispose(v, w.dispose)? else {
            let name = if is_async {
                "Symbol.asyncDispose"
            } else {
                "Symbol.dispose"
            };
            return Err(self.type_error(&format!("the object to dispose has no {name} method")));
        };
        if is_async {
            // What it returns is not waited for, and what it throws comes as a rejection.
            return self.promise_fn(F_SYNC_METHOD, v, vec![m], 0, false);
        }
        Ok(m)
    }

    /// `GetMethod`.
    fn method_to_dispose(&mut self, v: Value, name: Atom) -> R<Option<Value>> {
        let m = self.get_value(v, Key::Atom(name))?;
        if matches!(m, Value::Undefined | Value::Null) {
            return Ok(None);
        }
        if !self.is_callable(m) {
            let what = self.describe(m);
            return Err(self.type_error(&format!("{what} is not a function")));
        }
        Ok(Some(m))
    }

    fn add_disposable(&mut self, h: Handle<Obj>, value: Value, method: Value, is_async: bool) -> R<()> {
        let n = self.disposables_mut(h).items.len();
        let items = &mut self.disposables_mut(h).items;
        if n == items.capacity() {
            crate::budget::grow_list(items, 1, n.max(4))?;
        }
        self.heap.alloc_charge(list_step(n, RESOURCE_BYTES))?;
        self.disposables_mut(h).items.push(Resource {
            value,
            method,
            is_async,
        });
        Ok(())
    }

    /// What `DisposeResources` calls next: a method and its `this`. Where it only waits it is `%Function.prototype%`,
    /// which does nothing.
    fn next_disposal(&mut self, h: Handle<Obj>) -> R<Option<(Value, Value)>> {
        let nothing = (Value::Object(self.realm.function_proto), Value::Undefined);
        loop {
            self.heap.budget.charge(1)?;
            let d = self.disposables_mut(h);
            // Something async was nothing: one turn of the job queue passes, unless one has.
            let waits = d.needs_await && !d.has_awaited;
            if waits && d.items.last().is_none_or(|r| !r.is_async) {
                (d.needs_await, d.awaits, d.counts) = (false, true, false);
                return Ok(Some(nothing));
            }
            let before = d.bytes();
            let Some(r) = d.items.pop() else {
                return Ok(None);
            };
            shrink_spare(&mut d.items);
            let freed = before - d.bytes();
            if r.method.is_undefined() {
                d.needs_await = true;
            } else {
                (d.awaits, d.counts) = (r.is_async, true);
            }
            self.heap.budget.release(freed);
            if !r.method.is_undefined() {
                return Ok(Some((r.method, r.value)));
            }
        }
    }

    /// The error for `error` thrown while `suppressed` was on its way.
    fn suppressed_error(&mut self, error: Value, suppressed: Value) -> R<Handle<Obj>> {
        let class = self.error_class()?;
        let o = self
            .heap
            .new_object_of(Some(self.realm.suppressed_error_proto), class)?;
        self.define_suppressed(o, error, suppressed)?;
        Ok(o)
    }

    fn define_suppressed(&mut self, o: Handle<Obj>, error: Value, suppressed: Value) -> R<()> {
        for (name, v) in [("error", error), ("suppressed", suppressed)] {
            let name = self.heap.intern_permanent(name)?;
            self.heap.define(o, name, v, HIDDEN)?;
        }
        Ok(())
    }

    /// The stack `this` is, which has to be one of the kind.
    fn this_stack<const K: u8>(&mut self, this: Value) -> R<Handle<Obj>> {
        if let Value::Object(h) = this {
            if matches!(self.heap.class(h), Class::Disposables(d) if d.kind == K) {
                return Ok(h);
            }
        }
        Err(self.type_error(&format!(
            "not {} object",
            ["a DisposableStack", "an AsyncDisposableStack"][K as usize]
        )))
    }

    /// The same, for what only a stack that is not disposed can do.
    fn open_stack<const K: u8>(&mut self, this: Value) -> R<Handle<Obj>> {
        let h = self.this_stack::<K>(this)?;
        if self.disposables_mut(h).disposed {
            return Err(self.reference_error(&format!("the {} is already disposed", NAMES[K as usize])));
        }
        Ok(h)
    }

    /// The end of a `use` that began with `h`: the stack that has the resources now, if it was moved meanwhile.
    fn end_use(&mut self, mut h: Handle<Obj>) -> R<Handle<Obj>> {
        let mut paid = Ok(());
        loop {
            // A stop ends the call for every stack all the same.
            paid = paid.and_then(|()| self.heap.budget.charge(1));
            let d = self.disposables_mut(h);
            d.in_use -= 1;
            let to = d.moved_to;
            if d.in_use == 0 {
                d.moved_to = None;
            }
            match to {
                Some(to) => h = to,
                None => return Ok(paid.map(|()| h)?),
            }
        }
    }

    fn callable(&mut self, f: Value) -> R<()> {
        if !self.is_callable(f) {
            let what = self.describe(f);
            return Err(self.type_error(&format!("{what} is not a function")));
        }
        Ok(())
    }

    /// `DisposeResources` where nothing waits.
    fn dispose_now(&mut self, h: Handle<Obj>) -> R<()> {
        let mut turn = 0;
        let mut thrown: Option<Value> = None;
        while let Some((method, this)) = self.next_disposal(h)? {
            let keep = self.temp_roots.len();
            self.temp_roots.extend([method, this]);
            self.temp_roots.extend(thrown);
            self.room_each(turn, 2 * MADE_BYTES);
            turn += 1;
            let r = self.call_value(method, this, &[]);
            let r = match (r, thrown) {
                (Ok(_), _) => Ok(thrown),
                (Err(Ex::Throw(e)), None) => Ok(Some(e)),
                (Err(Ex::Throw(e)), Some(before)) => {
                    self.last_room_beside(e, MADE_BYTES);
                    self.suppressed_error(e, before).map(|e| Some(Value::Object(e)))
                }
                (Err(e), _) => Err(e),
            };
            self.temp_roots.truncate(keep);
            thrown = r?;
        }
        thrown.map_or(Ok(()), |e| Err(Ex::Throw(e)))
    }
}

fn suppressed_error_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    let class = vm.error_class()?;
    let o = match (construct, this) {
        (true, Value::Object(o)) => {
            vm.heap.set_class(o, class);
            o
        }
        _ => vm.heap.new_object_of(Some(vm.realm.suppressed_error_proto), class)?,
    };
    let (error, suppressed, message) = (vm.arg(args, 0), vm.arg(args, 1), vm.arg(args, 2));
    vm.with_root(Value::Object(o), |vm| {
        if !message.is_undefined() {
            let s = vm.to_string(message)?;
            vm.heap.define(o, vm.atoms.message, Value::String(s), HIDDEN)?;
        }
        vm.define_suppressed(o, error, suppressed)
    })?;
    Ok(Value::Object(o))
}

fn stack_ctor<const K: u8>(vm: &mut Vm, this: Value, _: Argv, construct: bool) -> R<Value> {
    let nt = vm.take_new_target(construct);
    let (true, Value::Object(o)) = (construct, this) else {
        return Err(vm.type_error(&format!("Constructor {} requires 'new'", NAMES[K as usize])));
    };
    vm.proto_from_nt_for(o, nt, vm.realm.disposable_protos[K as usize])?;
    vm.heap
        .set_class_charged(o, Class::Disposables(Box::new(Disposables::new(K))))?;
    Ok(this)
}

fn stack_disposed<const K: u8>(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let h = vm.this_stack::<K>(this)?;
    Ok(Value::Bool(vm.disposables_mut(h).disposed))
}

fn stack_use<const K: u8>(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.open_stack::<K>(this)?;
    let v = vm.arg(args, 0);
    if K == SYNC && matches!(v, Value::Undefined | Value::Null) {
        return Ok(v);
    }
    vm.disposables_mut(h).in_use += 1;
    let method = vm.dispose_method(v, K == ASYNC);
    // A getter of the method can have moved the stack, more than once, and its resources are now another's.
    let to = vm.end_use(h)?;
    let method = method?;
    // If it disposed the stack, that is over, or past the end of the list, where this would go.
    if !vm.disposables_mut(to).disposed {
        vm.add_disposable(to, v, method, K == ASYNC)?;
    }
    Ok(v)
}

fn stack_adopt<const K: u8>(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.open_stack::<K>(this)?;
    let (v, on_dispose) = (vm.arg(args, 0), vm.arg(args, 1));
    vm.callable(on_dispose)?;
    let Value::Object(target) = on_dispose else {
        unreachable!("it can be called")
    };
    // No script sees this function.
    let bound = Class::Bound {
        target,
        this: Value::Undefined,
        args: vec![v].into(),
        ctor: false,
    };
    let f = vm.heap.new_object_of(None, bound)?;
    vm.add_disposable(h, Value::Undefined, Value::Object(f), K == ASYNC)?;
    Ok(v)
}

fn stack_defer<const K: u8>(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.open_stack::<K>(this)?;
    let on_dispose = vm.arg(args, 0);
    vm.callable(on_dispose)?;
    vm.add_disposable(h, Value::Undefined, on_dispose, K == ASYNC)?;
    Ok(Value::Undefined)
}

fn stack_move<const K: u8>(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let h = vm.open_stack::<K>(this)?;
    let proto = vm.realm.disposable_protos[K as usize];
    let to = vm
        .heap
        .new_object_of(Some(proto), Class::Disposables(Box::new(Disposables::new(K))))?;
    let d = vm.disposables_mut(h);
    d.disposed = true;
    let in_use = d.in_use;
    if in_use > 0 {
        d.moved_to = Some(to);
    }
    // What it counts for goes along.
    let items = std::mem::take(&mut d.items);
    let d = vm.disposables_mut(to);
    (d.items, d.in_use) = (items, in_use);
    Ok(Value::Object(to))
}

fn stack_dispose(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let h = vm.this_stack::<SYNC>(this)?;
    if !std::mem::replace(&mut vm.disposables_mut(h).disposed, true) {
        vm.with_root(this, |vm| vm.dispose_now(h))?;
    }
    Ok(Value::Undefined)
}

fn stack_dispose_async(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let h = match vm.this_stack::<ASYNC>(this) {
        Ok(h) => h,
        Err(Ex::Throw(e)) => return settled_promise(vm, false, e),
        Err(e) => return Err(e),
    };
    if vm.disposables_mut(h).disposed {
        return settled_promise(vm, true, Value::Undefined);
    }
    let f = match vm.realm.promise_fns[DISPOSE_ASYNC] {
        Value::Undefined => {
            let (compiled, ()) = vm.compile_text(
                DISPOSE_ASYNC_SOURCE.chars().collect(),
                ParseContext::default(),
                "the disposeAsync source",
                |heap, program, meter| Ok((compile_program_metered(heap, program, meter)?, ())),
            )?;
            let f = vm.exec_module(compiled)?;
            vm.realm.promise_fns[DISPOSE_ASYNC] = f;
            f
        }
        f => f,
    };
    let d = vm.disposables_mut(h);
    (d.disposed, d.handed) = (true, true);
    let r = vm.call_value(f, Value::Undefined, &[this]);
    let d = vm.disposables_mut(h);
    if std::mem::take(&mut d.handed) {
        // There was no room on the stack to start it, and nothing is disposed.
        d.disposed = false;
    }
    r
}

fn settled_promise(vm: &mut Vm, ok: bool, v: Value) -> R<Value> {
    vm.with_root(v, |vm| {
        let cap = vm.new_capability_direct(vm.realm.promise_ctor)?;
        vm.with_root(cap.promise, |vm| vm.cap_settle(cap, ok, v))?;
        Ok(cap.promise)
    })
}

/// A `Symbol.dispose` method (the argument) for an async scope: a promise for `undefined`, or rejected with what it
/// throws.
fn sync_method_fn(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let method = vm.arg(args, 0);
    let (ok, v) = match vm.call_value(method, this, &[]) {
        Ok(_) => (true, Value::Undefined),
        Err(Ex::Throw(e)) => (false, e),
        Err(e) => return Err(e),
    };
    settled_promise(vm, ok, v)
}

/// `Iterator.prototype[Symbol.dispose]`.
fn iterator_dispose(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    if let Some(f) = vm.method_to_dispose(this, vm.atoms.ret)? {
        vm.call_value(f, this, &[])?;
    }
    Ok(Value::Undefined)
}

/// `%AsyncIteratorPrototype%[Symbol.asyncDispose]`.
fn async_iterator_dispose(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let ctor = vm.realm.promise_ctor;
    let inner: R<Option<Value>> = (|| {
        let Some(f) = vm.method_to_dispose(this, vm.atoms.ret)? else {
            return Ok(None);
        };
        let result = vm.call_value(f, this, &[])?;
        vm.promise_resolve_with(ctor, result).map(Some)
    })();
    let inner = match inner {
        Ok(Some(Value::Object(p))) => p,
        Ok(_) => return settled_promise(vm, true, Value::Undefined),
        Err(Ex::Throw(e)) => return settled_promise(vm, false, e),
        Err(e) => return Err(e),
    };
    vm.with_root(Value::Object(inner), |vm| {
        let cap = vm.new_capability_direct(ctor)?;
        // `%Function.prototype%` gives `undefined` for whatever the promise gives.
        let nothing = Value::Object(vm.realm.function_proto);
        vm.with_root(cap.promise, |vm| {
            vm.perform_then(inner, nothing, Value::Undefined, Some(cap))
        })?;
        Ok(cap.promise)
    })
}
