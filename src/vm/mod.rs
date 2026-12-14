//! Rust statement machine. Only [`EvalResult::Unsupported`] falls back to QuickJS.

mod compile;
mod interp;
mod parse;
mod token;
mod value;

use std::sync::atomic::{AtomicU32, Ordering};

use value::{Binding, Cell, Coroutine, Frame, Kind};
pub use value::{HostFn, Value};

static EVALS: AtomicU32 = AtomicU32::new(0);
static SWEPT: AtomicU32 = AtomicU32::new(0);

pub enum Outcome {
    Json(Vec<u8>),
    Undefined,
}

pub enum EvalResult {
    Unsupported,
    Done(Outcome),
    Error(String),
    /// The result is a QuickJS value held at this id.
    Held(u32),
}

pub enum Fail {
    Unsupported,
    Error(String),
    /// A QuickJS exception kept in the held-value table.
    Thrown(u32),
    /// An `async` call parked at an `await`. Only the call that suspended sees
    /// it, and its frame is already saved.
    Suspended,
}

pub struct Budget {
    pub steps: u32,
    pub limit: u32,
    pub effects: bool,
}

/// Boxes and closures allocated before the first collection.
const BOX_LIMIT: usize = 1024;

/// A box a closure or a call shares: one `let`, `const` or function name.
pub struct BoxCell {
    pub cell: Cell,
    pub used: bool,
}

/// A function made inside a call. `env` holds the boxes it captured.
pub struct ClosureRec {
    pub func: u16,
    pub env: Vec<u32>,
    pub used: bool,
    /// Handed to QuickJS. A function QuickJS holds is never collected.
    pub pinned: bool,
}

pub struct Machine {
    heap: value::Heap,
    /// Boxes for captured bindings, by id. A free entry has `used` false.
    boxes: Vec<BoxCell>,
    closures: Vec<ClosureRec>,
    /// Free entries of `boxes` and `closures`, so a new one needs no scan.
    free_boxes: Vec<u32>,
    free_closures: Vec<u32>,
    /// Boxes and closures made since the last collection.
    allocs: usize,
    box_limit: usize,
    bindings: Vec<Binding>,
    functions: Vec<compile::Function>,
    frames: Vec<Frame>,
    /// `async` calls waiting on an `await`, by id. A free entry is `None`.
    coroutines: Vec<Option<Coroutine>>,
    free_coroutines: Vec<u32>,
    live_consts: Vec<Value>,
    cells: Vec<Cell>,
    /// Script `let` and `const` names that later evaluations still resolve.
    lexicals: Vec<compile::Lexical>,
    /// Cell values from before this evaluation. Kept live until it commits or rolls back.
    rollback: Vec<Value>,
    budget: Budget,
    /// Address of the native stack when the outermost call began, to tell how
    /// much of it nested calls have used.
    stack_base: usize,
}

impl Machine {
    pub fn new(limit: usize) -> Self {
        let mut machine = Self {
            heap: value::Heap::new(limit),
            boxes: Vec::new(),
            closures: Vec::new(),
            free_boxes: Vec::new(),
            free_closures: Vec::new(),
            allocs: 0,
            box_limit: BOX_LIMIT,
            bindings: Vec::new(),
            functions: Vec::new(),
            frames: Vec::new(),
            coroutines: Vec::new(),
            free_coroutines: Vec::new(),
            live_consts: Vec::new(),
            cells: Vec::new(),
            lexicals: Vec::new(),
            rollback: Vec::new(),
            stack_base: 0,
            budget: Budget {
                steps: 0,
                limit: 50_000_000,
                effects: false,
            },
        };
        machine.set_binding("hostSync", Value::Host(HostFn::Sync), false);
        machine.set_binding("print", Value::Host(HostFn::Print), false);
        machine.set_binding("hostCall", Value::Host(HostFn::Call), false);
        machine
    }

    pub fn set_f64(&mut self, name: &str, number: f64) {
        self.set_binding(name, Value::Num(number), false);
    }

