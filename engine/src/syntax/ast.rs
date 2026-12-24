//! The syntax tree. Plain data, no heap handles: a parse result can be kept,
//! compared, or thrown away without touching the engine's heap, and the
//! compiler (M1, next) turns it into bytecode.

use crate::chars::{Chars, DetSet};
use std::rc::Rc;

pub type Name = Rc<str>;

/// What the parts of the tree cost while it exists, in bytes: fixed numbers, never `size_of`, and not
/// below the real sizes on a 64-bit host (a test checks). Lists are counted by capacity as they grow.
pub mod cost {
    /// Every token: the boxed node it can make, and the block of its name or text, with what an
    /// allocator adds.
    pub const TOKEN: u64 = 128;
    /// The tokens that make no node: `)`, `]`, `}`, `,` and `;`.
    pub const SEPARATOR: u64 = 16;
    pub const NAME: u64 = 16;
    pub const CHARS: u64 = 24;
    pub const EXPR: u64 = 80;
    pub const STMT: u64 = 120;
    pub const PATTERN_ELEM: u64 = 120;
    pub const PATTERN_PROP: u64 = 144;
    pub const PROP: u64 = 104;
    pub const DECLARATOR: u64 = 120;
    pub const CASE: u64 = 104;
    pub const MEMBER: u64 = 96;
    /// A function, and each of its parameters: a name, a default and a pattern.
    pub const FUNCTION: u64 = 296;
    pub const PARAM: u64 = 136;
    /// A class with the constructor and the two initializer functions the parser may make for it.
    pub const CLASS: u64 = 1024;
    /// A name made by the parser (`%pf0`), or an entry of a set or map of names.
    pub const HIDDEN: u64 = 64;
    /// A request, an import or an export of a module.
    pub const MODULE_ENTRY: u64 = 80;
}

#[derive(Debug)]
pub struct Program {
    pub body: Vec<Stmt>,
    pub strict: bool,
    /// The program has regular expression literals. Their bodies are not
    /// validated by the parser (that is the regexp engine's job), so a program
    /// with one cannot be declared free of early errors.
    pub has_regex: bool,
}

/// A module: its statements, with the imports and exports taken out of them. An `export` in front of a
/// declaration leaves the declaration, and `export default e` a `const` with the name `DEFAULT`.
#[derive(Debug)]
pub struct ModuleText {
    pub program: Program,
    /// Every `from 'x'` and `import 'x'`, in source order.
    pub requests: Vec<ModuleRequest>,
    pub imports: Vec<ImportEntry>,
    pub exports: Vec<ExportEntry>,
    /// `export default function () {}`: a declaration without a name, made when the module starts.
    pub default_fn: Option<Rc<Function>>,
    /// `await` or `for await` is used outside any function.
    pub has_await: bool,
}

/// The variable that holds the value of `export default e`.
pub const DEFAULT: &str = "*default*";

#[derive(Debug)]
pub struct ModuleRequest {
    pub specifier: Chars,
    /// `with { key: 'value' }`, each key once.
    pub attributes: Vec<(Chars, Chars)>,
    /// Character offset of the specifier.
    pub pos: u32,
}

/// What an import or a re-export takes from the other module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportName {
    Name(Name),
    /// `* as x`: the namespace object.
    Namespace,
}

#[derive(Debug)]
pub struct ImportEntry {
    /// Index in `ModuleText::requests`.
    pub request: u32,
    pub name: ImportName,
    pub local: Name,
}

