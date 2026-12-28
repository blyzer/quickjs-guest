//! Generators.
//!
//! A generator's body is an ordinary frame. `GenStart`, the first op of its body (after the
//! parameters are bound), copies the frame and its slice of the operand stack into a heap object
//! and returns that object to the caller. `yield` does the same again and hands the yielded value
//! to whoever resumed the generator; `next`, `return` and `throw` copy the slice back and push the
//! frame.
//!
//! Who runs that frame depends on who asked. When it was script (`g.next()`, `for-of`, `yield*`,
//! destructuring, spread, and the closing of an iterator by any of them), the frame goes on the
//! frame stack of the loop that is running (`FK_GEN`) and costs no native stack, so nested generators
//! go as deep as nested calls. The op that asked is then half done: its frame waits below with the pc
//! just past it, and when the generator yields, returns or throws, `gen_deliver` (or
//! `gen_inline_threw`) looks at that op and finishes it. When it was a native (`Array.from`, a
//! `Proxy` trap, `Function.prototype.call`), the frame runs in a nested interpreter loop
//! (`gen_run`) and the native gets the result as a Rust value.
//!
//! Because the saved state is plain heap data (a code index, a pc, values, scopes), a generator
//! costs memory in the cost model in proportion to the stack it holds, is collected like any
//! object, and is part of a heap snapshot.

use super::code::Op;
use super::realm::HIDDEN;
use super::{Argv, Ex, Frame, Handler, Key, NativeFn, Switch, Vm, FK_GEN, FK_GEN_BIT, MAX_FRAMES, R};
use crate::arena::Handle;
use crate::budget::Budget;
use crate::shape::PropFlags;
use crate::stack;
use crate::value::{exact, Class, GenPhase, GenState, Obj, Value, GEN_BYTES, HANDLER_BYTES, OBJ_BASE, SLOT_BYTES};

const CONFIG: PropFlags = PropFlags(PropFlags::CONFIGURABLE);
pub(super) const GEN_CONFIG: PropFlags = CONFIG;

/// The mode `yield*` finds on its stack when `received` is not for the delegate but already the
/// delegate's result, not done, to be yielded as it is (see `gen_deliver`).
const MODE_YIELD_RESULT: u8 = 3;

/// What `yield*` decided.
enum YStar {
    /// The delegate finished with a normal completion; the value is on the stack.
    Continue,
    /// The delegate finished with a `return` completion: leave through the label with the value
    /// on the stack.
    Jump,
    /// The delegate produced a result that is not done; yield it as it is.
    Yield(Value),
}

impl Vm {
    pub(super) fn install_generators(&mut self) -> R<()> {
        let w = self.realm.sym;
        let (gp, gfp) = (self.realm.generator_proto, self.realm.generator_function_proto);
        for (name, len, f) in [
            ("next", 1, gen_next as NativeFn),
            ("return", 1, gen_return),
            ("throw", 1, gen_throw),
        ] {
            self.method(gp, name, len, f)?;
        }
        let tag = self.new_str("Generator")?;
        self.heap.define(gp, w.to_string_tag, tag, CONFIG)?;
        self.heap
            .define(gp, self.atoms.constructor, Value::Object(gfp), CONFIG)?;
        self.heap.define(gfp, self.atoms.prototype, Value::Object(gp), CONFIG)?;
        let tag = self.new_str("GeneratorFunction")?;
        self.heap.define(gfp, w.to_string_tag, tag, CONFIG)?;
        let _ = HIDDEN;
        Ok(())
    }

    /// The `GenStart` op. A generator function gets its generator object; an async function runs
    /// its body to the first `await` and gets its promise. `Some` means the run is finished and
    /// returns the value; `None` means it was delivered to the calling frame.
    #[inline(never)]
    pub(super) fn gen_start(&mut self, entry: usize) -> R<Option<Value>> {
        let f = self.frames.last().expect("a frame is running");
        let (is_async, is_gen) = match f.callee {
            Value::Object(fo) => match self.heap.class(fo) {
                Class::Function { code, .. } => {
                    let c = self.heap.units.code(*code);
                    (c.is_async, c.is_generator)
                }
                _ => (false, false),
            },
            _ => (false, false),
        };
        if is_async && !is_gen && self.frames.len() > entry {
            // Called from a frame of this same loop: the body runs on where it is.
            self.async_inline_begin()?;
            return Ok(None);
        }
        let (v, ret_sp) = if is_async && is_gen {
            // An async generator: a generator object with a queue for its requests.
            let r = self.gen_create()?;
            if let Value::Object(g) = r.0 {
                self.heap.ag_init(g)?;
            }
            r
        } else if is_async {
            self.async_create()?
        } else {
            self.gen_create()?
        };
        if self.frames.len() < entry {
            return Ok(Some(v));
        }
        self.deliver(ret_sp, v);
        Ok(None)
    }

