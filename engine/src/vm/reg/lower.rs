//! Lowering from the stack bytecode to register code.
//!
//! The stack bytecode is the single source of semantics: this pass only maps
//! each stack depth to a register and drops the traffic that depth made
//! necessary. A *virtual stack* tracks, per depth, whether the value is already
//! in that depth's register (`Reg`), is a copy of a local that has not been
//! written since (`Loc`), or is a constant (`K`). Loads of locals and constants
//! therefore cost nothing until something needs them in a particular register.
//!
//! At every jump, jump target and call the virtual stack is flushed so all
//! values sit in their depth's register (the canonical state); that is what
//! makes control-flow merges and the call window (`fn this args...`) work.
//!
//! What is not supported returns `Unsupported` and the function keeps running on
//! the stack interpreter: `finally` (`EndFinally`).

use super::ir::*;
use crate::vm::code::{Bk, Code, Op};
use crate::vm::fuse::bk_of;

#[derive(Debug)]
pub struct Unsupported(pub &'static str);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kn {
    Undef,
    Null,
    Bool(bool),
    Num(f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ve {
    /// In the register of its own depth.
    Reg,
    /// A copy of local `s` (not yet written since).
    Loc(Reg),
    K(Kn),
}

/// Registers past the deepest operand depth: scratch for permutations, and one
/// slot of slack for `New`, which inserts `this` after the callee.
const SCRATCH: u32 = 4;

pub fn lower(code: &Code) -> Result<RegCode, Unsupported> {
    // A derived constructor starts with no `this` and checks its result; the stack machine owns that.
    if code.class_kind == 2 {
        return Err(Unsupported("a derived class constructor"));
    }
    // A generator saves and restores its stack slice; the stack machine owns that.
    if code.is_generator || code.is_async {
        return Err(Unsupported("a generator"));
    }
    let n = code.ops.len();
    let nl = code.nlocals;
    let (depth_at, is_target, maxd) = analyze(code)?;
    if nl + maxd as u32 + SCRATCH >= u16::MAX as u32 {
        return Err(Unsupported("too many registers"));
    }
    let mut lw = Lw {
        code,
        nl,
        maxd: maxd as u32,
        out: Vec::with_capacity(n),
        vs: Vec::new(),
        last_def: None,
        map: vec![0; n + 1],
        fix: Vec::new(),
    };
    let mut dead = false;
    let mut pc = 0;
    while pc < n {
        if depth_at[pc] < 0 {
            lw.map[pc] = lw.out.len() as u32;
            pc += 1;
            continue;
        }
        if is_target[pc] {
            if !dead {
                lw.flush_all();
            }
            lw.vs = vec![Ve::Reg; depth_at[pc] as usize];
            lw.last_def = None;
            dead = false;
        }
        lw.map[pc] = lw.out.len() as u32;
        debug_assert_eq!(lw.vs.len() as i32, depth_at[pc], "depth at {pc}: {:?}", code.ops[pc]);
        let used = lw.step(pc, &is_target, &mut dead)?;
        for k in 1..used {
            lw.map[pc + k] = lw.out.len() as u32;
        }
        pc += used;
    }
    lw.map[n] = lw.out.len() as u32;
    let fix = std::mem::take(&mut lw.fix);
    for (idx, target) in fix {
        let t = lw.map[target as usize];
        match &mut lw.out[idx] {
            RI::Jmp(p)
            | RI::JmpF(_, p)
            | RI::JmpT(_, p)
            | RI::JmpNotNullish(_, p)
            | RI::JNot(_, _, _, p)
            | RI::JNotK(_, _, p, _)
            | RI::Try(p, _)
            | RI::ForInNext(_, _, p) => *p = t,
            other => unreachable!("not a jump: {other:?}"),
        }
    }
    Ok(RegCode {
        ops: lw.out,
        nregs: nl + maxd as u32 + SCRATCH,
        strs: code.strs.clone(),
    })
}

/// Stack depth before every reachable instruction (-1 when unreachable), the set
/// of instructions that are branch or handler targets, and the deepest depth.
fn analyze(code: &Code) -> Result<(Vec<i32>, Vec<bool>, i32), Unsupported> {
    let n = code.ops.len();
    let mut depth = vec![-1i32; n + 1];
    let mut target = vec![false; n + 1];
    let mut maxd = 0i32;
    let mut work: Vec<(usize, i32)> = vec![(0, 0)];
    while let Some((mut pc, mut d)) = work.pop() {
        loop {
            if pc >= n {
                // Falling off the end: the compiler always ends with a return.
                break;
            }
            if depth[pc] >= 0 {
                if depth[pc] != d {
                    return Err(Unsupported("inconsistent stack depth"));
                }
                break;
            }
            depth[pc] = d;
            maxd = maxd.max(d);
            let op = code.ops[pc];
            let (pops, pushes) = effect(op)?;
            if d < pops {
                return Err(Unsupported("stack underflow"));
            }
            let nd = d - pops + pushes;
            maxd = maxd.max(nd + 1);
            let mut branch = |t: u32, td: i32, work: &mut Vec<(usize, i32)>| {
                target[t as usize] = true;
                work.push((t as usize, td));
            };
            match op {
                Op::Jump(t) => {
                    branch(t, nd, &mut work);
                    break;
                }
                Op::JumpIfFalse(t) | Op::JumpIfTrue(t) => branch(t, nd, &mut work),
                // The value stays on the jump edge and is dropped on the other.
                Op::JumpIfFalseKeep(t) | Op::JumpIfTrueKeep(t) | Op::JumpIfNotNullishKeep(t) => branch(t, d, &mut work),
                Op::TryEnter(t) => branch(t, d + 1, &mut work),
                Op::ForInNext(t) => branch(t, d, &mut work),
                Op::Return | Op::Throw => break,
                _ => {}
            }
            // Fall-through depth.
            d = match op {
                Op::JumpIfFalseKeep(_) | Op::JumpIfTrueKeep(_) | Op::JumpIfNotNullishKeep(_) => d - 1,
                Op::ForInNext(_) => d + 1,
                _ => nd,
            };
            maxd = maxd.max(d);
            pc += 1;
        }
    }
    Ok((depth, target, maxd))
}

/// (pops, pushes) of an instruction, for the depth analysis.
fn effect(op: Op) -> Result<(i32, i32), Unsupported> {
    use Op::*;
    Ok(match op {
        Undef | Null | True | False | Num(_) | Str(_) | This | Callee => (0, 1),
        Pop => (1, 0),
        Dup => (1, 2),
        Dup2 => (2, 4),
        Swap => (2, 2),
        Insert1 => (2, 3),
        Insert2 => (3, 4),
        GetLocal(_) | GetLocalChk(..) | GetEnv(..) | GetEnvChk(..) | GetGlobal(_) | TypeofGlobal(_)
        | DeleteGlobal(_) | NewObject | NewArray | Closure(_) => (0, 1),
        SetLocal(_) | SetLocalChk(..) | SetEnv(..) | SetEnvChk(..) | SetGlobal(..) => (1, 1),
        InitLocal(_) | InitEnv(..) | DeclGlobalFn(_) | InitGlobalLex(_) => (1, 0),
        ClearLocal(_) | PushEnv(_) | PopEnv | CloneEnv | DeclGlobalVar(_) | DeclGlobalLex(..) | TryLeave => (0, 0),
        ConstAssign(_) => (0, 0),
        GetProp(..) | DeleteProp(_) => (1, 1),
        SetProp(..) | GetElem | DeleteElem => (2, 1),
        SetElem => (3, 1),
        InitProp(_) | ArrayPush | InitProto | InitGetter(_) | InitSetter(_) => (2, 1),
        InitElem => (3, 1),
        ArrayHole => (1, 1),
        Call(n) => (n as i32 + 2, 1),
        New(n) => (n as i32 + 1, 1),
        Return | Throw => (1, 0),
        Add | Sub | Mul | Div | Rem | Exp | Shl | Shr | UShr | BitAnd | BitOr | BitXor | Lt | Gt | Le | Ge | Eq
        | Ne | StrictEq | StrictNe | In | Instanceof => (2, 1),
        Neg | Plus | Not | BitNot | Typeof | Inc | Dec | ToNumeric => (1, 1),
        Jump(_) => (0, 0),
        JumpIfFalse(_) | JumpIfTrue(_) => (1, 0),
        JumpIfFalseKeep(_) | JumpIfTrueKeep(_) | JumpIfNotNullishKeep(_) => (1, 1),
        TryEnter(_) => (0, 0),
        ForInPrep => (1, 1),
        ForInNext(_) => (1, 1),
        EndFinally(_) => return Err(Unsupported("finally")),
        #[cfg(feature = "spike")]
        BinK(..) | JNotK(..) | JNot(..) | LocalBinK(..) | SetGlobalPop(..) | SetLocalPop(_) | SetPropPop(..)
        | GetGlobalProp(..) | GetLocalProp(..) | StepLocal(..) | JNotLL(..) | LocalBinL(..) | GetLocal2(..)
        | LocalElemL(..) | ElemL(_) | SetElemPop | BinSetLocal(..) | StepLocalJump(..) | PopJump(_) | DupProp(..)
        | Method(..) | LocalDupProp(..) | LocalMethod(..) | BinL(..) | JNotL(..) | LocalBinLSet(..) | ElemL2(..)
        | LocalElemL2(..) | JStrictEq(_) | PostStep(_) => return Err(Unsupported("fused op")),
        // Ops added after the spike (arrows, iterators, spread, computed keys, ...) stay on the
        // stack machine.
        _ => return Err(Unsupported("op the register lowering does not know")),
    })
}

struct Lw<'a> {
    code: &'a Code,
    nl: u32,
    maxd: u32,
    out: Vec<RI>,
    vs: Vec<Ve>,
    /// Index of the last emitted instruction if it defined the top entry's register.
    last_def: Option<usize>,
    map: Vec<u32>,
    fix: Vec<(usize, u32)>,
}

fn is_cmp(bk: Bk) -> bool {
    matches!(bk, Bk::Lt | Bk::Gt | Bk::Le | Bk::Ge | Bk::StrictEq | Bk::StrictNe)
}

impl<'a> Lw<'a> {
    fn r(&self, depth: usize) -> Reg {
        (self.nl as usize + depth) as Reg
    }

    fn emit(&mut self, i: RI) {
        self.out.push(i);
        self.last_def = None;
    }

    /// Emit an instruction that defines the register of the (new) top entry.
    fn emit_def(&mut self, i: RI) {
        self.out.push(i);
        self.last_def = Some(self.out.len() - 1);
    }

    fn load(&mut self, dst: Reg, k: Kn) {
        self.emit(match k {
            Kn::Undef => RI::Undef(dst),
            Kn::Null => RI::Null(dst),
            Kn::Bool(b) => RI::Bool(dst, b),
            Kn::Num(n) => RI::Num(dst, n),
        });
    }

    /// Put entry `i` in its own register.
    fn mat(&mut self, i: usize) {
        match self.vs[i] {
            Ve::Reg => {}
            Ve::Loc(s) => {
                let d = self.r(i);
                self.emit(RI::Mov(d, s));
            }
            Ve::K(k) => {
                let d = self.r(i);
                self.load(d, k);
            }
        }
        self.vs[i] = Ve::Reg;
    }

    /// The register that holds entry `i`, materializing a constant if need be.
    fn opnd(&mut self, i: usize) -> Reg {
        match self.vs[i] {
            Ve::Reg => self.r(i),
            Ve::Loc(s) => s,
            Ve::K(_) => {
                self.mat(i);
                self.r(i)
            }
        }
    }

    fn flush_all(&mut self) {
        for i in 0..self.vs.len() {
            self.mat(i);
        }
    }

    /// Before local `s` is written: entries that still alias it get their own copy.
    fn flush_alias(&mut self, s: Reg) {
        for i in 0..self.vs.len() {
            if self.vs[i] == Ve::Loc(s) {
                self.mat(i);
            }
        }
    }

    fn has_alias(&self, s: Reg) -> bool {
        self.vs.iter().any(|e| *e == Ve::Loc(s))
    }

    /// Store entry `e` (at depth `i`) into local `s`. With `fwd`, the value's own
    /// defining instruction writes `s` directly instead of a register copy.
    fn store_local(&mut self, s: Reg, e: Ve, i: usize, fwd: bool) {
        if fwd && e == Ve::Reg && !self.has_alias(s) {
            if let Some(idx) = self.last_def {
                if idx + 1 == self.out.len() && self.out[idx].set_dst(s) {
                    self.last_def = None;
                    return;
                }
            }
        }
        self.flush_alias(s);
        match e {
            Ve::Reg => {
                let src = self.r(i);
                if src != s {
                    self.emit(RI::Mov(s, src));
                }
            }
            Ve::Loc(t) => {
                if t != s {
                    self.emit(RI::Mov(s, t));
                }
            }
            Ve::K(k) => self.load(s, k),
        }
    }

    /// Is the instruction after `pc` a `Pop` that nothing jumps to?
    fn pop_follows(&self, pc: usize, is_target: &[bool]) -> bool {
        pc + 1 < self.code.ops.len() && self.code.ops[pc + 1] == Op::Pop && !is_target[pc + 1]
    }

    /// Push a copy of entry `from`. A copy of a value that is in its depth's
    /// register is an alias of that register: it costs nothing, and is
    /// materialized when something is about to write the register (`permute`,
    /// a flush) or when the value must sit at its own depth.
    fn dup_entry(&mut self, from: usize) {
        let e = match self.vs[from] {
            Ve::Reg => Ve::Loc(self.r(from)),
            e => e,
        };
        self.vs.push(e);
    }

    /// Rebuild the window `[w, w + old_n)` as `new_src` (indices into the old
    /// window), with a parallel move: each register is written only after every
    /// move that reads it, using one scratch register to break a cycle.
    fn permute(&mut self, w: usize, old_n: usize, new_src: &[usize]) {
        // An alias of a depth register would be read after that register moved.
        for i in w..w + old_n {
            if matches!(self.vs[i], Ve::Loc(r) if r as u32 >= self.nl) {
                self.mat(i);
            }
        }
        let old: Vec<Ve> = self.vs[w..w + old_n].to_vec();
        let mut moves: Vec<(Reg, Reg)> = Vec::new();
        for (p, &j) in new_src.iter().enumerate() {
            if old[j] == Ve::Reg && p != j {
                moves.push((self.r(w + p), self.r(w + j)));
            }
        }
        // Two registers that trade places are one instruction, as `Swap` is on the stack machine.
        if moves.len() == 2 && moves[0].0 == moves[1].1 && moves[0].1 == moves[1].0 {
            self.emit(RI::Swap(moves[0].0, moves[0].1));
            moves.clear();
        }
        let scratch = (self.nl + self.maxd) as Reg;
        while !moves.is_empty() {
            let ready = (0..moves.len()).find(|&a| !moves.iter().any(|m| m.1 == moves[a].0));
            match ready {
                Some(a) => {
                    let (d, s) = moves.remove(a);
                    self.emit(RI::Mov(d, s));
                }
                None => {
                    let d = moves[0].0;
                    self.emit(RI::Mov(scratch, d));
                    for m in moves.iter_mut() {
                        if m.1 == d {
                            m.1 = scratch;
                        }
                    }
                }
            }
        }
        self.vs.truncate(w);
        for &j in new_src {
            self.vs.push(old[j]);
        }
    }

    fn jump_to(&mut self, i: RI, target: u32) {
        self.fix.push((self.out.len(), target));
        self.emit(i);
    }

    /// Lower the instruction at `pc`; returns how many stack instructions it consumed.
    fn step(&mut self, pc: usize, is_target: &[bool], dead: &mut bool) -> Result<usize, Unsupported> {
        let op = self.code.ops[pc];
        let d = self.vs.len();
        match op {
            Op::Undef => self.vs.push(Ve::K(Kn::Undef)),
            Op::Null => self.vs.push(Ve::K(Kn::Null)),
            Op::True => self.vs.push(Ve::K(Kn::Bool(true))),
            Op::False => self.vs.push(Ve::K(Kn::Bool(false))),
            Op::Num(n) => self.vs.push(Ve::K(Kn::Num(n))),
            Op::Str(i) => {
                let r = self.r(d);
                self.emit_def(RI::Str(r, i));
                self.vs.push(Ve::Reg);
            }
            Op::Pop => {
                self.vs.pop();
                self.last_def = None;
            }
            Op::Dup if self.method_prep(pc, is_target) => return Ok(3),
            Op::Dup => self.dup_entry(d - 1),
            Op::Dup2 => {
                let b = self.opnd(d - 2);
                let k = self.opnd(d - 1);
                let dst = self.r(d - 1);
                self.vs[d - 1] = Ve::Reg;
                self.emit_def(RI::ElemKey(dst, b, k));
                self.dup_entry(d - 2);
                self.dup_entry(d - 1);
            }
            Op::Swap => self.permute(d - 2, 2, &[1, 0]),
            Op::Insert1 => self.permute(d - 2, 2, &[1, 0, 1]),
            Op::Insert2 => self.permute(d - 3, 3, &[2, 0, 1, 2]),
            Op::This => {
                let r = self.r(d);
                self.emit_def(RI::This(r));
                self.vs.push(Ve::Reg);
            }
            Op::Callee => {
                let r = self.r(d);
                self.emit_def(RI::Callee(r));
                self.vs.push(Ve::Reg);
            }

            // ---- locals
            Op::GetLocal(s) => self.vs.push(Ve::Loc(s as Reg)),
            Op::GetLocalChk(s, a) => {
                let r = self.r(d);
                self.emit_def(RI::ChkMov(r, s as Reg, a));
                self.vs.push(Ve::Reg);
            }
            Op::SetLocal(s) | Op::SetLocalChk(s, _) => {
                if let Op::SetLocalChk(_, a) = op {
                    self.emit(RI::ChkInit(s as Reg, a));
                }
                let e = self.vs[d - 1];
                if self.pop_follows(pc, is_target) {
                    self.vs.pop();
                    self.store_local(s as Reg, e, d - 1, true);
                    self.last_def = None;
                    return Ok(2);
                }
                self.store_local(s as Reg, e, d - 1, false);
            }
            Op::InitLocal(s) => {
                let e = self.vs.pop().expect("a value");
                self.store_local(s as Reg, e, d - 1, true);
                self.last_def = None;
            }
            Op::ClearLocal(s) => {
                self.flush_alias(s as Reg);
                self.emit(RI::Empty(s as Reg));
            }
            Op::GetEnv(h, i) => {
                let r = self.r(d);
                self.emit_def(RI::GetEnv(r, h, i));
                self.vs.push(Ve::Reg);
            }
            Op::GetEnvChk(h, i, a) => {
                let r = self.r(d);
                self.emit_def(RI::GetEnvChk(r, h, i, a));
                self.vs.push(Ve::Reg);
            }
            Op::SetEnv(h, i) | Op::SetEnvChk(h, i, _) => {
                let src = self.opnd(d - 1);
                match op {
                    Op::SetEnvChk(_, _, a) => self.emit(RI::SetEnvChk(src, h, i, a)),
                    _ => self.emit(RI::SetEnv(src, h, i)),
                }
                if self.pop_follows(pc, is_target) {
                    self.vs.pop();
                    return Ok(2);
                }
            }
            Op::InitEnv(h, i) => {
                let src = self.opnd(d - 1);
                self.vs.pop();
                self.emit(RI::SetEnv(src, h, i));
            }
            Op::PushEnv(n) => self.emit(RI::PushEnv(n)),
            Op::PopEnv => self.emit(RI::PopEnv),
            Op::CloneEnv => self.emit(RI::CloneEnv),
            Op::ConstAssign(_) => self.emit(RI::ConstAssign),

            // ---- globals
            Op::GetGlobal(a) => {
                let r = self.r(d);
                self.emit_def(RI::GetGlobal(r, a));
                self.vs.push(Ve::Reg);
            }
            Op::TypeofGlobal(a) => {
                let r = self.r(d);
                self.emit_def(RI::TypeofGlobal(r, a));
                self.vs.push(Ve::Reg);
            }
            Op::SetGlobal(a, strict) => {
                let src = self.opnd(d - 1);
                self.emit(RI::SetGlobal(src, a, strict));
                if self.pop_follows(pc, is_target) {
                    self.vs.pop();
                    return Ok(2);
                }
            }
            Op::DeleteGlobal(a) => {
                let r = self.r(d);
                self.emit_def(RI::DeleteGlobal(r, a));
                self.vs.push(Ve::Reg);
            }
            Op::DeclGlobalVar(a) => self.emit(RI::DeclGlobalVar(a)),
            Op::DeclGlobalFn(a) => {
                let src = self.opnd(d - 1);
                self.vs.pop();
                self.emit(RI::DeclGlobalFn(src, a));
            }
            Op::DeclGlobalLex(a, c) => self.emit(RI::DeclGlobalLex(a, c)),
            Op::InitGlobalLex(a) => {
                let src = self.opnd(d - 1);
                self.vs.pop();
                self.emit(RI::InitGlobalLex(src, a));
            }

            // ---- properties
            Op::GetProp(a, _) => {
                let o = self.opnd(d - 1);
                self.vs[d - 1] = Ve::Reg;
                let dst = self.r(d - 1);
                self.emit_def(RI::GetProp(dst, o, a));
            }
            Op::SetProp(a, _) => {
                let v_entry = self.vs[d - 1];
                let o = self.opnd(d - 2);
                let v = self.opnd(d - 1);
                self.emit(RI::SetProp(o, v, a));
                return Ok(self.finish_set(d, v_entry, v, pc, is_target));
            }
            Op::GetElem => {
                let b = self.opnd(d - 2);
                let k = self.opnd(d - 1);
                self.vs.truncate(d - 2);
                self.vs.push(Ve::Reg);
                let dst = self.r(d - 2);
                self.emit_def(RI::GetElem(dst, b, k));
            }
            Op::SetElem => {
                let v_entry = self.vs[d - 1];
                let o = self.opnd(d - 3);
                let k = self.opnd(d - 2);
                let v = self.opnd(d - 1);
                self.emit(RI::SetElem(o, k, v));
                return Ok(self.finish_set(d - 1, v_entry, v, pc, is_target));
            }
            Op::DeleteProp(a) => {
                let o = self.opnd(d - 1);
                self.vs[d - 1] = Ve::Reg;
                let dst = self.r(d - 1);
                self.emit_def(RI::DeleteProp(dst, o, a));
            }
            Op::DeleteElem => {
                let b = self.opnd(d - 2);
                let k = self.opnd(d - 1);
                self.vs.truncate(d - 2);
                self.vs.push(Ve::Reg);
                let dst = self.r(d - 2);
                self.emit_def(RI::DeleteElem(dst, b, k));
            }
            Op::NewObject => {
                let r = self.r(d);
                self.emit_def(RI::NewObject(r));
                self.vs.push(Ve::Reg);
            }
            Op::NewArray => {
                let r = self.r(d);
                self.emit_def(RI::NewArray(r));
                self.vs.push(Ve::Reg);
            }
            Op::InitProp(a) => {
                let o = self.opnd(d - 2);
                let v = self.opnd(d - 1);
                self.vs.pop();
                self.emit(RI::InitProp(o, v, a));
            }
            Op::InitElem => {
                let o = self.opnd(d - 3);
                let k = self.opnd(d - 2);
                let v = self.opnd(d - 1);
                self.vs.truncate(d - 2);
                self.emit(RI::InitElem(o, k, v));
            }
            Op::InitProto => {
                let o = self.opnd(d - 2);
                let v = self.opnd(d - 1);
                self.vs.pop();
                self.emit(RI::InitProto(o, v));
            }
            Op::InitGetter(a) | Op::InitSetter(a) => {
                let o = self.opnd(d - 2);
                let f = self.opnd(d - 1);
                self.vs.pop();
                self.emit(if matches!(op, Op::InitGetter(_)) {
                    RI::InitGetter(o, f, a)
                } else {
                    RI::InitSetter(o, f, a)
                });
            }
            Op::ArrayPush => {
                let a = self.opnd(d - 2);
                let v = self.opnd(d - 1);
                self.vs.pop();
                self.emit(RI::ArrayPush(a, v));
            }
            Op::ArrayHole => {
                let a = self.opnd(d - 1);
                self.emit(RI::ArrayHole(a));
            }
            Op::Closure(i) => {
                let r = self.r(d);
                self.emit_def(RI::Closure(r, i));
                self.vs.push(Ve::Reg);
            }

            // ---- calls
            Op::Call(argc) | Op::New(argc) => {
                let k = d - argc as usize - if matches!(op, Op::Call(_)) { 2 } else { 1 };
                for i in k..d {
                    self.mat(i);
                }
                self.vs.truncate(k);
                self.vs.push(Ve::Reg);
                let f = self.r(k);
                self.emit(if matches!(op, Op::Call(_)) {
                    RI::Call(f, argc as u16)
                } else {
                    RI::New(f, argc as u16)
                });
            }
            Op::Return => {
                let v = self.opnd(d - 1);
                self.emit(RI::Return(v));
                self.vs.pop();
                *dead = true;
            }
            Op::Throw => {
                let v = self.opnd(d - 1);
                self.emit(RI::Throw(v));
                self.vs.pop();
                *dead = true;
            }

            // ---- operators
            Op::Add
            | Op::Sub
            | Op::Mul
            | Op::Div
            | Op::Rem
            | Op::Lt
            | Op::Gt
            | Op::Le
            | Op::Ge
            | Op::StrictEq
            | Op::StrictNe => {
                let bk = bk_of(op).expect("a specialised operator");
                // Compare and branch in one instruction.
                if is_cmp(bk) && pc + 1 < self.code.ops.len() && !is_target[pc + 1] {
                    if let Op::JumpIfFalse(t) = self.code.ops[pc + 1] {
                        let konst = match self.vs[d - 1] {
                            Ve::K(Kn::Num(c)) => Some(c),
                            _ => None,
                        };
                        let a = self.opnd(d - 2);
                        let b = if konst.is_some() { 0 } else { self.opnd(d - 1) };
                        self.vs.truncate(d - 2);
                        self.flush_all();
                        match konst {
                            Some(c) => self.jump_to(RI::JNotK(bk, a, 0, c), t),
                            None => self.jump_to(RI::JNot(bk, a, b, 0), t),
                        }
                        return Ok(2);
                    }
                }
                let konst = match self.vs[d - 1] {
                    Ve::K(Kn::Num(c)) => Some(c),
                    _ => None,
                };
                let a = self.opnd(d - 2);
                let dst = self.r(d - 2);
                if let Some(c) = konst {
                    self.vs.truncate(d - 2);
                    self.vs.push(Ve::Reg);
                    self.emit_def(RI::BinK(bk, dst, a, c));
                } else {
                    let b = self.opnd(d - 1);
                    self.vs.truncate(d - 2);
                    self.vs.push(Ve::Reg);
                    self.emit_def(RI::Bin(bk, dst, a, b));
                }
            }
            Op::Exp
            | Op::Shl
            | Op::Shr
            | Op::UShr
            | Op::BitAnd
            | Op::BitOr
            | Op::BitXor
            | Op::Eq
            | Op::Ne
            | Op::In
            | Op::Instanceof => {
                let g = match op {
                    Op::Exp => GenBin::Exp,
                    Op::Shl => GenBin::Shl,
                    Op::Shr => GenBin::Shr,
                    Op::UShr => GenBin::UShr,
                    Op::BitAnd => GenBin::BitAnd,
                    Op::BitOr => GenBin::BitOr,
                    Op::BitXor => GenBin::BitXor,
                    Op::Eq => GenBin::Eq,
                    Op::Ne => GenBin::Ne,
                    Op::In => GenBin::In,
                    _ => GenBin::Instanceof,
                };
                let a = self.opnd(d - 2);
                let b = self.opnd(d - 1);
                self.vs.truncate(d - 2);
                self.vs.push(Ve::Reg);
                let dst = self.r(d - 2);
                self.emit_def(RI::Gen(g, dst, a, b));
            }
            Op::Neg | Op::Plus | Op::Not | Op::BitNot | Op::Typeof | Op::Inc | Op::Dec | Op::ToNumeric => {
                let a = self.opnd(d - 1);
                self.vs[d - 1] = Ve::Reg;
                let dst = self.r(d - 1);
                self.emit_def(match op {
                    Op::Neg => RI::Un(UnKind::Neg, dst, a),
                    Op::Plus => RI::Un(UnKind::Plus, dst, a),
                    Op::Not => RI::Un(UnKind::Not, dst, a),
                    Op::BitNot => RI::Un(UnKind::BitNot, dst, a),
                    Op::Typeof => RI::Un(UnKind::Typeof, dst, a),
                    Op::Inc => RI::Inc(dst, a),
                    Op::Dec => RI::Dec(dst, a),
                    _ => RI::ToNum(dst, a),
                });
            }

            // ---- control
            Op::Jump(t) => {
                self.flush_all();
                self.jump_to(RI::Jmp(0), t);
                *dead = true;
            }
            Op::JumpIfFalse(t) | Op::JumpIfTrue(t) => {
                let c = self.opnd(d - 1);
                self.vs.pop();
                self.flush_all();
                let i = if matches!(op, Op::JumpIfFalse(_)) {
                    RI::JmpF(c, 0)
                } else {
                    RI::JmpT(c, 0)
                };
                self.jump_to(i, t);
            }
            Op::JumpIfFalseKeep(t) | Op::JumpIfTrueKeep(t) | Op::JumpIfNotNullishKeep(t) => {
                self.flush_all();
                let c = self.r(d - 1);
                let i = match op {
                    Op::JumpIfFalseKeep(_) => RI::JmpF(c, 0),
                    Op::JumpIfTrueKeep(_) => RI::JmpT(c, 0),
                    _ => RI::JmpNotNullish(c, 0),
                };
                self.jump_to(i, t);
                self.vs.pop();
            }
            Op::TryEnter(t) => {
                self.flush_all();
                let hr = self.r(d);
                self.jump_to(RI::Try(0, hr), t);
            }
            Op::TryLeave => self.emit(RI::TryLeave),
            Op::ForInPrep => {
                let a = self.opnd(d - 1);
                self.vs[d - 1] = Ve::Reg;
                let dst = self.r(d - 1);
                self.emit(RI::ForInPrep(dst, a));
            }
            Op::ForInNext(t) => {
                self.flush_all();
                let it = self.r(d - 1);
                let key = self.r(d);
                self.jump_to(RI::ForInNext(it, key, 0), t);
                self.vs.push(Ve::Reg);
            }
            Op::EndFinally(_) => return Err(Unsupported("finally")),
            #[cfg(feature = "spike")]
            _ => return Err(Unsupported("fused op")),
        }
        Ok(1)
    }

    /// `Dup; GetProp(a); Swap` is how a method call gets `fn this` from `obj`:
    /// done directly, with the copy of the receiver first when it has to move.
    fn method_prep(&mut self, pc: usize, is_target: &[bool]) -> bool {
        let ops = &self.code.ops;
        let Some(Op::GetProp(a, _)) = ops.get(pc + 1).copied() else {
            return false;
        };
        if ops.get(pc + 2).copied() != Some(Op::Swap) || is_target[pc + 1] || is_target[pc + 2] {
            return false;
        }
        let d = self.vs.len();
        match self.vs[d - 1] {
            Ve::Reg => {
                let (this, o) = (self.r(d), self.r(d - 1));
                self.emit(RI::Mov(this, o));
                self.emit_def(RI::GetProp(o, o, a));
                self.vs.push(Ve::Reg);
            }
            Ve::Loc(s) => {
                let f = self.r(d - 1);
                self.emit_def(RI::GetProp(f, s, a));
                self.vs[d - 1] = Ve::Reg;
                self.vs.push(Ve::Loc(s));
            }
            Ve::K(_) => return false,
        }
        true
    }

    /// The result of `SetProp`/`SetElem` is the stored value, left where the object
    /// (or the first operand) was. `lowest` is the depth of the entry the result
    /// replaces plus one: entries from there up are popped.
    fn finish_set(&mut self, d: usize, v_entry: Ve, v: Reg, pc: usize, is_target: &[bool]) -> usize {
        // Entries that were the operands: object (and key) below the value.
        let new_len = match self.code.ops[pc] {
            Op::SetProp(..) => d - 2,
            _ => d - 2, // SetElem: called with d - 1 (the key's depth + 1 = value depth)
        };
        self.vs.truncate(new_len);
        if self.pop_follows(pc, is_target) {
            self.last_def = None;
            return 2;
        }
        match v_entry {
            Ve::K(_) | Ve::Loc(_) => self.vs.push(v_entry),
            Ve::Reg => {
                let dst = self.r(new_len);
                if dst != v {
                    self.emit_def(RI::Mov(dst, v));
                }
                self.vs.push(Ve::Reg);
            }
        }
        1
    }
}
