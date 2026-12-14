//! Compile the statement tree to stack bytecode.
//!
//! `var` is hoisted to the script scope and kept after the evaluation. `let`
//! and `const` live only for the evaluation (and for their block). Reading a
//! name that was never declared is a `ReferenceError`.

use super::parse::{Bin, Expr, Prop, PropKey, Stmt};
use super::value::{Binding, Cell, Heap, Kind, Value};
use super::Fail;

/// A script-level `let` or `const` that later evaluations still name.
#[derive(Clone)]
pub struct Lexical {
    pub name: String,
    pub cell: u16,
    pub constant: bool,
}

pub struct Compiled {
    pub code: Vec<Op>,
    pub consts: Vec<Value>,
    pub slots: Vec<Binding>,
    pub names: Vec<String>,
    pub cells: Vec<Cell>,
    pub lexicals: Vec<Lexical>,
}

#[derive(Clone, Copy)]
enum Place {
    Slot(usize),
    Global(u16),
    Cell(u16),
    Box(u16),
    Env(u16),
}

#[derive(Clone, Copy)]
pub enum Op {
    Const(u16),
    Load(u16),
    Store(u16),
    /// A box of this call, by its index in the function's `boxes`.
    LoadBox(u16),
    StoreBox(u16),
    /// The first write of a declaration, which a store before it may not do.
    InitBox(u16),
    /// A box the closure captured, by its index in the closure's environment.
    LoadEnv(u16),
    StoreEnv(u16),
    /// Make a closure from entry `n` of the function's `closures` list.
    MakeClosure(u16),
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
    /// `this`, callee, then arguments are on the stack.
    CallThis(u16),
    Get(u16),
    Set(u16),
    LoadCell(u16),
    StoreCell(u16),
    LooseEq,
    LooseNe,
    NewObject,
    InitProp(u16),
    /// Object, key, value on the stack. The key is a string.
    InitDyn,
    InitGet(u16),
    InitSet(u16),
    /// Turn the value on the stack into a property-key string.
    ToKey,
    /// Suspend an `async` function on the popped value. The result of the
    /// `await` is pushed when it resumes.
    Await,
    /// Pop a value and put it in place of the one now on top: the completion
    /// value of a script, which each value-producing statement replaces.
    SetTop,
    /// `ToNumeric` of the top of the stack: a number, or a BigInt as is.
    ToNumeric,
    /// Add one to, or subtract one from, the top of the stack.
    Inc,
    Dec,
    /// Push the receiver of the running function, coerced as sloppy code does.
    This,
    Return,
}

/// A function body stored for the life of the session. Its id is the index in
/// [`super::Machine`]'s function store, not a per-compilation index.
pub struct Function {
    pub name: String,
    pub param_count: usize,
    /// Slot for each parameter. Duplicate sloppy-mode names share a slot.
    pub param_slots: Vec<usize>,
    pub code: Vec<Op>,
    pub consts: Vec<Value>,
    pub names: Vec<String>,
    pub slots: Vec<Binding>,
    /// The text `toString()` shows. Empty when there is none.
    pub source: String,
    /// An `async` function: a call returns a promise, and `await` suspends.
    pub is_async: bool,
    /// Whether each box of this call is a `const`. Boxes are created per call.
    pub boxes: Vec<bool>,
    /// Nested functions this one makes, with the boxes each captures.
    pub closures: Vec<ClosureSpec>,
}

/// Where a closure's captured box comes from when the closure is made.
#[derive(Clone, Copy)]
pub enum EnvSrc {
    /// A box of the making call.
    Box(u16),
    /// A box the making call's own closure captured.
    Env(u16),
}

#[derive(Clone)]
pub struct ClosureSpec {
    pub func: u16,
    pub env: Vec<EnvSrc>,
}

