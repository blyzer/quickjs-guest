//! Bytecode. A function compiles to a flat list of [`Op`]s for a stack machine:
//! operands live on the value stack, locals live in frame slots chosen at
//! compile time, and variables captured by inner functions live in heap
//! scopes reached by (hops, index).
//!
//! Everything here is plain data with no heap handles except atoms, which stay as long as the unit the code
//! was loaded with (`units.rs`), and the caches of its property sites.

use super::units::Unit;
use crate::arena::Handle;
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
    /// `a b c d -> d a b c d`.
    Insert3,
    /// `a b c -> b c a`
    Rot3,
    This,
    /// The global object: the `this` of a script, as an arrow function at the top level sees it.
    GlobalThis,
    /// The running function itself (a function expression's own name).
    Callee,
    /// `array -> arguments`: the arguments object for the arguments in the array; `true` makes it
    /// mapped to the parameters (a sloppy function with simple parameters).
    MakeArguments(bool),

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
    /// Read an imported name: the slot, in a module's scope, leads to the variable of the module that
    /// exports it. A ReferenceError while that is uninitialized.
    GetImport(u16, u16, Atom),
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
    /// `import(specifier, options)`: the promise takes the place of both.
    ImportCall,
    ImportMeta,
    /// `delete super.x`: always a ReferenceError (after `this` was checked and the key evaluated).
    SuperDelete,
    /// `f() = 1`: the call was made, and then it is a ReferenceError.
    BadTarget,
    /// `proto this key -> proto this key current`: read `super[key]`, keeping the three.
    SuperGetKeep,
    /// `proto this key value -> value`, or with bit 1 set `value proto this key -> `: set `super[key]`
    /// with `this` as the receiver. Bit 0 is strictness (a refused set is a TypeError).
    SuperSet(u8),
    GetGlobal(Atom),
    TypeofGlobal(Atom),
    /// Store the top of the stack in a global (strict: the global must exist).
    SetGlobal(Atom, bool),
    DeleteGlobal(Atom),
    /// `var x` at the top level: create the property if it is missing.
    DeclGlobalVar(Atom),
    /// The global variable that a function declared in a block sets (Annex B.3.2), which `delete` can
    /// remove if the flag is set: create it if it is not there, and push whether there is one to set.
    DeclBlockFn(Atom, bool),
    /// A top-level function declaration: pop the function and define it.
    DeclGlobalFn(Atom),
    /// A top-level `let`/`const`: create the binding uninitialized.
    DeclGlobalLex(Atom, bool),
    /// Pop into a top-level `let`/`const`.
    InitGlobalLex(Atom),

    // ---- properties and literals
    /// `obj -> obj.a`; the `u32` names the site's inline cache (assigned when the code loads).
    GetProp(Atom, u32),
    /// `obj value -> value`
    SetProp(Atom, u32),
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
    /// `v -> v`: a TypeError when `v` is undefined or null (the value being destructured).
    RequireCoercible,
    /// `-> value`: the next value of the iterator in the three local slots (iterator, `next`,
    /// done flag), `undefined` once it is done.
    DStep(u32, u32, u32),
    /// `array -> array`: append every value the iterator has left.
    DRest(u32, u32, u32),
    /// Close the iterator (iterator slot, done slot) unless it is done: a normal completion.
    DClose(u32, u32),
    /// `exc -> exc`: close the iterator unless it is done, dropping errors, as an exception passes.
    DAbort(u32, u32),
    /// `k1 .. kn -> object`: a new object with the own enumerable properties of the local slot's
    /// value, except the n keys.
    ObjRest(u32, u32),
    /// `obj src -> obj`: copy the own enumerable properties of `src` onto `obj`.
    ObjSpread,
    /// `key -> key`: the property key a computed name converts to (`ToPropertyKey`, once).
    ToKey,
    /// `key fn -> key fn`: name the function after the key (0 plain, 1 `get `, 2 `set `). With `NAME_CLASS`
    /// it is `key ctor proto -> key ctor proto`.
    SetFnName(u8),
    NewArray,
    /// `arr value -> arr`
    ArrayPush,
    /// `arr -> arr` with the length one more (an elision).
    ArrayHole,
    Closure(u32),
    /// `-> regexp`: a new `RegExp` from a literal. The operands index the compiled program in the
    /// code's `regexps` and the pattern text in its strings. The program is built once, when the
    /// script is compiled; each evaluation only makes the object.
    RegExp(u32, u32),

    // ---- classes
    /// `[heritage] -> ctor proto`: make the class's constructor from the code and its prototype
    /// object. The flag is 1 when a heritage value is on the stack (a `null` heritage included).
    ClassDef(u32, u8),
    /// `target fn -> target`: a method (0), getter (1) or setter (2) under a name; not enumerable.
    ClassMember(u8, Atom),
    /// `target key fn -> target`: the same under a computed key.
    ClassMemberElem(u8),
    /// `obj key value -> obj`: define a class field (an own, enumerable, writable data property).
    DefField,
    /// `str -> private`: a fresh private name with that description.
    NewPrivate,
    /// `obj private -> value`: read a private field, method or accessor.
    PrivGet,
    /// `obj private value -> value`: write a private field (or call a private setter).
    PrivSet,
    /// `private obj -> bool`: `#x in obj`.
    PrivIn,
    /// Define a private member on `obj` (which stays): `obj private value ->` for a field (0) or
    /// a method (1), `obj private getter setter ->` for an accessor (2).
    PrivDef(u8),
    /// `obj -> proto`: the prototype of `obj` (`null` for none), the base of a `super.x` lookup.
    ProtoOf,
    /// `proto this -> value`: `super.name`.
    SuperGetProp(Atom),
    /// `proto this key -> value`: `super[key]`.
    SuperGetElem,
    /// `-> parent parent`: the active function's `[[Prototype]]`, twice. `super(...)` is
    /// `SuperPrep`, the arguments, `SuperNt`, then `New` (or `NewSpread`) and `SuperBind`, so the
    /// parent's frame is an ordinary `new` frame and costs no native stack however long the chain.
    SuperPrep,
    /// `parent parent a1 .. an -> same`: check that the parent is a constructor (`n` values sit
    /// above it) and make the running frame's `new.target` the one the next `New` passes on.
    /// With [`SUPER_CELL`] or [`SUPER_CELL_BIND`] it is a step of a `super(...)` whose
    /// constructor keeps its `this` in the heap (see there).
    SuperNt(u32),
    /// `parent result -> result`: bind the result as `this` (a second `super()` is an error).
    SuperBind,
    /// Before the call of a callee named `eval` with so many arguments ([`EVAL_SPREAD`]: one array of
    /// them): `callee this a1 .. an -> value true` when the callee is the intrinsic `eval`, having run
    /// the text at this site of its unit's `Unit::evals`; else push `false`.
    DirectEval(u32, u32),
    /// A step of a `with` statement, by one of the `WITH_` kinds, on the name that is its atom.
    With(Atom, u8),
    /// A step of a scope with a `using`, by one of the `DISPOSE_` kinds.
    Dispose(u8),
    /// `value -> value`, in a plain async function or a generator just before `Return`: when the body
    /// runs inline on its caller's frame stack, an async function settles its promise with the value
    /// and leaves the promise as the call's result, and a generator ends here (its frame goes and
    /// the frame below gets `{ value, done: true }`). Otherwise nothing.
    BodyDone,
    /// `-> new.target`
    NewTarget,
    /// In a generator, once the parameters are bound: make the generator object around the
    /// running frame and return it to the caller. In an async function, before its parameters are
    /// initialized: make the function's state object around the running frame, run the body to
    /// its first `await`, and return the promise the call gives. (One op for both: another variant
    /// in this enum moves the code the compiler makes for the interpreter loop and costs every
    /// program 3% to 4% in instructions.)
    GenStart,
    /// `value ->`: suspend the generator and hand `value` to whoever resumed it. When it is resumed
    /// the stack holds `received mode` (mode 0 `next`, 1 `throw`, 2 `return`).
    Yield,
    /// `received mode`: after a resume. Mode 0 pops the mode and jumps; any other leaves both.
    ResumeNext(Label),
    /// `received mode`: mode 1 pops the mode and falls through to a `throw`; mode 2 jumps.
    ResumeThrow(Label),
    /// `iterator next received mode -> value`: one step of `yield*`. While the inner iterator is not
    /// done this suspends the generator on the same instruction; when it is, it leaves the value,
    /// jumping to the label when the generator was asked to return.
    YieldStar(Label),
    /// `value -> `: `Yield` for an async generator's `yield`. The driver tells it from an `await`
    /// (which also suspends with `Yield`) by this op.
    YieldAsync,
    /// `this` in a derived class's constructor: a ReferenceError until `super(...)` has returned.
    ThisChecked,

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
    /// `iterable -> iterator next` for `for await`: the async iterator, or an async-from-sync
    /// wrapper around the sync one.
    GetAsyncIterator,
    /// `iterator next -> iterator next result`: call `next` on `iterator`; the result is awaited by
    /// the code that follows.
    AsyncIterCall,
    /// `iterator next result -> iterator next value`; or, when the awaited result says the iterator
    /// is done, `iterator next` and a jump. A result that is not an object is a TypeError.
    AsyncIterStep(Label),
    /// Close the async iterator under the top `n` values: push the result of its `return` (to be
    /// awaited), or jump when it has none.
    AsyncIterReturn(u32, Label),
    /// `result -> `: the awaited result of `return` must be an object.
    AsyncIterCloseCheck,
    /// `iterator next exception -> same result`, or the same stack and a jump: close for a throw,
    /// dropping every error `return` makes.
    AsyncIterReturnQuiet(Label),
    /// `iterator next received mode -> iterator next mode result`: one step of an async `yield*`.
    /// Calls `next`, `throw` or `return` (by mode) on the iterator with `received`; the result is
    /// awaited by the code that follows. A missing `return` jumps to the first label and a missing
    /// `throw` to the second, with `iterator next received` on the stack.
    AsyncYsCall(Label, Label),
    /// `iterator next mode result -> iterator next mode value`: the awaited result must be an
    /// object. When it is done this jumps to the label (the value left is the return value of the
    /// delegation); otherwise it falls through with the value to yield.
    AsyncYsStep(Label),
    /// `iterator next received mode`: jump to the label unless `mode` is a return, which has to
    /// await `received` first.
    AsyncYsUnwrap(Label),
    /// `iterator next mode value -> iterator next value`; jumps to the label when `mode` was a return.
    AsyncYsFinish(Label),
    /// Throw the TypeError for a delegate that cannot take a `throw`.
    AsyncYsNoThrow,
    /// Close (call `return` on) the iterator that sits under the top `n` values.
    IterClose(u32),
    /// `iterator next exception -> same`: close the iterator, dropping errors from `return`.
    IterCloseThrow,
    /// Remove the value `n` below the top of the stack.
    Nip(u32),
    /// Before the `return` a `yield` was resumed with: drop the operands under the value on top. What
    /// stays is what the frame had at the innermost handler (after skipping the first number of
    /// them) or at its start, and the second number of values above that.
    DropOperands(u32, u32),
    /// `array iterator next -> array`: append everything the iterator yields.
    ArraySpread,
    /// `callee this array -> result`: a call whose arguments are the array's elements.
    CallSpread,
    /// `callee array -> result`: `new` with the array's elements as arguments.
    NewSpread,

    // ---- fused ops (`fuse.rs`). Each sits where its first
    // instruction was and skips the rest, so the code keeps its length and
    // every jump target stays valid. Charged as one instruction.
    /// `Num(c); Add` and friends: `a -> a op c`.
    BinK(Bk, f64),
    /// `Num(c); Lt; JumpIfFalse(t)` and friends: pop `a`, jump if `!(a op c)`.
    JNotK(Bk, f64, Label),
    /// `Lt; JumpIfFalse(t)` and friends: pop `a b`, jump if `!(a op b)`.
    JNot(Bk, Label),
    /// `GetLocal(s); Num(c); op`.
    LocalBinK(Bk, u32, f64),
    /// `SetGlobal(a); Pop`.
    SetGlobalPop(Atom, bool),
    /// `SetLocal(s); Pop`.
    SetLocalPop(u32),
    /// `SetProp(a); Pop`.
    SetPropPop(Atom, u32),
    /// `GetGlobal(g); GetProp(a)`.
    GetGlobalProp(Atom, Atom, u32),
    /// `GetLocal(s); GetProp(a)`.
    GetLocalProp(u32, Atom, u32),
    /// `s++`, `s--`, `++s` or `--s` as a statement, on a local: `GetLocal(s); ToNumeric; Dup;
    /// Inc; SetLocal(s); Pop; Pop` or `GetLocal(s); Inc; SetLocal(s); Pop`. The flag is true
    /// for an increment, and the `u8` is how many ops the pattern has after its first.
    StepLocal(u32, bool, u8),
    /// `GetLocal(a); GetLocal(b); Lt; JumpIfFalse(t)` and friends.
    JNotLL(Bk, u32, u32, Label),
    /// `GetLocal(a); GetLocal(b); op`.
    LocalBinL(Bk, u32, u32),
    /// `GetLocal(a); GetLocal(b)`.
    GetLocal2(u32, u32),
    /// `GetLocal(a); GetLocal(i); GetElem`: `-> a[i]`.
    LocalElemL(u32, u32),
    /// `GetLocal(i); GetElem`: `obj -> obj[i]`.
    ElemL(u32),
    /// `SetElem; Pop`.
    SetElemPop,
    /// `op; SetLocal(s); Pop` for an arithmetic `op`: `a b ->`, storing `a op b` in the local.
    BinSetLocal(Bk, u32),

    // ---- pairs of the ops above (`fuse::pair`): each part costs what it costs alone. The op does all parts when nothing is
    // in the way, and else only the first: the next follows it in the code as ever.
    /// `StepLocal(s, up, rest); Jump(t)`.
    StepLocalJump(u32, bool, u8, Label),
    /// `Pop; Jump(t)`.
    PopJump(Label),
    /// `Dup; GetProp`: `obj -> obj obj.a`.
    DupProp(Atom, u32),
    /// `Dup; GetProp; Swap`: `obj -> obj.a obj`, a method and its `this`.
    Method(Atom, u32),
    /// `GetLocal(s); Dup; GetProp`.
    LocalDupProp(u32, Atom, u32),
    /// `GetLocal(s); Dup; GetProp; Swap`.
    LocalMethod(u32, Atom, u32),
    /// `GetLocal(s); op` for an arithmetic `op`.
    BinL(Bk, u32),
    /// `GetLocal(s); JNot(op, t)`.
    JNotL(Bk, u32, Label),
    /// `LocalBinL(op, a, b); SetLocalPop(d)`.
    LocalBinLSet(Bk, u32, u32, u32),
    /// `ElemL(i); ElemL(j)`.
    ElemL2(u32, u32),
    /// `LocalElemL(a, i); ElemL(j)`.
    LocalElemL2(u32, u32, u32),
    /// `StrictEq; JumpIfTrue(t)`.
    JStrictEq(Label),
    /// `ToNumeric; Dup; Inc` or `Dec`: `x -> x x+1`.
    PostStep(bool),

    // ---- the same for pairs that begin with the read of a global (`fuse::fuse_globals`).
    /// `g++`, `g--`, `++g` or `--g` as a statement, on a global: like `StepLocal`. The last is how many places
    /// follow the first one: a `Pop` in `SetGlobalPop` among them, so there is an op less. With `STEP_KEEPS` the
    /// old value stays on the stack (`GetGlobal; ToNumeric; Dup; Inc; SetGlobalPop`).
    StepGlobal(Atom, bool, u8),
    /// `GetGlobal(a); GetGlobal(b)`.
    GetGlobal2(Atom, Atom),
    /// `GetGlobal(f); Undef`: a function to call, and its `this`.
    GetGlobalUndef(Atom),
    /// `GetGlobal(a); ElemL(i)`.
    GetGlobalElemL(Atom, u32),
    /// `GetGlobal(g); Dup; GetProp(a); Swap`: a method to call, and its `this`.
    GetGlobalMethod(Atom, Atom, u32),
    /// `GetGlobal(a); GetGlobal(b); JNot(t)`.
    JNotGG(Bk, Atom, Atom, Label),
}

