//! Tree-walking evaluation over the shared heap.
//!
//! Garbage collection runs only at the start of a statement, where the one
//! live temporary is `last` (the completion value) and everything else is
//! reachable from the global object. That keeps this evaluator trivially safe;
//! the M1 interpreter will collect at allocation sites using a precise stack map.

use super::parse::{parse, BinOp, Expr, Key, Program, Stmt, UnOp};
use super::{Fail, Outcome, Report};
use crate::arena::Handle;
use crate::atom::Atom;
use crate::budget::{Budget, Trap};
use crate::chars::Chars;
use crate::heap::{Heap, SetResult};
use crate::num::{array_index, number_to_string, string_to_number};
use crate::shape::PropFlags;
use crate::value::{Obj, Str, Value};
use std::cmp::Ordering;

pub fn show_number(x: f64) -> String {
    number_to_string(x)
}

enum Ex {
    Trap(Trap),
    Error(&'static str, String),
    Throw(Value),
}

impl From<Trap> for Ex {
    fn from(t: Trap) -> Ex {
        Ex::Trap(t)
    }
}

type R<T> = Result<T, Ex>;

const MAX_SHOW_DEPTH: usize = 1000;

struct Interp<'h> {
    heap: &'h mut Heap,
    global: Handle<Obj>,
    last: Value,
    strict: bool,
    a_length: Atom,
}

pub fn run(source: &str, budget: Budget) -> Report {
    let mut heap = Heap::new(budget);
    let outcome = match execute(source, &mut heap) {
        Ok(o) => o,
        Err(Fail::Syntax(message)) => Outcome::SyntaxError { message },
        Err(Fail::Unsupported(what)) => Outcome::Unsupported { what },
        Err(Fail::Trap(t)) => Outcome::Trap(t),
    };
    Report {
        outcome,
        fuel_used: heap.budget.fuel_used(),
        mem_peak: heap.budget.mem_peak(),
        collections: heap.stats.collections,
        fingerprint: heap.fingerprint(),
    }
}

fn execute(source: &str, heap: &mut Heap) -> Result<Outcome, Fail> {
    let program = parse(source, heap)?;
    let global = heap.new_object(None)?;
    heap.add_root(Value::Object(global));
    for (name, value) in [
        ("undefined", Value::Undefined),
        ("NaN", Value::Number(f64::NAN)),
        ("Infinity", Value::Number(f64::INFINITY)),
    ] {
        let a = heap.intern_permanent(name)?;
        heap.define(global, a, value, PropFlags::FROZEN_HIDDEN)?;
    }
    for a in &program.vars {
        if heap.get_own(global, *a).is_none() {
            heap.define(
                global,
                *a,
                Value::Undefined,
                PropFlags(PropFlags::WRITABLE | PropFlags::ENUMERABLE),
            )?;
        }
    }
    let a_length = heap.intern_permanent("length")?;
    let mut it = Interp {
        heap,
        global,
        last: Value::Undefined,
        strict: program.strict,
        a_length,
    };
    let result = it.run_program(&program).and_then(|()| {
        let mut out = String::new();
        let mut stack = Vec::new();
        it.json(it.last, &mut stack, &mut out)?;
        Ok(out)
    });
    match result {
        Ok(value) => Ok(Outcome::Ok { value }),
        Err(Ex::Trap(t)) => Err(Fail::Trap(t)),
        Err(Ex::Error(name, message)) => Ok(Outcome::Error {
            name: name.to_string(),
            message,
        }),
        Err(Ex::Throw(v)) => {
            let message = match it.string_of(v).and_then(|s| Ok(it.heap.to_rust_string(s)?)) {
                Ok(m) => m,
                Err(Ex::Trap(t)) => return Err(Fail::Trap(t)),
                Err(_) => String::from("?"),
            };
            Ok(Outcome::Error {
                name: "Uncaught".into(),
                message,
            })
        }
    }
}

impl<'h> Interp<'h> {
    fn run_program(&mut self, p: &Program) -> R<()> {
        for s in &p.body {
            self.exec(s)?;
        }
        Ok(())
    }

