//! Superinstructions for the stack machine, applied to every function when it loads.
//!
//! A fused op replaces the first instruction of its pattern and skips the rest, so
//! the code keeps its length and every jump target stays valid. A pattern is
//! only fused when nothing jumps into its middle. Each fused op costs one unit of
//! fuel, like any instruction, so fuel is lower than for the unfused code. `fuse_globals` and
//! `pair` then let an op do the work of the ones after it as well, for the fuel they cost.

use super::code::{Bk, Code, Op, GOTO_RETURN, STEP_KEEPS};

/// The specialised operator an op stands for, if it is one.
pub(super) fn bk_of(op: Op) -> Option<Bk> {
    Some(match op {
        Op::Add => Bk::Add,
        Op::Sub => Bk::Sub,
        Op::Mul => Bk::Mul,
        Op::Div => Bk::Div,
        Op::Rem => Bk::Rem,
        Op::Lt => Bk::Lt,
        Op::Gt => Bk::Gt,
        Op::Le => Bk::Le,
        Op::Ge => Bk::Ge,
        Op::StrictEq => Bk::StrictEq,
        Op::StrictNe => Bk::StrictNe,
        _ => return None,
    })
}

fn is_cmp(bk: Bk) -> bool {
    matches!(bk, Bk::Lt | Bk::Gt | Bk::Le | Bk::Ge | Bk::StrictEq | Bk::StrictNe)
}

pub fn fuse(code: &mut Code) {
    let n = code.ops.len();
    let mut target = vec![false; n + 2];
    for op in &code.ops {
        match *op {
            Op::Jump(t)
            | Op::JumpIfFalse(t)
            | Op::JumpIfTrue(t)
            | Op::JumpIfFalseKeep(t)
            | Op::JumpIfTrueKeep(t)
            | Op::JumpIfNotNullishKeep(t)
            | Op::TryEnter(t)
            | Op::ResumeNext(t)
            | Op::ResumeThrow(t)
            | Op::YieldStar(t)
            | Op::ForInNext(t) => target[t as usize] = true,
            _ => {}
        }
    }
    for tab in &code.fin_tables {
        for a in tab {
            if a.goto != GOTO_RETURN {
                target[a.goto as usize] = true;
            }
        }
    }
    let free = |i: usize| i < n && !target[i];
    let ops = &mut code.ops;
    // Where the instructions start that are left.
    let mut starts = Vec::with_capacity(n);
    let mut pc = 0;
    while pc < n {
        starts.push(pc);
        // A pattern only looks forward, so what is behind can be written over at once.
        let at = |i: usize| -> Option<Op> { ops.get(i).copied() };
        let op = ops[pc];
        let (new, skip) = match (op, at(pc + 1), at(pc + 2)) {
            // `s++` / `s--` as a statement, in its postfix and prefix forms.
            (Op::GetLocal(s), Some(Op::ToNumeric), Some(Op::Dup))
                if (1..=6).all(|d| free(pc + d))
                    && matches!(at(pc + 3), Some(Op::Inc | Op::Dec))
                    && at(pc + 4) == Some(Op::SetLocal(s))
                    && at(pc + 5) == Some(Op::Pop)
                    && at(pc + 6) == Some(Op::Pop) =>
            {
                (Some(Op::StepLocal(s, at(pc + 3) == Some(Op::Inc), 6)), 6)
            }
            (Op::GetLocal(s), Some(step @ (Op::Inc | Op::Dec)), Some(Op::SetLocal(s2)))
                if s == s2 && (1..=3).all(|d| free(pc + d)) && at(pc + 3) == Some(Op::Pop) =>
            {
                (Some(Op::StepLocal(s, step == Op::Inc, 3)), 3)
            }
            (Op::GetLocal(a), Some(Op::GetLocal(b)), Some(m))
                if free(pc + 1)
                    && free(pc + 2)
                    && bk_of(m).is_some_and(is_cmp)
                    && free(pc + 3)
                    && matches!(at(pc + 3), Some(Op::JumpIfFalse(_))) =>
            {
                let Some(Op::JumpIfFalse(t)) = at(pc + 3) else {
                    unreachable!()
                };
                (Some(Op::JNotLL(bk_of(m).unwrap(), a, b, t)), 3)
            }
            (Op::GetLocal(a), Some(Op::GetLocal(b)), Some(m))
                if free(pc + 1) && free(pc + 2) && bk_of(m).is_some_and(|k| !is_cmp(k)) =>
            {
                (Some(Op::LocalBinL(bk_of(m).unwrap(), a, b)), 2)
            }
            (Op::GetLocal(a), Some(Op::GetLocal(i)), Some(Op::GetElem)) if free(pc + 1) && free(pc + 2) => {
                (Some(Op::LocalElemL(a, i)), 2)
            }
            (Op::GetLocal(a), Some(Op::GetLocal(b)), _) if free(pc + 1) => (Some(Op::GetLocal2(a, b)), 1),
            (Op::GetLocal(i), Some(Op::GetElem), _) if free(pc + 1) => (Some(Op::ElemL(i)), 1),
            (Op::SetElem, Some(Op::Pop), _) if free(pc + 1) => (Some(Op::SetElemPop), 1),
            (m, Some(Op::SetLocal(s)), Some(Op::Pop))
                if free(pc + 1) && free(pc + 2) && bk_of(m).is_some_and(|k| !is_cmp(k)) =>
            {
                (Some(Op::BinSetLocal(bk_of(m).unwrap(), s)), 2)
            }
            (Op::Num(c), Some(m), Some(Op::JumpIfFalse(t)))
                if free(pc + 1) && free(pc + 2) && bk_of(m).is_some_and(is_cmp) =>
            {
                (Some(Op::JNotK(bk_of(m).unwrap(), c, t)), 2)
            }
            (m, Some(Op::JumpIfFalse(t)), _) if free(pc + 1) && bk_of(m).is_some_and(is_cmp) => {
                (Some(Op::JNot(bk_of(m).unwrap(), t)), 1)
            }
            (Op::Num(c), Some(m), _) if free(pc + 1) && bk_of(m).is_some() => (Some(Op::BinK(bk_of(m).unwrap(), c)), 1),
            (Op::GetLocal(s), Some(Op::Num(c)), Some(m))
                if free(pc + 1) && free(pc + 2) && bk_of(m).is_some_and(|b| !is_cmp(b)) =>
            {
                (Some(Op::LocalBinK(bk_of(m).unwrap(), s, c)), 2)
            }
            (Op::SetGlobal(a, st), Some(Op::Pop), _) if free(pc + 1) => (Some(Op::SetGlobalPop(a, st)), 1),
            (Op::SetLocal(s), Some(Op::Pop), _) if free(pc + 1) => (Some(Op::SetLocalPop(s)), 1),
            (Op::SetProp(a, ic), Some(Op::Pop), _) if free(pc + 1) => (Some(Op::SetPropPop(a, ic)), 1),
            (Op::GetGlobal(g), Some(Op::GetProp(a, ic)), _) if free(pc + 1) => (Some(Op::GetGlobalProp(g, a, ic)), 1),
            (Op::GetLocal(s), Some(Op::GetProp(a, ic)), _) if free(pc + 1) => (Some(Op::GetLocalProp(s, a, ic)), 1),
            _ => (None, 0),
        };
        match new {
            Some(o) => {
                ops[pc] = o;
                pc += 1 + skip;
            }
            None => pc += 1,
        }
    }
    fuse_globals(ops);
    pair(ops, &starts);
}

