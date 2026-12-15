//! Promises, the job queue, and `AggregateError`.
//!
//! A promise is a heap object holding its state, its result and the reactions that `then`
//! registered while it was pending. Settling a promise does not run anything: it moves each
//! reaction to the job queue, a plain FIFO the embedder drains with [`Vm::run_jobs`] (the
//! machine does so after a script). Nothing here depends on time or on addresses, so the order
//! of jobs, the fuel they use and the memory they hold are the same on every platform.
//!
//! The functions the specification hands out (the resolving functions, the executor of a
//! capability, the `finally` thunks, the element functions of `Promise.all`) are *bound
//! functions* of a few shared natives: the captured values are the bound arguments, so there is
//! one native per kind however many closures exist.

use super::realm::HIDDEN;
use super::{Argv, Ex, Key, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Reaction, Value, PROMISE_FULFILLED, PROMISE_PENDING, PROMISE_REJECTED};

const CONFIG: PropFlags = PropFlags(PropFlags::CONFIGURABLE);

/// Bytes a queued job costs in the model.
pub(super) const JOB_BYTES: u64 = 64;

// The shared natives (indices into `Realm::promise_fns`).
const F_RESOLVE: usize = 0;
const F_REJECT: usize = 1;
const F_EXECUTOR: usize = 2;
const F_THEN_FINALLY: usize = 3;
const F_CATCH_FINALLY: usize = 4;
const F_VALUE_THUNK: usize = 5;
const F_THROWER: usize = 6;
const F_ALL_ELEM: usize = 7;
const F_SETTLED_FUL: usize = 8;
const F_SETTLED_REJ: usize = 9;
const F_ANY_REJ: usize = 10;

/// What a job does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum JobKind {
    /// Run a reaction of a settled promise.
    Reaction,
    /// Call `then` of a thenable a promise was resolved with.
    Thenable,
    /// Resume an async function that was waiting on a promise.
    Await,
}

/// A queued job. For a reaction: `handler` is the callback (or `undefined`), `arg` the settled
/// value, `promise`/`resolve`/`reject` the capability to settle and `ful` which side it is. For a
/// thenable job: `handler` is its `then`, `arg` the thenable, `promise` the promise to resolve.
pub(crate) struct Job {
    pub kind: JobKind,
    pub handler: Value,
    pub arg: Value,
    pub promise: Value,
    pub resolve: Value,
    pub reject: Value,
    pub ful: bool,
}

impl Job {
    pub fn values(&self) -> [Value; 5] {
        [self.handler, self.arg, self.promise, self.resolve, self.reject]
    }
}

/// A promise capability: a promise and the functions that settle it. For an ordinary promise of
/// this realm that the machine settles itself, `resolve` and `reject` are `undefined`.
#[derive(Clone, Copy)]
struct Cap {
    promise: Value,
    resolve: Value,
    reject: Value,
}

impl Cap {
    fn values(&self) -> [Value; 3] {
        [self.promise, self.resolve, self.reject]
    }
}

impl Vm {
    pub(super) fn install_promise(&mut self) -> R<()> {
        let w = self.realm.sym;
        let pp = self.realm.promise_proto;
        let promise = self.constructor("Promise", 1, promise_ctor, pp)?;
        self.realm.promise_ctor = Value::Object(promise);
        let species = Key::Atom(w.species);
        self.getter(promise, species, "[Symbol.species]", species_getter)?;
        for (name, len, f) in [
            ("resolve", 1, promise_resolve_static as NativeFn),
            ("reject", 1, promise_reject_static),
            ("all", 1, promise_all),
            ("allSettled", 1, promise_all_settled),
            ("any", 1, promise_any),
            ("race", 1, promise_race),
            ("withResolvers", 0, promise_with_resolvers),
            ("try", 1, promise_try),
        ] {
            self.method(promise, name, len, f)?;
        }
        for (name, len, f) in [
            ("then", 2, promise_then as NativeFn),
            ("catch", 1, promise_catch),
            ("finally", 1, promise_finally),
        ] {
            self.method(pp, name, len, f)?;
        }
        let t = self.new_str("Promise")?;
        self.heap.define(pp, w.to_string_tag, t, CONFIG)?;
        // The natives the closures are made from, in the order of the `F_*` indices.
        let mut fns = Vec::new();
        for (len, f) in [
            (1, resolve_fn as NativeFn),
            (1, reject_fn),
            (2, executor_fn),
            (1, then_finally_fn),
            (1, catch_finally_fn),
            (0, value_thunk_fn),
            (0, thrower_fn),
            (1, all_elem_fn),
            (1, settled_ful_fn),
            (1, settled_rej_fn),
            (1, any_rej_fn),
        ] {
            let n = self.native("", len, f, false)?;
            fns.push(Value::Object(n));
        }
        self.realm.promise_fns = fns;

        let afp = self.realm.async_function_proto;
        let t = self.new_str("AsyncFunction")?;
        self.heap.define(afp, w.to_string_tag, t, CONFIG)?;

        // AggregateError
        let ap = self.realm.aggregate_error_proto;
        let error_name = self.heap.intern_permanent("Error")?;
        let error = self.get_value(Value::Object(self.global), Key::Atom(error_name))?;
        let agg = self.constructor("AggregateError", 2, aggregate_error_ctor, ap)?;
        if let Value::Object(e) = error {
            self.heap.set_proto(agg, Some(e));
        }
        let n = self.heap.new_str_from("AggregateError")?;
        self.heap.define(ap, self.atoms.name, Value::String(n), HIDDEN)?;
        let empty = self.heap.new_str_from("")?;
        self.heap.define(ap, self.atoms.message, Value::String(empty), HIDDEN)?;
        Ok(())
    }

