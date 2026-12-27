//! Recursive-descent parser for scripts and modules (`module.rs` has the grammar of modules).

use super::ahead::{Ahead, Closed, AWAIT, YIELD};
use super::ast::*;
use super::lexer::{stopped, Lexer, Tok, Token};
use super::{ErrKind, ParseContext, ParseError, PrivateNames, Source};
use crate::bigint;
use crate::budget::Meter;
use crate::chars::{Chars, DetMap};
use crate::stack;
use std::rc::Rc;

type R<T> = Result<T, ParseError>;

#[path = "module.rs"]
mod module;
pub use module::parse_module;

pub const KEYWORDS: &[&str] = &[
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "new",
    "null",
    "return",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
];

/// Reserved only in strict code.
const STRICT_RESERVED: &[&str] = &[
    "implements",
    "interface",
    "let",
    "package",
    "private",
    "protected",
    "public",
    "static",
    "yield",
];

struct Label {
    name: Name,
    is_loop: bool,
}

#[derive(Default)]
struct FnCtx {
    in_function: bool,
    /// `new.target` is allowed: inside any function but an arrow at the top level.
    new_target: bool,
    /// 0: `super.x` is not allowed; 1: in an object literal method (not built); 2: in a class.
    super_prop: u8,
    /// `super(...)` is allowed: a derived class constructor, and arrows inside it.
    super_call: bool,
    /// A class field's initializer, and arrows inside it: `arguments` is a SyntaxError there.
    in_field: bool,
    /// A class static block (not the arrows inside it, whose bodies are parsed without `[Await]`):
    /// `await` is reserved.
    static_block: bool,
    /// Inside a class static block, arrows included: `new.target` is `undefined`.
    in_static_init: bool,
    /// The body of a generator: `yield` is an operator and not a name.
    in_generator: bool,
    /// A generator's parameter list: `yield` may not be used at all.
    in_gen_params: bool,
    /// The body of an async function: `await` is an operator and not a name.
    in_async: bool,
    /// An async function's parameter list: `await` may not be used at all.
    in_async_params: bool,
    /// The top level of a module, outside any function: `await` is an operator.
    module_top: bool,
    labels: Vec<Label>,
    pending_labels: usize,
    iteration: u32,
    switches: u32,
}

pub struct Parser {
    /// Whether the body parsed last had a `"use strict"` directive of its own.
    last_body_directive: bool,
    /// The `super` flags (`super.x` allowed, `super()` allowed) of the class function about to be
    /// parsed by `function_rest`.
    class_fn: Option<(bool, bool)>,
    /// The next `function_rest` reads an async function (set by the caller that consumed `async`).
    next_async: bool,
    lex: Lexer,
    src: Rc<Source>,
    cur: Token,
    prev_end: usize,
    strict: bool,
    ctx: FnCtx,
    has_regex: bool,
    last_paren_end: usize,
    last_unary_end: usize,
    /// `{a = 1}` shorthands seen in object literals and not yet turned into a pattern.
    cover_inits: usize,
    /// The text is a module: `await` is reserved everywhere in it.
    module: bool,
    /// `await` was used at the top level of the module.
    has_await: bool,
    /// The private names each enclosing class body declares and the ones it uses.
    priv_scopes: Vec<PrivScope>,
    /// The private names of the classes around the whole text.
    outer_private: Option<Rc<PrivateNames>>,
    meter: Meter,
    /// For each `(` a look-ahead has gone over, by position: whether `=>` follows its `)`. One pass
    /// over a parenthesis answers for every one inside it, so nested ones are not read once per level.
    arrows: DetMap<usize, bool>,
}

/// Fuel for parsing one token, on top of the lexer's.
const PARSE_FUEL: u64 = 13;

const NOT_A_PATTERN: &str = "a shorthand property initializer is only valid in a pattern";

/// The private names of one class body: what it declares and what the code in it refers to
/// (checked at the end of the body, since a name may be used before its declaration).
#[derive(Default)]
struct PrivScope {
    /// Name to (`PRIV_*` bits, static).
    declared: NameMap<(u8, bool)>,
    refs: Vec<(Name, usize)>,
}

const PRIV_REF_BYTES: u64 = 24;

const PRIV_PLAIN: u8 = 1;
const PRIV_GET: u8 = 2;
const PRIV_SET: u8 = 4;

/// A private method or accessor to install on each instance (or on the class, if static).
struct PrivMethod {
    name: Name,
    is_static: bool,
    kind: PrivKind,
    get: Option<Name>,
    set: Option<Name>,
}

/// One parameter as parsed: its name (a hidden one for a pattern), position, default and pattern.
struct ParamItem {
    name: Name,
    at: usize,
    default: Option<Expr>,
    pattern: Option<Pattern>,
}

const PARAM_ITEM_BYTES: u64 = 144;

/// A parameter list as parsed: the items and an optional rest parameter.
#[derive(Default)]
struct ParamList {
    items: Vec<ParamItem>,
    rest: Option<(Name, usize, Option<Pattern>)>,
}

/// What a parameter list becomes in the tree.
struct SplitParams {
    params: Vec<Name>,
    defaults: Vec<Option<Expr>>,
    patterns: Vec<Option<Pattern>>,
    rest: Option<Name>,
    rest_pattern: Option<Pattern>,
}

/// Whether `k` is `__proto__`, written as a name or a string.
fn is_proto_key(k: &PropKey) -> bool {
    match k {
        PropKey::Name(n) => &**n == "__proto__",
        PropKey::Str(c) => c.to_rust_string() == "__proto__",
        _ => false,
    }
}

impl ParamList {
    /// No defaults, no rest and no patterns: the only kind in which a `"use strict"` directive
    /// is allowed.
    fn is_simple(&self) -> bool {
        self.rest.is_none() && self.items.iter().all(|i| i.default.is_none() && i.pattern.is_none())
    }

    fn split(self, meter: &Meter) -> R<SplitParams> {
        let n = self.items.len();
        meter.hold(cost::FUNCTION + n as u64 * cost::PARAM)?;
        let was = self.items.capacity() as u64 * PARAM_ITEM_BYTES;
        let mut out = SplitParams {
            params: Vec::with_capacity(n),
            defaults: Vec::with_capacity(n),
            patterns: Vec::with_capacity(n),
            rest: None,
            rest_pattern: None,
        };
        for i in self.items {
            out.params.push(i.name);
            out.defaults.push(i.default);
            out.patterns.push(i.pattern);
        }
        if let Some((n, _, p)) = self.rest {
            out.rest = Some(n);
            out.rest_pattern = p;
        }
        meter.free(was);
        Ok(out)
    }
}

/// Parse a script. `strict` starts the program in strict mode (as eval code
/// called from strict code is).
pub fn parse_script(src: &str, strict: bool) -> R<Program> {
    let ctx = ParseContext {
        strict,
        ..ParseContext::default()
    };
    parse_text(Rc::new(src.chars().collect()), ctx, &Meter::unlimited())
}

/// Parse `source` as a script in the surroundings `ctx`, charging `meter` for the text read and for
/// the tree as it grows. A meter that stopped decides the result, whatever the parser made of it.
pub fn parse_text(source: Rc<Source>, ctx: ParseContext, meter: &Meter) -> R<Program> {
    let r = parse_metered(source, ctx, meter);
    meter.check().map_err(|t| stopped(t, 0))?;
    r
}

fn parse_metered(source: Rc<Source>, ctx: ParseContext, meter: &Meter) -> R<Program> {
    let mut p = Parser::new(source, ctx, false, meter)?;
    let (body, strict) = p.body(true)?;
    if !matches!(p.cur.tok, Tok::Eof) {
        return Err(p.err("unexpected token"));
    }
    Ok(Program {
        body,
        strict,
        has_regex: p.has_regex,
    })
}

fn is_reserved_word(name: &str, strict: bool) -> bool {
    KEYWORDS.contains(&name) || (strict && STRICT_RESERVED.contains(&name))
}

/// Out of `primary_inner`, whose frame every level of nesting has on the stack (`tools/stack.mjs`).
#[inline(never)]
fn string_literal(value: &[u16]) -> Expr {
    Expr::Str(Chars::from_units(value))
}

impl Parser {
    fn new(source: Rc<Source>, outer: ParseContext, module: bool, meter: &Meter) -> R<Parser> {
        let mut lex = Lexer::new(source.clone(), meter.clone());
        lex.module = module;
        let first = lex.next_token()?;
        let p = Parser {
            lex,
            src: source,
            cur: first,
            arrows: DetMap::default(),
            class_fn: None,
            next_async: false,
            last_body_directive: false,
            prev_end: 0,
            strict: outer.strict,
            ctx: FnCtx {
                new_target: outer.new_target,
                super_prop: outer.super_prop,
                super_call: outer.super_call,
                in_field: outer.in_field,
                in_async: module,
                module_top: module,
                ..FnCtx::default()
            },
            meter: meter.clone(),
            outer_private: outer.private_names,
            has_regex: false,
            last_paren_end: usize::MAX,
            last_unary_end: usize::MAX,
            cover_inits: 0,
            module,
            has_await: false,
            priv_scopes: Vec::new(),
        };
        p.pay_token(&p.cur)?;
        Ok(p)
    }

    // ---- plumbing --------------------------------------------------------

    fn err(&self, msg: impl Into<String>) -> ParseError {
        ParseError {
            kind: ErrKind::Syntax,
            msg: msg.into(),
            pos: self.cur.start,
        }
    }

    /// At a `#`: read the private name that follows it (the name keeps its `#`).
    fn private_name(&mut self) -> R<Name> {
        let hash_end = self.cur.end;
        self.advance()?;
        match &self.cur.tok {
            Tok::Name { name, .. } if self.cur.start == hash_end => {
                let n: Name = format!("#{name}").as_str().into();
                self.advance()?;
                Ok(n)
            }
            _ => Err(self.err("unexpected '#'")),
        }
    }

    /// Note a use of the private name `n`, to be checked against the enclosing classes.
    fn private_ref(&mut self, n: &Name, pos: usize) -> R<()> {
        match self.priv_scopes.last_mut() {
            Some(s) => Ok(self.meter.push(&mut s.refs, (n.clone(), pos), PRIV_REF_BYTES)?),
            None if PrivateNames::declare(&self.outer_private, n, &self.meter)? => Ok(()),
            None => Err(ParseError {
                kind: ErrKind::Syntax,
                msg: format!("private name {n} is not defined"),
                pos,
            }),
        }
    }

    /// Declare a private name in the class being parsed. A getter and a setter of the same
    /// kind of member may share one; anything else repeated is a syntax error. Returns whether
    /// the name is new.
    fn declare_private(&mut self, n: &Name, bits: u8, is_static: bool, pos: usize) -> R<bool> {
        self.meter.hold(cost::HIDDEN)?;
        let scope = self.priv_scopes.last_mut().expect("a class body");
        match scope.declared.get_mut(n) {
            None => {
                scope.declared.insert(n.clone(), (bits, is_static));
                Ok(true)
            }
            Some((old, st)) => {
                let pair = (*old | bits) & (PRIV_GET | PRIV_SET) == (PRIV_GET | PRIV_SET)
                    && (*old & PRIV_PLAIN == 0)
                    && (bits & PRIV_PLAIN == 0)
                    && (*old & bits) == 0
                    && *st == is_static;
                if !pair {
                    return Err(ParseError {
                        kind: ErrKind::Syntax,
                        msg: format!("private name {n} is already declared"),
                        pos,
                    });
                }
                *old |= bits;
                Ok(false)
            }
        }
    }

    /// A `#` where nothing may start a private name.
    fn hash_error(&self) -> ParseError {
        self.err("unexpected '#'")
    }

    fn too_deep(&self) -> ParseError {
        ParseError {
            kind: ErrKind::TooDeep,
            msg: "nesting too deep".into(),
            pos: self.cur.start,
        }
    }

    fn advance(&mut self) -> R<Token> {
        self.prev_end = self.cur.end;
        let next = self.read()?;
        Ok(std::mem::replace(&mut self.cur, next))
    }

    /// The next token of the program itself, as opposed to a look-ahead: the work and the memory of
    /// the tree it becomes part of are paid for here.
    fn read(&mut self) -> R<Token> {
        let t = self.lex.next_token()?;
        self.pay_token(&t)?;
        Ok(t)
    }

    fn pay_token(&self, t: &Token) -> R<()> {
        let text = match &t.tok {
            // A name can be in the tree twice (`{a}` is a key and a variable).
            Tok::Name { name, .. } => 2 * name.len(),
            Tok::BigInt(d) => 2 * d.len(),
            Tok::Str { value, .. } => 2 * value.len(),
            Tok::Regex { pattern, .. } => pattern.len(),
            _ => 0,
        };
        // What only closes or separates makes no node of its own.
        let node = match &t.tok {
            Tok::Punct(")" | "]" | "}" | "," | ";") => cost::SEPARATOR,
            // The text is UTF-16.
            Tok::Regex { pattern, .. } => cost::TOKEN + pattern.len() as u64,
            _ => cost::TOKEN,
        };
        self.meter.step(PARSE_FUEL + text as u64 / 2)?;
        self.meter.hold(node + text as u64)?;
        Ok(())
    }

    /// Append to a list of the tree, whose items cost `unit` bytes each (see `ast::cost`).
    fn push<T>(&self, list: &mut Vec<T>, item: T, unit: u64) -> R<()> {
        Ok(self.meter.push(list, item, unit)?)
    }

    fn peek(&self) -> R<Token> {
        let mut l = self.lex.clone();
        l.next_token()
    }

    /// Go one level deeper, by a construct that takes `cost` bytes of the native stack (see `stack`).
    #[inline(never)] // Inlined, it makes the frames of the functions that recurse larger.
    fn enter(&mut self, cost: u32) -> R<()> {
        self.meter.enter(cost).map_err(|_| self.too_deep())
    }

    fn leave(&mut self, cost: u32) {
        self.meter.leave(cost);
    }

    fn is_punct(&self, p: &str) -> bool {
        matches!(&self.cur.tok, Tok::Punct(q) if *q == p)
    }

