//! `Math`. Every function that is not exact in IEEE arithmetic goes through `libm`, so the
//! result is the same on every platform; `Math.random` is a seeded generator inside the
//! machine, so a run is reproducible.

use super::{Argv, NativeFn, QuickFn, Vm, R};
use crate::float16;
use crate::shape::PropFlags;
use crate::value::Value;

/// The generator's starting state. A host that wants different draws can reseed through
/// `Vm::seed_random`.
const DEFAULT_SEED: [u64; 2] = [0x9E37_79B9_7F4A_7C15, 0xD1B5_4A32_D192_ED03];

impl Vm {
    /// Reseed `Math.random`. An all-zero state would stay zero, so it is replaced.
    pub fn seed_random(&mut self, seed: [u64; 2]) {
        self.rng = if seed == [0, 0] { DEFAULT_SEED } else { seed };
    }

    pub(super) fn default_rng() -> [u64; 2] {
        DEFAULT_SEED
    }

    pub(super) fn install_math(&mut self) -> R<()> {
        let math = self.heap.new_object(Some(self.realm.object_proto))?;
        let g = self.global;
        let name = self.heap.intern_permanent("Math")?;
        self.heap.define(g, name, Value::Object(math), super::realm::HIDDEN)?;
        for (n, v) in [
            ("E", std::f64::consts::E),
            ("LN10", std::f64::consts::LN_10),
            ("LN2", std::f64::consts::LN_2),
            ("LOG10E", std::f64::consts::LOG10_E),
            ("LOG2E", std::f64::consts::LOG2_E),
            ("PI", std::f64::consts::PI),
            ("SQRT1_2", std::f64::consts::FRAC_1_SQRT_2),
            ("SQRT2", std::f64::consts::SQRT_2),
        ] {
            let a = self.heap.intern_permanent(n)?;
            self.heap.define(math, a, Value::Number(v), PropFlags::FROZEN_HIDDEN)?;
        }
        for (n, len, f) in FUNCTIONS {
            let quick = QUICK.iter().find(|q| q.0 == *n).map(|q| q.1);
            self.quick_method(math, n, *len, *f, quick)?;
        }
        let tag = self.new_str("Math")?;
        let key = self.realm.sym.to_string_tag;
        self.heap.define(math, key, tag, PropFlags(PropFlags::CONFIGURABLE))?;
        Ok(())
    }
}

/// A one-argument function of the converted number.
macro_rules! unary {
    ($name:ident, $f:expr) => {
        fn $name(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
            let x = vm.to_number(vm.arg(args, 0))?;
            let f: fn(f64) -> f64 = $f;
            Ok(Value::Number(f(x)))
        }
    };
    // With a short way for a number, which needs no conversion.
    ($name:ident, $quick:ident, $f:expr) => {
        unary!($name, $f);
        fn $quick(vm: &mut Vm, argc: usize) -> Option<Value> {
            let f: fn(f64) -> f64 = $f;
            match vm.stack.last() {
                Some(&Value::Number(x)) if argc == 1 => Some(Value::Number(f(x))),
                _ => None,
            }
        }
    };
}

unary!(abs, quick_abs, f64::abs);
unary!(acos, libm::acos);
unary!(acosh, libm::acosh);
unary!(asin, libm::asin);
unary!(asinh, libm::asinh);
unary!(atan, libm::atan);
unary!(atanh, libm::atanh);
unary!(cbrt, libm::cbrt);
unary!(ceil, quick_ceil, f64::ceil);
unary!(cos, libm::cos);
unary!(cosh, libm::cosh);
unary!(exp, libm::exp);
unary!(expm1, libm::expm1);
unary!(floor, quick_floor, f64::floor);
unary!(f16round, |x| float16::to_f64(float16::from_f64(x)));
unary!(fround, |x| x as f32 as f64);
unary!(log, libm::log);
unary!(log10, libm::log10);
unary!(log1p, libm::log1p);
unary!(log2, libm::log2);
unary!(round, quick_round, js_round);
unary!(sign, |x| if x.is_nan() || x == 0.0 { x } else { x.signum() });
unary!(sin, libm::sin);
unary!(sinh, libm::sinh);
unary!(sqrt, quick_sqrt, f64::sqrt);
unary!(tan, libm::tan);
unary!(tanh, libm::tanh);
unary!(trunc, quick_trunc, f64::trunc);

/// `Math.round`: halves go up, and a result that rounds to zero keeps the sign of `x`.
fn js_round(x: f64) -> f64 {
    if !x.is_finite() || x == x.trunc() {
        return x;
    }
    let f = x.floor();
    let r = if x - f >= 0.5 { f + 1.0 } else { f };
    if r == 0.0 && x < 0.0 {
        -0.0
    } else {
        r
    }
}

fn atan2(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let y = vm.to_number(vm.arg(args, 0))?;
    let x = vm.to_number(vm.arg(args, 1))?;
    Ok(Value::Number(libm::atan2(y, x)))
}

fn pow(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let x = vm.to_number(vm.arg(args, 0))?;
    let y = vm.to_number(vm.arg(args, 1))?;
    Ok(Value::Number(super::ops::js_pow(x, y)))
}

fn clz32(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let x = vm.to_number(vm.arg(args, 0))?;
    Ok(Value::Number(super::ops::to_uint32(x).leading_zeros() as f64))
}