    /// A promise object with prototype `proto`.
    fn new_promise(&mut self, proto: Handle<Obj>) -> R<Handle<Obj>> {
        Ok(self.heap.new_object_of(Some(proto), Class::Promise(Box::default()))?)
    }

    pub(super) fn as_promise(&self, v: Value) -> Option<Handle<Obj>> {
        match v {
            Value::Object(h) if matches!(self.heap.class(h), Class::Promise(_)) => Some(h),
            _ => None,
        }
    }

    /// A closure over `args`: the shared native `f`, bound with the values it captures.
    fn promise_closure(&mut self, f: usize, args: &[Value], len: f64) -> R<Value> {
        let Value::Object(target) = self.realm.promise_fns[f] else {
            unreachable!("a native")
        };
        let fp = self.realm.function_proto;
        let o = self.heap.new_object_of(
            Some(fp),
            Class::Bound {
                target,
                this: Value::Undefined,
                args: args.to_vec(),
            },
        )?;
        self.heap.define(o, self.atoms.length, Value::Number(len), CONFIG)?;
        let n = self.heap.new_str_from("")?;
        self.heap.define(o, self.atoms.name, Value::String(n), CONFIG)?;
        Ok(Value::Object(o))
    }

    /// A one-slot or two-slot scope object used as a shared mutable cell.
    fn cell(&mut self, vars: Vec<Value>) -> R<Value> {
        Ok(Value::Object(
            self.heap.new_object_of(None, Class::Env { parent: None, vars })?,
        ))
    }

    fn cell_get(&self, c: Value, i: usize) -> Value {
        match c {
            Value::Object(h) => match self.heap.class(h) {
                Class::Env { vars, .. } => vars[i],
                _ => Value::Undefined,
            },
            _ => Value::Undefined,
        }
    }

    fn cell_set(&mut self, c: Value, i: usize, v: Value) {
        if let Value::Object(h) = c {
            if let Class::Env { vars, .. } = self.heap.class_mut(h) {
                vars[i] = v;
            }
        }
    }

    /// The two resolving functions of `p` (`CreateResolvingFunctions`).
    fn resolving_functions(&mut self, p: Handle<Obj>) -> R<(Value, Value)> {
        let keep = self.temp_roots.len();
        let r = (|| {
            let flag = self.cell(vec![Value::Bool(false)])?;
            self.temp_roots.push(flag);
            let args = [Value::Object(p), flag];
            let res = self.promise_closure(F_RESOLVE, &args, 1.0)?;
            self.temp_roots.push(res);
            let rej = self.promise_closure(F_REJECT, &args, 1.0)?;
            Ok((res, rej))
        })();
        self.temp_roots.truncate(keep);
        r
    }

    // ---- settling ------------------------------------------------------------

    fn enqueue(&mut self, job: Job) -> R<()> {
        self.heap.alloc_charge(JOB_BYTES)?;
        self.jobs.push_back(job);
        Ok(())
    }

    fn settle(&mut self, p: Handle<Obj>, state: u8, result: Value) -> R<()> {
        let Some((PROMISE_PENDING, _, _)) = self.heap.promise_info(p) else {
            return Ok(());
        };
        let reactions = self.heap.promise_settle(p, state, result);
        let ful = state == PROMISE_FULFILLED;
        for r in reactions {
            self.enqueue(Job {
                kind: if r.is_await { JobKind::Await } else { JobKind::Reaction },
                handler: if ful { r.on_fulfilled } else { r.on_rejected },
                arg: result,
                promise: r.promise,
                resolve: r.resolve,
                reject: r.reject,
                ful,
            })?;
        }
        Ok(())
    }

    fn fulfill_promise(&mut self, p: Handle<Obj>, v: Value) -> R<()> {
        self.settle(p, PROMISE_FULFILLED, v)
    }

    fn reject_promise(&mut self, p: Handle<Obj>, v: Value) -> R<()> {
        self.settle(p, PROMISE_REJECTED, v)
    }

