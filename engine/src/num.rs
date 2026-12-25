//! Number to string and string to number, as the language defines them.

use crate::chars::Chars;
use std::cmp::Ordering;
use std::fmt::Write;

/// The text of a number while it is built: ASCII, at most 25 bytes long.
pub(crate) struct Text {
    buf: [u8; 32],
    len: usize,
}

impl Text {
    fn push(&mut self, b: &[u8]) {
        self.buf[self.len..self.len + b.len()].copy_from_slice(b);
        self.len += b.len();
    }

    fn zeros(&mut self, n: usize) {
        self.push(&[b'0'; 21][..n]);
    }

    /// The decimal digits of `n`.
    fn integer(&mut self, mut n: u64) {
        let mut digits = [0u8; 20];
        let mut at = digits.len();
        loop {
            at -= 1;
            digits[at] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        self.push(&digits[at..]);
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl std::fmt::Write for Text {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.push(s.as_bytes());
        Ok(())
    }
}

/// Up to here every integer is a double of its own, so its digits are its shortest text.
const MAX_EXACT: u64 = 1 << 53;

fn number_text(x: f64) -> Text {
    let mut t = Text { buf: [0; 32], len: 0 };
    if x.is_nan() {
        t.push(b"NaN");
        return t;
    }
    if x < 0.0 {
        t.push(b"-");
    }
    let x = x.abs();
    let int = x as u64;
    if int as f64 == x && int <= MAX_EXACT {
        t.integer(int);
        return t;
    }
    if x.is_infinite() {
        t.push(b"Infinity");
        return t;
    }
    let (digits, exp) = shortest(x);
    let digits = digits.as_bytes();
    let n = exp + 1;
    let k = digits.len() as i32;
    if k <= n && n <= 21 {
        t.push(digits);
        t.zeros((n - k) as usize);
    } else if 0 < n && n <= 21 {
        t.push(&digits[..n as usize]);
        t.push(b".");
        t.push(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        t.push(b"0.");
        t.zeros(-n as usize);
        t.push(digits);
    } else {
        t.push(&digits[..1]);
        if k > 1 {
            t.push(b".");
            t.push(&digits[1..]);
        }
        t.push(if n > 0 { b"e+" } else { b"e-" });
        t.integer((n - 1).unsigned_abs() as u64);
    }
    t
}

/// The shortest digits that read back as `x`, which is positive and finite, and the power of ten of the
/// first one.
pub(crate) fn shortest(x: f64) -> (Text, i32) {
    // `{:e}` prints them: "d.ddde-n".
    let mut sci = Text { buf: [0; 32], len: 0 };
    write!(sci, "{x:e}").expect("a double's shortest digits fit");
    let sci = sci.as_bytes();
    let e = sci.iter().position(|&b| b == b'e').expect("an exponent");
    let mut digits = Text { buf: [0; 32], len: 0 };
    digits.push(&sci[..1]);
    if e > 1 {
        digits.push(&sci[2..e]);
    }
    let exp = sci[e + 1..]
        .iter()
        .filter(|b| b.is_ascii_digit())
        .fold(0i32, |v, &b| 10 * v + (b - b'0') as i32);
    let exp = if sci[e + 1] == b'-' { -exp } else { exp };
    even_of_two(&mut digits.buf[..digits.len], exp, x);
    (digits, exp)
}

/// `digits` are the shortest that read back as `x`. When `x` is exactly halfway between them and
/// the ones just below, both are right, and the language recommends the even one; the standard
/// library gives the upper. `2^-25` is such a number.
fn even_of_two(digits: &mut [u8], exp: i32, x: f64) {
    // From 2^53 on no `x` is halfway: it would be 5 * 10^m times an odd number, so 2^m is the largest
    // power of two that divides it and doubles are at most 2^m apart there, while the text would have
    // to read back as `x` from 5 * 10^m away.
    const NO_HALVES: f64 = 9007199254740992.0;
    let last = digits.len() - 1;
    // Halfway means a multiple of 5 in the next decimal place and nothing after it. Below one that
    // place is the 18th at most, so `x` is a multiple of 2^-25: most fractions stop here.
    if digits[last].is_multiple_of(2) || x >= NO_HALVES || (x * 33554432.0).fract() != 0.0 {
        return;
    }
    // In units of 2^-26 and with `places` decimal places both are whole numbers: `x` has to be the text less
    // a half. Neither passes 10^17 * 2^26, as the text is about `x`, and there are 24 places at most.
    let text = digits.iter().fold(0u128, |v, &b| 10 * v + (b - b'0') as u128);
    let (half_less, exact) = ((2 * text - 1) << 25, 2 * (x * 33554432.0) as u128);
    let places = last as i32 - exp;
    let ten = 10u128.pow(places.unsigned_abs());
    let halfway = if places >= 0 {
        exact * ten == half_less
    } else {
        exact == half_less * ten
    };
    if halfway {
        // The one below must read back as `x` too (it does not just above some powers of two): it does when it
        // is no further away than half of the step down from `x`, and at exactly half when `x` is even.
        const UNIT: f64 = (1u128 << 78) as f64;
        let step = ((x - x.next_down()) * UNIT) as u128;
        let near = match step.checked_mul(ten) {
            _ if places < 0 => Ordering::Less,
            None => Ordering::Greater,
            Some(step) => step.cmp(&(1 << 78)),
        };
        if near.is_gt() || (near.is_eq() && x.to_bits().is_multiple_of(2)) {
            digits[last] -= 1;
        }
    }
}

/// Fuel for the text of `x`. One double in 250 or so takes the standard library's slow way, which takes
/// longer the further the exponent is from 0, and a script can choose such a one. Integers never do.
pub fn text_fuel(x: f64) -> u64 {
    const EXACT: f64 = 9007199254740992.0;
    if !x.is_finite() || (x.abs() < EXACT && x.fract() == 0.0) {
        return 0;
    }
    let exp = (x.to_bits() >> 52 & 0x7ff) as i64 - 1023;
    3 + exp.unsigned_abs() / 64
}

/// Fuel for having read `text` as the number `x`, beyond that for its length. More digits than 19 can need
/// exact arithmetic, which takes microseconds: the longer the further from 1 the number is, and the longer the
/// more digits there are, of which 768 count.
pub fn digits_fuel(text: impl Iterator<Item = u16>, x: f64) -> u64 {
    let zero = u16::from(b'0');
    let digits = text
        .take_while(|u| u | 0x20 != u16::from(b'e'))
        .filter(|u| (zero..=u16::from(b'9')).contains(u))
        .skip_while(|&u| u == zero)
        .count() as u64;
    if digits < 20 {
        return 0;
    }
    let near = x.is_finite() && x != 0.0;
    let exp = if near {
        (x.to_bits() >> 52 & 0x7ff) as i64 - 1023
    } else {
        1023
    };
    100 + exp.unsigned_abs() / 6 + digits.min(800) / 2
}

/// `Number::toString(x)` with radix 10.
pub fn number_to_string(x: f64) -> String {
    number_text(x).as_bytes().iter().map(|&b| b as char).collect()
}

/// `number_to_string` as the contents of a string.
pub fn number_to_chars(x: f64) -> Chars {
    Chars::from_latin1(number_text(x).as_bytes())
}

pub fn is_js_space(u: u16) -> bool {
    matches!(
        u,
        0x09 | 0x0A | 0x0B | 0x0C | 0x0D | 0x20 | 0xA0 | 0x1680 | 0x2000
            ..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000 | 0xFEFF
    )
}

/// `StringToNumber`: the numeric value of a string, or NaN.
pub fn string_to_number(units: &[u16]) -> f64 {
    let mut start = 0;
    let mut end = units.len();
    while start < end && is_js_space(units[start]) {
        start += 1;
    }
    while end > start && is_js_space(units[end - 1]) {
        end -= 1;
    }
    let t = &units[start..end];
    if t.is_empty() {
        return 0.0;
    }
    if t.iter().any(|&u| u > 0x7f) {
        return f64::NAN;
    }
    let s: String = t.iter().map(|&u| u as u8 as char).collect();
    let radix = |digits: &str, base: u32| -> f64 {
        if digits.is_empty() {
            return f64::NAN;
        }
        let mut v = 0f64;
        for c in digits.chars() {
            match c.to_digit(base) {
                Some(d) => v = v * base as f64 + d as f64,
                None => return f64::NAN,
            }
        }
        v
    };
    if let Some(rest) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return radix(rest, 16);
    }
    if let Some(rest) = s.strip_prefix("0o").or_else(|| s.strip_prefix("0O")) {
        return radix(rest, 8);
    }
    if let Some(rest) = s.strip_prefix("0b").or_else(|| s.strip_prefix("0B")) {
        return radix(rest, 2);
    }
    let (sign, body) = match s.as_bytes()[0] {
        b'+' => (1.0, &s[1..]),
        b'-' => (-1.0, &s[1..]),
        _ => (1.0, &s[..]),
    };
    if body == "Infinity" {
        return sign * f64::INFINITY;
    }
    // StrDecimalLiteral: digits [. digits] [e [+-] digits], either part of the
    // mantissa optional but not both.
    let b = body.as_bytes();
    let mut i = 0;
    let mut int_digits = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
        int_digits += 1;
    }
    let mut frac_digits = 0;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            frac_digits += 1;
        }
    }
    if int_digits + frac_digits == 0 {
        return f64::NAN;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let mut exp_digits = 0;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            exp_digits += 1;
        }
        if exp_digits == 0 {
            return f64::NAN;
        }
    }
    if i != b.len() {
        return f64::NAN;
    }
    match body.parse::<f64>() {
        Ok(v) => sign * v,
        Err(_) => f64::NAN,
    }
}

