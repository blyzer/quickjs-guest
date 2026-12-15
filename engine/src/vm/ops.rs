//! Conversions and operators: the abstract operations of the language.

use super::{Ex, Key, Vm, R};
use crate::arena::Handle;
use crate::budget::Budget;
use crate::num::{array_index, number_to_string, string_to_number};
use crate::value::{Class, Obj, Str, Value};
use std::cmp::Ordering;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hint {
    Default,
    Number,
    String,
}

pub fn to_int32(n: f64) -> i32 {
    to_uint32(n) as i32
}

pub fn to_uint32(n: f64) -> u32 {
    if !n.is_finite() {
        return 0;
    }
    let t = n.trunc();
    let m = t.rem_euclid(4294967296.0);
    m as u32
}

/// `Math.pow` as the language defines it.
pub fn js_pow(base: f64, exp: f64) -> f64 {
    if exp.is_nan() {
        return f64::NAN;
    }
    if exp == 0.0 {
        return 1.0;
    }
    if (base == 1.0 || base == -1.0) && exp.is_infinite() {
        return f64::NAN;
    }
    // libm, not `powf`: the platform's pow differs in the last bit between targets.
    libm::pow(base, exp)
}

impl Vm {
    pub fn new_str(&mut self, s: &str) -> R<Value> {
        Ok(Value::String(self.heap.new_str_from(s)?))
    }

    pub fn is_callable(&self, v: Value) -> bool {
        matches!(v, Value::Object(h) if matches!(self.heap.class(h), Class::Function { .. } | Class::Native(_) | Class::Bound { .. }))
    }

    pub fn to_boolean(&self, v: Value) -> bool {
        match v {
            Value::Undefined | Value::Null | Value::Empty => false,
            Value::Bool(b) => b,
            Value::Number(n) => !(n == 0.0 || n.is_nan()),
            Value::String(s) => self.heap.str_len(s) > 0,
            Value::Symbol(_) | Value::Object(_) => true,
        }
    }