    /// The body of a promise resolve function: resolve `p` with `resolution`, following a
    /// thenable.
    fn resolve_promise(&mut self, p: Handle<Obj>, resolution: Value) -> R<()> {
        let Value::Object(r) = resolution else {
            return self.fulfill_promise(p, resolution);
        };
        if r == p {
            let e = self.type_error("Chaining cycle detected for promise");
            return match e {
                Ex::Throw(v) => self.reject_promise(p, v),
                other => Err(other),
            };
        }
        let keep = self.temp_roots.len();
        self.temp_roots.push(Value::Object(p));
        self.temp_roots.push(resolution);
        let then = self.get_obj(r, Key::Atom(self.atoms.then), resolution);
        self.temp_roots.truncate(keep);
        let then = match then {
            Ok(t) => t,
            Err(Ex::Throw(e)) => return self.reject_promise(p, e),
            Err(e) => return Err(e),
        };
        if !self.is_callable(then) {
            return self.fulfill_promise(p, resolution);
        }
        self.enqueue(Job {
            kind: JobKind::Thenable,
            handler: then,
            arg: resolution,
            promise: Value::Object(p),
            resolve: Value::Undefined,
            reject: Value::Undefined,
            ful: true,
        })
    }

    fn cap_resolve(&mut self, cap: Cap, v: Value) -> R<()> {
        match (cap.resolve, cap.promise) {
            (Value::Undefined, Value::Object(p)) => self.resolve_promise(p, v),
            (f, _) => self.call_value(f, Value::Undefined, &[v]).map(|_| ()),
        }
    }

    fn cap_reject(&mut self, cap: Cap, v: Value) -> R<()> {
        match (cap.reject, cap.promise) {
            (Value::Undefined, Value::Object(p)) => self.reject_promise(p, v),
            (f, _) => self.call_value(f, Value::Undefined, &[v]).map(|_| ()),
        }
    }