    fn safepoint(&mut self) {
        if self.heap.should_collect() && self.heap.is_due() {
            let last = self.last;
            self.heap.collect(&[last], &[]);
        }
    }

    fn exec(&mut self, s: &Stmt) -> R<()> {
        self.heap.budget.charge(1)?;
        self.safepoint();
        match s {
            Stmt::Empty => {}
            Stmt::Expr(e) => {
                let v = self.eval(e)?;
                self.last = v;
            }
            Stmt::Var(decls) => {
                for (name, init) in decls {
                    if let Some(e) = init {
                        let v = self.eval(e)?;
                        self.heap.set(self.global, *name, v)?;
                    }
                }
            }
            Stmt::If(c, t, e) => {
                let cv = self.eval(c)?;
                self.last = Value::Undefined;
                if self.truthy(cv) {
                    self.exec(t)?;
                } else if let Some(e) = e {
                    self.exec(e)?;
                }
            }
            Stmt::While(c, body) => {
                self.last = Value::Undefined;
                loop {
                    let cv = self.eval(c)?;
                    if !self.truthy(cv) {
                        break;
                    }
                    self.exec(body)?;
                }
            }
            Stmt::Block(list) => {
                for s in list {
                    self.exec(s)?;
                }
            }
            Stmt::Throw(e) => {
                let v = self.eval(e)?;
                return Err(Ex::Throw(v));
            }
        }
        Ok(())
    }

    fn eval(&mut self, e: &Expr) -> R<Value> {
        self.heap.budget.charge(1)?;
        match e {
            Expr::Num(n) => Ok(Value::Number(*n)),
            Expr::Str(c) => Ok(Value::String(self.heap.new_str(c.clone())?)),
            Expr::Bool(b) => Ok(Value::Bool(*b)),
            Expr::Null => Ok(Value::Null),
            Expr::Ident(a) => self.lookup(*a),
            Expr::Object(props) => {
                let o = self.heap.new_object(None)?;
                for (k, ve) in props {
                    let v = self.eval(ve)?;
                    self.heap.define(o, *k, v, PropFlags::DEFAULT)?;
                }
                Ok(Value::Object(o))
            }
            Expr::Member { obj, key, .. } => {
                let base = self.eval(obj)?;
                let a = self.key_atom(key)?;
                self.get_member(base, a)
            }
            Expr::Unary(op, inner) => {
                let v = self.eval(inner)?;
                Ok(match op {
                    UnOp::Not => Value::Bool(!self.truthy(v)),
                    UnOp::Neg => Value::Number(-self.number_of(v)?),
                    UnOp::Plus => Value::Number(self.number_of(v)?),
                })
            }
            Expr::Typeof(inner) => {
                if let Expr::Ident(a) = &**inner {
                    if self.heap.get(self.global, *a)?.is_none() {
                        return self.str_value("undefined");
                    }
                }
                let v = self.eval(inner)?;
                let t = match v {
                    Value::Undefined => "undefined",
                    Value::Null | Value::Object(_) => "object",
                    Value::Bool(_) => "boolean",
                    Value::Number(_) => "number",
                    Value::String(_) => "string",
                    Value::Empty | Value::Symbol(_) | Value::BigInt(_) => unreachable!("internal value"),
                };
                self.str_value(t)
            }
            Expr::Binary { op, l, r, .. } => {
                let a = self.eval(l)?;
                let b = self.eval(r)?;
                self.binary(*op, a, b)
            }
            Expr::Logical { and, l, r, .. } => {
                let a = self.eval(l)?;
                if self.truthy(a) == *and {
                    self.eval(r)
                } else {
                    Ok(a)
                }
            }
            Expr::Cond(c, a, b) => {
                let cv = self.eval(c)?;
                if self.truthy(cv) {
                    self.eval(a)
                } else {
                    self.eval(b)
                }
            }
            Expr::Assign { target, value } => match &**target {
                Expr::Ident(a) => {
                    let v = self.eval(value)?;
                    self.assign_global(*a, v)?;
                    Ok(v)
                }
                Expr::Member { obj, key, .. } => {
                    let base = self.eval(obj)?;
                    let a = self.key_atom(key)?;
                    let v = self.eval(value)?;
                    self.put_member(base, a, v)?;
                    Ok(v)
                }
                _ => Err(Ex::Error("SyntaxError", "invalid assignment target".into())),
            },
            Expr::Seq(list) => {
                let mut v = Value::Undefined;
                for e in list {
                    v = self.eval(e)?;
                }
                Ok(v)
            }
        }
    }

