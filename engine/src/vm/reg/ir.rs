//! The register instruction set. Register `r` of a frame is `stack[base + r]`:
//! locals first (the same slots the stack bytecode uses), then one register per
//! operand-stack depth, then a few scratch registers. Every instruction names
//! its operands and its destination, so a value is never pushed and popped.

use crate::atom::Atom;
use crate::vm::code::Bk;

pub type Reg = u16;
pub type Pc = u32;

/// Operators that are not specialised: they take the slow path anyway.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenBin {
    Exp,
    Shl,
    Shr,
    UShr,
    BitAnd,
    BitOr,
    BitXor,
    Eq,
    Ne,
    In,
    Instanceof,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnKind {
    Neg,
    Plus,
    Not,
    BitNot,
    Typeof,
}

/// Destination first, then sources, as in `Mov(dst, src)`.
#[derive(Clone, Copy, Debug)]
pub enum RI {
    // ---- loads
    Undef(Reg),
    Null(Reg),
    Bool(Reg, bool),
    Num(Reg, f64),
    /// Allocates a fresh string, as `Op::Str` does.
    Str(Reg, u32),
    /// The uninitialized marker of a `let` slot.
    Empty(Reg),
    Mov(Reg, Reg),
    /// Exchange two registers: one instruction, as the stack machine's `Swap` is one.
    Swap(Reg, Reg),
    This(Reg),
    Callee(Reg),
    /// `dst = src`, ReferenceError if `src` is uninitialized.
    ChkMov(Reg, Reg, Atom),
    /// ReferenceError if the slot is uninitialized (before a checked write).
    ChkInit(Reg, Atom),

    // ---- scopes
    GetEnv(Reg, u16, u16),
    GetEnvChk(Reg, u16, u16, Atom),
    SetEnv(Reg, u16, u16),
    SetEnvChk(Reg, u16, u16, Atom),
    PushEnv(u16),
    PopEnv,
    CloneEnv,
    ConstAssign,

    // ---- globals
    GetGlobal(Reg, Atom),
    TypeofGlobal(Reg, Atom),
    SetGlobal(Reg, Atom, bool),
    DeleteGlobal(Reg, Atom),
    DeclGlobalVar(Atom),
    DeclGlobalFn(Reg, Atom),
    DeclGlobalLex(Atom, bool),
    InitGlobalLex(Reg, Atom),

    // ---- properties and literals
    GetProp(Reg, Reg, Atom),
    /// `obj, value`
    SetProp(Reg, Reg, Atom),
    GetElem(Reg, Reg, Reg),
    /// `obj, key, value`
    SetElem(Reg, Reg, Reg),
    DeleteProp(Reg, Reg, Atom),
    DeleteElem(Reg, Reg, Reg),
    /// `dst, obj, key`: the key converted once, for a compound assignment to an element.
    ElemKey(Reg, Reg, Reg),
    NewObject(Reg),
    InitProp(Reg, Reg, Atom),
    InitElem(Reg, Reg, Reg),
    InitProto(Reg, Reg),
    InitGetter(Reg, Reg, Atom),
    InitSetter(Reg, Reg, Atom),
    NewArray(Reg),
    ArrayPush(Reg, Reg),
    ArrayHole(Reg),
    Closure(Reg, u32),

    // ---- calls: the callee is in `f`, `this` in `f + 1`, arguments after
    Call(Reg, u16),
    New(Reg, u16),
    Return(Reg),
    Throw(Reg),

    // ---- operators
    Bin(Bk, Reg, Reg, Reg),
    BinK(Bk, Reg, Reg, f64),
    Gen(GenBin, Reg, Reg, Reg),
    Un(UnKind, Reg, Reg),
    Inc(Reg, Reg),
    Dec(Reg, Reg),
    ToNum(Reg, Reg),

    // ---- control
    Jmp(Pc),
    JmpF(Reg, Pc),
    JmpT(Reg, Pc),
    /// Jump if the value is neither null nor undefined.
    JmpNotNullish(Reg, Pc),
    /// Fused compare and branch: jump if `!(a op b)`.
    JNot(Bk, Reg, Reg, Pc),
    JNotK(Bk, Reg, Pc, f64),
    /// `handler pc`, `register that receives the thrown value`
    Try(Pc, Reg),
    TryLeave,
    ForInPrep(Reg, Reg),
    /// `iterator, key destination, jump target when exhausted`
    ForInNext(Reg, Reg, Pc),
}

/// A function lowered to registers.
#[derive(Debug)]
pub struct RegCode {
    pub ops: Vec<RI>,
    /// Registers in the frame: locals, operand depths and scratch.
    pub nregs: u32,
    pub strs: Vec<crate::chars::Chars>,
    /// `Code::base`, for `Closure`.
    pub base: u32,
}

impl RI {
    /// Rewrite the destination of a value-producing instruction.
    pub fn set_dst(&mut self, d: Reg) -> bool {
        use RI::*;
        match self {
            Undef(x)
            | Null(x)
            | Bool(x, _)
            | Num(x, _)
            | Str(x, _)
            | Mov(x, _)
            | This(x)
            | Callee(x)
            | ChkMov(x, _, _)
            | GetEnv(x, _, _)
            | GetEnvChk(x, _, _, _)
            | GetGlobal(x, _)
            | TypeofGlobal(x, _)
            | DeleteGlobal(x, _)
            | GetProp(x, _, _)
            | GetElem(x, _, _)
            | DeleteProp(x, _, _)
            | DeleteElem(x, _, _)
            | ElemKey(x, _, _)
            | NewObject(x)
            | NewArray(x)
            | Closure(x, _)
            | Bin(_, x, _, _)
            | BinK(_, x, _, _)
            | Gen(_, x, _, _)
            | Un(_, x, _)
            | Inc(x, _)
            | Dec(x, _)
            | ToNum(x, _) => {
                *x = d;
                true
            }
            _ => false,
        }
    }
}
