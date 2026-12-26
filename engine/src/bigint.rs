//! Arbitrary-precision integers for `BigInt`: a sign and a magnitude in 32-bit limbs.
//!
//! Everything here is pure integer arithmetic on `u32` and `u64`, so a result is the same on
//! every target. The functions know nothing about fuel or memory: the caller prices an operation
//! from the operand sizes (the `*_cost` functions) before it runs one, and checks the size of the
//! result against [`MAX_BITS`].

use crate::arena::move_to_room;
use std::cmp::Ordering;

/// The largest magnitude a `BigInt` may have, in bits: the 2^20 bits QuickJS allows. QuickJS
/// refuses an operation whose result needs a limb past that even when the value itself fits, so
/// at the very edge (`a * 1n` for `a = 1n << 1048575n`) it throws where this engine does not.
pub const MAX_BITS: u64 = 1 << 20;

/// A signed integer. The magnitude has no high zero limbs, and zero is never negative, so equal
/// values have equal representations.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Big {
    neg: bool,
    mag: Vec<u32>,
}

// ---- magnitudes ----------------------------------------------------------------------------

fn trim(v: &mut Vec<u32>) {
    while v.last() == Some(&0) {
        v.pop();
    }
}

fn mag_cmp(a: &[u32], b: &[u32]) -> Ordering {
    if a.len() != b.len() {
        return a.len().cmp(&b.len());
    }
    for i in (0..a.len()).rev() {
        if a[i] != b[i] {
            return a[i].cmp(&b[i]);
        }
    }
    Ordering::Equal
}

fn mag_add(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (long, short) = if a.len() >= b.len() { (a, b) } else { (b, a) };
    let mut out = Vec::with_capacity(long.len() + 1);
    let mut carry = 0u64;
    for (i, &l) in long.iter().enumerate() {
        let s = l as u64 + short.get(i).copied().unwrap_or(0) as u64 + carry;
        out.push(s as u32);
        carry = s >> 32;
    }
    if carry != 0 {
        out.push(carry as u32);
    }
    out
}

/// `a - b` for `a >= b`.
fn mag_sub(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len());
    let mut borrow = 0i64;
    for (i, &x) in a.iter().enumerate() {
        let mut d = x as i64 - b.get(i).copied().unwrap_or(0) as i64 - borrow;
        if d < 0 {
            d += 1 << 32;
            borrow = 1;
        } else {
            borrow = 0;
        }
        out.push(d as u32);
    }
    trim(&mut out);
    out
}

fn mag_mul(a: &[u32], b: &[u32]) -> Vec<u32> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let mut out = vec![0u32; a.len() + b.len()];
    for (i, &x) in a.iter().enumerate() {
        if x == 0 {
            continue;
        }
        let mut carry = 0u64;
        for (j, &y) in b.iter().enumerate() {
            let t = x as u64 * y as u64 + out[i + j] as u64 + carry;
            out[i + j] = t as u32;
            carry = t >> 32;
        }
        out[i + b.len()] = carry as u32;
    }
    trim(&mut out);
    out
}

/// `v = v * m + a`, in place.
fn mag_mul_small_add(v: &mut Vec<u32>, m: u32, a: u32) {
    let mut carry = a as u64;
    for limb in v.iter_mut() {
        let t = *limb as u64 * m as u64 + carry;
        *limb = t as u32;
        carry = t >> 32;
    }
    if carry != 0 {
        v.push(carry as u32);
    }
}

/// `a / d` and `a % d` for a non-zero `d`.
fn mag_divrem_small(a: &[u32], d: u32) -> (Vec<u32>, u32) {
    let mut q = vec![0u32; a.len()];
    let mut rem = 0u64;
    for i in (0..a.len()).rev() {
        let cur = (rem << 32) | a[i] as u64;
        q[i] = (cur / d as u64) as u32;
        rem = cur % d as u64;
    }
    trim(&mut q);
    (q, rem as u32)
}

fn mag_shl(a: &[u32], n: usize) -> Vec<u32> {
    if a.is_empty() {
        return Vec::new();
    }
    let (limbs, bits) = (n / 32, (n % 32) as u32);
    let mut out = vec![0u32; limbs];
    if bits == 0 {
        out.extend_from_slice(a);
    } else {
        let mut carry = 0u32;
        for &x in a {
            out.push((x << bits) | carry);
            carry = x >> (32 - bits);
        }
        if carry != 0 {
            out.push(carry);
        }
    }
    out
}

