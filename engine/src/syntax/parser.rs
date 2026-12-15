//! Recursive-descent parser for ECMAScript 5 plus `let`/`const`, `**`, `??` and
//! the logical assignments. Constructs that belong to later milestones (classes,
//! arrow functions, generators, async, destructuring, spread, templates, ...) are
//! reported as *unsupported*, never mis-parsed.

use super::ast::*;
use super::lexer::{Lexer, Tok, Token};
use super::{ErrKind, ParseError};
use crate::chars::Chars;
use std::rc::Rc;

type R<T> = Result<T, ParseError>;

/// Native recursion: each level of nesting costs a few hundred bytes of stack.
const MAX_RECURSION: u32 = 1500;
/// Tree height: recursion plus the links of every left-leaning chain, so the
/// compiler and `Drop` never recurse deeper than this.
const MAX_HEIGHT: u32 = 6000;

const KEYWORDS: &[&str] = &[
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
    labels: Vec<Label>,
    pending_labels: usize,
    iteration: u32,
    switches: u32,
}

pub struct Parser {
    lex: Lexer,
    src: Rc<Vec<char>>,
    cur: Token,
    prev_end: usize,
    strict: bool,
    ctx: FnCtx,
    rec: u32,
    height: u32,
    has_regex: bool,
    last_paren_end: usize,
    last_unary_end: usize,
}

/// A parameter list as parsed: `(name, position, default)` items and an optional rest name.
#[derive(Default)]
struct ParamList {
    items: Vec<(Name, usize, Option<Expr>)>,
    rest: Option<(Name, usize)>,
}

impl ParamList {
    /// No defaults and no rest: the only kind in which a `"use strict"` directive is allowed.
    fn is_simple(&self) -> bool {
        self.rest.is_none() && self.items.iter().all(|(_, _, d)| d.is_none())
    }

    #[allow(clippy::type_complexity)]
    fn split(self) -> (Vec<Name>, Vec<Option<Expr>>, Option<Name>) {
        let mut names = Vec::new();
        let mut defaults = Vec::new();
        for (n, _, d) in self.items {
            names.push(n);
            defaults.push(d);
        }
        (names, defaults, self.rest.map(|(n, _)| n))
    }
}

/// Skip a whole template literal whose backtick the lexer is positioned at, substitutions
/// included. A template token does not advance the lexer by itself.
fn skip_template(lex: &mut Lexer) -> bool {
    let mut from = lex.pos + 1;
    loop {
        let chunk = match lex.template_chunk(from) {
            Ok(c) => c,
            Err(_) => return false,
        };
        if chunk.tail {
            return true;
        }
        let mut depth = 0u32;
        loop {
            let t = match lex.next_token() {
                Ok(t) => t,
                Err(_) => return false,
            };
            match t.tok {
                Tok::Eof => return false,
                Tok::Template => {
                    if !skip_template(lex) {
                        return false;
                    }
                }
                Tok::Punct("{") => depth += 1,
                Tok::Punct("}") => {
                    if depth == 0 {
                        from = t.end;
                        break;
                    }
                    depth -= 1;
                }
                _ => {}
            }
        }
    }
}

/// Whether the parenthesis whose first token is `first` closes and is followed by `=>`.
fn arrow_follows(mut lex: Lexer, first: Token) -> bool {
    let mut depth = 1u32;
    let mut tok = first;
    loop {
        match tok.tok {
            Tok::Eof => return false,
            Tok::Template => {
                if !skip_template(&mut lex) {
                    return false;
                }
            }
            Tok::Punct("(") | Tok::Punct("[") | Tok::Punct("{") => depth += 1,
            Tok::Punct(")") | Tok::Punct("]") | Tok::Punct("}") => {
                depth -= 1;
                if depth == 0 {
                    return matches!(
                        lex.next_token(),
                        Ok(Token {
                            tok: Tok::Punct("=>"),
                            ..
                        })
                    );
                }
            }
            _ => {}
        }
        tok = match lex.next_token() {
            Ok(t) => t,
            Err(_) => return false,
        };
    }
}

