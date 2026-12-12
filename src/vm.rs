//! Bytecode parser and interpreter.
//!
//! A program this parser accepts is compiled to a stack machine and run on a
//! Rust heap. Mark-and-sweep frees every string the result does not keep.
//! Calls, member access, and anything else unrecognized fall through to the
//! C engine.

use std::sync::atomic::{AtomicU32, Ordering};

use crate::regexp;
use crate::unicode;

static EVALS: AtomicU32 = AtomicU32::new(0);
static SWEPT: AtomicU32 = AtomicU32::new(0);

const STEP_LIMIT: u32 = 2_000_000;

#[derive(Clone, Copy)]
enum Value {
    Undef,
    Null,
    Bool(bool),
    Num(f64),
    Str(u32),
}

struct Slot {
    live: bool,
    marked: bool,
    text: String,
}

struct Heap {
    slots: Vec<Slot>,
}

pub enum Outcome {
    Json(Vec<u8>),
    Undefined,
}

enum Op {
    Const(u16),
    Load(u16),
    Store(u16),
    Pop,
    Dup,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Neg,
    Not,
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
    Ne,
    Jump(i32),
    JumpIfFalse(i32),
    ReTest(u16),
}

enum Stmt {
    Var(String, Expr),
    Expr(Expr),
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
    Block(Vec<Stmt>),
}

enum Expr {
    Num(f64),
    Str(String),
    Bool(bool),
    Null,
    Undef,
    Ident(String),
    Binary(Bin, Box<Expr>, Box<Expr>),
    Unary(Un, Box<Expr>),
    Assign(String, Box<Expr>),
    AssignOp(Bin, String, Box<Expr>),
    Update { name: String, inc: bool, pre: bool },
    ReTest(String, Box<Expr>),
}

#[derive(Clone, Copy)]
enum Bin {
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
    And,
    Or,
}

#[derive(Clone, Copy)]
enum Un {
    Neg,
    Not,
}

struct Program {
    code: Vec<Op>,
    consts: Vec<Value>,
    locals: usize,
}

struct Compiler<'a> {
    heap: &'a mut Heap,
    locals: Vec<String>,
    code: Vec<Op>,
    consts: Vec<Value>,
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
}