    /// Turn the running frame into a generator object. The frame is popped and its slice of the
    /// stack dropped, so the caller sees a call that returned the generator. On failure nothing
    /// has changed.
    pub(super) fn gen_create(&mut self) -> R<(Value, usize)> {
        self.room_to_save(Value::Undefined);
        let f = self.frames.last().expect("a frame is running");
        let ret_sp = f.ret_sp;
        let callee = f.callee;
        let Value::Object(fo) = callee else {
            unreachable!("a closure")
        };
        let Class::Function { code, .. } = self.heap.class(fo) else {
            unreachable!("a closure")
        };
        let code = *code;
        // The prototype is read before anything is saved. For a generator it is an own data property of the
        // closure, so no user code runs. An async function has none, and what is made for it is never seen.
        let (is_async, is_gen) = {
            let c = self.heap.units.code(code);
            (c.is_async, c.is_generator)
        };
        let proto = if is_gen {
            self.get_value(callee, Key::Atom(self.atoms.prototype))?
        } else {
            Value::Undefined
        };
        let proto = match proto {
            Value::Object(p) => p,
            _ if is_async && is_gen => self.realm.async_generator_proto,
            _ => self.realm.generator_proto,
        };
        self.heap
            .budget
            .charge(Budget::copy_fuel((self.stack.len() - ret_sp) as u64))?;
        self.heap
            .check_real(((self.stack.len() - ret_sp) * size_of::<Value>()) as u64)?;
        let f = self.frames.last().expect("a frame is running");
        let state = GenState {
            phase: GenPhase::Start,
            code,
            pc: f.pc as u32,
            env: f.env,
            this: f.this,
            callee: f.callee,
            handlers: self.saved_handlers(f),
            stack: self.stack[ret_sp..].to_vec(),
            ag: None,
        };
        let handlers = f.handlers;
        let g = self
            .heap
            .new_object_of(Some(proto), Class::Generator(Box::new(state)))?;
        self.handlers.truncate(handlers);
        self.frames.pop();
        self.stack.truncate(ret_sp);
        Ok((Value::Object(g), ret_sp))
    }

    /// Before the running frame is saved, and `v` handed on: the garbage is out of the way if there is no room
    /// for what the generator will hold.
    #[inline]
    fn room_to_save(&mut self, v: Value) {
        let f = self.frames.last().expect("a frame is running");
        let (values, open) = (self.stack.len() - f.ret_sp, self.handlers.len() - f.handlers);
        let bytes = OBJ_BASE + GEN_BYTES + exact(values, SLOT_BYTES) + exact(open, HANDLER_BYTES);
        if self.lacks_room(bytes, true) {
            self.collect_beside(v, bytes);
            self.heap.will_take_frame(bytes);
        }
    }

    /// `yield` in an async generator: `gen_suspend`, and tell the driver this suspension is a
    /// `yield` and not an `await`.
    #[inline(never)]
    pub(super) fn gen_suspend_async(&mut self, v: Value) -> R<()> {
        self.gen_suspend(v, false)?;
        self.ag_yield = true;
        Ok(())
    }

    /// `yield v`: save the running frame into the generator being run and pop it. `raw` says that `v`, which
    /// is off the stack already, is an iterator result (`yield*` passes its delegate's through).
    #[inline(never)]
    pub(super) fn gen_suspend(&mut self, v: Value, raw: bool) -> R<()> {
        self.room_to_save(v);
        let values = self.stack.len() - self.frames.last().expect("a frame is running").ret_sp;
        self.heap.check_real((values * size_of::<Value>()) as u64)?;
        let g = *self.gen_stack.last().expect("a generator is running");
        let f = self.frames.last().expect("a frame is running");
        let Value::Object(fo) = f.callee else {
            unreachable!("a closure")
        };
        let Class::Function { code, .. } = self.heap.class(fo) else {
            unreachable!("a closure")
        };
        let state = GenState {
            phase: GenPhase::Suspended,
            code: *code,
            pc: f.pc as u32,
            env: f.env,
            this: f.this,
            callee: f.callee,
            handlers: self.saved_handlers(f),
            stack: self.stack[f.ret_sp..].to_vec(),
            ag: None,
        };
        let (ret_sp, handlers) = (f.ret_sp, f.handlers);
        self.heap.gen_put(g, state)?;
        self.handlers.truncate(handlers);
        self.frames.pop();
        self.stack.truncate(ret_sp);
        self.gen_yielded = Some(raw);
        Ok(())
    }

