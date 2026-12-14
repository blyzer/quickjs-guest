//! Values and the mark-and-sweep heap for the Rust machine.
//!
//! JSON rendering of a non-finite number is `null`. String conversion for `+`
//! still uses `NaN` / `Infinity`, which is what JavaScript's `ToString` does.

use crate::alloc;

#[derive(Clone, Copy, Debug)]
pub enum Value {
    Undef,
    Null,
    Bool(bool),
    Num(f64),
    Str(u32),
    Fun(u16),
    /// A function made inside a call, with the boxes it captured. The id is
    /// an index in the machine's closure table.
    Closure(u32),
    Host(HostFn),
    /// A QuickJS value the Rust machine does not inspect. The id is an index
    /// in the session's held-value table.
    Opaque(u32),
}

/// A host function installed as a global binding. A script binding of the same
/// name hides it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostFn {
    Sync,
    Print,
    Call,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Var,
    Let,
    Const,
}

#[derive(Clone)]
pub struct Binding {
    pub name: String,
    pub kind: Kind,
    pub value: Value,
    pub init: bool,
    pub opaque: bool,
    /// This evaluation wrote the binding. Only written bindings are published.
    pub dirty: bool,
    /// The cached value is an accessor. Read it from QuickJS when the program
    /// evaluates the name, not while refreshing other globals.
    pub live: bool,
    /// Shared cell when a function closes over this `let` or `const`.
    pub cell: Option<u16>,
}

/// A lexical binding that outlives the frame so a closure can read it later.
#[derive(Clone, Copy)]
pub struct Cell {
    pub value: Option<Value>,
    pub constant: bool,
    pub init: bool,
}

struct Slot {
    live: bool,
    marked: bool,
    text: String,
}

/// Allocations, or bytes of text, a collection may wait for before it runs.
/// Each grows with what survived the last one, so a collection costs the same
/// per allocation however many strings are alive.
const GC_MIN_COUNT: usize = 1024;
const GC_MIN_BYTES: usize = 1 << 20;

pub struct Heap {
    slots: Vec<Slot>,
    /// Dead slots, ready for the next string.
    free: Vec<u32>,
    bytes: usize,
    limit: usize,
    pub swept: u32,
    /// Strings and bytes made since the last collection, and how many of each
    /// bring the next one.
    fresh: usize,
    fresh_bytes: usize,
    next_count: usize,
    next_bytes: usize,
}

/// One live activation. The collector traces every frame, not only the callee.
pub struct Frame {
    pub stack: Vec<Value>,
    pub bindings: Vec<Binding>,
    /// The receiver as the caller passed it. `Op::This` coerces it.
    pub this: Value,
    /// Boxes for this call's `let`, `const` and function names that a nested
    /// function captures. Indexed as the function's `boxes` list.
    pub boxes: Vec<u32>,
    /// The boxes a closure captured from its enclosing call.
    pub env: Vec<u32>,
    /// An `async` call's promise and its resolve and reject functions, as
    /// held QuickJS values. They stay live as long as the frame does.
    pub promise: Option<(u32, u32, u32)>,
}

/// An `async` call suspended at an `await`: its frame, where to continue, and
/// the function it runs.
pub struct Coroutine {
    pub frame: Frame,
    pub ip: usize,
    pub func: u16,
}

pub enum Rendered {
    Undefined,
    Json(Vec<u8>),
    Unsupported,
}