    // ---- names and members -----------------------------------------------

    fn name(&self, a: Atom) -> String {
        self.heap.atom_chars(a).to_rust_string()
    }

    fn lookup(&mut self, a: Atom) -> R<Value> {
        match self.heap.get(self.global, a)? {
            Some(v) => Ok(v),
            None => Err(Ex::Error("ReferenceError", format!("{} is not defined", self.name(a)))),
        }
    }

    fn assign_global(&mut self, a: Atom, v: Value) -> R<()> {
        if self.strict && self.heap.get_own(self.global, a).is_none() {
            return Err(Ex::Error("ReferenceError", format!("{} is not defined", self.name(a))));
        }
        match self.heap.set(self.global, a, v)? {
            SetResult::Done => Ok(()),
            _ if self.strict => Err(Ex::Error(
                "TypeError",
                format!("cannot assign to read only property '{}'", self.name(a)),
            )),
            _ => Ok(()),
        }
    }

    fn key_atom(&mut self, k: &Key) -> R<Atom> {
        match k {
            Key::Name(a) => Ok(*a),
            Key::Computed(e) => {
                let v = self.eval(e)?;
                self.atom_of(v)
            }
        }
    }

    fn atom_of(&mut self, v: Value) -> R<Atom> {
        match v {
            Value::String(s) => Ok(self.heap.atom_of_str(s)?),
            other => {
                let s = self.string_of(other)?;
                Ok(self.heap.atom_of_str(s)?)
            }
        }
    }