    pub fn set_json(&mut self, name: &str, bytes: &[u8]) -> bool {
        match classify_json(bytes) {
            HostJson::Null => self.set_binding(name, Value::Null, false),
            HostJson::Bool(value) => self.set_binding(name, Value::Bool(value), false),
            HostJson::Num(value) => self.set_binding(name, Value::Num(value), false),
            HostJson::Text(text) => {
                let Ok(value) = self.alloc_text(text, &[]) else {
                    return false;
                };
                self.set_binding(name, value, false);
            }
            HostJson::Opaque => self.set_binding(name, Value::Undef, true),
            HostJson::Invalid => return false,
        }
        true
    }

    /// `foreign` says whether QuickJS already declares a global lexical of that
    /// name. A top-level declaration of one is a SyntaxError here too.
    pub fn eval(
        &mut self,
        session: u32,
        source: &[u8],
        foreign: &dyn Fn(&str) -> bool,
    ) -> EvalResult {
        if let Err(Fail::Error(text)) = self.refresh(session) {
            return EvalResult::Error(text);
        }
        let Ok(text) = std::str::from_utf8(source) else {
            return EvalResult::Unsupported;
        };
        let stmts = match parse::parse(text) {
            Ok(stmts) => stmts,
            Err(Fail::Unsupported | Fail::Suspended) => return EvalResult::Unsupported,
            Err(Fail::Error(text)) => return EvalResult::Error(text),
            Err(Fail::Thrown(id)) => {
                return EvalResult::Error(unsafe { crate::describe_thrown(session, id) });
            }
        };
        let mut foreign_names: Vec<String> = Vec::new();
        for stmt in &stmts {
            let (parse::Stmt::Var { name, .. } | parse::Stmt::Function { name, .. }) = stmt else {
                continue;
            };
            if !foreign_names.contains(name) && foreign(name) {
                foreign_names.push(name.clone());
            }
        }
        let mark = self.functions.len();
        let cell_mark = self.cells.len();
        let live_cells: Vec<Value> = self.cells.iter().filter_map(|cell| cell.value).collect();
        let compiled = match compile::compile(
            &stmts,
            &mut self.heap,
            &self.bindings,
            &mut self.functions,
            cell_mark,
            &live_cells,
            &self.lexicals,
            &foreign_names,
        ) {
            Ok(compiled) => compiled,
            Err(error) => {
                self.functions.truncate(mark);
                return match error {
                    Fail::Unsupported | Fail::Suspended => EvalResult::Unsupported,
                    Fail::Error(text) => EvalResult::Error(text),
                    Fail::Thrown(id) => {
                        EvalResult::Error(unsafe { crate::describe_thrown(session, id) })
                    }
                };
            }
        };
        let before = self.heap.swept;
        let saved_cells = self.cells.clone();
        self.rollback = saved_cells.iter().filter_map(|cell| cell.value).collect();
        let executed = interp::run(self, &compiled, session);
        let value = match executed.value {
            Ok(value) => value,
            Err(Fail::Unsupported) if self.budget.effects => {
                self.rollback.clear();
                self.keep_vars(executed.bindings);
                return EvalResult::Error("cannot fall back after a host effect".to_string());
            }
            Err(Fail::Unsupported) => {
                // No host effect, so this compile's functions were not handed to
                // JavaScript. Drop them or a later fallback fills the id cap.
                // Restore cells too: a write to an existing closure ran before
                // the unsupported operation, and QuickJS will run it again.
                self.functions.truncate(mark);
                self.cells.clone_from(&saved_cells);
                self.rollback.clear();
                return EvalResult::Unsupported;
            }
            Err(Fail::Suspended) => {
                self.rollback.clear();
                self.keep_vars(executed.bindings);
                return EvalResult::Error("a script cannot wait here".to_string());
            }
            Err(Fail::Error(text)) => {
                self.rollback.clear();
                self.keep_vars(executed.bindings);
                return EvalResult::Error(text);
            }
            Err(Fail::Thrown(id)) => {
                self.rollback.clear();
                self.keep_vars(executed.bindings);
                return EvalResult::Error(unsafe { crate::describe_thrown(session, id) });
            }
        };
        if let Value::Opaque(id) = value {
            self.lexicals.extend(compiled.lexicals);
            self.rollback.clear();
            self.keep_vars(executed.bindings);
            let roots = self.root_values(&[value]);
            self.heap.gc(&roots);
            SWEPT.fetch_add(self.heap.swept.saturating_sub(before), Ordering::Relaxed);
            EVALS.fetch_add(1, Ordering::Relaxed);
            return EvalResult::Held(id);
        }
        let rendered = match value::render(&self.heap, value) {
            value::Rendered::Undefined => Outcome::Undefined,
            value::Rendered::Json(bytes) => Outcome::Json(bytes),
            value::Rendered::Unsupported => {
                if self.budget.effects {
                    self.rollback.clear();
                    self.keep_vars(executed.bindings);
                    return EvalResult::Error("cannot fall back after a host effect".to_string());
                }
                self.functions.truncate(mark);
                self.cells.clone_from(&saved_cells);
                self.rollback.clear();
                return EvalResult::Unsupported;
            }
        };
        self.lexicals.extend(compiled.lexicals);
        self.rollback.clear();
        self.keep_vars(executed.bindings);
        let roots = self.root_values(&[value]);
        self.heap.gc(&roots);
        SWEPT.fetch_add(self.heap.swept.saturating_sub(before), Ordering::Relaxed);
        EVALS.fetch_add(1, Ordering::Relaxed);
        EvalResult::Done(rendered)
    }