    /// The open handlers of `f`, the frame on top, as a generator keeps them.
    fn saved_handlers(&self, f: &Frame) -> Vec<(u32, u32, Option<Handle<Obj>>)> {
        self.handlers[f.handlers..]
            .iter()
            .map(|h| (h.pc, h.sp - f.ret_sp as u32, h.env))
            .collect()
    }

    /// Mark a generator finished and drop what it held.
    pub(super) fn gen_finish(&mut self, g: Handle<Obj>) {
        let mut done = GenState::running();
        done.phase = GenPhase::Done;
        // Dropping the saved stack only gives bytes back, which cannot fail.
        let _ = self.heap.gen_put(g, done);
    }

    /// The result of resuming a generator that has finished.
    fn gen_finished(&mut self, mode: u8, v: Value) -> R<Value> {
        match mode {
            0 => self.iter_result(Value::Undefined, true),
            1 => Err(Ex::Throw(v)),
            _ => self.iter_result(v, true),
        }
    }

    /// `m.call(it, ...args)` where `m` is a method of an iterator: when it is the intrinsic generator
    /// `next`, `return` or `throw`, resume the generator directly. That skips the call machinery
    /// (`call_value`, then `call_at`, then the native), which is a third of the native stack each
    /// nesting of generators would otherwise use. The result is the same, errors included:
    /// `gen_resume` is what the native runs. `inline` is for the ops of the interpreter loop that
    /// `gen_deliver` knows how to finish: the generator is not run here but asked for with
    /// `Ex::Switch`, and the op must leave its operands on the stack.
    pub(crate) fn call_iter_method(&mut self, m: Value, it: Value, args: &[Value], inline: bool) -> R<Value> {
        if let Value::Object(h) = m {
            if let Class::Native(i) = self.heap.class(h) {
                let f = self.natives[*i as usize].f;
                let mode = if std::ptr::fn_addr_eq(f, gen_next as NativeFn) {
                    Some(0)
                } else if std::ptr::fn_addr_eq(f, gen_throw as NativeFn) {
                    Some(1)
                } else if std::ptr::fn_addr_eq(f, gen_return as NativeFn) {
                    Some(2)
                } else {
                    None
                };
                if let Some(mode) = mode {
                    let v = args.first().copied().unwrap_or(Value::Undefined);
                    let sp = inline.then_some(self.stack.len());
                    return self.gen_resume(it, mode, v, sp);
                }
            }
        }
        self.call_value(m, it, args)
    }

    /// `next` (`mode` 0), `throw` (1) or `return` (2) on a generator. With `sp`, a body that has to
    /// run is asked for with `Ex::Switch`, its frame to start at that stack index; without, it runs
    /// in a nested loop.
    pub(super) fn gen_resume(&mut self, this: Value, mode: u8, v: Value, sp: Option<usize>) -> R<Value> {
        let g = match this {
            // An async generator is not a generator for these methods: its own `next` answers
            // with promises.
            Value::Object(g) if self.heap.gen_phase(g).is_some() && self.heap.ag(g).is_none() => g,
            _ => {
                let what = self.describe(this);
                return Err(self.type_error(&format!("{what} is not a generator object")));
            }
        };
        match self.heap.gen_phase(g).expect("a generator") {
            GenPhase::Running => return Err(self.type_error("generator is already running")),
            GenPhase::Done => return self.gen_finished(mode, v),
            GenPhase::Start if mode != 0 => {
                self.gen_finish(g);
                return self.gen_finished(mode, v);
            }
            _ => {}
        }
        match sp {
            Some(sp) => {
                self.switch = Switch::Resume { g, mode, v, sp };
                Err(Ex::Switch)
            }
            None => self.gen_resume_nested(g, mode, v),
        }
    }

