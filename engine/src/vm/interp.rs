//! The interpreter loop. A script-to-script call pushes a [`Frame`] and
//! continues in the same loop, so call depth is a counter, not native stack.

use super::array::MADE_BYTES;
use super::binops::cmp_num;
use super::code::*;
use super::desc::Desc;
use super::ops::{js_pow, js_rem, to_int32, to_uint32, Hint};
use super::units::{Unit, LONG_TEXT, TEMPLATE_BYTES};
use super::{
    fk_construct, Argv, Ex, Frame, Handler, Key, Switch, Vm, FK_ASYNC_BIT, FK_GEN_BIT, FK_INLINE, FK_NEW, MAX_FRAMES, R,
};
use crate::arena::Handle;
use crate::atom::Atom;
use crate::budget::{Budget, Trap};
use crate::chars::Chars;
use crate::chars::DetSet;
use crate::heap::list_fuel;
use crate::shape::PropFlags;
use crate::stack;
use crate::value::{exact, list, Class, Obj, Value, OBJ_BASE, SLOT_BYTES, STR_BASE};
use std::rc::Rc;

#[cfg(feature = "spike")]
#[path = "reg/mod.rs"]
pub mod reg;

/// The most arguments a call takes from a list: a spread, `apply`, `Reflect.apply` and `Reflect.construct`.
const MAX_ARGS: usize = 65_536;
/// A function with so many local variables pays for making them.
pub(super) const MANY_LOCALS: u32 = 64;
/// From so many arguments on, the arrays that a call makes of them ask for room first.
const MANY_ARGS: usize = 32;
/// A variable access that passes fewer scopes pays nothing for them, and one fuel for two from there on:
/// each can be far away in memory.
const FREE_HOPS: u16 = 8;
/// Values the stack holds without counting as memory: more than calls nested as deep as they may be need
/// when the functions are small.
pub(super) const STACK_UNCOUNTED: usize = 16_384;
/// Variables of a scope from which on it asks for room first.
const LARGE_SCOPE: u16 = 64;
/// A value on the stack, and again in a list: the collector's list of roots, or the copy a built-in makes
/// of its arguments.
const STACK_VALUE_BYTES: u64 = 32;
/// Open `try` handlers that do not count as memory: a few for each of the calls that may be nested.
pub(super) const HANDLERS_UNCOUNTED: usize = 4096;
/// An open handler, 20 bytes, and its scope in the collector's list of roots.
const OPEN_HANDLER_BYTES: u64 = 40;
/// Bytes of a name in the set of the names that `for (k in o)` has met.
const SEEN_BYTES: u64 = 16;
/// A `for-in` asks for the room of this many names at once, and what one takes at most besides its text: the name, its string,
/// and its places in the lists.
const NAME_TURNS: usize = 64;
const NAME_BYTES: u64 = 256;

/// What a stack with room for `n` values counts for.
fn stack_bytes(n: usize) -> u64 {
    if n <= STACK_UNCOUNTED {
        0
    } else {
        n as u64 * STACK_VALUE_BYTES
    }
}

/// What room for `n` open handlers counts for.
fn handler_bytes(n: usize) -> u64 {
    if n <= HANDLERS_UNCOUNTED {
        0
    } else {
        n as u64 * OPEN_HANDLER_BYTES
    }
}

/// What room for so many operands and open handlers counts for.
pub(super) fn room_bytes(stack: usize, handlers: usize) -> u64 {
    stack_bytes(stack) + handler_bytes(handlers)
}

/// What the `finally` with this table does for a pending jump. Apart from the loop, whose code is sensitive to its size.
#[inline(never)]
fn fin_action(code: &Code, table: u32, kind: u32) -> FinAction {
    let actions = &code.fin_tables[table as usize];
    match actions.binary_search_by_key(&kind, |a| a.kind) {
        Ok(i) => actions[i],
        Err(_) => FinAction {
            kind,
            leave: 0,
            drop: 0,
            envs: 0,
            goto: GOTO_RETURN,
            keep: false,
        },
    }
}

/// The end of a run whose code is wrong. Apart, so that nothing is made ready for its text before each `pop`.
#[cold]
#[inline(never)]
fn no_operand() -> ! {
    panic!("the operand stack is not empty")
}

/// Both operands of a binary operator, if they are numbers.
#[inline(always)]
fn two_numbers(stack: &[Value]) -> Option<(f64, f64)> {
    match stack {
        [.., Value::Number(x), Value::Number(y)] => Some((*x, *y)),
        _ => None,
    }
}

/// `x op y` for a specialised arithmetic operator.
#[inline(always)]
fn arith(bk: Bk, x: f64, y: f64) -> f64 {
    match bk {
        Bk::Add => x + y,
        Bk::Sub => x - y,
        Bk::Mul => x * y,
        Bk::Div => x / y,
        _ => js_rem(x, y),
    }
}

impl Vm {
    // ---- entry points -----------------------------------------------------------

    /// Run the text of `unit`, which `with_loaded` keeps: a program, or eval code in the scope `env`.
    pub(super) fn run_unit(&mut self, unit: Handle<Unit>, env: Option<Handle<Obj>>) -> R<Value> {
        let code = self.heap.units.code(self.heap.units.place(unit, 0)).clone();
        let base = self.stack.len();
        #[cfg(feature = "spike")]
        let reg = code.reg.clone();
        #[cfg(feature = "spike")]
        let nlocals = reg.as_ref().map_or(code.nlocals, |r| r.nregs) as usize;
        #[cfg(not(feature = "spike"))]
        let nlocals = code.nlocals as usize;
        self.stack_room_beside(env.map_or(Value::Undefined, Value::Object), nlocals)?;
        self.stack.resize(base + nlocals, Value::Undefined);
        let frames_before = self.frames.len();
        self.frames.push(Frame {
            code,
            pc: 0,
            base,
            ret_sp: base,
            env,
            this: Value::Object(self.global),
            callee: Value::Undefined,
            handlers: self.handlers.len(),
            kind: 0,
            #[cfg(feature = "spike")]
            reg,
        });
        let entry = self.frames.len();
        let r = self.run_loop(entry);
        if r.is_err() {
            self.truncate_frames(frames_before);
            self.stack.truncate(base);
        }
        r
    }

    /// Call `f` with `this` and `args` from native code. All of them are roots until it returns, so the
    /// caller may go on with each: a script function can give its parameters other values, and a bound
    /// function puts its own target and `this` in their slots.
    pub fn call_value(&mut self, f: Value, this: Value, args: &[Value]) -> R<Value> {
        let keep = self.temp_roots.len();
        self.temp_roots.push(f);
        self.temp_roots.push(this);
        self.temp_roots.extend_from_slice(args);
        let r = self.call_held(f, this, args);
        self.temp_roots.truncate(keep);
        r
    }

    /// `call_value` for values the caller holds roots of, or does not go on with. For argument lists that can
    /// be long, which would take their room once more.
    pub(super) fn call_held(&mut self, f: Value, this: Value, args: &[Value]) -> R<Value> {
        if !self.may_call() {
            return Err(self.range_error("Maximum call stack size exceeded"));
        }
        let f_idx = self.stack.len();
        self.stack.push(f);
        self.stack.push(this);
        self.stack.extend_from_slice(args);
        self.call_pushed(f_idx, args.len(), None)
    }

    /// `call_value` and its like, with the callee, `this` and the arguments on the stack from `f_idx`.
    #[inline(always)]
    fn call_pushed(&mut self, f_idx: usize, argc: usize, construct: Option<Value>) -> R<Value> {
        if self.heap.budget.is_tight() {
            self.room_to_call(f_idx);
        }
        self.native_depth += 1;
        self.native_stack += stack::NATIVE_CALL;
        // What `call_at` does with a script function, which most callbacks are.
        let script = match self.stack[f_idx] {
            Value::Object(h) => match self.heap.class(h) {
                Class::Function { code, env } => Some((*code, *env)),
                _ => None,
            },
            _ => None,
        };
        let r = match script {
            Some((code, env)) => self.run_function(f_idx, argc, code, env, construct.is_some()),
            None => self.call_nested(f_idx, argc, construct),
        };
        self.native_depth -= 1;
        self.native_stack -= stack::NATIVE_CALL;
        self.stack.truncate(f_idx);
        r
    }

    /// Native code that calls a function in a loop leaves garbage on every turn. A script would collect it, but a callback
    /// that is native as well, or the `next` of a built-in iterator, never gets to the interpreter.
    #[cold]
    #[inline(never)]
    fn room_to_call(&mut self, f_idx: usize) {
        if !self.lacks_last_room(MADE_BYTES) && !self.heap.is_stressed() {
            return;
        }
        let is_script =
            matches!(self.stack[f_idx], Value::Object(h) if matches!(self.heap.class(h), Class::Function { .. }));
        if !is_script {
            self.collect_for(MADE_BYTES);
        }
    }

    /// `new f(...args)` from native code. `f` and the arguments are roots until it returns, as in
    /// `call_value`.
    pub fn construct_value(&mut self, f: Value, args: &[Value]) -> R<Value> {
        let keep = self.temp_roots.len();
        self.temp_roots.push(f);
        self.temp_roots.extend_from_slice(args);
        let r = self.construct_with(f, args, Value::Undefined);
        self.temp_roots.truncate(keep);
        r
    }

    /// `Reflect.construct(f, args, nt)`: `new f(...args)` with `new.target` set to `nt`, or to `f` when that
    /// is undefined. The caller holds roots of `f` and the arguments, or does not go on with them.
    pub(super) fn construct_with(&mut self, f: Value, args: &[Value], nt: Value) -> R<Value> {
        if !self.may_call() {
            return Err(self.range_error("Maximum call stack size exceeded"));
        }
        let f_idx = self.stack.len();
        self.stack.push(f);
        self.stack.push(Value::Undefined);
        self.stack.extend_from_slice(args);
        self.construct_pushed(f_idx, nt)
    }

    /// `construct_with` with the constructor and the arguments on the stack from `f_idx`, and room for
    /// `this` between them. The new target is a root until it returns: a native constructor takes it out of
    /// `pending_nt` and can run script before it reads its `prototype`.
    fn construct_pushed(&mut self, f_idx: usize, nt: Value) -> R<Value> {
        let keep = self.temp_roots.len();
        self.temp_roots.push(nt);
        let r = self.construct_held(f_idx, nt);
        self.temp_roots.truncate(keep);
        r
    }

    fn construct_held(&mut self, f_idx: usize, nt: Value) -> R<Value> {
        let f = self.stack[f_idx];
        let made = self
            .unbound_new_target(f, nt)
            .and_then(|nt| Ok((nt, self.new_this_for(f, nt)?)));
        let (nt, this) = match made {
            Ok(made) => made,
            Err(e) => {
                self.stack.truncate(f_idx);
                return Err(e);
            }
        };
        self.stack[f_idx + 1] = this;
        self.pending_nt = nt;
        let r = self.call_pushed(f_idx, self.stack.len() - f_idx - 2, Some(this));
        self.pending_nt = Value::Undefined;
        r
    }

    /// `f.apply(this, list)`: a call with the elements of an array-like for arguments. They go straight
    /// onto the stack, where they are roots while the getters of the later ones run and count as memory.
    pub(super) fn call_list(&mut self, f: Value, this: Value, list: Value) -> R<Value> {
        let f_idx = self.push_list(f, this, list)?;
        self.call_pushed(f_idx, self.stack.len() - f_idx - 2, None)
    }

    /// `Reflect.construct(f, list, nt)`.
    pub(super) fn construct_list(&mut self, f: Value, list: Value, nt: Value) -> R<Value> {
        let f_idx = self.push_list(f, Value::Undefined, list)?;
        self.construct_pushed(f_idx, nt)
    }

    /// Put `f`, `this` and the elements of `list` (`CreateListFromArrayLike`) on the stack, and give the
    /// place of `f`. On an error the stack is as it was.
    fn push_list(&mut self, f: Value, this: Value, list: Value) -> R<usize> {
        let f_idx = self.stack.len();
        self.stack.push(f);
        self.stack.push(this);
        let r = self.push_elements(list).and_then(|()| {
            if self.may_call() {
                Ok(f_idx)
            } else {
                Err(self.range_error("Maximum call stack size exceeded"))
            }
        });
        if r.is_err() {
            self.stack.truncate(f_idx);
        }
        r
    }

    fn push_elements(&mut self, list: Value) -> R<()> {
        let Value::Object(h) = list else {
            return Err(self.type_error("CreateListFromArrayLike called on non-object"));
        };
        let len = self.get_obj(h, Key::Atom(self.atoms.length), list)?;
        let n = self.to_number(len)?;
        let n = if n.is_nan() || n < 0.0 { 0.0 } else { n.trunc() };
        if n > MAX_ARGS as f64 {
            return Err(self.range_error("too many arguments in function call"));
        }
        self.stack_room_beside(list, n as usize)?;
        for i in 0..n as u32 {
            self.heap.budget.charge(1)?;
            let x = self.get_obj(h, Key::Index(i), list)?;
            self.stack.push(x);
        }
        Ok(())
    }

    /// The new target `[[Construct]]` of `f` passes on: a bound function that is its own new target
    /// stands for the function it is bound to.
    fn unbound_new_target(&mut self, f: Value, mut nt: Value) -> R<Value> {
        let Value::Object(mut h) = f else { return Ok(nt) };
        while let Class::Bound { target, .. } = self.heap.class(h) {
            let target = *target;
            self.heap.budget.charge(1)?;
            if matches!(nt, Value::Object(n) if n == h) {
                nt = Value::Object(target);
            }
            h = target;
        }
        Ok(nt)
    }

    /// Call or construct a proxy: the trap gets the arguments as an array, so they are copied off
    /// the stack first. Out of line, because `call_at` is on the path of every call.
    #[inline(never)]
    fn call_proxy(
        &mut self,
        h: Handle<Obj>,
        callee: Value,
        f_idx: usize,
        argc: usize,
        construct: Option<Value>,
    ) -> R<Value> {
        let Class::Proxy { call, ctor, .. } = self.heap.class(h) else {
            return Err(self.not_callable(callee));
        };
        let (call, ctor) = (*call, *ctor);
        let this = self.stack[f_idx + 1];
        self.room_for_args(argc)?;
        let args: Vec<Value> = self.stack[f_idx + 2..f_idx + 2 + argc].to_vec();
        match construct {
            None if call => self.proxy_call(h, this, &args),
            Some(_) if ctor => {
                let nt = match std::mem::replace(&mut self.pending_nt, Value::Undefined) {
                    Value::Undefined => callee,
                    t => t,
                };
                self.proxy_construct(h, &args, nt)
            }
            _ => Err(self.not_callable(callee)),
        }
    }

    /// Run the call whose callee is at `f_idx` to completion, from native code: what the interpreter
    /// loop would do on its frame stack (`Ex::Switch`) runs in a nested loop here.
    fn call_nested(&mut self, f_idx: usize, argc: usize, construct: Option<Value>) -> R<Value> {
        match self.call_at(f_idx, argc, construct) {
            Err(Ex::Switch) => self.switch_nested(),
            r => r,
        }
    }

    #[inline(never)]
    fn switch_nested(&mut self) -> R<Value> {
        match std::mem::replace(&mut self.switch, Switch::None) {
            Switch::Call { f_idx, argc, construct } => {
                let Value::Object(h) = self.stack[f_idx] else {
                    unreachable!("a script function")
                };
                let Class::Function { code, env } = self.heap.class(h) else {
                    unreachable!("a script function")
                };
                let (code, env) = (*code, *env);
                self.run_function(f_idx, argc, code, env, construct)
            }
            Switch::Resume { g, mode, v, .. } => self.gen_resume_nested(g, mode, v),
            _ => unreachable!("a call only asks for a call or a resume"),
        }
    }

    /// Run a script function, whose callee slot is `f_idx`, in a nested interpreter loop.
    fn run_function(
        &mut self,
        f_idx: usize,
        argc: usize,
        code: u32,
        env: Option<Handle<Obj>>,
        construct: bool,
    ) -> R<Value> {
        let frames_before = self.frames.len();
        if construct {
            self.push_frame_full(f_idx, argc, code, env, true)?;
        } else {
            self.push_frame(f_idx, argc, code, env)?;
        }
        let entry = self.frames.len();
        let r = self.run_loop(entry);
        if r.is_err() {
            self.truncate_frames(frames_before);
        }
        r
    }

