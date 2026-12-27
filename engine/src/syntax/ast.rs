//! The syntax tree. Plain data, no heap handles: a parse result can be kept,
//! compared, or thrown away without touching the engine's heap, and the
//! compiler (M1, next) turns it into bytecode.

use crate::budget::{Meter, Trap};
use crate::chars::Chars;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// A name in the program, with the hash of its text. Names are compared and ordered by the hash first,
/// so finding one costs the same whatever its length.
///
/// The hash is the first `HASH` characters of the string, 7 bits in each, and the text follows. That way
/// a name is one block of memory and two words: the parser keeps names on the stack where it recurses.
#[derive(Clone)]
pub struct Name(Rc<str>);

const HASH: usize = 8;

impl Name {
    /// Fuel for looking the name up once, on top of the step a caller pays for each name: a name of
    /// ordinary length costs nothing more, and a long one has to be compared whole when it is found.
    pub fn long(&self) -> u64 {
        self.len() as u64 >> 7
    }
}

/// A name as sets and maps keep it: with the start of its text, which is the hash, next to the pointer.
/// A search compares numbers and reads the text only of the name it finds, so it does not wait for
/// memory at every step. The order is the order of the names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    hash: u64,
    name: Name,
}

impl From<Name> for Key {
    fn from(name: Name) -> Key {
        let mut first = [0; HASH];
        first.copy_from_slice(&name.0.as_bytes()[..HASH]);
        Key {
            hash: u64::from_be_bytes(first),
            name,
        }
    }
}

impl From<&Name> for Key {
    fn from(name: &Name) -> Key {
        Key::from(name.clone())
    }
}

/// A set of names. It is ordered, so a script cannot make it slow by choosing its names, and what goes
/// through it sees the same order everywhere.
#[derive(Clone, Debug, Default)]
pub struct NameSet(BTreeSet<Key>);

impl NameSet {
    pub fn new() -> NameSet {
        NameSet::default()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn contains(&self, n: &Name) -> bool {
        !self.is_empty() && self.0.contains(&Key::from(n))
    }

    /// Whether the name was not there.
    pub fn insert(&mut self, n: Name) -> bool {
        self.0.insert(Key::from(n))
    }

    /// The names that are in `other` too, in order: one search for each name of the smaller set.
    pub fn common<'a>(&'a self, other: &'a NameSet) -> impl Iterator<Item = &'a Name> + 'a {
        let (few, many) = if self.len() < other.len() {
            (self, other)
        } else {
            (other, self)
        };
        few.0.iter().filter(|k| many.0.contains(k)).map(|k| &k.name)
    }

    /// Whether the name was there.
    pub fn remove(&mut self, n: &Name) -> bool {
        self.0.remove(&Key::from(n))
    }

    /// The names that are not in `other`, in order.
    pub fn not_in<'a>(&'a self, other: &'a NameSet) -> impl Iterator<Item = &'a Name> + 'a {
        // Two sets of about one size are gone through side by side, which takes less than a search each.
        let side_by_side = other.len() / 8 <= self.len();
        let mut rest = other.0.iter().peekable();
        let mut there = move |k: &Key| {
            if side_by_side {
                while rest.next_if(|o| *o < k).is_some() {}
                rest.peek() == Some(&k)
            } else {
                other.0.contains(k)
            }
        };
        self.0.iter().filter(move |k| !there(k)).map(|k| &k.name)
    }

    /// Add the names of `other`, one search for each.
    pub fn add_all(&mut self, other: NameSet) {
        self.0.extend(other.0);
    }

    /// Take over the names of `other`, in time that grows with both sets.
    pub fn append(&mut self, other: &mut NameSet) {
        self.0.append(&mut other.0);
    }

    pub fn iter(&self) -> impl Iterator<Item = &Name> + '_ {
        self.0.iter().map(|k| &k.name)
    }
}

impl Extend<Name> for NameSet {
    fn extend<I: IntoIterator<Item = Name>>(&mut self, names: I) {
        self.0.extend(names.into_iter().map(Key::from));
    }
}