struct Compiler<'a> {
    heap: &'a mut Heap,
    slots: Vec<Binding>,
    scopes: Vec<Vec<usize>>,
    code: Vec<Op>,
    consts: Vec<Value>,
    names: Vec<String>,
    store: &'a mut Vec<Function>,
    in_function: bool,
    lexical_names: Vec<String>,
    extra: Vec<Value>,
    captures: Vec<(String, u16)>,
    known: Vec<Lexical>,
    cell_base: usize,
    pending_cells: Vec<Cell>,
    /// Names this function reads from the closure that made it, in the order
    /// of its environment.
    envs: Vec<String>,
    /// Slots that are boxes, with the box index each one uses.
    boxed: Vec<(usize, u16)>,
    box_consts: Vec<bool>,
    closures: Vec<ClosureSpec>,
    /// Top-level names QuickJS already declares as a global `let` or `const`.
    /// Only the script's own top level can conflict with them.
    foreign: Vec<String>,
    /// Loops around the code being compiled. A function value made inside one
    /// would be shared by every pass, which JavaScript does not do.
    loops: usize,
}

pub fn compile(
    stmts: &[Stmt],
    heap: &mut Heap,
    existing: &[Binding],
    store: &mut Vec<Function>,
    cell_base: usize,
    live_cells: &[Value],
    known: &[Lexical],
    foreign: &[String],
) -> Result<Compiled, Fail> {
    let mut compiler = Compiler {
        envs: Vec::new(),
        boxed: Vec::new(),
        box_consts: Vec::new(),
        closures: Vec::new(),
        foreign: foreign.to_vec(),
        heap,
        slots: existing.to_vec(),
        scopes: vec![Vec::new()],
        code: Vec::new(),
        consts: Vec::new(),
        names: Vec::new(),
        store,
        in_function: false,
        lexical_names: Vec::new(),
        extra: live_cells.to_vec(),
        captures: Vec::new(),
        known: known.to_vec(),
        cell_base,
        pending_cells: Vec::new(),
        loops: 0,
    };
    for (index, _binding) in existing.iter().enumerate() {
        compiler.scopes[0].push(index);
    }
    for stmt in stmts {
        compiler.hoist(stmt)?;
    }
    let lexical = compiler.predeclare(stmts)?;
    compiler.assign_cells(stmts);
    for slot in lexical {
        compiler.code.push(Op::Uninit(slot as u16));
    }
    compiler.emit_functions(stmts)?;
    if stmts.is_empty() {
        compiler.emit_const(Value::Undef);
    } else {
        // The completion value lives on the stack under each statement, and
        // the statements that have a value replace it.
        compiler.emit_const(Value::Undef);
        for stmt in stmts {
            compiler.statement(stmt, true)?;
        }
    }
    let lexicals = compiler
        .slots
        .iter()
        .filter(|binding| {
            binding.kind != Kind::Var
                && binding.cell.is_some()
                && !compiler.known.iter().any(|item| item.name == binding.name)
        })
        .map(|binding| Lexical {
            name: binding.name.clone(),
            cell: binding.cell.unwrap_or(0),
            constant: binding.kind == Kind::Const,
        })
        .collect();
    Ok(Compiled {
        code: compiler.code,
        consts: compiler.consts,
        slots: compiler.slots,
        names: compiler.names,
        cells: compiler.pending_cells,
        lexicals,
    })
}

impl<'a> Compiler<'a> {
    /// A script-level `var` or function may not reuse the name of a `let` or
    /// `const` an earlier evaluation declared. Inside a function it is a new
    /// local, which is fine.
    fn reject_known_lexical(&self, name: &str) -> Result<(), Fail> {
        let taken = self.known.iter().any(|item| item.name == name)
            || self.foreign.iter().any(|item| item == name);
        if !self.in_function && taken {
            return Err(declared(name));
        }
        Ok(())
    }