    fn keep_vars(&mut self, slots: Vec<Binding>) {
        self.bindings = slots
            .into_iter()
            .filter(|binding| binding.kind == Kind::Var)
            .collect();
    }

    /// Script `let` and `const` bindings: name, whether constant, and the value
    /// when the binding is initialized.
    pub fn lexical_values(&self) -> Vec<(String, bool, Option<Value>)> {
        self.lexicals
            .iter()
            .filter_map(|lexical| {
                let cell = self.cells.get(lexical.cell as usize)?;
                let value = if cell.init { cell.value } else { None };
                Some((lexical.name.clone(), lexical.constant, value))
            })
            .collect()
    }

    /// Store a value QuickJS wrote into a script `let`. `Err` when the name is
    /// not a binding here or the value does not fit the heap.
    pub fn store_lexical(&mut self, name: &str, value: Value) -> Result<(), ()> {
        let cell = self
            .lexicals
            .iter()
            .find(|lexical| lexical.name == name && !lexical.constant)
            .map(|lexical| lexical.cell as usize)
            .ok_or(())?;
        let slot = self.cells.get_mut(cell).ok_or(())?;
        slot.value = Some(value);
        slot.init = true;
        Ok(())
    }

    pub fn mark_opaque(&mut self, name: &str) {
        self.set_binding(name, Value::Undef, true);
    }

    pub fn export_vars(&self) -> Vec<(String, Value)> {
        self.bindings
            .iter()
            .filter(|binding| {
                binding.kind == Kind::Var
                    && binding.init
                    && !binding.opaque
                    && binding.dirty
                    && !binding.live
                    && !matches!(binding.value, Value::Host(_))
            })
            .map(|binding| (binding.name.clone(), binding.value))
            .collect()
    }

    pub fn string(&self, id: u32) -> &str {
        self.heap.text(id)
    }

    pub fn alloc_text(&mut self, text: String, extra: &[Value]) -> Result<Value, ()> {
        let roots = self.root_values(extra);
        self.heap.alloc(text, &roots)
    }

    pub fn root_values(&self, extra: &[Value]) -> Vec<Value> {
        let mut roots = Vec::new();
        roots.extend_from_slice(extra);
        for item in &self.boxes {
            if item.used {
                if let Some(value) = item.cell.value {
                    roots.push(value);
                }
            }
        }
        for binding in &self.bindings {
            roots.push(binding.value);
        }
        for frame in self.all_frames() {
            roots.push(frame.this);
            roots.extend_from_slice(&frame.stack);
            for binding in &frame.bindings {
                roots.push(binding.value);
            }
        }
        for func in &self.functions {
            roots.extend_from_slice(&func.consts);
        }
        roots.extend_from_slice(&self.live_consts);
        for cell in &self.cells {
            if let Some(value) = cell.value {
                roots.push(value);
            }
        }
        roots.extend_from_slice(&self.rollback);
        roots
    }

