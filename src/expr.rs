//! Expression front end.
//!
//! Programs that are a single arithmetic or string expression are parsed and
//! evaluated here. Values live in a Rust heap and are reclaimed by a mark and
//! sweep. Anything else falls through to the C engine.

use std::sync::atomic::{AtomicU32, Ordering};

static EVALS: AtomicU32 = AtomicU32::new(0);
static SWEPT: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy)]
enum Value {
    Num(f64),
    Str(usize),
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

impl Heap {
    fn alloc(&mut self, text: String) -> Value {
        self.slots.push(Slot {
            live: true,
            marked: false,
            text,
        });
        Value::Str(self.slots.len() - 1)
    }

    fn text(&self, value: Value) -> &str {
        match value {
            Value::Str(id) => &self.slots[id].text,
            Value::Num(_) => "",
        }
    }

    fn collect(&mut self, root: Value) -> u32 {
        for slot in &mut self.slots {
            slot.marked = false;
        }
        if let Value::Str(id) = root {
            self.slots[id].marked = true;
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

struct Parser<'a> {
    src: &'a [u8],
    at: usize,
    heap: &'a mut Heap,
}

pub fn try_eval(source: &[u8]) -> Option<Outcome> {
    let mut heap = Heap { slots: Vec::new() };
    let value = Parser {
        src: source,
        at: 0,
        heap: &mut heap,
    }
    .program()?;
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

fn render(heap: &Heap, value: Value) -> Option<Outcome> {
    match value {
        Value::Num(number) if !number.is_finite() => Some(Outcome::Undefined),
        Value::Num(number) => Some(Outcome::Json(format_number(number)?)),
        Value::Str(id) => Some(Outcome::Json(json_string(&heap.slots[id].text))),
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
    let mut out = Vec::from([b'"']);
    for ch in text.chars() {
        match ch {
            '"' => out.extend_from_slice(b"\\\""),
            '\\' => out.extend_from_slice(b"\\\\"),
            '\n' => out.extend_from_slice(b"\\n"),
            '\r' => out.extend_from_slice(b"\\r"),
            '\t' => out.extend_from_slice(b"\\t"),
            c if (c as u32) < 0x20 => {
                let code = c as u32;
                out.extend_from_slice(format!("\\u{code:04x}").as_bytes());
            }
            c => {
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
    out.push(b'"');
    out
}

impl<'a> Parser<'a> {
    fn program(mut self) -> Option<Value> {
        self.skip();
        let value = self.expr()?;
        self.skip();
        if self.peek() == Some(b';') {
            self.at += 1;
            self.skip();
        }
        if self.at == self.src.len() {
            Some(value)
        } else {
            None
        }
    }

    fn expr(&mut self) -> Option<Value> {
        let mut left = self.term()?;
        loop {
            self.skip();
            let Some(op) = self.peek() else {
                return Some(left);
            };
            if op != b'+' && op != b'-' {
                return Some(left);
            }
            self.at += 1;
            let right = self.term()?;
            left = if op == b'+' {
                self.add(left, right)?
            } else {
                self.arith(left, right, |a, b| a - b)?
            };
        }
    }

    fn term(&mut self) -> Option<Value> {
        let mut left = self.unary()?;
        loop {
            self.skip();
            let Some(op) = self.peek() else {
                return Some(left);
            };
            if op != b'*' && op != b'/' && op != b'%' {
                return Some(left);
            }
            self.at += 1;
            let right = self.unary()?;
            left = match op {
                b'*' => self.arith(left, right, |a, b| a * b)?,
                b'/' => self.arith(left, right, |a, b| a / b)?,
                _ => self.arith(left, right, |a, b| a % b)?,
            };
        }
    }

    fn unary(&mut self) -> Option<Value> {
        self.skip();
        if self.peek() == Some(b'-') {
            self.at += 1;
            let value = self.unary()?;
            return self.arith(Value::Num(0.0), value, |_, b| -b);
        }
        self.primary()
    }

    fn primary(&mut self) -> Option<Value> {
        self.skip();
        match self.peek()? {
            b'"' | b'\'' => self.string(),
            b'(' => {
                self.at += 1;
                let value = self.expr()?;
                self.skip();
                if self.peek() != Some(b')') {
                    return None;
                }
                self.at += 1;
                Some(value)
            }
            byte if byte.is_ascii_digit() || byte == b'.' => self.number(),
            _ => None,
        }
    }

    fn add(&mut self, left: Value, right: Value) -> Option<Value> {
        match (left, right) {
            (Value::Str(_), _) | (_, Value::Str(_)) => {
                let mut text = self.display(left)?;
                text.push_str(&self.display(right)?);
                Some(self.heap.alloc(text))
            }
            (Value::Num(a), Value::Num(b)) => Some(Value::Num(a + b)),
        }
    }

    fn arith(&mut self, left: Value, right: Value, op: impl Fn(f64, f64) -> f64) -> Option<Value> {
        Some(Value::Num(op(
            self.number_of(left)?,
            self.number_of(right)?,
        )))
    }

    fn number_of(&self, value: Value) -> Option<f64> {
        match value {
            Value::Num(number) => Some(number),
            Value::Str(_) => None,
        }
    }

    fn display(&self, value: Value) -> Option<String> {
        match value {
            Value::Num(number) => String::from_utf8(format_number(number)?).ok(),
            Value::Str(_) => Some(self.text(value).to_string()),
        }
    }

    fn text(&self, value: Value) -> &str {
        self.heap.text(value)
    }

    fn string(&mut self) -> Option<Value> {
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
        Some(self.heap.alloc(text))
    }

    fn number(&mut self) -> Option<Value> {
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
        if self.peek() == Some(b'.') && start_was_digit(self.src, start) {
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
        let text = std::str::from_utf8(&self.src[start..self.at]).ok()?;
        Some(Value::Num(text.parse().ok()?))
    }

    fn skip(&mut self) {
        while self
            .peek()
            .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r'))
        {
            self.at += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.at).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.at += 1;
        Some(byte)
    }
}

fn start_was_digit(src: &[u8], start: usize) -> bool {
    src.get(start).is_some_and(|byte| byte.is_ascii_digit())
}

fn hex(byte: u8) -> Option<u32> {
    match byte {
        b'0'..=b'9' => Some(u32::from(byte - b'0')),
        b'a'..=b'f' => Some(u32::from(byte - b'a') + 10),
        b'A'..=b'F' => Some(u32::from(byte - b'A') + 10),
        _ => None,
    }
}
