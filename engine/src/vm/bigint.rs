//! `BigInt`: the operators on it, its conversions, and the `BigInt` built-in.
//!
//! A `BigInt` is an immutable cell in the heap (`value::Value::BigInt`); the arithmetic itself is
//! `crate::bigint`. This file prices each operation in fuel before it runs, refuses results over
//! `bigint::MAX_BITS`, and keeps a converted operand alive while the other one converts (a
//! `valueOf` can run a collection).

use super::buffer::to_index;
use super::code::{Bk, Op};
use super::ops::{js_pow, js_rem, to_int32, to_uint32, Hint};
use super::{Argv, Ex, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::bigint::{self, Big, MAX_BITS};
use crate::budget::Budget;
use crate::num::is_js_space;
use crate::shape::PropFlags;
use crate::value::{big_size, Class, Str, Value, STR_BASE};
use std::cmp::Ordering;

/// The binary operators whose operands are converted with `ToNumeric`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NumOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Exp,
    Shl,
    Shr,
    UShr,
    And,
    Or,
    Xor,
}

impl NumOp {
    pub fn from_op(op: Op) -> NumOp {
        match op {
            Op::Add => NumOp::Add,
            Op::Sub => NumOp::Sub,
            Op::Mul => NumOp::Mul,
            Op::Div => NumOp::Div,
            Op::Rem => NumOp::Rem,
            Op::Exp => NumOp::Exp,
            Op::Shl => NumOp::Shl,
            Op::Shr => NumOp::Shr,
            Op::UShr => NumOp::UShr,
            Op::BitAnd => NumOp::And,
            Op::BitOr => NumOp::Or,
            _ => NumOp::Xor,
        }
    }

    pub fn from_bk(bk: Bk) -> NumOp {
        match bk {
            Bk::Add => NumOp::Add,
            Bk::Sub => NumOp::Sub,
            Bk::Mul => NumOp::Mul,
            Bk::Div => NumOp::Div,
            _ => NumOp::Rem,
        }
    }
}

/// `x op y` on Numbers.
pub fn num_op(op: NumOp, x: f64, y: f64) -> f64 {
    match op {
        NumOp::Add => x + y,
        NumOp::Sub => x - y,
        NumOp::Mul => x * y,
        NumOp::Div => x / y,
        NumOp::Rem => js_rem(x, y),
        NumOp::Exp => js_pow(x, y),
        NumOp::Shl => (to_int32(x) << (to_uint32(y) & 31)) as f64,
        NumOp::Shr => (to_int32(x) >> (to_uint32(y) & 31)) as f64,
        NumOp::UShr => (to_uint32(x) >> (to_uint32(y) & 31)) as f64,
        NumOp::And => (to_int32(x) & to_int32(y)) as f64,
        NumOp::Or => (to_int32(x) | to_int32(y)) as f64,
        NumOp::Xor => (to_int32(x) ^ to_int32(y)) as f64,
    }
}

/// 32-bit digits of a result from which on it asks for room first.
const LARGE_LIMBS: usize = 256;
const MIXED: &str = "Cannot mix BigInt and other types, use explicit conversions";

/// From this many limbs on, the text of a BigInt asks for its room.
const LONG_LIMBS: usize = 8;

impl Vm {
    // ---- making and reading -------------------------------------------------------------

    /// A new `BigInt` value; a `RangeError` when it is over the size limit.
    pub(super) fn make_big(&mut self, b: Big) -> R<Value> {
        if b.bit_len() > MAX_BITS {
            return Err(self.range_error("Maximum BigInt size exceeded"));
        }
        Ok(Value::BigInt(self.heap.new_big(b)?))
    }

    /// `make_big` for the result of an operator: if it is large, the garbage is out of the way first (`make_room`).
    /// Script could run where the operands were converted, so everything but `b`, which is not in the heap yet, is
    /// rooted.
    fn make_result(&mut self, b: Big) -> R<Value> {
        if b.limbs() > LARGE_LIMBS || self.is_eager() {
            self.make_room(big_size(&b));
        }
        self.make_big(b)
    }

