//! Number formatting and parsing beyond the shortest-round-trip default: `toFixed`,
//! `toExponential`, `toPrecision`, `toString(radix)`, `parseFloat` and `parseInt`.
//!
//! The digit-producing functions use exact big-integer arithmetic on the binary value, so
//! their results do not depend on the platform's floating-point formatting.

use crate::num::{is_js_space, number_to_string, shortest};
use std::cmp::Ordering;

// ---- a small unsigned big integer --------------------------------------------------------

/// Little-endian base-2^32 limbs with no trailing zero limb.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Big(Vec<u32>);

impl Big {
    fn zero() -> Big {
        Big(Vec::new())
    }

    fn from_u64(v: u64) -> Big {
        let mut b = Big(vec![v as u32, (v >> 32) as u32]);
        b.trim();
        b
    }

    fn trim(&mut self) {
        while self.0.last() == Some(&0) {
            self.0.pop();
        }
    }

    fn is_zero(&self) -> bool {
        self.0.is_empty()
    }

    fn mul_small(&mut self, m: u32) {
        let mut carry = 0u64;
        for limb in &mut self.0 {
            let t = *limb as u64 * m as u64 + carry;
            *limb = t as u32;
            carry = t >> 32;
        }
        if carry > 0 {
            self.0.push(carry as u32);
        }
    }

    fn mul_pow10(&mut self, mut n: u32) {
        while n >= 9 {
            self.mul_small(1_000_000_000);
            n -= 9;
        }
        if n > 0 {
            self.mul_small(10u32.pow(n));
        }
    }

    fn shl(&mut self, bits: u32) {
        if self.is_zero() || bits == 0 {
            return;
        }
        let limbs = (bits / 32) as usize;
        let rem = bits % 32;
        if rem > 0 {
            let mut carry = 0u32;
            for limb in &mut self.0 {
                let next = *limb >> (32 - rem);
                *limb = (*limb << rem) | carry;
                carry = next;
            }
            if carry > 0 {
                self.0.push(carry);
            }
        }
        if limbs > 0 {
            let mut v = vec![0u32; limbs];
            v.extend_from_slice(&self.0);
            self.0 = v;
        }
    }

    fn bit_len(&self) -> u32 {
        match self.0.last() {
            None => 0,
            Some(&top) => (self.0.len() as u32) * 32 - top.leading_zeros(),
        }
    }

    fn bit(&self, i: u32) -> bool {
        let (limb, off) = ((i / 32) as usize, i % 32);
        limb < self.0.len() && (self.0[limb] >> off) & 1 == 1
    }

    fn set_bit(&mut self, i: u32) {
        let limb = (i / 32) as usize;
        if self.0.len() <= limb {
            self.0.resize(limb + 1, 0);
        }
        self.0[limb] |= 1 << (i % 32);
    }

    fn cmp(&self, o: &Big) -> Ordering {
        match self.0.len().cmp(&o.0.len()) {
            Ordering::Equal => {
                for i in (0..self.0.len()).rev() {
                    match self.0[i].cmp(&o.0[i]) {
                        Ordering::Equal => {}
                        other => return other,
                    }
                }
                Ordering::Equal
            }
            other => other,
        }
    }

    fn add(&mut self, o: &Big) {
        let n = self.0.len().max(o.0.len());
        self.0.resize(n, 0);
        let mut carry = 0u64;
        for (i, limb) in self.0.iter_mut().enumerate() {
            let t = *limb as u64 + *o.0.get(i).unwrap_or(&0) as u64 + carry;
            *limb = t as u32;
            carry = t >> 32;
        }
        if carry > 0 {
            self.0.push(carry as u32);
        }
    }

    /// `self -= o`; the caller guarantees `self >= o`.
    fn sub(&mut self, o: &Big) {
        let mut borrow = 0i64;
        for (i, limb) in self.0.iter_mut().enumerate() {
            let mut t = *limb as i64 - borrow - *o.0.get(i).unwrap_or(&0) as i64;
            if t < 0 {
                t += 1 << 32;
                borrow = 1;
            } else {
                borrow = 0;
            }
            *limb = t as u32;
        }
        self.trim();
    }