impl FromIterator<Name> for NameSet {
    fn from_iter<I: IntoIterator<Item = Name>>(names: I) -> NameSet {
        NameSet(names.into_iter().map(Key::from).collect())
    }
}

/// A map from names, ordered like a `NameSet`.
#[derive(Clone)]
pub struct NameMap<V>(BTreeMap<Key, V>);

impl<V> NameMap<V> {
    pub fn new() -> NameMap<V> {
        NameMap(BTreeMap::new())
    }

    pub fn get(&self, n: &Name) -> Option<&V> {
        self.0.get(&Key::from(n))
    }

    pub fn get_mut(&mut self, n: &Name) -> Option<&mut V> {
        self.0.get_mut(&Key::from(n))
    }

    pub fn contains_key(&self, n: &Name) -> bool {
        self.0.contains_key(&Key::from(n))
    }

    /// Put `v` under the name, and give back what was there.
    pub fn insert(&mut self, n: Name, v: V) -> Option<V> {
        self.0.insert(Key::from(n), v)
    }

    /// What is under the name, after putting `v` there if nothing was.
    pub fn get_or_insert(&mut self, n: Name, v: V) -> &mut V {
        self.0.entry(Key::from(n)).or_insert(v)
    }

    pub fn remove(&mut self, n: &Name) -> Option<V> {
        self.0.remove(&Key::from(n))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Name, &V)> + '_ {
        self.0.iter().map(|(k, v)| (&k.name, v))
    }

    pub fn into_values(self) -> impl Iterator<Item = V> {
        self.0.into_values()
    }
}

impl<V> Extend<(Name, V)> for NameMap<V> {
    fn extend<I: IntoIterator<Item = (Name, V)>>(&mut self, items: I) {
        self.0.extend(items.into_iter().map(|(n, v)| (Key::from(n), v)));
    }
}

impl<V> Default for NameMap<V> {
    fn default() -> Self {
        NameMap::new()
    }
}

impl From<&str> for Name {
    fn from(text: &str) -> Name {
        let h = text_hash(text.as_bytes());
        let mut s = String::with_capacity(HASH + text.len());
        s.extend((0..HASH).map(|i| (h >> (7 * i) & 0x7f) as u8 as char));
        s.push_str(text);
        Name(s.into())
    }
}

impl From<String> for Name {
    fn from(text: String) -> Name {
        Name::from(text.as_str())
    }
}

impl std::ops::Deref for Name {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0[HASH..]
    }
}

impl std::fmt::Display for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self)
    }
}

impl std::fmt::Debug for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", &**self)
    }
}

impl PartialEq for Name {
    fn eq(&self, other: &Name) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Name {}

impl PartialOrd for Name {
    fn partial_cmp(&self, other: &Name) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Name {
    fn cmp(&self, other: &Name) -> Ordering {
        if Rc::ptr_eq(&self.0, &other.0) {
            return Ordering::Equal;
        }
        self.0.cmp(&other.0)
    }
}

/// SipHash-2-4 with a fixed key. A search tree is as deep as ever when names have the same hash, but it then
/// has to compare them whole; with this function a script cannot have more than a few such names. (With a
/// simpler one, two texts that collide can be chained: ten pairs make a thousand names.)
fn text_hash(text: &[u8]) -> u64 {
    fn round(v: &mut [u64; 4]) {
        v[0] = v[0].wrapping_add(v[1]);
        v[2] = v[2].wrapping_add(v[3]);
        v[1] = v[1].rotate_left(13) ^ v[0];
        v[3] = v[3].rotate_left(16) ^ v[2];
        v[0] = v[0].rotate_left(32).wrapping_add(v[3]);
        v[2] = v[2].wrapping_add(v[1]);
        v[1] = v[1].rotate_left(17) ^ v[2];
        v[3] = v[3].rotate_left(21) ^ v[0];
        v[2] = v[2].rotate_left(32);
    }
    // The key is the one of the published test values: 0, 1, 2 ... 15.
    const KEY: [u64; 2] = [0x0706_0504_0302_0100, 0x0f0e_0d0c_0b0a_0908];
    let mut v = [
        KEY[0] ^ 0x736f_6d65_7073_6575,
        KEY[1] ^ 0x646f_7261_6e64_6f6d,
        KEY[0] ^ 0x6c79_6765_6e65_7261,
        KEY[1] ^ 0x7465_6462_7974_6573,
    ];
    let mut take = |word: u64| {
        v[3] ^= word;
        round(&mut v);
        round(&mut v);
        v[0] ^= word;
    };
    let (words, rest) = text.as_chunks::<8>();
    words.iter().for_each(|w| take(u64::from_le_bytes(*w)));
    let mut last = [0; 8];
    last[..rest.len()].copy_from_slice(rest);
    take(u64::from_le_bytes(last) | (text.len() as u64) << 56);
    v[2] ^= 0xff;
    (0..4).for_each(|_| round(&mut v));
    v[0] ^ v[1] ^ v[2] ^ v[3]
}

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
    /// `using`: like `const`, and what it holds is disposed when its scope is left.
    Using,
    /// `await using`
    AwaitUsing,
}

impl VarKind {
    pub fn is_lexical(self) -> bool {
        self != VarKind::Var
    }