    pub fn frame_opaque_ids(&self) -> Vec<u32> {
        let mut ids = Vec::new();
        for item in &self.boxes {
            if let (true, Some(Value::Opaque(id))) = (item.used, item.cell.value) {
                ids.push(id);
            }
        }
        for frame in self.all_frames() {
            if let Some((promise, resolve, reject)) = frame.promise {
                ids.extend([promise, resolve, reject]);
            }
            if let Value::Opaque(id) = frame.this {
                ids.push(id);
            }
            for value in &frame.stack {
                if let Value::Opaque(id) = value {
                    ids.push(*id);
                }
            }
            for binding in &frame.bindings {
                if let Value::Opaque(id) = binding.value {
                    ids.push(id);
                }
            }
        }
        for value in &self.live_consts {
            if let Value::Opaque(id) = value {
                ids.push(*id);
            }
        }
        for cell in &self.cells {
            if let Some(Value::Opaque(id)) = cell.value {
                ids.push(id);
            }
        }
        for value in &self.rollback {
            if let Value::Opaque(id) = value {
                ids.push(*id);
            }
        }
        ids
    }

    pub fn opaque_ids(&self) -> Vec<u32> {
        self.bindings
            .iter()
            .filter_map(|binding| match binding.value {
                Value::Opaque(id) => Some(id),
                _ => None,
            })
            .collect()
    }

    pub fn function_name(&self, id: u16) -> Option<&str> {
        self.functions
            .get(id as usize)
            .map(|func| func.name.as_str())
    }

    pub fn function_source(&self, id: u16) -> Option<&str> {
        self.functions
            .get(id as usize)
            .map(|func| func.source.as_str())
            .filter(|text| !text.is_empty())
    }

    pub fn function_len(&self, id: u16) -> Option<i32> {
        self.functions
            .get(id as usize)
            .map(|func| func.param_count as i32)
    }

    /// A fresh box, uninitialized. Reuses a freed one when there is one.
    pub fn new_box(&mut self, constant: bool) -> u32 {
        self.allocs += 1;
        let cell = Cell {
            value: None,
            constant,
            init: false,
        };
        if let Some(index) = self.free_boxes.pop() {
            self.boxes[index as usize] = BoxCell { cell, used: true };
            return index;
        }
        self.boxes.push(BoxCell { cell, used: true });
        (self.boxes.len() - 1) as u32
    }

    pub fn box_cell(&mut self, id: u32) -> Option<&mut Cell> {
        self.boxes.get_mut(id as usize).map(|item| &mut item.cell)
    }

    pub fn new_closure(&mut self, func: u16, env: Vec<u32>) -> u32 {
        self.allocs += 1;
        let rec = ClosureRec {
            func,
            env,
            used: true,
            pinned: false,
        };
        if let Some(index) = self.free_closures.pop() {
            self.closures[index as usize] = rec;
            return index;
        }
        self.closures.push(rec);
        (self.closures.len() - 1) as u32
    }

    /// The function a closure runs, if the closure is live.
    pub fn closure_function(&self, id: u32) -> Option<u16> {
        self.closures
            .get(id as usize)
            .filter(|rec| rec.used)
            .map(|rec| rec.func)
    }

    pub fn closure_env(&self, id: u32) -> Vec<u32> {
        self.closures
            .get(id as usize)
            .map(|rec| rec.env.clone())
            .unwrap_or_default()
    }

    /// Call a closure from the host or from QuickJS.
    pub fn call_closure(
        &mut self,
        session: u32,
        id: u32,
        this: Value,
        args: &[Value],
    ) -> Result<Value, Fail> {
        interp::call_closure_id(self, session, id, this, args)
    }

    /// Keep a closure alive for as long as QuickJS may call it.
    pub fn pin_closure(&mut self, id: u32) {
        if let Some(rec) = self.closures.get_mut(id as usize) {
            rec.pinned = true;
        }
    }

    /// QuickJS no longer holds the closure's function. The next collection may
    /// free the closure when nothing else reaches it.
    pub fn unpin_closure(&mut self, id: u32) {
        if let Some(rec) = self.closures.get_mut(id as usize) {
            rec.pinned = false;
        }
    }