    /// `NewPromiseCapability(c)`. With `real` false and `c` the intrinsic `Promise`, the machine
    /// settles the new promise itself and no functions are made.
    fn new_capability(&mut self, c: Value, real: bool) -> R<Cap> {
        let Value::Object(ch) = c else {
            let what = self.describe(c);
            return Err(self.type_error(&format!("{what} is not a constructor")));
        };
        if matches!((c, self.realm.promise_ctor), (Value::Object(a), Value::Object(b)) if a == b) {
            let pp = self.realm.promise_proto;
            let p = self.new_promise(pp)?;
            if !real {
                return Ok(Cap {
                    promise: Value::Object(p),
                    resolve: Value::Undefined,
                    reject: Value::Undefined,
                });
            }
            let (resolve, reject) = self.with_root(Value::Object(p), |vm| vm.resolving_functions(p))?;
            return Ok(Cap {
                promise: Value::Object(p),
                resolve,
                reject,
            });
        }
        if !self.is_constructor(ch) {
            return Err(self.type_error("not a constructor"));
        }
        let keep = self.temp_roots.len();
        let r = (|| {
            let cell = self.cell(vec![Value::Undefined, Value::Undefined])?;
            self.temp_roots.push(cell);
            let executor = self.promise_closure(F_EXECUTOR, &[cell], 2.0)?;
            self.temp_roots.push(executor);
            let promise = self.construct_value(c, &[executor])?;
            self.temp_roots.push(promise);
            let (resolve, reject) = (self.cell_get(cell, 0), self.cell_get(cell, 1));
            if !self.is_callable(resolve) || !self.is_callable(reject) {
                return Err(self.type_error("Promise resolve or reject function is not callable"));
            }
            Ok(Cap {
                promise,
                resolve,
                reject,
            })
        })();
        self.temp_roots.truncate(keep);
        r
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
            let pp = self.realm.promise_proto;
            let p = self.new_promise(pp)?;
            self.temp_roots.push(Value::Object(p));
            self.async_step(gh, p, 0, Value::Undefined)?;
            Ok(Value::Object(p))
        })();
        self.temp_roots.truncate(keep);
        Ok((r?, ret_sp))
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
                    let r = self.reject_promise(promise, e);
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
        let pr = self.promise_resolve(c, v)?;
        let Some(ph) = self.as_promise(pr) else {
            return Err(self.type_error("await did not produce a promise"));
        };
        let (state, result, _) = self.heap.promise_info(ph).expect("a promise");
        let (gv, pv) = (Value::Object(g), Value::Object(promise));
        if state == PROMISE_PENDING {
            self.heap.promise_add_reaction(
                ph,
                Reaction {
                    on_fulfilled: gv,
                    on_rejected: gv,
                    promise: pv,
                    resolve: Value::Undefined,
                    reject: Value::Undefined,
                    is_await: true,
                },
            )?;
        } else {
            self.enqueue(Job {
                kind: JobKind::Await,
                handler: gv,
                arg: result,
                promise: pv,
                resolve: Value::Undefined,
                reject: Value::Undefined,
                ful: state == PROMISE_FULFILLED,
            })?;
        }
        self.heap.promise_mark_handled(ph);
        Ok(())
    }

    /// `PerformPromiseThen`.
    fn perform_then(&mut self, p: Handle<Obj>, on_f: Value, on_r: Value, cap: Cap) -> R<()> {
        let on_f = if self.is_callable(on_f) { on_f } else { Value::Undefined };
        let on_r = if self.is_callable(on_r) { on_r } else { Value::Undefined };
        let (state, result, _) = self.heap.promise_info(p).expect("a promise");
        match state {
            PROMISE_PENDING => self.heap.promise_add_reaction(
                p,
                Reaction {
                    on_fulfilled: on_f,
                    on_rejected: on_r,
                    promise: cap.promise,
                    resolve: cap.resolve,
                    reject: cap.reject,
                    is_await: false,
                },
            )?,
            _ => {
                let ful = state == PROMISE_FULFILLED;
                self.enqueue(Job {
                    kind: JobKind::Reaction,
                    handler: if ful { on_f } else { on_r },
                    arg: result,
                    promise: cap.promise,
                    resolve: cap.resolve,
                    reject: cap.reject,
                    ful,
                })?;
            }
        }
        self.heap.promise_mark_handled(p);
        Ok(())
    }

    /// `SpeciesConstructor(o, default)`.
    fn species_constructor(&mut self, o: Handle<Obj>, default: Value) -> R<Value> {
        let ov = Value::Object(o);
        let c = self.get_obj(o, Key::Atom(self.atoms.constructor), ov)?;
        if c.is_undefined() {
            return Ok(default);
        }
        let Value::Object(ch) = c else {
            return Err(self.type_error("object.constructor is not an object"));
        };
        let s = self.with_root(c, |vm| vm.get_obj(ch, Key::Atom(vm.realm.sym.species), c))?;
        if matches!(s, Value::Undefined | Value::Null) {
            return Ok(default);
        }
        if let Value::Object(sh) = s {
            if self.is_constructor(sh) {
                return Ok(s);
            }
        }
        Err(self.type_error("object.constructor[Symbol.species] is not a constructor"))
    }

    /// `PromiseResolve(c, x)`.
    fn promise_resolve(&mut self, c: Value, x: Value) -> R<Value> {
        if let Some(xp) = self.as_promise(x) {
            let xc = self.get_obj(xp, Key::Atom(self.atoms.constructor), x)?;
            if self.same_value(xc, c)? {
                return Ok(x);
            }
        }
        let keep = self.temp_roots.len();
        self.temp_roots.push(c);
        self.temp_roots.push(x);
        let r = (|| {
            let cap = self.new_capability(c, false)?;
            self.temp_roots.extend(cap.values());
            self.cap_resolve(cap, x)?;
            Ok(cap.promise)
        })();
        self.temp_roots.truncate(keep);
        r
    }

    /// `Invoke(v, name, args)`.
    fn invoke(&mut self, v: Value, key: Key, args: &[Value]) -> R<Value> {
        let keep = self.temp_roots.len();
        self.temp_roots.push(v);
        self.temp_roots.extend_from_slice(args);
        let r = (|| {
            let f = self.get_value(v, key)?;
            if !self.is_callable(f) {
                let what = self.describe(f);
                return Err(self.type_error(&format!("{what} is not a function")));
            }
            self.call_value(f, v, args)
        })();
        self.temp_roots.truncate(keep);
        r
    }

    // ---- the job queue -------------------------------------------------------

    /// Run queued jobs, oldest first, until none are left. A job that throws is dropped (the
    /// reaction jobs catch their handler's errors themselves); only a trap or an unsupported
    /// operation stops the run.
    pub fn run_jobs(&mut self) -> R<()> {
        while let Some(job) = self.jobs.pop_front() {
            self.heap.budget.release(JOB_BYTES);
            self.heap.budget.charge(4)?;
            let keep = self.temp_roots.len();
            self.temp_roots.extend(job.values());
            let r = self.run_job(&job);
            self.temp_roots.truncate(keep);
            match r {
                Err(Ex::Throw(_)) | Ok(()) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn run_job(&mut self, j: &Job) -> R<()> {
        match j.kind {
            JobKind::Reaction => {
                let outcome = if j.handler.is_undefined() {
                    if j.ful {
                        Ok(j.arg)
                    } else {
                        Err(j.arg)
                    }
                } else {
                    match self.call_value(j.handler, Value::Undefined, &[j.arg]) {
                        Ok(v) => Ok(v),
                        Err(Ex::Throw(e)) => Err(e),
                        Err(e) => return Err(e),
                    }
                };
                if j.promise.is_undefined() {
                    return Ok(());
                }
                let cap = Cap {
                    promise: j.promise,
                    resolve: j.resolve,
                    reject: j.reject,
                };
                match outcome {
                    Ok(v) => {
                        let k = self.temp_roots.len();
                        self.temp_roots.push(v);
                        let r = self.cap_resolve(cap, v);
                        self.temp_roots.truncate(k);
                        r
                    }
                    Err(e) => {
                        let k = self.temp_roots.len();
                        self.temp_roots.push(e);
                        let r = self.cap_reject(cap, e);
                        self.temp_roots.truncate(k);
                        r
                    }
                }
            }
            JobKind::Await => {
                let (Value::Object(g), Value::Object(p)) = (j.handler, j.promise) else {
                    return Ok(());
                };
                self.async_step(g, p, if j.ful { 0 } else { 1 }, j.arg)
            }
            JobKind::Thenable => {
                let Value::Object(p) = j.promise else {
                    return Ok(());
                };
                let (res, rej) = self.resolving_functions(p)?;
                let k = self.temp_roots.len();
                self.temp_roots.push(res);
                self.temp_roots.push(rej);
                let r = match self.call_value(j.handler, j.arg, &[res, rej]) {
                    Err(Ex::Throw(e)) => {
                        self.temp_roots.push(e);
                        self.call_value(rej, Value::Undefined, &[e]).map(|_| ())
                    }
                    Ok(_) => Ok(()),
                    Err(e) => Err(e),
                };
                self.temp_roots.truncate(k);
                r
            }
        }
    }
}

fn species_getter(_: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(this)
}

fn promise_arg(vm: &mut Vm, v: Value, what: &str) -> R<Handle<Obj>> {
    match vm.as_promise(v) {
        Some(h) => Ok(h),
        None => Err(vm.type_error(what)),
    }
}

// ---- the constructor and the prototype ---------------------------------------

fn promise_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    let (true, Value::Object(o)) = (construct, this) else {
        return Err(vm.type_error("Promise constructor cannot be invoked without 'new'"));
    };
    let executor = vm.arg(args, 0);
    if !vm.is_callable(executor) {
        let what = vm.describe(executor);
        return Err(vm.type_error(&format!("Promise resolver {what} is not a function")));
    }
    vm.heap.set_class(o, Class::Promise(Box::default()));
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(this);
    vm.temp_roots.push(executor);
    let r = (|| {
        let (res, rej) = vm.resolving_functions(o)?;
        vm.temp_roots.push(res);
        vm.temp_roots.push(rej);
        match vm.call_value(executor, Value::Undefined, &[res, rej]) {
            Err(Ex::Throw(e)) => {
                vm.temp_roots.push(e);
                vm.call_value(rej, Value::Undefined, &[e])?;
                Ok(())
            }
            Ok(_) => Ok(()),
            Err(e) => Err(e),
        }
    })();
    vm.temp_roots.truncate(keep);
    r?;
    Ok(this)
}

fn promise_then(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let p = promise_arg(vm, this, "Promise.prototype.then called on incompatible receiver")?;
    let (on_f, on_r) = (vm.arg(args, 0), vm.arg(args, 1));
    let keep = vm.temp_roots.len();
    let r = (|| {
        let default = vm.realm.promise_ctor;
        let c = vm.species_constructor(p, default)?;
        vm.temp_roots.push(c);
        let cap = vm.new_capability(c, false)?;
        vm.temp_roots.extend(cap.values());
        vm.perform_then(p, on_f, on_r, cap)?;
        Ok(cap.promise)
    })();
    vm.temp_roots.truncate(keep);
    r
}

fn promise_catch(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let on_r = vm.arg(args, 0);
    let then = Key::Atom(vm.atoms.then);
    vm.invoke(this, then, &[Value::Undefined, on_r])
}

fn promise_finally(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let Value::Object(o) = this else {
        return Err(vm.type_error("Promise.prototype.finally called on a non-object"));
    };
    let on_finally = vm.arg(args, 0);
    let then = Key::Atom(vm.atoms.then);
    let default = vm.realm.promise_ctor;
    let c = vm.species_constructor(o, default)?;
    if !vm.is_callable(on_finally) {
        return vm.invoke(this, then, &[on_finally, on_finally]);
    }
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(c);
    vm.temp_roots.push(on_finally);
    let r = (|| {
        let tf = vm.promise_closure(F_THEN_FINALLY, &[on_finally, c], 1.0)?;
        vm.temp_roots.push(tf);
        let cf = vm.promise_closure(F_CATCH_FINALLY, &[on_finally, c], 1.0)?;
        vm.temp_roots.push(cf);
        vm.invoke(this, then, &[tf, cf])
    })();
    vm.temp_roots.truncate(keep);
    r
}

// ---- the statics -------------------------------------------------------------

fn promise_resolve_static(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    if !matches!(this, Value::Object(_)) {
        return Err(vm.type_error("Promise.resolve called on a non-object"));
    }
    let x = vm.arg(args, 0);
    vm.promise_resolve(this, x)
}

fn promise_reject_static(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    if !matches!(this, Value::Object(_)) {
        return Err(vm.type_error("Promise.reject called on a non-object"));
    }
    let r = vm.arg(args, 0);
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(this);
    vm.temp_roots.push(r);
    let out = (|| {
        let cap = vm.new_capability(this, false)?;
        vm.temp_roots.extend(cap.values());
        vm.cap_reject(cap, r)?;
        Ok(cap.promise)
    })();
    vm.temp_roots.truncate(keep);
    out
}

/// `Promise.try(callback, ...args)`: call `callback` now. What it returns becomes the promise
/// (`PromiseResolve`, so a promise of this constructor comes back as it is), and what it throws
/// rejects a new one.
fn promise_try(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    if !matches!(this, Value::Object(_)) {
        return Err(vm.type_error("Promise.try called on a non-object"));
    }
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(this);
    let r = (|| {
        let callback = vm.arg(args, 0);
        let rest: Vec<Value> = (1..args.len).map(|i| vm.arg(args, i)).collect();
        match vm.call_value(callback, Value::Undefined, &rest) {
            Ok(v) => {
                vm.temp_roots.push(v);
                vm.promise_resolve(this, v)
            }
            Err(Ex::Throw(e)) => {
                vm.temp_roots.push(e);
                let cap = vm.new_capability(this, false)?;
                vm.temp_roots.extend(cap.values());
                vm.cap_reject(cap, e)?;
                Ok(cap.promise)
            }
            Err(other) => Err(other),
        }
    })();
    vm.temp_roots.truncate(keep);
    r
}

fn promise_with_resolvers(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    if !matches!(this, Value::Object(_)) {
        return Err(vm.type_error("Promise.withResolvers called on a non-object"));
    }
    let keep = vm.temp_roots.len();
    let r = (|| {
        let cap = vm.new_capability(this, true)?;
        vm.temp_roots.extend(cap.values());
        let op = vm.realm.object_proto;
        let o = vm.heap.new_object(Some(op))?;
        vm.temp_roots.push(Value::Object(o));
        for (name, v) in [
            ("promise", cap.promise),
            ("resolve", cap.resolve),
            ("reject", cap.reject),
        ] {
            let a = vm.heap.intern_permanent(name)?;
            vm.heap.define(o, a, v, PropFlags::DEFAULT)?;
        }
        Ok(Value::Object(o))
    })();
    vm.temp_roots.truncate(keep);
    r
}

const ALL: u8 = 0;
const SETTLED: u8 = 1;
const ANY: u8 = 2;
const RACE: u8 = 3;

fn promise_all(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    combinator(vm, this, args, ALL)
}
fn promise_all_settled(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    combinator(vm, this, args, SETTLED)
}
fn promise_any(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    combinator(vm, this, args, ANY)
}
fn promise_race(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    combinator(vm, this, args, RACE)
}

/// `Promise.all`, `allSettled`, `any` and `race`: an abrupt completion before or during the
/// iteration rejects the promise they return.
fn combinator(vm: &mut Vm, this: Value, args: Argv, kind: u8) -> R<Value> {
    if !matches!(this, Value::Object(_)) {
        return Err(vm.type_error("Promise combinator called on a non-object"));
    }
    let iterable = vm.arg(args, 0);
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(this);
    vm.temp_roots.push(iterable);
    let r = (|| {
        let cap = vm.new_capability(this, true)?;
        vm.temp_roots.extend(cap.values());
        match combinator_body(vm, this, iterable, cap, kind) {
            Err(Ex::Throw(e)) => {
                vm.temp_roots.push(e);
                vm.call_value(cap.reject, Value::Undefined, &[e])?;
                Ok(cap.promise)
            }
            other => other,
        }
    })();
    vm.temp_roots.truncate(keep);
    r
}

fn combinator_body(vm: &mut Vm, c: Value, iterable: Value, cap: Cap, kind: u8) -> R<Value> {
    let resolve_fn = vm.get_value(c, Key::Atom(vm.atoms.resolve))?;
    if !vm.is_callable(resolve_fn) {
        return Err(vm.type_error("Promise resolve or reject function is not callable"));
    }
    vm.temp_roots.push(resolve_fn);
    let (it, next) = vm.get_iterator(iterable)?;
    // `all`, `allSettled` and `any` collect into an array and count the elements still to come
    // (starting at one, for the iteration itself).
    let values = vm.new_array(Vec::new())?;
    vm.temp_roots.push(Value::Object(values));
    let remaining = vm.cell(vec![Value::Number(1.0)])?;
    vm.temp_roots.push(remaining);
    let mut index = 0usize;
    vm.iterate_from(it, next, |vm, item| {
        let k = vm.temp_roots.len();
        let r = (|| {
            if kind != RACE {
                vm.heap.array_set(values, index, Value::Undefined)?;
            }
            let next_promise = vm.call_value(resolve_fn, c, &[item])?;
            vm.temp_roots.push(next_promise);
            let (on_f, on_r) = if kind == RACE {
                (cap.resolve, cap.reject)
            } else {
                let called = vm.cell(vec![Value::Bool(false)])?;
                vm.temp_roots.push(called);
                let shared = [Value::Number(index as f64), Value::Object(values), remaining];
                let args_for = |settle: Value| {
                    let mut v = shared.to_vec();
                    v.push(settle);
                    v.push(called);
                    v
                };
                let (a, b) = match kind {
                    ALL => {
                        let f = vm.promise_closure(F_ALL_ELEM, &args_for(cap.resolve), 1.0)?;
                        (f, cap.reject)
                    }
                    SETTLED => {
                        let f = vm.promise_closure(F_SETTLED_FUL, &args_for(cap.resolve), 1.0)?;
                        vm.temp_roots.push(f);
                        let g = vm.promise_closure(F_SETTLED_REJ, &args_for(cap.resolve), 1.0)?;
                        (f, g)
                    }
                    _ => {
                        let g = vm.promise_closure(F_ANY_REJ, &args_for(cap.reject), 1.0)?;
                        (cap.resolve, g)
                    }
                };
                vm.temp_roots.push(a);
                vm.temp_roots.push(b);
                let n = vm.cell_get(remaining, 0);
                if let Value::Number(n) = n {
                    vm.cell_set(remaining, 0, Value::Number(n + 1.0));
                }
                (a, b)
            };
            vm.invoke(next_promise, Key::Atom(vm.atoms.then), &[on_f, on_r])?;
            index += 1;
            Ok(())
        })();
        vm.temp_roots.truncate(k);
        r
    })?;
    if kind == RACE {
        return Ok(cap.promise);
    }
    let Value::Number(n) = vm.cell_get(remaining, 0) else {
        unreachable!("a counter")
    };
    vm.cell_set(remaining, 0, Value::Number(n - 1.0));
    if n - 1.0 == 0.0 {
        if kind == ANY {
            let e = vm.aggregate_error(values)?;
            vm.temp_roots.push(e);
            vm.call_value(cap.reject, Value::Undefined, &[e])?;
        } else {
            vm.call_value(cap.resolve, Value::Undefined, &[Value::Object(values)])?;
        }
    }
    Ok(cap.promise)
}

impl Vm {
    /// An `AggregateError` whose `errors` is `errors`.
    fn aggregate_error(&mut self, errors: Handle<Obj>) -> R<Value> {
        let proto = self.realm.aggregate_error_proto;
        let e = self.make_error(proto, "")?;
        let Value::Object(eo) = e else {
            unreachable!("an object")
        };
        let a = self.heap.intern_permanent("errors")?;
        self.heap.define(eo, a, Value::Object(errors), HIDDEN)?;
        Ok(e)
    }
}

// ---- the closures ------------------------------------------------------------

/// `promise resolve function`: bound as `(promise, flag, resolution)`.
fn resolve_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let (Value::Object(p), flag) = (vm.arg(args, 0), vm.arg(args, 1)) else {
        return Ok(Value::Undefined);
    };
    if matches!(vm.cell_get(flag, 0), Value::Bool(true)) {
        return Ok(Value::Undefined);
    }
    vm.cell_set(flag, 0, Value::Bool(true));
    let resolution = vm.arg(args, 2);
    vm.resolve_promise(p, resolution)?;
    Ok(Value::Undefined)
}