    /// Run a generator in a nested loop and give its iterator result.
    pub(super) fn gen_resume_nested(&mut self, g: Handle<Obj>, mode: u8, v: Value) -> R<Value> {
        match self.gen_run(g, mode, v)? {
            (val, Some(true)) => Ok(val),
            (val, yielded) => self.with_root(val, |vm| vm.iter_result(val, yielded.is_none())),
        }
    }

    /// Put the frame of a suspended or not yet started generator (or async function) back on the
    /// stacks, handing it `v` as `mode` says. A collection can run first. On failure nothing has changed.
    fn gen_push(&mut self, g: Handle<Obj>, mode: u8, v: Value, kind: u8) -> R<()> {
        let (n, open) = self.heap.gen_saved(g);
        self.room_to_resume(g, v, n + 2, open);
        let st = self.heap.gen_take(g);
        // Copying the saved stack back costs what saving it did, and so does copying the handlers.
        let fuel = Budget::copy_fuel(n as u64) + Budget::copy_fuel(open as u64);
        let paid = self.heap.budget.charge(fuel).map_err(Ex::from);
        let room = paid.and_then(|()| self.stack_room(n + 2));
        if let Err(e) = room.and_then(|()| self.handler_room(open)) {
            if self.heap.gen_put(g, st).is_err() {
                // There is no fuel to put it back either.
                self.gen_finish(g);
            }
            return Err(e);
        }
        let f_idx = self.stack.len();
        self.stack.extend_from_slice(&st.stack);
        if st.phase == GenPhase::Suspended {
            // The resumed `yield` finds the received value and how it was received.
            self.stack.push(v);
            self.stack.push(Value::Number(mode as f64));
        }
        let handlers = self.handlers.len();
        self.handlers.extend(st.handlers.iter().map(|&(pc, sp, env)| Handler {
            pc,
            sp: sp + f_idx as u32,
            env,
        }));
        self.frames.push(Frame {
            code: self.heap.units.code(st.code).clone(),
            pc: st.pc as usize,
            base: f_idx + 2,
            ret_sp: f_idx,
            env: st.env,
            this: st.this,
            callee: st.callee,
            handlers,
            kind,
            #[cfg(feature = "spike")]
            reg: None,
        });
        self.gen_stack.push(g);
        Ok(())
    }

    /// Run a suspended or not yet started generator (or async function) body in a nested loop until
    /// it yields, an `await` suspends it, or it finishes. `Some(raw)` says it yielded; `None` that it
    /// returned the value. A body that throws, and one that returns, is marked finished.
    pub(super) fn gen_run(&mut self, g: Handle<Obj>, mode: u8, v: Value) -> R<(Value, Option<bool>)> {
        if !self.may_call() || self.frames.len() >= MAX_FRAMES {
            return Err(self.range_error("Maximum call stack size exceeded"));
        }
        let f_idx = self.stack.len();
        let frames_before = self.frames.len();
        self.gen_push(g, mode, v, 0)?;
        self.native_depth += 1;
        self.native_stack += stack::NATIVE_CALL;
        let r = self.run_loop(frames_before + 1);
        self.native_depth -= 1;
        self.native_stack -= stack::NATIVE_CALL;
        if r.is_err() {
            // First the frames a trap left above the body's, with their entries of `gen_stack`.
            self.truncate_frames(frames_before);
            self.stack.truncate(f_idx);
        }
        self.gen_stack.pop();
        let yielded = self.gen_yielded.take();
        if yielded.is_none() {
            self.gen_finish(g);
        }
        Ok((r?, yielded))
    }

    // ---- generators on the frame stack of the loop that resumes them ------------------

    /// `Switch::Resume`: push the generator's frame over the one that asked, which keeps its
    /// operands below `sp`.
    pub(super) fn gen_resume_inline(&mut self, g: Handle<Obj>, mode: u8, v: Value, sp: usize) -> R<()> {
        if self.frames.len() >= MAX_FRAMES {
            if self.closing_for_throw() {
                return Ok(());
            }
            return Err(self.range_error("Maximum call stack size exceeded"));
        }
        self.stack.truncate(sp);
        self.gen_push(g, mode, v, FK_GEN)
    }

    /// A `Yield` in a frame that runs inline: a generator's `yield` or an async function's `await`.
    #[inline(never)]
    pub(super) fn inline_suspend(&mut self, v: Value) -> R<()> {
        if self.frames.last().expect("a frame").kind & FK_GEN_BIT != 0 {
            self.gen_inline_yield(v, false)
        } else {
            self.async_inline_await(v)
        }
    }

