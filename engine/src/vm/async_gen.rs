//! Async generators and `for await`.
//!
//! An async generator is a generator (`generator.rs`: its frame is saved as plain heap data)
//! that also keeps a queue of the `next`, `throw` and `return` calls waiting for it
//! (`GenState::ag`). Each call returns a promise and joins the queue; the generator serves the
//! queue front to back. Serving a request runs the body until it `yield`s (the request's promise
//! is fulfilled with `{ value, done: false }`), finishes (`done: true`) or throws (the promise is
//! rejected). An `await` in the body suspends the same frame, registers a reaction on the awaited
//! promise and leaves the generator marked as executing, so calls that arrive meanwhile only
//! queue. Nothing here is a Rust closure or a native stack: a suspended async generator, and
//! every request waiting on it, is heap data that is charged to the memory budget and collected
//! like any object.
//!
//! The ops `YieldAsync` and `Yield` (used for `await`) tell the driver which of the two stopped
//! the body: `YieldAsync` sets `Vm::ag_yield`.
//!
//! `for await` over a sync iterable goes through an `AsyncFromSyncIterator`: an object holding the
//! sync iterator and its `next`, whose methods return promises.

use super::generator::GEN_CONFIG;
use super::promise::Cap;
use super::{Argv, Ex, Key, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::shape::PropFlags;
use crate::value::{AgReq, Class, GenPhase, Obj, Value};

/// Indices into `Realm::promise_fns` after the ones `async_fn.rs` uses.
pub(super) const F_AG_OK: usize = 13;
pub(super) const F_AG_ERR: usize = 14;
pub(super) const F_AGRET_OK: usize = 15;
pub(super) const F_AGRET_ERR: usize = 16;
pub(super) const F_AFS_OK: usize = 17;
pub(super) const F_AFS_ERR: usize = 18;

impl Vm {
    pub(super) fn install_async_gen(&mut self) -> R<()> {
        for (i, f) in [
            (F_AG_OK, ag_ok_fn as NativeFn),
            (F_AG_ERR, ag_err_fn),
            (F_AGRET_OK, agret_ok_fn),
            (F_AGRET_ERR, agret_err_fn),
            (F_AFS_OK, afs_ok_fn),
            (F_AFS_ERR, afs_err_fn),
        ] {
            let n = self.native("", 1, f, false)?;
            self.realm.promise_fns[i] = Value::Object(n);
        }
        let w = self.realm.sym;
        let (aip, agp, agfp, afsp) = (
            self.realm.async_iterator_proto,
            self.realm.async_generator_proto,
            self.realm.async_generator_function_proto,
            self.realm.async_from_sync_proto,
        );
        // %AsyncIteratorPrototype%[@@asyncIterator]() returns `this`.
        let me = self.native("[Symbol.asyncIterator]", 0, async_iterator_self, false)?;
        self.heap
            .define(aip, w.async_iterator, Value::Object(me), super::realm::HIDDEN)?;
        for (name, len, f) in [
            ("next", 1, ag_next as NativeFn),
            ("return", 1, ag_return),
            ("throw", 1, ag_throw),
        ] {
            self.method(agp, name, len, f)?;
        }
        for (name, len, f) in [
            ("next", 1, afs_next as NativeFn),
            ("return", 1, afs_return),
            ("throw", 1, afs_throw),
        ] {
            self.method(afsp, name, len, f)?;
        }
        let tag = self.new_str("AsyncGenerator")?;
        self.heap.define(agp, w.to_string_tag, tag, GEN_CONFIG)?;
        self.heap
            .define(agp, self.atoms.constructor, Value::Object(agfp), GEN_CONFIG)?;
        self.heap
            .define(agfp, self.atoms.prototype, Value::Object(agp), GEN_CONFIG)?;
        let tag = self.new_str("AsyncGeneratorFunction")?;
        self.heap.define(agfp, w.to_string_tag, tag, GEN_CONFIG)?;
        Ok(())
    }

    // ---- the driver --------------------------------------------------------------

    /// `next`, `throw` or `return` on an async generator: queue the request and serve the queue if
    /// the generator is idle. The call always returns a promise; a `this` that is not an async
    /// generator gives a rejected one.
    fn ag_request(&mut self, this: Value, mode: u8, v: Value) -> R<Value> {
        let p = self.new_promise()?;
        let keep = self.temp_roots.len();
        self.temp_roots.push(Value::Object(p));
        self.temp_roots.push(v);
        let r = (|| {
            let g = match this {
                Value::Object(g) if self.heap.ag(g).is_some() => g,
                _ => {
                    let what = self.describe(this);
                    let e = self.type_error(&format!("{what} is not an async generator object"));
                    if let Ex::Throw(ev) = e {
                        self.settle(p, 2, ev)?;
                        return Ok(Value::Object(p));
                    }
                    return Err(e);
                }
            };
            self.heap.ag_enqueue(
                g,
                AgReq {
                    mode,
                    value: v,
                    promise: p,
                },
            )?;
            let a = self.heap.ag(g).expect("an async generator");
            if !a.executing && !a.awaiting_return {
                self.ag_drain(g)?;
            }
            Ok(Value::Object(p))
        })();
        self.temp_roots.truncate(keep);
        r
    }

    /// Serve the queue until it is empty or the body is waiting on an `await`.
    pub(super) fn ag_drain(&mut self, g: Handle<Obj>) -> R<()> {
        let keep = self.temp_roots.len();
        self.temp_roots.push(Value::Object(g));
        let r = self.ag_drain_loop(g);
        let r = self.or_close(g, r);
        self.temp_roots.truncate(keep);
        r
    }

    fn ag_drain_loop(&mut self, g: Handle<Obj>) -> R<()> {
        loop {
            let a = self.heap.ag(g).expect("an async generator");
            if a.executing || a.awaiting_return {
                return Ok(());
            }
            let Some(&req) = a.queue.front() else {
                return Ok(());
            };
            if self.heap.gen_phase(g) == Some(GenPhase::Start) && req.mode != 0 {
                // `throw` and `return` at the start end the generator without running it.
                self.gen_finish(g);
            }
            if self.heap.gen_phase(g) == Some(GenPhase::Done) {
                match req.mode {
                    0 => {
                        let req = self.heap.ag_dequeue(g).expect("a request");
                        self.ag_complete(req, Value::Undefined, true, true)?;
                    }
                    1 => {
                        let req = self.heap.ag_dequeue(g).expect("a request");
                        self.ag_complete(req, req.value, false, false)?;
                    }
                    _ => {
                        // `return(v)` on a finished generator waits for `v` to settle.
                        self.heap.ag_mut(g).expect("an async generator").awaiting_return = true;
                        let c = self.realm.promise_ctor;
                        match self.promise_resolve_with(c, req.value) {
                            Err(Ex::Throw(e)) => {
                                self.heap.ag_mut(g).expect("an async generator").awaiting_return = false;
                                let req = self.heap.ag_dequeue(g).expect("a request");
                                self.ag_complete(req, e, false, false)?;
                            }
                            Err(e) => return Err(e),
                            Ok(pr) => {
                                let Value::Object(ph) = pr else {
                                    return Err(self.type_error("a promise was expected"));
                                };
                                self.ag_then(ph, g, F_AGRET_OK, F_AGRET_ERR)?;
                                return Ok(());
                            }
                        }
                    }
                }
                continue;
            }
            self.ag_run(g, req.mode, req.value)?;
        }
    }

    /// Settle the promise of a request that has been taken off the queue: `ok` fulfills it with
    /// `{ value, done }`, otherwise it is rejected with `value`.
    fn ag_complete(&mut self, req: AgReq, value: Value, done: bool, ok: bool) -> R<()> {
        let keep = self.temp_roots.len();
        self.temp_roots.push(Value::Object(req.promise));
        self.temp_roots.push(value);
        let r = if ok {
            self.iter_result(value, done)
                .and_then(|res| self.with_root(res, |vm| vm.resolve_promise(req.promise, res)))
        } else {
            self.settle(req.promise, 2, value)
        };
        let r = self.or_lose(Value::Object(req.promise), r);
        self.temp_roots.truncate(keep);
        r
    }

    /// Run the body for the request at the front of the queue until it yields, finishes, throws
    /// or awaits.
    fn ag_run(&mut self, g: Handle<Obj>, mut mode: u8, mut v: Value) -> R<()> {
        loop {
            self.heap.ag_mut(g).expect("an async generator").executing = true;
            self.ag_yield = false;
            let keep = self.temp_roots.len();
            self.temp_roots.push(v);
            let r = self.gen_run(g, mode, v);
            self.temp_roots.truncate(keep);
            let yielded = std::mem::take(&mut self.ag_yield);
            match r {
                Ok((val, Some(_))) if yielded => {
                    self.heap.ag_mut(g).expect("an async generator").executing = false;
                    let req = self.heap.ag_dequeue(g).expect("a request");
                    return self.ag_complete(req, val, false, true);
                }
                Ok((val, Some(_))) => {
                    // An `await`: wait for the value, then resume the body with the outcome.
                    let keep = self.temp_roots.len();
                    self.temp_roots.push(val);
                    let w = self.ag_await(g, val);
                    self.temp_roots.truncate(keep);
                    match w {
                        Ok(()) => return Ok(()),
                        // `PromiseResolve` threw: the `await` throws it into the body.
                        Err(Ex::Throw(e)) => {
                            mode = 1;
                            v = e;
                        }
                        Err(e) => return Err(e),
                    }
                }
                Ok((val, None)) => {
                    self.heap.ag_mut(g).expect("an async generator").executing = false;
                    let req = self.heap.ag_dequeue(g).expect("a request");
                    return self.ag_complete(req, val, true, true);
                }
                Err(Ex::Throw(e)) => {
                    self.heap.ag_mut(g).expect("an async generator").executing = false;
                    let req = self.heap.ag_dequeue(g).expect("a request");
                    return self.ag_complete(req, e, false, false);
                }
                Err(e) => {
                    self.heap.ag_mut(g).expect("an async generator").executing = false;
                    return Err(e);
                }
            }
        }
    }

    /// `Await(v)` in an async generator.
    fn ag_await(&mut self, g: Handle<Obj>, v: Value) -> R<()> {
        let c = self.realm.promise_ctor;
        let pr = self.promise_resolve_with(c, v)?;
        let Value::Object(ph) = pr else {
            return Err(self.type_error("await did not produce a promise"));
        };
        let keep = self.temp_roots.len();
        self.temp_roots.push(pr);
        let r = self.ag_then(ph, g, F_AG_OK, F_AG_ERR);
        self.temp_roots.truncate(keep);
        r
    }

    /// React to `ph` with the two natives `ok` and `err`, each bound to `g`.
    fn ag_then(&mut self, ph: Handle<Obj>, g: Handle<Obj>, ok: usize, err: usize) -> R<()> {
        let keep = self.temp_roots.len();
        let r = (|| {
            let bound = vec![Value::Object(g)];
            let okf = self.promise_fn(ok, Value::Undefined, bound.clone(), 1, false)?;
            self.temp_roots.push(okf);
            let errf = self.promise_fn(err, Value::Undefined, bound, 1, false)?;
            self.temp_roots.push(errf);
            self.perform_then(ph, okf, errf, None)
        })();
        self.temp_roots.truncate(keep);
        r
    }

    // ---- `for await` --------------------------------------------------------------

    /// `CreateAsyncFromSyncIterator`: the wrapper object over a sync iterator and its `next`, and
    /// the wrapper's own `next`.
    pub(super) fn create_async_from_sync(&mut self, it: Value, next: Value) -> R<(Value, Value)> {
        let keep = self.temp_roots.len();
        self.temp_roots.push(it);
        self.temp_roots.push(next);
        let r = (|| {
            let proto = self.realm.async_from_sync_proto;
            let o = self.heap.new_object_of(
                Some(proto),
                Class::Env {
                    parent: None,
                    vars: vec![it, next],
                },
            )?;
            let w = Value::Object(o);
            let wn = self.with_root(w, |vm| vm.get_value(w, Key::Atom(vm.atoms.next)))?;
            Ok((w, wn))
        })();
        self.temp_roots.truncate(keep);
        r
    }

    /// `GetIterator(v, async)`: the async iterator and its `next`; a sync iterable is wrapped.
    pub(super) fn get_async_iterator(&mut self, v: Value) -> R<(Value, Value)> {
        let method = match v {
            Value::Undefined | Value::Null => Value::Undefined,
            _ => self.get_value(v, Key::Atom(self.realm.sym.async_iterator))?,
        };
        if matches!(method, Value::Undefined | Value::Null) {
            let (it, next) = self.get_iterator(v)?;
            return self.create_async_from_sync(it, next);
        }
        if !self.is_callable(method) {
            let what = self.describe(method);
            return Err(self.type_error(&format!("{what} is not a function")));
        }
        let it = self.call_value(method, v, &[])?;
        if !matches!(it, Value::Object(_)) {
            return Err(self.type_error("result of the Symbol.asyncIterator method is not an object"));
        }
        let next = self.with_root(it, |vm| vm.get_value(it, Key::Atom(vm.atoms.next)))?;
        Ok((it, next))
    }

    /// The `AsyncIterStep` op: the awaited result is on top of the stack. Not an object is a
    /// TypeError. Done pops it and says to jump; otherwise it is replaced by its value.
    pub(super) fn async_iter_step(&mut self) -> R<bool> {
        let result = *self.stack.last().expect("a result");
        let Value::Object(ro) = result else {
            let what = self.describe(result);
            return Err(self.type_error(&format!("iterator result {what} is not an object")));
        };
        let done = self.get_obj(ro, Key::Atom(self.atoms.done), result)?;
        if self.to_boolean(done) {
            self.stack.pop();
            return Ok(true);
        }
        let value = self.get_obj(ro, Key::Atom(self.atoms.value), result)?;
        *self.stack.last_mut().expect("a result") = value;
        Ok(false)
    }

    /// The `AsyncIterReturn` and `AsyncIterReturnQuiet` ops: call `return` on the iterator and
    /// push what it gives; `None` when it has no `return`. With `quiet` every error is dropped
    /// (the loop is being left by a throw).
    pub(super) fn async_iter_return(&mut self, it: Value, quiet: bool) -> R<Option<Value>> {
        let ret = match self.with_root(it, |vm| vm.get_value(it, Key::Atom(vm.atoms.ret))) {
            Ok(m) => m,
            Err(Ex::Throw(_)) if quiet => return Ok(None),
            Err(e) => return Err(e),
        };
        if matches!(ret, Value::Undefined | Value::Null) {
            return Ok(None);
        }
        match self.with_root(it, |vm| vm.call_value(ret, it, &[])) {
            Ok(r) => Ok(Some(r)),
            Err(Ex::Throw(_)) if quiet => Ok(None),
            Err(e) => Err(e),
        }
    }

    // ---- AsyncFromSyncIterator ------------------------------------------------------

    /// The sync iterator and `next` an async-from-sync wrapper holds.
    fn afs_parts(&mut self, this: Value) -> R<(Value, Value)> {
        if let Value::Object(h) = this {
            if let Class::Env { vars, .. } = self.heap.class(h) {
                if vars.len() == 2 && self.heap.proto_of(h) == Some(self.realm.async_from_sync_proto) {
                    return Ok((vars[0], vars[1]));
                }
            }
        }
        Err(self.type_error("not an async-from-sync iterator"))
    }

    /// Run one of the three methods: errors become a rejection of the returned promise.
    fn afs_method(&mut self, this: Value, args: Argv, kind: u8) -> R<Value> {
        let p = self.new_promise()?;
        let keep = self.temp_roots.len();
        self.temp_roots.push(Value::Object(p));
        let r = match self.afs_body(this, args, kind, p) {
            Ok(()) => Ok(Value::Object(p)),
            Err(Ex::Throw(e)) => self.settle(p, 2, e).map(|_| Value::Object(p)),
            Err(e) => Err(e),
        };
        self.temp_roots.truncate(keep);
        r
    }

    fn afs_body(&mut self, this: Value, args: Argv, kind: u8, p: Handle<Obj>) -> R<()> {
        let (it, next) = self.afs_parts(this)?;
        let call_args: Vec<Value> = (0..args.len.min(1)).map(|i| self.arg(args, i)).collect();
        let arg0 = self.arg(args, 0);
        let result = match kind {
            0 => self.call_value(next, it, &call_args)?,
            1 => {
                let m = self.get_value(it, Key::Atom(self.atoms.ret))?;
                if matches!(m, Value::Undefined | Value::Null) {
                    let res = self.iter_result(arg0, true)?;
                    return self.with_root(res, |vm| vm.resolve_promise(p, res));
                }
                self.call_value(m, it, &call_args)?
            }
            _ => {
                let m = self.get_value(it, Key::Atom(self.atoms.throw))?;
                if matches!(m, Value::Undefined | Value::Null) {
                    // The wrapped iterator cannot take a throw: close it, then complain.
                    self.iterator_close(it)?;
                    return Err(self.type_error("the iterator does not have a throw method"));
                }
                self.call_value(m, it, &call_args)?
            }
        };
        let Value::Object(_) = result else {
            let what = self.describe(result);
            return Err(self.type_error(&format!("iterator result {what} is not an object")));
        };
        self.with_root(result, |vm| vm.afs_continue(result, p, it, kind != 1))
    }

    /// `AsyncFromSyncIteratorContinuation`.
    fn afs_continue(&mut self, result: Value, p: Handle<Obj>, it: Value, close: bool) -> R<()> {
        let Value::Object(ro) = result else {
            return Ok(());
        };
        let done_v = self.get_obj(ro, Key::Atom(self.atoms.done), result)?;
        let done = self.to_boolean(done_v);
        let value = self.get_obj(ro, Key::Atom(self.atoms.value), result)?;
        let keep = self.temp_roots.len();
        self.temp_roots.push(value);
        let r = (|| {
            let c = self.realm.promise_ctor;
            let wrapper = match self.promise_resolve_with(c, value) {
                Ok(w) => w,
                Err(Ex::Throw(e)) => {
                    if !done && close {
                        self.iterator_close_throw(it, e)?;
                    }
                    return Err(Ex::Throw(e));
                }
                Err(e) => return Err(e),
            };
            let Value::Object(wh) = wrapper else {
                return Err(self.type_error("a promise was expected"));
            };
            self.temp_roots.push(wrapper);
            let ok = self.promise_fn(F_AFS_OK, Value::Undefined, vec![Value::Bool(done)], 1, false)?;
            self.temp_roots.push(ok);
            let err = if done || !close {
                Value::Undefined
            } else {
                self.promise_fn(F_AFS_ERR, Value::Undefined, vec![it], 1, false)?
            };
            self.temp_roots.push(err);
            let cap = Cap {
                promise: Value::Object(p),
                resolve: Value::Undefined,
                reject: Value::Undefined,
            };
            self.perform_then(wh, ok, err, Some(cap))
        })();
        self.temp_roots.truncate(keep);
        r
    }
}

// ---- natives ---------------------------------------------------------------------

fn async_iterator_self(_: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(this)
}

fn ag_next(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    vm.ag_request(this, 0, v)
}

fn ag_return(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    vm.ag_request(this, 2, v)
}

fn ag_throw(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    vm.ag_request(this, 1, v)
}

/// The reaction that resumes a body waiting on an `await`: `(generator, settled value)`.
fn ag_resume(vm: &mut Vm, args: Argv, mode: u8) -> R<Value> {
    let Value::Object(g) = vm.arg(args, 0) else {
        return Ok(Value::Undefined);
    };
    if vm.heap.ag(g).is_none() {
        return Ok(Value::Undefined);
    }
    let v = vm.arg(args, 1);
    let r = vm.ag_run(g, mode, v);
    vm.or_close(g, r)?;
    vm.ag_drain(g)?;
    Ok(Value::Undefined)
}

fn ag_ok_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    ag_resume(vm, args, 0)
}