/// Parse a script. `strict` starts the program in strict mode (as eval code
/// called from strict code is).
pub fn parse_script(src: &str, strict: bool) -> R<Program> {
    let mut p = Parser::new(src, strict)?;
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

impl Parser {
    fn new(src: &str, strict: bool) -> R<Parser> {
        let mut lex = Lexer::new(src);
        let source = lex.source();
        let first = lex.next_token()?;
        Ok(Parser {
            lex,
            src: source,
            cur: first,
            prev_end: 0,
            strict,
            ctx: FnCtx::default(),
            rec: 0,
            has_regex: false,
            height: 0,
            last_paren_end: usize::MAX,
            last_unary_end: usize::MAX,
        })
    }

    // ---- plumbing --------------------------------------------------------

    fn err(&self, msg: impl Into<String>) -> ParseError {
        ParseError {
            kind: ErrKind::Syntax,
            msg: msg.into(),
            pos: self.cur.start,
        }
    }

    fn unsupported(&self, what: &str) -> ParseError {
        ParseError {
            kind: ErrKind::Unsupported,
            msg: what.into(),
            pos: self.cur.start,
        }
    }

    /// A `#` that starts a private name is a feature we do not have yet; any other
    /// `#` (a stray hashbang, `# 1`) is simply a syntax error.
    fn hash_error(&self) -> ParseError {
        let next = self.src.get(self.cur.end).copied();
        match next {
            Some(c) if crate::syntax::lexer::id_start(c) || c == '\\' => self.unsupported("private name"),
            _ => self.err("unexpected '#'"),
        }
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
        let next = self.lex.next_token()?;
        Ok(std::mem::replace(&mut self.cur, next))
    }

    fn peek(&self) -> R<Token> {
        let mut l = self.lex.clone();
        l.next_token()
    }

    fn enter(&mut self) -> R<()> {
        self.rec += 1;
        self.height += 1;
        if self.rec > MAX_RECURSION || self.height > MAX_HEIGHT {
            return Err(self.too_deep());
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.rec -= 1;
        self.height -= 1;
    }

    fn link(&mut self) -> R<()> {
        self.height += 1;
        if self.height > MAX_HEIGHT {
            return Err(self.too_deep());
        }
        Ok(())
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

    /// An identifier used as a binding or reference.
    fn identifier(&mut self) -> R<Name> {
        match self.cur.tok.clone() {
            Tok::Name { name, escaped } => {
                if is_reserved_word(&name, self.strict) {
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
            let stmt = self.statement_list_item()?;
            if let Some((start, end, octal)) = directive {
                if matches!(stmt, Stmt::Expr(Expr::Str(_))) {
                    octal_directive |= octal;
                    if end - start == 12 && self.text(start + 1, end - 1) == "use strict" {
                        self.strict = true;
                        if octal_directive {
                            return Err(self.err("octal escape sequence before 'use strict'"));
                        }
                    }
                } else {
                    prologue = false;
                }
            }
            out.push(stmt);
        }
        let strict = self.strict;
        self.strict = was_strict;
        Ok((out, strict))
    }

    // ---- statements -------------------------------------------------------------

    fn statement_list_item(&mut self) -> R<Stmt> {
        self.enter()?;
        let r = self.statement_list_item_inner();
        self.leave();
        r
    }

    fn statement_list_item_inner(&mut self) -> R<Stmt> {
        if self.is_word("function") {
            return Ok(Stmt::Function(self.function(true)?));
        }
        if self.is_word("class") {
            return Err(self.unsupported("class"));
        }
        if self.is_word("async") {
            let next = self.peek()?;
            if matches!(&next.tok, Tok::Name { name, .. } if name == "function") && !next.nl_before {
                return Err(self.unsupported("async function"));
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
        if self.is_word("import") || self.is_word("export") {
            let next = self.peek()?;
            let is_call = matches!(next.tok, Tok::Punct("(") | Tok::Punct("."));
            if !is_call || self.is_word("export") {
                return Err(self.unsupported("module syntax"));
            }
        }
        self.statement()
    }

    /// `let` starts a declaration when a binding follows it.
    fn at_let_declaration(&mut self) -> R<bool> {
        if !self.is_word("let") {
            return Ok(false);
        }
        let next = self.peek()?;
        Ok(match &next.tok {
            Tok::Name { name, .. } => {
                // `let in x` and `let instanceof x` use `let` as a name; a name on
                // the next line is only a declaration in strict code or if it is not
                // a keyword that continues an expression.
                !matches!(name.as_str(), "in" | "instanceof" | "of") || self.strict
            }
            Tok::Punct("[") | Tok::Punct("{") => true,
            _ => false,
        })
    }

    fn declarators(&mut self, kind: VarKind, allow_in: bool) -> R<Vec<Declarator>> {
        let mut out = Vec::new();
        loop {
            if self.is_punct("[") || self.is_punct("{") {
                return Err(self.unsupported("destructuring"));
            }
            let at = self.cur.start;
            let name = self.binding_name()?;
            if kind != VarKind::Var && &*name == "let" {
                return Err(ParseError {
                    kind: ErrKind::Syntax,
                    msg: "'let' cannot be a lexical binding name".into(),
                    pos: at,
                });
            }
            let init = if self.eat_punct("=")? {
                Some(self.assign(allow_in)?)
            } else {
                None
            };
            if init.is_none() && kind == VarKind::Const && allow_in {
                return Err(self.err("a const declaration needs an initializer"));
            }
            out.push(Declarator { name, init });
            if !self.eat_punct(",")? {
                break;
            }
        }
        Ok(out)
    }

    fn statement(&mut self) -> R<Stmt> {
        self.enter()?;
        let r = self.statement_inner();
        self.leave();
        r
    }

    fn sub_statement(&mut self) -> R<Stmt> {
        // A body position: no declarations (Annex B allows a function in `if`).
        if self.is_word("class") || self.is_word("const") {
            return Err(self.err("a declaration is not allowed here"));
        }
        if self.is_word("let") {
            let next = self.peek()?;
            if matches!(next.tok, Tok::Punct("[")) {
                return Err(self.err("a lexical declaration is not allowed here"));
            }
            if matches!(&next.tok, Tok::Name { .. }) && !next.nl_before {
                return Err(self.err("a lexical declaration is not allowed here"));
            }
        }
        if self.is_word("function") {
            return Err(self.err("a function declaration is not allowed here"));
        }
        self.statement()
    }

    fn if_body(&mut self) -> R<Stmt> {
        if self.is_word("function") && !self.strict {
            let f = self.function(true)?;
            return Ok(Stmt::Block(vec![Stmt::Function(f)]));
        }
        self.sub_statement()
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
                    self.advance()?;
                    self.expect_punct("(")?;
                    let test = self.expression(true)?;
                    self.expect_punct(")")?;
                    let then = Box::new(self.if_body()?);
                    let other = if self.eat_word("else")? {
                        Some(Box::new(self.if_body()?))
                    } else {
                        None
                    };
                    return Ok(Stmt::If(test, then, other));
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
            Stmt::Function(self.function(true)?)
        } else {
            self.sub_statement()?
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
            list.push(self.statement_list_item()?);
        }
        self.advance()?;
        self.ctx.pending_labels = saved_pending;
        Ok(list)
    }

    fn loop_body(&mut self) -> R<Stmt> {
        self.ctx.iteration += 1;
        let r = self.sub_statement();
        self.ctx.iteration -= 1;
        r
    }

    fn jump(&mut self, kind: &str) -> R<Stmt> {
        self.advance()?;
        let is_break = kind == "break";
        let mut label = None;
        if !self.cur.nl_before {
            if let Tok::Name { name, .. } = &self.cur.tok {
                if !KEYWORDS.contains(&name.as_str()) {
                    let l = self.identifier()?;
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
        self.advance()?;
        if self.is_word("await") {
            return Err(self.unsupported("for await"));
        }
        self.expect_punct("(")?;
        let mut init: Option<ForInit> = None;
        if self.is_punct(";") {
            // no init
        } else if self.is_word("var") || self.is_word("const") || self.at_let_declaration()? {
            let kind = if self.is_word("var") {
                VarKind::Var
            } else if self.is_word("const") {
                VarKind::Const
            } else {
                VarKind::Let
            };
            self.advance()?;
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
                let right = self.assign(true)?;
                self.expect_punct(")")?;
                let body = self.loop_body()?;
                return Ok(Stmt::ForOf {
                    left: ForTarget::Var(kind, d.name, None),
                    right,
                    body: Box::new(body),
                });
            }
            if self.is_word("in") {
                if decls.len() != 1 {
                    return Err(self.err("for-in allows one binding"));
                }
                let d = decls.remove(0);
                if d.init.is_some() && (self.strict || kind != VarKind::Var) {
                    return Err(self.err("a for-in binding cannot have an initializer here"));
                }
                self.advance()?;
                let right = self.expression(true)?;
                self.expect_punct(")")?;
                let body = self.loop_body()?;
                return Ok(Stmt::ForIn {
                    left: ForTarget::Var(kind, d.name, d.init.map(Box::new)),
                    right,
                    body: Box::new(body),
                });
            }
            if kind == VarKind::Const {
                for d in &decls {
                    if d.init.is_none() {
                        return Err(self.err("a const declaration needs an initializer"));
                    }
                }
            }
            init = Some(ForInit::Var(kind, decls));
        } else {
            let start_tok = self.cur.clone();
            let e = self.expression(false)?;
            if self.is_word("of") {
                self.check_target(&e, &start_tok)?;
                self.advance()?;
                let right = self.assign(true)?;
                self.expect_punct(")")?;
                let body = self.loop_body()?;
                return Ok(Stmt::ForOf {
                    left: ForTarget::Expr(e),
                    right,
                    body: Box::new(body),
                });
            }
            if self.is_word("in") {
                self.check_target(&e, &start_tok)?;
                self.advance()?;
                let right = self.expression(true)?;
                self.expect_punct(")")?;
                let body = self.loop_body()?;
                return Ok(Stmt::ForIn {
                    left: ForTarget::Expr(e),
                    right,
                    body: Box::new(body),
                });
            }
            init = Some(ForInit::Expr(e));
        }
        self.expect_punct(";")?;
        let test = if self.is_punct(";") {
            None
        } else {
            Some(self.expression(true)?)
        };
        self.expect_punct(";")?;
        let update = if self.is_punct(")") {
            None
        } else {
            Some(self.expression(true)?)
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
        self.advance()?;
        self.expect_punct("{")?;
        let block = self.block_rest()?;
        let mut catch = None;
        let mut finally = None;
        if self.eat_word("catch")? {
            let mut param = None;
            if self.eat_punct("(")? {
                if self.is_punct("[") || self.is_punct("{") {
                    return Err(self.unsupported("destructuring"));
                }
                param = Some(self.binding_name()?);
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
                body.push(self.statement_list_item()?);
            }
            cases.push(Case { test, body });
        }
        self.advance()?;
        self.ctx.switches -= 1;
        Ok(Stmt::Switch(disc, cases))
    }

    // ---- functions -------------------------------------------------------------

    fn function(&mut self, is_decl: bool) -> R<Rc<Function>> {
        let start = self.cur.start;
        self.expect_word("function")?;
        if self.is_punct("*") {
            return Err(self.unsupported("generator"));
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
        self.function_rest(name, start, 0, usize::MAX, false)
    }

    /// Parameters and body. `want_params` is `usize::MAX` for any count.
    fn function_rest(
        &mut self,
        name: Option<Name>,
        start: usize,
        min_params: usize,
        want_params: usize,
        method: bool,
    ) -> R<Rc<Function>> {
        self.expect_punct("(")?;
        let params = self.param_list()?;
        let strict_before = self.strict;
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
        let saved_ctx = std::mem::replace(
            &mut self.ctx,
            FnCtx {
                in_function: true,
                ..FnCtx::default()
            },
        );
        let saved_paren = self.last_paren_end;
        let (body, strict) = self.body(false)?;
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
        self.check_params(&params, strict, strict_before, method, start)?;
        let (params, defaults, rest) = params.split();
        Ok(Rc::new(Function {
            name,
            params,
            defaults,
            rest,
            body,
            strict,
            arrow: false,
            start: start as u32,
            end: end as u32,
        }))
    }

    /// The early errors on a parameter list, once the body (and so the function's own strictness)
    /// is known: reserved names, duplicates, and `"use strict"` over a non-simple list.
    fn check_params(&self, params: &ParamList, strict: bool, strict_before: bool, arrow: bool, start: usize) -> R<()> {
        let bad = |n: &str| is_reserved_word(n, strict) || (strict && (n == "eval" || n == "arguments"));
        let simple = params.is_simple();
        let all: Vec<&(Name, usize, Option<Expr>)> = params.items.iter().collect();
        for (i, (p, at, _)) in all.iter().enumerate() {
            if bad(p) {
                return Err(ParseError {
                    kind: ErrKind::Syntax,
                    msg: format!("'{p}' is not a valid parameter name here"),
                    pos: *at,
                });
            }
            let dup = all[..i].iter().any(|(q, _, _)| q == p) || params.rest.as_ref().is_some_and(|(r, _)| r == p);
            if dup && (strict || arrow || !simple) {
                return Err(ParseError {
                    kind: ErrKind::Syntax,
                    msg: format!("duplicate parameter '{p}'"),
                    pos: *at,
                });
            }
        }
        if let Some((r, at)) = &params.rest {
            if bad(r) {
                return Err(ParseError {
                    kind: ErrKind::Syntax,
                    msg: format!("'{r}' is not a valid parameter name here"),
                    pos: *at,
                });
            }
        }
        if !simple && strict && !strict_before {
            return Err(ParseError {
                kind: ErrKind::Syntax,
                msg: "a function with a non-simple parameter list cannot have a 'use strict' directive".into(),
                pos: start,
            });
        }
        Ok(())
    }

    /// Whether the token under the cursor is a `(` whose matching `)` is followed by `=>`.
    fn at_arrow_params(&self) -> bool {
        if !self.is_punct("(") {
            return false;
        }
        let mut lex = self.lex.clone();
        match lex.next_token() {
            Ok(first) => arrow_follows(lex, first),
            Err(_) => false,
        }
    }

    /// An untagged template literal. The lexer leaves the backtick unconsumed; the pieces between
    /// substitutions are scanned on demand, and each substitution is an ordinary expression.
    fn template_literal(&mut self) -> R<Expr> {
        let open = self.cur.start;
        let mut from = open + 1;
        let mut quasis: Vec<Chars> = Vec::new();
        let mut exprs: Vec<Expr> = Vec::new();
        loop {
            let chunk = self.lex.template_chunk(from)?;
            let Some(cooked) = chunk.cooked else {
                return Err(ParseError {
                    kind: ErrKind::Syntax,
                    msg: "invalid escape sequence in a template literal".into(),
                    pos: open,
                });
            };
            quasis.push(Chars::from_vec(cooked));
            if chunk.tail {
                break;
            }
            // The substitution: its first token comes from just after the `${`.
            self.prev_end = self.lex.pos;
            self.cur = self.lex.next_token()?;
            if self.is_punct("}") {
                return Err(self.err("an empty substitution in a template literal"));
            }
            self.enter()?;
            let e = self.expression(true);
            self.leave();
            let e = e?;
            if !self.is_punct("}") {
                return Err(self.err("expected '}' to end a template substitution"));
            }
            exprs.push(e);
            from = self.cur.end;
        }
        self.prev_end = self.lex.pos;
        self.cur = self.lex.next_token()?;
        Ok(Expr::Template { quasis, exprs })
    }

    /// A parameter list, from just after the `(` through the `)`: names, `= default` initializers,
    /// and a final `...rest`. Patterns stay unsupported.
    fn param_list(&mut self) -> R<ParamList> {
        let mut list = ParamList::default();
        while !self.is_punct(")") {
            if self.is_punct("...") {
                self.advance()?;
                if self.is_punct("[") || self.is_punct("{") {
                    return Err(self.unsupported("destructuring parameter"));
                }
                list.rest = Some(self.param_name()?);
                if self.is_punct("=") {
                    return Err(self.err("a rest parameter cannot have an initializer"));
                }
                if !self.is_punct(")") {
                    return Err(self.err("a rest parameter must be the last parameter"));
                }
                break;
            }
            if self.is_punct("[") || self.is_punct("{") {
                return Err(self.unsupported("destructuring parameter"));
            }
            let (name, at) = self.param_name()?;
            let default = if self.is_punct("=") {
                self.advance()?;
                self.enter()?;
                let e = self.assign(true);
                self.leave();
                Some(e?)
            } else {
                None
            };
            list.items.push((name, at, default));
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
                self.advance()?;
                Ok((Name::from(name), at))
            }
            _ => Err(self.err("expected a parameter name")),
        }
    }

    /// `x => body`, `(a, b) => body`, `() => { ... }`.
    fn arrow_function(&mut self, allow_in: bool) -> R<Expr> {
        let start = self.cur.start;
        let params = if self.is_punct("(") {
            self.advance()?;
            self.param_list()?
        } else {
            let (n, at) = self.param_name()?;
            ParamList {
                items: vec![(n, at, None)],
                rest: None,
            }
        };
        let strict_before = self.strict;
        if !self.is_punct("=>") || self.cur.nl_before {
            return Err(self.err("unexpected token before '=>'"));
        }
        self.advance()?;
        let (body, strict, end);
        if self.is_punct("{") {
            self.advance()?;
            let saved_ctx = std::mem::replace(
                &mut self.ctx,
                FnCtx {
                    in_function: true,
                    ..FnCtx::default()
                },
            );
            let saved_paren = self.last_paren_end;
            let (b, s) = self.body(false)?;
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
            let e = self.assign(allow_in)?;
            end = self.prev_end;
            body = vec![Stmt::Return(Some(e))];
            strict = self.strict;
        }
        // Parameter names are checked against the arrow's own strictness, and duplicates are
        // an error in every mode.
        self.check_params(&params, strict, strict_before, true, start)?;
        let (params, defaults, rest) = params.split();
        Ok(Expr::Function(Rc::new(Function {
            name: None,
            params,
            defaults,
            rest,
            body,
            strict,
            arrow: true,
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
        let base = self.height;
        let mut list = vec![first];
        while self.eat_punct(",")? {
            self.link()?;
            list.push(self.assign(allow_in)?);
        }
        self.height = base;
        Ok(Expr::Seq(list))
    }

    fn assign(&mut self, allow_in: bool) -> R<Expr> {
        self.enter()?;
        let r = self.assign_inner(allow_in);
        self.leave();
        r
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

    fn assign_inner(&mut self, allow_in: bool) -> R<Expr> {
        if self.is_word("yield") && self.strict {
            return Err(self.err("'yield' is reserved in strict code"));
        }
        if self.is_word("async") {
            let next = self.peek()?;
            if !next.nl_before
                && (matches!(&next.tok, Tok::Name { name, .. } if name == "function")
                    || matches!(&next.tok, Tok::Name { .. }))
            {
                return Err(self.unsupported("async function or arrow"));
            }
        }
        if let Tok::Name { name, .. } = &self.cur.tok {
            if !KEYWORDS.contains(&name.as_str()) && matches!(self.peek()?.tok, Tok::Punct("=>")) {
                return self.arrow_function(allow_in);
            }
        }
        if self.at_arrow_params() {
            return self.arrow_function(allow_in);
        }
        let start_tok = self.cur.clone();
        let target = self.conditional(allow_in)?;
        if self.is_punct("=>") {
            // `async (x) => ...` reads as a call to `async` up to here.
            if matches!(&start_tok.tok, Tok::Name { name, .. } if name == "async") {
                return Err(self.unsupported("async arrow function"));
            }
            return Err(self.err("unexpected '=>'"));
        }
        let Some(op) = self.assign_op() else { return Ok(target) };
        if matches!(target, Expr::Array(_) | Expr::Object(_))
            && op == AssignOp::Assign
            && self.prev_end != self.last_paren_end
        {
            return Err(self.unsupported("destructuring assignment"));
        }
        self.check_target(&target, &start_tok)?;
        self.advance()?;
        let value = self.assign(allow_in)?;
        Ok(Expr::Assign {
            op,
            target: Box::new(target),
            value: Box::new(value),
        })
    }

    fn check_target(&self, e: &Expr, at: &Token) -> R<()> {
        match e {
            Expr::Ident(n) => {
                if self.strict && (&**n == "eval" || &**n == "arguments") {
                    return Err(ParseError {
                        kind: ErrKind::Syntax,
                        msg: format!("cannot assign to '{n}' in strict code"),
                        pos: at.start,
                    });
                }
                Ok(())
            }
            Expr::Member(..) | Expr::Index(..) => Ok(()),
            _ => Err(ParseError {
                kind: ErrKind::Syntax,
                msg: "invalid assignment target".into(),
                pos: at.start,
            }),
        }
    }

    fn conditional(&mut self, allow_in: bool) -> R<Expr> {
        let (test, _) = self.binary(0, allow_in)?;
        if self.eat_punct("?")? {
            let a = self.assign(true)?;
            self.expect_punct(":")?;
            let b = self.assign(allow_in)?;
            return Ok(Expr::Cond(Box::new(test), Box::new(a), Box::new(b)));
        }
        Ok(test)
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
        self.enter()?;
        let base = self.height;
        let r = self.binary_inner(min, allow_in);
        self.height = base;
        self.leave();
        r
    }

    fn binary_inner(&mut self, min: u8, allow_in: bool) -> R<(Expr, Option<LogicalOp>)> {
        let mut left = self.unary()?;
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
            self.link()?;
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
                    Expr::Logical(l, Box::new(left), Box::new(right))
                }
                BinOrLogical::Bin(b) => {
                    left_logical = None;
                    Expr::Binary(b, Box::new(left), Box::new(right))
                }
            };
            left_unary = false;
        }
        Ok((left, left_logical))
    }

    fn unary(&mut self) -> R<Expr> {
        self.enter()?;
        let r = self.unary_inner();
        self.leave();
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
            self.last_unary_end = self.prev_end;
            return Ok(Expr::Unary(op, Box::new(operand)));
        }
        if self.is_punct("++") || self.is_punct("--") {
            let increment = self.is_punct("++");
            let at = self.cur.clone();
            self.advance()?;
            let target_tok = self.cur.clone();
            let target = self.unary()?;
            self.check_target(&target, &target_tok)
                .map_err(|e| ParseError { pos: at.start, ..e })?;
            // An update expression may be the base of `**`; `last_unary_end` stays put.
            return Ok(Expr::Update {
                increment,
                prefix: true,
                target: Box::new(target),
            });
        }
        if self.is_word("await") && false {
            return Err(self.unsupported("await"));
        }
        let start_tok = self.cur.clone();
        let e = self.lhs()?;
        if (self.is_punct("++") || self.is_punct("--")) && !self.cur.nl_before {
            let increment = self.is_punct("++");
            self.check_target(&e, &start_tok)?;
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
                args.push(Expr::Spread(Box::new(self.assign(true)?)));
            } else {
                args.push(self.assign(true)?);
            }
            if !self.is_punct(")") {
                self.expect_punct(",")?;
            }
        }
        self.advance()?;
        Ok(args)
    }

    fn lhs(&mut self) -> R<Expr> {
        let base = self.height;
        let mut e = if self.is_word("new") {
            self.new_expression()?
        } else {
            self.primary()?
        };
        loop {
            if self.is_punct(".") {
                self.advance()?;
                if self.is_punct("#") {
                    return Err(self.hash_error());
                }
                let n = self.property_name()?;
                self.link()?;
                e = Expr::Member(Box::new(e), n);
            } else if self.is_punct("[") {
                self.advance()?;
                let index = self.expression(true)?;
                self.expect_punct("]")?;
                self.link()?;
                e = Expr::Index(Box::new(e), Box::new(index));
            } else if self.is_punct("(") {
                let args = self.arguments()?;
                self.link()?;
                e = Expr::Call(Box::new(e), args);
            } else if self.is_punct("?.") {
                return Err(self.unsupported("optional chaining"));
            } else if matches!(self.cur.tok, Tok::Template) {
                // A tagged template. Not built yet, but a template that never ends is a syntax
                // error whatever it follows.
                let mut l = self.lex.clone();
                return Err(if skip_template(&mut l) {
                    self.unsupported("tagged template")
                } else {
                    self.err("unterminated template literal")
                });
            } else {
                break;
            }
        }
        self.height = base;
        Ok(e)
    }

    fn new_expression(&mut self) -> R<Expr> {
        self.enter()?;
        let r = self.new_inner();
        self.leave();
        r
    }

    fn new_inner(&mut self) -> R<Expr> {
        self.expect_word("new")?;
        if self.is_punct(".") {
            if !self.ctx.in_function {
                return Err(self.err("new.target outside a function"));
            }
            return Err(self.unsupported("new.target"));
        }
        let base = self.height;
        let mut callee = if self.is_word("new") {
            self.new_expression()?
        } else {
            self.primary()?
        };
        loop {
            if self.is_punct(".") {
                self.advance()?;
                let n = self.property_name()?;
                self.link()?;
                callee = Expr::Member(Box::new(callee), n);
            } else if self.is_punct("[") {
                self.advance()?;
                let index = self.expression(true)?;
                self.expect_punct("]")?;
                self.link()?;
                callee = Expr::Index(Box::new(callee), Box::new(index));
            } else {
                break;
            }
        }
        self.height = base;
        let args = if self.is_punct("(") {
            self.arguments()?
        } else {
            Vec::new()
        };
        Ok(Expr::New(Box::new(callee), args))
    }

    fn primary(&mut self) -> R<Expr> {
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
                Ok(Expr::Str(Chars::from_vec(value.clone())))
            }
            Tok::Template => self.template_literal(),
            Tok::Punct("/") | Tok::Punct("/=") => {
                let mut re = self.lex.regex_from(t.start)?;
                re.nl_before = t.nl_before;
                self.prev_end = t.end;
                let Tok::Regex { pattern, flags } = re.tok.clone() else {
                    return Err(self.err("bad regular expression"));
                };
                self.cur = self.lex.next_token()?;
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
                Ok(e)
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
                "class" if !escaped => Err(self.unsupported("class")),
                "super" if !escaped => Err(self.unsupported("super")),
                "import" if !escaped => Err(self.unsupported("import")),
                _ => Ok(Expr::Ident(self.identifier()?)),
            },
            Tok::Punct("#") => Err(self.hash_error()),
            Tok::Eof => Err(self.err("unexpected end of input")),
            Tok::Punct(p) => Err(self.err(format!("unexpected token '{p}'"))),
            Tok::Regex { .. } => Err(self.err("unexpected regular expression")),
        }
    }

    fn array_literal(&mut self) -> R<Expr> {
        self.advance()?;
        let mut items: Vec<Option<Expr>> = Vec::new();
        loop {
            if self.is_punct("]") {
                break;
            }
            if self.is_punct(",") {
                self.advance()?;
                self.link()?;
                items.push(None);
                continue;
            }
            self.link()?;
            if self.is_punct("...") {
                self.advance()?;
                items.push(Some(Expr::Spread(Box::new(self.assign(true)?))));
            } else {
                items.push(Some(self.assign(true)?));
            }
            if !self.is_punct("]") {
                self.expect_punct(",")?;
            }
        }
        self.advance()?;
        Ok(Expr::Array(items))
    }

    fn prop_key(&mut self) -> R<PropKey> {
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
                self.advance()?;
                Ok(PropKey::Name(d.into()))
            }
            Tok::Punct("[") => {
                self.advance()?;
                let e = self.assign(true)?;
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
        self.advance()?;
        let mut props: Vec<Prop> = Vec::new();
        while !self.is_punct("}") {
            self.link()?;
            if self.is_punct("*") || self.is_punct("...") {
                return Err(self.unsupported("generator method or spread property"));
            }
            let accessor = match &self.cur.tok {
                Tok::Name { name, escaped: false } if name == "get" || name == "set" => {
                    let next = self.peek()?;
                    let continues = matches!(
                        next.tok,
                        Tok::Punct(":") | Tok::Punct("(") | Tok::Punct(",") | Tok::Punct("}")
                    );
                    if continues {
                        None
                    } else {
                        Some(name == "get")
                    }
                }
                Tok::Name { name, escaped: false } if name == "async" => {
                    let next = self.peek()?;
                    if !matches!(
                        next.tok,
                        Tok::Punct(":") | Tok::Punct("(") | Tok::Punct(",") | Tok::Punct("}")
                    ) {
                        return Err(self.unsupported("async method"));
                    }
                    None
                }
                _ => None,
            };
            if let Some(is_get) = accessor {
                let start = self.cur.start;
                self.advance()?;
                let key = self.prop_key()?;
                let f = if is_get {
                    self.function_rest(None, start, 0, 0, true)?
                } else {
                    self.function_rest(None, start, 1, 1, true)?
                };
                props.push(if is_get { Prop::Get(key, f) } else { Prop::Set(key, f) });
            } else {
                let key_tok = self.cur.clone();
                let key = self.prop_key()?;
                if self.is_punct(":") {
                    self.advance()?;
                    let value = self.assign(true)?;
                    props.push(Prop::Init(key, value));
                } else if self.is_punct("(") {
                    let f = self.function_rest(None, key_tok.start, 0, usize::MAX, true)?;
                    props.push(Prop::Method(key, f));
                } else if let (Tok::Name { name, escaped }, true) =
                    (&key_tok.tok, self.is_punct(",") || self.is_punct("}"))
                {
                    // `{ a }` is `{ a: a }`, and `a` must be a valid reference here.
                    if is_reserved_word(name, self.strict) {
                        return Err(self.err(if *escaped {
                            format!("'{name}' is reserved and cannot be written with an escape")
                        } else {
                            format!("'{name}' is reserved")
                        }));
                    }
                    props.push(Prop::Init(key, Expr::Ident(name.as_str().into())));
                } else if matches!(key_tok.tok, Tok::Name { .. }) && self.is_punct("=") {
                    return Err(self.unsupported("shorthand property with an initializer"));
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