fn imul(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let a = vm.to_number(vm.arg(args, 0))?;
    let b = vm.to_number(vm.arg(args, 1))?;
    let r = super::ops::to_int32(a).wrapping_mul(super::ops::to_int32(b));
    Ok(Value::Number(r as f64))
}

fn hypot(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let mut xs = Vec::with_capacity(args.len);
    for i in 0..args.len {
        xs.push(vm.to_number(vm.arg(args, i))?);
    }
    if xs.iter().any(|x| x.is_infinite()) {
        return Ok(Value::Number(f64::INFINITY));
    }
    if xs.iter().any(|x| x.is_nan()) {
        return Ok(Value::Number(f64::NAN));
    }
    let max = xs.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    if max == 0.0 {
        return Ok(Value::Number(0.0));
    }
    // Scale by the largest so squaring neither overflows nor underflows.
    let sum: f64 = xs.iter().map(|x| (x.abs() / max) * (x.abs() / max)).sum();
    Ok(Value::Number(sum.sqrt() * max))
}

fn max(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let mut best = f64::NEG_INFINITY;
    let mut nan = false;
    for i in 0..args.len {
        let x = vm.to_number(vm.arg(args, i))?;
        if x.is_nan() {
            nan = true;
        } else if x > best || (x == 0.0 && best == 0.0 && !x.is_sign_negative()) {
            best = x;
        }
    }
    Ok(Value::Number(if nan { f64::NAN } else { best }))
}

/// `max` of two numbers.
fn quick_max(vm: &mut Vm, argc: usize) -> Option<Value> {
    let (a, b) = two_numbers(vm, argc)?;
    let second = b > a || (b == 0.0 && a == 0.0 && !b.is_sign_negative());
    Some(Value::Number(if second { b } else { a }))
}

/// `min` of two numbers.
fn quick_min(vm: &mut Vm, argc: usize) -> Option<Value> {
    let (a, b) = two_numbers(vm, argc)?;
    let second = b < a || (b == 0.0 && a == 0.0 && b.is_sign_negative());
    Some(Value::Number(if second { b } else { a }))
}

/// The two arguments of a call with exactly these, if both are numbers and neither is `NaN`.
#[inline(always)]
fn two_numbers(vm: &Vm, argc: usize) -> Option<(f64, f64)> {
    match vm.stack[..] {
        [.., Value::Number(a), Value::Number(b)] if argc == 2 && !a.is_nan() && !b.is_nan() => Some((a, b)),
        _ => None,
    }
}

fn min(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let mut best = f64::INFINITY;
    let mut nan = false;
    for i in 0..args.len {
        let x = vm.to_number(vm.arg(args, i))?;
        if x.is_nan() {
            nan = true;
        } else if x < best || (x == 0.0 && best == 0.0 && x.is_sign_negative()) {
            best = x;
        }
    }
    Ok(Value::Number(if nan { f64::NAN } else { best }))
}

/// xorshift128+, mapped to `[0, 1)` from its top 53 bits.
fn random(vm: &mut Vm, _: Value, _: Argv, _: bool) -> R<Value> {
    let [s0, s1] = vm.rng;
    let mut x = s0;
    let y = s1;
    x ^= x << 23;
    x ^= x >> 17;
    x ^= y ^ (y >> 26);
    vm.rng = [y, x];
    let bits = x.wrapping_add(y) >> 11;
    Ok(Value::Number(bits as f64 / (1u64 << 53) as f64))
}

/// The functions with a short way for numbers.
const QUICK: &[(&str, QuickFn)] = &[
    ("abs", quick_abs),
    ("ceil", quick_ceil),
    ("floor", quick_floor),
    ("max", quick_max),
    ("min", quick_min),
    ("round", quick_round),
    ("sqrt", quick_sqrt),
    ("trunc", quick_trunc),
];

const FUNCTIONS: &[(&str, u32, NativeFn)] = &[
    ("abs", 1, abs),
    ("acos", 1, acos),
    ("acosh", 1, acosh),
    ("asin", 1, asin),
    ("asinh", 1, asinh),
    ("atan", 1, atan),
    ("atan2", 2, atan2),
    ("atanh", 1, atanh),
    ("cbrt", 1, cbrt),
    ("ceil", 1, ceil),
    ("clz32", 1, clz32),
    ("cos", 1, cos),
    ("cosh", 1, cosh),
    ("exp", 1, exp),
    ("expm1", 1, expm1),
    ("f16round", 1, f16round),
    ("floor", 1, floor),
    ("fround", 1, fround),
    ("hypot", 2, hypot),
    ("imul", 2, imul),
    ("log", 1, log),
    ("log10", 1, log10),
    ("log1p", 1, log1p),
    ("log2", 1, log2),
    ("max", 2, max),
    ("min", 2, min),
    ("pow", 2, pow),
    ("random", 0, random),
    ("round", 1, round),
    ("sign", 1, sign),
    ("sin", 1, sin),
    ("sinh", 1, sinh),
    ("sqrt", 1, sqrt),
    ("sumPrecise", 1, super::sum_precise::sum_precise),
    ("tan", 1, tan),
    ("tanh", 1, tanh),
    ("trunc", 1, trunc),
];
