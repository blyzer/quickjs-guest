//! Parser for the M0 evaluator: statements `var`, `if`, `while`, `throw`,
//! blocks and expression statements over numbers, strings, booleans, `null`,
//! object literals, member access, unary, binary, logical, conditional and
//! assignment expressions. Anything else is reported as *unsupported* rather
//! than guessed at, so the harnesses can tell "wrong" from "not yet".

use super::lex::{lex, Tok, Token};
use super::Fail;
use crate::atom::Atom;
use crate::budget::Trap;
use crate::chars::Chars;
use crate::heap::Heap;
use crate::num::number_to_string;

pub const MAX_PARSE_DEPTH: u32 = 200;
pub const MAX_EXPR_HEIGHT: u32 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
    Ne,
    StrictEq,
    StrictNe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Not,
    Neg,
    Plus,
}

pub enum Key {
    Name(Atom),
    Computed(Box<Expr>),
}

pub enum Expr {
    Num(f64),
    Str(Chars),
    Bool(bool),
    Null,
    Ident(Atom),
    Object(Vec<(Atom, Expr)>),
    Member {
        obj: Box<Expr>,
        key: Key,
        h: u32,
    },
    Unary(UnOp, Box<Expr>),
    Typeof(Box<Expr>),
    Binary {
        op: BinOp,
        l: Box<Expr>,
        r: Box<Expr>,
        h: u32,
    },
    Logical {
        and: bool,
        l: Box<Expr>,
        r: Box<Expr>,
        h: u32,
    },
    Cond(Box<Expr>, Box<Expr>, Box<Expr>),
    Assign {
        target: Box<Expr>,
        value: Box<Expr>,
    },
    Seq(Vec<Expr>),
}

pub enum Stmt {
    Empty,
    Var(Vec<(Atom, Option<Expr>)>),
    Expr(Expr),
    If(Expr, Box<Stmt>, Option<Box<Stmt>>),
    While(Expr, Box<Stmt>),
    Block(Vec<Stmt>),
    Throw(Expr),
}

pub struct Program {
    pub body: Vec<Stmt>,
    /// Names declared by `var`, in first-seen order, for hoisting.
    pub vars: Vec<Atom>,
    pub strict: bool,
}

fn height(e: &Expr) -> u32 {
    match e {
        Expr::Member { h, .. } | Expr::Binary { h, .. } | Expr::Logical { h, .. } => *h,
        _ => 1,
    }
}