/// Let an instruction do what the ones after it would do as well. Nothing after it changes, so a jump to there is
/// no obstacle, and it can always leave the rest to them. `starts` are the places of the instructions.
fn pair(ops: &mut [Op], starts: &[usize]) {
    for (i, &pc) in starts.iter().enumerate() {
        let at = |d: usize| starts.get(i + d).map(|&p| ops[p]);
        ops[pc] = match (ops[pc], at(1), at(2)) {
            (Op::StepLocal(s, up, rest), Some(Op::Jump(t)), _) => Op::StepLocalJump(s, up, rest, t),
            (Op::Pop, Some(Op::Jump(t)), _) => Op::PopJump(t),
            (Op::Dup, Some(Op::GetProp(a, ic)), Some(Op::Swap)) => Op::Method(a, ic),
            (Op::Dup, Some(Op::GetProp(a, ic)), _) => Op::DupProp(a, ic),
            (Op::GetLocal(s), Some(Op::Dup), Some(Op::GetProp(a, ic))) => {
                if at(3) == Some(Op::Swap) {
                    Op::LocalMethod(s, a, ic)
                } else {
                    Op::LocalDupProp(s, a, ic)
                }
            }
            (Op::GetLocal(s), Some(Op::JNot(bk, t)), _) => Op::JNotL(bk, s, t),
            (Op::GetLocal(s), Some(m), _) if bk_of(m).is_some_and(|k| !is_cmp(k)) => Op::BinL(bk_of(m).unwrap(), s),
            (Op::LocalBinL(bk, a, b), Some(Op::SetLocalPop(d)), _) => Op::LocalBinLSet(bk, a, b, d),
            (Op::ElemL(i), Some(Op::ElemL(j)), _) => Op::ElemL2(i, j),
            (Op::LocalElemL(a, i), Some(Op::ElemL(j)), _) => Op::LocalElemL2(a, i, j),
            (Op::StrictEq, Some(Op::JumpIfTrue(t)), _) => Op::JStrictEq(t),
            (Op::ToNumeric, Some(Op::Dup), Some(step @ (Op::Inc | Op::Dec))) => Op::PostStep(step == Op::Inc),
            (op, ..) => op,
        };
    }
}

/// Pairs that begin with the read of a global. They leave the second op as it is and in its place, and go on with it
/// if they did not do it, so it does not matter whether something jumps there.
fn fuse_globals(ops: &mut [Op]) {
    for pc in 0..ops.len() {
        let Op::GetGlobal(a) = ops[pc] else { continue };
        ops[pc] = match ops[pc + 1..] {
            [Op::ToNumeric, Op::Dup, step @ (Op::Inc | Op::Dec), Op::SetGlobalPop(b, _), _, Op::Pop, ..] if a == b => {
                Op::StepGlobal(a, step == Op::Inc, 6)
            }
            [Op::ToNumeric, Op::Dup, step @ (Op::Inc | Op::Dec), Op::SetGlobalPop(b, _), ..] if a == b => {
                Op::StepGlobal(a, step == Op::Inc, STEP_KEEPS)
            }
            [step @ (Op::Inc | Op::Dec), Op::SetGlobalPop(b, _), ..] if a == b => Op::StepGlobal(a, step == Op::Inc, 3),
            [Op::GetGlobal(b), Op::JNot(bk, t), ..] => Op::JNotGG(bk, a, b, t),
            [Op::GetGlobal(b), ..] => Op::GetGlobal2(a, b),
            [Op::Undef, ..] => Op::GetGlobalUndef(a),
            [Op::ElemL(i), ..] => Op::GetGlobalElemL(a, i),
            [Op::Dup, Op::GetProp(p, ic), Op::Swap, ..] => Op::GetGlobalMethod(a, p, ic),
            _ => continue,
        };
    }
}