    fn describe(v: Value) -> &'static str {
        if matches!(v, Value::Null) {
            "null"
        } else {
            "undefined"
        }
    }

    fn get_member(&mut self, base: Value, a: Atom) -> R<Value> {
        match base {
            Value::Object(h) => Ok(self.heap.get(h, a)?.unwrap_or(Value::Undefined)),
            Value::String(s) => {
                if a == self.a_length {
                    return Ok(Value::Number(self.heap.str_len(s) as f64));
                }
                if let Some(i) = array_index(&self.heap.atom_chars(a).to_units()) {
                    if i < self.heap.str_len(s) {
                        let c = self.heap.flat(s)?;
                        let ch = Chars::from_units(&[c.unit(i as usize)]);
                        return Ok(Value::String(self.heap.new_str(ch)?));
                    }
                }
                Ok(Value::Undefined)
            }
            Value::Number(_) | Value::Bool(_) | Value::Symbol(_) | Value::BigInt(_) | Value::Empty => {
                Ok(Value::Undefined)
            }
            Value::Undefined | Value::Null => Err(Ex::Error(
                "TypeError",
                format!("cannot read property '{}' of {}", self.name(a), Self::describe(base)),
            )),
        }
    }

    fn put_member(&mut self, base: Value, a: Atom, v: Value) -> R<()> {
        match base {
            Value::Object(h) => match self.heap.set(h, a, v)? {
                SetResult::Done => Ok(()),
                _ if self.strict => Err(Ex::Error(
                    "TypeError",
                    format!("cannot assign to property '{}'", self.name(a)),
                )),
                _ => Ok(()),
            },
            Value::Undefined | Value::Null => Err(Ex::Error(
                "TypeError",
                format!("cannot set property '{}' of {}", self.name(a), Self::describe(base)),
            )),
            _ if self.strict => Err(Ex::Error(
                "TypeError",
                format!("cannot create property '{}' on a primitive", self.name(a)),
            )),
            _ => Ok(()),
        }
    }

    // ---- conversions ------------------------------------------------------

    fn str_value(&mut self, s: &str) -> R<Value> {
        Ok(Value::String(self.heap.new_str_from(s)?))
    }

    fn truthy(&self, v: Value) -> bool {
        match v {
            Value::Undefined | Value::Null => false,
            Value::Bool(b) => b,
            Value::Number(n) => !(n == 0.0 || n.is_nan()),
            Value::String(s) => self.heap.str_len(s) > 0,
            Value::Object(_) => true,
            Value::Empty | Value::Symbol(_) | Value::BigInt(_) => unreachable!("internal value"),
        }
    }

    fn number_of(&mut self, v: Value) -> R<f64> {
        Ok(match v {
            Value::Undefined => f64::NAN,
            Value::Null => 0.0,
            Value::Bool(b) => b as u8 as f64,
            Value::Number(n) => n,
            Value::String(s) => {
                let c = self.heap.flat(s)?;
                self.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
                string_to_number(&c.to_units())
            }
            Value::Object(_) | Value::Empty | Value::Symbol(_) | Value::BigInt(_) => f64::NAN,
        })
    }

    fn string_of(&mut self, v: Value) -> R<Handle<Str>> {
        Ok(match v {
            Value::String(s) => s,
            Value::Undefined => self.heap.new_str_from("undefined")?,
            Value::Null => self.heap.new_str_from("null")?,
            Value::Bool(b) => self.heap.new_str_from(if b { "true" } else { "false" })?,
            Value::Number(n) => self.heap.new_str_from(&number_to_string(n))?,
            Value::Object(_) | Value::Empty | Value::Symbol(_) | Value::BigInt(_) => {
                self.heap.new_str_from("[object Object]")?
            }
        })
    }

    /// `ToPrimitive`: objects have no `valueOf`/`toString` here yet, so they
    /// become the text `Object.prototype.toString` would give.
    fn primitive_of(&mut self, v: Value) -> R<Value> {
        match v {
            Value::Object(_) => Ok(Value::String(self.string_of(v)?)),
            other => Ok(other),
        }
    }

    // ---- operators ----------------------------------------------------------

    fn binary(&mut self, op: BinOp, a: Value, b: Value) -> R<Value> {
        match op {
            BinOp::Add => {
                let pa = self.primitive_of(a)?;
                let pb = self.primitive_of(b)?;
                if matches!(pa, Value::String(_)) || matches!(pb, Value::String(_)) {
                    let sa = self.string_of(pa)?;
                    let sb = self.string_of(pb)?;
                    return Ok(Value::String(self.heap.concat(sa, sb)?));
                }
                Ok(Value::Number(self.number_of(pa)? + self.number_of(pb)?))
            }
            BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                let x = self.number_of(a)?;
                let y = self.number_of(b)?;
                Ok(Value::Number(match op {
                    BinOp::Sub => x - y,
                    BinOp::Mul => x * y,
                    BinOp::Div => x / y,
                    _ => x % y,
                }))
            }
            BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => {
                let pa = self.primitive_of(a)?;
                let pb = self.primitive_of(b)?;
                if let (Value::String(x), Value::String(y)) = (pa, pb) {
                    let ord = self.heap.str_cmp(x, y)?;
                    return Ok(Value::Bool(match op {
                        BinOp::Lt => ord == Ordering::Less,
                        BinOp::Gt => ord == Ordering::Greater,
                        BinOp::Le => ord != Ordering::Greater,
                        _ => ord != Ordering::Less,
                    }));
                }
                let x = self.number_of(pa)?;
                let y = self.number_of(pb)?;
                Ok(Value::Bool(match op {
                    BinOp::Lt => x < y,
                    BinOp::Gt => x > y,
                    BinOp::Le => x <= y,
                    _ => x >= y,
                }))
            }
            BinOp::StrictEq => Ok(Value::Bool(self.strict_eq(a, b)?)),
            BinOp::StrictNe => Ok(Value::Bool(!self.strict_eq(a, b)?)),
            BinOp::Eq => Ok(Value::Bool(self.loose_eq(a, b)?)),
            BinOp::Ne => Ok(Value::Bool(!self.loose_eq(a, b)?)),
        }
    }

    fn strict_eq(&mut self, a: Value, b: Value) -> R<bool> {
        Ok(match (a, b) {
            (Value::Undefined, Value::Undefined) | (Value::Null, Value::Null) => true,
            (Value::Bool(x), Value::Bool(y)) => x == y,
            (Value::Number(x), Value::Number(y)) => x == y,
            (Value::String(x), Value::String(y)) => self.heap.str_eq(x, y)?,
            (Value::Object(x), Value::Object(y)) => x == y,
            _ => false,
        })
    }

    fn loose_eq(&mut self, a: Value, b: Value) -> R<bool> {
        match (a, b) {
            (Value::Undefined | Value::Null, Value::Undefined | Value::Null) => Ok(true),
            (Value::Undefined | Value::Null, _) | (_, Value::Undefined | Value::Null) => Ok(false),
            (Value::Number(_), Value::String(_)) | (Value::String(_), Value::Number(_)) => {
                let x = self.number_of(a)?;
                let y = self.number_of(b)?;
                Ok(x == y)
            }
            (Value::Bool(_), _) => {
                let n = Value::Number(self.number_of(a)?);
                self.loose_eq(n, b)
            }
            (_, Value::Bool(_)) => {
                let n = Value::Number(self.number_of(b)?);
                self.loose_eq(a, n)
            }
            (Value::Object(_), Value::Number(_) | Value::String(_)) => {
                let p = self.primitive_of(a)?;
                self.loose_eq(p, b)
            }
            (Value::Number(_) | Value::String(_), Value::Object(_)) => {
                let p = self.primitive_of(b)?;
                self.loose_eq(a, p)
            }
            _ => self.strict_eq(a, b),
        }
    }

    // ---- result rendering (JSON.stringify) ------------------------------------

    fn json(&mut self, v: Value, stack: &mut Vec<Handle<Obj>>, out: &mut String) -> R<bool> {
        self.heap.budget.charge(1)?;
        match v {
            Value::Undefined | Value::Empty | Value::Symbol(_) | Value::BigInt(_) => return Ok(false),
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if b { "true" } else { "false" }),
            Value::Number(n) => {
                if n.is_finite() {
                    out.push_str(&number_to_string(n));
                } else {
                    out.push_str("null");
                }
            }
            Value::String(s) => {
                let c = self.heap.flat(s)?;
                quote(&c, out);
            }
            Value::Object(h) => {
                if stack.contains(&h) {
                    return Err(Ex::Error("TypeError", "circular structure".into()));
                }
                if stack.len() >= MAX_SHOW_DEPTH {
                    return Err(Ex::Trap(Trap::TooDeep));
                }
                stack.push(h);
                out.push('{');
                let mut first = true;
                for k in self.heap.own_keys(h)? {
                    if !self.heap.is_enumerable(h, k) {
                        continue;
                    }
                    let (pv, _) = self.heap.get_own(h, k).expect("own key");
                    let mark = out.len();
                    if !first {
                        out.push(',');
                    }
                    let kc = self.heap.atom_chars(k).clone();
                    quote(&kc, out);
                    out.push(':');
                    if self.json(pv, stack, out)? {
                        first = false;
                    } else {
                        out.truncate(mark);
                    }
                }
                out.push('}');
                stack.pop();
            }
        }
        Ok(true)
    }
}

fn quote(c: &Chars, out: &mut String) {
    out.push('"');
    let units = c.to_units();
    let mut i = 0;
    while i < units.len() {
        let u = units[i];
        match u {
            0x22 => out.push_str("\\\""),
            0x5c => out.push_str("\\\\"),
            0x08 => out.push_str("\\b"),
            0x0c => out.push_str("\\f"),
            0x0a => out.push_str("\\n"),
            0x0d => out.push_str("\\r"),
            0x09 => out.push_str("\\t"),
            0..=0x1f => out.push_str(&format!("\\u{:04x}", u)),
            0xd800..=0xdbff if i + 1 < units.len() && (0xdc00..=0xdfff).contains(&units[i + 1]) => {
                let cp = 0x10000 + (((u as u32) - 0xd800) << 10) + ((units[i + 1] as u32) - 0xdc00);
                out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                i += 1;
            }
            0xd800..=0xdfff => out.push_str(&format!("\\u{:04x}", u)),
            _ => out.push(char::from_u32(u as u32).unwrap_or('\u{fffd}')),
        }
        i += 1;
    }
    out.push('"');
}