const RESERVED: &[&str] = &[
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

/// Words that begin constructs this evaluator does not implement.
const UNSUPPORTED_WORDS: &[&str] = &[
    "class",
    "const",
    "continue",
    "break",
    "debugger",
    "delete",
    "do",
    "for",
    "function",
    "import",
    "export",
    "new",
    "return",
    "super",
    "switch",
    "this",
    "try",
    "void",
    "with",
    "let",
    "yield",
    "await",
    "async",
    "in",
    "instanceof",
    "catch",
    "finally",
    "case",
    "default",
    "extends",
    "enum",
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

struct Parser<'h> {
    toks: Vec<Token>,
    i: usize,
    heap: &'h mut Heap,
    depth: u32,
    vars: Vec<Atom>,
    strict: bool,
    a_eval: Atom,
    a_arguments: Atom,
}

pub fn parse(src: &str, heap: &mut Heap) -> Result<Program, Fail> {
    let toks = lex(src)?;
    let a_eval = heap.intern_permanent("eval")?;
    let a_arguments = heap.intern_permanent("arguments")?;
    let mut p = Parser {
        toks,
        i: 0,
        heap,
        depth: 0,
        vars: Vec::new(),
        strict: false,
        a_eval,
        a_arguments,
    };
    let mut body = Vec::new();
    let mut prologue = true;
    while !matches!(p.peek().tok, Tok::Eof) {
        if prologue {
            // A directive is a string-literal statement; with ASI the next
            // token may start a new line.
            let ends = match p.toks.get(p.i + 1) {
                Some(t) => match &t.tok {
                    Tok::Punct(";") | Tok::Eof => true,
                    Tok::Ident(_) | Tok::Str(_) => t.nl_before,
                    Tok::Punct("}") => true,
                    _ => false,
                },
                None => true,
            };
            match &p.peek().tok {
                Tok::Str(u) if ends => {
                    if String::from_utf16_lossy(u) == "use strict" {
                        p.strict = true;
                    }
                }
                _ => prologue = false,
            }
        }
        body.push(p.statement()?);
    }
    Ok(Program {
        body,
        vars: p.vars,
        strict: p.strict,
    })
}

impl<'h> Parser<'h> {
    fn peek(&self) -> &Token {
        &self.toks[self.i.min(self.toks.len() - 1)]
    }

    fn bump(&mut self) -> Token {
        let t = self.peek().clone();
        if self.i < self.toks.len() - 1 {
            self.i += 1;
        }
        t
    }

    fn is_punct(&self, p: &str) -> bool {
        matches!(&self.peek().tok, Tok::Punct(q) if *q == p)
    }

    fn eat_punct(&mut self, p: &str) -> bool {
        if self.is_punct(p) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect_punct(&mut self, p: &str) -> Result<(), Fail> {
        if self.eat_punct(p) {
            Ok(())
        } else {
            Err(Fail::syntax(format!("expected '{p}' at {}", self.peek().pos)))
        }
    }

    fn is_word(&self, w: &str) -> bool {
        matches!(&self.peek().tok, Tok::Ident(x) if x == w)
    }

    fn enter(&mut self) -> Result<(), Fail> {
        self.depth += 1;
        if self.depth > MAX_PARSE_DEPTH {
            return Err(Fail::Trap(Trap::TooDeep));
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    fn atom(&mut self, name: &str) -> Result<Atom, Fail> {
        Ok(self.heap.intern_permanent(name)?)
    }

    fn semicolon(&mut self) -> Result<(), Fail> {
        if self.eat_punct(";") {
            return Ok(());
        }
        let t = self.peek();
        if t.nl_before || matches!(t.tok, Tok::Eof) || self.is_punct("}") {
            return Ok(());
        }
        Err(Fail::syntax(format!("unexpected token at {}", t.pos)))
    }

    fn statement(&mut self) -> Result<Stmt, Fail> {
        self.enter()?;
        let r = self.statement_inner();
        self.leave();
        r
    }

    fn statement_inner(&mut self) -> Result<Stmt, Fail> {
        if self.eat_punct(";") {
            return Ok(Stmt::Empty);
        }
        if self.eat_punct("{") {
            let mut list = Vec::new();
            while !self.is_punct("}") {
                if matches!(self.peek().tok, Tok::Eof) {
                    return Err(Fail::syntax("unterminated block"));
                }
                list.push(self.statement()?);
            }
            self.bump();
            return Ok(Stmt::Block(list));
        }
        if let Tok::Ident(w) = self.peek().tok.clone() {
            match w.as_str() {
                "var" => {
                    self.bump();
                    let mut decls = Vec::new();
                    loop {
                        let name = match self.bump().tok {
                            Tok::Ident(n)
                                if self.strict
                                    && (STRICT_RESERVED.contains(&n.as_str()) || n == "eval" || n == "arguments") =>
                            {
                                return Err(Fail::syntax(format!("'{n}' cannot be a variable name in strict code")))
                            }
                            Tok::Ident(n) if !RESERVED.contains(&n.as_str()) => n,
                            Tok::Ident(n)
                                if UNSUPPORTED_WORDS.contains(&n.as_str()) && !RESERVED.contains(&n.as_str()) =>
                            {
                                return Err(Fail::unsupported(n))
                            }
                            Tok::Punct("{") | Tok::Punct("[") => return Err(Fail::unsupported("destructuring")),
                            _ => return Err(Fail::syntax("expected a variable name")),
                        };
                        let atom = self.atom(&name)?;
                        if !self.vars.contains(&atom) {
                            self.vars.push(atom);
                        }
                        let init = if self.eat_punct("=") {
                            Some(self.assignment()?)
                        } else {
                            None
                        };
                        decls.push((atom, init));
                        if !self.eat_punct(",") {
                            break;
                        }
                    }
                    self.semicolon()?;
                    return Ok(Stmt::Var(decls));
                }
                "if" => {
                    self.bump();
                    self.expect_punct("(")?;
                    let c = self.expression()?;
                    self.expect_punct(")")?;
                    let t = Box::new(self.statement()?);
                    let e = if self.is_word("else") {
                        self.bump();
                        Some(Box::new(self.statement()?))
                    } else {
                        None
                    };
                    return Ok(Stmt::If(c, t, e));
                }
                "while" => {
                    self.bump();
                    self.expect_punct("(")?;
                    let c = self.expression()?;
                    self.expect_punct(")")?;
                    let body = Box::new(self.statement()?);
                    return Ok(Stmt::While(c, body));
                }
                "throw" => {
                    self.bump();
                    if self.peek().nl_before {
                        return Err(Fail::syntax("illegal newline after throw"));
                    }
                    let e = self.expression()?;
                    self.semicolon()?;
                    return Ok(Stmt::Throw(e));
                }
                "else" => return Err(Fail::syntax("unexpected 'else'")),
                _ => {}
            }
            if matches!(self.toks.get(self.i + 1).map(|t| &t.tok), Some(Tok::Punct(":")))
                && !RESERVED.contains(&w.as_str())
                && !UNSUPPORTED_WORDS.contains(&w.as_str())
            {
                return Err(Fail::unsupported("labelled statement"));
            }
        }
        let e = self.expression()?;
        self.semicolon()?;
        Ok(Stmt::Expr(e))
    }

    fn expression(&mut self) -> Result<Expr, Fail> {
        let first = self.assignment()?;
        if !self.is_punct(",") {
            return Ok(first);
        }
        let mut list = vec![first];
        while self.eat_punct(",") {
            list.push(self.assignment()?);
        }
        Ok(Expr::Seq(list))
    }

    fn assignment(&mut self) -> Result<Expr, Fail> {
        self.enter()?;
        let r = self.assignment_inner();
        self.leave();
        r
    }

    fn assignment_inner(&mut self) -> Result<Expr, Fail> {
        let lhs = self.conditional()?;
        if let Tok::Punct(p) = self.peek().tok {
            match p {
                "=" => {
                    if !matches!(lhs, Expr::Ident(_) | Expr::Member { .. }) {
                        return Err(Fail::syntax("invalid assignment target"));
                    }
                    if let Expr::Ident(a) = &lhs {
                        if self.strict && (*a == self.a_eval || *a == self.a_arguments) {
                            return Err(Fail::syntax("cannot assign to eval or arguments in strict code"));
                        }
                    }
                    self.bump();
                    let value = self.assignment()?;
                    return Ok(Expr::Assign {
                        target: Box::new(lhs),
                        value: Box::new(value),
                    });
                }
                "+=" | "-=" | "*=" | "/=" | "%=" | "**=" | "<<=" | ">>=" | ">>>=" | "&=" | "|=" | "^=" | "&&="
                | "||=" | "??=" => return Err(Fail::unsupported("compound assignment")),
                "=>" => return Err(Fail::unsupported("arrow function")),
                _ => {}
            }
        }
        Ok(lhs)
    }

    fn conditional(&mut self) -> Result<Expr, Fail> {
        let test = self.binary(0)?;
        if self.eat_punct("?") {
            let a = self.assignment()?;
            self.expect_punct(":")?;
            let b = self.assignment()?;
            return Ok(Expr::Cond(Box::new(test), Box::new(a), Box::new(b)));
        }
        Ok(test)
    }

    fn binary_op(&self) -> Result<Option<(u8, &'static str)>, Fail> {
        match &self.peek().tok {
            Tok::Punct(p) => Ok(match *p {
                "||" => Some((1, "||")),
                "&&" => Some((2, "&&")),
                "==" => Some((3, "==")),
                "!=" => Some((3, "!=")),
                "===" => Some((3, "===")),
                "!==" => Some((3, "!==")),
                "<" => Some((4, "<")),
                ">" => Some((4, ">")),
                "<=" => Some((4, "<=")),
                ">=" => Some((4, ">=")),
                "+" => Some((5, "+")),
                "-" => Some((5, "-")),
                "*" => Some((6, "*")),
                "/" => Some((6, "/")),
                "%" => Some((6, "%")),
                "??" | "|" | "^" | "&" | "<<" | ">>" | ">>>" | "**" | "?." => {
                    return Err(Fail::unsupported(format!("operator {p}")))
                }
                _ => None,
            }),
            Tok::Ident(w) if w == "in" || w == "instanceof" => Err(Fail::unsupported(format!("operator {w}"))),
            _ => Ok(None),
        }
    }

    fn binary(&mut self, min: u8) -> Result<Expr, Fail> {
        let mut left = self.unary()?;
        while let Some((prec, op)) = self.binary_op()? {
            if prec <= min {
                break;
            }
            self.bump();
            let right = self.binary(prec)?;
            let h = 1 + height(&left).max(height(&right));
            if h > MAX_EXPR_HEIGHT {
                return Err(Fail::Trap(Trap::TooDeep));
            }
            left = match op {
                "||" => Expr::Logical {
                    and: false,
                    l: Box::new(left),
                    r: Box::new(right),
                    h,
                },
                "&&" => Expr::Logical {
                    and: true,
                    l: Box::new(left),
                    r: Box::new(right),
                    h,
                },
                _ => {
                    let op = match op {
                        "+" => BinOp::Add,
                        "-" => BinOp::Sub,
                        "*" => BinOp::Mul,
                        "/" => BinOp::Div,
                        "%" => BinOp::Rem,
                        "<" => BinOp::Lt,
                        ">" => BinOp::Gt,
                        "<=" => BinOp::Le,
                        ">=" => BinOp::Ge,
                        "==" => BinOp::Eq,
                        "!=" => BinOp::Ne,
                        "===" => BinOp::StrictEq,
                        _ => BinOp::StrictNe,
                    };
                    Expr::Binary {
                        op,
                        l: Box::new(left),
                        r: Box::new(right),
                        h,
                    }
                }
            };
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, Fail> {
        self.enter()?;
        let r = self.unary_inner();
        self.leave();
        r
    }

    fn unary_inner(&mut self) -> Result<Expr, Fail> {
        match self.peek().tok.clone() {
            Tok::Punct("!") => {
                self.bump();
                Ok(Expr::Unary(UnOp::Not, Box::new(self.unary()?)))
            }
            Tok::Punct("-") => {
                self.bump();
                Ok(Expr::Unary(UnOp::Neg, Box::new(self.unary()?)))
            }
            Tok::Punct("+") => {
                self.bump();
                Ok(Expr::Unary(UnOp::Plus, Box::new(self.unary()?)))
            }
            Tok::Punct("~") | Tok::Punct("++") | Tok::Punct("--") => Err(Fail::unsupported("unary operator")),
            Tok::Ident(w) if w == "typeof" => {
                self.bump();
                Ok(Expr::Typeof(Box::new(self.unary()?)))
            }
            _ => self.postfix(),
        }
    }

    fn postfix(&mut self) -> Result<Expr, Fail> {
        let mut e = self.primary()?;
        loop {
            if self.is_punct(".") {
                self.bump();
                match self.bump().tok {
                    Tok::Ident(name) => {
                        let a = self.atom(&name)?;
                        let h = 1 + height(&e);
                        if h > MAX_EXPR_HEIGHT {
                            return Err(Fail::Trap(Trap::TooDeep));
                        }
                        e = Expr::Member {
                            obj: Box::new(e),
                            key: Key::Name(a),
                            h,
                        };
                    }
                    _ => return Err(Fail::syntax("expected a property name after '.'")),
                }
            } else if self.is_punct("[") {
                self.bump();
                let k = self.expression()?;
                self.expect_punct("]")?;
                let h = 1 + height(&e).max(height(&k));
                if h > MAX_EXPR_HEIGHT {
                    return Err(Fail::Trap(Trap::TooDeep));
                }
                e = Expr::Member {
                    obj: Box::new(e),
                    key: Key::Computed(Box::new(k)),
                    h,
                };
            } else if self.is_punct("(") {
                return Err(Fail::unsupported("call"));
            } else if self.is_punct("?.") {
                return Err(Fail::unsupported("optional chaining"));
            } else if (self.is_punct("++") || self.is_punct("--")) && !self.peek().nl_before {
                return Err(Fail::unsupported("postfix update"));
            } else {
                break;
            }
        }
        Ok(e)
    }

    fn primary(&mut self) -> Result<Expr, Fail> {
        let t = self.bump();
        match t.tok {
            Tok::Num(n) => Ok(Expr::Num(n)),
            Tok::Str(u) => Ok(Expr::Str(Chars::from_vec(u))),
            Tok::Ident(w) => match w.as_str() {
                "true" => Ok(Expr::Bool(true)),
                "false" => Ok(Expr::Bool(false)),
                "null" => Ok(Expr::Null),
                _ if self.strict && STRICT_RESERVED.contains(&w.as_str()) => {
                    Err(Fail::syntax(format!("'{w}' is reserved in strict code")))
                }
                _ if UNSUPPORTED_WORDS.contains(&w.as_str()) => Err(Fail::unsupported(w)),
                _ if RESERVED.contains(&w.as_str()) => Err(Fail::syntax(format!("unexpected reserved word '{w}'"))),
                _ => Ok(Expr::Ident(self.atom(&w)?)),
            },
            Tok::Punct("(") => {
                let e = self.expression()?;
                self.expect_punct(")")?;
                Ok(e)
            }
            Tok::Punct("{") => self.object_literal(),
            Tok::Punct("[") => Err(Fail::unsupported("array literal")),
            Tok::Eof => Err(Fail::syntax("unexpected end of input")),
            Tok::Punct(p) => Err(Fail::syntax(format!("unexpected token '{p}'"))),
        }
    }

    fn object_literal(&mut self) -> Result<Expr, Fail> {
        let mut props: Vec<(Atom, Expr)> = Vec::new();
        loop {
            if self.eat_punct("}") {
                break;
            }
            let key = match self.bump().tok {
                Tok::Ident(n) => {
                    if (n == "get" || n == "set" || n == "async") && !matches!(self.peek().tok, Tok::Punct(":")) {
                        return Err(Fail::unsupported("accessor or method"));
                    }
                    n
                }
                Tok::Str(u) => {
                    String::from_utf16(&u).map_err(|_| Fail::unsupported("lone surrogate in a property key"))?
                }
                Tok::Num(n) => number_to_string(n),
                Tok::Punct("[") => return Err(Fail::unsupported("computed property name")),
                Tok::Punct("...") => return Err(Fail::unsupported("spread")),
                _ => return Err(Fail::syntax("expected a property name")),
            };
            if key == "__proto__" {
                return Err(Fail::unsupported("__proto__ in an object literal"));
            }
            if !self.is_punct(":") {
                return Err(if self.is_punct("(") || self.is_punct(",") || self.is_punct("}") {
                    Fail::unsupported("shorthand property or method")
                } else {
                    Fail::syntax("expected ':' after a property name")
                });
            }
            self.bump();
            let value = self.assignment()?;
            let atom = self.atom(&key)?;
            props.push((atom, value));
            if !self.eat_punct(",") {
                self.expect_punct("}")?;
                break;
            }
        }
        Ok(Expr::Object(props))
    }
}