    /// Quotient and remainder by shift-and-subtract. The sizes here are about 1,500 bits.
    fn divrem(&self, d: &Big) -> (Big, Big) {
        let mut q = Big::zero();
        let mut r = Big::zero();
        for i in (0..self.bit_len()).rev() {
            r.shl(1);
            if self.bit(i) {
                if r.0.is_empty() {
                    r.0.push(1);
                } else {
                    r.0[0] |= 1;
                }
            }
            if r.cmp(d) != Ordering::Less {
                r.sub(d);
                q.set_bit(i);
            }
        }
        q.trim();
        (q, r)
    }

    /// `self /= d` for a small `d`; returns the remainder.
    fn divrem_small(&mut self, d: u32) -> u32 {
        let mut rem = 0u64;
        for limb in self.0.iter_mut().rev() {
            let t = (rem << 32) | *limb as u64;
            *limb = (t / d as u64) as u32;
            rem = t % d as u64;
        }
        self.trim();
        rem as u32
    }

    fn to_decimal(&self) -> String {
        if self.is_zero() {
            return "0".into();
        }
        let mut chunks: Vec<u32> = Vec::new();
        let mut cur = self.0.clone();
        while !cur.is_empty() {
            let mut rem = 0u64;
            for limb in cur.iter_mut().rev() {
                let t = (rem << 32) | *limb as u64;
                *limb = (t / 1_000_000_000) as u32;
                rem = t % 1_000_000_000;
            }
            while cur.last() == Some(&0) {
                cur.pop();
            }
            chunks.push(rem as u32);
        }
        let mut s = chunks.pop().unwrap().to_string();
        for c in chunks.iter().rev() {
            s.push_str(&format!("{c:09}"));
        }
        s
    }
}

/// `(m, e)` with `x == m * 2^e` for a finite positive `x`.
fn decode(x: f64) -> (u64, i32) {
    let bits = x.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    if exp == 0 {
        (frac, -1074)
    } else {
        (frac | (1 << 52), exp - 1075)
    }
}

/// `round-half-up(x * 10^p)` computed exactly, for a finite positive `x`.
fn scaled_round(x: f64, p: i32) -> Big {
    let (m, e) = decode(x);
    let mut num = Big::from_u64(m);
    let mut den = Big::from_u64(1);
    if e >= 0 {
        num.shl(e as u32);
    } else {
        den.shl((-e) as u32);
    }
    if p >= 0 {
        num.mul_pow10(p as u32);
    } else {
        den.mul_pow10((-p) as u32);
    }
    // floor((2N + D) / 2D)
    num.shl(1);
    num.add(&den);
    den.shl(1);
    num.divrem(&den).0
}

fn pow10_big(n: u32) -> Big {
    let mut b = Big::from_u64(1);
    b.mul_pow10(n);
    b
}

// ---- toFixed, toExponential, toPrecision -------------------------------------------------

/// `Number.prototype.toFixed` for `0 <= f <= 100`.
pub fn to_fixed(x: f64, f: u32) -> String {
    if x.is_nan() || x.abs() >= 1e21 {
        return number_to_string(x);
    }
    let neg = x < 0.0;
    let ax = x.abs();
    let digits = if ax == 0.0 {
        "0".to_string()
    } else {
        scaled_round(ax, f as i32).to_decimal()
    };
    let f = f as usize;
    let mut s = String::new();
    if neg {
        s.push('-');
    }
    if f == 0 {
        s.push_str(&digits);
    } else {
        let padded = if digits.len() <= f {
            format!("{}{}", "0".repeat(f + 1 - digits.len()), digits)
        } else {
            digits
        };
        let (int, frac) = padded.split_at(padded.len() - f);
        s.push_str(int);
        s.push('.');
        s.push_str(frac);
    }
    s
}

/// The `p` significant digits of `x` (finite, positive) and the decimal exponent of the first.
fn significant(x: f64, p: u32) -> (String, i32) {
    let mut e = libm::log10(x).floor() as i32;
    let lo = pow10_big(p - 1);
    let hi = pow10_big(p);
    for _ in 0..4 {
        let n = scaled_round(x, p as i32 - 1 - e);
        if n.cmp(&hi) != Ordering::Less {
            e += 1;
        } else if n.cmp(&lo) == Ordering::Less {
            e -= 1;
        } else {
            // Exactly 10^(p-1) can also mean that `x` is just below 10^e and was rounded up to it;
            // one exponent lower there is a digit more to say so with.
            if n.cmp(&lo) == Ordering::Equal {
                let finer = scaled_round(x, p as i32 - e);
                if finer.cmp(&hi) == Ordering::Less {
                    return (finer.to_decimal(), e - 1);
                }
            }
            return (n.to_decimal(), e);
        }
    }
    let n = scaled_round(x, p as i32 - 1 - e);
    (n.to_decimal(), e)
}

