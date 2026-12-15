//! The register interpreter. It runs the frame on top of the call stack until
//! that frame calls or returns into a frame of the other kind (or an
//! exception unwinds into one), then hands control back to `run_loop`.
//!
//! Cost model: one unit of fuel per register instruction, charged before it
//! runs, exactly where the stack machine charges one per stack instruction.
//! Allocation fuel is unchanged. A program therefore uses fewer units on this
//! machine by exactly the instructions that lowering removed (pushes of locals
//! and constants, pops, moves into and out of the operand stack, and the
//! compare before a branch); it never uses more.

use super::ir::*;
use crate::arena::Handle;
use crate::chars::Chars;
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Value};
use crate::vm::ops::{js_pow, to_int32, to_uint32};
use crate::vm::{Ex, Handler, Key, Vm, R};

impl Vm {
    /// `Ok(Some(v))`: the entry frame returned `v`. `Ok(None)`: the top frame
    /// changed (call, return or unwind); the caller dispatches again.
    pub(in crate::vm) fn run_reg(&mut self, entry: usize) -> R<Option<Value>> {
        let (rc, mut pc, base, strict) = {
            let f = self.frames.last().expect("a frame is running");
            (f.reg.clone().expect("a register frame"), f.pc, f.base, f.code.strict)
        };
        macro_rules! reg {
            ($r:expr) => {
                self.stack[base + $r as usize]
            };
        }
        macro_rules! tri {
            ($e:expr) => {
                match $e {
                    Ok(v) => v,
                    Err(ex) => {
                        self.frames.last_mut().expect("a frame").pc = pc;
                        return match self.unwind(ex, entry) {
                            Ok(()) => Ok(None),
                            Err(e) => Err(e),
                        };
                    }
                }
            };
        }
        loop {
            tri!(self.heap.budget.charge(1).map_err(Ex::from));
            if self.heap.should_collect() {
                self.frames.last_mut().expect("a frame").pc = pc;
                self.collect();
            }
            let ins = rc.ops[pc];
            pc += 1;
            #[cfg(feature = "spike_count")]
            {
                self.dispatched += 1;
                let e = self.rhist.entry(std::mem::discriminant(&ins)).or_insert_with(|| {
                    let n = format!("{ins:?}");
                    (
                        n.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_string(),
                        0,
                    )
                });
                e.1 += 1;
            }
            match ins {
                RI::Undef(d) => reg!(d) = Value::Undefined,
                RI::Null(d) => reg!(d) = Value::Null,
                RI::Bool(d, b) => reg!(d) = Value::Bool(b),
                RI::Num(d, n) => reg!(d) = Value::Number(n),
                RI::Str(d, i) => {
                    let c: Chars = rc.strs[i as usize].clone();
                    let s = tri!(self.heap.new_str(c).map_err(Ex::from));
                    reg!(d) = Value::String(s);
                }
                RI::Empty(d) => reg!(d) = Value::Empty,
                RI::Mov(d, s) => reg!(d) = reg!(s),
                RI::This(d) => {
                    let t = self.frames.last().expect("a frame").this;
                    reg!(d) = t;
                }
                RI::Callee(d) => {
                    let c = self.frames.last().expect("a frame").callee;
                    reg!(d) = c;
                }
                RI::ChkMov(d, s, a) => {
                    let v = reg!(s);
                    if v.is_empty() {
                        let n = self.atom_text(a);
                        let e = self.reference_error(&format!("{n} is not initialized"));
                        tri!(Err::<(), Ex>(e));
                    }
                    reg!(d) = v;
                }
                RI::ChkInit(s, a) => {
                    if reg!(s).is_empty() {
                        let n = self.atom_text(a);
                        let e = self.reference_error(&format!("{n} is not initialized"));
                        tri!(Err::<(), Ex>(e));
                    }
                }

                // ---- scopes
                RI::GetEnv(d, h, i) => {
                    let env = self.env_at(self.frames.last().expect("a frame").env, h);
                    reg!(d) = self.heap.env_get(env, i as usize);
                }
                RI::GetEnvChk(d, h, i, a) => {
                    let env = self.env_at(self.frames.last().expect("a frame").env, h);
                    let v = self.heap.env_get(env, i as usize);
                    if v.is_empty() {
                        let n = self.atom_text(a);
                        let e = self.reference_error(&format!("{n} is not initialized"));
                        tri!(Err::<(), Ex>(e));
                    }
                    reg!(d) = v;
                }
                RI::SetEnv(s, h, i) => {
                    let env = self.env_at(self.frames.last().expect("a frame").env, h);
                    let v = reg!(s);
                    self.heap.env_set(env, i as usize, v);
                }
                RI::SetEnvChk(s, h, i, a) => {
                    let env = self.env_at(self.frames.last().expect("a frame").env, h);
                    if self.heap.env_get(env, i as usize).is_empty() {
                        let n = self.atom_text(a);
                        let e = self.reference_error(&format!("{n} is not initialized"));
                        tri!(Err::<(), Ex>(e));
                    }
                    let v = reg!(s);
                    self.heap.env_set(env, i as usize, v);
                }
                RI::PushEnv(n) => {
                    let parent = self.frames.last().expect("a frame").env;
                    let e = tri!(self.heap.new_env(parent, n as usize).map_err(Ex::from));
                    self.frames.last_mut().expect("a frame").env = Some(e);
                }
                RI::PopEnv => {
                    let f = self.frames.last_mut().expect("a frame");
                    let e = f.env.expect("a scope is open");
                    f.env = self.heap.env_parent(e);
                }
                RI::CloneEnv => {
                    let e = self.frames.last().expect("a frame").env.expect("a scope is open");
                    let c = tri!(self.heap.clone_env(e).map_err(Ex::from));
                    self.frames.last_mut().expect("a frame").env = Some(c);
                }
                RI::ConstAssign => {
                    let e = self.type_error("Assignment to constant variable.");
                    tri!(Err::<(), Ex>(e));
                }

                // ---- globals
                RI::GetGlobal(d, a) => match tri!(self.global_get(a)) {
                    Some(v) => reg!(d) = v,
                    None => {
                        let n = self.atom_text(a);
                        let e = self.reference_error(&format!("{n} is not defined"));
                        tri!(Err::<(), Ex>(e));
                    }
                },
                RI::TypeofGlobal(d, a) => {
                    let v = tri!(self.global_get(a)).unwrap_or(Value::Undefined);
                    let t = self.typeof_str(v);
                    reg!(d) = tri!(self.new_str(t));
                }
                RI::SetGlobal(s, a, st) => {
                    let v = reg!(s);
                    tri!(self.global_set(a, v, st));
                }
                RI::DeleteGlobal(d, a) => {
                    let r = if self.heap.get_own(self.global_lex, a).is_some() {
                        false
                    } else {
                        let key = self.key_of_atom(a);
                        let g = self.global;
                        tri!(self.delete_property(g, key))
                    };
                    reg!(d) = Value::Bool(r);
                }
                RI::DeclGlobalVar(a) => {
                    if self.heap.get_own(self.global_lex, a).is_some() {
                        let n = self.atom_text(a);
                        let e = self.syntax_error(&format!("Identifier '{n}' has already been declared"));
                        tri!(Err::<(), Ex>(e));
                    }
                    let g = self.global;
                    if self.heap.get_own(g, a).is_none() {
                        let flags = PropFlags(PropFlags::WRITABLE | PropFlags::ENUMERABLE);
                        tri!(self.heap.define(g, a, Value::Undefined, flags).map_err(Ex::from));
                    }
                }
                RI::DeclGlobalFn(s, a) => {
                    let f = reg!(s);
                    if self.heap.get_own(self.global_lex, a).is_some() {
                        let n = self.atom_text(a);
                        let e = self.syntax_error(&format!("Identifier '{n}' has already been declared"));
                        tri!(Err::<(), Ex>(e));
                    }
                    let g = self.global;
                    let flags = PropFlags(PropFlags::WRITABLE | PropFlags::ENUMERABLE);
                    match self.heap.get_own(g, a) {
                        Some((_, old)) if !old.configurable() && !old.writable() => {
                            let n = self.atom_text(a);
                            let e = self.type_error(&format!("Cannot redefine global function '{n}'"));
                            tri!(Err::<(), Ex>(e));
                        }
                        Some((_, old)) if !old.configurable() => {
                            tri!(self.heap.set(g, a, f).map(|_| ()).map_err(Ex::from));
                        }
                        _ => tri!(self.heap.define(g, a, f, flags).map_err(Ex::from)),
                    }
                }
                RI::DeclGlobalLex(a, is_const) => {
                    let g = self.global;
                    let clash = self.heap.get_own(self.global_lex, a).is_some()
                        || matches!(self.heap.get_own(g, a), Some((_, f)) if !f.configurable());
                    if clash {
                        let n = self.atom_text(a);
                        let e = self.syntax_error(&format!("Identifier '{n}' has already been declared"));
                        tri!(Err::<(), Ex>(e));
                    }
                    let flags = if is_const {
                        PropFlags(0)
                    } else {
                        PropFlags(PropFlags::WRITABLE)
                    };
                    tri!(self
                        .heap
                        .define(self.global_lex, a, Value::Empty, flags)
                        .map_err(Ex::from));
                }
                RI::InitGlobalLex(s, a) => {
                    let v = reg!(s);
                    let flags = self
                        .heap
                        .get_own(self.global_lex, a)
                        .map_or(PropFlags(PropFlags::WRITABLE), |(_, f)| f);
                    tri!(self.heap.define(self.global_lex, a, v, flags).map_err(Ex::from));
                }

                // ---- properties
                RI::GetProp(d, o, a) => {
                    let b = reg!(o);
                    reg!(d) = tri!(self.get_value(b, Key::Atom(a)));
                }
                RI::SetProp(o, s, a) => {
                    let (b, v) = (reg!(o), reg!(s));
                    tri!(self.put_value(b, Key::Atom(a), v, strict));
                }
                RI::GetElem(d, o, k) => {
                    let (b, kv) = (reg!(o), reg!(k));
                    let v = match (b, kv) {
                        (Value::Object(h), Value::Number(n))
                            if (0.0..4294967295.0).contains(&n) && n.fract() == 0.0 =>
                        {
                            tri!(self.get_obj(h, Key::Index(n as u32), b))
                        }
                        (Value::Undefined | Value::Null | Value::Empty, _) => {
                            let key = tri!(self.key_lenient(kv));
                            tri!(self.get_value(b, key))
                        }
                        _ => {
                            let key = tri!(self.to_key(kv));
                            tri!(self.get_value(b, key))
                        }
                    };
                    reg!(d) = v;
                }
                RI::SetElem(o, k, s) => {
                    let (b, kv, v) = (reg!(o), reg!(k), reg!(s));
                    if matches!(b, Value::Undefined | Value::Null | Value::Empty) {
                        let key = tri!(self.key_lenient(kv));
                        tri!(self.put_value(b, key, v, strict));
                    } else {
                        let key = tri!(self.to_key(kv));
                        tri!(self.put_value(b, key, v, strict));
                    }
                }
                RI::DeleteProp(d, o, a) => {
                    let b = reg!(o);
                    let r = tri!(self.delete_op(b, Key::Atom(a), strict));
                    reg!(d) = Value::Bool(r);
                }
                RI::DeleteElem(d, o, k) => {
                    let (b, kv) = (reg!(o), reg!(k));
                    let key = tri!(self.to_key(kv));
                    let r = tri!(self.delete_op(b, key, strict));
                    reg!(d) = Value::Bool(r);
                }
                RI::NewObject(d) => {
                    let o = tri!(self.heap.new_object(Some(self.realm.object_proto)).map_err(Ex::from));
                    reg!(d) = Value::Object(o);
                }
                RI::NewArray(d) => {
                    let o = tri!(self.new_array(Vec::new()));
                    reg!(d) = Value::Object(o);
                }
                RI::ArrayPush(a, s) => {
                    let v = reg!(s);
                    let Value::Object(arr) = reg!(a) else {
                        unreachable!("an array")
                    };
                    let n = self.heap.array_len(arr);
                    tri!(self.heap.array_set(arr, n, v).map_err(Ex::from));
                }
                RI::ArrayHole(a) => {
                    let Value::Object(arr) = reg!(a) else {
                        unreachable!("an array")
                    };
                    let n = self.heap.array_len(arr);
                    tri!(self.heap.array_resize(arr, n + 1).map_err(Ex::from));
                }
                RI::InitProp(o, s, a) => {
                    let v = reg!(s);
                    let Value::Object(ob) = reg!(o) else {
                        unreachable!("an object")
                    };
                    let key = self.key_of_atom(a);
                    tri!(self.define_data(ob, key, v, PropFlags::DEFAULT));
                }
                RI::InitElem(o, k, s) => {
                    let (kv, v) = (reg!(k), reg!(s));
                    let Value::Object(ob) = reg!(o) else {
                        unreachable!("an object")
                    };
                    let key = tri!(self.to_key(kv));
                    tri!(self.define_data(ob, key, v, PropFlags::DEFAULT));
                }
                RI::InitProto(o, s) => {
                    let v = reg!(s);
                    let Value::Object(ob) = reg!(o) else {
                        unreachable!("an object")
                    };
                    match v {
                        Value::Object(p) => self.heap.set_proto(ob, Some(p)),
                        Value::Null => self.heap.set_proto(ob, None),
                        _ => {}
                    }
                }
                RI::InitGetter(o, s, a) | RI::InitSetter(o, s, a) => {
                    let f = reg!(s);
                    let Value::Object(ob) = reg!(o) else {
                        unreachable!("an object")
                    };
                    let Value::Object(fo) = f else {
                        unreachable!("a function")
                    };
                    let (mut get, mut set) = self.heap.accessor_of(ob, a).unwrap_or((None, None));
                    if matches!(ins, RI::InitGetter(..)) {
                        get = Some(fo);
                    } else {
                        set = Some(fo);
                    }
                    let flags = PropFlags(PropFlags::ENUMERABLE | PropFlags::CONFIGURABLE);
                    tri!(self.heap.define_accessor(ob, a, get, set, flags).map_err(Ex::from));
                }
                RI::Closure(d, i) => {
                    let env = self.frames.last().expect("a frame").env;
                    let f = tri!(self.make_closure(rc.base + i, env));
                    reg!(d) = f;
                }

                // ---- calls
                RI::Call(f, argc) => {
                    let f_idx = base + f as usize;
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
                        // The callee's locals start just past its arguments. Registers above the
                        // call window are dead, and `push_frame` expects nothing above the
                        // arguments (a stack-machine caller never leaves anything there), so a
                        // stale value would otherwise read as an initialized local.
                        self.stack.truncate(f_idx + 2 + argc as usize);
                        if let Err(e) = self.push_frame(f_idx, argc as usize, ci, env, false) {
                            return match self.unwind(e, entry) {
                                Ok(()) => Ok(None),
                                Err(e) => Err(e),
                            };
                        }
                        return Ok(None);
                    }
                    let r = tri!(self.call_at(f_idx, argc as usize, None));
                    self.stack.resize(base + rc.nregs as usize, Value::Undefined);
                    self.stack[f_idx] = r;
                }
                RI::New(f, argc) => {
                    let f_idx = base + f as usize;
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
                        self.stack.truncate(f_idx + 2 + argc as usize);
                        if let Err(e) = self.push_frame(f_idx, argc as usize, ci, env, true) {
                            return match self.unwind(e, entry) {
                                Ok(()) => Ok(None),
                                Err(e) => Err(e),
                            };
                        }
                        return Ok(None);
                    }
                    let r = tri!(self.call_at(f_idx, argc as usize, Some(this)));
                    self.stack.resize(base + rc.nregs as usize, Value::Undefined);
                    self.stack[f_idx] = r;
                }
                RI::Return(s) => {
                    let v = reg!(s);
                    let f = self.frames.pop().expect("a frame");
                    let v = if f.construct && !matches!(v, Value::Object(_)) {
                        f.this
                    } else {
                        v
                    };
                    self.stack.truncate(f.ret_sp);
                    if self.frames.len() < entry {
                        return Ok(Some(v));
                    }
                    self.deliver(f.ret_sp, v);
                    return Ok(None);
                }
                RI::Throw(s) => {
                    let v = reg!(s);
                    tri!(Err::<(), Ex>(Ex::Throw(v)));
                }

                // ---- operators
                RI::Bin(bk, d, a, b) => {
                    let (x, y) = (reg!(a), reg!(b));
                    reg!(d) = tri!(self.bin_bk(bk, x, y));
                }
                RI::BinK(bk, d, a, c) => {
                    let x = reg!(a);
                    reg!(d) = tri!(self.bin_bk(bk, x, Value::Number(c)));
                }
                RI::Gen(g, d, a, b) => {
                    let (x, y) = (reg!(a), reg!(b));
                    let r = match g {
                        GenBin::Exp => {
                            let (p, q) = tri!(self.num2(x, y));
                            Value::Number(js_pow(p, q))
                        }
                        GenBin::Shl | GenBin::Shr | GenBin::UShr | GenBin::BitAnd | GenBin::BitOr | GenBin::BitXor => {
                            let p = tri!(self.to_number(x));
                            let q = tri!(self.to_number(y));
                            let (xi, yu) = (to_int32(p), to_uint32(q) & 31);
                            Value::Number(match g {
                                GenBin::Shl => (xi << yu) as f64,
                                GenBin::Shr => (xi >> yu) as f64,
                                GenBin::UShr => (to_uint32(p) >> yu) as f64,
                                GenBin::BitAnd => (xi & to_int32(q)) as f64,
                                GenBin::BitOr => (xi | to_int32(q)) as f64,
                                _ => (xi ^ to_int32(q)) as f64,
                            })
                        }
                        GenBin::Eq => Value::Bool(tri!(self.loose_equals(x, y))),
                        GenBin::Ne => Value::Bool(!tri!(self.loose_equals(x, y))),
                        GenBin::In => Value::Bool(tri!(self.in_operator(x, y))),
                        GenBin::Instanceof => Value::Bool(tri!(self.instance_of(x, y))),
                    };
                    reg!(d) = r;
                }
                RI::Un(k, d, a) => {
                    let x = reg!(a);
                    reg!(d) = match k {
                        UnKind::Neg => Value::Number(-tri!(self.to_number(x))),
                        UnKind::Plus => Value::Number(tri!(self.to_number(x))),
                        UnKind::Not => Value::Bool(!self.to_boolean(x)),
                        UnKind::BitNot => Value::Number(!to_int32(tri!(self.to_number(x))) as f64),
                        UnKind::Typeof => {
                            let t = self.typeof_str(x);
                            tri!(self.new_str(t))
                        }
                    };
                }
                RI::Inc(d, a) => {
                    let x = reg!(a);
                    let n = match x {
                        Value::Number(n) => n,
                        _ => tri!(self.to_number(x)),
                    };
                    reg!(d) = Value::Number(n + 1.0);
                }
                RI::Dec(d, a) => {
                    let x = reg!(a);
                    let n = match x {
                        Value::Number(n) => n,
                        _ => tri!(self.to_number(x)),
                    };
                    reg!(d) = Value::Number(n - 1.0);
                }
                RI::ToNum(d, a) => {
                    let x = reg!(a);
                    reg!(d) = Value::Number(tri!(self.to_number(x)));
                }

                // ---- control
                RI::Jmp(t) => pc = t as usize,
                RI::JmpF(c, t) => {
                    let v = reg!(c);
                    if !self.to_boolean(v) {
                        pc = t as usize;
                    }
                }
                RI::JmpT(c, t) => {
                    let v = reg!(c);
                    if self.to_boolean(v) {
                        pc = t as usize;
                    }
                }
                RI::JmpNotNullish(c, t) => {
                    if !matches!(reg!(c), Value::Undefined | Value::Null) {
                        pc = t as usize;
                    }
                }
                RI::JNot(bk, a, b, t) => {
                    let (x, y) = (reg!(a), reg!(b));
                    if !tri!(self.cmp_bk(bk, x, y)) {
                        pc = t as usize;
                    }
                }
                RI::JNotK(bk, a, t, c) => {
                    let x = reg!(a);
                    if !tri!(self.cmp_bk(bk, x, Value::Number(c))) {
                        pc = t as usize;
                    }
                }
                RI::Try(t, hr) => {
                    let env = self.frames.last().expect("a frame").env;
                    let f = self.frames.last_mut().expect("a frame");
                    f.handlers.push(Handler {
                        pc: t,
                        sp: base + hr as usize,
                        env,
                    });
                }
                RI::TryLeave => {
                    self.frames.last_mut().expect("a frame").handlers.pop();
                }
                RI::ForInPrep(d, a) => {
                    let v = reg!(a);
                    reg!(d) = tri!(self.for_in_prep(v));
                }
                RI::ForInNext(it, d, t) => {
                    let Value::Object(h) = reg!(it) else {
                        unreachable!("an iterator")
                    };
                    match tri!(self.for_in_next(h)) {
                        Some(k) => reg!(d) = k,
                        None => pc = t as usize,
                    }
                }
            }
        }
    }
}

#[allow(dead_code)]
fn _unused(_: Handle<Obj>) {}
