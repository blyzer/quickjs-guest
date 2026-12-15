//! Bytecode. A function compiles to a flat list of [`Op`]s for a stack machine:
//! operands live on the value stack, locals live in frame slots chosen at
//! compile time, and variables captured by inner functions live in heap
//! scopes reached by (hops, index).
//!
//! Everything here is plain data with no heap handles except atoms (which the
//! compiler makes permanent), so a compiled function can be kept, shared
//! between runs, and serialized for a snapshot.

use crate::atom::Atom;
use crate::chars::Chars;

/// A jump target while compiling; resolved to a pc by [`Code`] finishing.
pub type Label = u32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    // ---- constants and the stack
    Undef,
    Null,
    True,
    False,
    Num(f64),
    /// Push the string constant `strs[i]`.
    Str(u32),
    Pop,
    Dup,
    /// `a b -> a b a b`
    Dup2,
    /// `a b -> b a`
    Swap,
    /// `a b -> b a b`
    Insert1,
    /// `a b c -> c a b c`
    Insert2,
    /// `a b c -> b c a`
    Rot3,
    This,
    /// The global object: the `this` of a script, as an arrow function at the top level sees it.
    GlobalThis,
    /// The running function itself (a function expression's own name).
    Callee,

    // ---- variables
    GetLocal(u32),
    /// Read a `let`/`const`/`class` slot: a ReferenceError while uninitialized.
    GetLocalChk(u32, Atom),
    /// Store the top of the stack (it stays there).
    SetLocal(u32),
    SetLocalChk(u32, Atom),
    /// Pop into a slot with no checks: the declaration's own initialization.
    InitLocal(u32),
    /// Mark a slot uninitialized (entering a block with `let`).
    ClearLocal(u32),
    GetEnv(u16, u16),
    GetEnvChk(u16, u16, Atom),
    SetEnv(u16, u16),
    SetEnvChk(u16, u16, Atom),
    InitEnv(u16, u16),
    /// Enter a scope of `n` captured variables.
    PushEnv(u16),
    PopEnv,
    /// Replace the current scope by a copy of itself (a `for (let ...)` iteration).
    CloneEnv,
    /// Assignment to a `const`: evaluates to a TypeError.
    ConstAssign(Atom),
    GetGlobal(Atom),
    TypeofGlobal(Atom),
    /// Store the top of the stack in a global (strict: the global must exist).
    SetGlobal(Atom, bool),
    DeleteGlobal(Atom),
    /// `var x` at the top level: create the property if it is missing.
    DeclGlobalVar(Atom),
    /// A top-level function declaration: pop the function and define it.
    DeclGlobalFn(Atom),
    /// A top-level `let`/`const`: create the binding uninitialized.
    DeclGlobalLex(Atom, bool),
    /// Pop into a top-level `let`/`const`.
    InitGlobalLex(Atom),

    // ---- properties and literals
    GetProp(Atom),
    /// `obj value -> value`
    SetProp(Atom),
    GetElem,
    /// `obj key value -> value`
    SetElem,
    DeleteProp(Atom),
    DeleteElem,
    NewObject,
    /// `obj value -> obj`
    InitProp(Atom),
    /// `obj key value -> obj`
    InitElem,
    /// `obj value -> obj`: `{ __proto__: value }`
    InitProto,
    /// `obj fn -> obj`
    InitGetter(Atom),
    InitSetter(Atom),
    /// `obj key fn -> obj`: an accessor under a computed key.
    InitGetterElem,
    InitSetterElem,
    /// `key -> key`: the property key a computed name converts to (`ToPropertyKey`, once).
    ToKey,
    /// `key fn -> key fn`: name the function after the key (0 plain, 1 `get `, 2 `set `).
    SetFnName(u8),
    NewArray,
    /// `arr value -> arr`
    ArrayPush,
    /// `arr -> arr` with the length one more (an elision).
    ArrayHole,
    Closure(u32),

    // ---- calls
    /// `fn this a1 .. an -> result`
    Call(u32),
    /// `ctor a1 .. an -> object`
    New(u32),
    Return,
    Throw,

    // ---- operators
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Exp,
    Shl,
    Shr,
    UShr,
    BitAnd,
    BitOr,
    BitXor,
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
    Ne,
    StrictEq,
    StrictNe,
    In,
    Instanceof,
    Neg,
    Plus,
    Not,
    BitNot,
    Typeof,
    /// `ToString` with the string hint: a template literal's substitution.
    ToStr,
    Inc,
    Dec,
    ToNumeric,

    // ---- control
    Jump(Label),
    JumpIfFalse(Label),
    JumpIfTrue(Label),
    /// Jump if the top is falsy and keep it; otherwise pop it (`&&`).
    JumpIfFalseKeep(Label),
    JumpIfTrueKeep(Label),
    /// Jump, keeping the top, if it is neither null nor undefined; else pop it (`??`).
    JumpIfNotNullishKeep(Label),
    /// Pop; jump if the value was not `undefined` (a default parameter).
    JumpIfNotUndef(Label),
    /// Push an exception handler that resumes at the label with the thrown value.
    TryEnter(Label),
    /// `TryEnter` for a handler that resumes with the stack one value shorter than now.
    TryEnterBelow(Label),
    TryLeave,
    /// End of a `finally` block: `value kind ->`, dispatching on the kind through
    /// `Code::fin_tables[n]`.
    EndFinally(u32),
    /// `obj -> iterator`
    ForInPrep,
    /// `iterator -> iterator key`, or jump to the label when the keys are used up.
    ForInNext(Label),
    /// `iterable -> iterator next` (`GetIterator`).
    GetIterator,
    /// `iterator next -> iterator next value`, or jump to the label when the iterator is done.
    IterNext(Label),
    /// Close (call `return` on) the iterator that sits under the top `n` values.
    IterClose(u32),
    /// `iterator next exception -> same`: close the iterator, dropping errors from `return`.
    IterCloseThrow,
    /// Remove the value `n` below the top of the stack.
    Nip(u32),
    /// `array iterable -> array`: append everything the iterable yields.
    ArraySpread,
    /// `callee this array -> result`: a call whose arguments are the array's elements.
    CallSpread,
    /// `callee array -> result`: `new` with the array's elements as arguments.
    NewSpread,

    // ---- fused ops (spike control, `reg::fuse`). Each sits where its first
    // instruction was and skips the rest, so the code keeps its length and
    // every jump target stays valid. Charged as one instruction.
    /// `Num(c); Add` and friends: `a -> a op c`.
    #[cfg(feature = "spike")]
    BinK(Bk, f64),
    /// `Num(c); Lt; JumpIfFalse(t)` and friends: pop `a`, jump if `!(a op c)`.
    #[cfg(feature = "spike")]
    JNotK(Bk, f64, Label),
    /// `Lt; JumpIfFalse(t)` and friends: pop `a b`, jump if `!(a op b)`.
    #[cfg(feature = "spike")]
    JNot(Bk, Label),
    /// `GetLocal(s); Num(c); op`.
    #[cfg(feature = "spike")]
    LocalBinK(Bk, u32, f64),
    /// `SetGlobal(a); Pop`.
    #[cfg(feature = "spike")]
    SetGlobalPop(Atom, bool),
    /// `SetLocal(s); Pop`.
    #[cfg(feature = "spike")]
    SetLocalPop(u32),
    /// `SetProp(a); Pop`.
    #[cfg(feature = "spike")]
    SetPropPop(Atom),
    /// `GetGlobal(g); GetProp(a)`.
    #[cfg(feature = "spike")]
    GetGlobalProp(Atom, Atom),
    /// `GetLocal(s); GetProp(a)`.
    #[cfg(feature = "spike")]
    GetLocalProp(u32, Atom),
}