fn mag_shr(a: &[u32], n: usize) -> Vec<u32> {
    let (limbs, bits) = (n / 32, (n % 32) as u32);
    if limbs >= a.len() {
        return Vec::new();
    }
    let src = &a[limbs..];
    let mut out = Vec::with_capacity(src.len());
    if bits == 0 {
        out.extend_from_slice(src);
    } else {
        for i in 0..src.len() {
            let hi = src.get(i + 1).copied().unwrap_or(0);
            out.push((src[i] >> bits) | (hi << (32 - bits)));
        }
    }
    trim(&mut out);
    out
}

/// Knuth's algorithm D: `(a / b, a % b)` for a non-zero `b`.
fn mag_divrem(a: &[u32], b: &[u32]) -> (Vec<u32>, Vec<u32>) {
    if mag_cmp(a, b) == Ordering::Less {
        return (Vec::new(), a.to_vec());
    }
    if b.len() == 1 {
        let (q, r) = mag_divrem_small(a, b[0]);
        return (q, if r == 0 { Vec::new() } else { vec![r] });
    }
    let n = b.len();
    let shift = b[n - 1].leading_zeros();
    // Normalise so the divisor's top bit is set.
    let v = {
        let mut v = mag_shl(b, shift as usize);
        v.truncate(n);
        v
    };
    let mut u = mag_shl(a, shift as usize);
    u.resize(a.len() + 1, 0);
    let m = a.len() - n;
    let mut q = vec![0u32; m + 1];
    const B: u64 = 1 << 32;
    for j in (0..=m).rev() {
        let num = ((u[j + n] as u64) << 32) | u[j + n - 1] as u64;
        let mut qhat = num / v[n - 1] as u64;
        let mut rhat = num % v[n - 1] as u64;
        while qhat >= B || qhat * v[n - 2] as u64 > ((rhat << 32) | u[j + n - 2] as u64) {
            qhat -= 1;
            rhat += v[n - 1] as u64;
            if rhat >= B {
                break;
            }
        }
        // Multiply and subtract.
        let mut borrow = 0i64;
        let mut carry = 0u64;
        for i in 0..n {
            let p = qhat * v[i] as u64 + carry;
            carry = p >> 32;
            let t = u[i + j] as i64 - borrow - (p & 0xffff_ffff) as i64;
            u[i + j] = t as u32;
            borrow = if t < 0 { 1 } else { 0 };
        }
        let t = u[j + n] as i64 - borrow - carry as i64;
        u[j + n] = t as u32;
        if t < 0 {
            // The estimate was one too big: add the divisor back.
            qhat -= 1;
            let mut c = 0u64;
            for i in 0..n {
                let s = u[i + j] as u64 + v[i] as u64 + c;
                u[i + j] = s as u32;
                c = s >> 32;
            }
            u[j + n] = u[j + n].wrapping_add(c as u32);
        }
        q[j] = qhat as u32;
    }
    trim(&mut q);
    u.truncate(n);
    trim(&mut u);
    let r = mag_shr(&u, shift as usize);
    (q, r)
}

/// The largest power of `radix` that fits a `u32`, and its exponent.
fn chunk_for(radix: u32) -> (u32, usize) {
    let mut p = radix as u64;
    let mut k = 1;
    while p * radix as u64 <= u32::MAX as u64 {
        p *= radix as u64;
        k += 1;
    }
    (p as u32, k)
}

const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

// ---- cost model ----------------------------------------------------------------------------

/// Fuel for `limb_ops` limb operations: one unit per four, and one for the call.
pub fn fuel_for(limb_ops: u64) -> u64 {
    1 + (limb_ops >> 2)
}

/// Limb operations of `a * b`.
pub fn mul_ops(a: &Big, b: &Big) -> u64 {
    a.mag.len() as u64 * b.mag.len() as u64 + a.mag.len() as u64 + b.mag.len() as u64
}

/// Limb operations of `a / b` and `a % b`.
pub fn div_ops(a: &Big, b: &Big) -> u64 {
    (a.mag.len() as u64 + 1) * (b.mag.len() as u64 + 1)
}

/// Limb operations of the conversion to or from text.
pub fn text_ops(limbs: usize) -> u64 {
    (limbs as u64 + 1) * (limbs as u64 + 1) / 2 + limbs as u64
}

/// Limb operations of printing in `radix`. A power of two takes one pass over the bits. Any other
/// radix divides the whole number once per chunk of digits, and a division costs several times
/// what an addition does, so it is counted three times over, against the unit of `fuel_for`.
pub fn print_ops(limbs: usize, radix: u32) -> u64 {
    if radix.is_power_of_two() {
        limbs as u64 + 1
    } else {
        text_ops(limbs) * 8 / 3
    }
}

// ---- values --------------------------------------------------------------------------------