    fn charge_limbs(&mut self, ops: u64) -> R<()> {
        self.heap.budget.charge(bigint::fuel_for(ops))?;
        // The numbers that the work goes through, of which none is longer than `MAX_BITS`.
        if ops >= LONG_LIMBS as u64 {
            self.heap.check_real(6 * MAX_BITS / 8)?;
        }
        Ok(())
    }

    pub(super) fn big_is_zero(&self, h: Handle<Big>) -> bool {
        self.heap.big(h).is_zero()
    }

    // ---- conversions --------------------------------------------------------------------

    /// `ToNumeric`: a Number or a BigInt.
    #[inline(never)]
    pub fn to_numeric(&mut self, v: Value) -> R<Value> {
        let p = if matches!(v, Value::Object(_)) {
            self.to_primitive(v, Hint::Number)?
        } else {
            v
        };
        match p {
            Value::BigInt(_) => Ok(p),
            _ => Ok(Value::Number(self.to_number(p)?)),
        }
    }

    /// `ToBigInt`.
    pub fn to_bigint(&mut self, v: Value) -> R<Handle<Big>> {
        let p = if matches!(v, Value::Object(_)) {
            self.to_primitive(v, Hint::Number)?
        } else {
            v
        };
        match p {
            Value::BigInt(h) => Ok(h),
            Value::Bool(b) => Ok(self.heap.new_big(Big::from_u64(b as u64))?),
            Value::String(s) => match self.string_to_bigint(s)? {
                Some(b) => match self.make_result(b)? {
                    Value::BigInt(h) => Ok(h),
                    _ => unreachable!("a BigInt"),
                },
                None => Err(self.syntax_error("Cannot convert string to a BigInt")),
            },
            Value::Number(_) => Err(self.type_error("Cannot convert a Number to a BigInt")),
            Value::Symbol(_) => Err(self.type_error("Cannot convert a Symbol to a BigInt")),
            _ => {
                let what = self.describe(p);
                Err(self.type_error(&format!("Cannot convert {what} to a BigInt")))
            }
        }
    }

    /// `StringToBigInt`: `None` when the text is not an integer literal.
    pub fn string_to_bigint(&mut self, s: Handle<Str>) -> R<Option<Big>> {
        let c = self.flat_in_room(s)?;
        self.heap.budget.charge(Budget::read_fuel(c.len() as u64))?;
        // The text in UTF-16 while it is read.
        self.room_beside(Value::String(s), 2 * c.len() as u64);
        self.heap.budget.check_fits(2 * c.len() as u64)?;
        let units = c.to_units();
        let mut lo = 0;
        let mut hi = units.len();
        while lo < hi && is_js_space(units[lo]) {
            lo += 1;
        }
        while hi > lo && is_js_space(units[hi - 1]) {
            hi -= 1;
        }
        let t = &units[lo..hi];
        if t.is_empty() {
            return Ok(Some(Big::zero()));
        }
        let (radix, digits, neg) = match (t.len() > 2 && t[0] == b'0' as u16, t.get(1).copied()) {
            (true, Some(x)) if x == b'x' as u16 || x == b'X' as u16 => (16, &t[2..], false),
            (true, Some(x)) if x == b'o' as u16 || x == b'O' as u16 => (8, &t[2..], false),
            (true, Some(x)) if x == b'b' as u16 || x == b'B' as u16 => (2, &t[2..], false),
            _ => match t[0] {
                x if x == b'-' as u16 => (10, &t[1..], true),
                x if x == b'+' as u16 => (10, &t[1..], false),
                _ => (10, t, false),
            },
        };
        let zeros = digits.iter().take_while(|&&d| d == b'0' as u16).count();
        let significant = digits.len() - zeros;
        if significant as u64 > MAX_BITS {
            return Err(self.range_error("Maximum BigInt size exceeded"));
        }
        self.charge_limbs(bigint::text_ops(significant / 9 + 1))?;
        let Some(b) = Big::parse_radix(digits, radix) else {
            return Ok(None);
        };
        if b.bit_len() > MAX_BITS {
            return Err(self.range_error("Maximum BigInt size exceeded"));
        }
        Ok(Some(b.with_sign(neg)))
    }

