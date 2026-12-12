//! Compile the statement tree to stack bytecode.
//!
//! `var` is hoisted to the script scope and kept after the evaluation. `let`
//! and `const` live only for the evaluation (and for their block). Reading a
//! name that was never declared is a `ReferenceError`.

use super::parse::{Bin, Expr, Stmt};
use super::value::{Binding, Heap, Kind, Roots, Value};
use super::Fail;

pub struct Compiled {
    pub code: Vec<Op>,
    pub consts: Vec<Value>,
    pub slots: Vec<Binding>,
    pub names: Vec<String>,
    pub functions: Vec<Func>,
}

enum Place {
    Slot(usize),
    Global(u16),
}

pub enum Op {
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
    Uninit(u16),
    LoadGlobal(u16),
    StoreGlobal(u16),
    Call(u16),
    HostSync,
    Print(u16),
    Return,
}

pub struct Func {
    pub param_count: usize,
    pub code: Vec<Op>,
    pub consts: Vec<Value>,
    pub names: Vec<String>,
    pub slots: Vec<Binding>,
    pub functions: Vec<Func>,
}

struct Compiler<'a> {
    heap: &'a mut Heap,
    slots: Vec<Binding>,
    scopes: Vec<Vec<usize>>,
    code: Vec<Op>,
    consts: Vec<Value>,
    names: Vec<String>,
    functions: Vec<Func>,
    in_function: bool,
    lexical_names: Vec<String>,
}

pub fn compile(stmts: &[Stmt], heap: &mut Heap, existing: &[Binding]) -> Result<Compiled, Fail> {
    let mut compiler = Compiler {
        heap,
        slots: existing.to_vec(),
        scopes: vec![Vec::new()],
        code: Vec::new(),
        consts: Vec::new(),
        names: Vec::new(),
        functions: Vec::new(),
        in_function: false,
        lexical_names: Vec::new(),
    };
    for (index, _binding) in existing.iter().enumerate() {
        compiler.scopes[0].push(index);
    }
    for stmt in stmts {
        compiler.hoist(stmt)?;
    }
    let lexical = compiler.predeclare(stmts)?;
    for slot in lexical {
        compiler.code.push(Op::Uninit(slot as u16));
    }
    compiler.emit_functions(stmts)?;
    if stmts.is_empty() {
        compiler.emit_const(Value::Undef);
    } else {
        for (index, stmt) in stmts.iter().enumerate() {
            compiler.statement(stmt, index + 1 == stmts.len())?;
        }
    }
    Ok(Compiled {
        code: compiler.code,
        consts: compiler.consts,
        slots: compiler.slots,
        names: compiler.names,
        functions: compiler.functions,
    })
}

impl<'a> Compiler<'a> {
    fn hoist(&mut self, stmt: &Stmt) -> Result<(), Fail> {
        match stmt {
            Stmt::Var {
                name,
                kind: Kind::Var,
                ..
            } => {
                self.ensure_var(name)?;
            }
            Stmt::Var { .. } => {}
            Stmt::Block(items) => {
                for item in items {
                    self.hoist(item)?;
                }
            }
            Stmt::If { then_b, else_b, .. } => {
                self.hoist(then_b)?;
                if let Some(else_b) = else_b {
                    self.hoist(else_b)?;
                }
            }
            Stmt::While { body, .. } => self.hoist(body)?,
            Stmt::For { init, body, .. } => {
                if let Some(init) = init {
                    self.hoist(init)?;
                }
                self.hoist(body)?;
            }
            Stmt::Expr(_) | Stmt::Return(_) => {}
            Stmt::Function { name, .. } => {
                self.ensure_var(name)?;
            }
        }
        Ok(())
    }