impl Big {
    pub fn zero() -> Big {
        Big::default()
    }

    fn make(neg: bool, mut mag: Vec<u32>) -> Big {
        trim(&mut mag);
        let neg = neg && !mag.is_empty();
        Big { neg, mag }
    }

    /// Limbs the buffer has room for beyond the number.
    pub fn spare(&self) -> usize {
        self.mag.capacity() - self.mag.len()
    }

    /// Give back a buffer that is much longer than the number in it.
    pub fn shrink(&mut self) {
        if self.mag.len() < self.mag.capacity() / 2 {
            move_to_room(&mut self.mag, 0);
        }
    }

    pub fn from_u64(n: u64) -> Big {
        Big::make(false, vec![n as u32, (n >> 32) as u32])
    }

    pub fn from_i64(n: i64) -> Big {
        let m = n.unsigned_abs();
        Big::make(n < 0, vec![m as u32, (m >> 32) as u32])
    }

    pub fn is_zero(&self) -> bool {
        self.mag.is_empty()
    }

    /// The magnitude's limbs, least significant first.
    pub fn mag_limbs(&self) -> &[u32] {
        &self.mag
    }

    pub fn is_neg(&self) -> bool {
        self.neg
    }

    /// Number of limbs of the magnitude.
    pub fn limbs(&self) -> usize {
        self.mag.len()
    }

    /// Bits of the magnitude (zero has none).
    pub fn bit_len(&self) -> u64 {
        match self.mag.last() {
            None => 0,
            Some(top) => self.mag.len() as u64 * 32 - top.leading_zeros() as u64,
        }
    }

    pub fn is_odd(&self) -> bool {
        self.mag.first().is_some_and(|l| l & 1 == 1)
    }

    /// The integer a finite `f` holds, or `None` for NaN, an infinity or a fraction.
    pub fn from_f64(f: f64) -> Option<Big> {
        if !f.is_finite() || f.trunc() != f {
            return None;
        }
        if f == 0.0 {
            return Some(Big::zero());
        }
        let bits = f.to_bits();
        let exp = ((bits >> 52) & 0x7ff) as i64;
        let frac = bits & ((1u64 << 52) - 1);
        // A finite integer is normal here (subnormals are fractions).
        let mant = frac | (1u64 << 52);
        let e = exp - 1075;
        let base = Big::from_u64(mant);
        let mag = if e >= 0 {
            mag_shl(&base.mag, e as usize)
        } else {
            mag_shr(&base.mag, (-e) as usize)
        };
        Some(Big::make(f < 0.0, mag))
    }

    /// The nearest `f64`, ties to even; an infinity when it is too big.
    pub fn to_f64(&self) -> f64 {
        let bits = self.bit_len();
        if bits == 0 {
            return 0.0;
        }
        let magnitude = if bits <= 64 {
            let mut m = 0u64;
            for (i, l) in self.mag.iter().enumerate() {
                m |= (*l as u64) << (32 * i);
            }
            if bits <= 53 {
                m as f64
            } else {
                round_top(m, false, 0)
            }
        } else {
            let shifted = mag_shr(&self.mag, (bits - 64) as usize);
            let mut top = 0u64;
            for (i, l) in shifted.iter().enumerate() {
                top |= (*l as u64) << (32 * i);
            }
            // Anything below the top 64 bits only matters as "is it non-zero".
            let low = &self.mag;
            let drop = (bits - 64) as usize;
            let mut sticky = false;
            for (i, &l) in low.iter().enumerate() {
                let lo = i * 32;
                if lo >= drop {
                    break;
                }
                let keep = (drop - lo).min(32);
                let mask = if keep == 32 { u32::MAX } else { (1u32 << keep) - 1 };
                if l & mask != 0 {
                    sticky = true;
                    break;
                }
            }
            round_top(top, sticky, drop as i64)
        };
        if self.neg {
            -magnitude
        } else {
            magnitude
        }
    }

    /// The value modulo 2^64, as two's complement.
    pub fn to_u64_wrapping(&self) -> u64 {
        let mut m = 0u64;
        for (i, l) in self.mag.iter().take(2).enumerate() {
            m |= (*l as u64) << (32 * i);
        }
        if self.neg {
            m.wrapping_neg()
        } else {
            m
        }
    }

    pub fn to_i64_wrapping(&self) -> i64 {
        self.to_u64_wrapping() as i64
    }

