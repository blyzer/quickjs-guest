//! Parser for the statement subset. The keywords in
//! [`Parser::unsupported_word`] and every program that opens with a `"use
//! strict"` directive are `Unsupported`, so QuickJS handles them. Member
//! access, calls, loose equality, `this` inside functions, and object literals
//! with data, shorthand, computed, method, getter and setter properties run
//! here.

use super::token::{LexFail, Lexer, Tok};
use super::value::Kind;
use super::Fail;

#[derive(Clone)]
pub enum Stmt {
    Var {
        name: String,
        kind: Kind,
        init: Option<Expr>,
    },
    Expr(Expr),
    Block(Vec<Stmt>),
    If {
        cond: Expr,
        then_b: Box<Stmt>,
        else_b: Option<Box<Stmt>>,
    },
    While {
        cond: Expr,
        body: Box<Stmt>,
    },
    For {
        init: Option<Box<Stmt>>,
        cond: Option<Expr>,
        step: Option<Expr>,
        body: Box<Stmt>,
    },
    Function {
        name: String,
        params: Vec<String>,
        body: Vec<Stmt>,
        /// The declaration as written, for `toString()`.
        source: String,
        is_async: bool,
    },
    Return(Option<Expr>),
}

#[derive(Clone)]
pub enum Expr {
    Num(f64),
    Str(String),
    Bool(bool),
    Null,
    Undef,
    Ident(String),
    Binary(Bin, Box<Expr>, Box<Expr>),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Assign(String, Box<Expr>),
    AssignOp(Bin, String, Box<Expr>),
    Update {
        name: String,
        inc: bool,
        pre: bool,
    },
    ReTest(String, Box<Expr>),
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    Get {
        object: Box<Expr>,
        name: String,
    },
    Set {
        object: Box<Expr>,
        name: String,
        value: Box<Expr>,
    },
    Void(Box<Expr>),
    /// `await operand`, inside an `async` function.
    Await(Box<Expr>),
    /// `cond ? then : other`.
    Cond(Box<Expr>, Box<Expr>, Box<Expr>),
    This,
    Object(Vec<Prop>),
}

#[derive(Clone)]
pub enum PropKey {
    Name(String),
    Computed(Box<Expr>),
}

#[derive(Clone)]
pub enum Prop {
    Data(PropKey, Expr),
    Method {
        name: String,
        params: Vec<String>,
        body: Vec<Stmt>,
        source: String,
        is_async: bool,
    },
    Get {
        name: String,
        body: Vec<Stmt>,
        source: String,
    },
    Set {
        name: String,
        param: String,
        body: Vec<Stmt>,
        source: String,
    },
}

#[derive(Clone, Copy)]
pub enum Bin {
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
    LooseEq,
    LooseNe,
    And,
    Or,
}

/// A parse nests as deep as the source does, and the compiler and the drop of
/// the tree recurse as deep again. The wasm stack is small, so a program past
/// this budget is left to QuickJS instead of overflowing it. The weights keep
/// each shape at least twice under the depth where it was measured to overflow:
/// about 420 nested functions, 570 nested object literals, 1,230 nested calls,
/// 1,280 nested parentheses and 5,000 links of a chain.
const MAX_DEPTH: usize = 8192;
/// One level of nesting: a statement, an assignment expression, a prefix
/// operator.
const NEST: usize = 8;
/// What a function body costs on top of its statements. Compiling one recurses
/// through far more stack than a block does.
const FUNCTION: usize = 32;
/// One link of a chain such as `a + b + c` or `a.b.c`.
const LINK: usize = 4;

pub struct Parser<'a> {
    text: &'a str,
    /// How much of the depth budget the parse is using.
    depth: usize,
    lex: Lexer<'a>,
    /// Where `cur` began, and where the token before it ended.
    start: usize,
    prev_end: usize,
    cur: Tok,
    nl: bool,
    /// Whether the function being parsed is `async`, so `await` is an operator.
    in_async: bool,
}

