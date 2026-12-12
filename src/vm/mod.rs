//! Rust statement machine. Only [`EvalResult::Unsupported`] falls back to QuickJS.

mod compile;
mod interp;
mod parse;
mod token;
mod value;

use std::sync::atomic::{AtomicU32, Ordering};

pub use value::Value;
use value::{Binding, Kind, Roots};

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
}

pub enum Fail {
    Unsupported,
    Error(String),
}

pub struct Machine {
    heap: value::Heap,
    bindings: Vec<Binding>,
    step_limit: u32,
}

impl Machine {
    pub fn new(limit: usize) -> Self {
        Self {
            heap: value::Heap::new(limit),
            bindings: Vec::new(),
            step_limit: 50_000_000,
        }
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
                let roots = Roots {
                    stack: &[],
                    bindings: &self.bindings,
                    consts: &[],
                    extra: &[],
                };
                let Ok(value) = self.heap.alloc(text, &roots) else {
                    return false;
                };
                self.set_binding(name, value, false);
            }
            HostJson::Opaque => self.set_binding(name, Value::Undef, true),
            HostJson::Invalid => return false,
        }
        true
    }

    pub fn eval(&mut self, session: u32, source: &[u8]) -> EvalResult {
        let Ok(text) = std::str::from_utf8(source) else {
            return EvalResult::Unsupported;
        };
        let stmts = match parse::parse(text) {
            Ok(stmts) => stmts,
            Err(Fail::Unsupported) => return EvalResult::Unsupported,
            Err(Fail::Error(text)) => return EvalResult::Error(text),
        };
        let compiled = match compile::compile(&stmts, &mut self.heap, &self.bindings) {
            Ok(compiled) => compiled,
            Err(Fail::Unsupported) => return EvalResult::Unsupported,
            Err(Fail::Error(text)) => return EvalResult::Error(text),
        };
        let mut slots = compiled.slots.clone();
        let before = self.heap.swept;
        let value = match interp::run(
            &compiled,
            &mut self.heap,
            &mut slots,
            session,
            self.step_limit,
        ) {
            Ok(value) => value,
            Err(Fail::Unsupported) => return EvalResult::Unsupported,
            Err(Fail::Error(text)) => {
                self.keep_vars(slots);
                return EvalResult::Error(text);
            }
        };
        let rendered = match value::render(&self.heap, value) {
            value::Rendered::Undefined => Outcome::Undefined,
            value::Rendered::Json(bytes) => Outcome::Json(bytes),
            value::Rendered::Unsupported => return EvalResult::Unsupported,
        };
        let roots = value::Roots {
            stack: &[],
            bindings: &slots,
            consts: &[],
            extra: &[],
        };
        self.heap.gc(&roots);
        self.keep_vars(slots);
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

    pub fn mark_opaque(&mut self, name: &str) {
        self.set_binding(name, Value::Undef, true);
    }

    pub fn export_vars(&self) -> Vec<(String, Value)> {
        self.bindings
            .iter()
            .filter(|binding| binding.kind == Kind::Var && binding.init && !binding.opaque)
            .map(|binding| (binding.name.clone(), binding.value))
            .collect()
    }

    pub fn string(&self, id: u32) -> &str {
        self.heap.text(id)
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
            return;
        }
        self.bindings.push(Binding {
            name: name.to_string(),
            kind: Kind::Var,
            value,
            init: true,
            opaque,
        });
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