    /// The value as an `i64` when it fits.
    pub fn to_i64(&self) -> Option<i64> {
        if self.mag.len() > 2 {
            return None;
        }
        let mut m = 0u64;
        for (i, l) in self.mag.iter().enumerate() {
            m |= (*l as u64) << (32 * i);
        }
        if self.neg {
            if m <= 1 << 63 {
                Some((m as i64).wrapping_neg())
            } else {
                None
            }
        } else if m <= i64::MAX as u64 {
            Some(m as i64)
        } else {
            None
        }
    }

    /// The magnitude as a `u64` when it fits.
    pub fn mag_u64(&self) -> Option<u64> {
        if self.mag.len() > 2 {
            return None;
        }
        let mut m = 0u64;
        for (i, l) in self.mag.iter().enumerate() {
            m |= (*l as u64) << (32 * i);
        }
        Some(m)
    }

    pub fn neg(&self) -> Big {
        Big::make(!self.neg, self.mag.clone())
    }

    pub fn add(&self, o: &Big) -> Big {
        if self.neg == o.neg {
            return Big::make(self.neg, mag_add(&self.mag, &o.mag));
        }
        match mag_cmp(&self.mag, &o.mag) {
            Ordering::Equal => Big::zero(),
            Ordering::Greater => Big::make(self.neg, mag_sub(&self.mag, &o.mag)),
            Ordering::Less => Big::make(o.neg, mag_sub(&o.mag, &self.mag)),
        }
    }

    pub fn sub(&self, o: &Big) -> Big {
        self.add(&o.neg())
    }

    pub fn mul(&self, o: &Big) -> Big {
        Big::make(self.neg != o.neg, mag_mul(&self.mag, &o.mag))
    }

    /// Quotient and remainder truncated toward zero; the remainder has the dividend's sign.
    /// `o` must not be zero.
    pub fn divrem(&self, o: &Big) -> (Big, Big) {
        let (q, r) = mag_divrem(&self.mag, &o.mag);
        (Big::make(self.neg != o.neg, q), Big::make(self.neg, r))
    }

    /// `self ** e`. The caller has checked the size of the result.
    pub fn pow(&self, mut e: u64) -> Big {
        let mut result = Big::from_u64(1);
        let mut base = self.clone();
        while e > 0 {
            if e & 1 == 1 {
                result = result.mul(&base);
            }
            e >>= 1;
            if e > 0 {
                base = base.mul(&base);
            }
        }
        result
    }

    pub fn shl(&self, n: usize) -> Big {
        Big::make(self.neg, mag_shl(&self.mag, n))
    }

    /// `self >> n`, rounding toward negative infinity.
    pub fn shr(&self, n: usize) -> Big {
        if !self.neg {
            return Big::make(false, mag_shr(&self.mag, n));
        }
        // floor(-m / 2^n) = -(((m - 1) >> n) + 1)
        let m1 = mag_sub(&self.mag, &[1]);
        let s = mag_shr(&m1, n);
        Big::make(true, mag_add(&s, &[1]))
    }

    /// Two's complement in `len` limbs; `len` must leave room for the sign.
    fn twos(&self, len: usize) -> Vec<u32> {
        let mut v = self.mag.clone();
        v.resize(len, 0);
        if self.neg {
            let mut carry = 1u64;
            for l in v.iter_mut() {
                let t = (!*l) as u64 + carry;
                *l = t as u32;
                carry = t >> 32;
            }
        }
        v
    }

    fn from_twos(mut v: Vec<u32>) -> Big {
        let neg = v.last().is_some_and(|l| l >> 31 == 1);
        if neg {
            let mut carry = 1u64;
            for l in v.iter_mut() {
                let t = (!*l) as u64 + carry;
                *l = t as u32;
                carry = t >> 32;
            }
        }
        Big::make(neg, v)
    }

    fn bitwise(&self, o: &Big, f: impl Fn(u32, u32) -> u32) -> Big {
        let len = self.mag.len().max(o.mag.len()) + 1;
        let (a, b) = (self.twos(len), o.twos(len));
        Big::from_twos(a.iter().zip(&b).map(|(x, y)| f(*x, *y)).collect())
    }

    pub fn and(&self, o: &Big) -> Big {
        self.bitwise(o, |x, y| x & y)
    }

    pub fn or(&self, o: &Big) -> Big {
        self.bitwise(o, |x, y| x | y)
    }

    pub fn xor(&self, o: &Big) -> Big {
        self.bitwise(o, |x, y| x ^ y)
    }

    /// `~self`, which is `-self - 1`.
    pub fn not(&self) -> Big {
        self.neg().sub(&Big::from_u64(1))
    }