/// The places after a `StepGlobal` that leaves the old value.
pub const STEP_KEEPS: u8 = 5;

/// The binary operators the fused stack ops (and the spike's register ops) specialize.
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

/// The operand of `Op::SetFnName` for a class that has just been made.
pub const NAME_CLASS: u8 = 3;
/// The second operand of `Op::RegExp` that makes it a `BigInt` literal: the first operand then
/// indexes the literal's source text in the code's strings.
pub const BIGINT_SITE: u32 = u32::MAX;
/// Set in the second operand of `Op::RegExp` when the op makes the template object of a tagged template: the
/// first operand is the site's number in its module, the rest of the second the index of its description
/// among the code's strings (a string of one `0` or `1` per piece, `1` where the cooked text is undefined,
/// then the cooked pieces, then the raw ones).
pub const TEMPLATE_SITE_BIT: u32 = 0x8000_0000;

/// Kinds of `Op::With`. `TO_OBJECT`: the value on top becomes an object. `HAS`: the object on top is
/// replaced by whether it takes the name (it has it, and `Symbol.unscopables` does not hide it).
/// `GET`: the object is replaced by the property. `SET`: `[object, value]` leaves the value. The strict
/// kinds throw a `ReferenceError` if the property has gone since the object was chosen.
pub const WITH_TO_OBJECT: u8 = 0;
pub const WITH_HAS: u8 = 1;
pub const WITH_GET: u8 = 2;
pub const WITH_GET_STRICT: u8 = 3;
pub const WITH_SET: u8 = 4;
pub const WITH_SET_STRICT: u8 = 5;