    fn hoist(&mut self, stmt: &Stmt) -> Result<(), Fail> {
        match stmt {
            Stmt::Var {
                name,
                kind: Kind::Var,
                ..
            } => {
                self.reject_known_lexical(name)?;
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
                self.reject_known_lexical(name)?;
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
                } else {
                    if let Some(init) = init {
                        self.expression(init)?;
                    } else {
                        self.emit_const(Value::Undef);
                    }
                    self.emit_store_slot(slot);
                    self.code.push(Op::Pop);
                }
            }
            Stmt::Function { .. } => {
                if self.scopes.len() != 1 {
                    return Err(Fail::Unsupported);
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
                self.code.push(if keep { Op::SetTop } else { Op::Pop });
            }
            Stmt::Block(items) => {
                self.scopes.push(Vec::new());
                let lexical = self.predeclare(items)?;
                for slot in lexical {
                    self.code.push(Op::Uninit(slot as u16));
                }
                for item in items {
                    self.statement(item, keep)?;
                }
                self.scopes.pop();
            }
            Stmt::If {
                cond,
                then_b,
                else_b,
            } => {
                // An `if` has the value of its branch, or undefined: it replaces
                // whatever came before.
                self.reset_completion(keep);
                self.expression(cond)?;
                let jump_else = self.emit(Op::JumpIfFalse(0));
                self.statement(then_b, keep)?;
                let jump_end = else_b.as_ref().map(|_| self.emit(Op::Jump(0)));
                self.patch(jump_else);
                if let Some(else_b) = else_b {
                    self.statement(else_b, keep)?;
                }
                if let Some(jump_end) = jump_end {
                    self.patch(jump_end);
                }
            }
            Stmt::While { cond, body } => {
                // The compiler is dropped on any error, so the count needs no
                // unwinding.
                self.reset_completion(keep);
                self.loops += 1;
                let start = self.code.len() as i32;
                self.expression(cond)?;
                let jump_end = self.emit(Op::JumpIfFalse(0));
                self.statement(body, keep)?;
                self.code.push(Op::Jump(start));
                self.loops -= 1;
                self.patch(jump_end);
            }
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => {
                self.reset_completion(keep);
                self.scopes.push(Vec::new());
                if let Some(init) = init {
                    self.statement(init, false)?;
                }
                self.loops += 1;
                let start = self.code.len() as i32;
                let jump_end = if let Some(cond) = cond {
                    self.expression(cond)?;
                    Some(self.emit(Op::JumpIfFalse(0)))
                } else {
                    None
                };
                self.statement(body, keep)?;
                if let Some(step) = step {
                    self.expression(step)?;
                    self.code.push(Op::Pop);
                }
                self.code.push(Op::Jump(start));
                self.loops -= 1;
                if let Some(jump_end) = jump_end {
                    self.patch(jump_end);
                }
                self.scopes.pop();
            }
        }
        Ok(())
    }