    pub fn compare(&self, o: &Big) -> Ordering {
        match (self.neg, o.neg) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => mag_cmp(&self.mag, &o.mag),
            (true, true) => mag_cmp(&o.mag, &self.mag),
        }
    }

    /// Compare with a Number exactly; `None` when `f` is NaN.
    pub fn cmp_f64(&self, f: f64) -> Option<Ordering> {
        if f.is_nan() {
            return None;
        }
        if f == f64::INFINITY {
            return Some(Ordering::Less);
        }
        if f == f64::NEG_INFINITY {
            return Some(Ordering::Greater);
        }
        let t = f.trunc();
        let bt = Big::from_f64(t).unwrap_or_default();
        let c = self.compare(&bt);
        if c != Ordering::Equal || t == f {
            return Some(c);
        }
        // The Number has a fraction: `t` is on the zero side of it.
        Some(if f > t { Ordering::Less } else { Ordering::Greater })
    }

    /// The value modulo 2^`bits`, as a non-negative integer. For a negative value and a `bits`
    /// above [`MAX_BITS`] the result would be too large: the caller rejects that first.
    pub fn as_uint_n(&self, bits: u64) -> Big {
        if bits == 0 {
            return Big::zero();
        }
        if !self.neg && self.bit_len() <= bits {
            return self.clone();
        }
        let limbs = bits.div_ceil(32) as usize;
        let mut low: Vec<u32> = self.mag.iter().take(limbs).copied().collect();
        low.resize(limbs.max(low.len()), 0);
        let top_bits = (bits % 32) as u32;
        if top_bits != 0 {
            let last = limbs - 1;
            low[last] &= (1u32 << top_bits) - 1;
        }
        trim(&mut low);
        if self.neg && !low.is_empty() {
            // 2^bits - low
            let pow = mag_shl(&[1], bits as usize);
            return Big::make(false, mag_sub(&pow, &low));
        }
        Big::make(false, low)
    }

    /// The value as a `bits`-bit two's complement integer.
    pub fn as_int_n(&self, bits: u64) -> Big {
        if bits == 0 {
            return Big::zero();
        }
        if bits > self.bit_len() + 1 {
            return self.clone();
        }
        let r = self.as_uint_n(bits);
        if r.bit_len() == bits {
            // The top bit is set: it is negative in `bits` bits.
            return r.sub(&Big::make(false, mag_shl(&[1], bits as usize)));
        }
        r
    }

    /// Digits of the magnitude in `radix` (2 to 36), with a leading `-` when negative.
    pub fn to_string_radix(&self, radix: u32) -> String {
        if self.mag.is_empty() {
            return "0".to_string();
        }
        if radix.is_power_of_two() {
            return self.to_string_pow2(radix.trailing_zeros());
        }
        let (chunk, k) = chunk_for(radix);
        let mut parts: Vec<u32> = Vec::new();
        let mut cur = self.mag.clone();
        while !cur.is_empty() {
            // Divide in place: one pass, no new vector per chunk of digits.
            let mut rem = 0u64;
            for limb in cur.iter_mut().rev() {
                let v = (rem << 32) | *limb as u64;
                let q = v / chunk as u64;
                rem = v - q * chunk as u64;
                *limb = q as u32;
            }
            trim(&mut cur);
            parts.push(rem as u32);
        }
        let mut out = String::new();
        if self.neg {
            out.push('-');
        }
        for (i, p) in parts.iter().rev().enumerate() {
            let mut digits = Vec::with_capacity(k);
            let mut n = *p;
            while n > 0 {
                digits.push(DIGITS[(n % radix) as usize]);
                n /= radix;
            }
            if i > 0 {
                while digits.len() < k {
                    digits.push(b'0');
                }
            }
            digits.reverse();
            out.push_str(std::str::from_utf8(&digits).unwrap_or(""));
        }
        out
    }

    /// The digits in a radix of `1 << shift`: groups of bits, with no division.
    fn to_string_pow2(&self, shift: u32) -> String {
        let bits = self.bit_len() as usize;
        let count = bits.div_ceil(shift as usize);
        let mut digits: Vec<u8> = Vec::with_capacity(count + 1);
        for i in 0..count {
            let at = i * shift as usize;
            let (limb, off) = (at / 32, (at % 32) as u32);
            let mut v = (self.mag[limb] >> off) as u64;
            if off + shift > 32 {
                if let Some(&next) = self.mag.get(limb + 1) {
                    v |= (next as u64) << (32 - off);
                }
            }
            digits.push(DIGITS[(v & ((1u64 << shift) - 1)) as usize]);
        }
        if self.neg {
            digits.push(b'-');
        }
        digits.reverse();
        String::from_utf8(digits).unwrap_or_default()
    }

    /// Parse digits (no sign, no prefix) in `radix`; `None` when one is not a digit or there are none.
    pub fn parse_radix(digits: &[u16], radix: u32) -> Option<Big> {
        if digits.is_empty() {
            return None;
        }
        let (chunk, k) = chunk_for(radix);
        let mut mag: Vec<u32> = Vec::new();
        let mut acc = 0u32;
        let mut count = 0usize;
        for &d in digits {
            let v = match d {
                0x30..=0x39 => (d - 0x30) as u32,
                0x61..=0x7a => (d - 0x61) as u32 + 10,
                0x41..=0x5a => (d - 0x41) as u32 + 10,
                _ => return None,
            };
            if v >= radix {
                return None;
            }
            acc = acc * radix + v;
            count += 1;
            if count == k {
                mag_mul_small_add(&mut mag, chunk, acc);
                acc = 0;
                count = 0;
            }
        }
        if count > 0 {
            let mut m = 1u32;
            for _ in 0..count {
                m *= radix;
            }
            mag_mul_small_add(&mut mag, m, acc);
        }
        Some(Big::make(false, mag))
    }

    /// A `BigInt` literal's digits, without the `n` and the separators: decimal, or with a `0x`,
    /// `0o` or `0b` prefix.
    pub fn parse_literal(text: &str) -> Option<Big> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let (radix, digits) = match units.as_slice() {
            [0x30, 0x78 | 0x58, rest @ ..] => (16, rest),
            [0x30, 0x6f | 0x4f, rest @ ..] => (8, rest),
            [0x30, 0x62 | 0x42, rest @ ..] => (2, rest),
            all => (10, all),
        };
        Big::parse_radix(digits, radix)
    }

    pub fn with_sign(mut self, neg: bool) -> Big {
        self.neg = neg && !self.mag.is_empty();
        self
    }
}