    fn eat_punct(&mut self, p: &str) -> R<bool> {
        if self.is_punct(p) {
            self.advance()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn expect_punct(&mut self, p: &str) -> R<()> {
        if self.eat_punct(p)? {
            Ok(())
        } else {
            Err(self.err(format!("expected '{p}'")))
        }
    }

    /// The current token is the keyword or contextual word `w`, written without escapes.
    fn is_word(&self, w: &str) -> bool {
        matches!(&self.cur.tok, Tok::Name { name, escaped: false } if name == w)
    }

    fn eat_word(&mut self, w: &str) -> R<bool> {
        if self.is_word(w) {
            self.advance()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn expect_word(&mut self, w: &str) -> R<()> {
        if self.eat_word(w)? {
            Ok(())
        } else {
            Err(self.err(format!("expected '{w}'")))
        }
    }

    fn semicolon(&mut self) -> R<()> {
        if self.eat_punct(";")? {
            return Ok(());
        }
        if self.is_punct("}") || matches!(self.cur.tok, Tok::Eof) || self.cur.nl_before {
            return Ok(());
        }
        Err(self.err("unexpected token"))
    }

    fn text(&self, start: usize, end: usize) -> String {
        self.src[start..end].iter().collect()
    }

    // ---- names ---------------------------------------------------------------

    /// Whether `name` cannot be a binding or reference here: a reserved word, or `yield` inside
    /// a generator.
    fn reserved(&self, name: &str) -> bool {
        is_reserved_word(name, self.strict)
            || (name == "yield" && (self.ctx.in_generator || self.ctx.in_gen_params))
            || (name == "await" && self.await_reserved())
    }

    fn await_reserved(&self) -> bool {
        self.module || self.ctx.in_async || self.ctx.in_async_params || self.ctx.static_block
    }

    /// An identifier used as a binding or reference.
    fn identifier(&mut self) -> R<Name> {
        match self.cur.tok.clone() {
            Tok::Name { name, escaped } => {
                if self.reserved(&name) {
                    return Err(self.err(if escaped {
                        format!("'{name}' is reserved and cannot be written with an escape")
                    } else {
                        format!("'{name}' is reserved")
                    }));
                }
                self.advance()?;
                Ok(name.into())
            }
            _ => Err(self.err("expected an identifier")),
        }
    }

    /// A binding name: also not `eval` or `arguments` in strict code.
    fn binding_name(&mut self) -> R<Name> {
        let n = self.identifier()?;
        if self.strict && (&*n == "eval" || &*n == "arguments") {
            return Err(self.err(format!("'{n}' cannot be a binding name in strict code")));
        }
        Ok(n)
    }

    /// Any name, including keywords (after `.` and as property keys).
    fn property_name(&mut self) -> R<Name> {
        match self.cur.tok.clone() {
            Tok::Name { name, .. } => {
                self.advance()?;
                Ok(name.into())
            }
            _ => Err(self.err("expected a property name")),
        }
    }

    // ---- bodies and directives -------------------------------------------------

    /// A statement list with a directive prologue. Returns the statements and
    /// whether the code is strict.
    fn body(&mut self, top_level: bool) -> R<(Vec<Stmt>, bool)> {
        let was_strict = self.strict;
        let mut out = Vec::new();
        let mut prologue = true;
        let mut octal_directive = false;
        let mut had_directive = false;
        loop {
            if top_level {
                if matches!(self.cur.tok, Tok::Eof) {
                    break;
                }
            } else if self.is_punct("}") {
                break;
            }
            let directive = if prologue {
                match &self.cur.tok {
                    Tok::Str { octal, .. } => Some((self.cur.start, self.cur.end, *octal)),
                    _ => {
                        prologue = false;
                        None
                    }
                }
            } else {
                None
            };
            let at = self.cur.start;
            let stmt = self.statement_list_item()?;
            if top_level {
                self.no_using(at, &stmt, "'using' is not allowed at the top level of a script")?;
            }
            if let Some((start, end, octal)) = directive {
                if matches!(stmt, Stmt::Expr(Expr::Str(_))) {
                    octal_directive |= octal;
                    if end - start == 12 && self.text(start + 1, end - 1) == "use strict" {
                        self.strict = true;
                        had_directive = true;
                        if octal_directive {
                            return Err(self.err("octal escape sequence before 'use strict'"));
                        }
                    }
                } else {
                    prologue = false;
                }
            }
            self.push(&mut out, stmt, cost::STMT)?;
        }
        let strict = self.strict;
        self.strict = was_strict;
        self.last_body_directive = had_directive;
        Ok((out, strict))
    }

    // ---- statements -------------------------------------------------------------

    fn statement_list_item(&mut self) -> R<Stmt> {
        self.enter(stack::ITEM)?;
        // The item may be in a function inside a pattern that has such shorthands of its own.
        let before = self.cover_inits;
        let r = self.statement_list_item_inner();
        self.leave(stack::ITEM);
        if r.is_ok() && self.cover_inits != before {
            return Err(self.err(NOT_A_PATTERN));
        }
        r
    }

    fn statement_list_item_inner(&mut self) -> R<Stmt> {
        if self.is_word("function") {
            return Ok(Stmt::Function(self.function(true)?));
        }
        if self.is_word("class") {
            return Ok(Stmt::Class(self.class(true)?));
        }
        if self.is_word("async") {
            let next = self.peek()?;
            if matches!(&next.tok, Tok::Name { name, .. } if name == "function") && !next.nl_before {
                let start = self.cur.start;
                self.advance()?;
                return Ok(Stmt::Function(self.function_from(true, Some(start))?));
            }
        }
        if self.is_word("const") || self.at_let_declaration()? {
            let kind = if self.is_word("const") {
                VarKind::Const
            } else {
                VarKind::Let
            };
            self.advance()?;
            let decls = self.declarators(kind, true)?;
            self.semicolon()?;
            return Ok(Stmt::Var(kind, decls));
        }
        if let Some(kind) = self.at_using_declaration(false)? {
            return self.using_declaration(kind);
        }
        self.statement()
    }

    #[inline(never)]
    fn using_declaration(&mut self, kind: VarKind) -> R<Stmt> {
        self.skip_using(kind)?;
        let decls = self.declarators(kind, true)?;
        self.semicolon()?;
        Ok(Stmt::Var(kind, decls))
    }

    /// Whether `using` or `await using` starts a declaration here: a name follows on the same line. Both
    /// words are names too, and `using` is one before `of` in the head of a `for`, unless a value is given.
    #[inline(never)]
    fn at_using_declaration(&mut self, in_for: bool) -> R<Option<VarKind>> {
        let is_await = self.is_word("await") && self.ctx.in_async;
        if !self.is_word("using") && !(is_await && self.using_may_follow()) {
            return Ok(None);
        }
        let mut lex = self.lex.clone();
        let mut next = lex.next_token()?;
        if is_await {
            let using = matches!(&next.tok, Tok::Name { name, escaped: false } if name == "using");
            if !using || next.nl_before {
                return Ok(None);
            }
            next = lex.next_token()?;
        }
        let Tok::Name { name, escaped } = &next.tok else {
            return Ok(None);
        };
        if next.nl_before || matches!(name.as_str(), "in" | "instanceof") {
            return Ok(None);
        }
        if in_for && !is_await && name == "of" && !escaped && !matches!(lex.next_token()?.tok, Tok::Punct("=")) {
            return Ok(None);
        }
        Ok(Some(if is_await { VarKind::AwaitUsing } else { VarKind::Using }))
    }

    /// Whether the text after the current token could go on with `using`. Most of what is awaited does not,
    /// and is not read twice.
    fn using_may_follow(&self) -> bool {
        let mut rest = self.src[self.cur.end..].iter().skip_while(|c| **c == ' ');
        rest.next()
            .is_some_and(|c| matches!(c, 'u' | '/') || !c.is_ascii_graphic())
    }

    /// Go to the first name of the declaration `at_using_declaration` found.
    fn skip_using(&mut self, kind: VarKind) -> R<()> {
        if kind == VarKind::AwaitUsing {
            self.has_await |= self.ctx.module_top;
            self.advance()?;
        }
        self.advance()?;
        Ok(())
    }

    /// Reject the statement that starts at `at` if it declares something to dispose.
    fn no_using(&self, at: usize, s: &Stmt, msg: &str) -> R<()> {
        match s {
            Stmt::Var(kind, _) if kind.is_using() => Err(ParseError {
                pos: at,
                ..self.err(msg)
            }),
            _ => Ok(()),
        }
    }

    /// `let` starts a declaration when a binding follows it.
    fn at_let_declaration(&mut self) -> R<bool> {
        if !self.is_word("let") {
            return Ok(false);
        }
        let next = self.peek()?;
        Ok(match &next.tok {
            Tok::Name { name, .. } => {
                // `let in x` and `let instanceof x` use `let` as a name, and so does a
                // `let` with a keyword on the next line. (`let of` declares `of`, also in
                // the head of a `for`.)
                let name_here = matches!(name.as_str(), "in" | "instanceof")
                    || (next.nl_before && KEYWORDS.contains(&name.as_str()));
                !name_here || self.strict
            }
            Tok::Punct("[") | Tok::Punct("{") => true,
            _ => false,
        })
    }

    fn declarators(&mut self, kind: VarKind, allow_in: bool) -> R<Vec<Declarator>> {
        let mut out = Vec::new();
        loop {
            if kind.is_using() && !matches!(self.cur.tok, Tok::Name { .. }) {
                return Err(self.err("a 'using' declaration needs a name"));
            }
            let target = self.binding_pattern(kind != VarKind::Var)?;
            if kind != VarKind::Var {
                self.check_unique(&target)?;
            }
            let init = if self.eat_punct("=")? {
                Some(self.assign(allow_in)?)
            } else {
                None
            };
            if init.is_none() && !matches!(kind, VarKind::Var | VarKind::Let) && allow_in {
                return Err(self.err(if kind == VarKind::Const {
                    "a const declaration needs an initializer"
                } else {
                    "a 'using' declaration needs an initializer"
                }));
            }
            if init.is_none() && !target.is_simple() && allow_in {
                return Err(self.err("a destructuring declaration needs an initializer"));
            }
            self.push(&mut out, Declarator { target, init }, cost::DECLARATOR)?;
            if !self.eat_punct(",")? {
                break;
            }
        }
        Ok(out)
    }

    fn statement(&mut self) -> R<Stmt> {
        self.enter(stack::STATEMENT)?;
        let r = self.statement_inner();
        self.leave(stack::STATEMENT);
        r
    }

    /// A statement in a body position, where nothing can be declared.
    fn sub_statement(&mut self) -> R<Stmt> {
        self.no_declaration()?;
        let s = self.statement()?;
        if s.declared_function().is_some() {
            return Err(self.err("a labelled function is not allowed here"));
        }
        Ok(s)
    }

    /// Reject what starts a declaration (Annex B allows a function in `if` and after a label).
    fn no_declaration(&mut self) -> R<()> {
        if self.is_word("class") || self.is_word("const") {
            return Err(self.err("a declaration is not allowed here"));
        }
        if self.is_word("let") {
            let next = self.peek()?;
            if matches!(next.tok, Tok::Punct("[")) {
                return Err(self.err("a lexical declaration is not allowed here"));
            }
            // `let in x` and `let instanceof x` use `let` as a name.
            if matches!(&next.tok, Tok::Name { name, .. } if !matches!(name.as_str(), "in" | "instanceof"))
                && !next.nl_before
            {
                return Err(self.err("a lexical declaration is not allowed here"));
            }
        }
        if self.is_word("function") {
            return Err(self.err("a function declaration is not allowed here"));
        }
        if self.is_word("async") {
            let next = self.peek()?;
            if matches!(&next.tok, Tok::Name { name, escaped: false } if name == "function") && !next.nl_before {
                return Err(self.err("an async function declaration is not allowed here"));
            }
        }
        Ok(())
    }

    /// A function where Annex B allows one: not a generator.
    fn plain_function(&mut self) -> R<Rc<Function>> {
        let f = self.function(true)?;
        if f.generator {
            return Err(self.err("a generator declaration is not allowed here"));
        }
        Ok(f)
    }

    fn if_body(&mut self) -> R<Stmt> {
        if self.is_word("function") && !self.strict {
            let f = self.plain_function()?;
            self.meter.hold(cost::STMT)?;
            return Ok(Stmt::Block(vec![Stmt::Function(f)]));
        }
        self.sub_statement()
    }

    /// `if (test)`, apart from what recurses into its statement.
    #[inline(never)]
    fn if_test(&mut self) -> R<Expr> {
        self.advance()?;
        self.expect_punct("(")?;
        let test = self.expression(true)?;
        self.expect_punct(")")?;
        Ok(test)
    }

    /// An `if` with every `else if` after it.
    #[inline(never)]
    fn if_statement(&mut self) -> R<Stmt> {
        let mut arms = Vec::with_capacity(1);
        let other = loop {
            let test = self.if_test()?;
            arms.push((test, Box::new(self.if_body()?)));
            if !self.eat_word("else")? {
                break None;
            }
            // `else if` goes on in this statement, however many there are.
            if !self.is_word("if") {
                break Some(Box::new(self.if_body()?));
            }
        };
        Ok(Stmt::If(arms, other))
    }

    fn statement_inner(&mut self) -> R<Stmt> {
        // Labels apply only to the statement right after them: take the count of
        // labels waiting for this statement, and mark them as loop labels when
        // this statement is a loop.
        let pending = std::mem::take(&mut self.ctx.pending_labels);
        if self.is_word("for") || self.is_word("while") || self.is_word("do") {
            let n = self.ctx.labels.len();
            for l in &mut self.ctx.labels[n - pending..] {
                l.is_loop = true;
            }
        }
        let starts_label = matches!(&self.cur.tok, Tok::Name { .. }) && self.is_label_start()?;
        match self.cur.tok.clone() {
            Tok::Punct(";") => {
                self.advance()?;
                return Ok(Stmt::Empty);
            }
            Tok::Punct("{") => {
                self.advance()?;
                return Ok(Stmt::Block(self.block_rest()?));
            }
            Tok::Name { name, escaped: false } => match name.as_str() {
                "var" => {
                    self.advance()?;
                    let decls = self.declarators(VarKind::Var, true)?;
                    self.semicolon()?;
                    return Ok(Stmt::Var(VarKind::Var, decls));
                }
                "if" => {
                    self.enter(stack::IF)?;
                    let r = self.if_statement();
                    self.leave(stack::IF);
                    return r;
                }
                "for" => return self.for_statement(),
                "while" => {
                    self.advance()?;
                    self.expect_punct("(")?;
                    let test = self.expression(true)?;
                    self.expect_punct(")")?;
                    let body = self.loop_body()?;
                    return Ok(Stmt::While(test, Box::new(body)));
                }
                "do" => {
                    self.advance()?;
                    let body = self.loop_body()?;
                    self.expect_word("while")?;
                    self.expect_punct("(")?;
                    let test = self.expression(true)?;
                    self.expect_punct(")")?;
                    self.eat_punct(";")?;
                    return Ok(Stmt::DoWhile(Box::new(body), test));
                }
                "continue" | "break" => return self.jump(&name),
                "return" => {
                    if !self.ctx.in_function {
                        return Err(self.err("'return' outside a function"));
                    }
                    self.advance()?;
                    let value = if self.is_punct(";")
                        || self.is_punct("}")
                        || matches!(self.cur.tok, Tok::Eof)
                        || self.cur.nl_before
                    {
                        None
                    } else {
                        Some(self.expression(true)?)
                    };
                    self.semicolon()?;
                    return Ok(Stmt::Return(value));
                }
                "throw" => {
                    self.advance()?;
                    if self.cur.nl_before {
                        return Err(self.err("a line break is not allowed after 'throw'"));
                    }
                    let value = self.expression(true)?;
                    self.semicolon()?;
                    return Ok(Stmt::Throw(value));
                }
                "try" => return self.try_statement(),
                "switch" => return self.switch_statement(),
                "with" => {
                    if self.strict {
                        return Err(self.err("'with' is not allowed in strict code"));
                    }
                    self.advance()?;
                    self.expect_punct("(")?;
                    let object = self.expression(true)?;
                    self.expect_punct(")")?;
                    let body = self.sub_statement()?;
                    return Ok(Stmt::With(object, Box::new(body)));
                }
                "debugger" => {
                    self.advance()?;
                    self.semicolon()?;
                    return Ok(Stmt::Debugger);
                }
                "function" | "class" => return Err(self.err("a declaration is not allowed here")),
                _ => {}
            },
            _ => {}
        }
        if starts_label {
            return self.labeled(pending);
        }
        let e = self.expression(true)?;
        self.semicolon()?;
        Ok(Stmt::Expr(e))
    }

    // ---- destructuring patterns --------------------------------------------------

    /// A binding pattern: a name, `[a, , b = 1, ...rest]` or `{a, b: c = 1, [k]: d, ...rest}`.
    /// `lexical` is true for `let`, `const` and `class` bindings, which cannot be named `let`.
    /// A lexical pattern (`let`, `const`, a `catch` parameter) may not bind a name twice.
    fn check_unique(&self, p: &Pattern) -> R<()> {
        let mut all = Vec::new();
        p.each_name(&self.meter, &mut |n| all.push(n.clone()))?;
        let mut seen = self.name_set(all.len())?;
        for n in &all {
            if !seen.insert(n.clone()) {
                return Err(self.err(format!("Identifier '{n}' has already been declared")));
            }
        }
        self.meter.free(all.len() as u64 * cost::HIDDEN);
        Ok(())
    }

    /// A set for `n` names, paid for; `n * cost::HIDDEN` bytes are the caller's to free.
    fn name_set(&self, n: usize) -> R<NameSet> {
        self.meter.step(n as u64)?;
        self.meter.hold(n as u64 * cost::HIDDEN)?;
        Ok(NameSet::new())
    }

    fn binding_pattern(&mut self, lexical: bool) -> R<Pattern> {
        self.enter(stack::PATTERN)?;
        let r = self.binding_pattern_inner(lexical);
        self.leave(stack::PATTERN);
        r
    }

    fn binding_ident(&mut self, lexical: bool) -> R<Name> {
        let at = self.cur.start;
        let name = self.binding_name()?;
        if lexical && &*name == "let" {
            return Err(ParseError {
                kind: ErrKind::Syntax,
                msg: "'let' cannot be a lexical binding name".into(),
                pos: at,
            });
        }
        Ok(name)
    }

    fn binding_pattern_inner(&mut self, lexical: bool) -> R<Pattern> {
        if self.is_punct("[") {
            self.advance()?;
            let mut elems: Vec<Option<PatElem>> = Vec::new();
            let mut rest = None;
            while !self.is_punct("]") {
                if self.is_punct(",") {
                    self.advance()?;
                    self.push(&mut elems, None, cost::PATTERN_ELEM)?;
                    continue;
                }
                if self.is_punct("...") {
                    self.advance()?;
                    rest = Some(Box::new(self.binding_pattern(lexical)?));
                    if !self.is_punct("]") {
                        return Err(self.err("a rest element must be last"));
                    }
                    break;
                }
                let target = self.binding_pattern(lexical)?;
                let default = if self.eat_punct("=")? {
                    Some(self.assign(true)?)
                } else {
                    None
                };
                self.push(&mut elems, Some(PatElem { target, default }), cost::PATTERN_ELEM)?;
                if !self.is_punct("]") {
                    self.expect_punct(",")?;
                }
            }
            self.expect_punct("]")?;
            return Ok(Pattern::Array(elems, rest));
        }
        if self.is_punct("{") {
            self.advance()?;
            let mut props: Vec<PatProp> = Vec::new();
            let mut rest = None;
            while !self.is_punct("}") {
                if self.is_punct("...") {
                    self.advance()?;
                    rest = Some(Box::new(Pattern::Name(self.binding_ident(lexical)?)));
                    if !self.is_punct("}") {
                        return Err(self.err("a rest property must be last"));
                    }
                    break;
                }
                let key_tok = self.cur.clone();
                let key = self.prop_key(stack::PATTERN_KEY)?;
                if self.eat_punct(":")? {
                    let target = self.binding_pattern(lexical)?;
                    let default = if self.eat_punct("=")? {
                        Some(self.assign(true)?)
                    } else {
                        None
                    };
                    self.push(&mut props, PatProp { key, target, default }, cost::PATTERN_PROP)?;
                } else if let Tok::Name { name, escaped } = &key_tok.tok {
                    // `{ a }` and `{ a = 1 }` bind the name `a`, which must be a valid binding.
                    if self.reserved(name) {
                        return Err(self.err(if *escaped {
                            format!("'{name}' is reserved and cannot be written with an escape")
                        } else {
                            format!("'{name}' is reserved")
                        }));
                    }
                    if self.strict && (name == "eval" || name == "arguments") {
                        return Err(self.err(format!("'{name}' cannot be a binding name in strict code")));
                    }
                    if lexical && name == "let" {
                        return Err(self.err("'let' cannot be a lexical binding name"));
                    }
                    let default = if self.eat_punct("=")? {
                        Some(self.assign(true)?)
                    } else {
                        None
                    };
                    let target = Pattern::Name(name.as_str().into());
                    self.push(&mut props, PatProp { key, target, default }, cost::PATTERN_PROP)?;
                } else {
                    return Err(self.err("expected ':' in an object pattern"));
                }
                if !self.is_punct("}") {
                    self.expect_punct(",")?;
                }
            }
            self.expect_punct("}")?;
            return Ok(Pattern::Object(props, rest));
        }
        Ok(Pattern::Name(self.binding_ident(lexical)?))
    }

    /// The array or object literal `e`, read as the target of an assignment.
    fn cover_pattern(&mut self, e: Expr) -> R<Pattern> {
        match e {
            Expr::Ident(n) => {
                if self.strict && (&*n == "eval" || &*n == "arguments") {
                    return Err(self.err(format!("cannot assign to '{n}' in strict code")));
                }
                Ok(Pattern::Name(n))
            }
            Expr::Member(..) | Expr::Index(..) | Expr::SuperMember(_) | Expr::SuperIndex(_) => {
                Ok(Pattern::Target(Box::new(e)))
            }
            Expr::Array(items) => {
                let n = items.len();
                let mut elems = Vec::new();
                let mut rest = None;
                for (i, it) in items.into_iter().enumerate() {
                    match it {
                        None => self.push(&mut elems, None, cost::PATTERN_ELEM)?,
                        Some(Expr::Spread(inner)) => {
                            if i + 1 != n {
                                return Err(self.err("a rest element must be last"));
                            }
                            rest = Some(Box::new(self.cover_pattern(*inner)?));
                        }
                        Some(x) => {
                            let el = self.cover_elem(x)?;
                            self.push(&mut elems, Some(el), cost::PATTERN_ELEM)?;
                        }
                    }
                }
                Ok(Pattern::Array(elems, rest))
            }
            Expr::Object(props) => {
                let n = props.len();
                let mut out = Vec::new();
                let mut rest = None;
                let protos = props
                    .iter()
                    .filter(|p| matches!(p, Prop::Init(k, _) if is_proto_key(k)))
                    .count();
                self.cover_inits -= protos.saturating_sub(1);
                for (i, p) in props.into_iter().enumerate() {
                    match p {
                        Prop::Init(key, v) => {
                            let el = self.cover_elem(v)?;
                            let p = PatProp {
                                key,
                                target: el.target,
                                default: el.default,
                            };
                            self.push(&mut out, p, cost::PATTERN_PROP)?;
                        }
                        Prop::ShorthandInit(name, d) => {
                            self.cover_inits -= 1;
                            if self.strict && (&*name == "eval" || &*name == "arguments") {
                                return Err(self.err(format!("cannot assign to '{name}' in strict code")));
                            }
                            let p = PatProp {
                                key: PropKey::Name(name.clone()),
                                target: Pattern::Name(name),
                                default: Some(d),
                            };
                            self.push(&mut out, p, cost::PATTERN_PROP)?;
                        }
                        Prop::Spread(inner) => {
                            if i + 1 != n {
                                return Err(self.err("a rest property must be last"));
                            }
                            let t = self.cover_pattern(inner)?;
                            if !matches!(t, Pattern::Name(_) | Pattern::Target(_)) {
                                return Err(self.err("a rest property needs a simple target"));
                            }
                            rest = Some(Box::new(t));
                        }
                        _ => return Err(self.err("invalid destructuring assignment target")),
                    }
                }
                Ok(Pattern::Object(out, rest))
            }
            _ => Err(self.err("invalid destructuring assignment target")),
        }
    }

    /// One element of an assignment pattern: a target with an optional default.
    fn cover_elem(&mut self, e: Expr) -> R<PatElem> {
        match e {
            Expr::Assign {
                op: AssignOp::Assign,
                target,
                value,
            } => {
                let t = self.cover_pattern(*target)?;
                Ok(PatElem {
                    target: t,
                    default: Some(*value),
                })
            }
            Expr::AssignPattern(p, v) => Ok(PatElem {
                target: *p,
                default: Some(*v),
            }),
            other => Ok(PatElem {
                target: self.cover_pattern(other)?,
                default: None,
            }),
        }
    }

    /// The left side of `for (... in ...)` or `for (... of ...)` when it is an expression.
    fn for_expr_target(&mut self, e: Expr, at: usize) -> R<ForTarget> {
        if matches!(e, Expr::Array(_) | Expr::Object(_)) && self.prev_end != self.last_paren_end {
            return Ok(ForTarget::Pattern(self.cover_pattern(e)?));
        }
        self.check_target(&e, at, true)?;
        Ok(ForTarget::Expr(e))
    }

    fn is_label_start(&self) -> R<bool> {
        if let Tok::Name { name, .. } = &self.cur.tok {
            if KEYWORDS.contains(&name.as_str()) || (self.strict && STRICT_RESERVED.contains(&name.as_str())) {
                return Ok(false);
            }
            return Ok(matches!(self.peek()?.tok, Tok::Punct(":")));
        }
        Ok(false)
    }

    fn labeled(&mut self, pending: usize) -> R<Stmt> {
        let name = self.identifier()?;
        self.expect_punct(":")?;
        self.meter.step(self.ctx.labels.len() as u64 >> 3)?;
        if self.ctx.labels.iter().any(|l| l.name == name) {
            return Err(self.err(format!("duplicate label '{name}'")));
        }
        self.ctx.labels.push(Label {
            name: name.clone(),
            is_loop: false,
        });
        self.ctx.pending_labels = pending + 1;
        let body = if self.is_word("function") {
            if self.strict {
                return Err(self.err("a labelled function is not allowed in strict code"));
            }
            Stmt::Function(self.plain_function()?)
        } else {
            self.no_declaration()?;
            self.statement()?
        };
        self.ctx.labels.pop();
        self.ctx.pending_labels = 0;
        Ok(Stmt::Labeled(name, Box::new(body)))
    }

    fn block_rest(&mut self) -> R<Vec<Stmt>> {
        let saved_pending = std::mem::take(&mut self.ctx.pending_labels);
        let mut list = Vec::new();
        while !self.is_punct("}") {
            if matches!(self.cur.tok, Tok::Eof) {
                return Err(self.err("unterminated block"));
            }
            let s = self.statement_list_item()?;
            self.push(&mut list, s, cost::STMT)?;
        }
        self.advance()?;
        self.ctx.pending_labels = saved_pending;
        Ok(list)
    }

    fn loop_body(&mut self) -> R<Stmt> {
        self.ctx.iteration += 1;
        // After an error the context can be that of a function inside.
        let body = self.sub_statement()?;
        self.ctx.iteration -= 1;
        Ok(body)
    }

    fn jump(&mut self, kind: &str) -> R<Stmt> {
        self.advance()?;
        let is_break = kind == "break";
        let mut label = None;
        if !self.cur.nl_before {
            if let Tok::Name { name, .. } = &self.cur.tok {
                if !KEYWORDS.contains(&name.as_str()) {
                    let l = self.identifier()?;
                    self.meter.step(self.ctx.labels.len() as u64 >> 3)?;
                    match self.ctx.labels.iter().find(|x| x.name == l) {
                        None => return Err(self.err(format!("undefined label '{l}'"))),
                        Some(x) if !is_break && !x.is_loop => {
                            return Err(self.err(format!("'{l}' is not a loop label")))
                        }
                        _ => {}
                    }
                    label = Some(l);
                }
            }
        }
        if label.is_none() {
            if is_break && self.ctx.iteration == 0 && self.ctx.switches == 0 {
                return Err(self.err("'break' outside a loop or switch"));
            }
            if !is_break && self.ctx.iteration == 0 {
                return Err(self.err("'continue' outside a loop"));
            }
        }
        self.semicolon()?;
        Ok(if is_break {
            Stmt::Break(label)
        } else {
            Stmt::Continue(label)
        })
    }

    fn for_statement(&mut self) -> R<Stmt> {
        self.enter(stack::FOR)?;
        let r = self.for_statement_inner();
        self.leave(stack::FOR);
        r
    }

    fn for_statement_inner(&mut self) -> R<Stmt> {
        self.advance()?;
        let is_await = self.is_word("await");
        if is_await {
            if !self.ctx.in_async {
                return Err(self.err("'for await' is only valid in an async function"));
            }
            self.has_await |= self.ctx.module_top;
            self.advance()?;
        }
        let at = self.cur.start;
        let s = self.for_statement_rest(is_await)?;
        match s {
            Stmt::ForOf { left, right, body, .. } => Ok(Stmt::ForOf {
                left,
                right,
                body,
                is_await,
            }),
            other if is_await => {
                let _ = other;
                Err(ParseError {
                    pos: at,
                    ..self.err("'for await' needs 'of'")
                })
            }
            other => Ok(other),
        }
    }

    fn for_statement_rest(&mut self, is_await: bool) -> R<Stmt> {
        self.expect_punct("(")?;
        let mut init: Option<ForInit> = None;
        let using = self.at_using_declaration(true)?;
        if self.is_punct(";") {
            // no init
        } else if using.is_some() || self.is_word("var") || self.is_word("const") || self.at_let_declaration()? {
            let kind = if let Some(kind) = using {
                self.skip_using(kind)?;
                kind
            } else {
                let kind = if self.is_word("var") {
                    VarKind::Var
                } else if self.is_word("const") {
                    VarKind::Const
                } else {
                    VarKind::Let
                };
                self.advance()?;
                kind
            };
            let mut decls = self.declarators(kind, false)?;
            if self.is_word("of") {
                if decls.len() != 1 {
                    return Err(self.err("for-of allows one binding"));
                }
                let d = decls.remove(0);
                if d.init.is_some() {
                    return Err(self.err("a for-of binding cannot have an initializer"));
                }
                self.advance()?;
                let right = Box::new(self.assign(true)?);
                self.expect_punct(")")?;
                let body = self.loop_body()?;
                return Ok(Stmt::ForOf {
                    left: ForTarget::Var(kind, d.target, None),
                    right,
                    body: Box::new(body),
                    is_await: false,
                });
            }
            if self.is_word("in") {
                if kind.is_using() {
                    return Err(self.err("a for-in cannot declare with 'using'"));
                }
                if decls.len() != 1 {
                    return Err(self.err("for-in allows one binding"));
                }
                let d = decls.remove(0);
                if d.init.is_some() && (self.strict || kind != VarKind::Var || !d.target.is_simple()) {
                    return Err(self.err("a for-in binding cannot have an initializer here"));
                }
                self.advance()?;
                let right = Box::new(self.expression(true)?);
                self.expect_punct(")")?;
                let body = self.loop_body()?;
                return Ok(Stmt::ForIn {
                    left: ForTarget::Var(kind, d.target, d.init.map(Box::new)),
                    right,
                    body: Box::new(body),
                });
            }
            for d in &decls {
                if d.init.is_none() && (!matches!(kind, VarKind::Var | VarKind::Let) || !d.target.is_simple()) {
                    return Err(self.err("a declaration here needs an initializer"));
                }
            }
            init = Some(ForInit::Var(kind, decls));
        } else {
            let start = self.cur.start;
            let first_word = |w: &str| matches!(&self.cur.tok, Tok::Name { name, escaped: false } if name == w);
            let (starts_let, starts_async) = (first_word("let"), first_word("async"));
            let e = self.expression(false)?;
            if self.is_word("of") || self.is_word("in") {
                let is_of = self.is_word("of");
                if is_of {
                    // `for (let of ...)` and `for (async of ...)` (not `for await`) are errors: the
                    // head may not start with `let`, nor be the lone word `async`. An escaped
                    // spelling is an ordinary identifier.
                    let lone_async = !is_await && starts_async && matches!(&e, Expr::Ident(n) if &**n == "async");
                    if starts_let || lone_async {
                        return Err(self.err("the left side of a for-of cannot start this way"));
                    }
                }
                let left = self.for_expr_target(e, start)?;
                self.advance()?;
                let right = Box::new(if is_of {
                    self.assign(true)?
                } else {
                    self.expression(true)?
                });
                self.expect_punct(")")?;
                let body = self.loop_body()?;
                return Ok(if is_of {
                    Stmt::ForOf {
                        left,
                        right,
                        body: Box::new(body),
                        is_await: false,
                    }
                } else {
                    Stmt::ForIn {
                        left,
                        right,
                        body: Box::new(body),
                    }
                });
            }
            init = Some(ForInit::Expr(Box::new(e)));
        }
        self.expect_punct(";")?;
        let test = if self.is_punct(";") {
            None
        } else {
            Some(Box::new(self.expression(true)?))
        };
        self.expect_punct(";")?;
        let update = if self.is_punct(")") {
            None
        } else {
            Some(Box::new(self.expression(true)?))
        };
        self.expect_punct(")")?;
        let body = self.loop_body()?;
        Ok(Stmt::For {
            init,
            test,
            update,
            body: Box::new(body),
        })
    }

    fn try_statement(&mut self) -> R<Stmt> {
        self.enter(stack::TRY)?;
        let r = self.try_statement_inner();
        self.leave(stack::TRY);
        r
    }

    fn try_statement_inner(&mut self) -> R<Stmt> {
        self.advance()?;
        self.expect_punct("{")?;
        let block = self.block_rest()?;
        let mut catch = None;
        let mut finally = None;
        if self.eat_word("catch")? {
            let mut param = None;
            if self.eat_punct("(")? {
                let p = self.binding_pattern(false)?;
                self.check_unique(&p)?;
                param = Some(p);
                self.expect_punct(")")?;
            }
            self.expect_punct("{")?;
            catch = Some(Catch {
                param,
                body: self.block_rest()?,
            });
        }
        if self.eat_word("finally")? {
            self.expect_punct("{")?;
            finally = Some(self.block_rest()?);
        }
        if catch.is_none() && finally.is_none() {
            return Err(self.err("'try' needs 'catch' or 'finally'"));
        }
        Ok(Stmt::Try { block, catch, finally })
    }

    fn switch_statement(&mut self) -> R<Stmt> {
        self.enter(stack::SWITCH)?;
        let r = self.switch_statement_inner();
        self.leave(stack::SWITCH);
        r
    }

    fn switch_statement_inner(&mut self) -> R<Stmt> {
        self.advance()?;
        self.expect_punct("(")?;
        let disc = self.expression(true)?;
        self.expect_punct(")")?;
        self.expect_punct("{")?;
        self.ctx.switches += 1;
        let mut cases = Vec::new();
        let mut has_default = false;
        while !self.is_punct("}") {
            let test = if self.eat_word("case")? {
                Some(self.expression(true)?)
            } else if self.eat_word("default")? {
                if has_default {
                    return Err(self.err("more than one 'default' clause"));
                }
                has_default = true;
                None
            } else {
                return Err(self.err("expected 'case' or 'default'"));
            };
            self.expect_punct(":")?;
            let mut body = Vec::new();
            while !self.is_punct("}") && !self.is_word("case") && !self.is_word("default") {
                if matches!(self.cur.tok, Tok::Eof) {
                    return Err(self.err("unterminated switch"));
                }
                let at = self.cur.start;
                let s = self.statement_list_item()?;
                self.no_using(at, &s, "'using' is not allowed directly in a switch")?;
                self.push(&mut body, s, cost::STMT)?;
            }
            self.push(&mut cases, Case { test, body }, cost::CASE)?;
        }
        self.advance()?;
        self.ctx.switches -= 1;
        Ok(Stmt::Switch(disc, cases))
    }

    // ---- functions -------------------------------------------------------------

    fn function(&mut self, is_decl: bool) -> R<Rc<Function>> {
        self.function_from(is_decl, None)
    }

    /// `function`, or `async function` when `async_start` (the offset of the `async` already
    /// consumed) is given.
    fn function_from(&mut self, is_decl: bool, async_start: Option<usize>) -> R<Rc<Function>> {
        let start = async_start.unwrap_or(self.cur.start);
        let is_async = async_start.is_some();
        self.expect_word("function")?;
        let generator = self.is_punct("*");
        if generator {
            self.advance()?;
        }
        let name = if matches!(self.cur.tok, Tok::Name { .. }) {
            // The name is checked against the strictness of the function itself
            // once its body has been read.
            match self.cur.tok.clone() {
                Tok::Name { name, escaped } => {
                    if KEYWORDS.contains(&name.as_str()) {
                        return Err(self.err(format!(
                            "'{name}' is reserved{}",
                            if escaped { " (escaped)" } else { "" }
                        )));
                    }
                    // A declaration's name is bound in the enclosing code, an expression's in
                    // the function itself, and `yield` is reserved wherever a generator is.
                    let in_gen = if is_decl {
                        self.ctx.in_generator || self.ctx.in_gen_params
                    } else {
                        generator
                    };
                    if name == "yield" && in_gen {
                        return Err(self.err("'yield' is reserved here"));
                    }
                    let in_async = self.module
                        || if is_decl {
                            self.ctx.in_async || self.ctx.in_async_params || self.ctx.static_block
                        } else {
                            is_async
                        };
                    if name == "await" && in_async {
                        return Err(self.err("'await' is reserved here"));
                    }
                    self.advance()?;
                    Some(Name::from(name))
                }
                _ => None,
            }
        } else {
            None
        };
        if is_decl && name.is_none() {
            return Err(self.err("a function declaration needs a name"));
        }
        self.next_async = is_async;
        self.function_rest(name, start, 0, usize::MAX, false, generator)
    }

    /// Parameters and body. `want_params` is `usize::MAX` for any count.
    fn function_rest(
        &mut self,
        name: Option<Name>,
        start: usize,
        min_params: usize,
        want_params: usize,
        method: bool,
        generator: bool,
    ) -> R<Rc<Function>> {
        self.enter(stack::FUNCTION)?;
        let r = self.function_rest_inner(name, start, min_params, want_params, method, generator);
        self.leave(stack::FUNCTION);
        r
    }

    fn function_rest_inner(
        &mut self,
        name: Option<Name>,
        start: usize,
        min_params: usize,
        want_params: usize,
        method: bool,
        generator: bool,
    ) -> R<Rc<Function>> {
        self.expect_punct("(")?;
        let is_async = std::mem::take(&mut self.next_async);
        let (super_prop, super_call) = match self.class_fn.take() {
            Some((_, call)) => (2, call),
            None if method => (1, false),
            None => (0, false),
        };
        let fn_ctx = || FnCtx {
            in_function: true,
            new_target: true,
            super_prop,
            super_call,
            in_generator: generator,
            in_async: is_async,
            ..FnCtx::default()
        };
        // The parameters are parsed in the function's own context: a default may use `super.x`.
        let outer_ctx = std::mem::replace(
            &mut self.ctx,
            FnCtx {
                in_generator: false,
                in_gen_params: generator,
                in_async: false,
                in_async_params: is_async,
                ..fn_ctx()
            },
        );
        let params = self.param_list();
        self.ctx = outer_ctx;
        let params = params?;
        let count = params.items.len() + params.rest.is_some() as usize;
        if count < min_params || (want_params != usize::MAX && count != want_params) {
            return Err(self.err("wrong number of parameters for an accessor"));
        }
        if want_params == 1 && params.rest.is_some() {
            return Err(self.err("a setter cannot have a rest parameter"));
        }
        if !self.is_punct("{") {
            return Err(self.err("expected '{'"));
        }
        self.advance()?;
        let saved_ctx = std::mem::replace(&mut self.ctx, fn_ctx());
        let saved_paren = self.last_paren_end;
        let (body, strict) = self.body(false)?;
        let directive = self.last_body_directive;
        self.last_paren_end = saved_paren;
        self.ctx = saved_ctx;
        if !self.is_punct("}") {
            return Err(self.err("expected '}'"));
        }
        let end = self.cur.end;
        self.advance()?;
        // Names are now checked against the function's own strictness.
        let bad = |n: &str| is_reserved_word(n, strict) || (strict && (n == "eval" || n == "arguments"));
        if let Some(n) = &name {
            if bad(n) {
                return Err(ParseError {
                    kind: ErrKind::Syntax,
                    msg: format!("'{n}' is not a valid function name here"),
                    pos: start,
                });
            }
        }
        // A method takes no duplicate parameters, as an arrow does.
        self.check_params(&params, strict, directive, method, start)?;
        let sp = params.split(&self.meter)?;
        Ok(Rc::new(Function {
            name,
            params: sp.params,
            defaults: sp.defaults,
            rest: sp.rest,
            patterns: sp.patterns,
            rest_pattern: sp.rest_pattern,
            body,
            strict,
            arrow: false,
            generator,
            is_async,
            start: start as u32,
            end: end as u32,
        }))
    }

    /// The early errors on a parameter list, once the body (and so the function's own strictness)
    /// is known: reserved names, duplicates, and `"use strict"` over a non-simple list.
    fn check_params(&self, params: &ParamList, strict: bool, directive: bool, arrow: bool, start: usize) -> R<()> {
        let bad = |n: &str| is_reserved_word(n, strict) || (strict && (n == "eval" || n == "arguments"));
        let simple = params.is_simple();
        // Every name the list binds, a pattern's included, with the position to report.
        let mut all: Vec<(Name, usize)> = Vec::new();
        for it in &params.items {
            match &it.pattern {
                Some(p) => p.each_name(&self.meter, &mut |n| all.push((n.clone(), it.at)))?,
                None => all.push((it.name.clone(), it.at)),
            }
        }
        if let Some((r, at, pat)) = &params.rest {
            match pat {
                Some(p) => p.each_name(&self.meter, &mut |n| all.push((n.clone(), *at)))?,
                None => all.push((r.clone(), *at)),
            }
        }
        let mut seen = self.name_set(all.len())?;
        for (p, at) in &all {
            if bad(p) {
                return Err(ParseError {
                    kind: ErrKind::Syntax,
                    msg: format!("'{p}' is not a valid parameter name here"),
                    pos: *at,
                });
            }
            let dup = !seen.insert(p.clone());
            if dup && (strict || arrow || !simple) {
                return Err(ParseError {
                    kind: ErrKind::Syntax,
                    msg: format!("duplicate parameter '{p}'"),
                    pos: *at,
                });
            }
        }
        self.meter.free(all.len() as u64 * cost::HIDDEN);
        // A `"use strict"` directive is an error over a non-simple list, in code that is strict already too.
        if !simple && directive {
            return Err(ParseError {
                kind: ErrKind::Syntax,
                msg: "a function with a non-simple parameter list cannot have a 'use strict' directive".into(),
                pos: start,
            });
        }
        Ok(())
    }

    /// Whether the token under the cursor is a `(` whose matching `)` is followed by `=>`.
    /// `async` followed by `function` on the same line.
    fn async_function_follows(&mut self) -> R<bool> {
        let next = self.peek()?;
        Ok(!next.nl_before && matches!(&next.tok, Tok::Name { name, .. } if name == "function"))
    }

    /// `async` at the current token starts an async arrow function: `async x =>` or `async (...) =>`.
    fn at_async_arrow(&mut self) -> R<bool> {
        if !self.is_word("async") {
            return Ok(false);
        }
        let next = self.peek()?;
        if next.nl_before {
            return Ok(false);
        }
        match &next.tok {
            Tok::Name { name, .. } if !KEYWORDS.contains(&name.as_str()) || name == "yield" || name == "await" => {
                // `async x =>`: the token after the name must be `=>`.
                let mut lex = self.lex.clone();
                let first = lex.next_token();
                let second = lex.next_token();
                Ok(matches!((first, second), (Ok(_), Ok(t)) if matches!(t.tok, Tok::Punct("=>")) && !t.nl_before))
            }
            // The cursor is at `async`, and the lexer after it: the `(` is the token peeked at.
            Tok::Punct("(") => self.arrow_follows(next.start),
            _ => Ok(false),
        }
    }

    fn at_arrow_params(&mut self) -> R<bool> {
        if !self.is_punct("(") {
            return Ok(false);
        }
        self.arrow_follows(self.cur.start)
    }

    /// Whether the parenthesis at `open` closes and is followed by `=>`. Text that cannot be read,
    /// or that ends first, is no arrow: the parser proper finds the error.
    fn arrow_follows(&mut self, open: usize) -> R<bool> {
        if let Some(&known) = self.arrows.get(&open) {
            return Ok(known);
        }
        if !self.params_may_start(open)? {
            return Ok(false);
        }
        let mut lex = self.lex.clone();
        lex.pos = open;
        let c = &self.ctx;
        let awaits = c.in_async || c.in_async_params || c.static_block;
        let yields = c.in_generator || c.in_gen_params;
        let mut ahead = Ahead::new((awaits as u8 * AWAIT) | (yields as u8 * YIELD));
        // The `(` whose `)` is the token just read.
        let mut closed: Option<usize> = None;
        while let Ok(mut t) = lex.next_token() {
            if !ahead.divides() && matches!(t.tok, Tok::Punct("/" | "/=")) {
                match lex.regex_from(t.start) {
                    Ok(re) => {
                        t = Token {
                            nl_before: t.nl_before,
                            ..re
                        }
                    }
                    Err(_) => break,
                }
            }
            if let Some(at) = closed.take() {
                self.note_arrow(at, matches!(t.tok, Tok::Punct("=>")))?;
                if ahead.is_empty() {
                    break;
                }
            }
            // A template token does not move the lexer past its text.
            let mut template = None;
            match (&t.tok, ahead.next(&t, &self.meter)?) {
                (Tok::Eof, _) => break,
                (Tok::Template, _) => template = Some(t.start + 1),
                (_, Closed::Substitution) => template = Some(t.end),
                (_, Closed::Paren(at)) => closed = Some(at),
                (_, Closed::Nothing) => {}
            }
            if let Some(from) = template {
                match lex.template_chunk(from) {
                    Ok(chunk) => ahead.template(chunk.tail, &self.meter)?,
                    Err(_) => break,
                }
            }
        }
        // What is still open does not close, as far as can be told from here.
        for at in ahead.parens().chain(closed) {
            self.note_arrow(at, false)?;
        }
        ahead.free(&self.meter);
        self.meter.check()?;
        Ok(self.arrows.get(&open).copied().unwrap_or(false))
    }

    /// Whether the token or two after the `(` at `open` can start a parameter list. Most
    /// parentheses are not one, and need no search for their end.
    fn params_may_start(&self, open: usize) -> R<bool> {
        let mut lex = self.lex.clone();
        lex.pos = open;
        let mut next = || lex.next_token().map(|t| t.tok);
        let may = match (next(), next()) {
            (Ok(_), Ok(Tok::Punct(p))) => matches!(p, ")" | "[" | "{" | "..."),
            (Ok(_), Ok(Tok::Name { .. })) => matches!(next(), Ok(Tok::Punct(")" | "," | "="))),
            _ => false,
        };
        self.meter.check()?;
        Ok(may)
    }

    fn note_arrow(&mut self, open: usize, arrow: bool) -> R<()> {
        self.meter.hold(cost::HIDDEN)?;
        self.arrows.insert(open, arrow);
        Ok(())
    }

    /// An untagged template literal. The lexer leaves the backtick unconsumed; the pieces between
    /// substitutions are scanned on demand, and each substitution is an ordinary expression.
    fn template_literal(&mut self) -> R<Expr> {
        let (cooked, _, exprs) = self.template_parts(false)?;
        let quasis = cooked
            .into_iter()
            .map(|c| c.expect("untagged pieces are valid"))
            .collect();
        Ok(Expr::Template { quasis, exprs })
    }

    /// The pieces of a template literal and its substitutions, from the backtick on. In an untagged
    /// template an invalid escape is a syntax error; in a tagged one the cooked piece is `None`.
    #[allow(clippy::type_complexity)]
    fn template_parts(&mut self, tagged: bool) -> R<(Vec<Option<Chars>>, Vec<Chars>, Vec<Expr>)> {
        let open = self.cur.start;
        let mut from = open + 1;
        let mut quasis: Vec<Option<Chars>> = Vec::new();
        let mut raws: Vec<Chars> = Vec::new();
        let mut exprs: Vec<Expr> = Vec::new();
        loop {
            let chunk = self.lex.template_chunk(from)?;
            if chunk.cooked.is_none() && !tagged {
                return Err(ParseError {
                    kind: ErrKind::Syntax,
                    msg: "invalid escape sequence in a template literal".into(),
                    pos: open,
                });
            }
            let text = chunk.raw.len() + chunk.cooked.as_ref().map_or(0, Vec::len);
            self.meter.hold(cost::TOKEN + 2 * text as u64)?;
            self.push(&mut quasis, chunk.cooked.map(Chars::from_vec), cost::CHARS)?;
            self.push(&mut raws, Chars::from_vec(chunk.raw), cost::CHARS)?;
            if chunk.tail {
                break;
            }
            // The substitution: its first token comes from just after the `${`.
            self.prev_end = self.lex.pos;
            self.cur = self.read()?;
            if self.is_punct("}") {
                return Err(self.err("an empty substitution in a template literal"));
            }
            self.enter(stack::TEMPLATE)?;
            let e = self.expression(true);
            self.leave(stack::TEMPLATE);
            let e = e?;
            if !self.is_punct("}") {
                return Err(self.err("expected '}' to end a template substitution"));
            }
            self.push(&mut exprs, e, cost::EXPR)?;
            from = self.cur.end;
        }
        self.prev_end = self.lex.pos;
        self.cur = self.read()?;
        Ok((quasis, raws, exprs))
    }

    /// A parameter list, from just after the `(` through the `)`: names or patterns, `= default`
    /// initializers, and a final `...rest`. A pattern parameter is a hidden name (`%p0`, ...) that
    /// receives the argument, plus the pattern that takes it apart when the function starts.
    fn param_list(&mut self) -> R<ParamList> {
        let mut list = ParamList::default();
        while !self.is_punct(")") {
            if self.is_punct("...") {
                self.advance()?;
                if self.is_punct("[") || self.is_punct("{") {
                    let at = self.cur.start;
                    let pat = self.binding_pattern(false)?;
                    list.rest = Some((Name::from("%rest"), at, Some(pat)));
                } else {
                    let (n, at) = self.param_name()?;
                    list.rest = Some((n, at, None));
                }
                if self.is_punct("=") {
                    return Err(self.err("a rest parameter cannot have an initializer"));
                }
                if !self.is_punct(")") {
                    return Err(self.err("a rest parameter must be the last parameter"));
                }
                break;
            }
            let (name, at, pattern) = if self.is_punct("[") || self.is_punct("{") {
                let at = self.cur.start;
                let pat = self.binding_pattern(false)?;
                (Name::from(format!("%p{}", list.items.len())), at, Some(pat))
            } else {
                let (n, at) = self.param_name()?;
                (n, at, None)
            };
            let default = if self.is_punct("=") {
                self.advance()?;
                self.enter(stack::DEFAULT)?;
                let e = self.assign(true);
                self.leave(stack::DEFAULT);
                Some(e?)
            } else {
                None
            };
            let item = ParamItem {
                name,
                at,
                default,
                pattern,
            };
            self.push(&mut list.items, item, PARAM_ITEM_BYTES)?;
            if !self.is_punct(")") {
                self.expect_punct(",")?;
            }
        }
        self.advance()?;
        Ok(list)
    }

    /// One plain parameter name (arrow parameters and function parameters alike).
    fn param_name(&mut self) -> R<(Name, usize)> {
        let at = self.cur.start;
        match self.cur.tok.clone() {
            Tok::Name { name, .. } => {
                if KEYWORDS.contains(&name.as_str()) {
                    return Err(self.err(format!("'{name}' is reserved")));
                }
                if name == "yield" && (self.ctx.in_generator || self.ctx.in_gen_params) {
                    return Err(self.err("'yield' is reserved here"));
                }
                if name == "await" && self.await_reserved() {
                    return Err(self.err("'await' is reserved here"));
                }
                self.advance()?;
                Ok((Name::from(name), at))
            }
            _ => Err(self.err("expected a parameter name")),
        }
    }

    /// `x => body`, `(a, b) => body`, `() => { ... }`.
    fn arrow_function(&mut self, allow_in: bool, async_start: Option<usize>) -> R<Expr> {
        self.enter(stack::FUNCTION)?;
        let r = self.arrow_function_inner(allow_in, async_start);
        self.leave(stack::FUNCTION);
        r
    }

    fn arrow_function_inner(&mut self, allow_in: bool, async_start: Option<usize>) -> R<Expr> {
        let is_async = async_start.is_some();
        let start = async_start.unwrap_or(self.cur.start);
        let params = if self.is_punct("(") {
            self.advance()?;
            // A generator's arrow parameters may not use `yield` either, nor an async arrow's
            // `await`.
            let saved = (self.ctx.in_gen_params, self.ctx.in_async_params);
            self.ctx.in_gen_params = saved.0 || self.ctx.in_generator;
            self.ctx.in_async_params = saved.1 || is_async || self.ctx.in_async;
            let p = self.param_list();
            self.ctx.in_gen_params = saved.0;
            self.ctx.in_async_params = saved.1;
            p?
        } else {
            let saved = (self.ctx.in_gen_params, self.ctx.in_async_params);
            self.ctx.in_gen_params = saved.0 || self.ctx.in_generator;
            self.ctx.in_async_params = saved.1 || is_async || self.ctx.in_async;
            let named = self.param_name();
            self.ctx.in_gen_params = saved.0;
            self.ctx.in_async_params = saved.1;
            let (n, at) = named?;
            ParamList {
                items: vec![ParamItem {
                    name: n,
                    at,
                    default: None,
                    pattern: None,
                }],
                rest: None,
            }
        };
        if !self.is_punct("=>") || self.cur.nl_before {
            return Err(self.err("unexpected token before '=>'"));
        }
        self.advance()?;
        let (body, strict, end);
        let mut arrow_directive = false;
        if self.is_punct("{") {
            self.advance()?;
            // An arrow sees `new.target`, `super` and `this` of the function around it.
            let arrow_ctx = FnCtx {
                in_function: true,
                new_target: self.ctx.new_target,
                super_prop: self.ctx.super_prop,
                super_call: self.ctx.super_call,
                in_field: self.ctx.in_field,
                in_static_init: self.ctx.in_static_init,
                in_async: is_async,
                ..FnCtx::default()
            };
            let saved_ctx = std::mem::replace(&mut self.ctx, arrow_ctx);
            let saved_paren = self.last_paren_end;
            let (b, s) = self.body(false)?;
            arrow_directive = self.last_body_directive;
            self.last_paren_end = saved_paren;
            self.ctx = saved_ctx;
            if !self.is_punct("}") {
                return Err(self.err("expected '}'"));
            }
            end = self.cur.end;
            self.advance()?;
            body = b;
            strict = s;
        } else {
            let was_gen = std::mem::replace(&mut self.ctx.in_generator, false);
            let was_async = std::mem::replace(&mut self.ctx.in_async, is_async);
            let was_block = std::mem::replace(&mut self.ctx.static_block, false);
            let was_top = std::mem::replace(&mut self.ctx.module_top, false);
            // The body is not part of the parameters it may stand in.
            let was_params = (self.ctx.in_gen_params, self.ctx.in_async_params);
            (self.ctx.in_gen_params, self.ctx.in_async_params) = (false, false);
            let e = self.assign(allow_in);
            (self.ctx.in_gen_params, self.ctx.in_async_params) = was_params;
            self.ctx.in_generator = was_gen;
            self.ctx.in_async = was_async;
            self.ctx.static_block = was_block;
            self.ctx.module_top = was_top;
            let e = e?;
            end = self.prev_end;
            self.meter.hold(cost::STMT)?;
            body = vec![Stmt::Return(Some(e))];
            strict = self.strict;
        }
        // Parameter names are checked against the arrow's own strictness, and duplicates are
        // an error in every mode.
        self.check_params(&params, strict, arrow_directive, true, start)?;
        let sp = params.split(&self.meter)?;
        Ok(Expr::Function(Rc::new(Function {
            name: None,
            params: sp.params,
            defaults: sp.defaults,
            rest: sp.rest,
            patterns: sp.patterns,
            rest_pattern: sp.rest_pattern,
            body,
            strict,
            arrow: true,
            generator: false,
            is_async,
            start: start as u32,
            end: end as u32,
        })))
    }

    // ---- expressions -------------------------------------------------------------

    fn expression(&mut self, allow_in: bool) -> R<Expr> {
        let first = self.assign(allow_in)?;
        if !self.is_punct(",") {
            return Ok(first);
        }
        let mut list = vec![first];
        while self.eat_punct(",")? {
            let e = self.assign(allow_in)?;
            self.push(&mut list, e, cost::EXPR)?;
        }
        Ok(Expr::Seq(list))
    }

    fn assign(&mut self, allow_in: bool) -> R<Expr> {
        self.assign_or_test(allow_in, &mut false)
    }

    /// An AssignmentExpression. With `test` set it may also be the test of a conditional, when a `?`
    /// follows; `test` then says whether it is.
    fn assign_or_test(&mut self, allow_in: bool, test: &mut bool) -> R<Expr> {
        self.enter(stack::ASSIGN)?;
        let before = self.cover_inits;
        let r = self.assign_inner(allow_in, test);
        self.leave(stack::ASSIGN);
        let e = r?;
        // A `{a = 1}` that did not become part of a pattern is a syntax error. A bare array or
        // object literal may still be converted by whatever contains it, unless it was parenthesized.
        if self.cover_inits > before {
            let open = matches!(e, Expr::Array(_) | Expr::Object(_)) && self.prev_end != self.last_paren_end;
            if !open {
                return Err(self.err(NOT_A_PATTERN));
            }
        }
        Ok(e)
    }

    fn assign_op(&self) -> Option<AssignOp> {
        let Tok::Punct(p) = &self.cur.tok else { return None };
        Some(match *p {
            "=" => AssignOp::Assign,
            "+=" => AssignOp::Op(BinaryOp::Add),
            "-=" => AssignOp::Op(BinaryOp::Sub),
            "*=" => AssignOp::Op(BinaryOp::Mul),
            "/=" => AssignOp::Op(BinaryOp::Div),
            "%=" => AssignOp::Op(BinaryOp::Rem),
            "**=" => AssignOp::Op(BinaryOp::Exp),
            "<<=" => AssignOp::Op(BinaryOp::Shl),
            ">>=" => AssignOp::Op(BinaryOp::Shr),
            ">>>=" => AssignOp::Op(BinaryOp::UShr),
            "&=" => AssignOp::Op(BinaryOp::BitAnd),
            "|=" => AssignOp::Op(BinaryOp::BitOr),
            "^=" => AssignOp::Op(BinaryOp::BitXor),
            "&&=" => AssignOp::Logical(LogicalOp::And),
            "||=" => AssignOp::Logical(LogicalOp::Or),
            "??=" => AssignOp::Logical(LogicalOp::Coalesce),
            _ => return None,
        })
    }

    /// Whether the token under the cursor can begin an AssignmentExpression, which decides whether
    /// `yield` has an operand.
    fn at_expression_start(&self) -> bool {
        match &self.cur.tok {
            Tok::Name { name, escaped } => *escaped || !matches!(name.as_str(), "in" | "instanceof"),
            Tok::Num { .. } | Tok::BigInt(_) | Tok::Str { .. } | Tok::Regex { .. } | Tok::Template => true,
            Tok::Punct(p) => matches!(
                *p,
                "(" | "[" | "{" | "+" | "-" | "!" | "~" | "++" | "--" | "/" | "/=" | "#" | "..."
            ),
            _ => false,
        }
    }

    /// `yield`, `yield expr`, and `yield* expr`, in a generator body.
    fn yield_expression(&mut self, allow_in: bool) -> R<Expr> {
        if self.ctx.in_gen_params {
            return Err(self.err("'yield' is not allowed in a generator's parameters"));
        }
        self.advance()?;
        if self.cur.nl_before {
            return Ok(Expr::Yield(None, false));
        }
        if self.is_punct("*") {
            self.advance()?;
            let e = self.assign(allow_in)?;
            return Ok(Expr::Yield(Some(Box::new(e)), true));
        }
        if self.at_expression_start() {
            let e = self.assign(allow_in)?;
            return Ok(Expr::Yield(Some(Box::new(e)), false));
        }
        Ok(Expr::Yield(None, false))
    }

    fn assign_inner(&mut self, allow_in: bool, test: &mut bool) -> R<Expr> {
        let may_be_test = std::mem::take(test);
        if self.is_word("yield") && (self.ctx.in_generator || self.ctx.in_gen_params) {
            return self.yield_expression(allow_in);
        }
        if self.is_word("yield") && self.strict {
            return Err(self.err("'yield' is reserved in strict code"));
        }
        if self.at_async_arrow()? {
            let start = self.cur.start;
            self.advance()?;
            return self.arrow_function(allow_in, Some(start));
        }
        if let Tok::Name { name, .. } = &self.cur.tok {
            if !KEYWORDS.contains(&name.as_str()) && matches!(self.peek()?.tok, Tok::Punct("=>")) {
                return self.arrow_function(allow_in, None);
            }
        }
        if self.at_arrow_params()? {
            return self.arrow_function(allow_in, None);
        }
        let start = self.cur.start;
        let (mut target, _) = self.binary(0, allow_in)?;
        if self.is_punct("?") {
            if may_be_test {
                *test = true;
                return Ok(target);
            }
            self.enter(stack::CONDITIONAL)?;
            let r = self.conditional(&mut target, allow_in);
            self.leave(stack::CONDITIONAL);
            r?;
        }
        if self.is_punct("=>") {
            return Err(self.err("unexpected '=>'"));
        }
        let Some(op) = self.assign_op() else { return Ok(target) };
        if matches!(target, Expr::Array(_) | Expr::Object(_))
            && op == AssignOp::Assign
            && self.prev_end != self.last_paren_end
        {
            let pat = self.cover_pattern(target)?;
            self.advance()?;
            let value = self.assign(allow_in)?;
            return Ok(Expr::AssignPattern(Box::new(pat), Box::new(value)));
        }
        self.check_target(&target, start, !matches!(op, AssignOp::Logical(_)))?;
        let paren = self.prev_end == self.last_paren_end;
        self.advance()?;
        let mut value = self.assign(allow_in)?;
        // `(f) = function () {}` does not name the function: a one-element sequence says so, and
        // stays with the value if this becomes the default of a pattern.
        let anonymous = match &value {
            Expr::Function(f) => f.name.is_none(),
            Expr::Class(c) => c.name.is_none(),
            _ => false,
        };
        if paren && anonymous && matches!(target, Expr::Ident(_)) {
            value = Expr::Seq(vec![value]);
        }
        Ok(Expr::Assign {
            op,
            target: Box::new(target),
            value: Box::new(value),
        })
    }

    /// Whether `e` can be assigned to. With `call`, a call can in sloppy code: old web pages have `f() = 1` in places that
    /// never run, so it is an error only when it does.
    fn check_target(&self, e: &Expr, at: usize, call: bool) -> R<()> {
        match e {
            Expr::Ident(n) => {
                if self.strict && (&**n == "eval" || &**n == "arguments") {
                    return Err(ParseError {
                        kind: ErrKind::Syntax,
                        msg: format!("cannot assign to '{n}' in strict code"),
                        pos: at,
                    });
                }
                Ok(())
            }
            Expr::Member(..) | Expr::Index(..) | Expr::SuperMember(_) | Expr::SuperIndex(_) => Ok(()),
            Expr::Call(..) if call && !self.strict => Ok(()),
            _ => Err(ParseError {
                kind: ErrKind::Syntax,
                msg: "invalid assignment target".into(),
                pos: at,
            }),
        }
    }

    /// The rest of a conditional, from the `?` after its test, `e`, which becomes the whole of it.
    #[inline(never)]
    fn conditional(&mut self, e: &mut Expr, allow_in: bool) -> R<()> {
        let mut arms = Vec::with_capacity(1);
        // An alternative that is a conditional itself goes on here: `a ? b : c ? d : e`.
        let mut more = true;
        while more {
            self.advance()?;
            let value = self.assign(true)?;
            self.expect_punct(":")?;
            arms.push((std::mem::replace(e, Expr::Null), value));
            *e = self.assign_or_test(allow_in, &mut more)?;
        }
        let other = std::mem::replace(e, Expr::Null);
        *e = Expr::Cond(arms, Box::new(other));
        Ok(())
    }

    fn binary_op(&self, allow_in: bool) -> Option<(u8, BinOrLogical)> {
        use BinOrLogical::{Bin, Log};
        match &self.cur.tok {
            Tok::Punct(p) => Some(match *p {
                "??" => (1, Log(LogicalOp::Coalesce)),
                "||" => (2, Log(LogicalOp::Or)),
                "&&" => (3, Log(LogicalOp::And)),
                "|" => (4, Bin(BinaryOp::BitOr)),
                "^" => (5, Bin(BinaryOp::BitXor)),
                "&" => (6, Bin(BinaryOp::BitAnd)),
                "==" => (7, Bin(BinaryOp::Eq)),
                "!=" => (7, Bin(BinaryOp::Ne)),
                "===" => (7, Bin(BinaryOp::StrictEq)),
                "!==" => (7, Bin(BinaryOp::StrictNe)),
                "<" => (8, Bin(BinaryOp::Lt)),
                ">" => (8, Bin(BinaryOp::Gt)),
                "<=" => (8, Bin(BinaryOp::Le)),
                ">=" => (8, Bin(BinaryOp::Ge)),
                "<<" => (9, Bin(BinaryOp::Shl)),
                ">>" => (9, Bin(BinaryOp::Shr)),
                ">>>" => (9, Bin(BinaryOp::UShr)),
                "+" => (10, Bin(BinaryOp::Add)),
                "-" => (10, Bin(BinaryOp::Sub)),
                "*" => (11, Bin(BinaryOp::Mul)),
                "/" => (11, Bin(BinaryOp::Div)),
                "%" => (11, Bin(BinaryOp::Rem)),
                "**" => (12, Bin(BinaryOp::Exp)),
                _ => return None,
            }),
            Tok::Name { name, escaped: false } => match name.as_str() {
                "instanceof" => Some((8, Bin(BinaryOp::Instanceof))),
                "in" if allow_in => Some((8, Bin(BinaryOp::In))),
                _ => None,
            },
            _ => None,
        }
    }

    /// Precedence climbing. The second result is the logical operator at the top
    /// of the returned tree when it was not parenthesized, so `??` cannot be
    /// mixed with `&&` and `||`.
    fn binary(&mut self, min: u8, allow_in: bool) -> R<(Expr, Option<LogicalOp>)> {
        self.enter(stack::BINARY)?;
        let r = self.binary_inner(min, allow_in);
        self.leave(stack::BINARY);
        r
    }

    fn binary_inner(&mut self, min: u8, allow_in: bool) -> R<(Expr, Option<LogicalOp>)> {
        // `#x in o`: a private name may only start a relational `in`.
        let mut private_left = false;
        let mut left = if self.is_punct("#") {
            let at = self.cur.start;
            let n = self.private_name()?;
            if !(allow_in && min < 8 && matches!(&self.cur.tok, Tok::Name { name, escaped: false } if name == "in")) {
                return Err(ParseError {
                    kind: ErrKind::Syntax,
                    msg: format!("unexpected private name {n}"),
                    pos: at,
                });
            }
            self.private_ref(&n, at)?;
            private_left = true;
            Expr::PrivKey(n)
        } else {
            self.unary()?
        };
        let mut left_unary = self.prev_end == self.last_unary_end;
        let mut left_logical: Option<LogicalOp> = None;
        while let Some((prec, op)) = self.binary_op(allow_in) {
            if prec <= min {
                break;
            }
            if prec == 12 && left_unary {
                return Err(self.err("an unparenthesized unary expression cannot be the base of '**'"));
            }
            self.advance()?;
            // `**` is right associative.
            let next_min = if prec == 12 { 11 } else { prec };
            let (right, right_logical) = self.binary(next_min, allow_in)?;
            left = match op {
                BinOrLogical::Log(l) => {
                    let mixes = |k: Option<LogicalOp>| {
                        matches!(
                            (l, k),
                            (LogicalOp::Coalesce, Some(LogicalOp::And | LogicalOp::Or))
                                | (LogicalOp::And | LogicalOp::Or, Some(LogicalOp::Coalesce))
                        )
                    };
                    if mixes(left_logical) || mixes(right_logical) {
                        return Err(self.err("'??' cannot be mixed with '&&' or '||' without parentheses"));
                    }
                    left_logical = Some(l);
                    Expr::Logical(l, Left::new(left), Box::new(right))
                }
                BinOrLogical::Bin(b) => {
                    left_logical = None;
                    if private_left {
                        private_left = false;
                        Expr::PrivIn(Box::new(left), Box::new(right))
                    } else {
                        Expr::Binary(b, Left::new(left), Box::new(right))
                    }
                }
            };
            left_unary = false;
        }
        Ok((left, left_logical))
    }

    fn unary(&mut self) -> R<Expr> {
        self.enter(stack::UNARY)?;
        let r = self.unary_inner();
        self.leave(stack::UNARY);
        r
    }

    fn unary_inner(&mut self) -> R<Expr> {
        let op = match &self.cur.tok {
            Tok::Punct("!") => Some(UnaryOp::Not),
            Tok::Punct("-") => Some(UnaryOp::Neg),
            Tok::Punct("+") => Some(UnaryOp::Plus),
            Tok::Punct("~") => Some(UnaryOp::BitNot),
            Tok::Name { name, escaped: false } => match name.as_str() {
                "typeof" => Some(UnaryOp::Typeof),
                "void" => Some(UnaryOp::Void),
                "delete" => Some(UnaryOp::Delete),
                _ => None,
            },
            _ => None,
        };
        if let Some(op) = op {
            self.advance()?;
            let operand = self.unary()?;
            if op == UnaryOp::Delete && self.strict && matches!(operand, Expr::Ident(_)) {
                return Err(self.err("'delete' of an identifier in strict code"));
            }
            let last = match &operand {
                Expr::OptChain(chain) => chain,
                other => other,
            };
            if op == UnaryOp::Delete && matches!(last, Expr::Index(_, k) if matches!(**k, Expr::PrivKey(_))) {
                return Err(self.err("private fields can not be deleted"));
            }
            self.last_unary_end = self.prev_end;
            return Ok(Expr::Unary(op, Box::new(operand)));
        }
        if self.is_punct("++") || self.is_punct("--") {
            let increment = self.is_punct("++");
            let at = self.cur.start;
            self.advance()?;
            let target = self.unary()?;
            self.check_target(&target, at, true)?;
            // An update expression may be the base of `**`; `last_unary_end` stays put.
            return Ok(Expr::Update {
                increment,
                prefix: true,
                target: Box::new(target),
            });
        }
        if self.is_word("await") {
            if self.ctx.in_async_params {
                return Err(self.err("'await' is not allowed in an async function's parameters"));
            }
            if self.ctx.in_async {
                self.has_await |= self.ctx.module_top;
                self.advance()?;
                let operand = self.unary()?;
                // `await x ** y` is an error like `-x ** y`: the base of `**` cannot be a unary
                // expression.
                self.last_unary_end = self.prev_end;
                return Ok(Expr::Await(Box::new(operand)));
            }
        }
        let start = self.cur.start;
        let e = self.lhs()?;
        if (self.is_punct("++") || self.is_punct("--")) && !self.cur.nl_before {
            let increment = self.is_punct("++");
            self.check_target(&e, start, true)?;
            self.advance()?;
            return Ok(Expr::Update {
                increment,
                prefix: false,
                target: Box::new(e),
            });
        }
        Ok(e)
    }

    fn arguments(&mut self) -> R<Vec<Expr>> {
        self.expect_punct("(")?;
        let mut args = Vec::new();
        while !self.is_punct(")") {
            if self.is_punct("...") {
                self.advance()?;
                let e = Expr::Spread(Box::new(self.assign(true)?));
                self.push(&mut args, e, cost::EXPR)?;
            } else {
                let e = self.assign(true)?;
                self.push(&mut args, e, cost::EXPR)?;
            }
            if !self.is_punct(")") {
                self.expect_punct(",")?;
            }
        }
        self.advance()?;
        Ok(args)
    }

    fn lhs(&mut self) -> R<Expr> {
        self.enter(stack::OPERAND)?;
        let r = self.lhs_inner();
        self.leave(stack::OPERAND);
        r
    }

    fn lhs_inner(&mut self) -> R<Expr> {
        let mut e = if self.is_word("new") {
            self.new_expression()?
        } else {
            self.primary()?
        };
        // Set once a `?.` has been read: the rest of the chain short-circuits with it, and a
        // tagged template may not continue it.
        let mut chain = false;
        loop {
            if self.is_punct(".") {
                self.advance()?;
                if self.is_punct("#") {
                    let at = self.cur.start;
                    let n = self.private_name()?;
                    self.private_ref(&n, at)?;
                    e = Expr::Index(Left::new(e), Box::new(Expr::PrivKey(n)));
                    continue;
                }
                let n = self.property_name()?;
                e = Expr::Member(Left::new(e), n);
            } else if self.is_punct("[") {
                self.advance()?;
                let index = self.expression(true)?;
                self.expect_punct("]")?;
                e = Expr::Index(Left::new(e), Box::new(index));
            } else if self.is_punct("(") {
                let args = self.arguments()?;
                e = Expr::Call(Left::new(e), args);
            } else if self.is_punct("?.") {
                self.advance()?;
                chain = true;
                let b = Left::new(Expr::OptBase(Left::new(e)));
                if self.is_punct("(") {
                    let args = self.arguments()?;
                    e = Expr::Call(b, args);
                } else if self.is_punct("[") {
                    self.advance()?;
                    let index = self.expression(true)?;
                    self.expect_punct("]")?;
                    e = Expr::Index(b, Box::new(index));
                } else if self.is_punct("#") {
                    let at = self.cur.start;
                    let n = self.private_name()?;
                    self.private_ref(&n, at)?;
                    e = Expr::Index(b, Box::new(Expr::PrivKey(n)));
                } else if matches!(self.cur.tok, Tok::Template) {
                    return Err(self.err("a template literal cannot follow '?.'"));
                } else {
                    let n = self.property_name()?;
                    e = Expr::Member(b, n);
                }
            } else if matches!(self.cur.tok, Tok::Template) {
                if chain {
                    return Err(self.err("a tagged template cannot be part of an optional chain"));
                }
                let (cooked, raw, exprs) = self.template_parts(true)?;
                e = Expr::Tagged {
                    tag: Left::new(e),
                    cooked,
                    raw,
                    exprs,
                };
            } else {
                break;
            }
        }
        if chain {
            e = Expr::OptChain(Box::new(e));
        }
        Ok(e)
    }

    /// `super(...)`, `super.name` or `super[expr]`.
    fn super_expr(&mut self) -> R<Expr> {
        self.advance()?;
        if self.is_punct("(") {
            if !self.ctx.super_call {
                return Err(self.err("'super' call is only valid in a derived class constructor"));
            }
            let args = self.arguments()?;
            return Ok(Expr::SuperCall(args));
        }
        let member = self.is_punct(".") || self.is_punct("[");
        if !member {
            return Err(self.err("'super' keyword unexpected here"));
        }
        if self.ctx.super_prop == 0 {
            return Err(self.err("'super' property access is only valid in a method"));
        }
        if self.eat_punct(".")? {
            if self.is_punct("#") {
                return Err(self.err("unexpected private name after 'super'"));
            }
            let n = self.property_name()?;
            Ok(Expr::SuperMember(n))
        } else {
            self.advance()?;
            let index = self.expression(true)?;
            self.expect_punct("]")?;
            Ok(Expr::SuperIndex(Box::new(index)))
        }
    }

    /// A class declaration or expression. All of it is strict mode code.
    fn class(&mut self, declaration: bool) -> R<Rc<Class>> {
        let start = self.cur.start;
        self.expect_word("class")?;
        let saved_strict = std::mem::replace(&mut self.strict, true);
        let r = self.class_rest(start, declaration);
        self.strict = saved_strict;
        r
    }

    fn class_rest(&mut self, start: usize, declaration: bool) -> R<Rc<Class>> {
        self.enter(stack::CLASS)?;
        let r = self.class_rest_inner(start, declaration);
        self.leave(stack::CLASS);
        r
    }

    fn class_rest_inner(&mut self, start: usize, declaration: bool) -> R<Rc<Class>> {
        let name = if matches!(&self.cur.tok, Tok::Name { name, .. } if name != "extends") {
            Some(self.binding_ident(true)?)
        } else if declaration {
            return Err(self.err("a class declaration needs a name"));
        } else {
            None
        };
        let heritage = if self.eat_word("extends")? {
            Some(self.lhs()?)
        } else {
            None
        };
        let derived = heritage.is_some();
        self.expect_punct("{")?;
        self.meter.hold(cost::CLASS)?;
        self.priv_scopes.push(PrivScope::default());
        let mut ctor: Option<Rc<Function>> = None;
        let mut members: Vec<ClassMember> = Vec::new();
        let mut init_body: Vec<Stmt> = Vec::new();
        let mut static_body: Vec<Stmt> = Vec::new();
        let mut field_keys: Vec<Name> = Vec::new();
        let mut privates: Vec<Name> = Vec::new();
        let mut priv_fns: Vec<Name> = Vec::new();
        let mut priv_methods: Vec<PrivMethod> = Vec::new();
        // The accessors among them, by name.
        let mut priv_accessors: NameMap<usize> = NameMap::new();
        while !self.is_punct("}") {
            if self.eat_punct(";")? {
                continue;
            }
            let member_start = self.cur.start;
            let mut is_static = false;
            if self.is_word("static") {
                let next = self.peek()?;
                if !matches!(
                    next.tok,
                    Tok::Punct("(") | Tok::Punct("=") | Tok::Punct(";") | Tok::Punct("}")
                ) {
                    if matches!(next.tok, Tok::Punct("{")) {
                        let block_start = self.cur.start;
                        self.advance()?;
                        self.advance()?;
                        // The body is a function of its own (its own `var` scope, `this` the class)
                        // that runs in place, in order with the static fields: an arrow called at once.
                        let saved = std::mem::replace(
                            &mut self.ctx,
                            FnCtx {
                                new_target: true,
                                super_prop: 2,
                                in_field: true,
                                static_block: true,
                                in_static_init: true,
                                ..FnCtx::default()
                            },
                        );
                        let saved_paren = self.last_paren_end;
                        self.enter(stack::STATIC_BLOCK)?;
                        let r = self.body(false);
                        self.leave(stack::STATIC_BLOCK);
                        self.last_paren_end = saved_paren;
                        self.ctx = saved;
                        let (stmts, _) = r?;
                        if !self.is_punct("}") {
                            return Err(self.err("expected '}'"));
                        }
                        let block_end = self.cur.end;
                        self.advance()?;
                        self.meter.hold(cost::FUNCTION)?;
                        let f = Rc::new(Function {
                            name: None,
                            params: Vec::new(),
                            defaults: Vec::new(),
                            rest: None,
                            patterns: Vec::new(),
                            rest_pattern: None,
                            body: stmts,
                            strict: true,
                            arrow: true,
                            generator: false,
                            is_async: false,
                            start: block_start as u32,
                            end: block_end as u32,
                        });
                        let call = Stmt::Expr(Expr::Call(Left::new(Expr::Function(f)), Vec::new()));
                        self.push(&mut static_body, call, cost::STMT)?;
                        continue;
                    }
                    self.advance()?;
                    is_static = true;
                }
            }
            let member_start = if is_static { self.cur.start } else { member_start };
            let mut generator = self.is_punct("*");
            if generator {
                self.advance()?;
            }
            let ends_name =
                |t: &Tok| matches!(t, Tok::Punct("(") | Tok::Punct("=") | Tok::Punct(";") | Tok::Punct("}"));
            let mut accessor = None;
            let mut is_async_method = false;
            if let (false, Tok::Name { name, escaped: false }) = (generator, &self.cur.tok) {
                if name == "get" || name == "set" || name == "async" {
                    let is_async = name == "async";
                    let is_get = name == "get";
                    let next = self.peek()?;
                    // `get *` is a field and, on the next line, a generator.
                    let field = next.nl_before && matches!(next.tok, Tok::Punct("*"));
                    if !ends_name(&next.tok) && !field {
                        if is_async {
                            if !next.nl_before {
                                is_async_method = true;
                            }
                        } else {
                            accessor = Some(is_get);
                        }
                    }
                }
            }
            if is_async_method {
                self.advance()?;
                if self.is_punct("*") {
                    self.advance()?;
                    generator = true;
                }
            }
            if accessor.is_some() {
                self.advance()?;
            }
            if self.is_punct("*") {
                return Err(self.err("unexpected '*' after an accessor keyword"));
            }
            let key_at = self.cur.start;
            let key = if self.is_punct("#") {
                let n = self.private_name()?;
                if &*n == "#constructor" {
                    return Err(ParseError {
                        kind: ErrKind::Syntax,
                        msg: "a class may not have a private member named '#constructor'".into(),
                        pos: key_at,
                    });
                }
                PropKey::Private(n)
            } else {
                // `stack::CLASS` covers it.
                self.prop_key(0)?
            };
            let key_name = match &key {
                PropKey::Name(n) => Some(n.to_string()),
                PropKey::Str(c) => Some(c.to_rust_string()),
                _ => None,
            };
            let is_ctor_name = !is_static && key_name.as_deref() == Some("constructor");
            if is_static && key_name.as_deref() == Some("prototype") {
                return Err(self.err("a static class member may not be named 'prototype'"));
            }
            if generator && (is_ctor_name || !self.is_punct("(")) {
                return Err(if is_ctor_name {
                    self.err("a class constructor may not be a generator")
                } else {
                    self.err("expected '(' after a generator method name")
                });
            }
            if is_async_method && !self.is_punct("(") {
                return Err(self.err("expected '(' after an async method name"));
            }
            if self.is_punct("(") || accessor.is_some() {
                let flags_call = is_ctor_name && accessor.is_none() && derived;
                self.class_fn = Some((true, flags_call));
                let f = match accessor {
                    Some(true) => self.function_rest(None, member_start, 0, 0, true, false)?,
                    Some(false) => self.function_rest(None, member_start, 1, 1, true, false)?,
                    None => {
                        if is_async_method && is_ctor_name {
                            return Err(self.err("a class constructor may not be async"));
                        }
                        self.next_async = is_async_method;
                        self.function_rest(None, member_start, 0, usize::MAX, true, generator)?
                    }
                };
                if is_ctor_name {
                    if accessor.is_some() {
                        return Err(self.err("a class constructor may not be an accessor"));
                    }
                    if ctor.is_some() {
                        return Err(self.err("a class may only have one constructor"));
                    }
                    ctor = Some(f);
                    continue;
                }
                let kind = match accessor {
                    Some(true) => MemberKind::Get(f),
                    Some(false) => MemberKind::Set(f),
                    None => MemberKind::Method(f),
                };
                let mut hidden_fn = None;
                if let PropKey::Private(pn) = &key {
                    let bits = match accessor {
                        Some(true) => PRIV_GET,
                        Some(false) => PRIV_SET,
                        None => PRIV_PLAIN,
                    };
                    if self.declare_private(pn, bits, is_static, key_at)? {
                        self.push(&mut privates, pn.clone(), cost::NAME)?;
                    }
                    let h: Name = format!("%pf{}", priv_fns.len()).as_str().into();
                    self.meter.hold(cost::HIDDEN)?;
                    self.push(&mut priv_fns, h.clone(), cost::NAME)?;
                    // Where this function is installed: a plain method on its own, and a getter
                    // and a setter of one name together.
                    self.meter.hold(cost::HIDDEN)?;
                    let next = priv_methods.len();
                    let slot = match accessor {
                        Some(_) => *priv_accessors.get_or_insert(pn.clone(), next),
                        None => next,
                    };
                    match (accessor, priv_methods.get_mut(slot)) {
                        (Some(is_get), Some(m)) => {
                            if is_get {
                                m.get = Some(h.clone());
                            } else {
                                m.set = Some(h.clone());
                            }
                        }
                        (is_get, _) => {
                            let m = PrivMethod {
                                name: pn.clone(),
                                is_static,
                                kind: if is_get.is_some() {
                                    PrivKind::Accessor
                                } else {
                                    PrivKind::Method
                                },
                                get: (is_get != Some(false)).then(|| h.clone()),
                                set: (is_get == Some(false)).then(|| h.clone()),
                            };
                            self.push(&mut priv_methods, m, cost::MEMBER)?;
                        }
                    }
                    hidden_fn = Some(h);
                }
                let m = ClassMember {
                    is_static,
                    key,
                    kind,
                    hidden_fn,
                };
                self.push(&mut members, m, cost::MEMBER)?;
                continue;
            }
            // A field.
            if key_name.as_deref() == Some("constructor") {
                return Err(self.err("a class field may not be named 'constructor'"));
            }
            if let PropKey::Private(pn) = &key {
                if self.declare_private(pn, PRIV_PLAIN, is_static, key_at)? {
                    self.push(&mut privates, pn.clone(), cost::NAME)?;
                }
            }
            let hidden = match &key {
                PropKey::Computed(_) => {
                    let n: Name = format!("%fk{}", field_keys.len()).as_str().into();
                    self.meter.hold(cost::HIDDEN)?;
                    self.push(&mut field_keys, n.clone(), cost::NAME)?;
                    Some(n)
                }
                _ => None,
            };
            let value = if self.eat_punct("=")? {
                let saved = std::mem::replace(
                    &mut self.ctx,
                    FnCtx {
                        in_function: true,
                        new_target: true,
                        super_prop: 2,
                        in_field: true,
                        ..FnCtx::default()
                    },
                );
                let v = self.assign(true);
                self.ctx = saved;
                Some(Box::new(v?))
            } else {
                None
            };
            // A field ends at a `;`, or where a line ends or the class does.
            if !self.eat_punct(";")? && !self.is_punct("}") && !self.cur.nl_before {
                return Err(self.err("expected ';' after a class field"));
            }
            let def = if let PropKey::Private(pn) = &key {
                Stmt::Expr(Expr::PrivDefine(PrivKind::Field, pn.clone(), value, None))
            } else {
                let key_expr = match (&key, &hidden) {
                    (_, Some(h)) => Expr::Ident(h.clone()),
                    (PropKey::Name(n), _) => Expr::Str(Chars::from_text(n)),
                    (PropKey::Str(c), _) => Expr::Str(c.clone()),
                    (PropKey::Num(f), _) => Expr::Num(*f),
                    (PropKey::Computed(_), None) => unreachable!("a computed key has a hidden name"),
                    (PropKey::Private(_), None) => unreachable!("a private key is handled above"),
                };
                Stmt::Expr(Expr::DefineField(Box::new(key_expr), value))
            };
            if is_static {
                self.push(&mut static_body, def, cost::STMT)?;
            } else {
                self.push(&mut init_body, def, cost::STMT)?;
            }
            let m = ClassMember {
                is_static,
                key,
                kind: MemberKind::Field(hidden),
                hidden_fn: None,
            };
            self.push(&mut members, m, cost::MEMBER)?;
        }
        let end = self.cur.end;
        self.advance()?;
        // Every private name used inside must be declared here or by an enclosing class.
        let scope = self.priv_scopes.pop().expect("this class's scope");
        self.meter.step(scope.refs.len() as u64)?;
        for (n, pos) in scope.refs {
            if scope.declared.contains_key(&n) {
                continue;
            }
            match self.priv_scopes.last_mut() {
                Some(outer) => self.meter.push(&mut outer.refs, (n, pos), PRIV_REF_BYTES)?,
                None if PrivateNames::declare(&self.outer_private, &n, &self.meter)? => {}
                None => {
                    return Err(ParseError {
                        kind: ErrKind::Syntax,
                        msg: format!("private name {n} is not defined"),
                        pos,
                    })
                }
            }
        }
        // Private methods and accessors are installed before the fields run.
        let (mut init_pre, mut static_pre): (Vec<Stmt>, Vec<Stmt>) = (Vec::new(), Vec::new());
        for m in priv_methods {
            let hole = |h: Option<Name>| h.map(|h| Box::new(Expr::Ident(h)));
            let def = Stmt::Expr(Expr::PrivDefine(m.kind, m.name, hole(m.get), hole(m.set)));
            self.meter.hold(cost::EXPR)?;
            self.push(
                if m.is_static { &mut static_pre } else { &mut init_pre },
                def,
                cost::STMT,
            )?;
        }
        for (pre, body) in [(&mut init_pre, &mut init_body), (&mut static_pre, &mut static_body)] {
            if pre.is_empty() {
                std::mem::swap(pre, body);
            } else {
                self.meter.hold((pre.len() + body.len()) as u64 * cost::STMT)?;
                pre.reserve_exact(body.len());
                pre.append(body);
            }
        }
        let (init_body, static_body) = (init_pre, static_pre);
        let (start32, end32) = (start as u32, end as u32);
        let blank = |body: Vec<Stmt>, rest: Option<Name>| {
            Rc::new(Function {
                name: None,
                params: Vec::new(),
                defaults: Vec::new(),
                rest,
                patterns: Vec::new(),
                rest_pattern: None,
                body,
                strict: true,
                arrow: false,
                generator: false,
                is_async: false,
                start: start32,
                end: end32,
            })
        };
        let ctor = match ctor {
            Some(mut f) => {
                if let Some(m) = Rc::get_mut(&mut f) {
                    m.start = start32;
                    m.end = end32;
                }
                f
            }
            None if derived => blank(
                vec![Stmt::Expr(Expr::SuperForward(Box::new(Expr::Ident("%args".into()))))],
                Some("%args".into()),
            ),
            None => blank(Vec::new(), None),
        };
        let init = (!init_body.is_empty()).then(|| blank(init_body, None));
        let static_init = (!static_body.is_empty()).then(|| blank(static_body, None));
        Ok(Rc::new(Class {
            name,
            heritage,
            ctor,
            members,
            init,
            static_init,
            field_keys,
            privates,
            priv_fns,
        }))
    }

    fn new_expression(&mut self) -> R<Expr> {
        self.enter(stack::NEW)?;
        let r = self.new_inner();
        self.leave(stack::NEW);
        r
    }

    fn new_inner(&mut self) -> R<Expr> {
        self.expect_word("new")?;
        if self.is_punct(".") {
            if !self.ctx.new_target {
                return Err(self.err("new.target outside a function"));
            }
            self.advance()?;
            if !matches!(&self.cur.tok, Tok::Name { name, escaped: false } if name == "target") {
                return Err(self.err("expected 'target' after 'new.'"));
            }
            self.advance()?;
            if self.ctx.in_static_init {
                return Ok(Expr::Unary(UnaryOp::Void, Box::new(Expr::Num(0.0))));
            }
            return Ok(Expr::NewTarget);
        }
        let mut callee = if self.is_word("new") {
            self.new_expression()?
        } else {
            self.primary()?
        };
        if matches!(callee, Expr::ImportCall(..)) && self.last_paren_end != self.prev_end {
            return Err(self.err("'import()' cannot be the callee of 'new'"));
        }
        loop {
            if self.is_punct(".") {
                self.advance()?;
                if self.is_punct("#") {
                    let at = self.cur.start;
                    let n = self.private_name()?;
                    self.private_ref(&n, at)?;
                    callee = Expr::Index(Left::new(callee), Box::new(Expr::PrivKey(n)));
                    continue;
                }
                let n = self.property_name()?;
                callee = Expr::Member(Left::new(callee), n);
            } else if self.is_punct("[") {
                self.advance()?;
                let index = self.expression(true)?;
                self.expect_punct("]")?;
                callee = Expr::Index(Left::new(callee), Box::new(index));
            } else if matches!(self.cur.tok, Tok::Template) {
                let (cooked, raw, exprs) = self.template_parts(true)?;
                callee = Expr::Tagged {
                    tag: Left::new(callee),
                    cooked,
                    raw,
                    exprs,
                };
            } else if self.is_punct("?.") {
                return Err(self.err("an optional chain cannot be the callee of 'new'"));
            } else {
                break;
            }
        }
        let args = if self.is_punct("(") {
            self.arguments()?
        } else {
            Vec::new()
        };
        Ok(Expr::New(Box::new(callee), args))
    }

    fn primary(&mut self) -> R<Expr> {
        self.enter(stack::PRIMARY)?;
        let r = self.primary_inner();
        self.leave(stack::PRIMARY);
        r
    }

    #[inline(never)]
    fn primary_inner(&mut self) -> R<Expr> {
        let t = self.cur.clone();
        match &t.tok {
            Tok::Num { value, legacy_octal } => {
                if *legacy_octal && self.strict {
                    return Err(self.err("octal literals are not allowed in strict code"));
                }
                self.advance()?;
                Ok(Expr::Num(*value))
            }
            Tok::BigInt(d) => {
                self.advance()?;
                Ok(Expr::BigInt(d.clone()))
            }
            Tok::Str { value, octal } => {
                if *octal && self.strict {
                    return Err(self.err("octal escape sequences are not allowed in strict code"));
                }
                self.advance()?;
                Ok(string_literal(value))
            }
            Tok::Template => self.template_literal(),
            Tok::Punct("/") | Tok::Punct("/=") => {
                let mut re = self.lex.regex_from(t.start)?;
                re.nl_before = t.nl_before;
                self.pay_token(&re)?;
                self.prev_end = t.end;
                let Tok::Regex { pattern, flags } = re.tok.clone() else {
                    return Err(self.err("bad regular expression"));
                };
                self.cur = self.read()?;
                self.prev_end = re.end;
                self.has_regex = true;
                Ok(Expr::Regex { pattern, flags })
            }
            Tok::Punct("(") => {
                self.advance()?;
                let e = match self.expression(true) {
                    Ok(e) if self.is_punct(")") => e,
                    other => {
                        return Err(other.err().unwrap_or_else(|| self.err("expected ')'")));
                    }
                };
                self.advance()?;
                self.last_paren_end = self.prev_end;
                // A parenthesized array or object literal is a value, never an assignment pattern:
                // a one-element sequence says so to `cover_pattern` and evaluates the same.
                Ok(match e {
                    Expr::Array(_) | Expr::Object(_) => Expr::Seq(vec![e]),
                    // `(a = 1)` at the end of an element is no target with a default either.
                    Expr::Assign { .. } | Expr::AssignPattern(..)
                        if matches!(self.cur.tok, Tok::Punct("," | "]" | "}")) =>
                    {
                        Expr::Seq(vec![e])
                    }
                    e => e,
                })
            }
            Tok::Punct("[") => self.array_literal(),
            Tok::Punct("{") => self.object_literal(),
            Tok::Name { name, escaped } => match name.as_str() {
                "this" if !escaped => {
                    self.advance()?;
                    Ok(Expr::This)
                }
                "null" if !escaped => {
                    self.advance()?;
                    Ok(Expr::Null)
                }
                "true" if !escaped => {
                    self.advance()?;
                    Ok(Expr::Bool(true))
                }
                "false" if !escaped => {
                    self.advance()?;
                    Ok(Expr::Bool(false))
                }
                "function" if !escaped => Ok(Expr::Function(self.function(false)?)),
                "async" if !escaped && self.async_function_follows()? => {
                    let start = self.cur.start;
                    self.advance()?;
                    Ok(Expr::Function(self.function_from(false, Some(start))?))
                }
                "super" if !escaped => self.super_expr(),
                "class" if !escaped => Ok(Expr::Class(self.class(false)?)),
                "import" if !escaped => self.import_expr(),
                _ => {
                    let n = self.identifier()?;
                    if self.ctx.in_field && &*n == "arguments" {
                        return Err(self.err("'arguments' is not allowed in a class field initializer"));
                    }
                    Ok(Expr::Ident(n))
                }
            },
            Tok::Punct("#") => Err(self.hash_error()),
            Tok::Eof => Err(self.err("unexpected end of input")),
            Tok::Punct(p) => Err(self.err(format!("unexpected token '{p}'"))),
            Tok::Regex { .. } => Err(self.err("unexpected regular expression")),
        }
    }

    fn array_literal(&mut self) -> R<Expr> {
        self.enter(stack::ARRAY)?;
        let r = self.array_literal_inner();
        self.leave(stack::ARRAY);
        r
    }

    fn array_literal_inner(&mut self) -> R<Expr> {
        self.advance()?;
        let mut items: Vec<Option<Expr>> = Vec::new();
        loop {
            if self.is_punct("]") {
                break;
            }
            if self.is_punct(",") {
                self.advance()?;
                self.push(&mut items, None, cost::EXPR)?;
                continue;
            }
            let spread = self.is_punct("...");
            if spread {
                self.advance()?;
                let e = Expr::Spread(Box::new(self.assign(true)?));
                self.push(&mut items, Some(e), cost::EXPR)?;
            } else {
                let e = self.assign(true)?;
                self.push(&mut items, Some(e), cost::EXPR)?;
            }
            if !self.is_punct("]") {
                self.expect_punct(",")?;
                if spread && self.is_punct("]") {
                    // `[...a,]` is a fine literal but never a pattern: a one-element sequence (the
                    // same value) tells `cover_pattern` so.
                    if let Some(Some(Expr::Spread(inner))) = items.last_mut() {
                        let e = std::mem::replace(&mut **inner, Expr::Null);
                        **inner = Expr::Seq(vec![e]);
                    }
                }
            }
        }
        self.advance()?;
        Ok(Expr::Array(items))
    }

    /// A property key. A computed one takes `cost` bytes of the native stack, on top of what holds it.
    fn prop_key(&mut self, cost: u32) -> R<PropKey> {
        match self.cur.tok.clone() {
            Tok::Name { name, .. } => {
                self.advance()?;
                Ok(PropKey::Name(name.into()))
            }
            Tok::Str { value, octal } => {
                if octal && self.strict {
                    return Err(self.err("octal escape sequences are not allowed in strict code"));
                }
                self.advance()?;
                Ok(PropKey::Str(Chars::from_vec(value)))
            }
            Tok::Num { value, legacy_octal } => {
                if legacy_octal && self.strict {
                    return Err(self.err("octal literals are not allowed in strict code"));
                }
                self.advance()?;
                Ok(PropKey::Num(value))
            }
            Tok::BigInt(d) => {
                // The property is named by the number's decimal text: `{0x10n: 1}` is `"16"`.
                let limbs = d.len() / 9 + 1;
                let work = bigint::text_ops(limbs) + bigint::print_ops(limbs, 10);
                self.meter.step(bigint::fuel_for(work))?;
                let name = bigint::Big::parse_literal(&d).map_or_else(|| d.clone(), |b| b.to_string_radix(10));
                self.advance()?;
                Ok(PropKey::Name(name.into()))
            }
            Tok::Punct("[") => {
                self.advance()?;
                self.enter(cost)?;
                let e = self.assign(true);
                self.leave(cost);
                let e = e?;
                if !self.is_punct("]") {
                    return Err(self.err("expected ']'"));
                }
                self.advance()?;
                Ok(PropKey::Computed(Box::new(e)))
            }
            _ => Err(self.err("expected a property name")),
        }
    }

    fn object_literal(&mut self) -> R<Expr> {
        self.enter(stack::OBJECT)?;
        let r = self.object_literal_inner();
        self.leave(stack::OBJECT);
        r
    }

    fn object_literal_inner(&mut self) -> R<Expr> {
        self.advance()?;
        let mut props: Vec<Prop> = Vec::new();
        let mut has_proto = false;
        while !self.is_punct("}") {
            if self.is_punct("...") {
                self.advance()?;
                let mut e = self.assign(true)?;
                if !self.is_punct("}") {
                    self.expect_punct(",")?;
                    if self.is_punct("}") {
                        // `{...a,}`: as above, never a pattern.
                        e = Expr::Seq(vec![e]);
                    }
                }
                self.push(&mut props, Prop::Spread(e), cost::PROP)?;
                continue;
            }
            let lit_start = self.cur.start;
            let mut generator = self.is_punct("*");
            if generator {
                self.advance()?;
            }
            let accessor = match &self.cur.tok {
                Tok::Name { name, escaped: false } if !generator && (name == "get" || name == "set") => {
                    let next = self.peek()?;
                    let continues = matches!(
                        next.tok,
                        Tok::Punct(":") | Tok::Punct("(") | Tok::Punct(",") | Tok::Punct("}") | Tok::Punct("=")
                    );
                    if continues {
                        None
                    } else {
                        Some(name == "get")
                    }
                }
                _ => None,
            };
            let mut is_async_method = false;
            if let (false, Tok::Name { name, escaped: false }) = (generator, &self.cur.tok) {
                if name == "async" {
                    let next = self.peek()?;
                    if !matches!(
                        next.tok,
                        Tok::Punct(":") | Tok::Punct("(") | Tok::Punct(",") | Tok::Punct("}") | Tok::Punct("=")
                    ) {
                        if next.nl_before {
                            return Err(self.err("a line break is not allowed after 'async'"));
                        }
                        is_async_method = true;
                    }
                }
            }
            if is_async_method {
                self.advance()?;
                if self.is_punct("*") {
                    self.advance()?;
                    generator = true;
                }
            }
            if let Some(is_get) = accessor {
                let start = self.cur.start;
                self.advance()?;
                let key = self.prop_key(stack::COMPUTED_KEY)?;
                let f = if is_get {
                    self.function_rest(None, start, 0, 0, true, false)?
                } else {
                    self.function_rest(None, start, 1, 1, true, false)?
                };
                let p = if is_get { Prop::Get(key, f) } else { Prop::Set(key, f) };
                self.push(&mut props, p, cost::PROP)?;
            } else {
                let key_tok = self.cur.clone();
                let key = self.prop_key(stack::COMPUTED_KEY)?;
                if is_async_method && !self.is_punct("(") {
                    return Err(self.err("expected '(' after an async method name"));
                }
                if self.is_punct(":") && !generator {
                    self.advance()?;
                    // Two `__proto__:` are an error in a literal and fine in a pattern, so this
                    // is settled like `{ a = 1 }`: by whether the literal becomes a pattern.
                    if is_proto_key(&key) {
                        if has_proto {
                            self.cover_inits += 1;
                        }
                        has_proto = true;
                    }
                    let value = self.assign(true)?;
                    self.push(&mut props, Prop::Init(key, value), cost::PROP)?;
                } else if self.is_punct("(") {
                    self.next_async = is_async_method;
                    let f = self.function_rest(None, lit_start, 0, usize::MAX, true, generator)?;
                    self.push(&mut props, Prop::Method(key, f), cost::PROP)?;
                } else if generator {
                    return Err(self.err("expected '(' after a generator method name"));
                } else if let (Tok::Name { name, escaped }, true) =
                    (&key_tok.tok, self.is_punct(",") || self.is_punct("}"))
                {
                    // `{ a }` is `{ a: a }`, and `a` must be a valid reference here.
                    if self.ctx.in_field && name == "arguments" {
                        return Err(self.err("'arguments' is not allowed in a class field initializer"));
                    }
                    if self.reserved(name) {
                        return Err(self.err(if *escaped {
                            format!("'{name}' is reserved and cannot be written with an escape")
                        } else {
                            format!("'{name}' is reserved")
                        }));
                    }
                    // Shorthand `__proto__` defines an ordinary property, as a computed key does.
                    let key = if is_proto_key(&key) {
                        PropKey::Computed(Box::new(Expr::Str(Chars::from_vec(name.encode_utf16().collect()))))
                    } else {
                        key
                    };
                    let p = Prop::Init(key, Expr::Ident(name.as_str().into()));
                    self.push(&mut props, p, cost::PROP)?;
                } else if let (Tok::Name { name, escaped }, true) = (&key_tok.tok, self.is_punct("=")) {
                    if self.reserved(name) {
                        return Err(self.err(if *escaped {
                            format!("'{name}' is reserved and cannot be written with an escape")
                        } else {
                            format!("'{name}' is reserved")
                        }));
                    }
                    self.advance()?;
                    let default = self.assign(true)?;
                    self.cover_inits += 1;
                    let p = Prop::ShorthandInit(name.as_str().into(), default);
                    self.push(&mut props, p, cost::PROP)?;
                } else {
                    return Err(self.err("expected a property value"));
                }
            }
            if !self.is_punct("}") {
                self.expect_punct(",")?;
            }
        }
        self.advance()?;
        Ok(Expr::Object(props))
    }
}

enum BinOrLogical {
    Bin(BinaryOp),
    Log(LogicalOp),
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::size_of;

    #[test]
    fn the_costs_of_the_parsers_own_lists_are_not_under_estimates() {
        assert!(size_of::<ParamItem>() as u64 <= PARAM_ITEM_BYTES);
        assert!(size_of::<(Name, usize)>() as u64 <= PRIV_REF_BYTES);
        assert!(size_of::<PrivMethod>() as u64 <= cost::MEMBER);
    }
}