    /// The digits of a BigInt, in `radix`. It can collect for a long one: script could run where a value becomes a text.
    pub fn big_to_str(&mut self, h: Handle<Big>, radix: u32) -> R<Handle<Str>> {
        let limbs = self.heap.big(h).limbs();
        self.charge_limbs(bigint::print_ops(limbs, radix))?;
        // A digit for every bit at most.
        if limbs >= LONG_LIMBS {
            let bits = self.heap.big(h).bit_len();
            self.room_beside(Value::BigInt(h), STR_BASE + bits / u64::from(radix.ilog2()) + 1);
        }
        if limbs >= LONG_LIMBS {
            // The digits, and the string made of them.
            self.heap
                .check_real(2 * self.heap.big(h).bit_len() / u64::from(radix.ilog2()))?;
        }
        let text = self.heap.big(h).to_string_radix(radix);
        Ok(self.heap.new_str_from(&text)?)
    }

    /// The value of a `BigInt` literal, from its source text (compile checked it parses and fits).
    pub(super) fn big_literal(&mut self, text: &crate::chars::Chars) -> R<Value> {
        self.charge_limbs(bigint::text_ops(text.len() / 9 + 1))?;
        let s: String = text.to_units().iter().map(|&u| u as u8 as char).collect();
        let b = Big::parse_literal(&s).expect("the compiler checked the literal");
        self.make_big(b)
    }

    // ---- operators ----------------------------------------------------------------------

    /// `a op b` once either operand is not a pair of Numbers: both go through `ToNumeric`, and the
    /// operand types must then agree. The caller keeps `a` and `b` reachable.
    #[inline(never)]
    pub(super) fn numeric_op(&mut self, op: NumOp, a: Value, b: Value) -> R<Value> {
        let x = self.to_numeric(a)?;
        // `x` can be a fresh BigInt that nothing else holds while `b` converts.
        let keep = self.temp_roots.len();
        self.temp_roots.push(x);
        let y = self.to_numeric(b);
        self.temp_roots.truncate(keep);
        let y = y?;
        match (x, y) {
            (Value::Number(p), Value::Number(q)) => Ok(Value::Number(num_op(op, p, q))),
            (Value::BigInt(p), Value::BigInt(q)) => self.big_op(op, p, q),
            _ => Err(self.type_error(MIXED)),
        }
    }

    /// `-v`.
    #[inline(never)]
    pub(super) fn numeric_neg(&mut self, v: Value) -> R<Value> {
        match self.to_numeric(v)? {
            Value::BigInt(h) => {
                let n = self.heap.big(h).limbs() as u64;
                self.charge_limbs(n + 1)?;
                let r = self.heap.big(h).neg();
                self.make_result(r)
            }
            Value::Number(n) => Ok(Value::Number(-n)),
            _ => unreachable!("ToNumeric gives a Number or a BigInt"),
        }
    }

    /// `~v`.
    #[inline(never)]
    pub(super) fn numeric_not(&mut self, v: Value) -> R<Value> {
        match self.to_numeric(v)? {
            Value::BigInt(h) => {
                let n = self.heap.big(h).limbs() as u64;
                self.charge_limbs(2 * n + 2)?;
                let r = self.heap.big(h).not();
                self.make_result(r)
            }
            Value::Number(n) => Ok(Value::Number(!to_int32(n) as f64)),
            _ => unreachable!("ToNumeric gives a Number or a BigInt"),
        }
    }

