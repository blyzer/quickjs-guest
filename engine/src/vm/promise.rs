//! Promises and the job queue.
//!
//! A promise is `Class::Promise`: its state, its result, and the reactions waiting on it. The
//! functions a promise hands out (the resolving functions, the `finally` thunks, the element
//! functions of `Promise.all`) are bound functions over a native and a small `Env` record, so
//! they need no class of their own, are traced by the collector like any object, and are
//! visible in a heap snapshot.
//!
//! The job queue is a plain deque of `Job`s. Queuing a job costs memory (`JOB_BYTES`, returned when
//! the job runs) and running one costs fuel, so a chain that never ends is stopped by the budget,
//! not by a cap. The queue is drained by the host after a script (`Vm::run_jobs`); nothing here
//! reads a clock or an address, so the order is the same on every platform.

use super::array::create_i;
use super::realm::HIDDEN;

use super::{Argv, Ex, Key, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::budget::Trap;
use crate::shape::PropFlags;
use crate::value::{reactions, Class, Obj, PState, Reaction, Value, JOB_BYTES, REACTION_BYTES};

/// What an element of `Promise.all` and its like takes at most: its functions with what they share, and their places.
const ELEMENT_FNS_BYTES: u64 = 2048;

const CONFIG: PropFlags = PropFlags(PropFlags::CONFIGURABLE);

// Indices into `Realm::promise_fns`.
pub(super) const F_RESOLVE: usize = 0;
pub(super) const F_REJECT: usize = 1;
pub(super) const F_EXECUTOR: usize = 2;
pub(super) const F_THEN_FINALLY: usize = 3;
pub(super) const F_CATCH_FINALLY: usize = 4;
pub(super) const F_VALUE_THUNK: usize = 5;
pub(super) const F_THROWER: usize = 6;
pub(super) const F_ALL_ELEM: usize = 7;
pub(super) const F_SETTLED_OK: usize = 8;
pub(super) const F_SETTLED_ERR: usize = 9;
pub(super) const F_ANY_ELEM: usize = 10;

/// Fuel one job costs, on top of what the job's own code costs.
const JOB_FUEL: u64 = 8;

/// The kind of the job `queueMicrotask` makes.
const MICROTASK: u8 = 4;

/// A queued job. `kind` 0 and 1 run a reaction on a fulfilled or rejected promise (`a` handler,
/// `b` the value, `c`/`d`/`e` the capability of the promise `then` made); 2 asks a thenable to
/// settle a promise (`a` the promise, `b` the thenable, `c` its `then`); `MICROTASK` calls `a`.
pub(crate) struct Job {
    pub kind: u8,
    pub a: Value,
    pub b: Value,
    pub c: Value,
    pub d: Value,
    pub e: Value,
}

pub(super) fn same_object(a: Value, b: Value) -> bool {
    matches!((a, b), (Value::Object(x), Value::Object(y)) if x == y)
}

fn is_true(v: Value) -> bool {
    matches!(v, Value::Bool(true))
}

/// A promise and the functions that settle it.
#[derive(Clone, Copy)]
pub(super) struct Cap {
    pub promise: Value,
    pub resolve: Value,
    pub reject: Value,
}

impl Vm {
    // ---- queue -----------------------------------------------------------------------------

    fn enqueue(&mut self, job: Job) -> R<()> {
        if let Err(t) = self.make_job_room() {
            self.lose_job(job);
            return Err(t.into());
        }
        self.jobs.push_back(job);
        Ok(())
    }

    /// Everything about one more job that can fail.
    fn make_job_room(&mut self) -> Result<(), Trap> {
        let (n, full) = (self.jobs.len(), self.jobs.capacity());
        if n == full {
            if crate::budget::real_refused() {
                return Err(Trap::OutOfMemory);
            }
            if self.jobs.try_reserve_exact(n.max(4)).is_err() {
                let less = self.jobs.try_reserve_exact(n.max(4).div_ceil(8));
                less.map_err(|_| Trap::OutOfMemory)?;
            }
        }
        self.heap.alloc_charge(JOB_BYTES)
    }

    /// Call `f` in a job of its own.
    pub(super) fn queue_microtask(&mut self, f: Value) -> R<()> {
        let u = Value::Undefined;
        self.enqueue(Job {
            kind: MICROTASK,
            a: f,
            b: u,
            c: u,
            d: u,
            e: u,
        })
    }

    /// Run queued jobs until there are none. A trap (out of fuel or memory) stops the run.
    ///
    /// Promise jobs go first, oldest first. When none is waiting, the next finalization registry
    /// with a dead cell runs its callbacks as one job (`vm::weakref`). The objects a `WeakRef`
    /// kept alive are let go before the first job and after every one: that is
    /// `ClearKeptObjects`, and it is why a target seen during one job can be gone in the next.
    pub fn run_jobs(&mut self) -> R<()> {
        let r = self.run_all_jobs();
        self.note_stop(r)
    }

    fn run_all_jobs(&mut self) -> R<()> {
        self.clear_kept();
        self.fail_cut_off()?;
        while self.run_next_job()? {}
        Ok(())
    }

    /// Run the next job, and let go of what it kept alive. False when there is none.
    pub(super) fn run_next_job(&mut self) -> R<bool> {
        // A job that only runs native code gets to no other place where a collection may start. Not after the last
        // one: nothing would stop the run then if the fuel for the collection is not there.
        let waiting = !self.jobs.is_empty() || !self.cleanup_queue.is_empty();
        if waiting && self.heap.budget.has_work() {
            self.attend();
        }
        if let Some(job) = self.jobs.pop_front() {
            self.heap.budget.release(JOB_BYTES);
            // Its storage is counted by its length.
            if self.jobs.capacity() > 64 && self.jobs.len() < self.jobs.capacity() / 4 {
                self.jobs.shrink_to(2 * self.jobs.len());
            }
            let paid = self.heap.budget.charge(JOB_FUEL).map_err(Ex::from);
            let keep = self.temp_roots.len();
            self.temp_roots.extend_from_slice(&[job.a, job.b, job.c, job.d, job.e]);
            let r = paid.and_then(|()| self.run_job(&job));
            self.temp_roots.truncate(keep);
            if self.is_cut(&r) {
                self.lose_job(job);
            }
            r?;
        } else if let Some(reg) = self.cleanup_queue.pop_front() {
            self.run_cleanup(reg)?;
        } else {
            self.heap.budget.check_stop()?;
            return Ok(false);
        }
        self.clear_kept();
        Ok(true)
    }

    fn run_job(&mut self, job: &Job) -> R<()> {
        match job.kind {
            2 => {
                let Value::Object(p) = job.a else { return Ok(()) };
                let (res, rej) = self.resolving_functions(p)?;
                let keep = self.temp_roots.len();
                self.temp_roots.extend_from_slice(&[res, rej]);
                let r = match self.call_value(job.c, job.b, &[res, rej]) {
                    Err(Ex::Throw(e)) => self.call_value(rej, Value::Undefined, &[e]).map(|_| ()),
                    Err(e) => Err(e),
                    Ok(_) => Ok(()),
                };
                self.temp_roots.truncate(keep);
                r
            }
            // What it throws is lost, as with every job. Its `this` is the global object also in strict code.
            MICROTASK => match self.call_value(job.a, self.global_this, &[]) {
                Err(Ex::Throw(_)) | Ok(_) => Ok(()),
                Err(e) => Err(e),
            },
            kind => {
                let (result, failed) = if job.a.is_undefined() {
                    (job.b, kind == 1)
                } else {
                    match self.call_value(job.a, Value::Undefined, &[job.b]) {
                        Ok(v) => (v, false),
                        Err(Ex::Throw(e)) => (e, true),
                        Err(e) => return Err(e),
                    }
                };
                let f = if failed { job.e } else { job.d };
                if f.is_undefined() {
                    // No capability functions: either nobody is waiting (`await`), or the
                    // derived promise is the intrinsic kind and is settled directly.
                    if let Value::Object(p) = job.c {
                        let keep = self.temp_roots.len();
                        self.temp_roots.push(result);
                        let r = if failed {
                            self.settle(p, 2, result)
                        } else {
                            self.resolve_promise(p, result)
                        };
                        self.temp_roots.truncate(keep);
                        return r;
                    }
                    return Ok(());
                }
                let keep = self.temp_roots.len();
                self.temp_roots.push(result);
                // An error from the capability's own function is the host's to report; it ends
                // this job and no other.
                let r = match self.call_value(f, Value::Undefined, &[result]) {
                    Err(Ex::Throw(_)) | Ok(_) => Ok(()),
                    Err(e) => Err(e),
                };
                self.temp_roots.truncate(keep);
                r
            }
        }
    }

    // ---- promises --------------------------------------------------------------------------

    #[allow(dead_code)]
    pub(super) fn is_promise(&self, v: Value) -> bool {
        matches!(v, Value::Object(h) if matches!(self.heap.class(h), Class::Promise(_)))
    }

    /// A pending promise with the intrinsic prototype.
    pub(super) fn new_promise(&mut self) -> R<Handle<Obj>> {
        let proto = self.realm.promise_proto;
        Ok(self
            .heap
            .new_object_of(Some(proto), Class::Promise(Box::new(PState::new())))?)
    }

    /// Settle `p` (`state` 1 fulfilled, 2 rejected) and queue the reactions waiting on it.
    pub(super) fn settle(&mut self, p: Handle<Obj>, state: u8, v: Value) -> R<()> {
        let (reactions, mut freed) = {
            let Class::Promise(ps) = self.heap.class_mut(p) else {
                return Ok(());
            };
            if ps.state != 0 {
                return Ok(());
            }
            ps.state = state;
            ps.result = v;
            let freed = ps.reaction_bytes();
            let rs = if state == 1 {
                std::mem::take(&mut ps.fulfill)
            } else {
                std::mem::take(&mut ps.reject)
            };
            ps.fulfill = Vec::new();
            ps.reject = Vec::new();
            (rs, freed)
        };
        // Nothing collects in here, so what the reactions hold needs no root before it is in the queue.
        let mut res = Ok(());
        let mut reactions = reactions.into_iter();
        for r in reactions.by_ref() {
            // The reactions for both ways go, and a job takes the place of the two: this never needs more room.
            self.heap.budget.release(2 * REACTION_BYTES);
            freed -= 2 * REACTION_BYTES;
            res = self.enqueue(Job {
                kind: state - 1,
                a: r.handler,
                b: v,
                c: r.promise,
                d: r.resolve,
                e: r.reject,
            });
            if res.is_err() {
                break;
            }
        }
        self.heap.budget.release(freed);
        for r in reactions {
            self.lose_job(Job {
                kind: state - 1,
                a: r.handler,
                b: v,
                c: r.promise,
                d: r.resolve,
                e: r.reject,
            });
        }
        res
    }

    /// What the resolve function does with its argument, after the already-resolved check.
    pub(super) fn resolve_promise(&mut self, p: Handle<Obj>, resolution: Value) -> R<()> {
        let r = self.resolve_with(p, resolution);
        self.or_lose(Value::Object(p), r)
    }

    fn resolve_with(&mut self, p: Handle<Obj>, resolution: Value) -> R<()> {
        let Value::Object(ro) = resolution else {
            return self.settle(p, 1, resolution);
        };
        if ro == p {
            let e = self.type_error("a promise cannot be resolved with itself");
            return match e {
                Ex::Throw(v) => self.settle(p, 2, v),
                other => Err(other),
            };
        }
        let then = match self.get_obj(ro, Key::Atom(self.atoms.then), resolution) {
            Ok(t) => t,
            Err(Ex::Throw(e)) => return self.settle(p, 2, e),
            Err(e) => return Err(e),
        };
        if !self.is_callable(then) {
            return self.settle(p, 1, resolution);
        }
        self.enqueue(Job {
            kind: 2,
            a: Value::Object(p),
            b: resolution,
            c: then,
            d: Value::Undefined,
            e: Value::Undefined,
        })
    }

    /// `PerformPromiseThen`.
    pub(super) fn perform_then(&mut self, p: Handle<Obj>, on_ful: Value, on_rej: Value, cap: Option<Cap>) -> R<()> {
        let f = if self.is_callable(on_ful) {
            on_ful
        } else {
            Value::Undefined
        };
        let r = if self.is_callable(on_rej) {
            on_rej
        } else {
            Value::Undefined
        };
        let (cp, cres, crej) = match cap {
            Some(c) => (c.promise, c.resolve, c.reject),
            None => (Value::Undefined, Value::Undefined, Value::Undefined),
        };
        let (state, result, waiting) = match self.heap.class(p) {
            Class::Promise(ps) => (ps.state, ps.result, ps.fulfill.len()),
            _ => return Ok(()),
        };
        match state {
            0 => {
                if waiting != 0 {
                    self.heap.grow_in(p, |budget, class| match class {
                        Class::Promise(ps) => budget
                            .one_more(&mut ps.fulfill)
                            .and_then(|()| budget.one_more(&mut ps.reject)),
                        _ => Ok(()),
                    })?;
                }
                self.heap
                    .alloc_charge(2 * (reactions(waiting + 1) - reactions(waiting)))?;
                if let Class::Promise(ps) = self.heap.class_mut(p) {
                    if waiting == 0 {
                        // As `reactions` counts them.
                        ps.fulfill.reserve_exact(1);
                        ps.reject.reserve_exact(1);
                    }
                    ps.fulfill.push(Reaction {
                        handler: f,
                        promise: cp,
                        resolve: cres,
                        reject: crej,
                    });
                    ps.reject.push(Reaction {
                        handler: r,
                        promise: cp,
                        resolve: cres,
                        reject: crej,
                    });
                }
            }
            1 => self.enqueue(Job {
                kind: 0,
                a: f,
                b: result,
                c: cp,
                d: cres,
                e: crej,
            })?,
            _ => self.enqueue(Job {
                kind: 1,
                a: r,
                b: result,
                c: cp,
                d: cres,
                e: crej,
            })?,
        }
        if let Class::Promise(ps) = self.heap.class_mut(p) {
            ps.handled = true;
        }
        Ok(())
    }

    // ---- the functions a promise hands out --------------------------------------------------

    /// A bound function over one of the natives in `promise_fns`.
    pub(super) fn promise_fn(
        &mut self,
        which: usize,
        this: Value,
        args: Vec<Value>,
        len: u32,
        visible: bool,
    ) -> R<Value> {
        let Value::Object(target) = self.realm.promise_fns[which] else {
            unreachable!("installed")
        };
        let proto = self.realm.function_proto;
        let f = self.heap.new_object_of(
            Some(proto),
            Class::Bound {
                target,
                this,
                args: args.into(),
                ctor: false,
            },
        )?;
        if visible {
            self.heap
                .define(f, self.atoms.length, Value::Number(len as f64), CONFIG)?;
            let empty = self.heap.new_str_from("")?;
            self.heap.define(f, self.atoms.name, Value::String(empty), CONFIG)?;
        }
        Ok(Value::Object(f))
    }

    /// A small record of values, for the functions above to share.
    pub(super) fn record(&mut self, vars: Vec<Value>) -> R<Value> {
        let o = self.heap.new_object_of(None, Class::Env { parent: None, vars })?;
        Ok(Value::Object(o))
    }

    pub(super) fn record_get(&self, r: Value, i: usize) -> Value {
        match r {
            Value::Object(h) => match self.heap.class(h) {
                Class::Env { vars, .. } => vars.get(i).copied().unwrap_or(Value::Undefined),
                _ => Value::Undefined,
            },
            _ => Value::Undefined,
        }
    }

    pub(super) fn record_set(&mut self, r: Value, i: usize, v: Value) {
        if let Value::Object(h) = r {
            if let Class::Env { vars, .. } = self.heap.class_mut(h) {
                if let Some(slot) = vars.get_mut(i) {
                    *slot = v;
                }
            }
        }
    }

    /// `CreateResolvingFunctions`.
    pub(super) fn resolving_functions(&mut self, p: Handle<Obj>) -> R<(Value, Value)> {
        let keep = self.temp_roots.len();
        let r = (|| {
            let cell = self.record(vec![Value::Bool(false)])?;
            self.temp_roots.push(cell);
            let res = self.promise_fn(F_RESOLVE, Value::Object(p), vec![cell], 1, true)?;
            self.temp_roots.push(res);
            let rej = self.promise_fn(F_REJECT, Value::Object(p), vec![cell], 1, true)?;
            Ok((res, rej))
        })();
        self.temp_roots.truncate(keep);
        r
    }

    /// `NewPromiseCapability(c)` for a caller that only ever settles the promise itself and never
    /// hands its functions out. When `c` is the intrinsic `Promise` the promise is settled
    /// directly and no functions are made (`resolve` and `reject` are `undefined`).
    pub(super) fn new_capability_direct(&mut self, c: Value) -> R<Cap> {
        if same_object(c, self.realm.promise_ctor) {
            let p = self.new_promise()?;
            return Ok(Cap {
                promise: Value::Object(p),
                resolve: Value::Undefined,
                reject: Value::Undefined,
            });
        }
        self.new_capability(c)
    }

    /// Resolve (`ok`) or reject the capability's promise with `v`.
    pub(super) fn cap_settle(&mut self, cap: Cap, ok: bool, v: Value) -> R<()> {
        let f = if ok { cap.resolve } else { cap.reject };
        if f.is_undefined() {
            if let Value::Object(p) = cap.promise {
                return if ok {
                    self.resolve_promise(p, v)
                } else {
                    self.settle(p, 2, v)
                };
            }
            return Ok(());
        }
        self.call_value(f, Value::Undefined, &[v])?;
        Ok(())
    }

    /// `NewPromiseCapability(c)`.
    pub(super) fn new_capability(&mut self, c: Value) -> R<Cap> {
        let ctor_ok = matches!(c, Value::Object(h) if self.is_constructor(h));
        if !ctor_ok {
            let what = self.describe(c);
            return Err(self.type_error(&format!("{what} is not a constructor")));
        }
        let keep = self.temp_roots.len();
        self.temp_roots.push(c);
        let r = (|| {
            if same_object(c, self.realm.promise_ctor) {
                let p = self.new_promise()?;
                self.temp_roots.push(Value::Object(p));
                let (res, rej) = self.resolving_functions(p)?;
                return Ok(Cap {
                    promise: Value::Object(p),
                    resolve: res,
                    reject: rej,
                });
            }
            let cell = self.record(vec![Value::Undefined, Value::Undefined])?;
            self.temp_roots.push(cell);
            let exec = self.promise_fn(F_EXECUTOR, cell, Vec::new(), 2, true)?;
            self.temp_roots.push(exec);
            let made = self.construct_value(c, &[exec]);
            if self.is_cut(&made) {
                // The constructor can have shown the promise to the program by now.
                self.lose_function(self.record_get(cell, 1));
            }
            let made = made?;
            self.temp_roots.push(made);
            let res = self.record_get(cell, 0);
            let rej = self.record_get(cell, 1);
            if !self.is_callable(res) || !self.is_callable(rej) {
                return Err(self.type_error("promise capability functions are not callable"));
            }
            Ok(Cap {
                promise: made,
                resolve: res,
                reject: rej,
            })
        })();
        self.temp_roots.truncate(keep);
        r
    }

    /// `PromiseResolve(c, x)`.
    pub(super) fn promise_resolve_with(&mut self, c: Value, x: Value) -> R<Value> {
        if let Value::Object(xo) = x {
            if matches!(self.heap.class(xo), Class::Promise(_)) {
                let ctor = self.get_obj(xo, Key::Atom(self.atoms.constructor), x)?;
                if same_object(ctor, c) {
                    return Ok(x);
                }
            }
        }
        let keep = self.temp_roots.len();
        self.temp_roots.push(x);
        let r = (|| {
            let cap = self.new_capability_direct(c)?;
            self.temp_roots.push(cap.promise);
            self.temp_roots.push(cap.resolve);
            let r = self.cap_settle(cap, true, x);
            self.or_lose_cap(cap, r)?;
            Ok(cap.promise)
        })();
        self.temp_roots.truncate(keep);
        r
    }

    /// `Invoke(v, "then", args)`.
    fn invoke_then(&mut self, v: Value, args: &[Value]) -> R<Value> {
        let then = self.get_value(v, Key::Atom(self.atoms.then))?;
        self.call_value(then, v, args)
    }

    // ---- installation ----------------------------------------------------------------------

    pub(super) fn install_promises(&mut self) -> R<()> {
        let w = self.realm.sym;
        let proto = self.realm.promise_proto;
        let ctor = self.constructor("Promise", 1, promise_ctor, proto)?;
        self.mark_lazy(ctor);
        self.realm.promise_ctor = Value::Object(ctor);
        self.getter(
            ctor,
            Key::Atom(w.species),
            "[Symbol.species]",
            super::buffer::species_getter,
        )?;
        for (name, len, f) in [
            ("resolve", 1, promise_resolve as NativeFn),
            ("reject", 1, promise_reject),
            ("all", 1, promise_all),
            ("allSettled", 1, promise_all_settled),
            ("any", 1, promise_any),
            ("race", 1, promise_race),
            ("withResolvers", 0, promise_with_resolvers),
            ("try", 1, promise_try),
        ] {
            self.method(ctor, name, len, f)?;
        }
        for (name, len, f) in [
            ("then", 2, promise_then as NativeFn),
            ("catch", 1, promise_catch),
            ("finally", 1, promise_finally),
        ] {
            self.method(proto, name, len, f)?;
        }
        let tag = self.new_str("Promise")?;
        self.heap.define(proto, w.to_string_tag, tag, CONFIG)?;
        let fns: [(usize, NativeFn); 11] = [
            (F_RESOLVE, resolve_fn),
            (F_REJECT, reject_fn),
            (F_EXECUTOR, executor_fn),
            (F_THEN_FINALLY, then_finally_fn),
            (F_CATCH_FINALLY, catch_finally_fn),
            (F_VALUE_THUNK, value_thunk_fn),
            (F_THROWER, thrower_fn),
            (F_ALL_ELEM, all_elem_fn),
            (F_SETTLED_OK, settled_ok_fn),
            (F_SETTLED_ERR, settled_err_fn),
            (F_ANY_ELEM, any_elem_fn),
        ];
        for (i, f) in fns {
            let n = self.native("", 1, f, false)?;
            self.realm.promise_fns[i] = Value::Object(n);
        }
        // AggregateError
        let ap = self.realm.aggregate_error_proto;
        let ep = self.realm.error_proto;
        let ename = self.heap.intern_permanent("Error")?;
        let error = self.get_obj(self.global, Key::Atom(ename), Value::Undefined)?;
        let c = self.constructor("AggregateError", 2, aggregate_error_ctor, ap)?;
        if let Value::Object(e) = error {
            self.heap.set_proto(c, Some(e));
        }
        let n = self.heap.new_str_from("AggregateError")?;
        self.heap.define(ap, self.atoms.name, Value::String(n), HIDDEN)?;
        let empty = self.heap.new_str_from("")?;
        self.heap.define(ap, self.atoms.message, Value::String(empty), HIDDEN)?;
        let _ = ep;
        Ok(())
    }
}

// ---- the Promise constructor and its prototype ---------------------------------------------

fn promise_ctor(vm: &mut Vm, _: Value, args: Argv, construct: bool) -> R<Value> {
    let nt = vm.take_new_target(construct);
    if !construct {
        return Err(vm.type_error("Promise constructor cannot be invoked without 'new'"));
    }
    let executor = vm.arg(args, 0);
    if !vm.is_callable(executor) {
        let what = vm.describe(executor);
        return Err(vm.type_error(&format!("Promise resolver {what} is not a function")));
    }
    let default = vm.realm.promise_proto;
    let proto = vm.proto_from_nt(nt, default)?;
    let p = vm
        .heap
        .new_object_of(Some(proto), Class::Promise(Box::new(PState::new())))?;
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(Value::Object(p));
    let r = (|| {
        let (res, rej) = vm.resolving_functions(p)?;
        vm.temp_roots.push(res);
        vm.temp_roots.push(rej);
        match vm.call_value(executor, Value::Undefined, &[res, rej]) {
            Err(Ex::Throw(e)) => {
                vm.call_value(rej, Value::Undefined, &[e])?;
            }
            Err(e) => return Err(e),
            Ok(_) => {}
        }
        Ok(Value::Object(p))
    })();
    vm.temp_roots.truncate(keep);
    r
}

fn this_promise(vm: &mut Vm, this: Value, what: &str) -> R<Handle<Obj>> {
    if let Value::Object(h) = this {
        if matches!(vm.heap.class(h), Class::Promise(_)) {
            return Ok(h);
        }
    }
    let d = vm.describe(this);
    Err(vm.type_error(&format!("{what} called on {d}, which is not a promise")))
}

fn promise_then(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let p = this_promise(vm, this, "Promise.prototype.then")?;
    let (f, r) = (vm.arg(args, 0), vm.arg(args, 1));
    let default = vm.realm.promise_ctor;
    let keep = vm.temp_roots.len();
    vm.temp_roots.extend_from_slice(&[f, r]);
    let out = (|| {
        let c = vm.species_constructor(p, default)?;
        vm.temp_roots.push(c);
        let cap = vm.new_capability_direct(c)?;
        vm.temp_roots.extend_from_slice(&[cap.promise, cap.resolve, cap.reject]);
        let r = vm.perform_then(p, f, r, Some(cap));
        vm.or_lose_cap(cap, r)?;
        Ok(cap.promise)
    })();
    vm.temp_roots.truncate(keep);
    out
}

fn promise_catch(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let r = vm.arg(args, 0);
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(r);
    let out = vm.invoke_then(this, &[Value::Undefined, r]);
    vm.temp_roots.truncate(keep);
    out
}

fn promise_finally(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let Value::Object(po) = this else {
        let d = vm.describe(this);
        return Err(vm.type_error(&format!("Promise.prototype.finally called on {d}")));
    };
    let on_finally = vm.arg(args, 0);
    let default = vm.realm.promise_ctor;
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(on_finally);
    let out = (|| {
        let c = vm.species_constructor(po, default)?;
        vm.temp_roots.push(c);
        let (a, b) = if !vm.is_callable(on_finally) {
            (on_finally, on_finally)
        } else {
            let cell = vm.record(vec![on_finally, c])?;
            vm.temp_roots.push(cell);
            let a = vm.promise_fn(F_THEN_FINALLY, cell, Vec::new(), 1, true)?;
            vm.temp_roots.push(a);
            let b = vm.promise_fn(F_CATCH_FINALLY, cell, Vec::new(), 1, true)?;
            (a, b)
        };
        vm.temp_roots.extend_from_slice(&[a, b]);
        vm.invoke_then(this, &[a, b])
    })();
    vm.temp_roots.truncate(keep);
    out
}

// ---- statics ------------------------------------------------------------------------------

fn promise_resolve(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    if !matches!(this, Value::Object(_)) {
        return Err(vm.type_error("Promise.resolve called on a non-object"));
    }
    let x = vm.arg(args, 0);
    vm.promise_resolve_with(this, x)
}

fn promise_reject(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let r = vm.arg(args, 0);
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(r);
    let out = (|| {
        let cap = vm.new_capability_direct(this)?;
        vm.temp_roots.extend_from_slice(&[cap.promise, cap.resolve, cap.reject]);
        let r = vm.cap_settle(cap, false, r);
        vm.or_lose_cap(cap, r)?;
        Ok(cap.promise)
    })();
    vm.temp_roots.truncate(keep);
    out
}

fn promise_with_resolvers(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let keep = vm.temp_roots.len();
    let out = (|| {
        let cap = vm.new_capability(this)?;
        vm.temp_roots.extend_from_slice(&[cap.promise, cap.resolve, cap.reject]);
        let made = (|| {
            let o = vm.heap.new_object(Some(vm.realm.object_proto))?;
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
        vm.or_lose_cap(cap, made)
    })();
    vm.temp_roots.truncate(keep);
    out
}

fn promise_try(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    if !matches!(this, Value::Object(_)) {
        return Err(vm.type_error("Promise.try called on a non-object"));
    }
    let f = vm.arg(args, 0);
    vm.room_for_args(args.len)?;
    let rest: Vec<Value> = (1..args.len).map(|i| vm.arg(args, i)).collect();
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(f);
    vm.temp_roots.extend_from_slice(&rest);
    let out = (|| {
        match vm.call_value(f, Value::Undefined, &rest) {
            // A result that is already a promise of this constructor comes back as it is.
            Ok(v) => {
                vm.temp_roots.push(v);
                vm.promise_resolve_with(this, v)
            }
            Err(Ex::Throw(e)) => {
                vm.temp_roots.push(e);
                let cap = vm.new_capability_direct(this)?;
                vm.temp_roots.extend_from_slice(&[cap.promise, cap.resolve, cap.reject]);
                let r = vm.cap_settle(cap, false, e);
                vm.or_lose_cap(cap, r)?;
                Ok(cap.promise)
            }
            Err(e) => Err(e),
        }
    })();
    vm.temp_roots.truncate(keep);
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Combinator {
    All,
    AllSettled,
    Any,
    Race,
}

fn promise_all(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    combinator(vm, this, args, Combinator::All)
}
fn promise_all_settled(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    combinator(vm, this, args, Combinator::AllSettled)
}
fn promise_any(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    combinator(vm, this, args, Combinator::Any)
}
fn promise_race(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    combinator(vm, this, args, Combinator::Race)
}

fn combinator(vm: &mut Vm, this: Value, args: Argv, kind: Combinator) -> R<Value> {
    let iterable = vm.arg(args, 0);
    let keep = vm.temp_roots.len();
    vm.temp_roots.extend_from_slice(&[this, iterable]);
    let out = (|| {
        let cap = vm.new_capability(this)?;
        vm.temp_roots.extend_from_slice(&[cap.promise, cap.resolve, cap.reject]);
        // Anything that goes wrong from here on rejects the promise instead of throwing.
        let done = match combinator_body(vm, this, iterable, kind, cap) {
            Err(Ex::Throw(e)) => {
                vm.temp_roots.push(e);
                vm.call_value(cap.reject, Value::Undefined, &[e]).map(|_| ())
            }
            r => r,
        };
        vm.or_lose_cap(cap, done)?;
        Ok(cap.promise)
    })();
    vm.temp_roots.truncate(keep);
    out
}

fn combinator_body(vm: &mut Vm, c: Value, iterable: Value, kind: Combinator, cap: Cap) -> R<()> {
    let resolve_key = Key::Atom(vm.heap.intern_permanent("resolve")?);
    let promise_resolve = vm.get_value(c, resolve_key)?;
    if !vm.is_callable(promise_resolve) {
        return Err(vm.type_error("Promise resolve is not a function"));
    }
    vm.temp_roots.push(promise_resolve);
    let (it, next) = vm.get_iterator(iterable)?;
    // The record the element functions share: [values, remaining, finish function].
    let values = vm.new_array(Vec::new())?;
    vm.temp_roots.push(Value::Object(values));
    let finish = if kind == Combinator::Any {
        cap.reject
    } else {
        cap.resolve
    };
    let record = vm.record(vec![Value::Object(values), Value::Number(1.0), finish])?;
    vm.temp_roots.push(record);
    let mut index = 0u32;
    vm.iterate_from(it, next, |vm, item| {
        let next_promise = vm.call_value(promise_resolve, c, &[item])?;
        vm.temp_roots.push(next_promise);
        vm.last_room(ELEMENT_FNS_BYTES);
        let (on_ful, on_rej) = match kind {
            Combinator::Race => (cap.resolve, cap.reject),
            Combinator::All => {
                create_i(vm, values, index as f64, Value::Undefined)?;
                let flag = vm.record(vec![Value::Bool(false)])?;
                vm.temp_roots.push(flag);
                let f = vm.promise_fn(F_ALL_ELEM, record, vec![Value::Number(index as f64), flag], 1, true)?;
                (f, cap.reject)
            }
            Combinator::AllSettled => {
                create_i(vm, values, index as f64, Value::Undefined)?;
                let flag = vm.record(vec![Value::Bool(false)])?;
                vm.temp_roots.push(flag);
                let f = vm.promise_fn(F_SETTLED_OK, record, vec![Value::Number(index as f64), flag], 1, true)?;
                vm.temp_roots.push(f);
                let g = vm.promise_fn(F_SETTLED_ERR, record, vec![Value::Number(index as f64), flag], 1, true)?;
                (f, g)
            }
            Combinator::Any => {
                create_i(vm, values, index as f64, Value::Undefined)?;
                let flag = vm.record(vec![Value::Bool(false)])?;
                vm.temp_roots.push(flag);
                let g = vm.promise_fn(F_ANY_ELEM, record, vec![Value::Number(index as f64), flag], 1, true)?;
                (cap.resolve, g)
            }
        };
        vm.temp_roots.extend_from_slice(&[on_ful, on_rej]);
        if kind != Combinator::Race {
            let n = vm.record_get(record, 1);
            if let Value::Number(n) = n {
                vm.record_set(record, 1, Value::Number(n + 1.0));
            }
        }
        index += 1;
        vm.invoke_then(next_promise, &[on_ful, on_rej])?;
        Ok(())
    })?;
    if kind != Combinator::Race {
        finish_one(vm, record, kind)?;
    }
    Ok(())
}

/// One fewer element outstanding; the last one finishes the combinator.
fn finish_one(vm: &mut Vm, record: Value, kind: Combinator) -> R<()> {
    let Value::Number(n) = vm.record_get(record, 1) else {
        return Ok(());
    };
    let n = n - 1.0;
    vm.record_set(record, 1, Value::Number(n));
    if n != 0.0 {
        return Ok(());
    }
    let values = vm.record_get(record, 0);
    let finish = vm.record_get(record, 2);
    let arg = if kind == Combinator::Any {
        let e = vm.make_error(vm.realm.aggregate_error_proto, "")?;
        let Value::Object(eo) = e else { return Ok(()) };
        vm.heap.define(eo, vm.atoms.errors, values, HIDDEN)?;
        e
    } else {
        values
    };
    vm.with_root(arg, |vm| vm.call_value(finish, Value::Undefined, &[arg]))?;
    Ok(())
}

// ---- the functions a promise hands out ------------------------------------------------------

fn resolve_fn(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let (cell, x) = (vm.arg(args, 0), vm.arg(args, 1));
    if is_true(vm.record_get(cell, 0)) {
        return Ok(Value::Undefined);
    }
    vm.record_set(cell, 0, Value::Bool(true));
    if let Value::Object(p) = this {
        vm.resolve_promise(p, x)?;
    }
    Ok(Value::Undefined)
}

fn reject_fn(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let (cell, x) = (vm.arg(args, 0), vm.arg(args, 1));
    if is_true(vm.record_get(cell, 0)) {
        return Ok(Value::Undefined);
    }
    vm.record_set(cell, 0, Value::Bool(true));
    if let Value::Object(p) = this {
        vm.settle(p, 2, x)?;
    }
    Ok(Value::Undefined)
}

fn executor_fn(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    if !vm.record_get(this, 0).is_undefined() || !vm.record_get(this, 1).is_undefined() {
        return Err(vm.type_error("promise capability executor was already called"));
    }
    let (res, rej) = (vm.arg(args, 0), vm.arg(args, 1));
    vm.record_set(this, 0, res);
    vm.record_set(this, 1, rej);
    Ok(Value::Undefined)
}

fn then_finally_fn(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    finally_step(vm, this, vm.arg(args, 0), false)
}

fn catch_finally_fn(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    finally_step(vm, this, vm.arg(args, 0), true)
}

fn finally_step(vm: &mut Vm, cell: Value, v: Value, failed: bool) -> R<Value> {
    let (on_finally, c) = (vm.record_get(cell, 0), vm.record_get(cell, 1));
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(v);
    let out = (|| {
        let result = vm.call_value(on_finally, Value::Undefined, &[])?;
        vm.temp_roots.push(result);
        let promise = vm.promise_resolve_with(c, result)?;
        vm.temp_roots.push(promise);
        let rec = vm.record(vec![v])?;
        vm.temp_roots.push(rec);
        let f = vm.promise_fn(if failed { F_THROWER } else { F_VALUE_THUNK }, rec, Vec::new(), 0, true)?;
        vm.temp_roots.push(f);
        vm.invoke_then(promise, &[f])
    })();
    vm.temp_roots.truncate(keep);
    out
}

fn value_thunk_fn(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(vm.record_get(this, 0))
}

fn thrower_fn(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Err(Ex::Throw(vm.record_get(this, 0)))
}

/// Shared by the element functions: the index, and the once-only flag. Returns `None` if this
/// element was already settled.
fn element(vm: &mut Vm, args: Argv) -> Option<(u32, Value)> {
    let (Value::Number(i), flag, x) = (vm.arg(args, 0), vm.arg(args, 1), vm.arg(args, 2)) else {
        return None;
    };
    if is_true(vm.record_get(flag, 0)) {
        return None;
    }
    vm.record_set(flag, 0, Value::Bool(true));
    Some((i as u32, x))
}

fn all_elem_fn(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let Some((i, x)) = element(vm, args) else {
        return Ok(Value::Undefined);
    };
    let values = vm.record_get(this, 0);
    if let Value::Object(vo) = values {
        create_i(vm, vo, i as f64, x)?;
    }
    finish_one(vm, this, Combinator::All)?;
    Ok(Value::Undefined)
}

fn settled(vm: &mut Vm, this: Value, args: Argv, ok: bool) -> R<Value> {
    let Some((i, x)) = element(vm, args) else {
        return Ok(Value::Undefined);
    };
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(x);
    let out = (|| {
        let o = vm.heap.new_object(Some(vm.realm.object_proto))?;
        vm.temp_roots.push(Value::Object(o));
        let status = vm.new_str(if ok { "fulfilled" } else { "rejected" })?;
        vm.heap.define(o, vm.atoms.status, status, PropFlags::DEFAULT)?;
        let key = if ok { vm.atoms.value } else { vm.atoms.reason };
        vm.heap.define(o, key, x, PropFlags::DEFAULT)?;
        let values = vm.record_get(this, 0);
        if let Value::Object(vo) = values {
            create_i(vm, vo, i as f64, Value::Object(o))?;
        }
        finish_one(vm, this, Combinator::AllSettled)?;
        Ok(Value::Undefined)
    })();
    vm.temp_roots.truncate(keep);
    out
}

fn settled_ok_fn(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    settled(vm, this, args, true)
}
fn settled_err_fn(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    settled(vm, this, args, false)
}

fn any_elem_fn(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let Some((i, x)) = element(vm, args) else {
        return Ok(Value::Undefined);
    };
    let values = vm.record_get(this, 0);
    if let Value::Object(vo) = values {
        create_i(vm, vo, i as f64, x)?;
    }
    finish_one(vm, this, Combinator::Any)?;
    Ok(Value::Undefined)
}

// ---- AggregateError -----------------------------------------------------------------------

fn aggregate_error_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    let proto = vm.realm.aggregate_error_proto;
    let class = vm.error_class()?;
    let o = match (construct, this) {
        (true, Value::Object(o)) => {
            vm.heap.set_class(o, class);
            o
        }
        _ => vm.heap.new_object_of(Some(proto), class)?,
    };
    let keep = vm.temp_roots.len();
    vm.temp_roots.push(Value::Object(o));
    let r = (|| {
        let (errors, msg, options) = (vm.arg(args, 0), vm.arg(args, 1), vm.arg(args, 2));
        if !msg.is_undefined() {
            let s = vm.to_string(msg)?;
            vm.heap.define(o, vm.atoms.message, Value::String(s), HIDDEN)?;
        }
        vm.install_cause(o, options)?;
        let arr = vm.new_array(Vec::new())?;
        vm.temp_roots.push(Value::Object(arr));
        vm.iterate(errors, |vm, v| {
            let n = vm.heap.array_len(arr);
            vm.heap.array_set(arr, n, v).map_err(Ex::from)
        })?;
        vm.heap.define(o, vm.atoms.errors, Value::Object(arr), HIDDEN)?;
        Ok(Value::Object(o))
    })();
    vm.temp_roots.truncate(keep);
    r
}