/// True when `s` is the canonical text of an array index (0 to 2^32 - 2).
pub fn array_index(s: &[u16]) -> Option<u32> {
    if s.is_empty() || s.len() > 10 {
        return None;
    }
    if s[0] == b'0' as u16 {
        return if s.len() == 1 { Some(0) } else { None };
    }
    let mut v: u64 = 0;
    for &u in s {
        if !(b'0' as u16..=b'9' as u16).contains(&u) {
            return None;
        }
        v = v * 10 + (u - b'0' as u16) as u64;
    }
    if v < u32::MAX as u64 {
        Some(v as u32)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn formats_like_the_language() {
        let cases: &[(f64, &str)] = &[
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (1.5, "1.5"),
            (-2.25, "-2.25"),
            (100.0, "100"),
            (1e21, "1e+21"),
            (1e20, "100000000000000000000"),
            (123456789012345680000.0, "123456789012345680000"),
            (1e-6, "0.000001"),
            (1e-7, "1e-7"),
            (1.2e-7, "1.2e-7"),
            (0.1 + 0.2, "0.30000000000000004"),
            (f64::MAX, "1.7976931348623157e+308"),
            (5e-324, "5e-324"),
            (f64::NAN, "NaN"),
            (f64::INFINITY, "Infinity"),
            (f64::NEG_INFINITY, "-Infinity"),
        ];
        for (x, want) in cases {
            assert_eq!(number_to_string(*x), *want, "{x:?}");
        }
    }

    #[test]
    fn of_two_equally_near_texts_the_even_one() {
        // Checked against the exact expansions: 2^-25 is 2.98023223876953125e-8.
        for (x, want) in [
            (2f64.powi(-25), "2.9802322387695312e-8"),
            (-(2f64.powi(-25)), "-2.9802322387695312e-8"),
            (2f64.powi(-24), "5.960464477539063e-8"),
            (5.0 + 2f64.powi(-25), "5.000000029802322"),
            (0.5, "0.5"),
            (1.5, "1.5"),
            (5e-324, "5e-324"),
        ] {
            assert_eq!(number_to_string(x), want);
        }
    }

    /// The slow and obvious way, from the digits `{:e}` prints: what `number_text` must equal.
    fn plain(x: f64) -> String {
        if x < 0.0 {
            return format!("-{}", plain(-x));
        }
        if x == 0.0 {
            return "0".into();
        }
        let sci = format!("{x:e}");
        let (mantissa, exp) = sci.split_once('e').unwrap();
        let digits = mantissa.replace('.', "");
        let n = exp.parse::<i32>().unwrap() + 1;
        let k = digits.len() as i32;
        if k <= n && n <= 21 {
            digits + &"0".repeat((n - k) as usize)
        } else if 0 < n && n <= 21 {
            format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
        } else if -6 < n && n <= 0 {
            format!("0.{}{digits}", "0".repeat(-n as usize))
        } else {
            let e = if n > 0 {
                format!("+{}", n - 1)
            } else {
                format!("{}", n - 1)
            };
            if k == 1 {
                format!("{digits}e{e}")
            } else {
                format!("{}.{}e{e}", &digits[..1], &digits[1..])
            }
        }
    }

    #[test]
    fn number_text_agrees_with_the_plain_way() {
        let check = |x: f64| {
            let (got, want) = (number_to_string(x), plain(x));
            assert_eq!(number_to_chars(x).to_rust_string(), got);
            // Of two equally near texts the plain way takes the upper one and the language the even.
            let last = |s: &str| s.split('e').next().unwrap().bytes().next_back().unwrap();
            let tie = got.parse() == Ok(x) && last(&got) % 2 == 0 && last(&got) + 1 == last(&want);
            assert!(got == want || (tie && got.len() == want.len()), "{x:?}: {got} {want}");
            // It is such a tie exactly when all the digits of `x` say so.
            let (sci, all) = (format!("{:e}", x.abs()), format!("{:.60e}", x.abs()));
            let digits = |s: &str| -> Vec<u8> { s.split('e').next().unwrap().bytes().filter(|&b| b != b'.').collect() };
            let (short, all) = (digits(&sci), digits(&all));
            let n = short.len();
            let half = x != 0.0
                && short[n - 1] % 2 == 1
                && all[n - 1] + 1 == short[n - 1]
                && all[n] == b'5'
                && all[n + 1..].iter().all(|&b| b == b'0');
            assert!(half || got == want, "{x:?}: {got} {want}");
            if half && got == want {
                // The text below reads back as another number.
                let e = sci.find('e').unwrap();
                let lower = format!("{}{}{}", &sci[..e - 1], (short[n - 1] - 1) as char, &sci[e..]);
                assert_ne!(lower.parse(), Ok(x.abs()), "{x:?}: {got}");
            }
        };
        // Around every power of two and of ten, where integers stop being exact and forms change.
        for x in (-1074..1024)
            .map(|e| 2f64.powi(e))
            .chain((-323..=308).map(|e| 10f64.powi(e)))
        {
            for x in [x, x.next_up(), x.next_down(), x + 1.0, x - 1.0, x * 1.5, 3.0 * x / 7.0] {
                if x.is_finite() {
                    check(x);
                    check(-x);
                }
            }
        }
        let mut bits = 1u64;
        for i in 0..20000 {
            bits = bits.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let x = f64::from_bits(bits);
            if x.is_finite() {
                check(x);
            }
            check((bits >> (i % 53)) as f64);
            check((bits >> 40) as f64 / 64.0);
            // Few digits and many, down to the smallest unit there can be a half in.
            check((bits >> (11 + i % 53)) as f64 / 33554432.0);
            check((bits >> (11 + i % 53)) as f64 / 2f64.powi(i % 60));
        }
    }

    #[test]
    fn parses_like_the_language() {
        let cases: &[(&str, f64)] = &[
            ("", 0.0),
            ("  12  ", 12.0),
            ("1.", 1.0),
            (".5", 0.5),
            ("+1e2", 100.0),
            ("-0x10", f64::NAN),
            ("0x10", 16.0),
            ("0b11", 3.0),
            ("0o17", 15.0),
            ("Infinity", f64::INFINITY),
            ("-Infinity", f64::NEG_INFINITY),
            ("inf", f64::NAN),
            ("1_0", f64::NAN),
            ("1e", f64::NAN),
            (".", f64::NAN),
            ("12px", f64::NAN),
        ];
        for (s, want) in cases {
            let got = string_to_number(&u(s));
            assert!(
                got == *want || (got.is_nan() && want.is_nan()),
                "{s:?}: {got} vs {want}"
            );
        }
    }

    #[test]
    fn array_indices_are_canonical() {
        assert_eq!(array_index(&u("0")), Some(0));
        assert_eq!(array_index(&u("42")), Some(42));
        assert_eq!(array_index(&u("007")), None);
        assert_eq!(array_index(&u("-1")), None);
        assert_eq!(array_index(&u("4294967295")), None);
        assert_eq!(array_index(&u("4294967294")), Some(4294967294));
    }
}
