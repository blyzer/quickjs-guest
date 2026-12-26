//! Async functions: `async function`, async arrows and methods, and `await`.
//!
//! A call to an async function makes a hidden generator object around the running frame (the
//! machinery of `generator.rs`), makes the promise the call returns, and runs the body to its
//! first `await`. `await e` is a `Yield`: the frame is saved the way a generator's is, `e` goes
//! through `PromiseResolve`, and two bound natives (`F_ASYNC_OK`, `F_ASYNC_ERR`, over the
//! generator and the result promise) resume the body from a job when it settles. The order of
//! effects is therefore the order of the job queue in `promise.rs`, by construction, and nothing
//! here is a Rust closure or a native stack: a suspended async function is plain heap data.

use super::{Argv, Ex, NativeFn, Vm, FK_ASYNC, R};
use crate::arena::Handle;
use crate::shape::PropFlags;
use crate::value::{Class, GenState, Obj, Value};

/// Indices into `Realm::promise_fns` after the ones `promise.rs` uses.
pub(super) const F_ASYNC_OK: usize = 11;
pub(super) const F_ASYNC_ERR: usize = 12;

impl Vm {
    pub(super) fn install_async(&mut self) -> R<()> {
        for (i, f) in [(F_ASYNC_OK, async_ok_fn as NativeFn), (F_ASYNC_ERR, async_err_fn)] {
            let n = self.native("", 1, f, false)?;
            self.realm.promise_fns[i] = Value::Object(n);
        }
        let ap = self.realm.async_function_proto;
        let tag = self.new_str("AsyncFunction")?;
        let to_string_tag = self.realm.sym.to_string_tag;
        self.heap
            .define(ap, to_string_tag, tag, PropFlags(PropFlags::CONFIGURABLE))?;
        Ok(())
    }

    /// Call an async function: make its state object around the running frame, run it to its
    /// first `await` (or to its end), and return the promise the call gives.
    #[inline(never)]
    pub(super) fn async_create(&mut self) -> R<(Value, usize)> {
        let (g, ret_sp) = self.gen_create()?;
        let Value::Object(gh) = g else {
            unreachable!("an object")
        };
        let keep = self.temp_roots.len();
        self.temp_roots.push(g);
        let r: R<Value> = (|| {
            let p = self.new_promise()?;
            self.temp_roots.push(Value::Object(p));
            self.async_step(gh, p, 0, Value::Undefined)?;
            Ok(Value::Object(p))
        })();
        self.temp_roots.truncate(keep);
        Ok((r?, ret_sp))
    }

    /// The call of an async function from a frame of the same interpreter loop: instead of
    /// copying the frame into a state object and running it again in a nested loop, the body
    /// keeps running where it is, marked `FK_ASYNC`. It gets its state object (empty for now) and
    /// its promise, both kept on the VM's stacks while it runs. The first `await` saves the frame
    /// into the state object (`async_inline_await`), a `return` resolves the promise
    /// (`async_inline_done`) and a throw rejects it (`async_inline_threw`); in each case the caller
    /// sees the promise as the call's value. Nothing here uses native stack, so a chain of async
    /// calls is as deep as the frame stack allows.
    #[inline(never)]
    pub(super) fn async_inline_begin(&mut self) -> R<()> {
        let proto = self.realm.generator_proto;
        let g = self
            .heap
            .new_object_of(Some(proto), Class::Generator(Box::new(GenState::running())))?;
        let keep = self.temp_roots.len();
        self.temp_roots.push(Value::Object(g));
        let p = self.new_promise();
        self.temp_roots.truncate(keep);
        let p = p?;
        // The promise goes under the state object: `gen_stack.last()` stays the state object, which
        // is what `gen_suspend` looks for, and both are roots.
        self.gen_stack.push(p);
        self.gen_stack.push(g);
        self.frames.last_mut().expect("a frame").kind |= FK_ASYNC;
        Ok(())
    }

    /// `await v` in an inline async frame (its `pc` is saved and `v` popped): save the body into
    /// its state object, make `v` a promise whose settling resumes it from the job queue, and
    /// hand the function's promise to the caller.
    #[inline(never)]
    pub(super) fn async_inline_await(&mut self, v: Value) -> R<()> {
        let n = self.gen_stack.len();
        let (g, p) = (self.gen_stack[n - 1], self.gen_stack[n - 2]);
        let ret_sp = self.frames.last().expect("a frame").ret_sp;
        let keep = self.temp_roots.len();
        self.temp_roots.push(v);
        let r = self.async_inline_await_in(g, p, v, ret_sp);
        self.temp_roots.truncate(keep);
        r
    }

