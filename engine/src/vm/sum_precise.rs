//! `Math.sumPrecise`: the sum of a list of Numbers, rounded once at the end.
//!
//! The running sum is an exact fixed-point integer in units of 2^-1074, the smallest subnormal, so
//! the result does not depend on the order of the items or on any intermediate rounding. It is integer
//! arithmetic throughout, and so the same on every platform.

use super::{Argv, Vm, R};
use crate::value::Value;

/// 32-bit digits, least significant first. Doubles need 2098 bits; the rest is headroom for carries.
const LIMBS: usize = 68;
/// How many additions the signed 64-bit digits absorb before carries have to be propagated.
const MAX_PENDING: u32 = 1 << 30;

pub(super) struct Exact {
    limbs: [i64; LIMBS],
    pending: u32,
}

impl Exact {
    pub(super) fn new() -> Exact {
        Exact {
            limbs: [0; LIMBS],
            pending: 0,
        }
    }

    /// Add a finite number.
    pub(super) fn add(&mut self, x: f64) {
        let b = x.to_bits();
        let (exp, frac) = (b >> 52 & 0x7ff, b & ((1 << 52) - 1));
        // Bit 0 of the mantissa has weight 2^(shift - 1074).
        let (mant, shift) = if exp == 0 {
            (frac, 0)
        } else {
            (frac | 1 << 52, exp as usize - 1)
        };
        let wide = (mant as u128) << (shift % 32);
        for k in 0..3 {
            let digit = (wide >> (32 * k)) as u32 as i64;
            self.limbs[shift / 32 + k] += if x < 0.0 { -digit } else { digit };
        }
        self.pending += 1;
        if self.pending == MAX_PENDING {
            self.carry();
        }
    }

    /// Bring every digit but the last, which keeps the sign, into `0..2^32`.
    fn carry(&mut self) {
        for i in 0..LIMBS - 1 {
            let c = self.limbs[i] >> 32;
            self.limbs[i] -= c << 32;
            self.limbs[i + 1] += c;
        }
        self.pending = 0;
    }

    /// The nearest double, ties to even. An exact zero is `+0`.
    pub(super) fn round(mut self) -> f64 {
        self.carry();
        let negative = self.limbs[LIMBS - 1] < 0;
        if negative {
            self.limbs.iter_mut().for_each(|l| *l = -*l);
            self.carry();
        }
        let bit = |i: usize| (self.limbs[i / 32] >> (i % 32) & 1) as u64;
        let Some(top) = (0..LIMBS).rev().find(|&i| self.limbs[i] != 0) else {
            return 0.0;
        };
        let high = top * 32 + 63 - self.limbs[top].leading_zeros() as usize;
        // The lowest bit that is kept: none is dropped below 2^53.
        let low = high.saturating_sub(52);
        let mut m = (low..=high).rev().fold(0u64, |m, i| m << 1 | bit(i));
        if low > 0 && bit(low - 1) == 1 {
            let sticky = m & 1 == 1 || (0..low - 1).any(|i| bit(i) == 1);
            m += sticky as u64;
        }
        // The mantissa's top bit adds one to the exponent field, so a carry out of it is right too.
        let bits = ((low as u64) << 52) + m;
        let r = f64::from_bits(bits.min(f64::INFINITY.to_bits()));
        if negative {
            -r
        } else {
            r
        }
    }
}

/// Fuel for adding one number, on top of the step of the iterator.
const ITEM_FUEL: u64 = 2;

pub(super) fn sum_precise(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let items = vm.arg(args, 0);
    if matches!(items, Value::Undefined | Value::Null) {
        return Err(vm.type_error("Math.sumPrecise requires an iterable"));
    }
    let mut sum = Exact::new();
    // What the infinities and NaNs seen so far add up to; 0 if there were none.
    let mut special = 0.0f64;
    let mut only_minus_zero = true;
    vm.iterate(items, |vm, v| {
        let Value::Number(n) = v else {
            return Err(vm.type_error("Math.sumPrecise: every item must be a number"));
        };
        vm.heap.budget.charge(ITEM_FUEL)?;
        only_minus_zero &= n == 0.0 && n.is_sign_negative();
        if n.is_finite() {
            sum.add(n);
        } else {
            special += n;
        }
        Ok(())
    })?;
    Ok(Value::Number(if special != 0.0 {
        // Also true for NaN. The payload of a NaN is not portable, so use the one constant.
        if special.is_nan() {
            f64::NAN
        } else {
            special
        }
    } else if only_minus_zero {
        -0.0
    } else {
        sum.round()
    }))
}

#[cfg(test)]
mod tests {
    use super::Exact;

    fn sum(xs: &[f64]) -> f64 {
        let mut e = Exact::new();
        xs.iter().for_each(|x| e.add(*x));
        e.round()
    }

    /// One or two terms: IEEE addition is itself exactly rounded, so it is the reference.
    #[test]
    fn agrees_with_hardware_addition_on_pairs() {
        let mut s = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        let mut checked = 0;
        for i in 0..200_000 {
            let a = f64::from_bits(next());
            // Half the time a neighbour in magnitude, where cancellation and ties happen.
            let b = if i % 2 == 0 {
                f64::from_bits(next())
            } else {
                f64::from_bits(a.to_bits() ^ (1 << 63) ^ (next() >> 11 & 0x003f_ffff_ffff_ffff))
            };
            if a.is_finite() && b.is_finite() {
                checked += 1;
                assert_eq!(sum(&[a]), a);
                assert_eq!(sum(&[a, b]), a + b, "{a:e} + {b:e}");
            }
        }
        assert!(checked > 150_000);
    }

    #[test]
    fn edges() {
        let tiny = f64::from_bits(1);
        assert_eq!(sum(&[tiny, tiny]), f64::from_bits(2));
        assert_eq!(sum(&[f64::MIN_POSITIVE, -tiny]), f64::MIN_POSITIVE - tiny);
        assert_eq!(sum(&[f64::MAX, f64::MAX, -f64::MAX]), f64::MAX);
        assert_eq!(sum(&[f64::MAX, f64::MAX]), f64::INFINITY);
        assert_eq!(sum(&[1e30, 0.1, -1e30]), 0.1);
        assert!(sum(&[1.0, -1.0]).is_sign_positive());
    }
}