    /// Set the completion value to undefined, for a statement that has one.
    fn reset_completion(&mut self, keep: bool) {
        if keep {
            self.emit_const(Value::Undef);
            self.code.push(Op::SetTop);
        }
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
            Expr::Ident(name) => {
                let place = self.locate(name)?;
                self.emit_load(place);
            }
            Expr::Neg(inner) => {
                self.expression(inner)?;
                self.code.push(Op::Neg);
            }
            Expr::Await(inner) => {
                self.expression(inner)?;
                self.code.push(Op::Await);
            }
            Expr::Not(inner) => {
                self.expression(inner)?;
                self.code.push(Op::Not);
            }
            Expr::Cond(cond, then, other) => {
                self.expression(cond)?;
                let jump_else = self.emit(Op::JumpIfFalse(0));
                self.expression(then)?;
                let jump_end = self.emit(Op::Jump(0));
                self.patch(jump_else);
                self.expression(other)?;
                self.patch(jump_end);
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
            Expr::Assign(name, right) => {
                let place = self.locate(name)?;
                self.expression(right)?;
                self.emit_store(place);
            }
            Expr::AssignOp(op, name, right) => {
                let place = self.locate(name)?;
                if matches!(place, Place::Global(_)) {
                    return Err(Fail::Unsupported);
                }
                self.emit_load(place);
                self.expression(right)?;
                self.code.push(op.opcode());
                self.emit_store(place);
            }
            Expr::Update { name, inc, pre } => {
                let place = self.locate(name)?;
                if matches!(place, Place::Global(_)) {
                    return Err(Fail::Unsupported);
                }
                self.emit_load(place);
                if !pre {
                    // The result is the old value converted, not the raw one.
                    self.code.push(Op::ToNumeric);
                    self.code.push(Op::Dup);
                }
                self.code.push(if *inc { Op::Inc } else { Op::Dec });
                self.emit_store(place);
                if !pre {
                    self.code.push(Op::Pop);
                }
            }
            Expr::This => {
                if !self.in_function {
                    // At script level `this` is the global object, and a
                    // function called later may see a different receiver.
                    return Err(Fail::Unsupported);
                }
                self.code.push(Op::This);
            }
            Expr::Object(props) => {
                self.code.push(Op::NewObject);
                for prop in props {
                    self.code.push(Op::Dup);
                    match prop {
                        Prop::Data(PropKey::Name(key), value) => {
                            self.expression(value)?;
                            let id = self.intern(key)?;
                            self.code.push(Op::InitProp(id));
                        }
                        Prop::Data(PropKey::Computed(key), value) => {
                            self.expression(key)?;
                            self.code.push(Op::ToKey);
                            self.expression(value)?;
                            self.code.push(Op::InitDyn);
                        }
                        Prop::Method {
                            name,
                            params,
                            body,
                            source,
                            is_async,
                        } => {
                            let id =
                                self.literal_function(name, params, body, source, *is_async)?;
                            self.emit_const(Value::Fun(id));
                            let key = self.intern(name)?;
                            self.code.push(Op::InitProp(key));
                        }
                        Prop::Get { name, body, source } => {
                            let id =
                                self.literal_function(&format!("get {name}"), &[], body, source, false)?;
                            self.emit_const(Value::Fun(id));
                            let key = self.intern(name)?;
                            self.code.push(Op::InitGet(key));
                        }
                        Prop::Set {
                            name,
                            param,
                            body,
                            source,
                        } => {
                            let id = self.literal_function(
                                &format!("set {name}"),
                                std::slice::from_ref(param),
                                body,
                                source,
                                false,
                            )?;
                            self.emit_const(Value::Fun(id));
                            let key = self.intern(name)?;
                            self.code.push(Op::InitSet(key));
                        }
                    }
                }
            }
            Expr::Call { callee, args } => {
                if let Expr::Get { object, name } = callee.as_ref() {
                    self.expression(object)?;
                    self.code.push(Op::Dup);
                    let id = self.intern(name)?;
                    self.code.push(Op::Get(id));
                    for arg in args {
                        self.expression(arg)?;
                    }
                    self.code.push(Op::CallThis(args.len() as u16));
                } else {
                    self.expression(callee)?;
                    for arg in args {
                        self.expression(arg)?;
                    }
                    self.code.push(Op::Call(args.len() as u16));
                }
            }
            Expr::Get { object, name } => {
                self.expression(object)?;
                let id = self.intern(name)?;
                self.code.push(Op::Get(id));
            }
            Expr::Set {
                object,
                name,
                value,
            } => {
                self.expression(object)?;
                self.expression(value)?;
                let id = self.intern(name)?;
                self.code.push(Op::Set(id));
            }
            Expr::Void(inner) => {
                self.expression(inner)?;
                self.code.push(Op::Pop);
                self.emit_const(Value::Undef);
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
            dirty: false,
            live: false,
            cell: None,
        });
        self.scopes[scope].push(slot);
        Ok(slot)
    }

    fn emit_functions(&mut self, stmts: &[Stmt]) -> Result<(), Fail> {
        for stmt in stmts {
            if let Stmt::Function {
                name,
                params,
                body,
                source,
                is_async,
            } = stmt
            {
                self.install_function(name, params, body, source, *is_async)?;
            }
        }
        Ok(())
    }

    fn install_function(
        &mut self,
        name: &str,
        params: &[String],
        body: &[Stmt],
        source: &str,
        is_async: bool,
    ) -> Result<(), Fail> {
        if self.in_function {
            return self.install_nested(name, params, body, source, is_async);
        }
        let id = self.build_function(name, params, body, &[])?;
        self.store[id as usize].source = source.to_string();
        self.store[id as usize].is_async = is_async;
        let slot = self.ensure_var(name)?;
        self.emit_const(Value::Fun(id));
        self.emit_store_slot(slot);
        self.code.push(Op::Pop);
        Ok(())
    }