    fn statement(&mut self, stmt: &Stmt, keep: bool) -> Result<(), Fail> {
        match stmt {
            Stmt::Var { name, kind, init } => {
                let slot = if *kind == Kind::Var {
                    self.ensure_var(name)?
                } else if let Some(slot) = self.innermost(name) {
                    slot
                } else {
                    self.declare(name, *kind)?
                };
                if *kind == Kind::Var && init.is_none() {
                    if keep {
                        self.code.push(Op::Load(slot as u16));
                    }
                } else {
                    if let Some(init) = init {
                        self.expression(init)?;
                    } else {
                        self.emit_const(Value::Undef);
                    }
                    self.code.push(Op::Store(slot as u16));
                    self.code.push(Op::Pop);
                    if keep {
                        self.emit_const(Value::Undef);
                    }
                }
            }
            Stmt::Function { .. } => {
                if self.scopes.len() != 1 {
                    return Err(Fail::Unsupported);
                }
                if keep {
                    self.emit_const(Value::Undef);
                }
            }
            Stmt::Return(expr) => {
                if !self.in_function {
                    return Err(Fail::Error(
                        "SyntaxError: Illegal return statement".to_string(),
                    ));
                }
                if let Some(expr) = expr {
                    self.expression(expr)?;
                } else {
                    self.emit_const(Value::Undef);
                }
                self.code.push(Op::Return);
            }
            Stmt::Expr(expr) => {
                self.expression(expr)?;
                if !keep {
                    self.code.push(Op::Pop);
                }
            }
            Stmt::Block(items) => {
                self.scopes.push(Vec::new());
                let lexical = self.predeclare(items)?;
                for slot in lexical {
                    self.code.push(Op::Uninit(slot as u16));
                }
                if items.is_empty() && keep {
                    self.emit_const(Value::Undef);
                }
                for (index, item) in items.iter().enumerate() {
                    self.statement(item, keep && index + 1 == items.len())?;
                }
                self.scopes.pop();
            }
            Stmt::If {
                cond,
                then_b,
                else_b,
            } => {
                self.expression(cond)?;
                let jump_else = self.emit(Op::JumpIfFalse(0));
                self.statement(then_b, keep)?;
                let jump_end = else_b.as_ref().map(|_| self.emit(Op::Jump(0)));
                self.patch(jump_else);
                if let Some(else_b) = else_b {
                    self.statement(else_b, keep)?;
                } else if keep {
                    self.emit_const(Value::Undef);
                }
                if let Some(jump_end) = jump_end {
                    self.patch(jump_end);
                }
            }
            Stmt::While { cond, body } => {
                let start = self.code.len() as i32;
                self.expression(cond)?;
                let jump_end = self.emit(Op::JumpIfFalse(0));
                self.statement(body, false)?;
                self.code.push(Op::Jump(start));
                self.patch(jump_end);
                if keep {
                    self.emit_const(Value::Undef);
                }
            }
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => {
                self.scopes.push(Vec::new());
                if let Some(init) = init {
                    self.statement(init, false)?;
                }
                let start = self.code.len() as i32;
                let jump_end = if let Some(cond) = cond {
                    self.expression(cond)?;
                    Some(self.emit(Op::JumpIfFalse(0)))
                } else {
                    None
                };
                self.statement(body, false)?;
                if let Some(step) = step {
                    self.expression(step)?;
                    self.code.push(Op::Pop);
                }
                self.code.push(Op::Jump(start));
                if let Some(jump_end) = jump_end {
                    self.patch(jump_end);
                }
                self.scopes.pop();
                if keep {
                    self.emit_const(Value::Undef);
                }
            }
        }
        Ok(())
    }