    pub fn typeof_str(&self, v: Value) -> &'static str {
        match v {
            Value::Undefined | Value::Empty => "undefined",
            Value::Null => "object",
            Value::Bool(_) => "boolean",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Symbol(_) => "symbol",
            Value::Object(_) => {
                if self.is_callable(v) {
                    "function"
                } else {
                    "object"
                }
            }
        }
    }

    pub fn to_primitive(&mut self, v: Value, hint: Hint) -> R<Value> {
        let Value::Object(h) = v else { return Ok(v) };
        // An object may name its own conversion, `@@toPrimitive`.
        let exotic = self.get_obj(h, Key::Atom(self.realm.sym.to_primitive), v)?;
        if !matches!(exotic, Value::Undefined | Value::Null) {
            if !self.is_callable(exotic) {
                return Err(self.type_error("Symbol.toPrimitive is not a function"));
            }
            let name = match hint {
                Hint::Default => "default",
                Hint::Number => "number",
                Hint::String => "string",
            };
            let hint_value = self.new_str(name)?;
            let r = self.call_value(exotic, v, &[hint_value])?;
            if matches!(r, Value::Object(_)) {
                return Err(self.type_error("Cannot convert object to primitive value"));
            }
            return Ok(r);
        }
        // A Date names its own conversion above, so the hint here only picks the order.
        self.ordinary_to_primitive(h, hint == Hint::String)
    }

    /// `OrdinaryToPrimitive`: try `toString` then `valueOf` (or the other way round).
    pub(super) fn ordinary_to_primitive(&mut self, h: Handle<Obj>, string_first: bool) -> R<Value> {
        let v = Value::Object(h);
        let order = if string_first {
            [self.atoms.to_string, self.atoms.value_of]
        } else {
            [self.atoms.value_of, self.atoms.to_string]
        };
        for name in order {
            let f = self.get_obj(h, Key::Atom(name), v)?;
            if self.is_callable(f) {
                let r = self.call_value(f, v, &[])?;
                if !matches!(r, Value::Object(_)) {
                    return Ok(r);
                }
            }
        }
        Err(self.type_error("Cannot convert object to primitive value"))
    }

    pub fn to_number(&mut self, v: Value) -> R<f64> {
        Ok(match v {
            Value::Undefined | Value::Empty => f64::NAN,
            Value::Null => 0.0,
            Value::Bool(b) => b as u8 as f64,
            Value::Number(n) => n,
            Value::String(s) => {
                let c = self.heap.flat(s)?;
                self.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
                string_to_number(&c.to_units())
            }
            Value::Symbol(_) => return Err(self.type_error("Cannot convert a Symbol value to a number")),
            Value::Object(_) => {
                let p = self.to_primitive(v, Hint::Number)?;
                self.to_number(p)?
            }
        })
    }

    pub fn to_string(&mut self, v: Value) -> R<Handle<Str>> {
        Ok(match v {
            Value::String(s) => s,
            Value::Undefined | Value::Empty => self.heap.new_str_from("undefined")?,
            Value::Null => self.heap.new_str_from("null")?,
            Value::Bool(b) => self.heap.new_str_from(if b { "true" } else { "false" })?,
            Value::Number(n) => self.heap.new_str_from(&number_to_string(n))?,
            Value::Symbol(_) => return Err(self.type_error("Cannot convert a Symbol value to a string")),
            Value::Object(_) => {
                let p = self.to_primitive(v, Hint::String)?;
                self.to_string(p)?
            }
        })
    }

    pub fn to_object(&mut self, v: Value) -> R<Handle<Obj>> {
        match v {
            Value::Object(h) => Ok(h),
            Value::Undefined | Value::Null | Value::Empty => {
                Err(self.type_error("Cannot convert undefined or null to object"))
            }
            Value::Bool(_) => Ok(self
                .heap
                .new_object_of(Some(self.realm.boolean_proto), Class::Primitive(v))?),
            Value::Number(_) => Ok(self
                .heap
                .new_object_of(Some(self.realm.number_proto), Class::Primitive(v))?),
            Value::String(_) => Ok(self
                .heap
                .new_object_of(Some(self.realm.string_proto), Class::Primitive(v))?),
            Value::Symbol(_) => Ok(self
                .heap
                .new_object_of(Some(self.realm.symbol_proto), Class::Primitive(v))?),
        }
    }

    pub fn to_key(&mut self, v: Value) -> R<Key> {
        match v {
            Value::Number(n) if (0.0..4294967295.0).contains(&n) && n.fract() == 0.0 => Ok(Key::Index(n as u32)),
            Value::String(s) => {
                let a = self.heap.atom_of_str(s)?;
                Ok(self.key_of_atom(a))
            }
            Value::Symbol(a) => Ok(Key::Atom(a)),
            Value::Object(_) => {
                let p = self.to_primitive(v, Hint::String)?;
                self.to_key(p)
            }
            other => {
                let s = self.to_string(other)?;
                let a = self.heap.atom_of_str(s)?;
                Ok(self.key_of_atom(a))
            }
        }
    }

    /// An atom is an array index when its text is a canonical one.
    pub fn key_of_atom(&self, a: crate::atom::Atom) -> Key {
        if self.heap.atoms.is_symbol(a) {
            return Key::Atom(a);
        }
        let c = self.heap.atom_chars(a);
        // Almost every name starts with a non-digit: answer without copying it.
        if c.is_empty() || !(b'0' as u16..=b'9' as u16).contains(&c.unit(0)) || c.len() > 10 {
            return Key::Atom(a);
        }
        match array_index(&c.to_units()) {
            Some(i) => Key::Index(i),
            None => Key::Atom(a),
        }
    }

    pub fn strict_equals(&mut self, a: Value, b: Value) -> R<bool> {
        Ok(match (a, b) {
            (Value::Undefined, Value::Undefined) | (Value::Null, Value::Null) => true,
            (Value::Bool(x), Value::Bool(y)) => x == y,
            (Value::Number(x), Value::Number(y)) => x == y,
            (Value::String(x), Value::String(y)) => self.heap.str_eq(x, y)?,
            (Value::Symbol(x), Value::Symbol(y)) => x == y,
            (Value::Object(x), Value::Object(y)) => x == y,
            _ => false,
        })
    }

    pub fn loose_equals(&mut self, a: Value, b: Value) -> R<bool> {
        use Value::*;
        Ok(match (a, b) {
            (Undefined | Null | Empty, Undefined | Null | Empty) => true,
            (Undefined | Null | Empty, _) | (_, Undefined | Null | Empty) => false,
            (Object(_), Object(_)) => self.strict_equals(a, b)?,
            (Object(_), _) => {
                let p = self.to_primitive(a, Hint::Default)?;
                return self.loose_equals(p, b);
            }
            (_, Object(_)) => {
                let p = self.to_primitive(b, Hint::Default)?;
                return self.loose_equals(a, p);
            }
            (Bool(x), _) => return self.loose_equals(Number(x as u8 as f64), b),
            (_, Bool(y)) => return self.loose_equals(a, Number(y as u8 as f64)),
            (Number(_), String(_)) | (String(_), Number(_)) => {
                let x = self.to_number(a)?;
                let y = self.to_number(b)?;
                x == y
            }
            _ => self.strict_equals(a, b)?,
        })
    }

    /// `a + b`.
    pub fn add(&mut self, a: Value, b: Value) -> R<Value> {
        if let (Value::Number(x), Value::Number(y)) = (a, b) {
            return Ok(Value::Number(x + y));
        }
        let pa = self.to_primitive(a, Hint::Default)?;
        let pb = self.to_primitive(b, Hint::Default)?;
        if matches!(pa, Value::String(_)) || matches!(pb, Value::String(_)) {
            let sa = self.to_string(pa)?;
            let sb = self.to_string(pb)?;
            return Ok(Value::String(self.heap.concat(sa, sb)?));
        }
        let x = self.to_number(pa)?;
        let y = self.to_number(pb)?;
        Ok(Value::Number(x + y))
    }

    /// The abstract relational comparison `a < b`; `None` is "undefined" (NaN).
    pub fn less_than(&mut self, a: Value, b: Value, left_first: bool) -> R<Option<bool>> {
        let (pa, pb) = if left_first {
            let pa = self.to_primitive(a, Hint::Number)?;
            let pb = self.to_primitive(b, Hint::Number)?;
            (pa, pb)
        } else {
            let pb = self.to_primitive(b, Hint::Number)?;
            let pa = self.to_primitive(a, Hint::Number)?;
            (pa, pb)
        };
        if let (Value::String(x), Value::String(y)) = (pa, pb) {
            return Ok(Some(self.heap.str_cmp(x, y)? == Ordering::Less));
        }
        let x = self.to_number(pa)?;
        let y = self.to_number(pb)?;
        if x.is_nan() || y.is_nan() {
            return Ok(None);
        }
        Ok(Some(x < y))
    }

    pub fn instance_of(&mut self, v: Value, ctor: Value) -> R<bool> {
        let Value::Object(c) = ctor else {
            return Err(self.type_error("Right-hand side of 'instanceof' is not an object"));
        };
        // `ctor[@@hasInstance]` decides, and the default one is the ordinary algorithm.
        let method = self.get_obj(c, Key::Atom(self.realm.sym.has_instance), ctor)?;
        if !matches!(method, Value::Undefined | Value::Null) {
            if !self.is_callable(method) {
                return Err(self.type_error("Symbol.hasInstance is not a function"));
            }
            let default = self.realm.default_has_instance;
            if !self.strict_equals(method, default)? {
                let r = self.call_value(method, ctor, &[v])?;
                return Ok(self.to_boolean(r));
            }
        }
        if !self.is_callable(ctor) {
            return Err(self.type_error("Right-hand side of 'instanceof' is not callable"));
        }
        self.ordinary_has_instance(ctor, v)
    }

    /// `OrdinaryHasInstance(ctor, v)`.
    pub fn ordinary_has_instance(&mut self, ctor: Value, v: Value) -> R<bool> {
        let Value::Object(c) = ctor else { return Ok(false) };
        if !self.is_callable(ctor) {
            return Ok(false);
        }
        // A bound function answers for its target.
        let (mut c, mut ctor) = (c, ctor);
        while let Class::Bound { target, .. } = self.heap.class(c) {
            c = *target;
            ctor = Value::Object(c);
        }
        let Value::Object(mut o) = v else { return Ok(false) };
        let proto = self.get_obj(c, Key::Atom(self.atoms.prototype), ctor)?;
        let Value::Object(proto) = proto else {
            return Err(self.type_error("Function has non-object prototype in instanceof check"));
        };
        loop {
            self.heap.budget.charge(1)?;
            match self.heap.proto_of(o) {
                Some(p) if p == proto => return Ok(true),
                Some(p) => o = p,
                None => return Ok(false),
            }
        }
    }

    /// `key in obj`.
    pub fn in_operator(&mut self, key: Value, obj: Value) -> R<bool> {
        let Value::Object(h) = obj else {
            return Err(self.type_error("Cannot use 'in' operator to search for a key in a non-object"));
        };
        let k = self.to_key(key)?;
        self.has_property(h, k)
    }

    pub fn throw_value(&self, v: Value) -> Ex {
        Ex::Throw(v)
    }
}

/// `x % y` with JS semantics. Small integers take an integer remainder; the
/// general case is the floating-point one.
#[inline]
pub fn js_rem(x: f64, y: f64) -> f64 {
    let (xi, yi) = (x as i32, y as i32);
    // `-1` is left to the general case so i32::MIN % -1 cannot overflow.
    if xi as f64 == x && yi as f64 == y && yi != 0 && yi != -1 {
        let r = xi % yi;
        // The result takes the sign of the dividend, including -0.
        return if r == 0 && x.is_sign_negative() { -0.0 } else { r as f64 };
    }
    x % y
}