/// Round a 64-bit value with its top bit at bit 63 to 53 bits (ties to even, `sticky` says
/// there is more below), and scale by 2^`shift`.
fn round_top(top: u64, sticky: bool, shift: i64) -> f64 {
    let lead = top.leading_zeros() as i64;
    let top = top << lead;
    let shift = shift - lead;
    let mant = top >> 11;
    let rem = top & 0x7ff;
    let half = 0x400;
    let up = rem > half || (rem == half && (sticky || mant & 1 == 1));
    let mant = mant + up as u64;
    libm::ldexp(mant as f64, (shift + 11).clamp(-5000, 5000) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn big(&mut self, max_limbs: usize) -> Big {
            let n = (self.next() % (max_limbs as u64 + 1)) as usize;
            let mut v: Vec<u32> = (0..n).map(|_| self.next() as u32).collect();
            // Make runs of ones and zeros likely: they find the carry and borrow paths.
            for l in v.iter_mut() {
                match self.next() % 6 {
                    0 => *l = 0,
                    1 => *l = u32::MAX,
                    _ => {}
                }
            }
            Big::make(self.next() & 1 == 1, v)
        }
    }

    fn i(n: i128) -> Big {
        let m = n.unsigned_abs();
        Big::make(
            n < 0,
            vec![m as u32, (m >> 32) as u32, (m >> 64) as u32, (m >> 96) as u32],
        )
    }

    fn to_i128(b: &Big) -> i128 {
        let mut m = 0u128;
        for (k, l) in b.mag.iter().enumerate() {
            m |= (*l as u128) << (32 * k);
        }
        if b.neg {
            -(m as i128)
        } else {
            m as i128
        }
    }

    #[test]
    fn small_arithmetic_matches_i128() {
        let mut r = Rng(0x9e3779b97f4a7c15);
        for _ in 0..4000 {
            let a = (r.next() as i64 >> (r.next() % 60)) as i128;
            let b = (r.next() as i64 >> (r.next() % 60)) as i128;
            assert_eq!(to_i128(&i(a).add(&i(b))), a + b);
            assert_eq!(to_i128(&i(a).sub(&i(b))), a - b);
            assert_eq!(to_i128(&i(a).mul(&i(b))), a * b);
            if b != 0 {
                let (q, rem) = i(a).divrem(&i(b));
                assert_eq!((to_i128(&q), to_i128(&rem)), (a / b, a % b), "{a} / {b}");
            }
            assert_eq!(to_i128(&i(a).and(&i(b))), a & b);
            assert_eq!(to_i128(&i(a).or(&i(b))), a | b);
            assert_eq!(to_i128(&i(a).xor(&i(b))), a ^ b);
            assert_eq!(to_i128(&i(a).not()), !a);
            assert_eq!(i(a).compare(&i(b)), a.cmp(&b));
            let s = (r.next() % 100) as usize;
            assert_eq!(to_i128(&i(a).shr(s)), a >> s.min(126), "{a} >> {s}");
            assert_eq!(to_i128(&i(a).shl(s % 20)), a << (s % 20));
        }
    }

    #[test]
    fn big_division_identity() {
        let mut r = Rng(0x1234_5678_9abc_def1);
        for _ in 0..1500 {
            let a = r.big(40);
            let b = r.big(25);
            if b.is_zero() {
                continue;
            }
            let (q, rem) = a.divrem(&b);
            assert_eq!(q.mul(&b).add(&rem), a);
            assert_eq!(mag_cmp(&rem.mag, &b.mag), Ordering::Less);
            assert!(rem.is_zero() || rem.neg == a.neg);
        }
    }

    #[test]
    fn division_corner_cases_for_the_estimate() {
        // Divisors whose top limbs make the quotient estimate overshoot.
        let b = Big::make(false, vec![0, 0x8000_0000]);
        let a = Big::make(false, vec![u32::MAX, u32::MAX, 0x7fff_ffff]);
        let (q, rem) = a.divrem(&b);
        assert_eq!(q.mul(&b).add(&rem), a);
        let b = Big::make(false, vec![u32::MAX, 0x8000_0000]);
        let a = Big::make(false, vec![0, 0, 0x8000_0000, u32::MAX]);
        let (q, rem) = a.divrem(&b);
        assert_eq!(q.mul(&b).add(&rem), a);
        assert_eq!(mag_cmp(&rem.mag, &b.mag), Ordering::Less);
    }

    #[test]
    fn decimal_round_trip() {
        let mut r = Rng(77);
        for _ in 0..300 {
            let a = r.big(30);
            for radix in [2u32, 3, 8, 10, 16, 36] {
                let s = a.to_string_radix(radix);
                let (neg, body) = match s.strip_prefix('-') {
                    Some(b) => (true, b),
                    None => (false, s.as_str()),
                };
                let units: Vec<u16> = body.bytes().map(|b| b as u16).collect();
                let back = Big::parse_radix(&units, radix).expect("digits").with_sign(neg);
                assert_eq!(back, a, "radix {radix}");
            }
        }
        assert_eq!(Big::from_u64(255).to_string_radix(16), "ff");
        assert_eq!(Big::from_i64(-255).to_string_radix(2), "-11111111");
        assert_eq!(Big::zero().to_string_radix(10), "0");
        assert_eq!(
            Big::from_u64(1).shl(100).to_string_radix(10),
            "1267650600228229401496703205376"
        );
    }

    #[test]
    fn pow_and_shifts() {
        assert_eq!(Big::from_u64(3).pow(40).to_string_radix(10), "12157665459056928801");
        assert_eq!(Big::from_i64(-2).pow(3).to_string_radix(10), "-8");
        assert_eq!(Big::from_u64(7).pow(0), Big::from_u64(1));
        assert_eq!(Big::from_i64(-5).shr(1).to_string_radix(10), "-3");
        assert_eq!(Big::from_i64(-1).shr(1000).to_string_radix(10), "-1");
        assert_eq!(Big::from_i64(5).shr(1000), Big::zero());
        assert_eq!(Big::from_i64(-4).shr(2).to_string_radix(10), "-1");
    }

    #[test]
    fn to_f64_rounds_to_nearest_even() {
        for n in [
            0u64,
            1,
            2,
            9007199254740991,
            9007199254740992,
            9007199254740993,
            9007199254740994,
        ] {
            assert_eq!(Big::from_u64(n).to_f64(), n as f64, "{n}");
        }
        // 2^53 + 1 is a tie and goes to the even neighbour, 2^53; 2^53 + 3 goes up.
        assert_eq!(Big::from_u64((1 << 53) + 3).to_f64(), ((1u64 << 53) + 4) as f64);
        // A tie broken by a bit far below.
        let b = Big::from_u64((1 << 53) + 1).shl(64).add(&Big::from_u64(1));
        assert_eq!(b.to_f64(), libm::ldexp(((1u64 << 53) + 2) as f64, 64));
        let b = Big::from_u64((1 << 53) + 1).shl(64);
        assert_eq!(b.to_f64(), libm::ldexp((1u64 << 53) as f64, 64));
        assert_eq!(Big::from_i64(-12345).to_f64(), -12345.0);
        assert_eq!(Big::from_u64(1).shl(1024).to_f64(), f64::INFINITY);
        assert_eq!(Big::from_u64(1).shl(1023).to_f64(), libm::ldexp(1.0, 1023));
        // The largest finite double is below the half-way point to 2^1024; the half-way point rounds to even (up).
        let max = Big::from_f64(f64::MAX).unwrap_or_default();
        assert_eq!(max.to_f64(), f64::MAX);
        assert_eq!(max.add(&Big::from_u64(1).shl(970)).to_f64(), f64::INFINITY);
        assert_eq!(
            max.add(&Big::from_u64(1).shl(970)).sub(&Big::from_u64(1)).to_f64(),
            f64::MAX
        );
        let mut r = Rng(5);
        for _ in 0..2000 {
            let f = f64::from_bits(r.next());
            if f.is_finite() && f.trunc() == f {
                assert_eq!(Big::from_f64(f).unwrap_or_default().to_f64(), f);
            }
        }
    }

    #[test]
    fn from_f64_rejects_fractions_and_specials() {
        assert!(Big::from_f64(1.5).is_none());
        assert!(Big::from_f64(f64::NAN).is_none());
        assert!(Big::from_f64(f64::INFINITY).is_none());
        assert_eq!(Big::from_f64(-0.0), Some(Big::zero()));
        assert_eq!(
            Big::from_f64(1e21).map(|b| b.to_string_radix(10)),
            Some("1000000000000000000000".into())
        );
    }

    #[test]
    fn compare_with_numbers_is_exact() {
        let big = Big::from_u64((1 << 53) + 1);
        assert_eq!(big.cmp_f64((1u64 << 53) as f64), Some(Ordering::Greater));
        assert_eq!(Big::from_u64(1).cmp_f64(1.5), Some(Ordering::Less));
        assert_eq!(Big::from_i64(-1).cmp_f64(-1.5), Some(Ordering::Greater));
        assert_eq!(Big::from_i64(-2).cmp_f64(-1.5), Some(Ordering::Less));
        assert_eq!(Big::zero().cmp_f64(-0.0), Some(Ordering::Equal));
        assert_eq!(Big::zero().cmp_f64(f64::NAN), None);
        assert_eq!(big.cmp_f64(f64::INFINITY), Some(Ordering::Less));
        assert_eq!(big.cmp_f64(f64::NEG_INFINITY), Some(Ordering::Greater));
        assert_eq!(Big::from_u64(1).cmp_f64(0.5), Some(Ordering::Greater));
        assert_eq!(Big::zero().cmp_f64(0.5), Some(Ordering::Less));
        assert_eq!(Big::zero().cmp_f64(-0.5), Some(Ordering::Greater));
    }

    #[test]
    fn as_int_n_and_as_uint_n() {
        let v = |n: i64| Big::from_i64(n);
        assert_eq!(v(255).as_uint_n(8), v(255));
        assert_eq!(v(256).as_uint_n(8), v(0));
        assert_eq!(v(-1).as_uint_n(8), v(255));
        assert_eq!(v(-256).as_uint_n(8), v(0));
        assert_eq!(v(-1).as_uint_n(64).to_string_radix(10), "18446744073709551615");
        assert_eq!(v(255).as_int_n(8), v(-1));
        assert_eq!(v(127).as_int_n(8), v(127));
        assert_eq!(v(128).as_int_n(8), v(-128));
        assert_eq!(v(-129).as_int_n(8), v(127));
        assert_eq!(v(5).as_int_n(0), v(0));
        assert_eq!(v(5).as_uint_n(0), v(0));
        assert_eq!(v(-5).as_int_n(1), v(-1));
        assert_eq!(v(1).as_int_n(1), v(-1));
        assert_eq!(v(i64::MAX).as_int_n(64), v(i64::MAX));
        assert_eq!(Big::from_u64(u64::MAX).as_int_n(64), v(-1));
        assert_eq!(v(-5).as_int_n(1 << 40), v(-5));
        assert_eq!(Big::from_u64(u64::MAX).to_i64_wrapping(), -1);
        assert_eq!(v(i64::MIN).to_i64_wrapping(), i64::MIN);
        assert_eq!(v(-1).to_u64_wrapping(), u64::MAX);
    }

    #[test]
    fn bitwise_on_big_negative_values() {
        let mut r = Rng(31337);
        for _ in 0..500 {
            let a = r.big(6);
            let b = r.big(6);
            // De Morgan and the identities of two's complement.
            assert_eq!(a.and(&b).not(), a.not().or(&b.not()));
            assert_eq!(a.or(&b).not(), a.not().and(&b.not()));
            assert_eq!(a.xor(&b), a.or(&b).sub(&a.and(&b)));
            assert_eq!(a.not().not(), a);
            assert_eq!(a.and(&a), a);
        }
    }
}