    /// Free boxes and closures no live frame, binding, cell, pinned closure or
    /// `extra` value can reach. `extra_boxes` are boxes a call is about to use.
    pub fn collect(&mut self, extra: &[Value], extra_boxes: &[u32]) {
        let mut box_marks = vec![false; self.boxes.len()];
        let mut closure_marks = vec![false; self.closures.len()];
        let mut values: Vec<Value> = extra.to_vec();
        values.extend(self.bindings.iter().map(|binding| binding.value));
        values.extend(self.cells.iter().filter_map(|cell| cell.value));
        values.extend_from_slice(&self.live_consts);
        values.extend_from_slice(&self.rollback);
        let mut boxes: Vec<u32> = extra_boxes.to_vec();
        for frame in self.all_frames() {
            values.push(frame.this);
            values.extend_from_slice(&frame.stack);
            values.extend(frame.bindings.iter().map(|binding| binding.value));
            boxes.extend_from_slice(&frame.boxes);
            boxes.extend_from_slice(&frame.env);
        }
        let mut closures: Vec<u32> = Vec::new();
        for (index, rec) in self.closures.iter().enumerate() {
            if rec.used && rec.pinned {
                closures.push(index as u32);
            }
        }
        loop {
            if let Some(value) = values.pop() {
                if let Value::Closure(id) = value {
                    closures.push(id);
                }
                continue;
            }
            if let Some(id) = closures.pop() {
                let index = id as usize;
                if index < closure_marks.len() && !closure_marks[index] && self.closures[index].used {
                    closure_marks[index] = true;
                    boxes.extend_from_slice(&self.closures[index].env);
                }
                continue;
            }
            if let Some(id) = boxes.pop() {
                let index = id as usize;
                if index < box_marks.len() && !box_marks[index] && self.boxes[index].used {
                    box_marks[index] = true;
                    if let Some(value) = self.boxes[index].cell.value {
                        values.push(value);
                    }
                }
                continue;
            }
            break;
        }
        for (index, item) in self.boxes.iter_mut().enumerate() {
            if item.used && !box_marks[index] {
                item.used = false;
                item.cell.value = None;
                item.cell.init = false;
            }
        }
        for (index, rec) in self.closures.iter_mut().enumerate() {
            if rec.used && !closure_marks[index] && !rec.pinned {
                rec.used = false;
                rec.env.clear();
            }
        }
        let live = self.boxes.iter().filter(|item| item.used).count();
        self.free_boxes = (0..self.boxes.len() as u32)
            .filter(|index| !self.boxes[*index as usize].used)
            .collect();
        self.free_closures = (0..self.closures.len() as u32)
            .filter(|index| !self.closures[*index as usize].used)
            .collect();
        self.allocs = 0;
        self.box_limit = BOX_LIMIT.max(live * 2);
    }

    /// Whether enough boxes and closures were made to be worth a collection.
    /// Every frame that holds values: the running ones and the suspended ones.
    fn all_frames(&self) -> impl Iterator<Item = &Frame> {
        self.frames
            .iter()
            .chain(self.coroutines.iter().flatten().map(|item| &item.frame))
    }

    /// Save a frame that is waiting on an `await`.
    pub fn park(&mut self, frame: Frame, ip: usize, func: u16) -> u32 {
        let item = Some(Coroutine { frame, ip, func });
        if let Some(id) = self.free_coroutines.pop() {
            self.coroutines[id as usize] = item;
            return id;
        }
        self.coroutines.push(item);
        (self.coroutines.len() - 1) as u32
    }

    pub fn unpark(&mut self, id: u32) -> Option<Coroutine> {
        let item = self.coroutines.get_mut(id as usize)?.take()?;
        self.free_coroutines.push(id);
        Some(item)
    }

    /// The reject function of a suspended call, which is dropped. A rejected
    /// `await` has no `catch` to run here, so it ends the function.
    pub fn abandon(&mut self, id: u32) -> Option<u32> {
        let item = self.unpark(id)?;
        item.frame.promise.map(|(_, _, reject)| reject)
    }

    /// Continue a suspended call with the value its `await` produced.
    pub fn resume(&mut self, session: u32, id: u32, value: Value) -> Result<(), Fail> {
        interp::resume(self, session, id, value)
    }

    pub fn collection_due(&self) -> bool {
        self.allocs > self.box_limit
    }

    pub fn call_fun(
        &mut self,
        session: u32,
        id: u16,
        this: Value,
        args: &[Value],
    ) -> Result<Value, Fail> {
        interp::call(self, session, id, this, args)
    }