    fn expression(&mut self, expr: &Expr) -> Result<(), Fail> {
        match expr {
            Expr::Num(number) => self.emit_const(Value::Num(*number)),
            Expr::Str(text) => {
                let value = self.alloc_str(text)?;
                self.emit_const(value);
            }
            Expr::Bool(value) => self.emit_const(Value::Bool(*value)),
            Expr::Null => self.emit_const(Value::Null),
            Expr::Undef => self.emit_const(Value::Undef),
            Expr::Ident(name) => match self.locate(name)? {
                Place::Slot(slot) => self.code.push(Op::Load(slot as u16)),
                Place::Global(id) => self.code.push(Op::LoadGlobal(id)),
            },
            Expr::Neg(inner) => {
                self.expression(inner)?;
                self.code.push(Op::Neg);
            }
            Expr::Not(inner) => {
                self.expression(inner)?;
                self.code.push(Op::Not);
            }
            Expr::Binary(Bin::And, left, right) => {
                self.expression(left)?;
                self.code.push(Op::Dup);
                let jump = self.emit(Op::JumpIfFalse(0));
                self.code.push(Op::Pop);
                self.expression(right)?;
                self.patch(jump);
            }
            Expr::Binary(Bin::Or, left, right) => {
                self.expression(left)?;
                self.code.push(Op::Dup);
                self.code.push(Op::Not);
                let jump = self.emit(Op::JumpIfFalse(0));
                self.code.push(Op::Pop);
                self.expression(right)?;
                self.patch(jump);
            }
            Expr::Binary(op, left, right) => {
                self.expression(left)?;
                self.expression(right)?;
                self.code.push(op.opcode());
            }
            Expr::Assign(name, right) => match self.locate(name)? {
                Place::Slot(slot) => {
                    self.expression(right)?;
                    self.code.push(Op::Store(slot as u16));
                }
                Place::Global(id) => {
                    self.expression(right)?;
                    self.code.push(Op::StoreGlobal(id));
                }
            },
            Expr::AssignOp(op, name, right) => {
                let Place::Slot(slot) = self.locate(name)? else {
                    return Err(Fail::Unsupported);
                };
                self.code.push(Op::Load(slot as u16));
                self.expression(right)?;
                self.code.push(op.opcode());
                self.code.push(Op::Store(slot as u16));
            }
            Expr::Update { name, inc, pre } => {
                let Place::Slot(slot) = self.locate(name)? else {
                    return Err(Fail::Unsupported);
                };
                self.code.push(Op::Load(slot as u16));
                if !pre {
                    self.code.push(Op::Dup);
                }
                self.emit_const(Value::Num(1.0));
                self.code.push(if *inc { Op::Add } else { Op::Sub });
                self.code.push(Op::Store(slot as u16));
                if !pre {
                    self.code.push(Op::Pop);
                }
            }
            Expr::Call { callee, args } => {
                if let Expr::Ident(name) = callee.as_ref() {
                    if name == "hostSync" {
                        if args.len() != 2 {
                            return Err(Fail::Unsupported);
                        }
                        self.expression(&args[0])?;
                        self.expression(&args[1])?;
                        self.code.push(Op::HostSync);
                        return Ok(());
                    }
                    if name == "print" {
                        for arg in args {
                            self.expression(arg)?;
                        }
                        self.code.push(Op::Print(args.len() as u16));
                        return Ok(());
                    }
                    if name == "hostCall" {
                        return Err(Fail::Unsupported);
                    }
                }
                self.expression(callee)?;
                for arg in args {
                    self.expression(arg)?;
                }
                self.code.push(Op::Call(args.len() as u16));
            }
            Expr::ReTest(pattern, arg) => {
                let value = self.alloc_str(pattern)?;
                let index = self.consts.len() as u16;
                self.consts.push(value);
                self.expression(arg)?;
                self.code.push(Op::ReTest(index));
            }
        }
        Ok(())
    }

    fn ensure_var(&mut self, name: &str) -> Result<usize, Fail> {
        if let Some(slot) = self.lookup_script(name) {
            if self.slots[slot].kind != Kind::Var {
                return Err(declared(name));
            }
            return Ok(slot);
        }
        self.add_slot(0, name, Kind::Var, true, Value::Undef, false)
    }

    fn declare(&mut self, name: &str, kind: Kind) -> Result<usize, Fail> {
        let depth = self.scopes.len() - 1;
        if self.scope_has(depth, name) {
            return Err(declared(name));
        }
        self.add_slot(depth, name, kind, false, Value::Undef, false)
    }

    fn add_slot(
        &mut self,
        scope: usize,
        name: &str,
        kind: Kind,
        init: bool,
        value: Value,
        opaque: bool,
    ) -> Result<usize, Fail> {
        if self.slots.len() > u16::MAX as usize {
            return Err(Fail::Error("out of memory".to_string()));
        }
        let slot = self.slots.len();
        self.slots.push(Binding {
            name: name.to_string(),
            kind,
            value,
            init,
            opaque,
        });
        self.scopes[scope].push(slot);
        Ok(slot)
    }

    fn emit_functions(&mut self, stmts: &[Stmt]) -> Result<(), Fail> {
        for stmt in stmts {
            if let Stmt::Function { name, params, body } = stmt {
                self.install_function(name, params, body)?;
            }
        }
        Ok(())
    }