pub fn try_eval(source: &[u8]) -> Option<Outcome> {
    let text = std::str::from_utf8(source).ok()?;
    let mut heap = Heap { slots: Vec::new() };
    let program = compile(text, &mut heap)?;
    let value = interpret(&program, &mut heap)?;
    let outcome = render(&heap, value)?;
    let freed = heap.collect(value);
    SWEPT.fetch_add(freed, Ordering::Relaxed);
    EVALS.fetch_add(1, Ordering::Relaxed);
    Some(outcome)
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_expr_evals() -> u32 {
    EVALS.load(Ordering::Relaxed)
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_expr_swept() -> u32 {
    SWEPT.load(Ordering::Relaxed)
}

impl Heap {
    fn alloc(&mut self, text: String) -> Value {
        self.slots.push(Slot {
            live: true,
            marked: false,
            text,
        });
        Value::Str((self.slots.len() - 1) as u32)
    }

    fn text(&self, id: u32) -> &str {
        &self.slots[id as usize].text
    }

    fn collect(&mut self, root: Value) -> u32 {
        for slot in &mut self.slots {
            slot.marked = false;
        }
        if let Value::Str(id) = root {
            if let Some(slot) = self.slots.get_mut(id as usize) {
                slot.marked = true;
            }
        }
        let mut freed = 0;
        for slot in &mut self.slots {
            if slot.live && !slot.marked {
                slot.text.clear();
                slot.live = false;
                freed += 1;
            }
        }
        freed
    }
}

fn compile(text: &str, heap: &mut Heap) -> Option<Program> {
    let mut parser = Parser { text, at: 0 };
    let stmts = parser.program()?;
    let mut compiler = Compiler {
        heap,
        locals: Vec::new(),
        code: Vec::new(),
        consts: Vec::new(),
    };
    if stmts.is_empty() {
        compiler.emit_undef();
    } else {
        for (index, stmt) in stmts.iter().enumerate() {
            compiler.statement(stmt, index + 1 == stmts.len());
        }
    }
    Some(Program {
        code: compiler.code,
        consts: compiler.consts,
        locals: compiler.locals.len(),
    })
}

impl<'a> Compiler<'a> {
    fn statement(&mut self, stmt: &Stmt, keep: bool) {
        match stmt {
            Stmt::Var(name, init) => {
                let slot = self.slot(name);
                self.expression(init);
                self.code.push(Op::Store(slot));
                self.code.push(Op::Pop);
                if keep {
                    self.emit_undef();
                }
            }
            Stmt::Expr(expr) => {
                self.expression(expr);
                if !keep {
                    self.code.push(Op::Pop);
                }
            }
            Stmt::Block(items) => {
                if items.is_empty() && keep {
                    self.emit_undef();
                }
                for (index, item) in items.iter().enumerate() {
                    self.statement(item, keep && index + 1 == items.len());
                }
            }
            Stmt::If {
                cond,
                then_b,
                else_b,
            } => {
                self.expression(cond);
                let jump_else = self.emit(Op::JumpIfFalse(0));
                self.statement(then_b, keep);
                let jump_end = else_b.as_ref().map(|_| self.emit(Op::Jump(0)));
                self.patch(jump_else);
                if let Some(else_b) = else_b {
                    self.statement(else_b, keep);
                } else if keep {
                    self.emit_undef();
                }
                if let Some(jump_end) = jump_end {
                    self.patch(jump_end);
                }
            }
            Stmt::While { cond, body } => {
                let start = self.code.len() as i32;
                self.expression(cond);
                let jump_end = self.emit(Op::JumpIfFalse(0));
                self.statement(body, false);
                self.code.push(Op::Jump(start));
                self.patch(jump_end);
                if keep {
                    self.emit_undef();
                }
            }
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => {
                if let Some(init) = init {
                    self.statement(init, false);
                }
                let start = self.code.len() as i32;
                let jump_end = if let Some(cond) = cond {
                    self.expression(cond);
                    Some(self.emit(Op::JumpIfFalse(0)))
                } else {
                    None
                };
                self.statement(body, false);
                if let Some(step) = step {
                    self.expression(step);
                    self.code.push(Op::Pop);
                }
                self.code.push(Op::Jump(start));
                if let Some(jump_end) = jump_end {
                    self.patch(jump_end);
                }
                if keep {
                    self.emit_undef();
                }
            }
        }
    }

    fn expression(&mut self, expr: &Expr) {
        match expr {
            Expr::Num(number) => self.emit_const(Value::Num(*number)),
            Expr::Str(text) => {
                let value = self.heap.alloc(text.clone());
                self.emit_const(value);
            }
            Expr::Bool(value) => self.emit_const(Value::Bool(*value)),
            Expr::Null => self.emit_const(Value::Null),
            Expr::Undef => self.emit_undef(),
            Expr::Ident(name) => {
                let slot = self.slot(name);
                self.code.push(Op::Load(slot));
            }
            Expr::Unary(Un::Neg, inner) => {
                self.expression(inner);
                self.code.push(Op::Neg);
            }
            Expr::Unary(Un::Not, inner) => {
                self.expression(inner);
                self.code.push(Op::Not);
            }
            Expr::Binary(Bin::And, left, right) => {
                self.expression(left);
                self.code.push(Op::Dup);
                let jump = self.emit(Op::JumpIfFalse(0));
                self.code.push(Op::Pop);
                self.expression(right);
                self.patch(jump);
            }
            Expr::Binary(Bin::Or, left, right) => {
                self.expression(left);
                self.code.push(Op::Dup);
                self.code.push(Op::Not);
                let jump = self.emit(Op::JumpIfFalse(0));
                self.code.push(Op::Pop);
                self.expression(right);
                self.patch(jump);
            }
            Expr::Binary(op, left, right) => {
                self.expression(left);
                self.expression(right);
                self.code.push(op.opcode());
            }
            Expr::Assign(name, right) => {
                let slot = self.slot(name);
                self.expression(right);
                self.code.push(Op::Store(slot));
            }
            Expr::AssignOp(op, name, right) => {
                let slot = self.slot(name);
                self.code.push(Op::Load(slot));
                self.expression(right);
                self.code.push(op.opcode());
                self.code.push(Op::Store(slot));
            }
            Expr::Update { name, inc, pre } => {
                let slot = self.slot(name);
                self.code.push(Op::Load(slot));
                if !pre {
                    self.code.push(Op::Dup);
                }
                self.emit_const(Value::Num(1.0));
                self.code.push(if *inc { Op::Add } else { Op::Sub });
                self.code.push(Op::Store(slot));
                if !pre {
                    self.code.push(Op::Pop);
                }
            }
            Expr::ReTest(pattern, arg) => {
                let value = self.heap.alloc(pattern.clone());
                let index = self.consts.len() as u16;
                self.consts.push(value);
                self.expression(arg);
                self.code.push(Op::ReTest(index));
            }
        }
    }

    fn slot(&mut self, name: &str) -> u16 {
        if let Some(index) = self.locals.iter().position(|item| item == name) {
            return index as u16;
        }
        self.locals.push(name.to_string());
        (self.locals.len() - 1) as u16
    }

    fn emit_const(&mut self, value: Value) {
        let index = self.consts.len() as u16;
        self.consts.push(value);
        self.code.push(Op::Const(index));
    }

    fn emit_undef(&mut self) {
        self.emit_const(Value::Undef);
    }

    fn emit(&mut self, op: Op) -> usize {
        let at = self.code.len();
        self.code.push(op);
        at
    }

    fn patch(&mut self, at: usize) {
        let target = self.code.len() as i32;
        match &mut self.code[at] {
            Op::Jump(slot) | Op::JumpIfFalse(slot) => *slot = target,
            _ => {}
        }
    }
}

impl Bin {
    fn opcode(self) -> Op {
        match self {
            Bin::Add => Op::Add,
            Bin::Sub => Op::Sub,
            Bin::Mul => Op::Mul,
            Bin::Div => Op::Div,
            Bin::Rem => Op::Rem,
            Bin::Lt => Op::Lt,
            Bin::Gt => Op::Gt,
            Bin::Le => Op::Le,
            Bin::Ge => Op::Ge,
            Bin::Eq => Op::Eq,
            Bin::Ne => Op::Ne,
            Bin::And | Bin::Or => Op::Add,
        }
    }
}

fn interpret(program: &Program, heap: &mut Heap) -> Option<Value> {
    let mut locals = vec![Value::Undef; program.locals];
    let mut stack: Vec<Value> = Vec::new();
    let mut ip = 0;
    let mut steps = 0u32;
    while ip < program.code.len() {
        steps += 1;
        if steps > STEP_LIMIT {
            return None;
        }
        match program.code[ip] {
            Op::Const(index) => stack.push(*program.consts.get(index as usize)?),
            Op::Load(slot) => stack.push(*locals.get(slot as usize)?),
            Op::Store(slot) => {
                let value = stack.pop()?;
                *locals.get_mut(slot as usize)? = value;
                stack.push(value);
            }
            Op::Pop => {
                stack.pop()?;
            }
            Op::Dup => {
                let value = *stack.last()?;
                stack.push(value);
            }
            Op::Add => {
                let right = stack.pop()?;
                let left = stack.pop()?;
                stack.push(add(heap, left, right)?);
            }
            Op::Sub => bin_num(&mut stack, |a, b| a - b)?,
            Op::Mul => bin_num(&mut stack, |a, b| a * b)?,
            Op::Div => bin_num(&mut stack, |a, b| a / b)?,
            Op::Rem => bin_num(&mut stack, |a, b| a % b)?,
            Op::Neg => {
                let value = as_num(heap, stack.pop()?)?;
                stack.push(Value::Num(-value));
            }
            Op::Not => {
                let value = stack.pop()?;
                stack.push(Value::Bool(!truthy(heap, value)));
            }
            Op::Lt => rel(&mut stack, heap, |a, b| a < b)?,
            Op::Gt => rel(&mut stack, heap, |a, b| a > b)?,
            Op::Le => rel(&mut stack, heap, |a, b| a <= b)?,
            Op::Ge => rel(&mut stack, heap, |a, b| a >= b)?,
            Op::Eq => {
                let right = stack.pop()?;
                let left = stack.pop()?;
                stack.push(Value::Bool(equal(heap, left, right)));
            }
            Op::Ne => {
                let right = stack.pop()?;
                let left = stack.pop()?;
                stack.push(Value::Bool(!equal(heap, left, right)));
            }
            Op::Jump(target) => {
                ip = target as usize;
                continue;
            }
            Op::JumpIfFalse(target) => {
                let value = stack.pop()?;
                if !truthy(heap, value) {
                    ip = target as usize;
                    continue;
                }
            }
            Op::ReTest(index) => {
                let arg = stack.pop()?;
                let Value::Str(pattern_id) = program.consts.get(index as usize).copied()? else {
                    return None;
                };
                let Value::Str(text_id) = arg else {
                    return None;
                };
                let matched = regexp::is_match(heap.text(pattern_id), heap.text(text_id))?;
                stack.push(Value::Bool(matched));
            }
        }
        ip += 1;
    }
    Some(stack.pop().unwrap_or(Value::Undef))
}

fn bin_num(stack: &mut Vec<Value>, op: impl Fn(f64, f64) -> f64) -> Option<()> {
    let right = as_num_value(stack.pop()?)?;
    let left = as_num_value(stack.pop()?)?;
    stack.push(Value::Num(op(left, right)));
    Some(())
}

fn rel(stack: &mut Vec<Value>, heap: &Heap, op: impl Fn(f64, f64) -> bool) -> Option<()> {
    let right = as_num(heap, stack.pop()?)?;
    let left = as_num(heap, stack.pop()?)?;
    stack.push(Value::Bool(op(left, right)));
    Some(())
}

fn as_num_value(value: Value) -> Option<f64> {
    match value {
        Value::Num(number) => Some(number),
        _ => None,
    }
}

fn as_num(heap: &Heap, value: Value) -> Option<f64> {
    match value {
        Value::Num(number) => Some(number),
        Value::Bool(value) => Some(if value { 1.0 } else { 0.0 }),
        Value::Null => Some(0.0),
        Value::Undef => Some(f64::NAN),
        Value::Str(id) => heap.text(id).parse().ok(),
    }
}

fn add(heap: &mut Heap, left: Value, right: Value) -> Option<Value> {
    if matches!(left, Value::Str(_)) || matches!(right, Value::Str(_)) {
        let mut text = display(heap, left)?;
        text.push_str(&display(heap, right)?);
        return Some(heap.alloc(text));
    }
    Some(Value::Num(as_num(heap, left)? + as_num(heap, right)?))
}

fn display(heap: &Heap, value: Value) -> Option<String> {
    match value {
        Value::Str(id) => Some(heap.text(id).to_string()),
        Value::Num(number) => String::from_utf8(format_number(number)?).ok(),
        Value::Bool(value) => Some(if value { "true" } else { "false" }.to_string()),
        Value::Null => Some("null".to_string()),
        Value::Undef => Some("undefined".to_string()),
    }
}

fn truthy(heap: &Heap, value: Value) -> bool {
    match value {
        Value::Undef | Value::Null => false,
        Value::Bool(value) => value,
        Value::Num(number) => number != 0.0 && !number.is_nan(),
        Value::Str(id) => !heap.text(id).is_empty(),
    }
}

fn equal(heap: &Heap, left: Value, right: Value) -> bool {
    match (left, right) {
        (Value::Undef, Value::Undef) | (Value::Null, Value::Null) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Num(a), Value::Num(b)) => a == b,
        (Value::Str(a), Value::Str(b)) => heap.text(a) == heap.text(b),
        _ => false,
    }
}

fn render(heap: &Heap, value: Value) -> Option<Outcome> {
    match value {
        Value::Undef => Some(Outcome::Undefined),
        Value::Null => Some(Outcome::Json(b"null".to_vec())),
        Value::Bool(value) => Some(Outcome::Json(if value {
            b"true".to_vec()
        } else {
            b"false".to_vec()
        })),
        Value::Num(number) if !number.is_finite() => Some(Outcome::Undefined),
        Value::Num(number) => Some(Outcome::Json(format_number(number)?)),
        Value::Str(id) => Some(Outcome::Json(json_string(heap.text(id)))),
    }
}

fn format_number(number: f64) -> Option<Vec<u8>> {
    if number == 0.0 {
        return Some(if number.is_sign_negative() {
            b"-0".to_vec()
        } else {
            b"0".to_vec()
        });
    }
    let text = format!("{number}");
    if text.bytes().any(|byte| byte == b'e' || byte == b'E') {
        return None;
    }
    Some(text.into_bytes())
}

fn json_string(text: &str) -> Vec<u8> {
    let mut out = vec![b'"'];
    for ch in text.chars() {
        match ch {
            '"' => out.extend_from_slice(b"\\\""),
            '\\' => out.extend_from_slice(b"\\\\"),
            '\n' => out.extend_from_slice(b"\\n"),
            '\r' => out.extend_from_slice(b"\\r"),
            '\t' => out.extend_from_slice(b"\\t"),
            ch if (ch as u32) < 0x20 => {
                let code = ch as u32;
                out.extend_from_slice(format!("\\u{code:04x}").as_bytes());
            }
            ch => {
                let mut buf = [0u8; 4];
                out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
    out.push(b'"');
    out
}

impl<'a> Parser<'a> {
    fn program(&mut self) -> Option<Vec<Stmt>> {
        let mut stmts = Vec::new();
        self.skip();
        while self.at < self.text.len() {
            stmts.push(self.statement()?);
            self.skip();
        }
        Some(stmts)
    }

    fn statement(&mut self) -> Option<Stmt> {
        self.skip();
        if self.eat_kw("var") || self.eat_kw("let") || self.eat_kw("const") {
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
        if self.peek() == Some(b'{') {
            return self.block();
        }
        let expr = self.expr()?;
        self.end_stmt()?;
        Some(Stmt::Expr(expr))
    }

    fn var_decl(&mut self, semi: bool) -> Option<Stmt> {
        let name = self.ident()?;
        self.skip();
        let init = if self.eat(b'=') {
            self.expr()?
        } else {
            Expr::Undef
        };
        if semi {
            self.end_stmt()?;
        }
        Some(Stmt::Var(name, init))
    }

    fn for_stmt(&mut self) -> Option<Stmt> {
        if !self.eat_kw("for") {
            return None;
        }
        self.expect(b'(')?;
        self.skip();
        let init = if self.peek() == Some(b';') {
            None
        } else if self.eat_kw("var") || self.eat_kw("let") || self.eat_kw("const") {
            Some(Box::new(self.var_decl(false)?))
        } else {
            Some(Box::new(Stmt::Expr(self.expr()?)))
        };
        self.expect(b';')?;
        self.skip();
        let cond = if self.peek() == Some(b';') {
            None
        } else {
            Some(self.expr()?)
        };
        self.expect(b';')?;
        self.skip();
        let step = if self.peek() == Some(b')') {
            None
        } else {
            Some(self.expr()?)
        };
        self.expect(b')')?;
        let body = Box::new(self.statement()?);
        Some(Stmt::For {
            init,
            cond,
            step,
            body,
        })
    }

    fn while_stmt(&mut self) -> Option<Stmt> {
        if !self.eat_kw("while") {
            return None;
        }
        self.expect(b'(')?;
        let cond = self.expr()?;
        self.expect(b')')?;
        let body = Box::new(self.statement()?);
        Some(Stmt::While { cond, body })
    }

    fn if_stmt(&mut self) -> Option<Stmt> {
        if !self.eat_kw("if") {
            return None;
        }
        self.expect(b'(')?;
        let cond = self.expr()?;
        self.expect(b')')?;
        let then_b = Box::new(self.statement()?);
        self.skip();
        let else_b = if self.eat_kw("else") {
            Some(Box::new(self.statement()?))
        } else {
            None
        };
        Some(Stmt::If {
            cond,
            then_b,
            else_b,
        })
    }

    fn block(&mut self) -> Option<Stmt> {
        self.expect(b'{')?;
        let mut items = Vec::new();
        loop {
            self.skip();
            if self.peek() == Some(b'}') {
                self.at += 1;
                break;
            }
            if self.at >= self.text.len() {
                return None;
            }
            items.push(self.statement()?);
        }
        Some(Stmt::Block(items))
    }

    fn expr(&mut self) -> Option<Expr> {
        self.assignment()
    }

    fn assignment(&mut self) -> Option<Expr> {
        let left = self.or()?;
        self.skip();
        let op = self.assign_op();
        if let Some(op) = op {
            let Expr::Ident(name) = left else {
                return None;
            };
            let right = self.assignment()?;
            return Some(match op {
                None => Expr::Assign(name, Box::new(right)),
                Some(bin) => Expr::AssignOp(bin, name, Box::new(right)),
            });
        }
        Some(left)
    }

    fn assign_op(&mut self) -> Option<Option<Bin>> {
        if self.starts("=") && !self.starts("==") {
            self.at += 1;
            return Some(None);
        }
        let paired = [
            ("+=", Bin::Add),
            ("-=", Bin::Sub),
            ("*=", Bin::Mul),
            ("/=", Bin::Div),
            ("%=", Bin::Rem),
        ];
        for (text, op) in paired {
            if self.starts(text) {
                self.at += text.len();
                return Some(Some(op));
            }
        }
        None
    }

    fn or(&mut self) -> Option<Expr> {
        self.binary(Self::and, &[("||", Bin::Or)])
    }

    fn and(&mut self) -> Option<Expr> {
        self.binary(Self::equality, &[("&&", Bin::And)])
    }

    fn equality(&mut self) -> Option<Expr> {
        let mut left = self.relation()?;
        loop {
            self.skip();
            let op = if self.starts("===") || self.starts("==") {
                self.at += if self.starts("===") { 3 } else { 2 };
                Bin::Eq
            } else if self.starts("!==") || self.starts("!=") {
                self.at += if self.starts("!==") { 3 } else { 2 };
                Bin::Ne
            } else {
                break;
            };
            let right = self.relation()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Some(left)
    }

    fn relation(&mut self) -> Option<Expr> {
        self.binary(
            Self::addition,
            &[
                ("<=", Bin::Le),
                (">=", Bin::Ge),
                ("<", Bin::Lt),
                (">", Bin::Gt),
            ],
        )
    }

    fn addition(&mut self) -> Option<Expr> {
        self.binary(Self::multiply, &[("+", Bin::Add), ("-", Bin::Sub)])
    }

    fn multiply(&mut self) -> Option<Expr> {
        self.binary(
            Self::unary,
            &[("*", Bin::Mul), ("/", Bin::Div), ("%", Bin::Rem)],
        )
    }

    fn binary(
        &mut self,
        lower: fn(&mut Self) -> Option<Expr>,
        ops: &[(&str, Bin)],
    ) -> Option<Expr> {
        let mut left = lower(self)?;
        loop {
            self.skip();
            let mut found = None;
            for (text, op) in ops {
                if self.starts_bin(text) {
                    found = Some((*text, *op));
                    break;
                }
            }
            let Some((text, op)) = found else {
                break;
            };
            if text == "+" || text == "-" {
                // already exact
            }
            self.at += text.len();
            let right = lower(self)?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Some(left)
    }

    fn unary(&mut self) -> Option<Expr> {
        self.skip();
        if self.starts("++") {
            self.at += 2;
            let Expr::Ident(name) = self.unary()? else {
                return None;
            };
            return Some(Expr::Update {
                name,
                inc: true,
                pre: true,
            });
        }
        if self.starts("--") {
            self.at += 2;
            let Expr::Ident(name) = self.unary()? else {
                return None;
            };
            return Some(Expr::Update {
                name,
                inc: false,
                pre: true,
            });
        }
        if self.eat(b'!') {
            return Some(Expr::Unary(Un::Not, Box::new(self.unary()?)));
        }
        if self.eat(b'-') {
            return Some(Expr::Unary(Un::Neg, Box::new(self.unary()?)));
        }
        if self.peek() == Some(b'/') {
            return self.regex();
        }
        self.postfix()
    }

    fn postfix(&mut self) -> Option<Expr> {
        let expr = self.primary()?;
        self.skip();
        if self.starts("++") || self.starts("--") {
            let inc = self.starts("++");
            self.at += 2;
            let Expr::Ident(name) = expr else {
                return None;
            };
            return Some(Expr::Update {
                name,
                inc,
                pre: false,
            });
        }
        Some(expr)
    }

    fn primary(&mut self) -> Option<Expr> {
        self.skip();
        if self.eat(b'(') {
            let expr = self.expr()?;
            self.expect(b')')?;
            return Some(expr);
        }
        if self.peek() == Some(b'"') || self.peek() == Some(b'\'') {
            return self.string();
        }
        if self.peek().is_some_and(|byte| byte.is_ascii_digit()) || self.peek() == Some(b'.') {
            return self.number();
        }
        if self.eat_kw("true") {
            return Some(Expr::Bool(true));
        }
        if self.eat_kw("false") {
            return Some(Expr::Bool(false));
        }
        if self.eat_kw("null") {
            return Some(Expr::Null);
        }
        if self.eat_kw("undefined") {
            return Some(Expr::Undef);
        }
        let name = self.ident()?;
        self.skip();
        if self.peek() == Some(b'(') || self.peek() == Some(b'.') || self.peek() == Some(b'[') {
            return None;
        }
        Some(Expr::Ident(name))
    }

    fn regex(&mut self) -> Option<Expr> {
        self.at += 1;
        let mut pattern = String::new();
        loop {
            let byte = self.bump()?;
            if byte == b'/' {
                break;
            }
            if byte == b'\\' {
                pattern.push('\\');
                pattern.push(self.bump()? as char);
            } else if byte < 0x80 {
                pattern.push(byte as char);
            } else {
                return None;
            }
        }
        if self.peek().is_some_and(|byte| byte.is_ascii_alphabetic()) {
            return None;
        }
        if regexp::is_match(&pattern, "").is_none() {
            return None;
        }
        self.skip();
        if !self.starts(".test") {
            return None;
        }
        self.at += 5;
        self.expect(b'(')?;
        let arg = self.expr()?;
        self.expect(b')')?;
        Some(Expr::ReTest(pattern, Box::new(arg)))
    }

    fn string(&mut self) -> Option<Expr> {
        let quote = self.bump()?;
        let mut text = String::new();
        loop {
            let byte = self.bump()?;
            if byte == quote {
                break;
            }
            if byte == b'\\' {
                match self.bump()? {
                    b'"' => text.push('"'),
                    b'\'' => text.push('\''),
                    b'\\' => text.push('\\'),
                    b'/' => text.push('/'),
                    b'n' => text.push('\n'),
                    b'r' => text.push('\r'),
                    b't' => text.push('\t'),
                    b'b' => text.push('\u{0008}'),
                    b'f' => text.push('\u{000c}'),
                    b'u' => {
                        let mut code = 0u32;
                        for _ in 0..4 {
                            code = code * 16 + hex(self.bump()?)?;
                        }
                        text.push(char::from_u32(code)?);
                    }
                    _ => return None,
                }
            } else if byte < 0x80 {
                text.push(byte as char);
            } else {
                return None;
            }
        }
        Some(Expr::Str(text))
    }

    fn number(&mut self) -> Option<Expr> {
        let start = self.at;
        if self.peek() == Some(b'.') {
            self.at += 1;
            if !self.peek()?.is_ascii_digit() {
                return None;
            }
        }
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.at += 1;
        }
        if self.peek() == Some(b'.')
            && self
                .text
                .as_bytes()
                .get(start)
                .is_some_and(|byte| byte.is_ascii_digit())
        {
            self.at += 1;
            while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                self.at += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            let mark = self.at;
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if !self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                self.at = mark;
            } else {
                while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                    self.at += 1;
                }
            }
        }
        let text = self.text.get(start..self.at)?;
        Some(Expr::Num(text.parse().ok()?))
    }

    fn ident(&mut self) -> Option<String> {
        self.skip();
        let start = self.at;
        let ch = self.peek_char()?;
        if !unicode::is_id_start(ch) {
            return None;
        }
        self.bump_char()?;
        while self.peek_char().is_some_and(unicode::is_id_continue) {
            self.bump_char()?;
        }
        Some(self.text[start..self.at].to_string())
    }

    fn end_stmt(&mut self) -> Option<()> {
        if self.peek() == Some(b';') {
            self.at += 1;
            return Some(());
        }
        let saved = self.at;
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.at += 1;
        }
        let ok = match self.peek() {
            None => true,
            Some(b'\n' | b'\r' | b'}') => true,
            _ => false,
        };
        if ok {
            Some(())
        } else {
            self.at = saved;
            None
        }
    }

    fn expect(&mut self, byte: u8) -> Option<()> {
        self.skip();
        self.eat(byte).then_some(())
    }

    fn eat(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn kw(&self, word: &str) -> bool {
        let Some(rest) = self.text.get(self.at..) else {
            return false;
        };
        if !rest.starts_with(word) {
            return false;
        }
        match rest[word.len()..].chars().next() {
            Some(ch) if unicode::is_id_continue(ch) => false,
            _ => true,
        }
    }

    fn eat_kw(&mut self, word: &str) -> bool {
        self.skip();
        if self.kw(word) {
            self.at += word.len();
            true
        } else {
            false
        }
    }

    fn starts(&self, text: &str) -> bool {
        self.text[self.at..].starts_with(text)
    }

    fn starts_bin(&self, text: &str) -> bool {
        if !self.starts(text) {
            return false;
        }
        let next = self.text.as_bytes().get(self.at + text.len()).copied();
        if matches!(text, "+" | "-" | "*" | "/" | "%" | "<" | ">" | "!" | "=") && next == Some(b'=')
        {
            return false;
        }
        if text == "/" && matches!(next, Some(b'/' | b'*')) {
            return false;
        }
        true
    }

    fn skip(&mut self) {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\n' | b'\r' | 0x0c | 0x0b) => self.at += 1,
                Some(b'/') if self.peek_at(1) == Some(b'/') => {
                    self.at += 2;
                    while self.peek().is_some_and(|byte| byte != b'\n') {
                        self.at += 1;
                    }
                }
                Some(b'/') if self.peek_at(1) == Some(b'*') => {
                    self.at += 2;
                    while self.at < self.text.len()
                        && !(self.peek() == Some(b'*') && self.peek_at(1) == Some(b'/'))
                    {
                        self.at += 1;
                    }
                    if self.peek() == Some(b'*') {
                        self.at += 2;
                    }
                }
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<u8> {
        self.text.as_bytes().get(self.at + offset).copied()
    }

    fn peek_char(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.at += 1;
        Some(byte)
    }

    fn bump_char(&mut self) -> Option<char> {
        let ch = self.peek_char()?;
        self.at += ch.len_utf8();
        Some(ch)
    }
}

fn hex(byte: u8) -> Option<u32> {
    match byte {
        b'0'..=b'9' => Some(u32::from(byte - b'0')),
        b'a'..=b'f' => Some(u32::from(byte - b'a') + 10),
        b'A'..=b'F' => Some(u32::from(byte - b'A') + 10),
        _ => None,
    }
}