    /// A function declared inside a function body. When it captures nothing it
    /// is a plain function value. Otherwise it is made each time the body runs,
    /// over the boxes it captures.
    fn install_nested(
        &mut self,
        name: &str,
        params: &[String],
        body: &[Stmt],
        source: &str,
        is_async: bool,
    ) -> Result<(), Fail> {
        let mut locals = params.to_vec();
        bind_locals(body, &mut locals);
        let mut provided = self.envs.clone();
        for (slot, _) in &self.boxed {
            provided.push(self.slots[*slot].name.clone());
        }
        let mut needed = Vec::new();
        free_names(body, &locals, &provided, &mut needed);
        let mut env = Vec::with_capacity(needed.len());
        for item in &needed {
            let boxed = self
                .boxed
                .iter()
                .find(|(slot, _)| self.slots[*slot].name == *item)
                .map(|(_, index)| *index);
            let source_of = match boxed {
                Some(index) => EnvSrc::Box(index),
                None => {
                    let index = self
                        .envs
                        .iter()
                        .position(|known| known == item)
                        .ok_or_else(oom)?;
                    EnvSrc::Env(index as u16)
                }
            };
            env.push(source_of);
        }
        let id = self.build_function(name, params, body, &needed)?;
        self.store[id as usize].source = source.to_string();
        self.store[id as usize].is_async = is_async;
        let slot = self.ensure_var(name)?;
        if env.is_empty() {
            self.emit_const(Value::Fun(id));
        } else {
            let spec = self.closures.len();
            if spec > u16::MAX as usize {
                return Err(Fail::Error("out of memory".to_string()));
            }
            self.closures.push(ClosureSpec { func: id, env });
            self.code.push(Op::MakeClosure(spec as u16));
        }
        self.emit_store_slot(slot);
        self.code.push(Op::Pop);
        Ok(())
    }

    /// A function value written inside an object literal. JavaScript makes a
    /// new function object each time the literal runs. Here the value is fixed
    /// at compile time, so the literal must run at most once per compile: not
    /// inside a function body or a loop, and not in a nested block.
    fn literal_function(
        &mut self,
        name: &str,
        params: &[String],
        body: &[Stmt],
        source: &str,
        is_async: bool,
    ) -> Result<u16, Fail> {
        if self.in_function || self.loops > 0 {
            return Err(Fail::Unsupported);
        }
        let id = self.build_function(name, params, body, &[])?;
        self.store[id as usize].source = source.to_string();
        self.store[id as usize].is_async = is_async;
        Ok(id)
    }