/// Kinds of `Op::Dispose`, all with what the scope has to dispose on top (`undefined` while that is nothing).
/// `ADD`: `value list -> value list`, with the value added; `ADD_ASYNC` for `await using`. `NEXT`:
/// `list -> method this true` for what is to be called next, or two values and `false` at the end.
/// `AWAITS`: `result list -> result bool`: whether to wait for the result of that call. `THREW`:
/// `value kind error -> value kind`: the disposal threw, and the completion below is now that.
pub const DISPOSE_ADD: u8 = 0;
pub const DISPOSE_ADD_ASYNC: u8 = 1;
pub const DISPOSE_NEXT: u8 = 2;
pub const DISPOSE_AWAITS: u8 = 3;
pub const DISPOSE_THREW: u8 = 4;

/// The argument count of `Op::DirectEval` when the arguments are in an array.
pub const EVAL_SPREAD: u32 = u32::MAX;

/// Set in the operand of `Op::SuperNt` in a constructor with a `super(...)` in an arrow function, and
/// in that arrow. The arrow can run in any frame, so `new.target` comes from the constructor's scope:
/// it lies under the two copies of the parent, `new.target parent parent a1 .. an`.
pub const SUPER_CELL: u32 = 0x8000_0000;
/// The last step of such a call, `new.target parent result -> result`: the low 16 bits are how many
/// scopes up the constructor's is, and its slot 0 takes the result as `this`, once.
pub const SUPER_CELL_BIND: u32 = 0x4000_0000;