fn ag_err_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    ag_resume(vm, args, 1)
}

/// The reaction to the value a `return(v)` on a finished generator waits for.
fn ag_return_settled(vm: &mut Vm, args: Argv, ok: bool) -> R<Value> {
    let Value::Object(g) = vm.arg(args, 0) else {
        return Ok(Value::Undefined);
    };
    if vm.heap.ag(g).is_none() {
        return Ok(Value::Undefined);
    }
    let v = vm.arg(args, 1);
    vm.heap.ag_mut(g).expect("an async generator").awaiting_return = false;
    if let Some(req) = vm.heap.ag_dequeue(g) {
        let r = vm.ag_complete(req, v, true, ok);
        vm.or_close(g, r)?;
    }
    vm.ag_drain(g)?;
    Ok(Value::Undefined)
}

fn agret_ok_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    ag_return_settled(vm, args, true)
}

fn agret_err_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    ag_return_settled(vm, args, false)
}

fn afs_next(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    vm.afs_method(this, args, 0)
}

fn afs_return(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    vm.afs_method(this, args, 1)
}

fn afs_throw(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    vm.afs_method(this, args, 2)
}

/// `unwrap`: `(done, value)` becomes `{ value, done }`.
fn afs_ok_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let done = matches!(vm.arg(args, 0), Value::Bool(true));
    let v = vm.arg(args, 1);
    vm.iter_result(v, done)
}

/// `closeIterator`: `(sync iterator, error)` closes the iterator and throws the error again.
fn afs_err_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let it = vm.arg(args, 0);
    let e = vm.arg(args, 1);
    vm.iterator_close_throw(it, e)?;
    Err(Ex::Throw(e))
}

#[allow(dead_code)]
const _: PropFlags = GEN_CONFIG;