    /// The running inline generator yields `v` (an iterator result already when `raw`): save its
    /// frame and hand the value to the frame below.
    pub(super) fn gen_inline_yield(&mut self, v: Value, raw: bool) -> R<()> {
        self.gen_inline_suspend(v, raw)?;
        self.gen_deliver(v, raw, false)
    }

    fn gen_inline_suspend(&mut self, v: Value, raw: bool) -> R<()> {
        self.gen_suspend(v, raw)?;
        // The value goes to the frame below, not to a `gen_run`.
        self.gen_yielded = None;
        self.gen_stack.pop();
        Ok(())
    }

    /// The body of the running inline generator returned `v`.
    pub(super) fn gen_inline_done(&mut self, v: Value) -> R<()> {
        let f = self.frames.pop().expect("a frame");
        self.handlers.truncate(f.handlers);
        self.stack.truncate(f.ret_sp);
        let g = self.gen_stack.pop().expect("a generator is running");
        self.gen_finish(g);
        self.gen_deliver(v, false, true)
    }

    /// The body of an inline generator threw (its frame is popped and the stack is back where it
    /// was). True when the exception ends here (`closing_for_throw`).
    pub(super) fn gen_inline_threw(&mut self) -> bool {
        let g = self.gen_stack.pop().expect("a generator is running");
        self.gen_finish(g);
        self.closing_for_throw()
    }

    /// Whether the frame on top is closing an iterator because an exception is on its way: that one,
    /// which the op after this one throws again, outranks any error the close makes.
    fn closing_for_throw(&self) -> bool {
        matches!(self.waiting_op(), Op::IterCloseThrow | Op::DAbort(..))
    }

    /// The op the frame on top stopped at when it resumed a generator.
    fn waiting_op(&self) -> Op {
        let f = self.frames.last().expect("a frame");
        #[cfg(feature = "spike")]
        if f.reg.is_some() {
            // Register code only resumes a generator with a call.
            return Op::Call(0);
        }
        f.code.ops[f.pc - 1]
    }

    /// Finish the op that resumed an inline generator with what the generator gave: `v`, which is
    /// an iterator result already when `raw`, or else goes into one with `done`. The generator's
    /// frame is gone and the frame that asked is on top, its pc just past the op and its stack as
    /// the op left it. An error is thrown from that frame.
    ///
    /// A `yield*` that gets a result that is not done yields it to its own caller, and so on down
    /// a chain of delegations. That is the loop here: a level costs the read of `done` (charged)
    /// and the saving of its frame, as it did when each level ran in a loop of its own.
    fn gen_deliver(&mut self, v: Value, raw: bool, done: bool) -> R<()> {
        let r = if raw {
            v
        } else {
            self.with_root(v, |vm| vm.iter_result(v, done))?
        };
        loop {
            match self.waiting_op() {
                Op::IterNext(t) => match self.iter_result_value(r)? {
                    Some(v) => self.stack.push(v),
                    None => self.frames.last_mut().expect("a frame").pc = t as usize,
                },
                Op::YieldStar(t) => match self.star_result(r)? {
                    YStar::Continue => {}
                    YStar::Jump => self.frames.last_mut().expect("a frame").pc = t as usize,
                    YStar::Yield(_) => {
                        // The op runs again when this generator is resumed.
                        let f = self.frames.last_mut().expect("a frame");
                        f.pc -= 1;
                        if f.kind & FK_GEN_BIT != 0 {
                            self.gen_inline_suspend(r, true)?;
                            continue;
                        }
                        // The body of a `gen_run`: only the op itself can leave that loop.
                        self.stack.push(r);
                        self.stack.push(Value::Number(MODE_YIELD_RESULT as f64));
                    }
                },
                Op::DStep(_, _, dn) => {
                    let v = self.iter_result_value(r)?;
                    let v = self.d_stepped(dn, v);
                    self.stack.push(v);
                }
                // These two take every value: the op runs again until there are no more.
                Op::DRest(_, _, dn) => {
                    let v = self.iter_result_value(r)?;
                    self.d_rest_stepped(dn, v)?;
                    self.frames.last_mut().expect("a frame").pc -= 1;
                }
                Op::ArraySpread => {
                    let v = self.iter_result_value(r)?;
                    if self.array_spread_stepped(v)? {
                        self.frames.last_mut().expect("a frame").pc -= 1;
                    }
                }
                // Closing an iterator only needs an object back, and `r` is one.
                Op::IterClose(_) | Op::IterCloseThrow | Op::DClose(..) | Op::DAbort(..) => {}
                // A call of `next`, `return` or `throw`: the result is the value of the call.
                _ => {
                    let sp = self.stack.len();
                    self.deliver(sp, r);
                }
            }
            return Ok(());
        }
    }

