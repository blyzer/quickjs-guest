//! `encodeURI`, `encodeURIComponent`, `decodeURI` and `decodeURIComponent`, following the
//! specification's `Encode` and `Decode` algorithms over UTF-16 code units, and the older `escape` and `unescape`
//! (Annex B), which know nothing of characters and write a unit above 255 as `%uXXXX`.
//!
//! The work is charged like any other copy: `copy_fuel` of the input length up front, and the
//! output as it is written (`string::Text`).

use super::string::{code_point_at_index, Text};
use super::{Argv, Vm, R};
use crate::budget::Budget;
use crate::chars::Chars;
use crate::value::{Value, MAX_STRING_LEN};

/// Characters `encodeURIComponent` leaves alone besides ASCII letters and digits.
const UNRESERVED_MARKS: &[u8] = b"-_.!~*'()";
/// Reserved characters, plus `#`, that `encodeURI` leaves alone and `decodeURI` leaves encoded.
const RESERVED: &[u8] = b";/?:@&=+$,";

impl Vm {
    pub(super) fn install_uri(&mut self) -> R<()> {
        let g = self.global;
        self.method(g, "encodeURI", 1, encode_uri)?;
        self.method(g, "encodeURIComponent", 1, encode_uri_component)?;
        self.method(g, "decodeURI", 1, decode_uri)?;
        self.method(g, "decodeURIComponent", 1, decode_uri_component)?;
        self.method(g, "escape", 1, escape)?;
        self.method(g, "unescape", 1, unescape)?;
        Ok(())
    }

    fn uri_error(&mut self, msg: &str) -> super::Ex {
        match self.make_error(self.realm.uri_error_proto, msg) {
            Ok(v) => super::Ex::Throw(v),
            Err(e) => e,
        }
    }
}

fn encode_uri(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    encode(vm, args, true)
}

fn encode_uri_component(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    encode(vm, args, false)
}

fn decode_uri(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    decode(vm, args, true)
}

fn decode_uri_component(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    decode(vm, args, false)
}

fn unescaped(u: u16, whole_uri: bool) -> bool {
    if u >= 128 {
        return false;
    }
    let b = u as u8;
    b.is_ascii_alphanumeric() || UNRESERVED_MARKS.contains(&b) || (whole_uri && (RESERVED.contains(&b) || b == b'#'))
}

/// The text of the argument, and `f` with it and the text to fill. Reading a unit is paid for here, each one
/// written by the text. The argument's string is a root meanwhile: a collection can run when the text grows.
fn coded(vm: &mut Vm, args: Argv, f: impl FnOnce(&mut Vm, &Chars, &mut Text) -> R<()>) -> R<Value> {
    let h = vm.to_string(vm.arg(args, 0))?;
    vm.with_root(Value::String(h), |vm| {
        let c = vm.flat_in_room(h)?;
        vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
        Text::build_near(vm, 0, false, |vm, out| f(vm, &c, out))
    })
}

/// Where the units from `k` on that stay as they are end.
fn run_end(c: &Chars, k: usize, stays: impl Fn(u16) -> bool) -> usize {
    c.units_in(k, c.len())
        .position(|u| !stays(u))
        .map_or(c.len(), |n| k + n)
}

fn encode(vm: &mut Vm, args: Argv, whole_uri: bool) -> R<Value> {
    coded(vm, args, |vm, s, out| {
        let mut k = 0;
        while k < s.len() {
            let run = run_end(s, k, |u| unescaped(u, whole_uri));
            out.push(vm, s, k, run)?;
            k = run;
            if k == s.len() {
                break;
            }
            // A code point; a lone surrogate is malformed.
            let (cp, width) = code_point_at_index(s, k);
            k += width;
            let ch = char::from_u32(cp).ok_or_else(|| vm.uri_error("URI malformed"))?;
            let mut escaped = [0u16; 12];
            let mut n = 0;
            for b in ch.encode_utf8(&mut [0u8; 4]).bytes() {
                for u in [
                    b'%',
                    b"0123456789ABCDEF"[(b >> 4) as usize],
                    b"0123456789ABCDEF"[(b & 15) as usize],
                ] {
                    escaped[n] = u16::from(u);
                    n += 1;
                }
            }
            if out.len() + n > MAX_STRING_LEN {
                return Err(vm.range_error("Invalid string length"));
            }
            out.push_units(vm, &escaped[..n])?;
        }
        Ok(())
    })
}

/// The last `n` hexadecimal digits of `v`, as `%` escapes have them.
fn hex_digits<const N: usize>(v: u16) -> [u16; N] {
    std::array::from_fn(|i| u16::from(b"0123456789ABCDEF"[(v >> (4 * (N - 1 - i))) as usize & 15]))
}