fn exponent_suffix(e: i32) -> String {
    format!("e{}{}", if e < 0 { '-' } else { '+' }, e.abs())
}

/// `Number.prototype.toExponential`; `f` is `None` for "as many digits as needed".
pub fn to_exponential(x: f64, f: Option<u32>) -> String {
    if !x.is_finite() {
        return number_to_string(x);
    }
    let neg = x < 0.0;
    let ax = x.abs();
    let (digits, e) = match f {
        _ if ax == 0.0 => ("0".repeat(f.unwrap_or(0) as usize + 1), 0),
        Some(f) => significant(ax, f + 1),
        None => {
            let (digits, e) = shortest(ax);
            (String::from_utf8_lossy(digits.as_bytes()).into_owned(), e)
        }
    };
    let mut s = String::new();
    if neg {
        s.push('-');
    }
    s.push_str(&digits[..1]);
    if digits.len() > 1 {
        s.push('.');
        s.push_str(&digits[1..]);
    }
    s.push_str(&exponent_suffix(e));
    s
}

/// `Number.prototype.toPrecision` for `1 <= p <= 100`.
pub fn to_precision(x: f64, p: u32) -> String {
    if !x.is_finite() {
        return number_to_string(x);
    }
    let neg = x < 0.0;
    let ax = x.abs();
    let (digits, e) = if ax == 0.0 {
        ("0".repeat(p as usize), 0)
    } else {
        significant(ax, p)
    };
    let mut s = String::new();
    if neg {
        s.push('-');
    }
    let p = p as i32;
    if ax != 0.0 && (e < -6 || e >= p) {
        s.push_str(&digits[..1]);
        if p > 1 {
            s.push('.');
            s.push_str(&digits[1..]);
        }
        s.push_str(&exponent_suffix(e));
    } else if e == p - 1 {
        s.push_str(&digits);
    } else if e >= 0 {
        s.push_str(&digits[..(e + 1) as usize]);
        s.push('.');
        s.push_str(&digits[(e + 1) as usize..]);
    } else {
        s.push_str("0.");
        s.push_str(&"0".repeat((-(e + 1)) as usize));
        s.push_str(&digits);
    }
    s
}

// ---- toString(radix) ---------------------------------------------------------------------

const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

fn next_up(x: f64) -> f64 {
    if x.is_nan() || x == f64::INFINITY {
        return x;
    }
    if x == 0.0 {
        return f64::from_bits(1);
    }
    let bits = x.to_bits();
    f64::from_bits(if x > 0.0 { bits + 1 } else { bits - 1 })
}

/// `Number::toString(x, radix)` for `2 <= radix <= 36`, `radix != 10`. The fraction is the
/// shortest digit string that reads back as `x`, in the manner of the V8 algorithm.
pub fn to_radix_string(x: f64, radix: u32) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x == 0.0 {
        return "0".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let neg = x < 0.0;
    let ax = x.abs();
    let r = radix as f64;
    let mut integer = ax.floor();
    let mut fraction = ax - integer;
    let mut delta = 0.5 * (next_up(ax) - ax);
    delta = delta.max(f64::from_bits(1));
    let mut frac_digits: Vec<u8> = Vec::new();
    if fraction >= delta {
        loop {
            fraction *= r;
            delta *= r;
            let digit = fraction as usize;
            frac_digits.push(DIGITS[digit]);
            fraction -= digit as f64;
            if (fraction > 0.5 || (fraction == 0.5 && (digit & 1) == 1)) && fraction + delta > 1.0 {
                // Round up, propagating the carry.
                loop {
                    match frac_digits.pop() {
                        None => {
                            integer += 1.0;
                            break;
                        }
                        Some(c) => {
                            let d = if c > b'9' {
                                (c - b'a' + 10) as u32
                            } else {
                                (c - b'0') as u32
                            };
                            if d + 1 < radix {
                                frac_digits.push(DIGITS[(d + 1) as usize]);
                                break;
                            }
                        }
                    }
                }
                break;
            }
            if fraction < delta {
                break;
            }
        }
    }
    // The integer part, exactly: every double above 2^53 is an integer, so convert its
    // value with big-integer division by the radix.
    let mut int_digits: Vec<u8> = Vec::new();
    if integer >= 1.0 {
        let (m, e) = decode(integer);
        let mut big = Big::from_u64(m);
        if e >= 0 {
            big.shl(e as u32);
        } else {
            // Below 2^53 the value is an integer already: drop the fractional bits.
            big = Big::from_u64((integer) as u64);
        }
        // As many digits at a time as fit a division.
        let (mut chunk, mut count) = (radix, 1);
        while let Some(more) = chunk.checked_mul(radix) {
            (chunk, count) = (more, count + 1);
        }
        while !big.is_zero() {
            let mut low = big.divrem_small(chunk);
            for _ in 0..count {
                if low == 0 && big.is_zero() {
                    break;
                }
                int_digits.push(DIGITS[(low % radix) as usize]);
                low /= radix;
            }
        }
    } else {
        int_digits.push(b'0');
    }
    int_digits.reverse();
    let mut s = String::new();
    if neg {
        s.push('-');
    }
    s.push_str(std::str::from_utf8(&int_digits).unwrap_or("0"));
    if !frac_digits.is_empty() {
        s.push('.');
        s.push_str(std::str::from_utf8(&frac_digits).unwrap_or(""));
    }
    s
}