    /// `v + 1` or `v - 1` after `ToNumeric` (the `++` and `--` operators).
    #[inline(never)]
    pub(super) fn numeric_step(&mut self, v: Value, up: bool) -> R<Value> {
        match self.to_numeric(v)? {
            Value::BigInt(h) => {
                let n = self.heap.big(h).limbs() as u64;
                self.charge_limbs(n + 1)?;
                let one = Big::from_u64(1);
                let r = if up {
                    self.heap.big(h).add(&one)
                } else {
                    self.heap.big(h).sub(&one)
                };
                self.make_result(r)
            }
            Value::Number(n) => Ok(Value::Number(if up { n + 1.0 } else { n - 1.0 })),
            _ => unreachable!("ToNumeric gives a Number or a BigInt"),
        }
    }

    /// Both operands are BigInts.
    fn big_op(&mut self, op: NumOp, x: Handle<Big>, y: Handle<Big>) -> R<Value> {
        let (lx, ly) = (self.heap.big(x).limbs() as u64, self.heap.big(y).limbs() as u64);
        match op {
            NumOp::Add | NumOp::Sub => {
                self.charge_limbs(lx + ly + 1)?;
                let r = if op == NumOp::Add {
                    self.heap.big(x).add(self.heap.big(y))
                } else {
                    self.heap.big(x).sub(self.heap.big(y))
                };
                self.make_result(r)
            }
            NumOp::Mul => {
                let bits = self.heap.big(x).bit_len() + self.heap.big(y).bit_len();
                if bits > MAX_BITS + 1 {
                    return Err(self.range_error("Maximum BigInt size exceeded"));
                }
                self.charge_limbs(lx * ly + lx + ly)?;
                let r = self.heap.big(x).mul(self.heap.big(y));
                self.make_result(r)
            }
            NumOp::Div | NumOp::Rem => {
                if self.heap.big(y).is_zero() {
                    return Err(self.range_error("Division by zero"));
                }
                self.charge_limbs((lx + 1) * (ly + 1))?;
                let (q, r) = self.heap.big(x).divrem(self.heap.big(y));
                self.make_result(if op == NumOp::Div { q } else { r })
            }
            NumOp::Exp => self.big_pow(x, y),
            NumOp::Shl => self.big_shift(x, y, true),
            NumOp::Shr => self.big_shift(x, y, false),
            NumOp::UShr => Err(self.type_error("BigInts have no unsigned right shift, use >> instead")),
            NumOp::And | NumOp::Or | NumOp::Xor => {
                self.charge_limbs(3 * (lx.max(ly) + 1))?;
                let (a, b) = (self.heap.big(x), self.heap.big(y));
                let r = match op {
                    NumOp::And => a.and(b),
                    NumOp::Or => a.or(b),
                    _ => a.xor(b),
                };
                self.make_result(r)
            }
        }
    }

    fn big_pow(&mut self, x: Handle<Big>, y: Handle<Big>) -> R<Value> {
        if self.heap.big(y).is_neg() {
            return Err(self.range_error("Exponent must be non-negative"));
        }
        let (base_zero, base_limbs, base_bits, base_neg) = {
            let b = self.heap.big(x);
            (b.is_zero(), b.limbs(), b.bit_len(), b.is_neg())
        };
        let exp = self.heap.big(y).mag_u64();
        let exp_zero = self.heap.big(y).is_zero();
        if exp_zero {
            return self.make_result(Big::from_u64(1));
        }
        if base_zero {
            return Ok(Value::BigInt(x));
        }
        // |base| = 1 stays 1 (and -1 flips with the parity of the exponent).
        if base_bits == 1 {
            if base_neg && self.heap.big(y).is_odd() {
                return Ok(Value::BigInt(x));
            }
            return self.make_result(Big::from_u64(1));
        }
        let Some(e) = exp else {
            return Err(self.range_error("Maximum BigInt size exceeded"));
        };
        // The result has more than (bits - 1) * e bits.
        if (base_bits - 1) as u128 * e as u128 >= MAX_BITS as u128 {
            return Err(self.range_error("Maximum BigInt size exceeded"));
        }
        let result_limbs = (base_bits * e / 32 + 1).max(base_limbs as u64);
        self.charge_limbs((result_limbs + 1) * (result_limbs + 1))?;
        let r = self.heap.big(x).pow(e);
        self.make_result(r)
    }