    fn set_binding(&mut self, name: &str, value: Value, opaque: bool) {
        if let Some(binding) = self
            .bindings
            .iter_mut()
            .find(|binding| binding.name == name)
        {
            binding.kind = Kind::Var;
            binding.value = value;
            binding.init = true;
            binding.opaque = opaque;
            binding.dirty = true;
            binding.live = false;
            binding.cell = None;
            return;
        }
        self.bindings.push(Binding {
            name: name.to_string(),
            kind: Kind::Var,
            value,
            init: true,
            opaque,
            dirty: true,
            live: false,
            cell: None,
        });
    }

    fn refresh(&mut self, session: u32) -> Result<(), Fail> {
        for index in 0..self.bindings.len() {
            self.bindings[index].dirty = false;
            if !self.bindings[index].init {
                continue;
            }
            let name = self.bindings[index].name.clone();
            let current = self.bindings[index].value;
            match unsafe { crate::sync_global(session, &name, current) } {
                Ok(crate::Sync::Keep) => {}
                Ok(crate::Sync::Accessor) => {
                    self.bindings[index].live = true;
                }
                Ok(crate::Sync::Text(text)) => {
                    if let Value::Str(id) = current {
                        if self.heap.text(id) == text {
                            self.bindings[index].live = false;
                            continue;
                        }
                    }
                    let Ok(value) = self.alloc_text(text, &[]) else {
                        continue;
                    };
                    self.bindings[index].value = value;
                    self.bindings[index].live = false;
                    self.bindings[index].opaque = false;
                }
                Err(Fail::Unsupported) => {}
                Err(error) => return Err(error),
                Ok(crate::Sync::Set(value)) => {
                    self.bindings[index].value = value;
                    self.bindings[index].init = true;
                    self.bindings[index].opaque = false;
                    self.bindings[index].live = false;
                }
            }
        }
        unsafe { crate::sweep_held(session) };
        Ok(())
    }
}

enum HostJson {
    Null,
    Bool(bool),
    Num(f64),
    Text(String),
    Opaque,
    Invalid,
}

fn classify_json(bytes: &[u8]) -> HostJson {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return HostJson::Invalid;
    };
    let text = text.trim();
    if text == "null" {
        return HostJson::Null;
    }
    if text == "true" {
        return HostJson::Bool(true);
    }
    if text == "false" {
        return HostJson::Bool(false);
    }
    if text.starts_with('{') || text.starts_with('[') {
        return HostJson::Opaque;
    }
    if let Some(value) = json_string_contents(text) {
        return HostJson::Text(value);
    }
    if is_json_number(text) {
        if let Ok(number) = text.parse::<f64>() {
            return HostJson::Num(number);
        }
    }
    HostJson::Invalid
}

fn json_string_contents(text: &str) -> Option<String> {
    if !text.ends_with('"') || text.len() < 2 {
        return None;
    }
    let mut out = String::new();
    let mut chars = text[1..text.len() - 1].chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let esc = chars.next()?;
        out.push(match esc {
            '"' => '"',
            '\\' => '\\',
            '/' => '/',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'b' => '\u{0008}',
            'f' => '\u{000c}',
            'u' => {
                let mut code = 0u32;
                for _ in 0..4 {
                    let hex = chars.next()?;
                    code = code * 16 + hex.to_digit(16)?;
                }
                char::from_u32(code)?
            }
            _ => return None,
        });
    }
    Some(out)
}

fn is_json_number(text: &str) -> bool {
    let mut chars = text.chars().peekable();
    if matches!(chars.peek(), Some('+' | '-')) {
        chars.next();
    }
    let mut digits = false;
    while matches!(chars.peek(), Some('0'..='9')) {
        digits = true;
        chars.next();
    }
    if chars.peek() == Some(&'.') {
        chars.next();
        while matches!(chars.peek(), Some('0'..='9')) {
            digits = true;
            chars.next();
        }
    }
    if matches!(chars.peek(), Some('e' | 'E')) {
        chars.next();
        if matches!(chars.peek(), Some('+' | '-')) {
            chars.next();
        }
        let mut exp = false;
        while matches!(chars.peek(), Some('0'..='9')) {
            exp = true;
            chars.next();
        }
        if !exp {
            return false;
        }
    }
    digits && chars.next().is_none()
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_expr_evals() -> u32 {
    EVALS.load(Ordering::Relaxed)
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_expr_swept() -> u32 {
    SWEPT.load(Ordering::Relaxed)
}