    fn build_function(
        &mut self,
        name: &str,
        params: &[String],
        body: &[Stmt],
        envs: &[String],
    ) -> Result<u16, Fail> {
        if self.scopes.len() != 1 {
            return Err(Fail::Unsupported);
        }
        let mut forbidden = self.lexical_names.clone();
        for binding in &self.slots {
            if binding.cell.is_some() {
                continue;
            }
            if self.in_function || binding.kind != Kind::Var {
                forbidden.push(binding.name.clone());
            }
        }
        let mut captures = self.captures.clone();
        captures.retain(|(name, _)| !self.slots.iter().any(|binding| binding.name == *name));
        let mut known = self.known.clone();
        known.retain(|item| !self.slots.iter().any(|binding| binding.name == item.name));
        for binding in &self.slots {
            if let Some(cell) = binding.cell {
                if !captures.iter().any(|(item, _)| item == &binding.name) {
                    captures.push((binding.name.clone(), cell));
                }
            }
        }
        let mut parent = self.extra.clone();
        for binding in &self.slots {
            parent.push(binding.value);
        }
        parent.extend_from_slice(&self.consts);
        let func = compile_function(
            self.heap, self.store, name, params, body, &forbidden, &parent, captures, known,
            envs,
        )?;
        if self.store.len() >= i16::MAX as usize {
            return Err(Fail::Error("out of memory".to_string()));
        }
        let id = self.store.len() as u16;
        self.store.push(func);
        Ok(id)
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
            if !self.in_function
                && (self.known.iter().any(|item| item.name == *name)
                    || self.foreign.iter().any(|item| item == name))
            {
                return Err(declared(name));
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

    fn intern(&mut self, name: &str) -> Result<u16, Fail> {
        if self.names.len() > u16::MAX as usize {
            return Err(Fail::Error("out of memory".to_string()));
        }
        let id = self.names.len() as u16;
        self.names.push(name.to_string());
        Ok(id)
    }

    fn emit_load(&mut self, place: Place) {
        match place {
            Place::Slot(slot) => self.code.push(Op::Load(slot as u16)),
            Place::Global(id) => self.code.push(Op::LoadGlobal(id)),
            Place::Cell(id) => self.code.push(Op::LoadCell(id)),
            Place::Box(index) => self.code.push(Op::LoadBox(index)),
            Place::Env(index) => self.code.push(Op::LoadEnv(index)),
        }
    }

    fn emit_store(&mut self, place: Place) {
        match place {
            Place::Slot(slot) => self.code.push(Op::Store(slot as u16)),
            Place::Global(id) => self.code.push(Op::StoreGlobal(id)),
            Place::Cell(id) => self.code.push(Op::StoreCell(id)),
            Place::Box(index) => self.code.push(Op::StoreBox(index)),
            Place::Env(index) => self.code.push(Op::StoreEnv(index)),
        }
    }

    fn emit_store_slot(&mut self, slot: usize) {
        if let Some(cell) = self.slots[slot].cell {
            self.code.push(Op::StoreCell(cell));
        } else if let Some(index) = self.box_of(slot) {
            self.code.push(Op::InitBox(index));
        } else {
            self.code.push(Op::Store(slot as u16));
        }
    }

    fn emit_load_slot(&mut self, slot: usize) {
        if let Some(index) = self.box_of(slot) {
            self.code.push(Op::LoadBox(index));
        } else {
            self.code.push(Op::Load(slot as u16));
        }
    }

    fn box_of(&self, slot: usize) -> Option<u16> {
        self.boxed
            .iter()
            .find(|(item, _)| *item == slot)
            .map(|(_, index)| *index)
    }

    fn assign_cells(&mut self, stmts: &[Stmt]) {
        let lexical: Vec<String> = self
            .slots
            .iter()
            .filter(|binding| binding.kind != Kind::Var)
            .map(|binding| binding.name.clone())
            .collect();
        let mut found = Vec::new();
        for stmt in stmts {
            let Stmt::Function { params, body, .. } = stmt else {
                continue;
            };
            let mut locals = params.clone();
            bind_locals(body, &mut locals);
            free_names(body, &locals, &lexical, &mut found);
        }
        for name in found {
            self.ensure_cell(&name);
        }
        for stmt in stmts {
            let Stmt::Var { name, kind, .. } = stmt else {
                continue;
            };
            if *kind != Kind::Var {
                self.ensure_cell(name);
            }
        }
    }

    fn ensure_cell(&mut self, name: &str) {
        let Some(slot) = self.slots.iter().position(|binding| {
            binding.name == name && binding.kind != Kind::Var && binding.cell.is_none()
        }) else {
            return;
        };
        let id = (self.cell_base + self.pending_cells.len()) as u16;
        let constant = self.slots[slot].kind == Kind::Const;
        self.slots[slot].cell = Some(id);
        self.pending_cells.push(Cell {
            value: None,
            constant,
            init: false,
        });
    }

    fn locate(&mut self, name: &str) -> Result<Place, Fail> {
        if let Some(slot) = self.find_name(name) {
            if self.slots[slot].opaque {
                return Err(Fail::Unsupported);
            }
            if let Some(cell) = self.slots[slot].cell {
                return Ok(Place::Cell(cell));
            }
            if let Some(index) = self.box_of(slot) {
                return Ok(Place::Box(index));
            }
            return Ok(Place::Slot(slot));
        }
        if let Some(index) = self.envs.iter().position(|item| item == name) {
            return Ok(Place::Env(index as u16));
        }
        if let Some((_, cell)) = self.captures.iter().find(|(item, _)| item == name) {
            return Ok(Place::Cell(*cell));
        }
        if let Some(item) = self.known.iter().find(|item| item.name == name) {
            return Ok(Place::Cell(item.cell));
        }
        if self.lexical_names.iter().any(|item| item == name) {
            return Err(Fail::Unsupported);
        }
        if self.in_function && name == "arguments" {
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
        let mut roots = Vec::new();
        for binding in &self.slots {
            roots.push(binding.value);
        }
        roots.extend_from_slice(&self.consts);
        roots.extend_from_slice(&self.extra);
        for func in self.store.iter() {
            roots.extend_from_slice(&func.consts);
        }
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
            Bin::LooseEq => Op::LooseEq,
            Bin::LooseNe => Op::LooseNe,
            Bin::And | Bin::Or => Op::Add,
        }
    }
}

fn bind_locals(stmts: &[Stmt], locals: &mut Vec<String>) {
    for stmt in stmts {
        match stmt {
            Stmt::Var { name, .. } | Stmt::Function { name, .. } => locals.push(name.clone()),
            Stmt::Block(items) => bind_locals(items, locals),
            Stmt::If { then_b, else_b, .. } => {
                bind_locals(std::slice::from_ref(then_b.as_ref()), locals);
                if let Some(else_b) = else_b {
                    bind_locals(std::slice::from_ref(else_b.as_ref()), locals);
                }
            }
            Stmt::While { body, .. } => bind_locals(std::slice::from_ref(body.as_ref()), locals),
            Stmt::For { init, body, .. } => {
                if let Some(init) = init {
                    bind_locals(std::slice::from_ref(init.as_ref()), locals);
                }
                bind_locals(std::slice::from_ref(body.as_ref()), locals);
            }
            Stmt::Expr(_) | Stmt::Return(_) => {}
        }
    }
}

fn free_names(stmts: &[Stmt], locals: &[String], lexical: &[String], out: &mut Vec<String>) {
    for stmt in stmts {
        match stmt {
            Stmt::Var { init, .. } => {
                if let Some(init) = init {
                    free_expr(init, locals, lexical, out);
                }
            }
            Stmt::Expr(expr) | Stmt::Return(Some(expr)) => free_expr(expr, locals, lexical, out),
            Stmt::Return(None) => {}
            Stmt::Block(items) => free_names(items, locals, lexical, out),
            Stmt::If {
                cond,
                then_b,
                else_b,
            } => {
                free_expr(cond, locals, lexical, out);
                free_names(std::slice::from_ref(then_b.as_ref()), locals, lexical, out);
                if let Some(else_b) = else_b {
                    free_names(std::slice::from_ref(else_b.as_ref()), locals, lexical, out);
                }
            }
            Stmt::While { cond, body } => {
                free_expr(cond, locals, lexical, out);
                free_names(std::slice::from_ref(body.as_ref()), locals, lexical, out);
            }
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => {
                if let Some(init) = init {
                    free_names(std::slice::from_ref(init.as_ref()), locals, lexical, out);
                }
                if let Some(cond) = cond {
                    free_expr(cond, locals, lexical, out);
                }
                if let Some(step) = step {
                    free_expr(step, locals, lexical, out);
                }
                free_names(std::slice::from_ref(body.as_ref()), locals, lexical, out);
            }
            Stmt::Function { params, body, .. } => {
                let mut inner = locals.to_vec();
                inner.extend(params.iter().cloned());
                bind_locals(body, &mut inner);
                free_names(body, &inner, lexical, out);
            }
        }
    }
}

fn note_free(name: &str, locals: &[String], lexical: &[String], out: &mut Vec<String>) {
    if locals.iter().any(|item| item == name) || !lexical.iter().any(|item| item == name) {
        return;
    }
    if !out.iter().any(|item| item == name) {
        out.push(name.to_string());
    }
}

fn free_expr(expr: &Expr, locals: &[String], lexical: &[String], out: &mut Vec<String>) {
    match expr {
        Expr::Ident(name) | Expr::Update { name, .. } => note_free(name, locals, lexical, out),
        Expr::Num(_) | Expr::Str(_) | Expr::Bool(_) | Expr::Null | Expr::Undef => {}
        Expr::Neg(inner) | Expr::Not(inner) | Expr::Void(inner) | Expr::Await(inner) => {
            free_expr(inner, locals, lexical, out)
        }
        Expr::Binary(_, left, right) => {
            free_expr(left, locals, lexical, out);
            free_expr(right, locals, lexical, out);
        }
        Expr::Cond(cond, then, other) => {
            free_expr(cond, locals, lexical, out);
            free_expr(then, locals, lexical, out);
            free_expr(other, locals, lexical, out);
        }
        Expr::Assign(name, right) | Expr::AssignOp(_, name, right) => {
            note_free(name, locals, lexical, out);
            free_expr(right, locals, lexical, out);
        }
        Expr::ReTest(_, right) => free_expr(right, locals, lexical, out),
        Expr::Call { callee, args } => {
            free_expr(callee, locals, lexical, out);
            for arg in args {
                free_expr(arg, locals, lexical, out);
            }
        }
        Expr::Get { object, .. } => free_expr(object, locals, lexical, out),
        Expr::Set { object, value, .. } => {
            free_expr(object, locals, lexical, out);
            free_expr(value, locals, lexical, out);
        }
        Expr::This => {}
        Expr::Object(props) => {
            for prop in props {
                match prop {
                    Prop::Data(key, value) => {
                        if let PropKey::Computed(key) = key {
                            free_expr(key, locals, lexical, out);
                        }
                        free_expr(value, locals, lexical, out);
                    }
                    // A method body naming a script `let` is compiled as
                    // `Unsupported`, so it needs no cell.
                    Prop::Method { .. } | Prop::Get { .. } | Prop::Set { .. } => {}
                }
            }
        }
    }
}

fn compile_function(
    heap: &mut Heap,
    store: &mut Vec<Function>,
    name: &str,
    params: &[String],
    body: &[Stmt],
    forbidden: &[String],
    parent: &[Value],
    captures: Vec<(String, u16)>,
    known: Vec<Lexical>,
    envs: &[String],
) -> Result<Function, Fail> {
    // This body's own `let`, `const` and function names. A nested function that
    // reads one of them shares it through a box, made per call.
    let mut candidates: Vec<String> = Vec::new();
    for stmt in body {
        match stmt {
            Stmt::Var { name, kind, .. } if *kind != Kind::Var => candidates.push(name.clone()),
            Stmt::Function { name, .. } => candidates.push(name.clone()),
            _ => {}
        }
    }
    let mut provided = candidates.clone();
    provided.extend(envs.iter().cloned());
    let mut boxed_names: Vec<String> = Vec::new();
    for stmt in body {
        let Stmt::Function {
            params: inner_params,
            body: inner_body,
            ..
        } = stmt
        else {
            continue;
        };
        let mut locals = inner_params.clone();
        bind_locals(inner_body, &mut locals);
        let mut used = Vec::new();
        free_names(inner_body, &locals, &provided, &mut used);
        for name in used {
            if candidates.contains(&name) && !boxed_names.contains(&name) {
                boxed_names.push(name);
            }
        }
    }
    let mut compiler = Compiler {
        envs: envs.to_vec(),
        boxed: Vec::new(),
        box_consts: Vec::new(),
        closures: Vec::new(),
        heap,
        slots: Vec::new(),
        scopes: vec![Vec::new()],
        code: Vec::new(),
        consts: Vec::new(),
        names: Vec::new(),
        store,
        in_function: true,
        lexical_names: forbidden.to_vec(),
        extra: parent.to_vec(),
        captures,
        known,
        foreign: Vec::new(),
        cell_base: 0,
        pending_cells: Vec::new(),
        loops: 0,
    };
    let mut param_slots = Vec::with_capacity(params.len());
    for param in params {
        let slot = if let Some(existing) = compiler
            .slots
            .iter()
            .position(|binding| binding.name == *param)
        {
            existing
        } else {
            let slot = compiler.declare(param, Kind::Var)?;
            compiler.slots[slot].init = true;
            slot
        };
        param_slots.push(slot);
    }
    for stmt in body {
        compiler.hoist(stmt)?;
    }
    let lexical = compiler.predeclare(body)?;
    for slot in lexical {
        compiler.code.push(Op::Uninit(slot as u16));
    }
    for name in &boxed_names {
        let slot = compiler.find_name(name).ok_or_else(oom)?;
        let index = compiler.box_consts.len() as u16;
        let constant = compiler.slots[slot].kind == Kind::Const;
        compiler.box_consts.push(constant);
        compiler.boxed.push((slot, index));
    }
    compiler.emit_functions(body)?;
    for stmt in body {
        compiler.statement(stmt, false)?;
    }
    Ok(Function {
        name: name.to_string(),
        param_count: params.len(),
        param_slots,
        code: compiler.code,
        consts: compiler.consts,
        names: compiler.names,
        slots: compiler.slots,
        source: String::new(),
        is_async: false,
        boxes: compiler.box_consts,
        closures: compiler.closures,
    })
}

fn declared(name: &str) -> Fail {
    Fail::Error(format!(
        "SyntaxError: Identifier '{name}' has already been declared"
    ))
}

fn oom() -> Fail {
    Fail::Error("out of memory".to_string())
}