    /// Run the call whose callee is at `f_idx` to completion, or give `Ex::Switch` when it is one
    /// the frame stack can take: the `next`, `return` or `throw` of a generator, or a bound script
    /// function.
    fn call_at(&mut self, f_idx: usize, argc: usize, construct: Option<Value>) -> R<Value> {
        self.heap.budget.turn();
        let callee = self.stack[f_idx];
        let Value::Object(h) = callee else {
            return Err(self.not_callable(callee));
        };
        match self.heap.class(h) {
            Class::Function { code, env } => {
                let (code, env) = (*code, *env);
                self.run_function(f_idx, argc, code, env, construct.is_some())
            }
            Class::Native(i) => {
                let i = *i;
                let r = self.call_native(i, f_idx, argc, construct.is_some())?;
                match (construct, r) {
                    (Some(_), Value::Object(_)) => Ok(r),
                    (Some(t), _) => Ok(t),
                    (None, _) => Ok(r),
                }
            }
            Class::Bound { .. } => {
                // Peel the chain in a loop: a long chain of bound functions must cost
                // time (and fuel for it, the arguments moved included), never native stack. Each layer puts its target in the callee
                // slot, its `this` in place (a `new` keeps the object it made), and its
                // arguments in front of the ones already there.
                let mut argc = argc;
                while let Value::Object(h) = self.stack[f_idx] {
                    let Class::Bound { target, this, args, .. } = self.heap.class(h) else {
                        break;
                    };
                    let (target, this, args) = (*target, *this, args.clone());
                    let moved = Budget::copy_fuel((argc + args.len()) as u64);
                    self.heap.budget.charge(1 + moved)?;
                    self.stack_room_beside(Value::Undefined, args.len())?;
                    self.stack[f_idx] = Value::Object(target);
                    if construct.is_none() {
                        self.stack[f_idx + 1] = this;
                    }
                    self.stack.splice(f_idx + 2..f_idx + 2, args.iter().copied());
                    argc += args.len();
                }
                if matches!(self.stack[f_idx], Value::Object(h) if matches!(self.heap.class(h), Class::Function { .. }))
                {
                    // Its frame goes on the frame stack, like that of a function called directly.
                    self.switch = Switch::Call {
                        f_idx,
                        argc,
                        construct: construct.is_some(),
                    };
                    return Err(Ex::Switch);
                }
                self.deeper(stack::INDIRECT_CALL, |vm| vm.call_at(f_idx, argc, construct))
            }
            // Everything else: a proxy, or not callable. This is not an arm of its own, because one
            // more arm slows every call down.
            _ => self.call_proxy(h, callee, f_idx, argc, construct),
        }
    }

    /// Call built-in number `i`, which is at `f_idx` with `argc` arguments.
    #[inline(always)]
    fn call_native(&mut self, i: u32, f_idx: usize, argc: usize, construct: bool) -> R<Value> {
        let f = self.natives[i as usize].f;
        let this = self.stack[f_idx + 1];
        if construct {
            self.pending_nt = Value::Undefined;
        }
        // The keys the native made are roots until it is done, whichever way it ends.
        let keys = self.key_mark();
        let args = Argv {
            base: f_idx + 2,
            len: argc,
        };
        let r = f(self, this, args, construct);
        self.unroot_atoms(keys);
        r
    }

    /// `call_at` for a callee that is no script function, from the interpreter loop.
    #[inline(never)]
    fn call_built_in(&mut self, f_idx: usize, argc: usize) -> R<Value> {
        self.heap.budget.turn();
        if let Value::Object(h) = self.stack[f_idx] {
            if let Class::Native(i) = self.heap.class(h) {
                let i = *i;
                if let Some(quick) = self.natives[i as usize].quick {
                    if let Some(v) = quick(self, argc) {
                        return Ok(v);
                    }
                }
                return self.call_native(i, f_idx, argc, false);
            }
        }
        self.call_at(f_idx, argc, None)
    }

    fn not_callable(&mut self, v: Value) -> Ex {
        let what = self.describe(v);
        self.type_error(&format!("{what} is not a function"))
    }