#[derive(Debug)]
pub enum ExportEntry {
    /// A variable of this module.
    Local { name: Name, local: Name },
    /// What another module exports.
    Indirect { name: Name, request: u32, from: ImportName },
    /// `export * from 'x'`
    Star { request: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarKind {
    Var,
    Let,
    Const,
}

/// A binding or assignment pattern: a name, or a destructuring of an array or an object.
#[derive(Debug)]
pub enum Pattern {
    Name(Name),
    /// An assignment target that is not a name: `a.b` or `a[i]`. Only in assignment patterns.
    Target(Box<Expr>),
    /// `[a, , b = 1, ...rest]`: `None` is an elision.
    Array(Vec<Option<PatElem>>, Option<Box<Pattern>>),
    /// `{a, b: c = 1, [k]: d, ...rest}`
    Object(Vec<PatProp>, Option<Box<Pattern>>),
}

/// One element of an array pattern, or the value part of an object pattern's property.
#[derive(Debug)]
pub struct PatElem {
    pub target: Pattern,
    pub default: Option<Expr>,
}

#[derive(Debug)]
pub struct PatProp {
    pub key: PropKey,
    pub target: Pattern,
    pub default: Option<Expr>,
}

/// Names in the order they were first added, each once. A script chooses how many there are, so
/// adding one takes the same time however many it holds.
#[derive(Default)]
pub struct NameList {
    list: Vec<Name>,
    seen: DetSet<Name>,
}

impl Stmt {
    /// The function this statement declares in the list it is in. Labels change nothing (Annex B.3.1).
    pub fn declared_function(&self) -> Option<&Rc<Function>> {
        let mut s = self;
        loop {
            match s {
                Stmt::Function(f) => return Some(f),
                Stmt::Labeled(_, body) => s = body,
                _ => return None,
            }
        }
    }
}

impl NameList {
    pub fn add(&mut self, n: &Name) {
        if self.seen.insert(n.clone()) {
            self.list.push(n.clone());
        }
    }

    /// The names `p` binds.
    pub fn add_pattern(&mut self, p: &Pattern) {
        if let Pattern::Name(n) = p {
            return self.add(n);
        }
        let mut all = Vec::new();
        p.bound(&mut all);
        all.iter().for_each(|n| self.add(n));
    }

    pub fn contains(&self, n: &str) -> bool {
        self.seen.contains(n)
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Name> {
        self.list.iter()
    }

    pub fn into_vec(self) -> Vec<Name> {
        self.list
    }
}

impl Pattern {
    /// The names this pattern binds (declares), in source order, each once.
    pub fn names(&self) -> Vec<Name> {
        if let Pattern::Name(n) = self {
            return vec![n.clone()];
        }
        let mut out = NameList::default();
        out.add_pattern(self);
        out.into_vec()
    }

    /// Every binding the pattern makes, in source order, a repeated name repeated.
    pub fn bound(&self, out: &mut Vec<Name>) {
        match self {
            Pattern::Name(n) => out.push(n.clone()),
            Pattern::Target(_) => {}
            Pattern::Array(elems, rest) => {
                for e in elems.iter().flatten() {
                    e.target.bound(out);
                }
                if let Some(r) = rest {
                    r.bound(out);
                }
            }
            Pattern::Object(props, rest) => {
                for p in props {
                    p.target.bound(out);
                }
                if let Some(r) = rest {
                    r.bound(out);
                }
            }
        }
    }

    /// Just a name: no destructuring.
    pub fn is_simple(&self) -> bool {
        matches!(self, Pattern::Name(_))
    }
}

#[derive(Debug)]
pub struct Declarator {
    pub target: Pattern,
    pub init: Option<Expr>,
}

#[derive(Debug)]
pub enum ForInit {
    Var(VarKind, Vec<Declarator>),
    Expr(Box<Expr>),
}

/// The left side of `for (... in ...)`.
#[derive(Debug)]
pub enum ForTarget {
    Var(VarKind, Pattern, Option<Box<Expr>>),
    Expr(Expr),
    /// An assignment pattern: `for ([a, b] of xs)`.
    Pattern(Pattern),
}

#[derive(Debug)]
pub struct Case {
    /// `None` is `default`.
    pub test: Option<Expr>,
    pub body: Vec<Stmt>,
}

#[derive(Debug)]
pub struct Catch {
    pub param: Option<Pattern>,
    pub body: Vec<Stmt>,
}

#[derive(Debug)]
pub enum Stmt {
    Empty,
    Expr(Expr),
    Var(VarKind, Vec<Declarator>),
    Function(Rc<Function>),
    Return(Option<Expr>),
    /// `if (a) b else if (c) d else e`: each test with its statement, then the last `else`.
    If(Vec<(Expr, Box<Stmt>)>, Option<Box<Stmt>>),
    For {
        init: Option<ForInit>,
        test: Option<Box<Expr>>,
        update: Option<Box<Expr>>,
        body: Box<Stmt>,
    },
    ForIn {
        left: ForTarget,
        right: Box<Expr>,
        body: Box<Stmt>,
    },
    ForOf {
        left: ForTarget,
        right: Box<Expr>,
        body: Box<Stmt>,
        /// `for await (… of …)`: the iterator is an async one and each step is awaited.
        is_await: bool,
    },
    While(Expr, Box<Stmt>),
    DoWhile(Box<Stmt>, Expr),
    Break(Option<Name>),
    Continue(Option<Name>),
    Throw(Expr),
    Try {
        block: Vec<Stmt>,
        catch: Option<Catch>,
        finally: Option<Vec<Stmt>>,
    },
    Switch(Expr, Vec<Case>),
    Labeled(Name, Box<Stmt>),
    Block(Vec<Stmt>),
    With(Expr, Box<Stmt>),
    Debugger,
    /// `class A { ... }`: a lexical declaration of its name.
    Class(Rc<Class>),
}

#[derive(Debug)]
pub struct Function {
    pub name: Option<Name>,
    /// The named parameters, in order (the rest parameter is separate).
    pub params: Vec<Name>,
    /// `defaults[i]` is the initializer of `params[i]`, if it has one; same length as `params`.
    pub defaults: Vec<Option<Expr>>,
    /// `...name`, always last. For a destructuring rest parameter this is a hidden name.
    pub rest: Option<Name>,
    /// `patterns[i]` destructures the argument in `params[i]` (a hidden name) when that parameter
    /// is a pattern; same length as `params`.
    pub patterns: Vec<Option<Pattern>>,
    /// The pattern of a destructuring rest parameter.
    pub rest_pattern: Option<Pattern>,
    pub body: Vec<Stmt>,
    pub strict: bool,
    /// An arrow function: no `this`, `arguments` or `new.target` of its own, and not a constructor.
    pub arrow: bool,
    /// A generator (`function*`, `*m() {}`): calling it makes a generator object.
    pub generator: bool,
    /// An async function (`async function`, `async () => ...`, `async m() {}`): calling it returns
    /// a promise, and `await` is an operator in its body.
    pub is_async: bool,
    /// Source offsets of the whole function text, for `Function.prototype.toString`.
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Plus,
    Not,
    BitNot,
    Typeof,
    Void,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogicalOp {
    And,
    Or,
    Coalesce,
}

/// `=`, `+=`, ..., and the logical assignments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignOp {
    Assign,
    Op(BinaryOp),
    Logical(LogicalOp),
}

#[derive(Debug)]
pub enum PropKey {
    Name(Name),
    Str(Chars),
    Num(f64),
    /// `[expr]`
    Computed(Box<Expr>),
    /// `#name` (the name keeps its `#`): a private class member.
    Private(Name),
}

#[derive(Debug)]
pub enum Prop {
    Init(PropKey, Expr),
    /// `key(params) { body }`
    Method(PropKey, Rc<Function>),
    Get(PropKey, Rc<Function>),
    Set(PropKey, Rc<Function>),
    /// `...e`: copy the own enumerable properties of `e`.
    Spread(Expr),
    /// `{a = 1}`: only meaningful once the literal becomes an assignment pattern.
    ShorthandInit(Name, Expr),
}

#[derive(Debug)]
pub enum Expr {
    Num(f64),
    Str(Chars),
    /// Digits of a BigInt literal, without the `n`.
    BigInt(String),
    Regex {
        pattern: String,
        flags: String,
    },
    Bool(bool),
    Null,
    This,
    Ident(Name),
    Array(Vec<Option<Expr>>),
    /// `...e` in an array literal, a call or `new`; only those places accept it.
    Spread(Box<Expr>),
    Object(Vec<Prop>),
    Function(Rc<Function>),
    /// An untagged template literal: `quasis.len() == exprs.len() + 1`.
    Template {
        quasis: Vec<Chars>,
        exprs: Vec<Expr>,
    },
    /// A tagged template, `tag\`a${x}b\``: `cooked` has one entry per string piece (`None` where an
    /// escape is not valid, which a tagged template allows) and `raw` the text as written;
    /// `exprs.len() + 1` of each.
    Tagged {
        tag: Left,
        cooked: Vec<Option<Chars>>,
        raw: Vec<Chars>,
        exprs: Vec<Expr>,
    },
    /// A whole optional chain, `a?.b.c(d)`: when an `OptBase` inside it finds undefined or null, the
    /// evaluation of the whole chain stops and its value is `undefined`. A parenthesized chain is
    /// a chain of its own, so `(a?.b).c` does not stop at the `?.`.
    OptChain(Box<Expr>),
    /// What comes before a `?.` in an `OptChain`: the base that is tested.
    OptBase(Left),
    Unary(UnaryOp, Box<Expr>),
    Update {
        increment: bool,
        prefix: bool,
        target: Box<Expr>,
    },
    Binary(BinaryOp, Left, Box<Expr>),
    Logical(LogicalOp, Left, Box<Expr>),
    Assign {
        op: AssignOp,
        target: Box<Expr>,
        value: Box<Expr>,
    },
    /// `a ? b : c ? d : e`: each test with its value, then the last alternative.
    Cond(Vec<(Expr, Expr)>, Box<Expr>),
    Call(Left, Vec<Expr>),
    New(Box<Expr>, Vec<Expr>),
    Member(Left, Name),
    Index(Left, Box<Expr>),
    Seq(Vec<Expr>),
    /// `yield`, `yield e`, and (with the flag) `yield* e`, in a generator.
    Yield(Option<Box<Expr>>, bool),
    /// `await e`, in an async function.
    Await(Box<Expr>),
    /// `[a, b] = value` and `({a} = value)`: its value is the right side.
    AssignPattern(Box<Pattern>, Box<Expr>),
    Class(Rc<Class>),
    /// `super(...args)` in a derived class constructor.
    SuperCall(Vec<Expr>),
    /// The constructor a default derived class constructor passes its own arguments to: the
    /// array in the hidden rest parameter is spread without touching the iterator protocol.
    SuperForward(Box<Expr>),
    /// `super.name`
    SuperMember(Name),
    /// `super[expr]`
    SuperIndex(Box<Expr>),
    /// `new.target`
    NewTarget,
    /// `import.meta`
    ImportMeta,
    /// `import(specifier)` and `import(specifier, options)`
    ImportCall(Box<Expr>, Option<Box<Expr>>),
    /// Define an own data property of `this`: a class field. The key is a constant or a hidden
    /// variable holding a computed key already converted to a property key.
    DefineField(Box<Expr>, Option<Box<Expr>>),
    /// A private name used as a key: `#x` in `o.#x` (kept as `Index(o, PrivKey)`) and `#x in o`.
    PrivKey(Name),
    /// `#x in o`: whether `o` has the private member.
    PrivIn(Box<Expr>, Box<Expr>),
    /// Define a private member on `this`: the name, then the value (a field's initializer) or the
    /// method, or the getter and setter of an accessor.
    PrivDefine(PrivKind, Name, Option<Box<Expr>>, Option<Box<Expr>>),
}

/// The operand on the left of a node that is evaluated first. `1+1+1` and `a.b.c()` nest there, once for
/// each operator, and a script can be one long chain of them: whatever walks a tree goes down
/// `Expr::left` in a loop, and so does dropping it.
#[derive(Debug)]
pub struct Left(Option<Box<Expr>>);

impl Left {
    pub fn new(e: Expr) -> Left {
        Left(Some(Box::new(e)))
    }
}

impl std::ops::Deref for Left {
    type Target = Expr;

    fn deref(&self) -> &Expr {
        self.0.as_deref().expect("only drop takes the operand away")
    }
}

impl Drop for Left {
    fn drop(&mut self) {
        let mut next = self.0.take();
        while let Some(mut e) = next {
            next = e.left_mut().and_then(|l| l.0.take());
        }
    }
}

impl Expr {
    /// The operand a chain of operators, member accesses and calls goes on in.
    pub fn left(&self) -> Option<&Expr> {
        match self {
            Expr::Binary(_, l, _)
            | Expr::Logical(_, l, _)
            | Expr::Member(l, _)
            | Expr::Index(l, _)
            | Expr::Call(l, _)
            | Expr::Tagged { tag: l, .. }
            | Expr::OptBase(l) => Some(l),
            _ => None,
        }
    }

    fn left_mut(&mut self) -> Option<&mut Left> {
        match self {
            Expr::Binary(_, l, _)
            | Expr::Logical(_, l, _)
            | Expr::Member(l, _)
            | Expr::Index(l, _)
            | Expr::Call(l, _)
            | Expr::Tagged { tag: l, .. }
            | Expr::OptBase(l) => Some(l),
            _ => None,
        }
    }
}

/// A class declaration or expression.
#[derive(Debug)]
pub struct Class {
    pub name: Option<Name>,
    pub heritage: Option<Expr>,
    /// The constructor: the explicit one, or the default made by the parser. Its source range is
    /// the whole class, which is what `toString` of the class returns.
    pub ctor: Rc<Function>,
    pub members: Vec<ClassMember>,
    /// Runs the instance fields on `this`, if there are any.
    pub init: Option<Rc<Function>>,
    /// Runs the static fields on the constructor, if there are any.
    pub static_init: Option<Rc<Function>>,
    /// The hidden variables that hold computed field keys, in order.
    pub field_keys: Vec<Name>,
    /// The private names the class declares (each with its `#`), in order. A class evaluation
    /// makes a fresh private name for each, kept in a hidden variable of the same text.
    pub privates: Vec<Name>,
    /// The hidden variables that hold the functions of private methods and accessors.
    pub priv_fns: Vec<Name>,
}

#[derive(Debug)]
pub struct ClassMember {
    pub is_static: bool,
    pub key: PropKey,
    pub kind: MemberKind,
    /// For a private method or accessor: the hidden variable that holds its function.
    pub hidden_fn: Option<Name>,
}

/// What a private member defines on an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivKind {
    Field,
    Method,
    Accessor,
}

#[derive(Debug)]
pub enum MemberKind {
    Method(Rc<Function>),
    Get(Rc<Function>),
    Set(Rc<Function>),
    /// A field. A computed key is evaluated with the other computed keys, in order, and kept in
    /// this hidden variable for the initializer function.
    Field(Option<Name>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::size_of;

    #[test]
    fn the_tree_costs_are_not_under_estimates() {
        for (what, real, counted) in [
            ("Expr", size_of::<Option<Expr>>(), cost::EXPR),
            ("Expr in a box", size_of::<Expr>() + 16, cost::TOKEN),
            ("Name", size_of::<Name>(), cost::NAME),
            ("ModuleRequest", size_of::<ModuleRequest>(), cost::MODULE_ENTRY),
            ("ImportEntry", size_of::<ImportEntry>(), cost::MODULE_ENTRY),
            ("ExportEntry", size_of::<ExportEntry>(), cost::MODULE_ENTRY),
            ("Chars", size_of::<Option<Chars>>(), cost::CHARS),
            ("Stmt", size_of::<Stmt>(), cost::STMT),
            ("PatElem", size_of::<Option<PatElem>>(), cost::PATTERN_ELEM),
            ("PatProp", size_of::<PatProp>(), cost::PATTERN_PROP),
            ("Prop", size_of::<Prop>(), cost::PROP),
            ("Declarator", size_of::<Declarator>(), cost::DECLARATOR),
            ("Case", size_of::<Case>(), cost::CASE),
            ("ClassMember", size_of::<ClassMember>(), cost::MEMBER),
            ("Function", size_of::<Function>() + 32, cost::FUNCTION),
            (
                "a parameter",
                size_of::<Name>() + size_of::<Option<Expr>>() + size_of::<Option<Pattern>>(),
                cost::PARAM,
            ),
            (
                "Class",
                size_of::<Class>() + 3 * (size_of::<Function>() + 32) + 32,
                cost::CLASS,
            ),
        ] {
            assert!(real as u64 <= counted, "{what} is {real} bytes, counted as {counted}");
        }
    }
}