    /// `x << y` when `left`, else `x >> y`.
    fn big_shift(&mut self, x: Handle<Big>, y: Handle<Big>, left: bool) -> R<Value> {
        let (amount, y_neg) = {
            let b = self.heap.big(y);
            (b.to_i64(), b.is_neg())
        };
        // A negative count shifts the other way.
        let go_left = left != y_neg;
        let (x_zero, x_neg, x_bits, x_limbs) = {
            let b = self.heap.big(x);
            (b.is_zero(), b.is_neg(), b.bit_len(), b.limbs() as u64)
        };
        if x_zero {
            return Ok(Value::BigInt(x));
        }
        let Some(n) = amount else {
            // The count is at least 2^63.
            if go_left {
                return Err(self.range_error("Maximum BigInt size exceeded"));
            }
            return self.make_result(Big::from_i64(if x_neg { -1 } else { 0 }));
        };
        let n = n.unsigned_abs();
        if go_left {
            if x_bits + n > MAX_BITS {
                return Err(self.range_error("Maximum BigInt size exceeded"));
            }
            self.charge_limbs(x_limbs + n / 32 + 2)?;
            let r = self.heap.big(x).shl(n as usize);
            self.make_result(r)
        } else {
            // Past the top bit the result is all sign.
            let n = n.min(x_bits + 1);
            self.charge_limbs(x_limbs + 2)?;
            let r = self.heap.big(x).shr(n as usize);
            self.make_result(r)
        }
    }

    // ---- comparison ---------------------------------------------------------------------

    /// Order two Numeric values (a Number or a BigInt each); `None` when a NaN is involved.
    pub(super) fn numeric_cmp(&mut self, x: Value, y: Value) -> R<Option<Ordering>> {
        Ok(match (x, y) {
            (Value::Number(p), Value::Number(q)) => p.partial_cmp(&q),
            (Value::BigInt(p), Value::BigInt(q)) => {
                let n = self.heap.big(p).limbs().min(self.heap.big(q).limbs()) as u64;
                self.charge_limbs(n + 1)?;
                Some(self.heap.big(p).compare(self.heap.big(q)))
            }
            (Value::BigInt(p), Value::Number(q)) => self.heap.big(p).cmp_f64(q),
            (Value::Number(p), Value::BigInt(q)) => self.heap.big(q).cmp_f64(p).map(Ordering::reverse),
            _ => None,
        })
    }

    /// `x == y` where one side is a BigInt and the other a Number or a String (already primitive).
    pub(super) fn big_loose_eq(&mut self, a: Value, b: Value) -> R<bool> {
        match (a, b) {
            (Value::BigInt(p), Value::BigInt(q)) => Ok(self.heap.big(p) == self.heap.big(q)),
            (Value::BigInt(p), Value::Number(n)) | (Value::Number(n), Value::BigInt(p)) => {
                Ok(self.heap.big(p).cmp_f64(n) == Some(Ordering::Equal))
            }
            (Value::BigInt(p), Value::String(s)) | (Value::String(s), Value::BigInt(p)) => {
                // An object can have become the BigInt just now, and the text can be a rope.
                let read = self.with_root(Value::BigInt(p), |vm| vm.string_to_bigint(s))?;
                Ok(match read {
                    Some(n) => &n == self.heap.big(p),
                    None => false,
                })
            }
            _ => Ok(false),
        }
    }

    /// `a < b` when a BigInt meets a String: the text is read as a BigInt.
    pub(super) fn big_string_cmp(&mut self, a: Value, b: Value) -> R<Option<Ordering>> {
        match (a, b) {
            (Value::BigInt(p), Value::String(s)) => Ok(self.string_to_bigint(s)?.map(|n| self.heap.big(p).compare(&n))),
            (Value::String(s), Value::BigInt(q)) => Ok(self.string_to_bigint(s)?.map(|n| n.compare(self.heap.big(q)))),
            _ => Ok(None),
        }
    }

    // ---- typed arrays and data views ------------------------------------------------------

    // ---- the built-in -------------------------------------------------------------------