fn escape(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let stays = |u: u16| u < 128 && ((u as u8).is_ascii_alphanumeric() || b"@*_+-./".contains(&(u as u8)));
    coded(vm, args, |vm, s, out| {
        let mut k = 0;
        while k < s.len() {
            let run = run_end(s, k, stays);
            out.push(vm, s, k, run)?;
            k = run;
            if k == s.len() {
                break;
            }
            let u = s.unit(k);
            k += 1;
            if out.len() + if u < 256 { 3 } else { 6 } > MAX_STRING_LEN {
                return Err(vm.range_error("Invalid string length"));
            }
            if u < 256 {
                let [a, b] = hex_digits(u);
                out.push_units(vm, &[u16::from(b'%'), a, b])?;
            } else {
                let [a, b, c, d] = hex_digits(u);
                out.push_units(vm, &[u16::from(b'%'), u16::from(b'u'), a, b, c, d])?;
            }
        }
        Ok(())
    })
}

fn unescape(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    coded(vm, args, |vm, s, out| {
        // Every `%` is looked at for digits, which is more than the copy that is paid for.
        vm.heap.budget.charge(Budget::read_fuel(s.len() as u64))?;
        // The number in the `n` digits from `i` on.
        let number = |i: usize, n: usize| -> Option<u16> {
            (i + n <= s.len()).then_some(())?;
            s.units_in(i, i + n)
                .try_fold(0, |v, u| Some(v << 4 | u16::from(hex(u)?)))
        };
        let mut k = 0;
        while k < s.len() {
            let run = run_end(s, k, |u| u != u16::from(b'%'));
            out.push(vm, s, k, run)?;
            k = run;
            if k == s.len() {
                break;
            }
            let long = k + 1 < s.len() && s.unit(k + 1) == u16::from(b'u');
            let (u, width) = match (long.then(|| number(k + 2, 4)).flatten(), number(k + 1, 2)) {
                (Some(u), _) => (u, 6),
                (None, Some(u)) => (u, 3),
                // What is no escape stays as it is.
                (None, None) => (u16::from(b'%'), 1),
            };
            out.push_units(vm, &[u])?;
            k += width;
        }
        Ok(())
    })
}

fn hex(u: u16) -> Option<u8> {
    match u {
        0x30..=0x39 => Some((u - 0x30) as u8),
        0x41..=0x46 => Some((u - 0x41 + 10) as u8),
        0x61..=0x66 => Some((u - 0x61 + 10) as u8),
        _ => None,
    }
}

fn decode(vm: &mut Vm, args: Argv, whole_uri: bool) -> R<Value> {
    coded(vm, args, |vm, s, out| {
        // `%XX` at `i`, as a byte.
        let byte_at = |i: usize| -> Option<u8> {
            if i + 2 >= s.len() || s.unit(i) != u16::from(b'%') {
                return None;
            }
            Some(hex(s.unit(i + 1))? << 4 | hex(s.unit(i + 2))?)
        };
        let mut k = 0;
        while k < s.len() {
            let run = run_end(s, k, |u| u != u16::from(b'%'));
            out.push(vm, s, k, run)?;
            k = run;
            if k == s.len() {
                break;
            }
            let start = k;
            let b = match byte_at(k) {
                Some(b) => b,
                None => return Err(vm.uri_error("URI malformed")),
            };
            k += 3;
            if b < 0x80 {
                // An ASCII character: `decodeURI` leaves the reserved set (and `#`) encoded.
                if whole_uri && (RESERVED.contains(&b) || b == b'#') {
                    out.push(vm, s, start, k)?;
                } else {
                    out.push_units(vm, &[u16::from(b)])?;
                }
                continue;
            }
            // A multi-byte sequence: the lead byte says how many continuation bytes follow.
            let n = match b {
                0xC0..=0xDF => 2,
                0xE0..=0xEF => 3,
                0xF0..=0xF7 => 4,
                _ => return Err(vm.uri_error("URI malformed")),
            };
            let mut bytes = [b, 0, 0, 0];
            for slot in bytes.iter_mut().take(n).skip(1) {
                match byte_at(k) {
                    Some(cb) if cb & 0xC0 == 0x80 => *slot = cb,
                    _ => return Err(vm.uri_error("URI malformed")),
                }
                k += 3;
            }
            // Rejects overlong forms, surrogates and values above U+10FFFF.
            let ch = match std::str::from_utf8(&bytes[..n]).ok().and_then(|t| t.chars().next()) {
                Some(ch) => ch,
                None => return Err(vm.uri_error("URI malformed")),
            };
            out.push_units(vm, ch.encode_utf16(&mut [0u16; 2]))?;
        }
        Ok(())
    })
}