/// Completion kinds of a `finally` record. Kinds from [`KIND_FIRST_JUMP`] up are the places that a
/// `break` or `continue` goes to across a `finally`.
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

#[derive(Debug, Default)]
pub struct Code {
    pub name: Option<Atom>,
    /// Arguments copied into the frame (the named parameters; a rest parameter is separate).
    pub nparams: u32,
    /// The function's `length`: the parameters before the first default or rest parameter.
    pub length: u32,
    /// The local slot that receives the array of the arguments past `nparams`.
    pub rest_slot: Option<u32>,
    /// The local slot that receives the array of every argument, when the function uses `arguments`.
    pub args_slot: Option<u32>,
    /// For a mapped arguments object: the slot of each parameter in the function's scope.
    pub args_map: Vec<u32>,
    pub nlocals: u32,
    pub strict: bool,
    /// The program itself, as opposed to a function.
    pub is_program: bool,
    /// Not a constructor and has no `prototype`: methods, getters and setters.
    pub is_method: bool,
    /// 0 for a function; 1 for a base class's constructor, 2 for a derived class's.
    pub class_kind: u8,
    /// A derived constructor with a `super(...)` in an arrow function: its `this` is slot 0 of its
    /// scope, not the frame's.
    pub this_cell: bool,
    /// A generator function: calling it makes a generator object.
    pub is_generator: bool,
    /// An async function: calling it returns a promise, and `await` suspends its frame.
    pub is_async: bool,
    /// Set when entering the function needs more than the common path: it has a rest parameter
    /// or is a class constructor. One flag so an ordinary call tests one field, not two.
    pub rare_entry: bool,
    /// Its name is long (`units::LONG_TEXT`), so a function of it takes much at once.
    pub long_name: bool,
    /// The unit it was loaded with (`units.rs`), whose text `src` points into. `Handle::NONE` before.
    pub unit: Handle<Unit>,
    /// Its register code, when the spike lowered it.
    #[cfg(feature = "spike")]
    pub reg: Option<std::rc::Rc<super::reg::RegCode>>,
    pub ops: Vec<Op>,
    pub strs: Vec<Chars>,
    /// The compiled programs of this function's regular-expression literals, shared by every
    /// object a literal makes.
    pub regexps: Vec<std::rc::Rc<crate::regexp::Program>>,
    /// One inline cache per property site (`ic.rs`), made when the code is loaded.
    pub ics: Box<[std::cell::Cell<super::ic::Ic>]>,
    /// For each `finally` what it does for each kind, in the order of the kinds.
    pub fin_tables: Vec<Vec<FinAction>>,
    /// Source text range, for `Function.prototype.toString`.
    pub src: (u32, u32),
}

/// A compiled program: code 0 is the script, the rest are its functions.
#[derive(Debug)]
pub struct Module {
    pub codes: Vec<Code>,
    /// The places of its direct calls of `eval`, by the second operand of their `Op::DirectEval`.
    pub evals: Vec<super::compile::eval::EvalSite>,
    /// The atoms its code and its declarations name, some of them twice. Nothing keeps them before it is loaded,
    /// so no collection may run between.
    pub names: Vec<Atom>,
}