    pub(super) fn install_bigint(&mut self) -> R<()> {
        let bp = self.realm.bigint_proto;
        let ctor = self.constructor("BigInt", 1, bigint_ctor, bp)?;
        self.mark_lazy(ctor);
        self.method(ctor, "asIntN", 2, bigint_as_int_n)?;
        self.method(ctor, "asUintN", 2, bigint_as_uint_n)?;
        for (name, len, f) in [
            ("toLocaleString", 0, bigint_to_locale_string as NativeFn),
            ("toString", 0, bigint_to_string),
            ("valueOf", 0, bigint_value_of),
        ] {
            self.method(bp, name, len, f)?;
        }
        let tag = self.new_str("BigInt")?;
        let w = self.realm.sym.to_string_tag;
        self.heap
            .define(bp, w, tag, PropFlags(PropFlags::CONFIGURABLE))
            .map_err(Ex::from)?;
        Ok(())
    }

    /// `thisBigIntValue`.
    fn this_bigint(&mut self, this: Value) -> R<Handle<Big>> {
        match this {
            Value::BigInt(h) => Ok(h),
            Value::Object(o) => match self.heap.class(o) {
                Class::Primitive(Value::BigInt(h)) => Ok(*h),
                _ => Err(self.type_error("not a BigInt")),
            },
            _ => Err(self.type_error("not a BigInt")),
        }
    }
}

fn bigint_ctor(vm: &mut Vm, _this: Value, args: Argv, construct: bool) -> R<Value> {
    vm.take_new_target(construct);
    if construct {
        return Err(vm.type_error("BigInt is not a constructor"));
    }
    let v = vm.arg(args, 0);
    let prim = vm.to_primitive(v, Hint::Number)?;
    if let Value::Number(n) = prim {
        return match Big::from_f64(n) {
            Some(b) => vm.make_big(b),
            None => {
                let text = crate::num::number_to_string(n);
                Err(vm.range_error(&format!(
                    "The number {text} cannot be converted to a BigInt because it is not an integer"
                )))
            }
        };
    }
    Ok(Value::BigInt(vm.to_bigint(prim)?))
}

fn bits_and_value(vm: &mut Vm, args: Argv) -> R<(u64, Handle<Big>)> {
    let bits = to_index(vm, vm.arg(args, 0))? as u64;
    let h = vm.to_bigint(vm.arg(args, 1))?;
    Ok((bits, h))
}

fn bigint_as_int_n(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let (bits, h) = bits_and_value(vm, args)?;
    let limbs = vm.heap.big(h).limbs() as u64;
    vm.charge_limbs(2 * limbs + bits.min(MAX_BITS + 1) / 32 + 2)?;
    let r = vm.heap.big(h).as_int_n(bits);
    vm.make_result(r)
}

fn bigint_as_uint_n(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let (bits, h) = bits_and_value(vm, args)?;
    // A negative value wraps to a number of `bits` bits: refuse one that cannot exist.
    if vm.heap.big(h).is_neg() && bits > MAX_BITS {
        return Err(vm.range_error("Maximum BigInt size exceeded"));
    }
    let limbs = vm.heap.big(h).limbs() as u64;
    vm.charge_limbs(2 * limbs + bits.min(MAX_BITS + 1) / 32 + 2)?;
    let r = vm.heap.big(h).as_uint_n(bits);
    vm.make_result(r)
}

fn bigint_to_string(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_bigint(this)?;
    let rv = vm.arg(args, 0);
    let radix = if matches!(rv, Value::Undefined) {
        10.0
    } else {
        super::array::to_integer(vm, rv)?
    };
    if !(2.0..=36.0).contains(&radix) {
        return Err(vm.range_error("toString() radix must be between 2 and 36"));
    }
    Ok(Value::String(vm.big_to_str(h, radix as u32)?))
}

fn bigint_to_locale_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let h = vm.this_bigint(this)?;
    Ok(Value::String(vm.big_to_str(h, 10)?))
}

fn bigint_value_of(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(Value::BigInt(vm.this_bigint(this)?))
}