impl Heap {
    pub fn new(limit: usize) -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            bytes: 0,
            limit,
            swept: 0,
            fresh: 0,
            fresh_bytes: 0,
            next_count: GC_MIN_COUNT,
            next_bytes: GC_MIN_BYTES,
        }
    }

    pub fn alloc(&mut self, text: String, roots: &[Value]) -> Result<Value, ()> {
        let extra = text.len();
        if self.fresh >= self.next_count
            || self.fresh_bytes.saturating_add(extra) >= self.next_bytes
            || self.over(extra)
        {
            self.gc(roots);
        }
        if self.over(extra) {
            return Err(());
        }
        self.bytes += extra;
        self.fresh += 1;
        self.fresh_bytes += extra;
        let slot = Slot {
            live: true,
            marked: false,
            text,
        };
        if let Some(id) = self.free.pop() {
            self.slots[id as usize] = slot;
            return Ok(Value::Str(id));
        }
        self.slots.push(slot);
        Ok(Value::Str((self.slots.len() - 1) as u32))
    }

    pub fn text(&self, id: u32) -> &str {
        &self.slots[id as usize].text
    }

    pub fn gc(&mut self, roots: &[Value]) {
        for slot in &mut self.slots {
            slot.marked = false;
        }
        for value in roots {
            self.mark(*value);
        }
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if slot.live && !slot.marked {
                self.bytes = self.bytes.saturating_sub(slot.text.len());
                // `clear` would keep the buffer, and a loop that grows a string
                // would hold every length it passed through.
                slot.text = String::new();
                slot.live = false;
                self.swept += 1;
                self.free.push(index as u32);
            }
        }
        self.fresh = 0;
        self.fresh_bytes = 0;
        self.next_count = GC_MIN_COUNT.max(self.slots.len() - self.free.len());
        self.next_bytes = GC_MIN_BYTES.max(self.bytes);
    }

    fn mark(&mut self, value: Value) {
        let Value::Str(id) = value else {
            return;
        };
        if let Some(slot) = self.slots.get_mut(id as usize) {
            slot.marked = slot.live;
        }
    }

    fn over(&self, extra: usize) -> bool {
        if self.limit == 0 {
            return false;
        }
        alloc::used()
            .saturating_add(self.bytes)
            .saturating_add(extra)
            > self.limit
    }
}

pub fn display(heap: &Heap, value: Value) -> Result<String, ()> {
    match value {
        Value::Str(id) => Ok(heap.text(id).to_string()),
        Value::Bool(value) => Ok(if value { "true" } else { "false" }.to_string()),
        Value::Null => Ok("null".to_string()),
        Value::Undef => Ok("undefined".to_string()),
        Value::Fun(_) | Value::Closure(_) | Value::Host(_) | Value::Opaque(_) => Err(()),
        Value::Num(number) => {
            if number.is_nan() {
                return Ok("NaN".to_string());
            }
            if number.is_infinite() {
                return Ok(if number.is_sign_negative() {
                    "-Infinity"
                } else {
                    "Infinity"
                }
                .to_string());
            }
            let text = format_finite(number)?;
            Ok(String::from_utf8(text).map_err(|_| ())?)
        }
    }
}

pub fn render(heap: &Heap, value: Value) -> Rendered {
    match value {
        Value::Undef => Rendered::Undefined,
        Value::Null => Rendered::Json(b"null".to_vec()),
        Value::Bool(value) => Rendered::Json(if value {
            b"true".to_vec()
        } else {
            b"false".to_vec()
        }),
        Value::Num(number) => match json_number(number) {
            JsonNumber::Null => Rendered::Json(b"null".to_vec()),
            JsonNumber::Text(bytes) => Rendered::Json(bytes),
            JsonNumber::Unsupported => Rendered::Unsupported,
        },
        Value::Str(id) => Rendered::Json(json_string(heap.text(id))),
        Value::Fun(_) | Value::Closure(_) | Value::Host(_) => Rendered::Undefined,
        Value::Opaque(_) => Rendered::Unsupported,
    }
}

enum JsonNumber {
    Null,
    Text(Vec<u8>),
    Unsupported,
}

/// JSON number token. Non-finite values are the JSON `null` token.
fn json_number(number: f64) -> JsonNumber {
    if !number.is_finite() {
        return JsonNumber::Null;
    }
    match format_finite(number) {
        Ok(bytes) => JsonNumber::Text(bytes),
        Err(()) => JsonNumber::Unsupported,
    }
}