    /// A short description of a value for an error message.
    pub fn describe(&mut self, v: Value) -> String {
        match v {
            Value::Undefined | Value::Empty => "undefined".into(),
            Value::Null => "null".into(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => crate::num::number_to_string(n),
            Value::String(s) => {
                let t = self.heap.str_excerpt(s);
                format!("\"{t}\"")
            }
            // The digits of a long one take long to find.
            Value::BigInt(b) if self.heap.big(b).limbs() > 32 => "a BigInt".into(),
            Value::BigInt(b) => format!("{}n", self.heap.big(b).to_string_radix(10)),
            Value::Symbol(a) => format!("Symbol({})", self.heap.symbol_description_text(a)),
            Value::Object(_) => "object".into(),
        }
    }

    /// The object a constructor call starts with. `nt` is the `new.target` whose `prototype`
    /// the object gets (`undefined` means `f` itself). A derived class's constructor starts with
    /// no object at all: `super(...)` makes it.
    fn new_this_for(&mut self, f: Value, nt: Value) -> R<Value> {
        let Value::Object(h) = f else {
            let what = self.describe(f);
            return Err(self.type_error(&format!("{what} is not a constructor")));
        };
        // A bound function constructs through its target.
        let (mut h, mut f) = (h, f);
        while let Class::Bound { target, .. } = self.heap.class(h) {
            h = *target;
            f = Value::Object(h);
            self.heap.budget.charge(1)?;
        }
        let ok = match self.heap.class(h) {
            Class::Function { code, .. } => {
                let c = self.heap.units.code(*code);
                if c.class_kind == 2 {
                    return Ok(Value::Empty);
                }
                !c.is_method
            }
            Class::Native(i) => self.natives[*i as usize].ctor,
            // A proxy makes its own object (or its target does): nothing to prepare.
            Class::Proxy { ctor: true, .. } => return Ok(Value::Undefined),
            _ => false,
        };
        if !ok {
            return Err(self.type_error("not a constructor"));
        }
        // No explicit new target: the one a `super(...)` is passing on, if there is one.
        let nt = if matches!(nt, Value::Undefined) {
            self.pending_nt
        } else {
            nt
        };
        let (src, srch) = match nt {
            Value::Object(n) => (nt, n),
            _ => (f, h),
        };
        if matches!(self.heap.class(h), Class::Native(i) if self.natives[*i as usize].lazy) {
            // This constructor reads `new.target.prototype` when it is ready for it.
            self.lazy_nt = src;
            return Ok(Value::Object(self.heap.new_object(Some(self.realm.object_proto))?));
        }
        // `prototype` can be an accessor on a proxy or an arbitrary `new.target`: the code it runs
        // must not take the new target a `super(...)` is passing on.
        let held = std::mem::replace(&mut self.pending_nt, Value::Undefined);
        let proto = self.get_obj(srch, Key::Atom(self.atoms.prototype), src);
        self.pending_nt = held;
        let proto = match proto? {
            Value::Object(p) => p,
            // `new.target.prototype` is no object: a built-in falls back to its own prototype
            // (`GetPrototypeFromConstructor`'s intrinsic default).
            _ => self.default_proto(h, srch)?,
        };
        Ok(Value::Object(self.heap.new_object(Some(proto))?))
    }

    /// The prototype for `new` when that of the new target `nt` is no object.
    #[cold]
    #[inline(never)]
    fn default_proto(&mut self, h: Handle<Obj>, nt: Handle<Obj>) -> R<Handle<Obj>> {
        self.check_function_realm(nt)?;
        Ok(match (self.heap.class(h), self.heap.get_own(h, self.atoms.prototype)) {
            (Class::Native(_), Some((Value::Object(p), _))) => p,
            _ => self.realm.object_proto,
        })
    }

    /// `GetPrototypeFromConstructor(nt, default)` for the object `o` that a lazy constructor was
    /// given as `this`. No script has seen `o` yet, so its prototype can still be set.
    pub(super) fn proto_from_nt_for(&mut self, o: Handle<Obj>, nt: Value, default: Handle<Obj>) -> R<()> {
        let proto = self.proto_from_nt(nt, default)?;
        self.heap.set_proto(o, Some(proto));
        Ok(())
    }

    /// Whether `h` can be used with `new`.
    pub(super) fn is_constructor(&self, h: Handle<Obj>) -> bool {
        match self.heap.class(h) {
            Class::Function { code, .. } => !self.heap.units.code(*code).is_method,
            Class::Native(i) => self.natives[*i as usize].ctor,
            Class::Bound { ctor, .. } | Class::Proxy { ctor, .. } => *ctor,
            _ => false,
        }
    }

    /// An error raised while a constructor frame hands back its value: it is thrown in the
    /// caller's context, so drop what the finished frame left and unwind from there.
    #[cold]
    #[inline(never)]
    fn unwind_after_return(&mut self, ex: Ex, ret_sp: usize, entry: usize) -> R<()> {
        self.stack.truncate(ret_sp);
        if self.frames.len() < entry {
            return Err(ex);
        }
        self.unwind(ex, entry)
    }

    /// The TypeError for calling a class constructor without `new`.
    #[cold]
    #[inline(never)]
    fn class_call_error(&mut self, name: Option<Atom>) -> Ex {
        let n = name.map(|a| self.atom_text(a)).unwrap_or_default();
        self.type_error(&format!("Class constructor {n} cannot be invoked without 'new'"))
    }

    /// The ReferenceError for a variable read or set in its temporal dead zone.
    #[cold]
    #[inline(never)]
    fn not_initialized(&mut self, a: Atom) -> Ex {
        let n = self.atom_text(a);
        self.reference_error(&format!("{n} is not initialized"))
    }

    /// The ReferenceError for `this` read in a derived constructor before `super(...)` ran.
    #[cold]
    #[inline(never)]
    fn no_super_call(&mut self) -> Ex {
        self.reference_error(
            "Must call super constructor in derived class before accessing 'this' or returning from derived constructor",
        )
    }

    /// The value `new` gives back from a derived class's constructor that returned `v`.
    #[cold]
    #[inline(never)]
    fn derived_result(&mut self, f: &Frame, v: Value) -> R<Value> {
        match v {
            Value::Object(_) => Ok(v),
            Value::Undefined => match if f.code.this_cell { self.cell_this(f) } else { f.this } {
                Value::Empty => Err(self.no_super_call()),
                this => Ok(this),
            },
            _ => Err(self.type_error("Derived constructors may only return object or undefined")),
        }
    }

    /// The `this` of a constructor that keeps it in its scope (`Code::this_cell`): slot 0 of the
    /// scope right inside the one its closure was made in.
    #[cold]
    #[inline(never)]
    fn cell_this(&self, f: &Frame) -> Value {
        let outer = match f.callee {
            Value::Object(c) => match self.heap.class(c) {
                Class::Function { env, .. } => *env,
                _ => None,
            },
            _ => None,
        };
        let mut e = f.env.expect("the constructor's scope");
        loop {
            match self.heap.env_parent(e) {
                Some(p) if Some(p) != outer => e = p,
                _ => return self.heap.env_get(e, 0),
            }
        }
    }

    /// What entering a function with `rare_entry` needs before its frame is made: the array of its rest
    /// parameter, and that of all its arguments.
    #[inline(never)]
    fn enter_rare(
        &mut self,
        code: &Code,
        base: usize,
        argc: usize,
        construct: bool,
    ) -> R<(Option<Value>, Option<Value>)> {
        if code.class_kind != 0 && !construct {
            return Err(self.class_call_error(code.name));
        }
        if code.nlocals >= MANY_LOCALS {
            self.heap.budget.charge(Budget::copy_fuel(u64::from(code.nlocals)))?;
        }
        let np = code.nparams as usize;
        // Everything the call goes on with is on the stack, or is the callee's.
        if (argc >= MANY_ARGS || self.is_eager()) && (code.rest_slot.is_some() || code.args_slot.is_some()) {
            let lists = u64::from(code.rest_slot.is_some()) + u64::from(code.args_slot.is_some());
            self.make_room(lists * list(argc, SLOT_BYTES));
            self.heap.check_real(lists * (argc * size_of::<Value>()) as u64)?;
        }
        // A rest parameter takes the arguments past the named ones, as an array.
        let rest = if code.rest_slot.is_some() {
            let extra = self.stack[(base + np).min(base + argc)..base + argc].to_vec();
            Some(Value::Object(self.new_array(extra)?))
        } else {
            None
        };
        // A function that uses `arguments` keeps all its arguments in an array until the object is made.
        let all_args = if code.args_slot.is_some() {
            let list = self.stack[base..base + argc].to_vec();
            Some(Value::Object(self.new_array(list)?))
        } else {
            None
        };
        Ok((rest, all_args))
    }

    /// Push the frame for a call whose callee, `this` and arguments are on the stack. What most calls need is here.
    #[inline(never)]
    fn push_frame(&mut self, f_idx: usize, argc: usize, code_idx: u32, env: Option<Handle<Obj>>) -> R<()> {
        self.heap.budget.turn();
        let code = self.heap.units.code(code_idx);
        let (np, nslots) = (code.nparams as usize, code.nlocals as usize);
        let values = &self.stack[f_idx..];
        let this = match values[1] {
            Value::Undefined if !code.strict => &self.global_this,
            _ => &values[1],
        };
        let plain = !code.rare_entry && (code.strict || matches!(this, Value::Object(_)));
        if cfg!(feature = "spike")
            || !plain
            || self.frames.len() >= MAX_FRAMES
            || self.stack.len() + nslots > self.stack_counted
            || self.is_eager()
        {
            return self.push_frame_full(f_idx, argc, code_idx, env, false);
        }
        self.frames.push(Frame {
            code: code.clone(),
            pc: 0,
            base: f_idx + 2,
            ret_sp: f_idx,
            env,
            this: *this,
            callee: values[0],
            handlers: self.handlers.len(),
            kind: 0,
            #[cfg(feature = "spike")]
            reg: None,
        });
        if argc != np || np != nslots {
            self.stack.truncate(f_idx + 2 + np);
            self.stack.resize(f_idx + 2 + nslots, Value::Undefined);
        }
        Ok(())
    }

    /// `push_frame` for every call: a constructor, a function with `rare_entry`, a primitive `this`, and where a list has
    /// to grow.
    #[inline(never)]
    fn push_frame_full(
        &mut self,
        f_idx: usize,
        argc: usize,
        code_idx: u32,
        env: Option<Handle<Obj>>,
        construct: bool,
    ) -> R<()> {
        if self.frames.len() >= MAX_FRAMES {
            return Err(self.range_error("Maximum call stack size exceeded"));
        }
        let code = self.heap.units.code(code_idx).clone();
        let base = f_idx + 2;
        let np = code.nparams as usize;
        let (rest, all_args) = if code.rare_entry {
            self.enter_rare(&code, base, argc, construct)?
        } else {
            (None, None)
        };
        if argc > np {
            self.stack.truncate(base + np);
        }
        #[cfg(feature = "spike")]
        let reg = code.reg.clone();
        #[cfg(feature = "spike")]
        let nslots = reg.as_ref().map_or(code.nlocals, |r| r.nregs) as usize;
        #[cfg(not(feature = "spike"))]
        let nslots = code.nlocals as usize;
        if self.stack.len() + nslots > self.stack_counted || self.is_eager() {
            self.grow_for_frame(nslots, rest, all_args)?;
        }
        self.stack.resize(base + nslots, Value::Undefined);
        if code.rare_entry {
            if let (Some(slot), Some(arr)) = (code.rest_slot, rest) {
                self.stack[base + slot as usize] = arr;
            }
            if let (Some(slot), Some(arr)) = (code.args_slot, all_args) {
                self.stack[base + slot as usize] = arr;
            }
        }
        let mut this = self.stack[f_idx + 1];
        if !construct && !code.strict {
            this = match this {
                Value::Undefined | Value::Null | Value::Empty => Value::Object(self.global),
                Value::Object(_) => this,
                other => Value::Object(self.to_object(other)?),
            };
        }
        let callee = self.stack[f_idx];
        if construct {
            let nt = match std::mem::replace(&mut self.pending_nt, Value::Undefined) {
                Value::Undefined => callee,
                t => t,
            };
            self.nt_stack.push(nt);
        }
        self.frames.push(Frame {
            code,
            pc: 0,
            base,
            ret_sp: f_idx,
            env,
            this,
            callee,
            handlers: self.handlers.len(),
            kind: construct as u8,
            #[cfg(feature = "spike")]
            reg,
        });
        Ok(())
    }

    // ---- exceptions -------------------------------------------------------------------

    /// Find a handler for `ex`, unwinding frames down to (not below) the entry frame. `Ex::Switch` is
    /// no exception: it changes the frames as `Vm::switch` says and goes on, unless that throws.
    #[inline(never)]
    fn unwind(&mut self, ex: Ex, entry: usize) -> R<()> {
        let v = match ex {
            Ex::Throw(v) => v,
            Ex::Switch => match self.frame_switch() {
                Err(Ex::Throw(v)) => v,
                r => return r,
            },
            _ => return Err(ex),
        };
        self.pending_nt = Value::Undefined;
        self.lazy_nt = Value::Undefined;
        loop {
            let f = self.frames.last_mut().expect("a frame is running");
            if self.handlers.len() > f.handlers {
                let h = self.handlers.pop().expect("a handler");
                let sp = h.sp as usize;
                f.env = h.env;
                f.pc = h.pc as usize;
                #[cfg(feature = "spike")]
                if let Some(rc) = &f.reg {
                    // `sp` is the register that receives the thrown value.
                    self.stack.resize(f.base + rc.nregs as usize, Value::Undefined);
                    self.stack[sp] = v;
                    return Ok(());
                }
                self.stack.truncate(sp);
                self.stack.push(v);
                return Ok(());
            }
            if self.frames.len() <= entry {
                return Err(Ex::Throw(v));
            }
            let f = self.frames.pop().expect("a frame");
            if f.kind != 0 {
                if fk_construct(f.kind) {
                    self.nt_stack.pop();
                }
                if f.kind & FK_ASYNC_BIT != 0 {
                    // The body threw before its first `await`: the call's value is a rejected
                    // promise, and the caller goes on from there.
                    self.stack.truncate(f.ret_sp);
                    self.async_inline_threw(f.ret_sp, v)?;
                    return Ok(());
                }
                if f.kind & FK_GEN_BIT != 0 {
                    self.stack.truncate(f.ret_sp);
                    if self.gen_inline_threw() {
                        return Ok(());
                    }
                }
            }
            self.stack.truncate(f.ret_sp);
        }
    }

    /// The `GenStart` op, with the pc saved, its errors included: `Some` is what the loop returns. The
    /// frame may be gone when an error comes (`gen_start` took it off to make a generator of it), and with
    /// it the last frame of this loop.
    #[inline(never)]
    fn gen_start_op(&mut self, entry: usize) -> Option<R<Value>> {
        match self.gen_start(entry) {
            Ok(v) => v.map(Ok),
            Err(ex) if self.frames.len() >= entry => self.unwind(ex, entry).err().map(Err),
            Err(ex) => Some(Err(ex)),
        }
    }

    /// Drop frames down to `n`, with the `new.target` of each constructor frame among them.
    #[cold]
    pub(super) fn truncate_frames(&mut self, n: usize) {
        while self.frames.len() > n {
            let f = self.frames.pop().expect("a frame");
            self.handlers.truncate(f.handlers);
            if fk_construct(f.kind) {
                self.nt_stack.pop();
            }
            if f.kind & FK_ASYNC_BIT != 0 {
                // An inline async frame keeps its promise under its state object.
                self.gen_stack.pop();
                self.gen_stack.pop();
            }
            if f.kind & FK_GEN_BIT != 0 {
                let g = self.gen_stack.pop().expect("a generator is running");
                self.gen_finish(g);
            }
        }
    }

    /// Do what the `Ex::Switch` that has just reached the interpreter loop asks for. The pc of the
    /// running frame is saved, past the op that asked. An error is thrown from the frame that is on
    /// top when this returns.
    #[inline(never)]
    fn frame_switch(&mut self) -> R<()> {
        match std::mem::replace(&mut self.switch, Switch::None) {
            Switch::Call { f_idx, argc, construct } => {
                let Value::Object(h) = self.stack[f_idx] else {
                    unreachable!("a script function")
                };
                let Class::Function { code, env } = self.heap.class(h) else {
                    unreachable!("a script function")
                };
                let (code, env) = (*code, *env);
                self.push_frame_full(f_idx, argc, code, env, construct)
            }
            Switch::Resume { g, mode, v, sp } => self.gen_resume_inline(g, mode, v, sp),
            Switch::StarYield(r) => {
                // The generator goes on at the `yield*` again, with the next value it receives.
                self.frames.last_mut().expect("a frame").pc -= 1;
                self.gen_inline_yield(r, true)
            }
            Switch::Return(v) => self.gen_inline_done(v),
            Switch::None => unreachable!("a switch says what it is for"),
        }
    }

    /// The `new.target` of the running frame: the constructor `new` was applied to, or
    /// `undefined` for a plain call.
    fn frame_new_target(&self) -> Value {
        match self.frames.last() {
            Some(f) if fk_construct(f.kind) => self.nt_stack.last().copied().unwrap_or(Value::Undefined),
            _ => Value::Undefined,
        }
    }

    /// Hand a returned value to the frame now on top of the call stack: pushed
    /// on its operand stack, or, for a register frame, written to the register
    /// the callee occupied (`ret_sp`).
    #[inline]
    pub(super) fn deliver(&mut self, ret_sp: usize, v: Value) {
        #[cfg(feature = "spike")]
        if let Some(f) = self.frames.last() {
            if let Some(rc) = &f.reg {
                self.stack.resize(f.base + rc.nregs as usize, Value::Undefined);
                self.stack[ret_sp] = v;
                return;
            }
        }
        let _ = ret_sp;
        self.stack.push(v);
    }

    // ---- scopes ---------------------------------------------------------------------

    /// The scope `hops` levels out from `env`.
    #[inline(always)]
    fn env_at(&mut self, env: Option<Handle<Obj>>, hops: u16) -> Handle<Obj> {
        let e = env.expect("a scope exists");
        if hops == 0 {
            e
        } else {
            self.env_out(e, hops)
        }
    }

    /// The walk to a scope far out costs more than the op that asks for it. When this charge crosses the
    /// limit the next op stops the run, because every charge after it fails too.
    #[inline(never)]
    fn env_out(&mut self, mut e: Handle<Obj>, hops: u16) -> Handle<Obj> {
        if hops >= FREE_HOPS {
            let _ = self.heap.budget.charge(u64::from(1 + (hops - FREE_HOPS) / 2));
        }
        for _ in 0..hops {
            e = self.heap.env_parent(e).expect("the scope chain is deep enough");
        }
        e
    }

    // ---- the value stack as memory ----------------------------------------------------

    /// `stack_room` where script could run as well, if `v` is kept.
    fn stack_room_beside(&mut self, v: Value, n: usize) -> R<()> {
        let want = self.stack.len() + n;
        if want > self.stack_counted || self.is_eager() {
            self.room_beside(v, stack_bytes(want.next_power_of_two()));
        }
        if n >= 1024 {
            // As arguments they are copied a few times: `arguments`, a rest parameter, the list of a built-in.
            self.heap.budget.more(&mut self.stack, n)?;
            self.heap.check_real((4 * n * size_of::<Value>()) as u64)?;
        }
        self.stack_room(n)
    }

    /// A scope with many variables that closures use takes them all at once.
    #[cold]
    #[inline(never)]
    fn room_for_scope(&mut self, n: u32) {
        self.make_room(OBJ_BASE + exact(n as usize, SLOT_BYTES));
    }

    /// `stack_room_beside` for the `n` places of a frame, with what `enter_rare` made for it.
    #[cold]
    #[inline(never)]
    fn grow_for_frame(&mut self, n: usize, rest: Option<Value>, all_args: Option<Value>) -> R<()> {
        self.temp_roots.extend(rest);
        let r = self.stack_room_beside(all_args.unwrap_or(Value::Undefined), n);
        self.temp_roots
            .truncate(self.temp_roots.len() - usize::from(rest.is_some()));
        r
    }

    /// The stack is about to get `n` more values. All an ordinary call pays for that is this test:
    /// the memory is counted in steps that double, and given back by `shrink_stack`. What single ops push
    /// goes without a test; the next call sees it.
    #[inline(always)]
    pub(super) fn stack_room(&mut self, n: usize) -> R<()> {
        if self.stack.len() + n > self.stack_counted {
            self.grow_stack(n)?;
        }
        Ok(())
    }

    #[cold]
    #[inline(never)]
    fn grow_stack(&mut self, n: usize) -> R<()> {
        let len = self.stack.len();
        let (old, new) = (self.stack_counted, (len + n).next_power_of_two());
        self.heap.budget.charge(Budget::copy_fuel(len as u64))?;
        // The old storage and the new one both count while the values are copied.
        self.heap.reserve_external(stack_bytes(new))?;
        self.stack.reserve_exact(new - len);
        self.heap.budget.release_external(stack_bytes(old));
        self.stack_counted = new;
        Ok(())
    }

    /// Before a collection: give back the storage of a stack that was deep and no longer is, and pay for
    /// the look at a deep one, which the collector does not count.
    pub(super) fn shrink_stack(&mut self) {
        let len = self.stack.len();
        if self.stack_counted > STACK_UNCOUNTED && len < self.stack_counted / 4 {
            let keep = (2 * len).next_power_of_two().max(STACK_UNCOUNTED);
            self.stack.shrink_to(keep);
            self.heap
                .budget
                .release_external(stack_bytes(self.stack_counted) - stack_bytes(keep));
            self.stack_counted = keep;
        }
        if len > STACK_UNCOUNTED {
            // Past the limit the next op stops the run.
            let _ = self.heap.budget.charge(Budget::copy_fuel(len as u64));
        }
    }

    /// `n` more `try` handlers are about to be open: the same for them as `stack_room`.
    #[inline(always)]
    pub(super) fn handler_room(&mut self, n: usize) -> R<()> {
        if self.handlers.len() + n > self.handlers_counted {
            self.grow_handlers(n)?;
        }
        Ok(())
    }

    /// `handler_room` for one more, where a collection can run.
    #[cold]
    #[inline(never)]
    pub(super) fn one_more_handler(&mut self) -> R<()> {
        self.make_room(handler_bytes((self.handlers.len() + 1).next_power_of_two()));
        self.handler_room(1)
    }

    /// Before a generator puts `n` values and `open` handlers back, and is given `v`: the garbage is out of the
    /// way if there is no room for them.
    #[inline]
    pub(super) fn room_to_resume(&mut self, g: Handle<Obj>, v: Value, n: usize, open: usize) {
        let (n, open) = (self.stack.len() + n, self.handlers.len() + open);
        if n > self.stack_counted || open > self.handlers_counted || self.is_eager() {
            self.collect_to_resume(g, v, n, open);
        }
    }

    #[cold]
    #[inline(never)]
    fn collect_to_resume(&mut self, g: Handle<Obj>, v: Value, n: usize, open: usize) {
        let mut bytes = 0;
        if n > self.stack_counted {
            bytes += stack_bytes(n.next_power_of_two());
        }
        if open > self.handlers_counted {
            bytes += handler_bytes(open.next_power_of_two());
        }
        self.temp_roots.push(v);
        self.room_beside(Value::Object(g), bytes);
        self.temp_roots.pop();
    }

    #[cold]
    #[inline(never)]
    fn grow_handlers(&mut self, n: usize) -> R<()> {
        let len = self.handlers.len();
        let (old, new) = (self.handlers_counted, (len + n).next_power_of_two());
        self.heap.budget.charge(Budget::copy_fuel(len as u64))?;
        self.heap.reserve_external(handler_bytes(new))?;
        self.handlers.reserve_exact(new - len);
        self.heap.budget.release_external(handler_bytes(old));
        self.handlers_counted = new;
        Ok(())
    }

    /// `shrink_stack` for the open `try` handlers.
    pub(super) fn shrink_handlers(&mut self) {
        let len = self.handlers.len();
        if self.handlers_counted > HANDLERS_UNCOUNTED && len < self.handlers_counted / 4 {
            let keep = (2 * len).next_power_of_two().max(HANDLERS_UNCOUNTED);
            self.handlers.shrink_to(keep);
            self.heap
                .budget
                .release_external(handler_bytes(self.handlers_counted) - handler_bytes(keep));
            self.handlers_counted = keep;
        }
        if len > HANDLERS_UNCOUNTED {
            // Past the limit the next op stops the run.
            let _ = self.heap.budget.charge(Budget::copy_fuel(len as u64));
        }
    }

    /// Before `n` arguments, as many as a script likes, go on the stack once more from native code.
    /// `call_value` itself does not ask: most built-ins pass it three at most.
    pub(super) fn room_for_args(&mut self, n: usize) -> R<()> {
        self.heap.budget.charge(Budget::copy_fuel(n as u64))?;
        self.stack_room(n + 2)
    }

    // ---- globals ----------------------------------------------------------------------

    /// The value of a global binding, or a `ReferenceError` when there is none.
    #[inline(never)]
    fn global_get(&mut self, a: Atom) -> R<Value> {
        match self.global_find(a)? {
            Some(v) => Ok(v),
            None => {
                let n = self.atom_text(a);
                Err(self.reference_error(&format!("{n} is not defined")))
            }
        }
    }

    /// A global binding: `Ok(None)` when there is none.
    fn global_find(&mut self, a: Atom) -> R<Option<Value>> {
        if !self.heap.has_no_own(self.global_lex) {
            if let Some((idx, flags)) = self.heap.find_own(self.global_lex, a) {
                let v = self.heap.slot(self.global_lex, idx);
                if v.is_empty() {
                    let n = self.atom_text(a);
                    return Err(self.reference_error(&format!("{n} is not initialized")));
                }
                self.heap.remember_global(a, true, idx, flags.writable());
                return Ok(Some(v));
            }
        }
        // The common case: a data property of the global object itself.
        if let Some((idx, flags)) = self.heap.find_own(self.global, a) {
            if !flags.accessor() {
                self.heap.remember_global(a, false, idx, flags.writable());
                return Ok(Some(self.heap.slot(self.global, idx)));
            }
        }
        let key = self.key_of_atom(a);
        let g = self.global;
        if self.has_property(g, key)? {
            return Ok(Some(self.get_obj(g, key, Value::Object(g))?));
        }
        Ok(None)
    }

    #[inline(always)]
    fn global_set(&mut self, a: Atom, v: Value, strict: bool) -> R<()> {
        if self.heap.set_cached_global(a, v) {
            return Ok(());
        }
        self.global_set_slow(a, v, strict)
    }

    #[inline(never)]
    fn global_set_slow(&mut self, a: Atom, v: Value, strict: bool) -> R<()> {
        if !self.heap.has_no_own(self.global_lex) {
            if let Some((idx, flags)) = self.heap.find_own(self.global_lex, a) {
                if self.heap.slot(self.global_lex, idx).is_empty() {
                    let n = self.atom_text(a);
                    return Err(self.reference_error(&format!("{n} is not initialized")));
                }
                if !flags.writable() {
                    return Err(self.type_error("Assignment to constant variable."));
                }
                self.heap.set_slot(self.global_lex, idx, v);
                self.heap.remember_global(a, true, idx, true);
                return Ok(());
            }
        }
        // The common case: overwrite a writable data property of the global object.
        if let Some((idx, flags)) = self.heap.find_own(self.global, a) {
            if flags.writable() && !flags.accessor() {
                self.heap.set_slot(self.global, idx, v);
                self.heap.remember_global(a, false, idx, true);
                return Ok(());
            }
        }
        let key = self.key_of_atom(a);
        let g = self.global;
        // A proxy on the prototype chain answers from script, and the value can be off the stack already.
        if strict && !self.with_root(v, |vm| vm.has_property(g, key))? {
            let n = self.atom_text(a);
            return Err(self.reference_error(&format!("{n} is not defined")));
        }
        self.put_value(Value::Object(g), key, v, strict)
    }

    /// The name `a` for a message.
    pub(super) fn atom_text(&self, a: Atom) -> String {
        self.heap.atom_chars(a).excerpt()
    }

    // ---- for-in -----------------------------------------------------------------------

    /// `super[k] = v`: a refused assignment is an error in strict code.
    fn super_set(&mut self, proto: Value, this: Value, k: Value, v: Value, strict: bool) -> R<()> {
        let Value::Object(p) = proto else {
            // An object as the key is not asked for its text: there is nothing to look it up in.
            if let Value::Object(_) = k {
                return Err(self.type_error("Cannot set properties of null"));
            }
            let key = self.to_key(k)?;
            let t = self.key_text(key);
            return Err(self.type_error(&format!("Cannot set properties of null (setting '{t}')")));
        };
        let key = self.to_key(k)?;
        if !self.set_with_receiver(p, key, v, this)? && strict {
            let t = self.key_text(key);
            return Err(self.type_error(&format!("Cannot assign to read only property '{t}' of object")));
        }
        Ok(())
    }

    #[inline(never)]
    fn for_in_prep(&mut self, v: Value) -> R<Value> {
        let it = self.new_array(vec![Value::Number(0.0), Value::Undefined])?;
        if matches!(v, Value::Undefined | Value::Null | Value::Empty) {
            return Ok(Value::Object(it));
        }
        // A proxy's traps run script, and a collection in there must not free what this walk
        // holds: the iterator being filled, the objects on the chain, and the names seen.
        let (roots, atoms) = (self.temp_roots.len(), self.key_mark());
        self.temp_roots.push(Value::Object(it));
        self.temp_roots.push(v);
        let r: R<()> = (|| {
            let obj = self.to_object(v)?;
            self.temp_roots.push(Value::Object(obj));
            self.heap.array_set(it, 1, Value::Object(obj))?;
            let mut seen: DetSet<Atom> = DetSet::default();
            let mut cur = Some(obj);
            let mark = self.temp_roots.len();
            while let Some(o) = cur {
                // One root for the whole walk: a proxy can make the chain endless.
                self.temp_roots.truncate(mark);
                self.temp_roots.push(Value::Object(o));
                let ask = self.keys_need_asking(o);
                let keys = self.own_keys(o)?;
                // Each one goes into `seen`, those of a built-in prototype for free.
                self.heap.budget.charge(list_fuel(keys.len().saturating_sub(64)))?;
                let count = keys.len();
                for (i, (k, enumerable)) in keys.into_iter().enumerate() {
                    if i % NAME_TURNS == 0 {
                        self.expect_room(NAME_BYTES * NAME_TURNS.min(count - i) as u64);
                    }
                    self.last_room(NAME_BYTES);
                    let a = self.key_atom(k)?;
                    if let Key::Index(_) = k {
                        self.keep_atom(a)?;
                        // The text of an index is made and hashed, and for an enumerable one the string pays.
                        self.heap.budget.charge(2 * u64::from(!enumerable))?;
                    }
                    if self.heap.atoms.is_symbol(a) {
                        continue;
                    }
                    // A proxy's keys come from its trap: whether one is enumerable is its own
                    // descriptor's answer.
                    let enumerable = if ask {
                        self.own_prop(o, k)?.is_some_and(|p| p.flags.enumerable())
                    } else {
                        enumerable
                    };
                    let fresh = seen.insert(a);
                    if fresh {
                        self.count_kept(SEEN_BYTES)?;
                    }
                    if fresh && enumerable {
                        let c = self.heap.atom_chars(a).clone();
                        let s = Value::String(self.new_str_in_room(c)?);
                        let n = self.heap.array_len(it);
                        self.heap.array_set(it, n, s)?;
                    }
                }
                cur = self.get_prototype_of(o)?;
            }
            Ok(())
        })();
        self.temp_roots.truncate(roots);
        self.unroot_atoms(atoms);
        r?;
        Ok(Value::Object(it))
    }

    /// The next key of a `for-in` iterator that is still present.
    fn for_in_next(&mut self, it: Handle<Obj>) -> R<Option<Value>> {
        loop {
            let idx = match self.heap.array_get(it, 0) {
                Value::Number(n) => n as usize,
                _ => 0,
            };
            if 2 + idx >= self.heap.array_len(it) {
                return Ok(None);
            }
            let key = self.heap.array_get(it, 2 + idx);
            self.heap.array_set(it, 0, Value::Number((idx + 1) as f64))?;
            // A key a script deleted since the walk is skipped. A proxy's keys come from its own
            // traps, and asking it `has` would send a key only `ownKeys` lists to the target.
            if let (Value::Object(o), Value::String(_)) = (self.heap.array_get(it, 1), key) {
                if !self.is_proxy(o) {
                    let k = self.to_key_once(key)?;
                    if !self.has_property(o, k)? {
                        continue;
                    }
                }
            }
            return Ok(Some(key));
        }
    }

    // ---- the loop ----------------------------------------------------------------------

    pub(super) fn run_loop(&mut self, entry: usize) -> R<Value> {
        macro_rules! pop {
            () => {
                match self.stack.pop() {
                    Some(v) => v,
                    None => no_operand(),
                }
            };
        }
        // Replace the top of the operand stack: a unary or binary op writes its result over its
        // (left) operand instead of popping it and pushing the result.
        macro_rules! top {
            () => {
                *self.stack.last().expect("the operand stack is not empty")
            };
        }
        macro_rules! set_top {
            ($v:expr) => {{
                let v = $v;
                *self.stack.last_mut().expect("the operand stack is not empty") = v;
            }};
        }
        // The result of a binary op in the place of both operands.
        macro_rules! set_top2 {
            ($v:expr) => {{
                let v = $v;
                let n = self.stack.len() - 1;
                self.stack.truncate(n);
                self.stack[n - 1] = v;
            }};
        }
        'frames: loop {
            #[cfg(feature = "spike")]
            if self.frames.last().expect("a frame is running").reg.is_some() {
                match self.run_reg(entry)? {
                    Some(v) => return Ok(v),
                    None => continue 'frames,
                }
            }
            let (code, mut pc, base) = {
                let f = self.frames.last().expect("a frame is running");
                (f.code.clone(), f.pc, f.base)
            };
            // One reference for the instructions, the caches and the rest: more would not stay in registers.
            let this_code: &Code = &code;
            // The value of a global binding.
            macro_rules! global {
                ($a:expr) => {
                    match self.heap.cached_global($a) {
                        Some(&v) => v,
                        None => tri!(self.global_get($a)),
                    }
                };
            }
            // The bodies of `Call` and `New`, shared with their spread forms without a branch on
            // the plain ones' path.
            macro_rules! do_call {
                ($argc:expr) => {{
                    let argc: u32 = $argc;
                    let f_idx = self.stack.len() - argc as usize - 2;
                    let callee = self.stack[f_idx];
                    let cls = match callee {
                        Value::Object(h) => match self.heap.class(h) {
                            Class::Function { code, env } => Some((*code, *env)),
                            _ => None,
                        },
                        _ => None,
                    };
                    if let Some((ci, env)) = cls {
                        self.frames.last_mut().expect("a frame").pc = pc;
                        tri!(self.push_frame(f_idx, argc as usize, ci, env));
                        continue 'frames;
                    }
                    let r = tri!(self.call_built_in(f_idx, argc as usize));
                    self.stack.truncate(f_idx);
                    self.stack.push(r);
                }};
            }
            macro_rules! do_new {
                ($argc:expr) => {{
                    let argc: u32 = $argc;
                    let f_idx = self.stack.len() - argc as usize - 1;
                    let callee = self.stack[f_idx];
                    let this = tri!(self.new_this_for(callee, Value::Undefined));
                    self.stack.insert(f_idx + 1, this);
                    let cls = match callee {
                        Value::Object(h) => match self.heap.class(h) {
                            Class::Function { code, env } => Some((*code, *env)),
                            _ => None,
                        },
                        _ => None,
                    };
                    if let Some((ci, env)) = cls {
                        self.frames.last_mut().expect("a frame").pc = pc;
                        tri!(self.push_frame_full(f_idx, argc as usize, ci, env, true));
                        continue 'frames;
                    }
                    let r = tri!(self.call_at(f_idx, argc as usize, Some(this)));
                    self.stack.truncate(f_idx);
                    self.stack.push(r);
                }};
            }
            // What a constructor frame that has just been popped hands back. A derived class's
            // constructor checks its result in the caller's context, so an error is raised from
            // there, not from the frame that finished.
            macro_rules! construct_ret {
                ($f:expr, $v:expr) => {{
                    let (f, v): (&Frame, Value) = ($f, $v);
                    if f.kind & FK_NEW == 0 {
                        v
                    } else {
                        self.nt_stack.pop();
                        if f.code.class_kind != 2 {
                            if matches!(v, Value::Object(_)) {
                                v
                            } else {
                                f.this
                            }
                        } else {
                            match self.derived_result(f, v) {
                                Ok(v) => v,
                                Err(ex) => match self.unwind_after_return(ex, f.ret_sp, entry) {
                                    Ok(()) => continue 'frames,
                                    Err(e) => return Err(e),
                                },
                            }
                        }
                    }
                }};
            }
            // Everything that throws leaves this loop with the exception.
            let ex: Ex = 'run: loop {
                macro_rules! tri {
                    ($e:expr) => {
                        match $e {
                            Ok(v) => v,
                            Err(ex) => break 'run ex,
                        }
                    };
                }
                if self.heap.budget.step() && tri!(self.heap.budget.step_due().map_err(Ex::from)) {
                    self.frames.last_mut().expect("a frame").pc = pc;
                    self.attend();
                }
                let op = &this_code.ops[pc];
                #[cfg(feature = "spike_count")]
                {
                    self.dispatched += 1;
                    let e = self.hist.entry(std::mem::discriminant(op)).or_insert_with(|| {
                        let n = format!("{op:?}");
                        (
                            n.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_string(),
                            0,
                        )
                    });
                    e.1 += 1;
                }
                pc += 1;
                match *op {
                    Op::Undef => self.stack.push(Value::Undefined),
                    Op::Null => self.stack.push(Value::Null),
                    Op::True => self.stack.push(Value::Bool(true)),
                    Op::False => self.stack.push(Value::Bool(false)),
                    Op::Num(n) => self.stack.push(Value::Number(n)),
                    Op::Str(i) => {
                        let c: Chars = this_code.strs[i as usize].clone();
                        if c.len() > LONG_TEXT {
                            self.make_room(STR_BASE + c.mem_size());
                        }
                        let s = tri!(self.heap.new_str(c).map_err(Ex::from));
                        self.stack.push(Value::String(s));
                    }
                    Op::Pop => {
                        pop!();
                    }
                    Op::Dup => {
                        let v = *self.stack.last().expect("a value");
                        self.stack.push(v);
                    }
                    // `o[k] += v` and the like: `k` becomes a property key once, so that an
                    // object's `toString` runs once for both the read and the write.
                    Op::Dup2 => {
                        if matches!(self.stack.last(), Some(Value::Object(_))) {
                            tri!(self.convert_elem_key());
                        }
                        let n = self.stack.len();
                        let (a, b) = (self.stack[n - 2], self.stack[n - 1]);
                        self.stack.push(a);
                        self.stack.push(b);
                    }
                    Op::Swap => {
                        let n = self.stack.len();
                        self.stack.swap(n - 1, n - 2);
                    }
                    Op::Insert1 => {
                        let n = self.stack.len();
                        let top = self.stack[n - 1];
                        self.stack.insert(n - 2, top);
                    }
                    Op::Insert2 => {
                        let n = self.stack.len();
                        let top = self.stack[n - 1];
                        self.stack.insert(n - 3, top);
                    }
                    Op::Insert3 => {
                        let n = self.stack.len();
                        let top = self.stack[n - 1];
                        self.stack.insert(n - 4, top);
                    }
                    Op::This => {
                        let t = self.frames.last().expect("a frame").this;
                        self.stack.push(t);
                    }
                    Op::GlobalThis => {
                        let g = Value::Object(self.global);
                        self.stack.push(g);
                    }
                    Op::Callee => {
                        let c = self.frames.last().expect("a frame").callee;
                        self.stack.push(c);
                    }
                    // ---- variables
                    Op::GetLocal(s) => {
                        let v = self.stack[base + s as usize];
                        self.stack.push(v);
                    }
                    Op::GetLocalChk(s, a) => {
                        let v = self.stack[base + s as usize];
                        if v.is_empty() {
                            tri!(Err::<(), Ex>(self.not_initialized(a)));
                        }
                        self.stack.push(v);
                    }
                    Op::SetLocal(s) => {
                        let v = *self.stack.last().expect("a value");
                        self.stack[base + s as usize] = v;
                    }
                    Op::SetLocalChk(s, a) => {
                        if self.stack[base + s as usize].is_empty() {
                            tri!(Err::<(), Ex>(self.not_initialized(a)));
                        }
                        let v = *self.stack.last().expect("a value");
                        self.stack[base + s as usize] = v;
                    }
                    Op::InitLocal(s) => {
                        let v = pop!();
                        self.stack[base + s as usize] = v;
                    }
                    Op::ClearLocal(s) => self.stack[base + s as usize] = Value::Empty,
                    Op::GetEnv(h, i) => {
                        let env = self.env_at(self.frames.last().expect("a frame").env, h);
                        let v = self.heap.env_get(env, i as usize);
                        self.stack.push(v);
                    }
                    Op::GetEnvChk(h, i, a) => {
                        let env = self.env_at(self.frames.last().expect("a frame").env, h);
                        let v = self.heap.env_get(env, i as usize);
                        if v.is_empty() {
                            tri!(Err::<(), Ex>(self.not_initialized(a)));
                        }
                        self.stack.push(v);
                    }
                    Op::SetEnv(h, i) => {
                        let env = self.env_at(self.frames.last().expect("a frame").env, h);
                        let v = *self.stack.last().expect("a value");
                        self.heap.env_set(env, i as usize, v);
                    }
                    Op::SetEnvChk(h, i, a) => {
                        let env = self.env_at(self.frames.last().expect("a frame").env, h);
                        if self.heap.env_get(env, i as usize).is_empty() {
                            tri!(Err::<(), Ex>(self.not_initialized(a)));
                        }
                        let v = *self.stack.last().expect("a value");
                        self.heap.env_set(env, i as usize, v);
                    }
                    Op::InitEnv(h, i) => {
                        let env = self.env_at(self.frames.last().expect("a frame").env, h);
                        let v = pop!();
                        self.heap.env_set(env, i as usize, v);
                    }
                    Op::PushEnv(n) => {
                        if n > LARGE_SCOPE {
                            self.room_for_scope(u32::from(n));
                        }
                        let parent = self.frames.last().expect("a frame").env;
                        let e = tri!(self.heap.new_env(parent, n as usize).map_err(Ex::from));
                        self.frames.last_mut().expect("a frame").env = Some(e);
                    }
                    Op::PopEnv => {
                        let f = self.frames.last_mut().expect("a frame");
                        let e = f.env.expect("a scope is open");
                        f.env = self.heap.env_parent(e);
                    }
                    Op::CloneEnv => {
                        let e = self.frames.last().expect("a frame").env.expect("a scope is open");
                        let n = self.heap.env_len(e);
                        if n > u32::from(LARGE_SCOPE) {
                            self.room_for_scope(n);
                        }
                        let c = tri!(self.heap.clone_env(e).map_err(Ex::from));
                        self.frames.last_mut().expect("a frame").env = Some(c);
                    }
                    Op::GetGlobal(a) => {
                        let v = global!(a);
                        self.stack.push(v);
                    }
                    Op::SetGlobal(a, strict) => {
                        let v = *self.stack.last().expect("a value");
                        tri!(self.global_set(a, v, strict));
                    }
                    // ---- properties
                    Op::GetProp(a, ic) => {
                        let ic = &this_code.ics[ic as usize];
                        let n = self.stack.len() - 1;
                        let (mut v, visited) = self.heap.prop_hit(&self.stack[n], ic);
                        if v.is_empty() || !self.heap.budget.spend(visited) {
                            v = tri!(self.get_prop_ic(top!(), a, ic));
                        }
                        set_top!(v);
                    }
                    Op::SetProp(a, ic) => {
                        if let [.., base, v] = self.stack.as_mut_slice() {
                            if self.heap.prop_store(base, v, &this_code.ics[ic as usize]) {
                                *base = *v;
                                self.stack.pop();
                                continue;
                            }
                        }
                        let v = pop!();
                        let base = pop!();
                        tri!(self.put_prop_ic(base, a, v, &this_code.ics[ic as usize], this_code.strict));
                        self.stack.push(v);
                    }
                    Op::GetElem => {
                        if let [.., base, k] = self.stack.as_mut_slice() {
                            let v = self.heap.elem_hit(base, k);
                            if !v.is_empty() && self.heap.budget.spend(1) {
                                *base = v;
                                self.stack.pop();
                                continue;
                            }
                        }
                        let k = pop!();
                        let base = top!();
                        let v = tri!(self.elem_read_slow(base, k));
                        set_top!(v);
                    }
                    Op::SetElem => {
                        if let [.., base, k, v] = self.stack.as_mut_slice() {
                            if self.heap.elem_store(base, k, v) {
                                *base = *v;
                                let n = self.stack.len();
                                self.stack.truncate(n - 2);
                                continue;
                            }
                        }
                        let v = pop!();
                        let k = pop!();
                        let base = pop!();
                        tri!(self.elem_write_slow(base, k, v, this_code.strict));
                        self.stack.push(v);
                    }
                    Op::NewObject => {
                        let o = tri!(self.heap.new_object(Some(self.realm.object_proto)).map_err(Ex::from));
                        self.stack.push(Value::Object(o));
                    }
                    Op::NewArray => {
                        let o = tri!(self.new_array(Vec::new()));
                        self.stack.push(Value::Object(o));
                    }
                    Op::ArrayPush => {
                        let v = pop!();
                        let Some(Value::Object(arr)) = self.stack.last().copied() else {
                            unreachable!("an array")
                        };
                        tri!(self.heap.array_push(arr, v).map_err(Ex::from));
                    }
                    Op::InitProp(a) => {
                        let v = pop!();
                        let Some(Value::Object(o)) = self.stack.last().copied() else {
                            unreachable!("an object")
                        };
                        tri!(self.init_prop(o, a, v));
                    }
                    Op::InitElem => {
                        // Both stay on the stack until the name is made, which can collect.
                        let n = self.stack.len();
                        let (k, v) = (self.stack[n - 2], self.stack[n - 1]);
                        let key = tri!(self.to_key_once(k));
                        self.stack.truncate(n - 2);
                        let Some(Value::Object(o)) = self.stack.last().copied() else {
                            unreachable!("an object")
                        };
                        tri!(self.define_data(o, key, v, PropFlags::DEFAULT));
                    }
                    Op::GetIterator
                    | Op::RegExp(..)
                    | Op::GetAsyncIterator
                    | Op::AsyncIterCall
                    | Op::AsyncIterStep(_)
                    | Op::AsyncIterReturn(..)
                    | Op::AsyncIterCloseCheck
                    | Op::AsyncIterReturnQuiet(_)
                    | Op::AsyncYsCall(..)
                    | Op::AsyncYsStep(_)
                    | Op::AsyncYsUnwrap(_)
                    | Op::AsyncYsFinish(_)
                    | Op::AsyncYsNoThrow
                    | Op::IterNext(_)
                    | Op::IterClose(_)
                    | Op::IterCloseThrow
                    | Op::Nip(_)
                    | Op::DropOperands(..)
                    | Op::Rot3
                    | Op::ArraySpread
                    | Op::ToKey
                    | Op::ThisChecked
                    | Op::ClassDef(..)
                    | Op::ClassMember(..)
                    | Op::ClassMemberElem(_)
                    | Op::DefField
                    | Op::NewPrivate
                    | Op::PrivGet
                    | Op::PrivSet
                    | Op::PrivIn
                    | Op::PrivDef(_)
                    | Op::ProtoOf
                    | Op::SuperGetProp(_)
                    | Op::SuperGetElem
                    | Op::SuperPrep
                    | Op::SuperNt(_)
                    | Op::SuperBind
                    | Op::BodyDone
                    | Op::DirectEval(..)
                    | Op::With(..)
                    | Op::Dispose(_)
                    | Op::NewTarget
                    | Op::SetFnName(_)
                    | Op::InitGetter(_)
                    | Op::InitSetter(_)
                    | Op::InitGetterElem
                    | Op::InitSetterElem
                    | Op::RequireCoercible
                    | Op::DStep(..)
                    | Op::DRest(..)
                    | Op::DClose(..)
                    | Op::DAbort(..)
                    | Op::ObjRest(..)
                    | Op::ObjSpread
                    | Op::DeleteElem
                    | Op::DeleteGlobal(..)
                    | Op::InitGlobalLex(..)
                    | Op::MakeArguments(..)
                    | Op::ConstAssign(..)
                    | Op::GetImport(..)
                    | Op::ImportCall
                    | Op::ImportMeta
                    | Op::SuperDelete
                    | Op::BadTarget
                    | Op::SuperGetKeep
                    | Op::SuperSet(..)
                    | Op::TypeofGlobal(..)
                    | Op::DeclGlobalVar(..)
                    | Op::DeclBlockFn(..)
                    | Op::ArrayHole
                    | Op::DeclGlobalLex(..)
                    | Op::DeclGlobalFn(..)
                    | Op::InitProto
                    | Op::DeleteProp(..)
                    | Op::ForInPrep => {
                        // Out of line: these are rare, and a big arm here costs the hot ops
                        // registers and code layout.
                        if let Some(t) = tri!(self.rare_op(*op)) {
                            pc = t as usize;
                        }
                    }
                    Op::Closure(i) => {
                        let env = self.frames.last().expect("a frame").env;
                        let f = tri!(self.make_closure(i, env));
                        self.stack.push(f);
                    }

                    // ---- calls
                    Op::Call(argc) => do_call!(argc),
                    Op::CallSpread => {
                        let argc = tri!(self.spread_onto_stack());
                        do_call!(argc)
                    }
                    Op::New(argc) => do_new!(argc),
                    Op::NewSpread => {
                        let argc = tri!(self.spread_onto_stack());
                        do_new!(argc)
                    }
                    Op::Return => {
                        let v = pop!();
                        let n = self.frames.len();
                        let f = &self.frames[n - 1];
                        if f.kind == 0 && n > entry && !cfg!(feature = "spike") {
                            // What follows, for a call from a script.
                            let ret_sp = f.ret_sp;
                            self.handlers.truncate(f.handlers);
                            self.frames.truncate(n - 1);
                            self.stack.truncate(ret_sp);
                            self.stack.push(v);
                            continue 'frames;
                        }
                        let f = self.frames.pop().expect("a frame");
                        self.handlers.truncate(f.handlers);
                        let v = construct_ret!(&f, v);
                        self.stack.truncate(f.ret_sp);
                        if self.frames.len() < entry {
                            return Ok(v);
                        }
                        self.deliver(f.ret_sp, v);
                        continue 'frames;
                    }
                    Op::Throw => {
                        let v = pop!();
                        tri!(Err::<(), Ex>(Ex::Throw(v)));
                    }

                    // ---- generators (`generator.rs`)
                    Op::GenStart => {
                        self.frames.last_mut().expect("a frame").pc = pc;
                        // Out of line: this loop is one function, and code added to an arm
                        // moves its register allocation.
                        if let Some(r) = self.gen_start_op(entry) {
                            return r;
                        }
                        continue 'frames;
                    }
                    Op::Yield => {
                        let v = pop!();
                        self.frames.last_mut().expect("a frame").pc = pc;
                        if self.frames.last().expect("a frame").kind & FK_INLINE != 0 {
                            // A generator yields, or an async function awaits, to the frame below:
                            // out of line.
                            tri!(self.inline_suspend(v));
                            continue 'frames;
                        }
                        tri!(self.gen_suspend(v, false));
                        return Ok(v);
                    }
                    Op::YieldAsync => {
                        let v = pop!();
                        self.frames.last_mut().expect("a frame").pc = pc;
                        tri!(self.gen_suspend_async(v));
                        return Ok(v);
                    }
                    Op::YieldStar(t) => {
                        self.frames.last_mut().expect("a frame").pc = pc;
                        if let Some(r) = tri!(self.yield_star(t)) {
                            return Ok(r);
                        }
                        continue 'frames;
                    }
                    Op::ResumeNext(t) => {
                        if matches!(top!(), Value::Number(m) if m == 0.0) {
                            self.stack.pop();
                            pc = t as usize;
                        }
                    }
                    Op::ResumeThrow(t) => {
                        // Mode 1 is a throw: fall through to the op that throws the value.
                        // Anything else is a return.
                        let is_throw = matches!(top!(), Value::Number(m) if m == 1.0);
                        self.stack.pop();
                        if !is_throw {
                            pc = t as usize;
                        }
                    }

                    // ---- operators
                    Op::Add => {
                        if let Some((x, y)) = two_numbers(&self.stack) {
                            set_top2!(Value::Number(x + y));
                            continue;
                        }
                        let b = pop!();
                        let r = tri!(self.slow_add(top!(), b));
                        set_top!(r);
                    }
                    Op::Sub => match two_numbers(&self.stack) {
                        Some((x, y)) => set_top2!(Value::Number(x - y)),
                        None => tri!(self.numeric_apart(*op)),
                    },
                    Op::Mul => match two_numbers(&self.stack) {
                        Some((x, y)) => set_top2!(Value::Number(x * y)),
                        None => tri!(self.numeric_apart(*op)),
                    },
                    Op::Div => match two_numbers(&self.stack) {
                        Some((x, y)) => set_top2!(Value::Number(x / y)),
                        None => tri!(self.numeric_apart(*op)),
                    },
                    Op::Rem | Op::Exp => match two_numbers(&self.stack) {
                        Some((x, y)) => set_top2!(Value::Number(if matches!(op, Op::Rem) {
                            js_rem(x, y)
                        } else {
                            js_pow(x, y)
                        })),
                        None => tri!(self.numeric_apart(*op)),
                    },
                    Op::Shl | Op::Shr | Op::UShr | Op::BitAnd | Op::BitOr | Op::BitXor => {
                        if let Some((x, y)) = two_numbers(&self.stack) {
                            let (xi, yu) = (to_int32(x), to_uint32(y) & 31);
                            set_top2!(Value::Number(match *op {
                                Op::Shl => (xi << yu) as f64,
                                Op::Shr => (xi >> yu) as f64,
                                Op::UShr => (to_uint32(x) >> yu) as f64,
                                Op::BitAnd => (xi & to_int32(y)) as f64,
                                Op::BitOr => (xi | to_int32(y)) as f64,
                                _ => (xi ^ to_int32(y)) as f64,
                            }));
                            continue;
                        }
                        tri!(self.numeric_apart(*op));
                    }
                    Op::Lt | Op::Gt | Op::Le | Op::Ge => {
                        let bk = match *op {
                            Op::Lt => Bk::Lt,
                            Op::Gt => Bk::Gt,
                            Op::Le => Bk::Le,
                            _ => Bk::Ge,
                        };
                        if let Some((x, y)) = two_numbers(&self.stack) {
                            set_top2!(Value::Bool(cmp_num(bk, x, y)));
                            continue;
                        }
                        let b = pop!();
                        let r = tri!(self.slow_relational(bk, top!(), b));
                        set_top!(Value::Bool(r));
                    }
                    Op::Eq | Op::Ne => {
                        let b = pop!();
                        let a = top!();
                        let r = match (a, b) {
                            (Value::Number(x), Value::Number(y)) => x == y,
                            _ => tri!(self.slow_loose_eq(a, b)),
                        };
                        set_top!(Value::Bool(r == matches!(op, Op::Eq)));
                    }
                    Op::StrictEq | Op::StrictNe => {
                        let b = pop!();
                        let a = top!();
                        let r = match (a, b) {
                            (Value::Number(x), Value::Number(y)) => x == y,
                            _ => tri!(self.strict_equals(a, b)),
                        };
                        set_top!(Value::Bool(r == matches!(op, Op::StrictEq)));
                    }
                    Op::In => {
                        let r = tri!(self.slow_in());
                        self.stack.push(Value::Bool(r));
                    }
                    Op::Instanceof => {
                        let r = tri!(self.slow_instanceof());
                        self.stack.push(Value::Bool(r));
                    }
                    Op::Neg => {
                        let a = top!();
                        let r = match a {
                            Value::Number(n) => Value::Number(-n),
                            _ => tri!(self.numeric_neg(a)),
                        };
                        set_top!(r);
                    }
                    Op::Plus | Op::ToNumeric => {
                        let a = top!();
                        let r = match a {
                            Value::Number(_) => a,
                            _ if matches!(op, Op::Plus) => Value::Number(tri!(self.to_number(a))),
                            _ => tri!(self.to_numeric(a)),
                        };
                        set_top!(r);
                    }
                    Op::Not => {
                        let a = top!();
                        let b = self.to_boolean(a);
                        set_top!(Value::Bool(!b));
                    }
                    Op::BitNot => {
                        let a = top!();
                        let r = match a {
                            Value::Number(n) => Value::Number(!to_int32(n) as f64),
                            _ => tri!(self.numeric_not(a)),
                        };
                        set_top!(r);
                    }
                    Op::ToStr => {
                        let a = pop!();
                        let s = tri!(self.to_string(a));
                        self.stack.push(Value::String(s));
                    }
                    Op::Typeof => {
                        let a = pop!();
                        let t = self.typeof_str(a);
                        let s = tri!(self.new_str(t));
                        self.stack.push(s);
                    }
                    Op::Inc | Op::Dec => {
                        let a = top!();
                        let r = match a {
                            Value::Number(n) => Value::Number(if matches!(op, Op::Inc) { n + 1.0 } else { n - 1.0 }),
                            _ => tri!(self.numeric_step(a, matches!(op, Op::Inc))),
                        };
                        set_top!(r);
                    }

                    // ---- control
                    Op::Jump(t) => {
                        self.heap.budget.turn();
                        pc = t as usize
                    }
                    Op::JumpIfFalse(t) => {
                        let v = pop!();
                        if !self.to_boolean(v) {
                            pc = t as usize;
                        }
                    }
                    Op::JumpIfTrue(t) => {
                        let v = pop!();
                        if self.to_boolean(v) {
                            self.heap.budget.turn();
                            pc = t as usize;
                        }
                    }
                    Op::JumpIfFalseKeep(t) => {
                        let v = *self.stack.last().expect("a value");
                        if !self.to_boolean(v) {
                            pc = t as usize;
                        } else {
                            pop!();
                        }
                    }
                    Op::JumpIfTrueKeep(t) => {
                        let v = *self.stack.last().expect("a value");
                        if self.to_boolean(v) {
                            pc = t as usize;
                        } else {
                            pop!();
                        }
                    }
                    Op::JumpIfNotUndef(t) => {
                        let v = pop!();
                        if !matches!(v, Value::Undefined) {
                            pc = t as usize;
                        }
                    }
                    Op::JumpIfNotNullishKeep(t) => {
                        let v = *self.stack.last().expect("a value");
                        if !matches!(v, Value::Undefined | Value::Null) {
                            pc = t as usize;
                        } else {
                            pop!();
                        }
                    }
                    Op::TryEnter(t) | Op::TryEnterBelow(t) => {
                        // The `for-of` handler wants the stack as it was before the value
                        // `IterNext` just pushed.
                        let sp = self.stack.len() - usize::from(matches!(op, Op::TryEnterBelow(_)));
                        if self.handlers.len() == self.handlers_counted {
                            tri!(self.one_more_handler());
                        }
                        let env = self.frames.last().expect("a frame").env;
                        self.handlers.push(Handler {
                            pc: t,
                            sp: sp as u32,
                            env,
                        });
                    }
                    Op::TryLeave => {
                        self.handlers.pop();
                    }
                    Op::EndFinally(table) => {
                        let kind = match pop!() {
                            Value::Number(n) => n as u32,
                            _ => unreachable!("a completion kind"),
                        };
                        let value = pop!();
                        match kind {
                            KIND_NORMAL => {}
                            KIND_THROW => tri!(Err::<(), Ex>(Ex::Throw(value))),
                            _ => {
                                let action = fin_action(&code, table, kind);
                                let open = self.handlers.len();
                                self.handlers.truncate(open - action.leave as usize);
                                let f = self.frames.last_mut().expect("a frame");
                                for _ in 0..action.envs {
                                    let e = f.env.expect("a scope is open");
                                    f.env = self.heap.env_parent(e);
                                }
                                let n = self.stack.len();
                                self.stack.truncate(n - action.drop as usize);
                                if action.keep {
                                    self.stack.push(value);
                                    self.stack.push(Value::Number(kind as f64));
                                }
                                if action.goto == GOTO_RETURN {
                                    let value = tri!(self.before_return(value));
                                    let f = self.frames.pop().expect("a frame");
                                    self.handlers.truncate(f.handlers);
                                    let v = construct_ret!(&f, value);
                                    self.stack.truncate(f.ret_sp);
                                    if self.frames.len() < entry {
                                        return Ok(v);
                                    }
                                    self.deliver(f.ret_sp, v);
                                    continue 'frames;
                                }
                                pc = action.goto as usize;
                            }
                        }
                    }
                    // ---- fused ops (see fuse.rs)
                    Op::BinK(bk, c) => {
                        pc += 1;
                        if let Some(v @ Value::Number(_)) = self.stack.last_mut() {
                            if let Value::Number(x) = *v {
                                *v = match bk {
                                    Bk::Add | Bk::Sub | Bk::Mul | Bk::Div | Bk::Rem => Value::Number(arith(bk, x, c)),
                                    _ => Value::Bool(cmp_num(bk, x, c)),
                                };
                            }
                            continue;
                        }
                        let a = top!();
                        let r = tri!(self.bin_apart(bk, a, Value::Number(c)));
                        set_top!(r);
                    }
                    Op::JNotK(bk, c, t) => {
                        let ok = match pop!() {
                            Value::Number(x) => cmp_num(bk, x, c),
                            a => tri!(self.cmp_apart(bk, a, Value::Number(c))),
                        };
                        if !ok {
                            pc = t as usize;
                        } else {
                            pc += 2;
                        }
                    }
                    Op::JNot(bk, t) => {
                        let b = pop!();
                        let a = pop!();
                        let ok = match (a, b) {
                            (Value::Number(x), Value::Number(y)) => cmp_num(bk, x, y),
                            // Strict (in)equality runs no user code; the relational operators may.
                            _ if matches!(bk, Bk::StrictEq | Bk::StrictNe) => tri!(self.cmp_apart(bk, a, b)),
                            _ => tri!(self.cmp_rooted(bk, a, b)),
                        };
                        if !ok {
                            pc = t as usize;
                        } else {
                            pc += 1;
                        }
                    }
                    Op::LocalBinK(bk, s, c) => {
                        let r = match self.stack[base + s as usize] {
                            Value::Number(x) => Value::Number(arith(bk, x, c)),
                            a => tri!(self.bin_apart(bk, a, Value::Number(c))),
                        };
                        self.stack.push(r);
                        pc += 2;
                    }
                    Op::SetGlobalPop(a, st) => {
                        let v = pop!();
                        tri!(self.global_set(a, v, st));
                        pc += 1;
                    }
                    Op::SetLocalPop(s) => {
                        let v = pop!();
                        self.stack[base + s as usize] = v;
                        pc += 1;
                    }
                    Op::SetPropPop(a, ic) => {
                        pc += 1;
                        let ic = &this_code.ics[ic as usize];
                        if let [.., o, v] = self.stack.as_slice() {
                            if self.heap.prop_store(o, v, ic) {
                                let n = self.stack.len();
                                self.stack.truncate(n - 2);
                                continue;
                            }
                        }
                        let v = pop!();
                        let o = pop!();
                        tri!(self.put_prop_ic(o, a, v, ic, this_code.strict));
                    }
                    Op::GetGlobal2(a, b) => {
                        let v = global!(a);
                        self.stack.push(v);
                        if let Some(&w) = self.heap.cached_global(b) {
                            if self.heap.budget.step_ahead(1) {
                                self.stack.push(w);
                                pc += 1;
                            }
                        }
                    }
                    Op::GetGlobalUndef(a) => {
                        let v = global!(a);
                        self.stack.push(v);
                        if self.heap.budget.step_ahead(1) {
                            self.stack.push(Value::Undefined);
                            pc += 1;
                        }
                    }
                    Op::GetGlobalElemL(a, i) => {
                        let o = global!(a);
                        let v = self.heap.elem_hit(&o, &self.stack[base + i as usize]);
                        if !v.is_empty() && self.heap.budget.step_ahead(2) {
                            self.stack.push(v);
                            pc += 2;
                        } else {
                            self.stack.push(o);
                        }
                    }
                    Op::StepGlobal(a, up, more) => match self.heap.cached_number(a) {
                        Some(n) if self.heap.budget.step_ahead(u64::from(more) - 1) => {
                            let v = Value::Number(if up { n + 1.0 } else { n - 1.0 });
                            self.heap.set_cached_global(a, v);
                            if more == STEP_KEEPS {
                                self.stack.push(Value::Number(n));
                            }
                            pc += more as usize;
                        }
                        _ => {
                            let v = global!(a);
                            self.stack.push(v);
                        }
                    },
                    Op::GetGlobalMethod(g, a, ic) => {
                        let o = global!(g);
                        let ic = &this_code.ics[ic as usize];
                        let (v, visited) = self.heap.prop_hit(&o, ic);
                        if !v.is_empty() && self.heap.budget.step_ahead(3 + visited) {
                            self.stack.extend_from_slice(&[v, o]);
                            pc += 3;
                            continue;
                        }
                        self.stack.push(o);
                        if self.heap.budget.step_ahead(2) {
                            pc += 2;
                            // Twice, as `Dup` leaves it: a getter's frame begins above both, and that counts.
                            self.stack.push(o);
                            let v = tri!(self.get_prop_ic(o, a, ic));
                            set_top!(v);
                            if self.heap.budget.step_ahead(1) {
                                let n = self.stack.len();
                                self.stack.swap(n - 2, n - 1);
                                pc += 1;
                            }
                        }
                    }
                    Op::JNotGG(bk, a, b, t) => {
                        let v = global!(a);
                        match (v, self.heap.cached_global(b).copied()) {
                            (Value::Number(x), Some(Value::Number(y))) if self.heap.budget.step_ahead(2) => {
                                pc = if cmp_num(bk, x, y) { pc + 3 } else { t as usize };
                            }
                            _ => self.stack.push(v),
                        }
                    }
                    Op::GetGlobalProp(g, a, ic) => {
                        let o = global!(g);
                        let ic = &this_code.ics[ic as usize];
                        let (mut v, visited) = self.heap.prop_hit(&o, ic);
                        if v.is_empty() || !self.heap.budget.spend(visited) {
                            v = tri!(self.get_prop_ic(o, a, ic));
                        }
                        self.stack.push(v);
                        pc += 1;
                    }
                    Op::GetLocalProp(s, a, ic) => {
                        let ic = &this_code.ics[ic as usize];
                        let (mut v, visited) = self.heap.prop_hit(&self.stack[base + s as usize], ic);
                        if v.is_empty() || !self.heap.budget.spend(visited) {
                            v = tri!(self.get_prop_ic(self.stack[base + s as usize], a, ic));
                        }
                        self.stack.push(v);
                        pc += 1;
                    }
                    Op::StepLocal(s, up, rest) => {
                        let i = base + s as usize;
                        match &mut self.stack[i] {
                            Value::Number(n) => *n += if up { 1.0 } else { -1.0 },
                            a => {
                                let a = *a;
                                self.stack[i] = tri!(self.numeric_step(a, up));
                            }
                        }
                        pc += rest as usize;
                    }
                    Op::JNotLL(bk, a, b, t) => {
                        let (x, y) = (&self.stack[base + a as usize], &self.stack[base + b as usize]);
                        let ok = match (x, y) {
                            (Value::Number(x), Value::Number(y)) => cmp_num(bk, *x, *y),
                            // Both operands stay in their local slots, so a collection that user
                            // code triggers keeps them.
                            _ => tri!(self.cmp_apart(bk, *x, *y)),
                        };
                        if !ok {
                            pc = t as usize;
                        } else {
                            pc += 3;
                        }
                    }
                    Op::LocalBinL(bk, a, b) => {
                        let (x, y) = (&self.stack[base + a as usize], &self.stack[base + b as usize]);
                        let r = match (x, y) {
                            (Value::Number(x), Value::Number(y)) => Value::Number(arith(bk, *x, *y)),
                            _ => tri!(self.bin_apart(bk, *x, *y)),
                        };
                        self.stack.push(r);
                        pc += 2;
                    }
                    Op::GetLocal2(a, b) => {
                        let (x, y) = (self.stack[base + a as usize], self.stack[base + b as usize]);
                        self.stack.extend_from_slice(&[x, y]);
                        pc += 1;
                    }
                    Op::LocalElemL(a, i) => {
                        let (o, k) = (&self.stack[base + a as usize], &self.stack[base + i as usize]);
                        let mut v = self.heap.elem_hit(o, k);
                        if v.is_empty() || !self.heap.budget.spend(1) {
                            v = tri!(self.elem_read_slow(*o, *k));
                        }
                        self.stack.push(v);
                        pc += 2;
                    }
                    Op::ElemL(i) => {
                        let n = self.stack.len() - 1;
                        let (o, k) = (&self.stack[n], &self.stack[base + i as usize]);
                        let mut v = self.heap.elem_hit(o, k);
                        if v.is_empty() || !self.heap.budget.spend(1) {
                            v = tri!(self.elem_read_slow(*o, *k));
                        }
                        set_top!(v);
                        pc += 1;
                    }
                    Op::SetElemPop => {
                        pc += 1;
                        if let [.., o, k, v] = self.stack.as_slice() {
                            if self.heap.elem_store(o, k, v) {
                                let n = self.stack.len();
                                self.stack.truncate(n - 3);
                                continue;
                            }
                        }
                        let v = pop!();
                        let k = pop!();
                        let o = pop!();
                        tri!(self.elem_write_slow(o, k, v, this_code.strict));
                    }
                    Op::BinSetLocal(bk, s) => {
                        pc += 2;
                        if let Some((x, y)) = two_numbers(&self.stack) {
                            let n = self.stack.len();
                            self.stack.truncate(n - 2);
                            self.stack[base + s as usize] = Value::Number(arith(bk, x, y));
                            continue;
                        }
                        let y = pop!();
                        let x = pop!();
                        self.stack[base + s as usize] = tri!(self.slow_bin_rooted(bk, x, y));
                    }
                    // ---- pairs (see `fuse::pair`): `step_ahead` before anything of the second part
                    Op::StepLocalJump(s, up, rest, t) => {
                        let i = base + s as usize;
                        match &mut self.stack[i] {
                            Value::Number(n) => *n += if up { 1.0 } else { -1.0 },
                            a => {
                                let a = *a;
                                self.stack[i] = tri!(self.numeric_step(a, up));
                            }
                        }
                        if self.heap.budget.step_ahead(1) {
                            self.heap.budget.turn();
                            pc = t as usize;
                        } else {
                            pc += rest as usize;
                        }
                    }
                    Op::PopJump(t) => {
                        pop!();
                        if self.heap.budget.step_ahead(1) {
                            self.heap.budget.turn();
                            pc = t as usize;
                        }
                    }
                    Op::DupProp(_, ic) => {
                        let o = top!();
                        let (v, visited) = self.heap.prop_hit(&o, &this_code.ics[ic as usize]);
                        if !v.is_empty() && self.heap.budget.step_ahead(1 + visited) {
                            self.stack.push(v);
                            pc += 1;
                        } else {
                            self.stack.push(o);
                        }
                    }
                    Op::Method(_, ic) => {
                        let o = top!();
                        let (v, visited) = self.heap.prop_hit(&o, &this_code.ics[ic as usize]);
                        if !v.is_empty() && self.heap.budget.step_ahead(2 + visited) {
                            set_top!(v);
                            pc += 2;
                        }
                        self.stack.push(o);
                    }
                    Op::LocalDupProp(s, _, ic) => {
                        let o = self.stack[base + s as usize];
                        let (v, visited) = self.heap.prop_hit(&o, &this_code.ics[ic as usize]);
                        if !v.is_empty() && self.heap.budget.step_ahead(2 + visited) {
                            self.stack.extend_from_slice(&[o, v]);
                            pc += 2;
                        } else {
                            self.stack.push(o);
                        }
                    }
                    Op::LocalMethod(s, _, ic) => {
                        let o = self.stack[base + s as usize];
                        let (v, visited) = self.heap.prop_hit(&o, &this_code.ics[ic as usize]);
                        if !v.is_empty() && self.heap.budget.step_ahead(3 + visited) {
                            self.stack.extend_from_slice(&[v, o]);
                            pc += 3;
                        } else {
                            self.stack.push(o);
                        }
                    }
                    Op::BinL(bk, s) => {
                        let b = self.stack[base + s as usize];
                        if let (Some(Value::Number(x)), Value::Number(y)) = (self.stack.last_mut(), b) {
                            if self.heap.budget.step_ahead(1) {
                                *x = arith(bk, *x, y);
                                pc += 1;
                                continue;
                            }
                        }
                        self.stack.push(b);
                    }
                    Op::JNotL(bk, s, t) => {
                        let b = self.stack[base + s as usize];
                        if let (Some(Value::Number(x)), Value::Number(y)) = (self.stack.last(), b) {
                            let ok = cmp_num(bk, *x, y);
                            if self.heap.budget.step_ahead(1) {
                                pop!();
                                pc = if ok { pc + 2 } else { t as usize };
                                continue;
                            }
                        }
                        self.stack.push(b);
                    }
                    Op::LocalBinLSet(bk, a, b, d) => {
                        let (x, y) = (&self.stack[base + a as usize], &self.stack[base + b as usize]);
                        let r = match (x, y) {
                            (Value::Number(x), Value::Number(y)) => Value::Number(arith(bk, *x, *y)),
                            _ => tri!(self.bin_apart(bk, *x, *y)),
                        };
                        if self.heap.budget.step_ahead(1) {
                            self.stack[base + d as usize] = r;
                            pc += 4;
                        } else {
                            self.stack.push(r);
                            pc += 2;
                        }
                    }
                    Op::ElemL2(i, j) => {
                        let n = self.stack.len() - 1;
                        let (o, k) = (&self.stack[n], &self.stack[base + i as usize]);
                        let inner = self.heap.elem_hit(o, k);
                        let v = self.heap.elem_hit(&inner, &self.stack[base + j as usize]);
                        if !v.is_empty() && self.heap.budget.step_ahead(3) {
                            set_top!(v);
                            pc += 3;
                            continue;
                        }
                        let v = if !inner.is_empty() && self.heap.budget.spend(1) {
                            inner
                        } else {
                            tri!(self.elem_read_slow(*o, *k))
                        };
                        set_top!(v);
                        pc += 1;
                    }
                    Op::LocalElemL2(a, i, j) => {
                        let (o, k) = (&self.stack[base + a as usize], &self.stack[base + i as usize]);
                        let inner = self.heap.elem_hit(o, k);
                        let v = self.heap.elem_hit(&inner, &self.stack[base + j as usize]);
                        if !v.is_empty() && self.heap.budget.step_ahead(3) {
                            self.stack.push(v);
                            pc += 4;
                            continue;
                        }
                        let v = if !inner.is_empty() && self.heap.budget.spend(1) {
                            inner
                        } else {
                            tri!(self.elem_read_slow(*o, *k))
                        };
                        self.stack.push(v);
                        pc += 2;
                    }
                    Op::JStrictEq(t) => {
                        if let Some((x, y)) = two_numbers(&self.stack) {
                            if self.heap.budget.step_ahead(1) {
                                let n = self.stack.len();
                                self.stack.truncate(n - 2);
                                pc = if x == y {
                                    self.heap.budget.turn();
                                    t as usize
                                } else {
                                    pc + 1
                                };
                                continue;
                            }
                        }
                        let b = pop!();
                        let r = tri!(self.strict_equals(top!(), b));
                        set_top!(Value::Bool(r));
                    }
                    Op::PostStep(up) => match top!() {
                        Value::Number(x) => {
                            if self.heap.budget.step_ahead(2) {
                                self.stack.push(Value::Number(if up { x + 1.0 } else { x - 1.0 }));
                                pc += 2;
                            }
                        }
                        a => {
                            let r = tri!(self.to_numeric(a));
                            set_top!(r);
                        }
                    },
                    Op::ForInNext(t) => {
                        let Some(Value::Object(it)) = self.stack.last().copied() else {
                            unreachable!("an iterator")
                        };
                        match tri!(self.for_in_next(it)) {
                            Some(k) => self.stack.push(k),
                            None => pc = t as usize,
                        }
                    }
                }
            };
            self.frames.last_mut().expect("a frame").pc = pc;
            self.unwind(ex, entry)?;
        }
    }

    /// The template object of a tagged template site: the frozen array of the cooked pieces with a
    /// frozen `raw` array of the raw ones. It is made on the first evaluation and the same object
    /// every time after, for each site of each text, as long as its code is there.
    #[inline(never)]
    fn template_object(&mut self, code: &Rc<Code>, site: u32, first: usize) -> R<Value> {
        if let Some(&h) = self.heap.units.get(code.unit).templates.get(&site) {
            return Ok(Value::Object(h));
        }
        let flags = code.strs[first].clone();
        let n = flags.len();
        let texts = code.strs[first + 1..=first + 2 * n].iter();
        self.make_room(texts.map(|s| STR_BASE + SLOT_BYTES + s.mem_size()).sum());
        let mut cooked = Vec::with_capacity(n);
        let mut raw = Vec::with_capacity(n);
        for i in 0..n {
            let undefined = flags.unit(i) == u16::from(b'1');
            cooked.push(if undefined {
                Value::Undefined
            } else {
                Value::String(self.heap.new_str(code.strs[first + 1 + i].clone())?)
            });
            raw.push(Value::String(self.heap.new_str(code.strs[first + 1 + n + i].clone())?));
        }
        // No script runs until both are made, so nothing can collect what the locals hold.
        let raw = self.new_array(raw)?;
        let template = self.new_array(cooked)?;
        // It can from here on, as the lists of keys can be long.
        self.with_root(Value::Object(raw), |vm| {
            vm.with_root(Value::Object(template), |vm| {
                vm.finish_template(code, site, raw, template)
            })
        })
    }

    fn finish_template(&mut self, code: &Rc<Code>, site: u32, raw: Handle<Obj>, template: Handle<Obj>) -> R<Value> {
        self.set_integrity(raw, true)?;
        let raw_key = self.heap.intern_permanent("raw")?;
        self.define_data(
            template,
            Key::Atom(raw_key),
            Value::Object(raw),
            crate::shape::PropFlags::FROZEN_HIDDEN,
        )?;
        self.set_integrity(template, true)?;
        self.heap.budget.reserve(TEMPLATE_BYTES)?;
        self.heap.units.set_template(code.unit, site, template);
        Ok(Value::Object(template))
    }

    /// `base[k]` when `Heap::elem_hit` has no answer. A present element of a dense array is an own plain data
    /// property, so that one reads it without a key, a shape or the prototype chain. The operands must stay rooted
    /// (on the stack or in a local slot) while this runs.
    #[inline(never)]
    fn elem_read_slow(&mut self, base: Value, k: Value) -> R<Value> {
        match (base, k) {
            (Value::Object(h), Value::Number(n)) if super::ops::number_index(n).is_some() => {
                self.get_obj(h, Key::Index(n as u32), base)
            }
            (Value::Undefined | Value::Null | Value::Empty, _) => {
                let key = self.key_lenient(k)?;
                self.get_value(base, key)
            }
            _ => {
                let key = self.to_key_once(k)?;
                self.get_value(base, key)
            }
        }
    }

    /// `base[k] = v` when `Heap::elem_store` has not done it.
    #[inline(never)]
    fn elem_write_slow(&mut self, base: Value, k: Value, v: Value, strict: bool) -> R<()> {
        // A hole of a plain dense array or the place after its last element. `set_obj` finds the index on none of the
        // three objects it looks at and is charged for each.
        if let (Value::Object(h), Value::Number(n)) = (base, k) {
            if super::ops::number_index(n).is_some()
                && self.has_plain_array_protos(h)
                && self.heap.array_put(h, n as usize, v, 3)
            {
                return Ok(());
            }
        }
        let key = match (base, k) {
            (Value::Undefined | Value::Null | Value::Empty, _) => self.key_lenient(k)?,
            (_, Value::Object(_)) => self.key_rooted(k, &[base, v])?,
            // A collection can run for these too.
            (_, Value::String(h)) => match self.atom_of_small(h)? {
                Some(a) => self.key_of_atom(a),
                None => self.key_rooted(k, &[base, v])?,
            },
            (_, Value::BigInt(_)) => self.key_rooted(k, &[base, v])?,
            _ => self.to_key_once(k)?,
        };
        self.put_value(base, key, v, strict)
    }

    /// `to_key_once` of a value whose conversion runs script or a collection, for an operator that took its operands off the
    /// stack and still needs those in `live` afterwards.
    #[inline(never)]
    fn key_rooted(&mut self, k: Value, live: &[Value]) -> R<Key> {
        let keep = self.temp_roots.len();
        self.temp_roots.extend_from_slice(live);
        let key = self.to_key_once(k);
        self.temp_roots.truncate(keep);
        key
    }

    /// An arithmetic operator on operands the caller already took off the stack, one of them
    /// not a number: they go back on it while user code may run, so a collection keeps them.
    #[inline(never)]
    fn slow_bin_rooted(&mut self, bk: Bk, a: Value, b: Value) -> R<Value> {
        let n = self.stack.len();
        self.stack.push(a);
        self.stack.push(b);
        let r = self.bin_bk(bk, a, b);
        self.stack.truncate(n);
        r
    }

    /// The ops that are not worth inline space in `run_loop`. Returns a jump target.
    #[inline(never)]
    fn rare_op(&mut self, op: Op) -> R<Option<u32>> {
        match op {
            Op::GetIterator => {
                let v = self.stack.pop().expect("a value");
                let (it, next) = self.get_iterator(v)?;
                self.stack.push(it);
                self.stack.push(next);
            }
            Op::RegExp(site, super::code::BIGINT_SITE) => {
                let code = self.frames.last().expect("a frame").code.clone();
                let v = self.big_literal(&code.strs[site as usize])?;
                self.stack.push(v);
            }
            Op::RegExp(site, p) if p & super::code::TEMPLATE_SITE_BIT != 0 => {
                let code = self.frames.last().expect("a frame").code.clone();
                let v = self.template_object(&code, site, (p & !super::code::TEMPLATE_SITE_BIT) as usize)?;
                self.stack.push(v);
            }
            Op::RegExp(site, p) => {
                let code = self.frames.last().expect("a frame").code.clone();
                let r = self.regexp_from_literal(&code, site, p)?;
                self.stack.push(r);
            }
            Op::With(name, kind) => self.with_step(name, kind)?,
            Op::Dispose(step) => self.dispose_step(step)?,
            Op::DirectEval(argc, site) => {
                let done = self.direct_eval(argc, site)?;
                self.stack.push(Value::Bool(done));
            }
            Op::GetAsyncIterator => {
                let v = self.stack.pop().expect("a value");
                let (it, next) = self.get_async_iterator(v)?;
                self.stack.push(it);
                self.stack.push(next);
            }
            Op::AsyncIterCall => {
                let n = self.stack.len();
                let (it, next) = (self.stack[n - 2], self.stack[n - 1]);
                let r = self.call_value(next, it, &[])?;
                self.stack.push(r);
            }
            Op::AsyncIterStep(t) => {
                if self.async_iter_step()? {
                    return Ok(Some(t));
                }
            }
            Op::AsyncIterReturn(depth, skip) => {
                let it = self.stack[self.stack.len() - 2 - depth as usize];
                match self.async_iter_return(it, false)? {
                    Some(r) => self.stack.push(r),
                    None => return Ok(Some(skip)),
                }
            }
            Op::AsyncIterReturnQuiet(skip) => {
                let it = self.stack[self.stack.len() - 3];
                match self.async_iter_return(it, true)? {
                    Some(r) => self.stack.push(r),
                    None => return Ok(Some(skip)),
                }
            }
            Op::AsyncYsCall(ret_nomethod, nothrow) => {
                let n = self.stack.len();
                let (it, next, received, mode) = (
                    self.stack[n - 4],
                    self.stack[n - 3],
                    self.stack[n - 2],
                    self.stack[n - 1],
                );
                let m = match mode {
                    Value::Number(m) => m as u8,
                    _ => 0,
                };
                let method = match m {
                    0 => next,
                    1 => self.get_value(it, Key::Atom(self.atoms.throw))?,
                    _ => self.get_value(it, Key::Atom(self.atoms.ret))?,
                };
                if m != 0 && matches!(method, Value::Undefined | Value::Null) {
                    self.stack.pop();
                    return Ok(Some(if m == 2 { ret_nomethod } else { nothrow }));
                }
                let result = self.call_value(method, it, &[received])?;
                self.stack.truncate(n - 2);
                self.stack.push(mode);
                self.stack.push(result);
            }
            Op::AsyncYsStep(exit) => {
                let result = *self.stack.last().expect("a result");
                let Value::Object(ro) = result else {
                    let what = self.describe(result);
                    return Err(self.type_error(&format!("iterator result {what} is not an object")));
                };
                let done = self.get_obj(ro, Key::Atom(self.atoms.done), result)?;
                let done = self.to_boolean(done);
                let value = self.get_obj(ro, Key::Atom(self.atoms.value), result)?;
                *self.stack.last_mut().expect("a result") = value;
                if done {
                    return Ok(Some(exit));
                }
            }
            Op::AsyncYsUnwrap(lp) => {
                if !matches!(self.stack.last(), Some(Value::Number(m)) if *m == 2.0) {
                    return Ok(Some(lp));
                }
            }
            Op::AsyncYsFinish(ret) => {
                let n = self.stack.len();
                let mode = self.stack.remove(n - 2);
                if matches!(mode, Value::Number(m) if m == 2.0) {
                    return Ok(Some(ret));
                }
            }
            Op::AsyncYsNoThrow => {
                return Err(self.type_error("the iterator does not have a throw method"));
            }
            Op::AsyncIterCloseCheck => {
                let r = self.stack.pop().expect("a result");
                if !matches!(r, Value::Object(_)) {
                    return Err(self.type_error("iterator return result is not an object"));
                }
            }
            Op::IterNext(t) => {
                let n = self.stack.len();
                let (it, next) = (self.stack[n - 2], self.stack[n - 1]);
                match self.iterator_step_inline(it, next)? {
                    Some(v) => self.stack.push(v),
                    None => return Ok(Some(t)),
                }
            }
            Op::IterClose(skip) => {
                let it = self.stack[self.stack.len() - 2 - skip as usize];
                self.iterator_close_in(it, true)?;
            }
            Op::IterCloseThrow => {
                let n = self.stack.len();
                let (it, exc) = (self.stack[n - 3], self.stack[n - 1]);
                self.iterator_close_throw_in(it, exc, true)?;
            }
            Op::RequireCoercible => {
                let v = *self.stack.last().expect("a value");
                if matches!(v, Value::Undefined | Value::Null | Value::Empty) {
                    let what = if matches!(v, Value::Null) { "null" } else { "undefined" };
                    return Err(self.type_error(&format!("Cannot destructure '{what}' as it is {what}.")));
                }
            }
            Op::DStep(i, nx, dn) => {
                let v = self.d_step(i, nx, dn)?;
                self.stack.push(v);
            }
            Op::DRest(i, nx, dn) => self.d_rest(i, nx, dn)?,
            Op::DClose(i, dn) => self.d_close(i, dn)?,
            Op::DAbort(i, dn) => {
                let exc = *self.stack.last().expect("an exception");
                self.d_abort(i, dn, exc)?;
            }
            Op::ObjRest(src, n) => {
                let at = self.stack.len() - n as usize;
                // They stay on the stack: a collection can run when one is made a name.
                let keys: Vec<Value> = self.stack[at..].to_vec();
                let base = self.frames.last().expect("a frame").base;
                let from = self.stack[base + src as usize];
                let v = self.obj_rest(from, &keys)?;
                self.stack.truncate(at);
                self.stack.push(v);
            }
            Op::ObjSpread => {
                let src = self.stack.pop().expect("a value");
                let Some(Value::Object(dst)) = self.stack.last().copied() else {
                    unreachable!("an object")
                };
                self.copy_data_properties(dst, src, &[])?;
            }
            Op::Nip(n) => {
                let at = self.stack.len() - 1 - n as usize;
                self.stack.remove(at);
            }
            Op::DropOperands(skip, cells) => {
                let f = self.frames.last().expect("a frame");
                let floor = match self.handlers[f.handlers..].iter().rev().nth(skip as usize) {
                    Some(h) => h.sp as usize,
                    None => f.base + f.code.nlocals as usize,
                };
                let v = self.stack.pop().expect("a value");
                self.stack.truncate(floor + cells as usize);
                self.stack.push(v);
            }
            Op::Rot3 => {
                let n = self.stack.len();
                let a = self.stack.remove(n - 3);
                self.stack.push(a);
            }
            Op::ArraySpread => self.array_spread()?,
            Op::ToKey => {
                let k = self.stack.pop().expect("a value");
                let key = self.to_key_once(k)?;
                let v = match key {
                    Key::Atom(a) if !self.heap.atoms.is_symbol(a) => {
                        let name = self.heap.atom_chars(a).clone();
                        Value::String(self.new_str_in_room(name)?)
                    }
                    _ => self.key_value(key)?,
                };
                self.stack.push(v);
            }
            Op::SetFnName(prefix) => {
                // The prototype of a class lies on top of it.
                let n = self.stack.len() - usize::from(prefix == NAME_CLASS);
                let (key, f) = (self.stack[n - 2], self.stack[n - 1]);
                if let Value::Object(fo) = f {
                    self.name_function(fo, key, prefix)?;
                }
            }
            Op::InitGetter(a) | Op::InitSetter(a) => {
                let f = self.stack.pop().expect("a value");
                let Some(Value::Object(o)) = self.stack.last().copied() else {
                    unreachable!("an object")
                };
                let Value::Object(fo) = f else {
                    unreachable!("a function")
                };
                let (mut get, mut set) = self.heap.accessor_of(o, a).unwrap_or((None, None));
                if matches!(op, Op::InitGetter(_)) {
                    get = Some(fo);
                } else {
                    set = Some(fo);
                }
                let flags = PropFlags(PropFlags::ENUMERABLE | PropFlags::CONFIGURABLE);
                self.heap.define_accessor(o, a, get, set, flags)?;
            }
            Op::InitGetterElem | Op::InitSetterElem => {
                let f = self.stack.pop().expect("a value");
                let k = self.stack.pop().expect("a value");
                let Some(Value::Object(o)) = self.stack.last().copied() else {
                    unreachable!("an object")
                };
                let Value::Object(fo) = f else {
                    unreachable!("a function")
                };
                let key = self.key_rooted(k, &[f])?;
                let a = self.key_atom(key)?;
                let (mut get, mut set) = self.heap.accessor_of(o, a).unwrap_or((None, None));
                if matches!(op, Op::InitGetterElem) {
                    get = Some(fo);
                } else {
                    set = Some(fo);
                }
                let flags = PropFlags(PropFlags::ENUMERABLE | PropFlags::CONFIGURABLE);
                self.heap.define_accessor(o, a, get, set, flags).map_err(Ex::from)?;
            }
            Op::ClassDef(ci, has_heritage) => self.class_def(ci, has_heritage != 0)?,
            Op::ClassMember(kind, a) => {
                let f = self.stack.pop().expect("a value");
                let Some(Value::Object(t)) = self.stack.last().copied() else {
                    unreachable!("an object")
                };
                let key = self.key_of_atom(a);
                self.class_member(t, key, kind, f)?;
            }
            Op::ClassMemberElem(kind) => {
                let f = self.stack.pop().expect("a value");
                let k = self.stack.pop().expect("a value");
                let Some(Value::Object(t)) = self.stack.last().copied() else {
                    unreachable!("an object")
                };
                let key = self.key_rooted(k, &[f])?;
                self.class_member(t, key, kind, f)?;
            }
            Op::DefField => {
                let v = self.stack.pop().expect("a value");
                let k = self.stack.pop().expect("a value");
                let Some(Value::Object(o)) = self.stack.last().copied() else {
                    unreachable!("an object")
                };
                let key = self.key_rooted(k, &[v])?;
                // CreateDataPropertyOrThrow: a frozen `this`, or a non-configurable property such as a
                // class's own `prototype`, is a TypeError.
                if !self.define_own_property(o, key, &Desc::data(v, PropFlags::DEFAULT))? {
                    let k = self.key_text(key);
                    return Err(self.type_error(&format!("Cannot define property {k}, object is not extensible")));
                }
            }
            Op::NewPrivate => {
                let Some(Value::String(s)) = self.stack.pop() else {
                    unreachable!("a string")
                };
                let text = self.heap.flat(s)?;
                let a = self.heap.new_private(&text)?;
                self.stack.push(Value::Symbol(a));
            }
            Op::PrivGet => {
                let Some(Value::Symbol(a)) = self.stack.pop() else {
                    unreachable!("a private name")
                };
                let base = self.stack.pop().expect("a value");
                let v = self.private_get(base, a)?;
                self.stack.push(v);
            }
            Op::PrivSet => {
                let v = self.stack.pop().expect("a value");
                let Some(Value::Symbol(a)) = self.stack.pop() else {
                    unreachable!("a private name")
                };
                let base = self.stack.pop().expect("a value");
                self.private_set(base, a, v)?;
                self.stack.push(v);
            }
            Op::PrivIn => {
                let base = self.stack.pop().expect("a value");
                let Some(Value::Symbol(a)) = self.stack.pop() else {
                    unreachable!("a private name")
                };
                let Value::Object(h) = base else {
                    let name = self.heap.symbol_description_text(a);
                    return Err(self.type_error(&format!(
                        "Cannot use 'in' operator to search for '{name}' in a non-object"
                    )));
                };
                let has = self.heap.find_own(h, a).is_some();
                self.stack.push(Value::Bool(has));
            }
            Op::PrivDef(kind) => {
                let (get, set) = if kind == 2 {
                    let set = self.stack.pop().expect("a value");
                    (self.stack.pop().expect("a value"), set)
                } else {
                    (self.stack.pop().expect("a value"), Value::Undefined)
                };
                let Some(Value::Symbol(a)) = self.stack.pop() else {
                    unreachable!("a private name")
                };
                let Some(Value::Object(o)) = self.stack.last().copied() else {
                    unreachable!("an object")
                };
                if self.heap.find_own(o, a).is_some() {
                    let name = self.heap.symbol_description_text(a);
                    return Err(self.type_error(&format!("Cannot initialize {name} twice on the same object")));
                }
                // PrivateFieldAdd refuses a non-extensible object, though a private member is
                // not a property and nothing a script can list. A field is writable; a method
                // or accessor is not.
                if !self.heap.is_extensible(o) {
                    let name = self.heap.symbol_description_text(a);
                    return Err(self.type_error(&format!(
                        "Cannot define private member {name}, object is not extensible"
                    )));
                }
                match kind {
                    0 => self.heap.define(o, a, get, PropFlags(PropFlags::WRITABLE))?,
                    1 => self.heap.define(o, a, get, PropFlags(0))?,
                    _ => {
                        let pick = |v: Value| match v {
                            Value::Object(f) => Some(f),
                            _ => None,
                        };
                        self.heap.define_accessor(o, a, pick(get), pick(set), PropFlags(0))?;
                    }
                }
            }
            Op::ProtoOf => {
                let Some(Value::Object(o)) = self.stack.pop() else {
                    unreachable!("an object")
                };
                let p = match self.heap.proto_of(o) {
                    Some(p) => Value::Object(p),
                    None => Value::Null,
                };
                self.stack.push(p);
            }
            Op::SuperGetProp(a) => {
                let n = self.stack.len();
                let (proto, this) = (self.stack[n - 2], self.stack[n - 1]);
                let key = self.key_of_atom(a);
                let r = self.super_get(proto, key, this)?;
                self.stack.truncate(n - 2);
                self.stack.push(r);
            }
            Op::SuperGetElem => {
                let n = self.stack.len();
                let (proto, this, k) = (self.stack[n - 3], self.stack[n - 2], self.stack[n - 1]);
                let key = self.to_key_once(k)?;
                let r = self.super_get(proto, key, this)?;
                self.stack.truncate(n - 3);
                self.stack.push(r);
            }
            Op::SuperPrep => self.super_prep(),
            Op::SuperNt(n) => self.super_nt(n)?,
            Op::SuperBind => self.super_bind()?,
            Op::BodyDone => {
                let v = self.stack.pop().expect("a value");
                let r = self.before_return(v)?;
                self.stack.push(r);
            }
            Op::NewTarget => {
                let t = self.frame_new_target();
                self.stack.push(t);
            }
            Op::ThisChecked => {
                let t = self.frames.last().expect("a frame").this;
                if matches!(t, Value::Empty) {
                    return Err(self.no_super_call());
                }
                self.stack.push(t);
            }
            Op::MakeArguments(mapped) => {
                let list = self.stack.pop().expect("the arguments array");
                // The array is dropped from the stack now: keep it alive until the object holds a copy.
                let keep = self.temp_roots.len();
                self.temp_roots.push(list);
                let r = self.make_arguments(list, mapped);
                self.temp_roots.truncate(keep);
                let o = r?;
                self.stack.push(o);
            }

            Op::ImportCall => {
                let n = self.stack.len();
                let promise = self.import_call(self.stack[n - 2], self.stack[n - 1])?;
                self.stack.truncate(n - 2);
                self.stack.push(promise);
            }
            Op::ImportMeta => {
                let meta = self.import_meta()?;
                self.stack.push(meta);
            }
            Op::GetImport(h, i, a) => {
                let env = self.env_at(self.frames.last().expect("a frame").env, h);
                let Some(v) = self.import_value(env, i as usize) else {
                    self.pay_for_message(self.heap.atom_chars(a).len())?;
                    let n = self.atom_text(a);
                    return Err(self.reference_error(&format!("{n} is not initialized")));
                };
                self.stack.push(v);
            }
            Op::ConstAssign(_) => {
                let e = self.type_error("Assignment to constant variable.");
                return Err(e);
            }
            Op::SuperDelete => {
                return Err(self.reference_error("Unsupported reference to 'super'"));
            }
            Op::BadTarget => return Err(self.reference_error("Invalid left-hand side in assignment")),
            Op::SuperGetKeep => {
                let n = self.stack.len();
                let (proto, this, k) = (self.stack[n - 3], self.stack[n - 2], self.stack[n - 1]);
                let key = self.to_key_once(k)?;
                let r = self.super_get(proto, key, this)?;
                self.stack.push(r);
            }
            Op::SuperSet(mode) => {
                // The four values stay on the stack (rooted) while a setter may run.
                let n = self.stack.len();
                let (proto, this, k, v, kept) = if mode & 2 == 0 {
                    (
                        self.stack[n - 4],
                        self.stack[n - 3],
                        self.stack[n - 2],
                        self.stack[n - 1],
                        true,
                    )
                } else {
                    (
                        self.stack[n - 3],
                        self.stack[n - 2],
                        self.stack[n - 1],
                        self.stack[n - 4],
                        false,
                    )
                };
                // The name is needed for the message after a proxy's trap has run.
                let atoms = self.key_mark();
                let done = self.super_set(proto, this, k, v, mode & 1 != 0);
                self.unroot_atoms(atoms);
                done?;
                self.stack.truncate(n - 4);
                if kept {
                    self.stack.push(v);
                }
            }
            Op::TypeofGlobal(a) => {
                let v = self.global_find(a)?.unwrap_or(Value::Undefined);
                let t = self.typeof_str(v);
                let s = (self.new_str(t))?;
                self.stack.push(s);
            }
            Op::DeleteGlobal(a) => {
                let r = if self.heap.get_own(self.global_lex, a).is_some() {
                    false
                } else {
                    let key = self.key_of_atom(a);
                    let g = self.global;
                    (self.delete_property(g, key))?
                };
                self.stack.push(Value::Bool(r));
            }
            // `check_global_decls` has seen that the names of these can be declared.
            Op::DeclGlobalVar(a) => {
                let g = self.global;
                if self.heap.get_own(g, a).is_none() {
                    let flags = PropFlags(PropFlags::WRITABLE | PropFlags::ENUMERABLE);
                    (self.heap.define(g, a, Value::Undefined, flags).map_err(Ex::from))?;
                }
            }
            Op::DeclBlockFn(a, deletable) => {
                let g = self.global;
                let there = self.heap.get_own(g, a).is_some();
                let ok = self.heap.get_own(self.global_lex, a).is_none() && (there || self.heap.is_extensible(g));
                if ok && !there {
                    let fixed = PropFlags(PropFlags::WRITABLE | PropFlags::ENUMERABLE);
                    let flags = if deletable { PropFlags::DEFAULT } else { fixed };
                    self.heap.define(g, a, Value::Undefined, flags)?;
                }
                self.stack.push(Value::Bool(ok));
            }
            Op::DeclGlobalFn(a) => {
                let f = self.stack.pop().expect("a value");
                let g = self.global;
                let flags = PropFlags(PropFlags::WRITABLE | PropFlags::ENUMERABLE);
                match self.heap.get_own(g, a) {
                    Some((_, old)) if !old.configurable() => {
                        (self.heap.set(g, a, f).map(|_| ()).map_err(Ex::from))?;
                    }
                    _ => (self.heap.define(g, a, f, flags).map_err(Ex::from))?,
                }
            }
            Op::DeclGlobalLex(a, is_const) => {
                let flags = if is_const {
                    PropFlags(0)
                } else {
                    PropFlags(PropFlags::WRITABLE)
                };
                (self
                    .heap
                    .define(self.global_lex, a, Value::Empty, flags)
                    .map_err(Ex::from))?;
            }
            Op::InitGlobalLex(a) => {
                let v = self.stack.pop().expect("a value");
                let flags = self
                    .heap
                    .get_own(self.global_lex, a)
                    .map_or(PropFlags(PropFlags::WRITABLE), |(_, f)| f);
                (self.heap.define(self.global_lex, a, v, flags).map_err(Ex::from))?;
            }

            Op::DeleteProp(a) => {
                let strict = self.frames.last().expect("a frame").code.strict;
                let base = self.stack.pop().expect("a value");
                let r = (self.delete_op(base, Key::Atom(a), strict))?;
                self.stack.push(Value::Bool(r));
            }
            Op::DeleteElem => {
                let strict = self.frames.last().expect("a frame").code.strict;
                let k = self.stack.pop().expect("a value");
                let base = self.stack.pop().expect("a value");
                let key = self.key_rooted(k, &[base])?;
                let r = (self.delete_op(base, key, strict))?;
                self.stack.push(Value::Bool(r));
            }
            Op::ArrayHole => {
                let Some(Value::Object(arr)) = self.stack.last().copied() else {
                    unreachable!("an array")
                };
                let n = self.heap.array_len(arr);
                (self.heap.array_resize(arr, n + 1).map_err(Ex::from))?;
            }
            Op::InitProto => {
                let v = self.stack.pop().expect("a value");
                let Some(Value::Object(o)) = self.stack.last().copied() else {
                    unreachable!("an object")
                };
                match v {
                    Value::Object(p) => self.heap.set_proto(o, Some(p)),
                    Value::Null => self.heap.set_proto(o, None),
                    _ => {}
                }
            }
            Op::ForInPrep => {
                let v = self.stack.pop().expect("a value");
                let it = (self.for_in_prep(v))?;
                self.stack.push(it);
            }
            _ => unreachable!("not a rare op"),
        }
        Ok(None)
    }

    /// `[heritage] -> ctor proto`: the constructor and prototype object of a class.
    #[inline(never)]
    fn class_def(&mut self, ci: u32, has_heritage: bool) -> R<()> {
        let (parent_proto, ctor_parent) = if has_heritage {
            let h = *self.stack.last().expect("a value");
            let r = match h {
                Value::Null => (None, self.realm.function_proto),
                Value::Object(ho) if self.is_constructor(ho) => {
                    match self.get_obj(ho, Key::Atom(self.atoms.prototype), h)? {
                        Value::Object(p) => (Some(p), ho),
                        Value::Null => (None, ho),
                        _ => {
                            return Err(self.type_error("Class extends value does not have valid prototype property"));
                        }
                    }
                }
                _ => {
                    let d = self.describe(h);
                    return Err(self.type_error(&format!("Class extends value {d} is not a constructor or null")));
                }
            };
            self.stack.pop();
            r
        } else {
            (Some(self.realm.object_proto), self.realm.function_proto)
        };
        let code = self.heap.units.code(ci).clone();
        if code.long_name {
            // The heritage is off the stack.
            let parent = parent_proto.map_or(Value::Undefined, Value::Object);
            self.with_root(Value::Object(ctor_parent), |vm| {
                vm.with_root(parent, |vm| {
                    vm.room_for_name(&code);
                    Ok(())
                })
            })?;
        }
        let env = self.frames.last().expect("a frame").env;
        let proto = self.heap.new_object(parent_proto)?;
        let Value::Object(f) = self.closure_of(&code, ci, env)? else {
            unreachable!("a closure")
        };
        self.heap.set_proto(f, Some(ctor_parent));
        self.heap
            .define(f, self.atoms.prototype, Value::Object(proto), PropFlags(0))?;
        let hidden = PropFlags(PropFlags::WRITABLE | PropFlags::CONFIGURABLE);
        self.heap
            .define(proto, self.atoms.constructor, Value::Object(f), hidden)?;
        self.stack.push(Value::Object(f));
        self.stack.push(Value::Object(proto));
        Ok(())
    }

    /// Define a method (kind 0), getter (1) or setter (2) of a class: not enumerable. A property
    /// that cannot be redefined (`static prototype() {}` is refused earlier, `static ['prototype']()`
    /// only now) is a TypeError.
    fn class_member(&mut self, t: Handle<Obj>, key: Key, kind: u8, f: Value) -> R<()> {
        let d = match kind {
            0 => Desc::data(f, PropFlags(PropFlags::WRITABLE | PropFlags::CONFIGURABLE)),
            1 => Desc {
                get: Some(f),
                enumerable: Some(false),
                configurable: Some(true),
                ..Desc::default()
            },
            _ => Desc {
                set: Some(f),
                enumerable: Some(false),
                configurable: Some(true),
                ..Desc::default()
            },
        };
        if !self.define_own_property(t, key, &d)? {
            let k = self.key_text(key);
            return Err(self.type_error(&format!("Cannot redefine property: {k}")));
        }
        Ok(())
    }

    /// `super.key` with the receiver `this`, looked up from `proto` (the home object's prototype).
    fn super_get(&mut self, proto: Value, key: Key, this: Value) -> R<Value> {
        match proto {
            Value::Object(p) => self.get_obj(p, key, this),
            _ => {
                let k = self.key_text(key);
                Err(self.type_error(&format!("Cannot read properties of null (reading '{k}')")))
            }
        }
    }

    /// `SuperPrep`: the parent constructor, `[[GetPrototypeOf]]` of the active function, pushed
    /// twice (the lower copy stays under the call and `SuperBind` drops it). Whether it can be
    /// constructed is checked after the arguments are evaluated, as the specification orders it.
    #[inline(never)]
    fn super_prep(&mut self) {
        let callee = self.frames.last().expect("a frame").callee;
        let parent = match callee {
            Value::Object(c) => self.heap.proto_of(c).map_or(Value::Null, Value::Object),
            _ => Value::Null,
        };
        self.stack.push(parent);
        self.stack.push(parent);
    }

    /// `SuperNt(n)`: the parent (with `n` values above it) must be a constructor; the `New` that
    /// follows constructs it with this frame's `new.target`, passed on through `pending_nt`.
    #[inline(never)]
    fn super_nt(&mut self, n: u32) -> R<()> {
        if n & SUPER_CELL_BIND != 0 {
            return self.super_cell_bind(n as u16);
        }
        let at = self.stack.len() - (n & !SUPER_CELL) as usize - 1;
        if !matches!(self.stack[at], Value::Object(h) if self.is_constructor(h)) {
            return Err(self.type_error("Super constructor is not a constructor"));
        }
        let nt = if n & SUPER_CELL != 0 {
            self.stack[at - 2]
        } else {
            self.frame_new_target()
        };
        self.pending_nt = self.unbound_new_target(self.stack[at], nt)?;
        Ok(())
    }

    /// The end of a `super(...)` that binds the `this` in the constructor's scope, `hops` up.
    #[inline(never)]
    fn super_cell_bind(&mut self, hops: u16) -> R<()> {
        self.pending_nt = Value::Undefined;
        let n = self.stack.len();
        let r = self.stack[n - 1];
        let env = self.env_at(self.frames.last().expect("a frame").env, hops);
        if !self.heap.env_get(env, 0).is_empty() {
            return Err(self.reference_error("Super constructor may only be called once"));
        }
        self.heap.env_set(env, 0, r);
        self.stack.truncate(n - 3);
        self.stack.push(r);
        Ok(())
    }

    /// `SuperBind`: the parent's result becomes this frame's `this`, once.
    #[inline(never)]
    fn super_bind(&mut self) -> R<()> {
        // A parent that did not take it (a built-in) leaves the new target behind.
        self.pending_nt = Value::Undefined;
        let n = self.stack.len();
        let r = self.stack[n - 1];
        if !matches!(self.frames.last().expect("a frame").this, Value::Empty) {
            return Err(self.reference_error("Super constructor may only be called once"));
        }
        self.frames.last_mut().expect("a frame").this = r;
        self.stack.truncate(n - 2);
        self.stack.push(r);
        Ok(())
    }

    /// Before a plain async function or a generator returns `v`. When an async function runs inline on
    /// its caller's frame stack, settle its promise with `v` and return the promise instead, and make
    /// the frame an ordinary one so that the return that follows is a plain return. An inline
    /// generator ends here and never gets to that return: the op below decides what to do with `v`.
    /// A body running on a nested loop (called from a native) keeps its value for `gen_run`.
    #[inline(never)]
    fn before_return(&mut self, v: Value) -> R<Value> {
        let f = self.frames.last_mut().expect("a frame");
        if f.kind & FK_INLINE == 0 {
            return Ok(v);
        }
        if f.kind & FK_GEN_BIT != 0 {
            self.switch = Switch::Return(v);
            return Err(Ex::Switch);
        }
        f.kind = 0;
        self.async_inline_done(v)
    }

    /// `base.#x`: the own private member `a` of `base`, or a TypeError if `base` lacks it.
    #[inline(never)]
    fn private_get(&mut self, base: Value, a: Atom) -> R<Value> {
        let missing = |vm: &mut Self| {
            let name = vm.heap.symbol_description_text(a);
            vm.type_error(&format!(
                "Cannot read private member {name} from an object whose class did not declare it"
            ))
        };
        let Value::Object(h) = base else {
            return Err(missing(self));
        };
        let Some((v, flags)) = self.heap.get_own(h, a) else {
            return Err(missing(self));
        };
        if !flags.accessor() {
            return Ok(v);
        }
        match self.heap.accessor_of(h, a) {
            Some((Some(getter), _)) => self.call_value(Value::Object(getter), base, &[]),
            _ => {
                let name = self.heap.symbol_description_text(a);
                Err(self.type_error(&format!("'{name}' was defined without a getter")))
            }
        }
    }

    /// `base.#x = v`.
    #[inline(never)]
    fn private_set(&mut self, base: Value, a: Atom, v: Value) -> R<()> {
        let name = self.heap.symbol_description_text(a);
        let Value::Object(h) = base else {
            return Err(self.type_error(&format!(
                "Cannot write private member {name} to an object whose class did not declare it"
            )));
        };
        let Some((idx, flags)) = self.heap.find_own(h, a) else {
            return Err(self.type_error(&format!(
                "Cannot write private member {name} to an object whose class did not declare it"
            )));
        };
        if flags.accessor() {
            return match self.heap.accessor_of(h, a) {
                Some((_, Some(setter))) => self.call_setter(setter, base, v),
                _ => Err(self.type_error(&format!("'{name}' was defined without a setter"))),
            };
        }
        if !flags.writable() {
            return Err(self.type_error(&format!("Private method '{name}' is not writable")));
        }
        self.heap.set_slot(h, idx, v);
        Ok(())
    }

    /// `base k -> base key`. A `base` of `null` or `undefined` is left to the read to
    /// reject, which the specification does before it converts the key.
    #[cold]
    #[inline(never)]
    fn convert_elem_key(&mut self) -> R<()> {
        let n = self.stack.len();
        let (base, k) = (self.stack[n - 2], self.stack[n - 1]);
        if !matches!(base, Value::Undefined | Value::Null) {
            let key = self.to_key_once(k)?;
            self.stack[n - 1] = self.key_value(key)?;
        }
        Ok(())
    }

    /// Give the function `f` the name its computed key `key` implies. Both are on the stack.
    fn name_function(&mut self, f: Handle<Obj>, key: Value, prefix: u8) -> R<()> {
        let prefix = match prefix {
            1 => "get ",
            2 => "set ",
            _ => "",
        };
        let (name, symbol) = match key {
            Value::Symbol(a) => (self.heap.atoms.symbol_description(a).cloned(), true),
            Value::String(s) => (Some(self.flat_in_room(s)?), false),
            _ => (None, false),
        };
        let name = match name {
            Some(c) if symbol => self.join_in_room(&[
                &Chars::from_text(prefix),
                &Chars::from_text("["),
                &c,
                &Chars::from_text("]"),
            ])?,
            Some(c) if prefix.is_empty() => self.new_str_in_room(c)?,
            Some(c) => self.join_in_room(&[&Chars::from_text(prefix), &c])?,
            None => self.heap.new_str_from(prefix)?,
        };
        let configurable = PropFlags(PropFlags::CONFIGURABLE);
        self.heap
            .define(f, self.atoms.name, Value::String(name), configurable)?;
        Ok(())
    }

    /// `... array ->  ... elements`: replace the array on top of the stack by its elements,
    /// as the arguments of a call. The count is capped so a huge spread can't flood the stack.
    #[inline(never)]
    fn spread_onto_stack(&mut self) -> R<u32> {
        let Some(Value::Object(arr)) = self.stack.pop() else {
            unreachable!("an array of arguments")
        };
        let n = self.heap.array_len(arr);
        if n > MAX_ARGS {
            return Err(self.range_error("too many arguments in a spread call"));
        }
        self.stack_room_beside(Value::Object(arr), n)?;
        for i in 0..n {
            let v = self.heap.array_get(arr, i);
            self.stack.push(v);
        }
        Ok(n as u32)
    }

    /// A key for an operation on `undefined`/`null`, where the key only appears in the message.
    fn key_lenient(&mut self, k: Value) -> R<Key> {
        match k {
            Value::Object(_) => Ok(Key::Atom(self.atoms.name)),
            other => self.to_key_once(other),
        }
    }

    fn delete_op(&mut self, base: Value, key: Key, strict: bool) -> R<bool> {
        match base {
            Value::Undefined | Value::Null | Value::Empty => {
                let k = self.key_text(key);
                Err(self.type_error(&format!("Cannot convert undefined or null to object (deleting '{k}')")))
            }
            Value::Object(h) => {
                let ok = self.delete_property(h, key)?;
                if !ok && strict {
                    let k = self.key_text(key);
                    return Err(self.type_error(&format!("Cannot delete property '{k}'")));
                }
                Ok(ok)
            }
            // The length and the units of a string are its own and cannot go.
            Value::String(s) => {
                let own = match key {
                    Key::Index(i) => i < self.heap.str_len(s),
                    Key::Atom(a) => a == self.atoms.length,
                };
                if own && strict {
                    let k = self.key_text(key);
                    return Err(self.type_error(&format!("Cannot delete property '{k}'")));
                }
                Ok(!own)
            }
            _ => Ok(true),
        }
    }

    #[allow(dead_code)]
    fn unused(&mut self, _: Hint, _: Trap) {}
}
