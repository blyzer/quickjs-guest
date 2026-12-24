//! Superinstructions for the stack machine, applied to every function when it loads.
//!
//! A fused op replaces the first instruction of its pattern and skips the rest, so
//! the code keeps its length and every jump target stays valid. A pattern is
//! only fused when nothing jumps into its middle. Each fused op costs one unit of
//! fuel, like any instruction, so fuel is lower than for the unfused code.

use super::code::{Bk, Code, Op, GOTO_RETURN};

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
    let at = |i: usize| -> Option<Op> { code.ops.get(i).copied() };
    let free = |i: usize| i < n && !target[i];
    let mut rewrites: Vec<(usize, Op)> = Vec::new();
    let mut pc = 0;
    while pc < n {
        let op = code.ops[pc];
        let (new, skip) = match (op, at(pc + 1), at(pc + 2)) {
            // `s++` / `s--` as a statement, in its postfix and prefix forms.
            (Op::GetLocal(s), Some(Op::ToNumeric), Some(Op::Dup))
                if (1..=6).all(|d| free(pc + d))
                    && matches!(at(pc + 3), Some(Op::Inc | Op::Dec))
                    && at(pc + 4) == Some(Op::SetLocal(s))
                    && at(pc + 5) == Some(Op::Pop)
                    && at(pc + 6) == Some(Op::Pop) =>
            {
                (Some(Op::StepLocal(s, at(pc + 3) == Some(Op::Inc))), 6)
            }
            (Op::GetLocal(s), Some(step @ (Op::Inc | Op::Dec)), Some(Op::SetLocal(s2)))
                if s == s2 && (1..=3).all(|d| free(pc + d)) && at(pc + 3) == Some(Op::Pop) =>
            {
                (Some(Op::StepLocal(s, step == Op::Inc)), 3)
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
                rewrites.push((pc, o));
                pc += 1 + skip;
            }
            None => pc += 1,
        }
    }
    for (pc, o) in rewrites {
        code.ops[pc] = o;
    }
}