fn format_finite(number: f64) -> Result<Vec<u8>, ()> {
    // `String(-0)` and `JSON.stringify(-0)` are both "0"; Rust prints "-0".
    if number == 0.0 {
        return Ok(b"0".to_vec());
    }
    let text = format!("{number}");
    if text.bytes().any(|byte| byte == b'e' || byte == b'E') {
        return Err(());
    }
    Ok(text.into_bytes())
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

pub fn truthy(heap: &Heap, value: Value) -> bool {
    match value {
        Value::Undef | Value::Null => false,
        Value::Bool(value) => value,
        Value::Num(number) => number != 0.0 && !number.is_nan(),
        Value::Str(id) => !heap.text(id).is_empty(),
        Value::Fun(_) | Value::Closure(_) | Value::Host(_) | Value::Opaque(_) => true,
    }
}

pub fn to_number(heap: &Heap, value: Value) -> f64 {
    match value {
        Value::Num(number) => number,
        Value::Bool(value) => {
            if value {
                1.0
            } else {
                0.0
            }
        }
        Value::Null => 0.0,
        Value::Undef => f64::NAN,
        Value::Str(id) => to_number_string(heap.text(id)),
        Value::Fun(_) | Value::Closure(_) | Value::Host(_) | Value::Opaque(_) => f64::NAN,
    }
}

pub(crate) fn to_number_string(text: &str) -> f64 {
    let trimmed = text.trim_matches(|ch: char| ch.is_whitespace());
    if trimmed.is_empty() {
        return 0.0;
    }
    if trimmed == "Infinity" || trimmed == "+Infinity" {
        return f64::INFINITY;
    }
    if trimmed == "-Infinity" {
        return f64::NEG_INFINITY;
    }
    if let Some(magnitude) = prefixed_integer(trimmed) {
        return magnitude;
    }
    trimmed.parse().unwrap_or(f64::NAN)
}

fn prefixed_integer(text: &str) -> Option<f64> {
    let (radix, digits) =
        if let Some(digits) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
            (16, digits)
        } else if let Some(digits) = text.strip_prefix("0b").or_else(|| text.strip_prefix("0B")) {
            (2, digits)
        } else if let Some(digits) = text.strip_prefix("0o").or_else(|| text.strip_prefix("0O")) {
            (8, digits)
        } else {
            return None;
        };
    if digits.is_empty() {
        return Some(f64::NAN);
    }
    let valid = match radix {
        2 => digits.chars().all(|ch| ch == '0' || ch == '1'),
        8 => digits.chars().all(|ch| matches!(ch, '0'..='7')),
        _ => digits.chars().all(|ch| ch.is_ascii_hexdigit()),
    };
    if !valid {
        return Some(f64::NAN);
    }
    let mut value = 0.0;
    let scale = f64::from(radix);
    for ch in digits.chars() {
        let Some(digit) = ch.to_digit(radix) else {
            return Some(f64::NAN);
        };
        value = value * scale + f64::from(digit);
    }
    Some(value)
}

pub enum RelOp {
    Lt,
    Gt,
    Le,
    Ge,
}

/// Abstract relational comparison. Two strings compare as UTF-16 code units.
/// Anything else is compared with [`to_number`]. `NaN` makes the comparison false.
pub fn relate(heap: &Heap, left: Value, right: Value, op: RelOp) -> bool {
    if let (Value::Str(left_id), Value::Str(right_id)) = (left, right) {
        let order = cmp_utf16(heap.text(left_id), heap.text(right_id));
        return match op {
            RelOp::Lt => order.is_lt(),
            RelOp::Gt => order.is_gt(),
            RelOp::Le => order.is_le(),
            RelOp::Ge => order.is_ge(),
        };
    }
    let left_n = to_number(heap, left);
    let right_n = to_number(heap, right);
    if left_n.is_nan() || right_n.is_nan() {
        return false;
    }
    match op {
        RelOp::Lt => left_n < right_n,
        RelOp::Gt => left_n > right_n,
        RelOp::Le => left_n <= right_n,
        RelOp::Ge => left_n >= right_n,
    }
}

fn cmp_utf16(left: &str, right: &str) -> std::cmp::Ordering {
    let left: Vec<u16> = left.encode_utf16().collect();
    let right: Vec<u16> = right.encode_utf16().collect();
    left.cmp(&right)
}

pub fn strict_equal(heap: &Heap, left: Value, right: Value) -> bool {
    match (left, right) {
        (Value::Undef, Value::Undef) | (Value::Null, Value::Null) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Num(a), Value::Num(b)) => a == b,
        (Value::Str(a), Value::Str(b)) => heap.text(a) == heap.text(b),
        (Value::Fun(a), Value::Fun(b)) => a == b,
        (Value::Closure(a), Value::Closure(b)) => a == b,
        (Value::Host(a), Value::Host(b)) => a == b,
        (Value::Opaque(a), Value::Opaque(b)) => a == b,
        _ => false,
    }
}