pub fn parse(text: &str) -> Result<Vec<Stmt>, Fail> {
    let mut parser = Parser::new(text)?;
    let mut stmts = Vec::new();
    while !matches!(parser.cur, Tok::End) {
        stmts.push(parser.statement()?);
    }
    no_strict_directive(&stmts)?;
    Ok(stmts)
}

/// A `"use strict"` directive changes assignment, `this` and more. The Rust
/// machine is sloppy-only, so such a program belongs to QuickJS.
fn no_strict_directive(body: &[Stmt]) -> Result<(), Fail> {
    for stmt in body {
        match stmt {
            Stmt::Expr(Expr::Str(text)) if text == "use strict" => return Err(Fail::Unsupported),
            Stmt::Expr(Expr::Str(_)) => {}
            _ => break,
        }
    }
    Ok(())
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Result<Self, Fail> {
        let mut lex = Lexer::new(text);
        let cur = lex.next(true).map_err(fail_lex)?;
        let nl = lex.newline_before();
        let start = lex.start();
        Ok(Self {
            text,
            depth: 0,
            lex,
            start,
            prev_end: 0,
            cur,
            nl,
            in_async: false,
        })
    }

    fn advance(&mut self, regex_ok: bool) -> Result<(), Fail> {
        self.prev_end = self.lex.end();
        self.cur = self.lex.next(regex_ok).map_err(fail_lex)?;
        self.start = self.lex.start();
        self.nl = self.lex.newline_before();
        Ok(())
    }

    /// Run one level of nesting, or give the program to QuickJS when the
    /// budget is spent.
    fn nested<T>(&mut self, body: fn(&mut Self) -> Result<T, Fail>) -> Result<T, Fail> {
        self.depth += NEST;
        let out = if self.depth > MAX_DEPTH {
            Err(Fail::Unsupported)
        } else {
            body(self)
        };
        self.depth -= NEST;
        out
    }

    /// One more link in a chain such as `a + b + c` or `a.b.c`.
    fn link(&mut self) -> Result<(), Fail> {
        self.depth += LINK;
        if self.depth > MAX_DEPTH {
            return Err(Fail::Unsupported);
        }
        Ok(())
    }

    fn statement(&mut self) -> Result<Stmt, Fail> {
        self.nested(Self::statement_body)
    }

    fn statement_body(&mut self) -> Result<Stmt, Fail> {
        if self.kw("var") || self.kw("let") || self.kw("const") {
            return self.var_decl(true);
        }
        if self.kw("for") {
            return self.for_stmt();
        }
        if self.kw("while") {
            return self.while_stmt();
        }
        if self.kw("if") {
            return self.if_stmt();
        }
        if self.kw("function") {
            return self.function_decl(false);
        }
        if self.kw("async") {
            // `async function`; any other use of the word is left to QuickJS.
            let from = self.start;
            self.advance(false)?;
            if !self.kw("function") || self.nl {
                return Err(Fail::Unsupported);
            }
            return self.function_decl_from(from, true);
        }
        if self.kw("return") {
            return self.return_stmt();
        }
        if matches!(self.cur, Tok::LBrace) {
            return self.block();
        }
        if self.unsupported_word() {
            return Err(Fail::Unsupported);
        }
        let expr = self.expr()?;
        self.end_stmt()?;
        Ok(Stmt::Expr(expr))
    }

    fn var_decl(&mut self, semi: bool) -> Result<Stmt, Fail> {
        let kind = if self.kw("var") {
            Kind::Var
        } else if self.kw("let") {
            Kind::Let
        } else {
            Kind::Const
        };
        self.advance(false)?;
        let Tok::Ident(name) = self.cur.clone() else {
            return Err(Fail::Unsupported);
        };
        self.advance(false)?;
        let init = if matches!(self.cur, Tok::Assign) {
            self.advance(true)?;
            Some(self.expr()?)
        } else if kind == Kind::Const {
            return Err(Fail::Error(
                "SyntaxError: Missing initializer in const declaration".to_string(),
            ));
        } else {
            None
        };
        if semi {
            self.end_stmt()?;
        }
        Ok(Stmt::Var { name, kind, init })
    }

    fn for_stmt(&mut self) -> Result<Stmt, Fail> {
        self.advance(false)?;
        self.expect(Tok::LParen, true)?;
        let init = if matches!(self.cur, Tok::Semi) {
            None
        } else if self.kw("var") || self.kw("let") || self.kw("const") {
            Some(Box::new(self.var_decl(false)?))
        } else {
            Some(Box::new(Stmt::Expr(self.expr()?)))
        };
        self.expect(Tok::Semi, true)?;
        let cond = if matches!(self.cur, Tok::Semi) {
            None
        } else {
            Some(self.expr()?)
        };
        self.expect(Tok::Semi, true)?;
        let step = if matches!(self.cur, Tok::RParen) {
            None
        } else {
            Some(self.expr()?)
        };
        self.expect(Tok::RParen, true)?;
        let body = Box::new(self.statement()?);
        Ok(Stmt::For {
            init,
            cond,
            step,
            body,
        })
    }

    fn while_stmt(&mut self) -> Result<Stmt, Fail> {
        self.advance(true)?;
        self.expect(Tok::LParen, true)?;
        let cond = self.expr()?;
        self.expect(Tok::RParen, true)?;
        let body = Box::new(self.statement()?);
        Ok(Stmt::While { cond, body })
    }

    fn if_stmt(&mut self) -> Result<Stmt, Fail> {
        self.advance(true)?;
        self.expect(Tok::LParen, true)?;
        let cond = self.expr()?;
        self.expect(Tok::RParen, true)?;
        let then_b = Box::new(self.statement()?);
        let else_b = if self.kw("else") {
            self.advance(true)?;
            Some(Box::new(self.statement()?))
        } else {
            None
        };
        Ok(Stmt::If {
            cond,
            then_b,
            else_b,
        })
    }

    fn block(&mut self) -> Result<Stmt, Fail> {
        self.advance(true)?;
        let mut items = Vec::new();
        while !matches!(self.cur, Tok::RBrace) {
            if matches!(self.cur, Tok::End) {
                return Err(Fail::Unsupported);
            }
            items.push(self.statement()?);
        }
        self.advance(true)?;
        Ok(Stmt::Block(items))
    }

    fn expr(&mut self) -> Result<Expr, Fail> {
        self.assignment()
    }

    fn assignment(&mut self) -> Result<Expr, Fail> {
        self.nested(Self::assignment_body)
    }

    fn assignment_body(&mut self) -> Result<Expr, Fail> {
        let left = self.conditional()?;
        let op = match self.cur {
            Tok::Assign => None,
            Tok::PlusEq => Some(Bin::Add),
            Tok::MinusEq => Some(Bin::Sub),
            Tok::StarEq => Some(Bin::Mul),
            Tok::SlashEq => Some(Bin::Div),
            Tok::PercentEq => Some(Bin::Rem),
            _ => return Ok(left),
        };
        if let Expr::Get { object, name } = left {
            if op.is_some() {
                return Err(Fail::Unsupported);
            }
            self.advance(true)?;
            let right = self.assignment()?;
            return Ok(Expr::Set {
                object,
                name,
                value: Box::new(right),
            });
        }
        let Expr::Ident(name) = left else {
            return Err(Fail::Unsupported);
        };
        self.advance(true)?;
        let right = self.assignment()?;
        Ok(match op {
            None => Expr::Assign(name, Box::new(right)),
            Some(bin) => Expr::AssignOp(bin, name, Box::new(right)),
        })
    }

    /// `a ? b : c ? d : e` groups to the right, and each branch is a full
    /// assignment expression.
    fn conditional(&mut self) -> Result<Expr, Fail> {
        let cond = self.or()?;
        if !matches!(self.cur, Tok::Question) {
            return Ok(cond);
        }
        self.advance(true)?;
        let then = self.assignment()?;
        if !matches!(self.cur, Tok::Colon) {
            return Err(Fail::Unsupported);
        }
        self.advance(true)?;
        let other = self.assignment()?;
        Ok(Expr::Cond(Box::new(cond), Box::new(then), Box::new(other)))
    }

    fn or(&mut self) -> Result<Expr, Fail> {
        let base = self.depth;
        let mut left = self.and()?;
        while matches!(self.cur, Tok::OrOr) {
            self.advance(true)?;
            self.link()?;
            left = Expr::Binary(Bin::Or, Box::new(left), Box::new(self.and()?));
        }
        self.depth = base;
        Ok(left)
    }

    fn and(&mut self) -> Result<Expr, Fail> {
        let base = self.depth;
        let mut left = self.equality()?;
        while matches!(self.cur, Tok::AndAnd) {
            self.advance(true)?;
            self.link()?;
            left = Expr::Binary(Bin::And, Box::new(left), Box::new(self.equality()?));
        }
        self.depth = base;
        Ok(left)
    }

    fn equality(&mut self) -> Result<Expr, Fail> {
        let base = self.depth;
        let mut left = self.relation()?;
        loop {
            let op = match self.cur {
                Tok::EqEq => Bin::LooseEq,
                Tok::BangEq => Bin::LooseNe,
                Tok::EqEqEq => Bin::Eq,
                Tok::BangEqEq => Bin::Ne,
                _ => break,
            };
            self.advance(true)?;
            self.link()?;
            left = Expr::Binary(op, Box::new(left), Box::new(self.relation()?));
        }
        self.depth = base;
        Ok(left)
    }

    fn relation(&mut self) -> Result<Expr, Fail> {
        let base = self.depth;
        let mut left = self.addition()?;
        loop {
            let op = match self.cur {
                Tok::Lt => Bin::Lt,
                Tok::Gt => Bin::Gt,
                Tok::Le => Bin::Le,
                Tok::Ge => Bin::Ge,
                _ => break,
            };
            self.advance(true)?;
            self.link()?;
            left = Expr::Binary(op, Box::new(left), Box::new(self.addition()?));
        }
        self.depth = base;
        Ok(left)
    }

    fn addition(&mut self) -> Result<Expr, Fail> {
        let base = self.depth;
        let mut left = self.multiply()?;
        loop {
            let op = match self.cur {
                Tok::Plus => Bin::Add,
                Tok::Minus => Bin::Sub,
                _ => break,
            };
            self.advance(true)?;
            self.link()?;
            left = Expr::Binary(op, Box::new(left), Box::new(self.multiply()?));
        }
        self.depth = base;
        Ok(left)
    }

    fn multiply(&mut self) -> Result<Expr, Fail> {
        let base = self.depth;
        let mut left = self.unary()?;
        loop {
            let op = match self.cur {
                Tok::Star => Bin::Mul,
                Tok::Slash => Bin::Div,
                Tok::Percent => Bin::Rem,
                _ => break,
            };
            self.advance(true)?;
            self.link()?;
            left = Expr::Binary(op, Box::new(left), Box::new(self.unary()?));
        }
        self.depth = base;
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, Fail> {
        self.nested(Self::unary_body)
    }

    fn unary_body(&mut self) -> Result<Expr, Fail> {
        if self.kw("void") {
            self.advance(true)?;
            return Ok(Expr::Void(Box::new(self.unary()?)));
        }
        if self.in_async && self.kw("await") {
            self.advance(true)?;
            return Ok(Expr::Await(Box::new(self.unary()?)));
        }
        if matches!(self.cur, Tok::PlusPlus | Tok::MinusMinus) {
            let inc = matches!(self.cur, Tok::PlusPlus);
            self.advance(true)?;
            let name = update_target(self.unary()?, true)?;
            return Ok(Expr::Update {
                name,
                inc,
                pre: true,
            });
        }
        if matches!(self.cur, Tok::Bang) {
            self.advance(true)?;
            return Ok(Expr::Not(Box::new(self.unary()?)));
        }
        if matches!(self.cur, Tok::Minus) {
            self.advance(true)?;
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        self.primary()
    }

    fn primary(&mut self) -> Result<Expr, Fail> {
        let expr = match self.cur.clone() {
            Tok::Num(number) => {
                self.advance(false)?;
                Expr::Num(number)
            }
            Tok::Str(text) => {
                self.advance(false)?;
                Expr::Str(text)
            }
            Tok::Regex(pattern) => {
                self.advance(false)?;
                self.regex_test(pattern)?
            }
            Tok::Ident(name) if name == "true" => {
                self.advance(false)?;
                Expr::Bool(true)
            }
            Tok::Ident(name) if name == "false" => {
                self.advance(false)?;
                Expr::Bool(false)
            }
            Tok::Ident(name) if name == "null" => {
                self.advance(false)?;
                Expr::Null
            }
            Tok::Ident(name) if name == "undefined" => {
                self.advance(false)?;
                Expr::Undef
            }
            Tok::Ident(name) if name == "this" => {
                self.advance(false)?;
                Expr::This
            }
            Tok::Ident(name) if reserved(&name) => return Err(Fail::Unsupported),
            Tok::Ident(name) => {
                self.advance(false)?;
                Expr::Ident(name)
            }
            Tok::LParen => {
                self.advance(true)?;
                let expr = self.expr()?;
                if !matches!(self.cur, Tok::RParen) {
                    return Err(Fail::Unsupported);
                }
                self.advance(false)?;
                expr
            }
            Tok::LBrace => self.object_literal()?,
            Tok::Dot => return Err(Fail::Unsupported),
            _ => return Err(Fail::Unsupported),
        };
        self.postfix(expr)
    }

    fn object_literal(&mut self) -> Result<Expr, Fail> {
        self.advance(true)?;
        let mut props = Vec::new();
        if !matches!(self.cur, Tok::RBrace) {
            loop {
                props.push(self.property()?);
                if matches!(self.cur, Tok::Comma) {
                    self.advance(true)?;
                    if matches!(self.cur, Tok::RBrace) {
                        break;
                    }
                    continue;
                }
                break;
            }
        }
        if !matches!(self.cur, Tok::RBrace) {
            return Err(Fail::Unsupported);
        }
        self.advance(false)?;
        Ok(Expr::Object(props))
    }

    /// One property of an object literal. `get` and `set` are ordinary names
    /// unless a key follows them.
    fn property(&mut self) -> Result<Prop, Fail> {
        let from = self.start;
        let accessor = if self.kw("get") {
            Some(false)
        } else if self.kw("set") {
            Some(true)
        } else {
            None
        };
        if let Some(setter) = accessor {
            let word = match &self.cur {
                Tok::Ident(name) => name.clone(),
                _ => return Err(Fail::Unsupported),
            };
            self.advance(true)?;
            if matches!(
                self.cur,
                Tok::Colon | Tok::LParen | Tok::Comma | Tok::RBrace
            ) {
                return self.property_tail(PropKey::Name(word), true, from, false);
            }
            let name = match self.property_key()? {
                (PropKey::Name(name), _) => name,
                // A computed accessor would need a name chosen at run time.
                (PropKey::Computed(_), _) => return Err(Fail::Unsupported),
            };
            let (params, body) = self.function_rest(false)?;
            if name == "__proto__" {
                return Err(Fail::Unsupported);
            }
            if setter {
                let [param] = params.as_slice() else {
                    return Err(Fail::Unsupported);
                };
                return Ok(Prop::Set {
                    name,
                    param: param.clone(),
                    body,
                    source: self.slice_from(from),
                });
            }
            if !params.is_empty() {
                return Err(Fail::Unsupported);
            }
            return Ok(Prop::Get {
                name,
                body,
                source: self.slice_from(from),
            });
        }
        let mut is_async = false;
        if self.kw("async") {
            self.advance(true)?;
            if matches!(
                self.cur,
                Tok::Colon | Tok::LParen | Tok::Comma | Tok::RBrace
            ) {
                return self.property_tail(PropKey::Name("async".to_string()), true, from, false);
            }
            if self.nl {
                return Err(Fail::Unsupported);
            }
            is_async = true;
        }
        let (key, plain) = self.property_key()?;
        self.property_tail(key, plain, from, is_async)
    }

    /// What follows a key: a value, a method body, or a shorthand name.
    fn property_tail(
        &mut self,
        key: PropKey,
        ident: bool,
        from: usize,
        is_async: bool,
    ) -> Result<Prop, Fail> {
        if matches!(self.cur, Tok::Colon) {
            self.advance(true)?;
            let value = self.expr()?;
            if matches!(&key, PropKey::Name(name) if name == "__proto__") {
                return Err(Fail::Unsupported);
            }
            return Ok(Prop::Data(key, value));
        }
        if matches!(self.cur, Tok::LParen) {
            let PropKey::Name(name) = key else {
                // A computed method would need a name chosen at run time.
                return Err(Fail::Unsupported);
            };
            if name == "__proto__" {
                return Err(Fail::Unsupported);
            }
            let (params, body) = self.function_rest(is_async)?;
            // Method parameters must be unique even in sloppy code. QuickJS
            // reports the SyntaxError, so leave the program to it.
            for (at, param) in params.iter().enumerate() {
                if params[..at].contains(param) {
                    return Err(Fail::Unsupported);
                }
            }
            return Ok(Prop::Method {
                name,
                params,
                body,
                source: self.slice_from(from),
                is_async,
            });
        }
        if matches!(self.cur, Tok::Comma | Tok::RBrace) {
            let PropKey::Name(name) = key else {
                return Err(Fail::Unsupported);
            };
            if !ident || reserved(&name) || name == "__proto__" {
                return Err(Fail::Unsupported);
            }
            let value = if name == "undefined" {
                Expr::Undef
            } else {
                Expr::Ident(name.clone())
            };
            return Ok(Prop::Data(PropKey::Name(name), value));
        }
        Err(Fail::Unsupported)
    }

    /// The key and whether it was written as a plain identifier.
    fn property_key(&mut self) -> Result<(PropKey, bool), Fail> {
        match self.cur.clone() {
            Tok::Ident(name) => {
                self.advance(false)?;
                Ok((PropKey::Name(name), true))
            }
            Tok::Str(text) => {
                self.advance(false)?;
                Ok((PropKey::Name(text), false))
            }
            Tok::Num(number) => {
                // Only a small non-negative integer has one obvious spelling.
                if number.fract() != 0.0 || !(0.0..1e15).contains(&number) {
                    return Err(Fail::Unsupported);
                }
                self.advance(false)?;
                Ok((PropKey::Name(format!("{}", number as u64)), false))
            }
            Tok::LBracket => {
                self.advance(true)?;
                let expr = self.expr()?;
                if !matches!(self.cur, Tok::RBracket) {
                    return Err(Fail::Unsupported);
                }
                self.advance(false)?;
                Ok((PropKey::Computed(Box::new(expr)), false))
            }
            _ => Err(Fail::Unsupported),
        }
    }

    fn postfix(&mut self, mut expr: Expr) -> Result<Expr, Fail> {
        let base = self.depth;
        loop {
            if matches!(self.cur, Tok::Dot) {
                self.link()?;
                self.advance(false)?;
                let Tok::Ident(name) = self.cur.clone() else {
                    return Err(Fail::Unsupported);
                };
                self.advance(false)?;
                expr = Expr::Get {
                    object: Box::new(expr),
                    name,
                };
                continue;
            }
            if matches!(self.cur, Tok::LParen) {
                self.link()?;
                expr = self.call(expr)?;
                continue;
            }
            if matches!(self.cur, Tok::PlusPlus | Tok::MinusMinus) {
                let inc = matches!(self.cur, Tok::PlusPlus);
                let name = update_target(expr, false)?;
                self.advance(false)?;
                self.depth = base;
                return Ok(Expr::Update {
                    name,
                    inc,
                    pre: false,
                });
            }
            if matches!(self.cur, Tok::LBrace) {
                return Err(Fail::Unsupported);
            }
            self.depth = base;
            return Ok(expr);
        }
    }

    fn call(&mut self, callee: Expr) -> Result<Expr, Fail> {
        self.advance(true)?;
        let mut args = Vec::new();
        if !matches!(self.cur, Tok::RParen) {
            loop {
                args.push(self.expr()?);
                if matches!(self.cur, Tok::Comma) {
                    self.advance(true)?;
                    continue;
                }
                break;
            }
        }
        if !matches!(self.cur, Tok::RParen) {
            return Err(Fail::Unsupported);
        }
        self.advance(false)?;
        Ok(Expr::Call {
            callee: Box::new(callee),
            args,
        })
    }

    /// The source from `from` to the end of the last token consumed.
    fn slice_from(&self, from: usize) -> String {
        self.text[from..self.prev_end].to_string()
    }

    fn function_decl(&mut self, is_async: bool) -> Result<Stmt, Fail> {
        let from = self.start;
        self.function_decl_from(from, is_async)
    }

    /// A declaration whose text began at `from`. The current token is `function`.
    fn function_decl_from(&mut self, from: usize, is_async: bool) -> Result<Stmt, Fail> {
        self.advance(false)?;
        let Tok::Ident(name) = self.cur.clone() else {
            return Err(Fail::Unsupported);
        };
        if reserved(&name) {
            return Err(Fail::Unsupported);
        }
        self.advance(false)?;
        let (params, body) = self.function_rest(is_async)?;
        let source = self.slice_from(from);
        Ok(Stmt::Function {
            name,
            params,
            body,
            source,
            is_async,
        })
    }

    /// `(params) { body }` after a function name or a method key.
    fn function_rest(&mut self, is_async: bool) -> Result<(Vec<String>, Vec<Stmt>), Fail> {
        self.depth += FUNCTION;
        let outer = self.in_async;
        self.in_async = is_async;
        let out = if self.depth > MAX_DEPTH {
            Err(Fail::Unsupported)
        } else {
            self.function_rest_body()
        };
        self.in_async = outer;
        self.depth -= FUNCTION;
        out
    }

    fn function_rest_body(&mut self) -> Result<(Vec<String>, Vec<Stmt>), Fail> {
        self.expect_tok(&Tok::LParen, false)?;
        let mut params = Vec::new();
        if !matches!(self.cur, Tok::RParen) {
            loop {
                let Tok::Ident(param) = self.cur.clone() else {
                    return Err(Fail::Unsupported);
                };
                if reserved(&param) {
                    return Err(Fail::Unsupported);
                }
                params.push(param);
                self.advance(false)?;
                if matches!(self.cur, Tok::Comma) {
                    self.advance(false)?;
                    continue;
                }
                break;
            }
        }
        self.expect_tok(&Tok::RParen, true)?;
        let Stmt::Block(body) = self.block()? else {
            return Err(Fail::Unsupported);
        };
        no_strict_directive(&body)?;
        Ok((params, body))
    }

    fn return_stmt(&mut self) -> Result<Stmt, Fail> {
        self.advance(true)?;
        if self.nl || matches!(self.cur, Tok::Semi | Tok::End | Tok::RBrace) {
            if matches!(self.cur, Tok::Semi) {
                self.advance(true)?;
            }
            return Ok(Stmt::Return(None));
        }
        let expr = self.expr()?;
        self.end_stmt()?;
        Ok(Stmt::Return(Some(expr)))
    }

    fn expect_tok(&mut self, tok: &Tok, regex_ok: bool) -> Result<(), Fail> {
        if std::mem::discriminant(&self.cur) != std::mem::discriminant(tok) {
            return Err(Fail::Unsupported);
        }
        self.advance(regex_ok)
    }

    fn regex_test(&mut self, pattern: String) -> Result<Expr, Fail> {
        if !matches!(self.cur, Tok::Dot) {
            return Err(Fail::Unsupported);
        }
        self.advance(false)?;
        if !matches!(&self.cur, Tok::Ident(name) if name == "test") {
            return Err(Fail::Unsupported);
        }
        self.advance(false)?;
        if !matches!(self.cur, Tok::LParen) {
            return Err(Fail::Unsupported);
        }
        self.advance(true)?;
        let arg = self.expr()?;
        if !matches!(self.cur, Tok::RParen) {
            return Err(Fail::Unsupported);
        }
        self.advance(false)?;
        Ok(Expr::ReTest(pattern, Box::new(arg)))
    }

    fn end_stmt(&mut self) -> Result<(), Fail> {
        if matches!(self.cur, Tok::Semi) {
            self.advance(true)?;
            return Ok(());
        }
        if matches!(self.cur, Tok::End | Tok::RBrace) {
            return Ok(());
        }
        Err(Fail::Unsupported)
    }

    fn expect(&mut self, tok: Tok, regex_ok: bool) -> Result<(), Fail> {
        if std::mem::discriminant(&self.cur) != std::mem::discriminant(&tok) {
            return Err(Fail::Unsupported);
        }
        self.advance(regex_ok)
    }

    fn kw(&self, word: &str) -> bool {
        matches!(&self.cur, Tok::Ident(name) if name == word)
    }

    fn unsupported_word(&self) -> bool {
        matches!(
            &self.cur,
            Tok::Ident(name)
                if matches!(
                    name.as_str(),
                    "new" | "class" | "typeof" | "delete"
                        | "in" | "instanceof" | "switch" | "break" | "continue" | "try" | "throw"
                        | "import" | "export" | "with" | "debugger" | "yield"
                ) || (name == "await" && !self.in_async)
        )
    }
}

fn fail_lex(error: LexFail) -> Fail {
    match error {
        LexFail::Unsupported => Fail::Unsupported,
        LexFail::Error(text) => Fail::Error(text.to_string()),
    }
}

fn update_target(expr: Expr, prefix: bool) -> Result<String, Fail> {
    match expr {
        Expr::Ident(name) => Ok(name),
        Expr::Num(_) | Expr::Str(_) | Expr::Bool(_) | Expr::Null | Expr::Undef => {
            let which = if prefix { "prefix" } else { "postfix" };
            Err(Fail::Error(format!(
                "SyntaxError: Invalid left-hand side expression in {which} operation"
            )))
        }
        _ => Err(Fail::Unsupported),
    }
}

/// Words that cannot be a binding or shorthand name.
fn reserved(name: &str) -> bool {
    matches!(
        name,
        "true"
            | "false"
            | "null"
            | "this"
            | "new"
            | "class"
            | "typeof"
            | "delete"
            | "in"
            | "instanceof"
            | "switch"
            | "break"
            | "continue"
            | "try"
            | "throw"
            | "import"
            | "export"
            | "with"
            | "debugger"
            | "yield"
            | "await"
            | "var"
            | "const"
            | "function"
            | "return"
            | "if"
            | "else"
            | "for"
            | "while"
            | "do"
            | "case"
            | "catch"
            | "default"
            | "enum"
            | "extends"
            | "finally"
            | "super"
            | "void"
    )
}