    pub fn is_using(self) -> bool {
        matches!(self, VarKind::Using | VarKind::AwaitUsing)
    }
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

impl Pattern {
    /// Call `f` with every name this pattern binds, in source order, and pay for it.
    pub fn each_name(&self, meter: &Meter, f: &mut dyn FnMut(&Name)) -> Result<(), Trap> {
        let rest = match self {
            Pattern::Name(n) => {
                meter.step(1)?;
                f(n);
                return Ok(());
            }
            Pattern::Target(_) => return Ok(()),
            Pattern::Array(elems, rest) => {
                // An elision costs little.
                meter.step(1 + (elems.len() as u64 >> 3))?;
                for e in elems.iter().flatten() {
                    e.target.each_name(meter, f)?;
                }
                rest
            }
            Pattern::Object(props, rest) => {
                meter.step(1)?;
                for p in props {
                    p.target.each_name(meter, f)?;
                }
                rest
            }
        };
        match rest {
            Some(r) => r.each_name(meter, f),
            None => Ok(()),
        }
    }

    /// Whether binding it evaluates an expression: a default value or a computed key.
    pub fn has_expression(&self) -> bool {
        let rest = match self {
            Pattern::Name(_) => return false,
            Pattern::Target(_) => return true,
            Pattern::Array(elems, rest) => {
                let elem = |e: &PatElem| e.default.is_some() || e.target.has_expression();
                if elems.iter().flatten().any(elem) {
                    return true;
                }
                rest
            }
            Pattern::Object(props, rest) => {
                let prop = |p: &PatProp| {
                    matches!(p.key, PropKey::Computed(_)) || p.default.is_some() || p.target.has_expression()
                };
                if props.iter().any(prop) {
                    return true;
                }
                rest
            }
        };
        rest.as_ref().is_some_and(|r| r.has_expression())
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
        /// In UTF-16.
        pattern: Vec<u16>,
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

    /// Values from the paper that describes the function.
    #[test]
    fn the_hash_of_a_text_is_the_published_one() {
        let text: Vec<u8> = (0..15).collect();
        assert_eq!(text_hash(&text), 0xa129_ca61_49be_45e5);
        assert_eq!(text_hash(&[]), 0x726f_db47_dd0e_0e31);
    }

    /// The order of a set is the order of the names, which is what goes through it shows.
    #[test]
    fn a_set_is_in_the_order_of_its_names() {
        let mut names: Vec<Name> = (0..2000).map(|i| Name::from(format!("n{i}"))).collect();
        let set: NameSet = names.iter().cloned().collect();
        names.sort();
        assert!(set.iter().eq(names.iter()));
        assert!(names.iter().all(|n| set.contains(&Name::from(&**n))));
        assert!(!set.contains(&Name::from("n2000")));
        for some in [1, 100, 1500] {
            let part: NameSet = names[..some].iter().cloned().collect();
            assert!(set.not_in(&part).eq(&names[some..]));
            assert_eq!(part.not_in(&set).count(), 0);
        }
    }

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