/// `promise reject function`: bound as `(promise, flag, reason)`.
fn reject_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let (Value::Object(p), flag) = (vm.arg(args, 0), vm.arg(args, 1)) else {
        return Ok(Value::Undefined);
    };
    if matches!(vm.cell_get(flag, 0), Value::Bool(true)) {
        return Ok(Value::Undefined);
    }
    vm.cell_set(flag, 0, Value::Bool(true));
    let reason = vm.arg(args, 2);
    vm.reject_promise(p, reason)?;
    Ok(Value::Undefined)
}

/// `GetCapabilitiesExecutor`: bound as `(cell, resolve, reject)`.
fn executor_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let cell = vm.arg(args, 0);
    if !vm.cell_get(cell, 0).is_undefined() || !vm.cell_get(cell, 1).is_undefined() {
        return Err(vm.type_error("Promise executor has already been invoked with non-undefined arguments"));
    }
    let (res, rej) = (vm.arg(args, 1), vm.arg(args, 2));
    vm.cell_set(cell, 0, res);
    vm.cell_set(cell, 1, rej);
    Ok(Value::Undefined)
}

/// The `then` handler `finally` installs: bound as `(onFinally, C, value)`.
fn then_finally_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let (on_finally, c, value) = (vm.arg(args, 0), vm.arg(args, 1), vm.arg(args, 2));
    let result = vm.call_value(on_finally, Value::Undefined, &[])?;
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(result);
    let r = (|| {
        let p = vm.promise_resolve(c, result)?;
        vm.temp_roots.push(p);
        let thunk = vm.promise_closure(F_VALUE_THUNK, &[value], 0.0)?;
        vm.temp_roots.push(thunk);
        vm.invoke(p, Key::Atom(vm.atoms.then), &[thunk])
    })();
    vm.temp_roots.truncate(keep);
    r
}