/// The binary operators the fused stack ops and the register ops specialize.
#[cfg(feature = "spike")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bk {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Lt,
    Gt,
    Le,
    Ge,
    StrictEq,
    StrictNe,
}

/// Completion kinds of a `finally` record. Kinds from [`KIND_FIRST_JUMP`] up are
/// registered per `break`, `continue` or `return` that crosses a `finally`.
pub const KIND_NORMAL: u32 = 0;
pub const KIND_THROW: u32 = 1;
pub const KIND_RETURN: u32 = 2;
pub const KIND_FIRST_JUMP: u32 = 3;
/// The `goto` of a return that has no further `finally` to run.
pub const GOTO_RETURN: u32 = u32::MAX;

/// What a `finally` does when it ends with a pending `break`, `continue` or `return`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FinAction {
    pub kind: u32,
    /// Exception handlers of enclosing `try` blocks that the jump leaves.
    pub leave: u32,
    /// Stack values owned by enclosing loops that the jump leaves (`for-in` iterators).
    pub drop: u32,
    /// Heap scopes of enclosing blocks that the jump leaves.
    pub envs: u32,
    pub goto: u32,
    /// Keep the record and run the next outer `finally` there.
    pub keep: bool,
}

#[derive(Debug)]
pub struct Code {
    pub name: Option<Atom>,
    /// Arguments copied into the frame (the named parameters; a rest parameter is separate).
    pub nparams: u32,
    /// The function's `length`: the parameters before the first default or rest parameter.
    pub length: u32,
    /// The local slot that receives the array of the arguments past `nparams`.
    pub rest_slot: Option<u32>,
    pub nlocals: u32,
    pub strict: bool,
    /// The program itself, as opposed to a function.
    pub is_program: bool,
    /// Not a constructor and has no `prototype`: methods, getters and setters.
    pub is_method: bool,
    /// Index of this module's first code in the machine's code table.
    pub base: u32,
    /// Which source text (an index into the machine's sources) `src` points into.
    pub source: u32,
    pub ops: Vec<Op>,
    pub strs: Vec<Chars>,
    pub fin_tables: Vec<Vec<FinAction>>,
    /// Source text range, for `Function.prototype.toString`.
    pub src: (u32, u32),
}

/// A compiled program: code 0 is the script, the rest are its functions.
#[derive(Debug)]
pub struct Module {
    pub codes: Vec<Code>,
}
