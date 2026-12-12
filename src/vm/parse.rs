//! Parser for the statement subset. Methods, getters, and computed keys in
//! object literals, plus the keywords in [`Parser::unsupported_word`], are
//! `Unsupported`, so QuickJS handles them. Member access, calls, loose
//! equality, and data-property object literals run here.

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
    Object(Vec<(String, Expr)>),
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

pub struct Parser<'a> {
    lex: Lexer<'a>,
    cur: Tok,
    nl: bool,
}

pub fn parse(text: &str) -> Result<Vec<Stmt>, Fail> {
    let mut parser = Parser::new(text)?;
    let mut stmts = Vec::new();
    while !matches!(parser.cur, Tok::End) {
        stmts.push(parser.statement()?);
    }
    Ok(stmts)
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Result<Self, Fail> {
        let mut lex = Lexer::new(text);
        let cur = lex.next(true).map_err(fail_lex)?;
        let nl = lex.newline_before();
        Ok(Self { lex, cur, nl })
    }

    fn advance(&mut self, regex_ok: bool) -> Result<(), Fail> {
        self.cur = self.lex.next(regex_ok).map_err(fail_lex)?;
        self.nl = self.lex.newline_before();
        Ok(())
    }

    fn statement(&mut self) -> Result<Stmt, Fail> {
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
            return self.function_decl();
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
        let left = self.or()?;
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

    fn or(&mut self) -> Result<Expr, Fail> {
        let mut left = self.and()?;
        while matches!(self.cur, Tok::OrOr) {
            self.advance(true)?;
            left = Expr::Binary(Bin::Or, Box::new(left), Box::new(self.and()?));
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Expr, Fail> {
        let mut left = self.equality()?;
        while matches!(self.cur, Tok::AndAnd) {
            self.advance(true)?;
            left = Expr::Binary(Bin::And, Box::new(left), Box::new(self.equality()?));
        }
        Ok(left)
    }

    fn equality(&mut self) -> Result<Expr, Fail> {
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
            left = Expr::Binary(op, Box::new(left), Box::new(self.relation()?));
        }
        Ok(left)
    }

    fn relation(&mut self) -> Result<Expr, Fail> {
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
            left = Expr::Binary(op, Box::new(left), Box::new(self.addition()?));
        }
        Ok(left)
    }

    fn addition(&mut self) -> Result<Expr, Fail> {
        let mut left = self.multiply()?;
        loop {
            let op = match self.cur {
                Tok::Plus => Bin::Add,
                Tok::Minus => Bin::Sub,
                _ => break,
            };
            self.advance(true)?;
            left = Expr::Binary(op, Box::new(left), Box::new(self.multiply()?));
        }
        Ok(left)
    }

    fn multiply(&mut self) -> Result<Expr, Fail> {
        let mut left = self.unary()?;
        loop {
            let op = match self.cur {
                Tok::Star => Bin::Mul,
                Tok::Slash => Bin::Div,
                Tok::Percent => Bin::Rem,
                _ => break,
            };
            self.advance(true)?;
            left = Expr::Binary(op, Box::new(left), Box::new(self.unary()?));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, Fail> {
        if self.kw("void") {
            self.advance(true)?;
            return Ok(Expr::Void(Box::new(self.unary()?)));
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
                let key = match self.cur.clone() {
                    Tok::Ident(name) => name,
                    Tok::Str(text) => text,
                    _ => return Err(Fail::Unsupported),
                };
                self.advance(true)?;
                if !matches!(self.cur, Tok::Colon) {
                    return Err(Fail::Unsupported);
                }
                self.advance(true)?;
                let value = self.expr()?;
                props.push((key, value));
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

    fn postfix(&mut self, mut expr: Expr) -> Result<Expr, Fail> {
        loop {
            if matches!(self.cur, Tok::Dot) {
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
                expr = self.call(expr)?;
                continue;
            }
            if matches!(self.cur, Tok::PlusPlus | Tok::MinusMinus) {
                let inc = matches!(self.cur, Tok::PlusPlus);
                let name = update_target(expr, false)?;
                self.advance(false)?;
                return Ok(Expr::Update {
                    name,
                    inc,
                    pre: false,
                });
            }
            if matches!(self.cur, Tok::LBrace) {
                return Err(Fail::Unsupported);
            }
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

    fn function_decl(&mut self) -> Result<Stmt, Fail> {
        self.advance(false)?;
        let Tok::Ident(name) = self.cur.clone() else {
            return Err(Fail::Unsupported);
        };
        self.advance(false)?;
        self.expect_tok(&Tok::LParen, false)?;
        let mut params = Vec::new();
        if !matches!(self.cur, Tok::RParen) {
            loop {
                let Tok::Ident(param) = self.cur.clone() else {
                    return Err(Fail::Unsupported);
                };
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
        Ok(Stmt::Function { name, params, body })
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
                    "new" | "class" | "this" | "typeof" | "delete"
                        | "in" | "instanceof" | "switch" | "break" | "continue" | "try" | "throw"
                        | "import" | "export" | "with" | "debugger" | "yield" | "await"
                )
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