/// The `catch` handler `finally` installs: bound as `(onFinally, C, reason)`.
fn catch_finally_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let (on_finally, c, reason) = (vm.arg(args, 0), vm.arg(args, 1), vm.arg(args, 2));
    let result = vm.call_value(on_finally, Value::Undefined, &[])?;
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(result);
    let r = (|| {
        let p = vm.promise_resolve(c, result)?;
        vm.temp_roots.push(p);
        let thrower = vm.promise_closure(F_THROWER, &[reason], 0.0)?;
        vm.temp_roots.push(thrower);
        vm.invoke(p, Key::Atom(vm.atoms.then), &[thrower])
    })();
    vm.temp_roots.truncate(keep);
    r
}

fn value_thunk_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    Ok(vm.arg(args, 0))
}

fn thrower_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    Err(Ex::Throw(vm.arg(args, 0)))
}

/// What the element functions of `all`, `allSettled` and `any` share, bound as
/// `(index, values, remaining, settle, called, x)`.
struct Elem {
    index: usize,
    values: Handle<Obj>,
    remaining: Value,
    settle: Value,
    x: Value,
}

/// `None` when this element function was already called.
fn elem_args(vm: &mut Vm, args: Argv) -> Option<Elem> {
    let called = vm.arg(args, 4);
    if matches!(vm.cell_get(called, 0), Value::Bool(true)) {
        return None;
    }
    vm.cell_set(called, 0, Value::Bool(true));
    let (Value::Number(i), Value::Object(values)) = (vm.arg(args, 0), vm.arg(args, 1)) else {
        return None;
    };
    Some(Elem {
        index: i as usize,
        values,
        remaining: vm.arg(args, 2),
        settle: vm.arg(args, 3),
        x: vm.arg(args, 5),
    })
}