    fn async_inline_await_in(&mut self, g: Handle<Obj>, p: Handle<Obj>, v: Value, ret_sp: usize) -> R<()> {
        self.gen_suspend(v, false)?;
        // The frame is saved and gone; this suspension is not a `yield` for anyone to collect.
        self.gen_yielded = None;
        // Both stay reachable through the roots below while the reaction is made.
        self.temp_roots.push(Value::Object(g));
        self.temp_roots.push(Value::Object(p));
        self.gen_stack.pop();
        self.gen_stack.pop();
        match self.async_await(g, p, v) {
            Ok(()) => {}
            // `PromiseResolve` threw: the `await` throws it into the body, which runs on from there.
            Err(Ex::Throw(e)) => {
                self.temp_roots.push(e);
                self.async_step(g, p, 1, e)?;
            }
            Err(e) => return Err(e),
        }
        self.deliver(ret_sp, Value::Object(p));
        Ok(())
    }

    /// An inline async frame returned `v` (the frame is popped): resolve its promise with it. The
    /// value the caller gets is the promise.
    #[inline(never)]
    pub(super) fn async_inline_done(&mut self, v: Value) -> R<Value> {
        let n = self.gen_stack.len();
        let (g, p) = (self.gen_stack[n - 1], self.gen_stack[n - 2]);
        let keep = self.temp_roots.len();
        self.temp_roots.push(v);
        self.gen_finish(g);
        let r = self.resolve_promise(p, v);
        self.temp_roots.truncate(keep);
        self.gen_stack.pop();
        self.gen_stack.pop();
        r?;
        Ok(Value::Object(p))
    }

    /// An inline async frame threw `e` and nothing in it caught it (the frame is popped and the
    /// stack is back at `ret_sp`): reject its promise and hand it to the caller as the call's value.
    #[inline(never)]
    pub(super) fn async_inline_threw(&mut self, ret_sp: usize, e: Value) -> R<()> {
        let n = self.gen_stack.len();
        let (g, p) = (self.gen_stack[n - 1], self.gen_stack[n - 2]);
        let keep = self.temp_roots.len();
        self.temp_roots.push(e);
        self.gen_finish(g);
        let r = self.settle(p, 2, e);
        self.temp_roots.truncate(keep);
        self.gen_stack.pop();
        self.gen_stack.pop();
        r?;
        self.deliver(ret_sp, Value::Object(p));
        Ok(())
    }

    /// Run an async function's body from where it stopped (`mode` 0 hands it `v`, 1 throws it)
    /// until it awaits again or ends, and settle its promise when it ends.
    pub(super) fn async_step(&mut self, g: Handle<Obj>, promise: Handle<Obj>, mut mode: u8, mut v: Value) -> R<()> {
        loop {
            let keep = self.temp_roots.len();
            self.temp_roots.push(Value::Object(g));
            self.temp_roots.push(Value::Object(promise));
            self.temp_roots.push(v);
            let r = self.gen_run(g, mode, v);
            self.temp_roots.truncate(keep);
            match r {
                Ok((val, Some(_))) => {
                    self.temp_roots.push(val);
                    let w = self.async_await(g, promise, val);
                    self.temp_roots.pop();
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
                    let k = self.temp_roots.len();
                    self.temp_roots.push(val);
                    let r = self.resolve_promise(promise, val);
                    self.temp_roots.truncate(k);
                    return r;
                }
                Err(Ex::Throw(e)) => {
                    let k = self.temp_roots.len();
                    self.temp_roots.push(e);
                    let r = self.settle(promise, 2, e);
                    self.temp_roots.truncate(k);
                    return r;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// `Await(v)`: turn `v` into a promise and resume the function when it settles.
    fn async_await(&mut self, g: Handle<Obj>, promise: Handle<Obj>, v: Value) -> R<()> {
        let c = self.realm.promise_ctor;
        let pr = self.promise_resolve_with(c, v)?;
        let Value::Object(ph) = pr else {
            return Err(self.type_error("await did not produce a promise"));
        };
        let keep = self.temp_roots.len();
        self.temp_roots.push(pr);
        let r = (|| {
            let bound = vec![Value::Object(g), Value::Object(promise)];
            let ok = self.promise_fn(F_ASYNC_OK, Value::Undefined, bound.clone(), 1, false)?;
            self.temp_roots.push(ok);
            let err = self.promise_fn(F_ASYNC_ERR, Value::Undefined, bound, 1, false)?;
            self.temp_roots.push(err);
            self.perform_then(ph, ok, err, None)
        })();
        self.temp_roots.truncate(keep);
        r
    }
}

/// The reaction that resumes a suspended async function: `(generator, promise, settled value)`.
fn async_resume(vm: &mut Vm, args: Argv, mode: u8) -> R<Value> {
    let (Value::Object(g), Value::Object(p)) = (vm.arg(args, 0), vm.arg(args, 1)) else {
        return Ok(Value::Undefined);
    };
    if !matches!(vm.heap.class(g), Class::Generator(_)) {
        return Ok(Value::Undefined);
    }
    let v = vm.arg(args, 2);
    vm.async_step(g, p, mode, v)?;
    Ok(Value::Undefined)
}

fn async_ok_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    async_resume(vm, args, 0)
}

fn async_err_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    async_resume(vm, args, 1)
}
