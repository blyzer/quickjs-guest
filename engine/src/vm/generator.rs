//! Generators.
//!
//! A generator's body is an ordinary frame. `GenStart`, the first op of its body (after the
//! parameters are bound), copies the frame and its slice of the operand stack into a heap object
//! and returns that object to the caller. `yield` does the same again and hands the yielded value
//! to whoever resumed the generator; `next`, `return` and `throw` copy the slice back, push the
//! frame and run it in a nested interpreter loop until it yields or finishes.
//!
//! Because the saved state is plain heap data (a code index, a pc, values, scopes), a generator
//! costs memory in the cost model in proportion to the stack it holds, is collected like any
//! object, and is part of a heap snapshot.

use super::realm::HIDDEN;
use super::{Argv, Ex, Frame, Handler, Key, NativeFn, Vm, MAX_FRAMES, R};
use crate::arena::Handle;
use crate::budget::Budget;
use crate::shape::PropFlags;
use crate::stack;
use crate::value::{Class, GenPhase, GenState, Obj, Value};

const CONFIG: PropFlags = PropFlags(PropFlags::CONFIGURABLE);
pub(super) const GEN_CONFIG: PropFlags = CONFIG;

/// What `yield*` decided.
pub(super) enum YStar {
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
                    let c = &self.codes[*code as usize];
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
        // The prototype is read before anything is saved: it is an own data property of the
        // closure, so no user code runs.
        let proto = match self.get_value(callee, Key::Atom(self.atoms.prototype))? {
            Value::Object(p) => p,
            _ if self.codes[code as usize].is_async && self.codes[code as usize].is_generator => {
                self.realm.async_generator_proto
            }
            _ => self.realm.generator_proto,
        };
        let f = self.frames.last().expect("a frame is running");
        let state = GenState {
            phase: GenPhase::Start,
            code,
            pc: f.pc as u32,
            env: f.env,
            this: f.this,
            callee: f.callee,
            handlers: f
                .handlers
                .iter()
                .map(|h| (h.pc, (h.sp - f.ret_sp) as u32, h.env))
                .collect(),
            stack: self.stack[ret_sp..].to_vec(),
            ag: None,
        };
        self.heap.budget.charge(Budget::copy_fuel(state.stack.len() as u64))?;
        let g = self
            .heap
            .new_object_of(Some(proto), Class::Generator(Box::new(state)))?;
        self.frames.pop();
        self.stack.truncate(ret_sp);
        Ok((Value::Object(g), ret_sp))
    }

    /// `yield`: save the running frame into the generator being run and pop it. `raw` says the
    /// value handed back is already an iterator result (`yield*` passes its delegate's through).
    /// `yield` in an async generator: `gen_suspend`, and tell the driver this suspension is a
    /// `yield` and not an `await`.
    #[inline(never)]
    pub(super) fn gen_suspend_async(&mut self) -> R<()> {
        self.gen_suspend(false)?;
        self.ag_yield = true;
        Ok(())
    }

    pub(super) fn gen_suspend(&mut self, raw: bool) -> R<()> {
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
            handlers: f
                .handlers
                .iter()
                .map(|h| (h.pc, (h.sp - f.ret_sp) as u32, h.env))
                .collect(),
            stack: self.stack[f.ret_sp..].to_vec(),
            ag: None,
        };
        let ret_sp = f.ret_sp;
        self.heap.gen_put(g, state)?;
        self.frames.pop();
        self.stack.truncate(ret_sp);
        self.gen_yielded = Some(raw);
        Ok(())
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
    /// `gen_resume` is what the native runs.
    pub(crate) fn call_iter_method(&mut self, m: Value, it: Value, args: &[Value]) -> R<Value> {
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
                    return self.gen_resume(it, mode, v);
                }
            }
        }
        self.call_value(m, it, args)
    }

    /// `next` (`mode` 0), `throw` (1) or `return` (2) on a generator.
    pub(super) fn gen_resume(&mut self, this: Value, mode: u8, v: Value) -> R<Value> {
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
        match self.gen_run(g, mode, v)? {
            (val, Some(raw)) => {
                if raw {
                    Ok(val)
                } else {
                    self.with_root(val, |vm| vm.iter_result(val, false))
                }
            }
            (val, None) => self.with_root(val, |vm| vm.iter_result(val, true)),
        }
    }

    /// Run a suspended or not yet started generator (or async function) body until it yields, an
    /// `await` suspends it, or it finishes. `Some(raw)` says it yielded; `None` that it returned
    /// the value. A body that throws, and one that returns, is marked finished.
    pub(super) fn gen_run(&mut self, g: Handle<Obj>, mode: u8, v: Value) -> R<(Value, Option<bool>)> {
        if !self.may_call() || self.frames.len() >= MAX_FRAMES {
            return Err(self.range_error("Maximum call stack size exceeded"));
        }
        let st = self.heap.gen_take(g);
        // Copying the saved stack back costs what saving it did.
        if let Err(t) = self.heap.budget.charge(Budget::copy_fuel(st.stack.len() as u64)) {
            let _ = self.heap.gen_put(g, st);
            return Err(t.into());
        }
        let f_idx = self.stack.len();
        self.stack.extend_from_slice(&st.stack);
        if st.phase == GenPhase::Suspended {
            // The resumed `yield` finds the received value and how it was received.
            self.stack.push(v);
            self.stack.push(Value::Number(mode as f64));
        }
        let frames_before = self.frames.len();
        self.frames.push(Frame {
            code: self.codes[st.code as usize].clone(),
            pc: st.pc as usize,
            base: f_idx + 2,
            ret_sp: f_idx,
            env: st.env,
            this: st.this,
            callee: st.callee,
            handlers: st
                .handlers
                .iter()
                .map(|&(pc, sp, env)| Handler {
                    pc,
                    sp: sp as usize + f_idx,
                    env,
                })
                .collect(),
            kind: 0,
            #[cfg(feature = "spike")]
            reg: None,
        });
        drop(st);
        self.gen_stack.push(g);
        self.native_depth += 1;
        self.native_stack += stack::NATIVE_CALL;
        let r = self.run_loop(frames_before + 1);
        self.native_depth -= 1;
        self.native_stack -= stack::NATIVE_CALL;
        self.gen_stack.pop();
        let yielded = self.gen_yielded.take();
        match r {
            Ok(val) => {
                if yielded.is_none() {
                    self.gen_finish(g);
                }
                Ok((val, yielded))
            }
            Err(e) => {
                self.truncate_frames(frames_before);
                self.stack.truncate(f_idx);
                self.gen_finish(g);
                Err(e)
            }
        }
    }

    /// `yield*` with `[iterator, next, received, mode]` on the stack: pass the received value (or
    /// the throw, or the return) on to the delegate and see what it makes of it.
    pub(super) fn yield_star(&mut self) -> R<YStar> {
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
            0 => self.call_iter_method(next, it, &[received])?,
            1 => {
                let m = self.get_value(it, Key::Atom(self.atoms.throw))?;
                if matches!(m, Value::Undefined | Value::Null) {
                    // The delegate cannot take a throw: close it, then complain.
                    self.iterator_close(it)?;
                    return Err(self.type_error("iterator does not have a throw method"));
                }
                self.call_iter_method(m, it, &[received])?
            }
            _ => {
                let m = self.get_value(it, Key::Atom(self.atoms.ret))?;
                if matches!(m, Value::Undefined | Value::Null) {
                    self.stack.truncate(n - 4);
                    self.stack.push(received);
                    return Ok(YStar::Jump);
                }
                self.call_iter_method(m, it, &[received])?
            }
        };
        let Value::Object(ro) = result else {
            let what = self.describe(result);
            return Err(self.type_error(&format!("iterator result {what} is not an object")));
        };
        let done = self.with_root(result, |vm| {
            let d = vm.get_obj(ro, Key::Atom(vm.atoms.done), result)?;
            Ok(vm.to_boolean(d))
        })?;
        if done {
            let value = self.with_root(result, |vm| vm.get_obj(ro, Key::Atom(vm.atoms.value), result))?;
            self.stack.truncate(n - 4);
            self.stack.push(value);
            return Ok(if mode == 2 { YStar::Jump } else { YStar::Continue });
        }
        self.stack.truncate(n - 2);
        Ok(YStar::Yield(result))
    }
}

fn gen_next(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    vm.gen_resume(this, 0, v)
}

fn gen_return(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    vm.gen_resume(this, 2, v)
}

fn gen_throw(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    vm.gen_resume(this, 1, v)
}