/// Store `v` and count the element done; when it was the last, call `finish` on the values.
fn elem_done(vm: &mut Vm, e: &Elem, v: Value, any: bool) -> R<Value> {
    vm.heap.array_set(e.values, e.index, v)?;
    let Value::Number(n) = vm.cell_get(e.remaining, 0) else {
        return Ok(Value::Undefined);
    };
    vm.cell_set(e.remaining, 0, Value::Number(n - 1.0));
    if n - 1.0 == 0.0 {
        if any {
            let err = vm.aggregate_error(e.values)?;
            vm.temp_roots.push(err);
            let r = vm.call_value(e.settle, Value::Undefined, &[err]);
            vm.temp_roots.pop();
            return r;
        }
        return vm.call_value(e.settle, Value::Undefined, &[Value::Object(e.values)]);
    }
    Ok(Value::Undefined)
}

fn all_elem_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let Some(e) = elem_args(vm, args) else {
        return Ok(Value::Undefined);
    };
    elem_done(vm, &e, e.x, false)
}

fn any_rej_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let Some(e) = elem_args(vm, args) else {
        return Ok(Value::Undefined);
    };
    elem_done(vm, &e, e.x, true)
}

fn settled(vm: &mut Vm, args: Argv, fulfilled: bool) -> R<Value> {
    let Some(e) = elem_args(vm, args) else {
        return Ok(Value::Undefined);
    };
    let op = vm.realm.object_proto;
    let o = vm.heap.new_object(Some(op))?;
    let k = vm.temp_roots.len();
    vm.temp_roots.push(Value::Object(o));
    let r = (|| {
        let status = vm.heap.intern_permanent("status")?;
        let s = vm.new_str(if fulfilled { "fulfilled" } else { "rejected" })?;
        vm.heap.define(o, status, s, PropFlags::DEFAULT)?;
        let key = vm.heap.intern_permanent(if fulfilled { "value" } else { "reason" })?;
        vm.heap.define(o, key, e.x, PropFlags::DEFAULT)?;
        elem_done(vm, &e, Value::Object(o), false)
    })();
    vm.temp_roots.truncate(k);
    r
}