    fn install_function(
        &mut self,
        name: &str,
        params: &[String],
        body: &[Stmt],
    ) -> Result<(), Fail> {
        if self.scopes.len() != 1 {
            return Err(Fail::Unsupported);
        }
        let mut forbidden = self.lexical_names.clone();
        for binding in &self.slots {
            if binding.kind != Kind::Var {
                forbidden.push(binding.name.clone());
            }
        }
        let func = compile_function(self.heap, params, body, &forbidden)?;
        if self.functions.len() > u16::MAX as usize {
            return Err(Fail::Error("out of memory".to_string()));
        }
        let id = self.functions.len() as u16;
        self.functions.push(func);
        let slot = self.ensure_var(name)?;
        self.emit_const(Value::Fun(id));
        self.code.push(Op::Store(slot as u16));
        self.code.push(Op::Pop);
        Ok(())
    }

    fn predeclare(&mut self, stmts: &[Stmt]) -> Result<Vec<usize>, Fail> {
        let mut slots = Vec::new();
        for stmt in stmts {
            let Stmt::Var { name, kind, .. } = stmt else {
                continue;
            };
            if *kind == Kind::Var {
                continue;
            }
            if stmts.iter().any(|item| {
                matches!(item, Stmt::Var { name: other, kind: Kind::Var, .. } if other == name)
            }) {
                return Err(declared(name));
            }
            slots.push(self.declare(name, *kind)?);
        }
        Ok(slots)
    }

    fn locate(&mut self, name: &str) -> Result<Place, Fail> {
        if let Some(slot) = self.find_name(name) {
            if self.slots[slot].opaque {
                return Err(Fail::Unsupported);
            }
            return Ok(Place::Slot(slot));
        }
        if self.lexical_names.iter().any(|item| item == name) {
            return Err(Fail::Unsupported);
        }
        if self.names.len() > u16::MAX as usize {
            return Err(Fail::Error("out of memory".to_string()));
        }
        let id = self.names.len() as u16;
        self.names.push(name.to_string());
        Ok(Place::Global(id))
    }

    fn find_name(&self, name: &str) -> Option<usize> {
        for scope in self.scopes.iter().rev() {
            for &slot in scope.iter().rev() {
                if self.slots[slot].name == name {
                    return Some(slot);
                }
            }
        }
        None
    }

    fn innermost(&self, name: &str) -> Option<usize> {
        self.scopes.last().and_then(|scope| {
            scope
                .iter()
                .rev()
                .find(|slot| self.slots[**slot].name == name)
                .copied()
        })
    }

    fn lookup_script(&self, name: &str) -> Option<usize> {
        self.scopes.first().and_then(|scope| {
            scope
                .iter()
                .rev()
                .find(|slot| self.slots[**slot].name == name)
                .copied()
        })
    }

    fn scope_has(&self, depth: usize, name: &str) -> bool {
        self.scopes
            .get(depth)
            .is_some_and(|scope| scope.iter().any(|slot| self.slots[*slot].name == name))
    }

    fn alloc_str(&mut self, text: &str) -> Result<Value, Fail> {
        let roots = Roots {
            stack: &[],
            bindings: &self.slots,
            consts: &self.consts,
            extra: &[],
        };
        self.heap
            .alloc(text.to_string(), &roots)
            .map_err(|_| Fail::Error("out of memory".to_string()))
    }

    fn emit_const(&mut self, value: Value) {
        let index = self.consts.len() as u16;
        self.consts.push(value);
        self.code.push(Op::Const(index));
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

fn compile_function(
    heap: &mut Heap,
    params: &[String],
    body: &[Stmt],
    forbidden: &[String],
) -> Result<Func, Fail> {
    let mut compiler = Compiler {
        heap,
        slots: Vec::new(),
        scopes: vec![Vec::new()],
        code: Vec::new(),
        consts: Vec::new(),
        names: Vec::new(),
        functions: Vec::new(),
        in_function: true,
        lexical_names: forbidden.to_vec(),
    };
    for param in params {
        let slot = compiler.declare(param, Kind::Var)?;
        compiler.slots[slot].init = true;
    }
    for stmt in body {
        compiler.hoist(stmt)?;
    }
    let lexical = compiler.predeclare(body)?;
    for slot in lexical {
        compiler.code.push(Op::Uninit(slot as u16));
    }
    compiler.emit_functions(body)?;
    for stmt in body {
        compiler.statement(stmt, false)?;
    }
    Ok(Func {
        param_count: params.len(),
        code: compiler.code,
        consts: compiler.consts,
        names: compiler.names,
        slots: compiler.slots,
        functions: compiler.functions,
    })
}

fn declared(name: &str) -> Fail {
    Fail::Error(format!(
        "SyntaxError: Identifier '{name}' has already been declared"
    ))
}