    /// The `YieldStar` op, with the pc saved. A result goes to the caller of `run_loop` when the body
    /// runs in a nested loop. Without one, the loop goes on at the saved pc, which this has moved to
    /// `to` when the delegate finished with a `return`. (All of it is out of line, the choice of what
    /// comes next too: with that in the arm, `run_loop` allocates its registers worse.)
    #[inline(never)]
    pub(super) fn yield_star(&mut self, to: u32) -> R<Option<Value>> {
        match self.star_step()? {
            YStar::Continue => Ok(None),
            YStar::Jump => {
                self.frames.last_mut().expect("a frame").pc = to as usize;
                Ok(None)
            }
            YStar::Yield(r) => {
                // Resume at this op again, with the next received value.
                self.frames.last_mut().expect("a frame").pc -= 1;
                self.gen_suspend(r, true)?;
                Ok(Some(r))
            }
        }
    }

    /// `yield*` with `[iterator, next, received, mode]` on the stack: pass the received value (or
    /// the throw, or the return) on to the delegate and see what it makes of it.
    fn star_step(&mut self) -> R<YStar> {
        let n = self.stack.len();
        let (it, next, received, mode) = (
            self.stack[n - 4],
            self.stack[n - 3],
            self.stack[n - 2],
            self.stack[n - 1],
        );
        let mode = match mode {
            Value::Number(m) => m as u8,
            _ => 0,
        };
        let result = match mode {
            0 => self.call_iter_method(next, it, &[received], true)?,
            1 => {
                let m = self.get_value(it, Key::Atom(self.atoms.throw))?;
                if matches!(m, Value::Undefined | Value::Null) {
                    // The delegate cannot take a throw: close it, then complain.
                    self.iterator_close(it)?;
                    return Err(self.type_error("iterator does not have a throw method"));
                }
                self.call_iter_method(m, it, &[received], true)?
            }
            MODE_YIELD_RESULT => {
                self.stack.truncate(n - 2);
                return Ok(YStar::Yield(received));
            }
            _ => {
                let m = self.get_value(it, Key::Atom(self.atoms.ret))?;
                if matches!(m, Value::Undefined | Value::Null) {
                    self.stack.truncate(n - 4);
                    self.stack.push(received);
                    return Ok(YStar::Jump);
                }
                self.call_iter_method(m, it, &[received], true)?
            }
        };
        let step = self.star_result(result)?;
        if matches!(step, YStar::Yield(_)) && self.frames.last().expect("a frame").kind & FK_GEN_BIT != 0 {
            self.switch = Switch::StarYield(result);
            return Err(Ex::Switch);
        }
        Ok(step)
    }

    /// What `yield*` makes of its delegate's `result`, with `[iterator, next, received, mode]` on the
    /// stack. When it is done they go and its value takes their place; when it is not, `iterator`
    /// and `next` stay for the next step.
    fn star_result(&mut self, result: Value) -> R<YStar> {
        let n = self.stack.len();
        let Value::Object(ro) = result else {
            let what = self.describe(result);
            return Err(self.type_error(&format!("iterator result {what} is not an object")));
        };
        let done = self.with_root(result, |vm| {
            let d = vm.get_obj(ro, Key::Atom(vm.atoms.done), result)?;
            Ok(vm.to_boolean(d))
        })?;
        if !done {
            self.stack.truncate(n - 2);
            return Ok(YStar::Yield(result));
        }
        let value = self.with_root(result, |vm| vm.get_obj(ro, Key::Atom(vm.atoms.value), result))?;
        let is_return = matches!(self.stack[n - 1], Value::Number(m) if m == 2.0);
        self.stack.truncate(n - 4);
        self.stack.push(value);
        Ok(if is_return { YStar::Jump } else { YStar::Continue })
    }
}

fn gen_next(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    vm.gen_resume(this, 0, v, Some(args.base - 2))
}

fn gen_return(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    vm.gen_resume(this, 2, v, Some(args.base - 2))
}

fn gen_throw(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    vm.gen_resume(this, 1, v, Some(args.base - 2))
}