fn settled_ful_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    settled(vm, args, true)
}

fn settled_rej_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    settled(vm, args, false)
}

// ---- AggregateError ----------------------------------------------------------

/// `AggregateError(errors, message)`.
fn aggregate_error_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    let o = match (construct, this) {
        (true, Value::Object(o)) => {
            vm.heap.set_class(o, Class::Error);
            o
        }
        _ => {
            let p = vm.realm.aggregate_error_proto;
            vm.heap.new_object_of(Some(p), Class::Error)?
        }
    };
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(Value::Object(o));
    let r = (|| {
        let msg = vm.arg(args, 1);
        if !msg.is_undefined() {
            let s = vm.to_string(msg)?;
            vm.heap.define(o, vm.atoms.message, Value::String(s), HIDDEN)?;
        }
        let mut errors = Vec::new();
        let arr = vm.new_array(Vec::new())?;
        vm.temp_roots.push(Value::Object(arr));
        let iterable = vm.arg(args, 0);
        vm.iterate(iterable, |vm, item| {
            errors.push(item);
            vm.heap.array_set(arr, errors.len() - 1, item)?;
            Ok(())
        })?;
        let a = vm.heap.intern_permanent("errors")?;
        vm.heap.define(o, a, Value::Object(arr), HIDDEN)?;
        Ok(Value::Object(o))
    })();
    vm.temp_roots.truncate(keep);
    r
}