// ---- parseFloat and parseInt -------------------------------------------------------------

/// `parseFloat`: the longest decimal-literal prefix after leading whitespace, or NaN.
pub fn parse_float(units: &[u16]) -> f64 {
    let mut i = 0;
    while i < units.len() && is_js_space(units[i]) {
        i += 1;
    }
    let t = &units[i..];
    let at = |k: usize| -> u8 {
        match t.get(k) {
            Some(&u) if u < 128 => u as u8,
            _ => 0,
        }
    };
    let mut k = 0;
    let neg = at(0) == b'-';
    if at(0) == b'+' || at(0) == b'-' {
        k = 1;
    }
    let infinity = b"Infinity";
    if (0..infinity.len()).all(|j| at(k + j) == infinity[j]) {
        return if neg { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    let start = k;
    let mut int_digits = 0;
    while at(k).is_ascii_digit() {
        k += 1;
        int_digits += 1;
    }
    let mut frac_digits = 0;
    if at(k) == b'.' {
        let save = k;
        k += 1;
        while at(k).is_ascii_digit() {
            k += 1;
            frac_digits += 1;
        }
        if int_digits == 0 && frac_digits == 0 {
            k = save;
        }
    }
    if int_digits + frac_digits == 0 {
        return f64::NAN;
    }
    if at(k) == b'e' || at(k) == b'E' {
        let mut j = k + 1;
        if at(j) == b'+' || at(j) == b'-' {
            j += 1;
        }
        if at(j).is_ascii_digit() {
            while at(j).is_ascii_digit() {
                j += 1;
            }
            k = j;
        }
    }
    let text: String = (start..k).map(|j| at(j) as char).collect();
    let v: f64 = text.parse().unwrap_or(f64::NAN);
    if neg {
        -v
    } else {
        v
    }
}

/// `parseInt(string, radix)` where `radix` is the already converted `ToInt32` value.
pub fn parse_int(units: &[u16], radix: i32) -> f64 {
    let mut i = 0;
    while i < units.len() && is_js_space(units[i]) {
        i += 1;
    }
    let mut neg = false;
    if i < units.len() && (units[i] == b'+' as u16 || units[i] == b'-' as u16) {
        neg = units[i] == b'-' as u16;
        i += 1;
    }
    let mut r = radix;
    let mut strip = true;
    if r != 0 {
        if !(2..=36).contains(&r) {
            return f64::NAN;
        }
        if r != 16 {
            strip = false;
        }
    } else {
        r = 10;
    }
    if strip
        && i + 1 < units.len()
        && units[i] == b'0' as u16
        && (units[i + 1] == b'x' as u16 || units[i + 1] == b'X' as u16)
    {
        i += 2;
        r = 16;
    }
    let digit = |u: u16| -> Option<u32> {
        if u >= 128 {
            return None;
        }
        (u as u8 as char).to_digit(36).filter(|d| *d < r as u32)
    };
    let start = i;
    while i < units.len() && digit(units[i]).is_some() {
        i += 1;
    }
    if i == start {
        return f64::NAN;
    }
    let v = if r == 10 {
        let s: String = units[start..i].iter().map(|&u| u as u8 as char).collect();
        s.parse::<f64>().unwrap_or(f64::NAN)
    } else {
        let mut v = 0f64;
        for &u in &units[start..i] {
            v = v * r as f64 + digit(u).unwrap_or(0) as f64;
        }
        v
    };
    if neg {
        -v
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn to_fixed_rounds_the_exact_binary_value_half_up() {
        assert_eq!(to_fixed(1.005, 2), "1.00");
        assert_eq!(to_fixed(0.5, 0), "1");
        assert_eq!(to_fixed(1.5, 0), "2");
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(-1.5, 0), "-2");
        assert_eq!(to_fixed(123.456, 1), "123.5");
        assert_eq!(to_fixed(0.000001, 7), "0.0000010");
        assert_eq!(to_fixed(0.0, 2), "0.00");
        assert_eq!(to_fixed(-0.0, 2), "0.00");
        assert_eq!(to_fixed(-0.0000001, 2), "-0.00");
        assert_eq!(to_fixed(1e21, 2), "1e+21");
        assert_eq!(to_fixed(123456789012345680000.0, 2), "123456789012345683968.00");
        assert_eq!(to_fixed(0.1, 20), "0.10000000000000000555");
        assert_eq!(to_fixed(f64::NAN, 2), "NaN");
    }

    #[test]
    fn to_exponential_and_precision_match_the_specification() {
        assert_eq!(to_exponential(123.456, Some(2)), "1.23e+2");
        assert_eq!(to_exponential(0.0, Some(2)), "0.00e+0");
        assert_eq!(to_exponential(0.0, None), "0e+0");
        assert_eq!(to_exponential(123.456, None), "1.23456e+2");
        assert_eq!(to_exponential(9.99, Some(1)), "1.0e+1");
        assert_eq!(to_exponential(-1e-7, Some(0)), "-1e-7");
        assert_eq!(to_precision(123.456, 4), "123.5");
        assert_eq!(to_precision(0.000123, 2), "0.00012");
        assert_eq!(to_precision(1e-7, 3), "1.00e-7");
        assert_eq!(to_precision(123456.0, 2), "1.2e+5");
        assert_eq!(to_precision(0.0, 3), "0.00");
        assert_eq!(to_precision(99.99, 3), "100");
        assert_eq!(to_precision(1e21, 3), "1.00e+21");
        assert_eq!(to_precision(25.0, 1), "3e+1");
    }

    #[test]
    fn radix_strings() {
        assert_eq!(to_radix_string(255.0, 16), "ff");
        assert_eq!(to_radix_string(-255.0, 2), "-11111111");
        assert_eq!(to_radix_string(0.5, 2), "0.1");
        assert_eq!(
            to_radix_string(0.1, 2),
            "0.0001100110011001100110011001100110011001100110011001101"
        );
        assert_eq!(to_radix_string(35.0, 36), "z");
        assert_eq!(to_radix_string(1e21, 16), "3635c9adc5dea00000");
    }

    #[test]
    fn parse_float_takes_the_longest_prefix() {
        assert_eq!(parse_float(&units("  2.75abc")), 2.75);
        assert_eq!(parse_float(&units("-.5e1x")), -5.0);
        assert_eq!(parse_float(&units("1e")), 1.0);
        assert_eq!(parse_float(&units("1e+")), 1.0);
        assert_eq!(parse_float(&units("Infinityx")), f64::INFINITY);
        assert_eq!(parse_float(&units("-Infinity")), f64::NEG_INFINITY);
        assert!(parse_float(&units("abc")).is_nan());
        assert!(parse_float(&units(".")).is_nan());
        assert!(parse_float(&units("0x10")) == 0.0);
    }

    #[test]
    fn parse_int_follows_the_radix_rules() {
        assert_eq!(parse_int(&units("  42px"), 0), 42.0);
        assert_eq!(parse_int(&units("0x1f"), 0), 31.0);
        assert_eq!(parse_int(&units("0x1f"), 16), 31.0);
        assert_eq!(parse_int(&units("0x1f"), 10), 0.0);
        assert_eq!(parse_int(&units("-101"), 2), -5.0);
        assert_eq!(parse_int(&units("z"), 36), 35.0);
        assert!(parse_int(&units("9"), 8).is_nan());
        assert!(parse_int(&units("1"), 1).is_nan());
        assert!(parse_int(&units("1"), 37).is_nan());
        assert!(parse_int(&units(""), 0).is_nan());
    }
}
