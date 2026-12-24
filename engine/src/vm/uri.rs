//! `encodeURI`, `encodeURIComponent`, `decodeURI` and `decodeURIComponent`, following the
//! specification's `Encode` and `Decode` algorithms over UTF-16 code units.
//!
//! The work is charged like any other copy: `copy_fuel` of the input length up front, and the
//! output string is charged by the heap when it is built. Nothing here calls into script after
//! the argument has been converted, so no value needs rooting.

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
    b.is_ascii_alphanumeric()
        || UNRESERVED_MARKS.contains(&b)
        || (whole_uri && (RESERVED.contains(&b) || b == b'#'))
}

fn encode(vm: &mut Vm, args: Argv, whole_uri: bool) -> R<Value> {
    let h = vm.to_string(vm.arg(args, 0))?;
    let c = vm.heap.flat(h)?;
    vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
    let s = c.to_units();
    let mut out: Vec<u16> = Vec::with_capacity(s.len());
    let mut k = 0;
    while k < s.len() {
        let u = s[k];
        if unescaped(u, whole_uri) {
            out.push(u);
            k += 1;
            continue;
        }
        // A code point; a lone surrogate is malformed.
        let cp: u32 = if (0xDC00..=0xDFFF).contains(&u) {
            return Err(vm.uri_error("URI malformed"));
        } else if (0xD800..=0xDBFF).contains(&u) {
            k += 1;
            match s.get(k) {
                Some(&lo) if (0xDC00..=0xDFFF).contains(&lo) => {
                    0x10000 + (((u as u32) - 0xD800) << 10) + (lo as u32 - 0xDC00)
                }
                _ => return Err(vm.uri_error("URI malformed")),
            }
        } else {
            u as u32
        };
        k += 1;
        let ch = char::from_u32(cp).ok_or_else(|| vm.uri_error("URI malformed"))?;
        let mut buf = [0u8; 4];
        for b in ch.encode_utf8(&mut buf).bytes() {
            out.push(b'%' as u16);
            out.push(b"0123456789ABCDEF"[(b >> 4) as usize] as u16);
            out.push(b"0123456789ABCDEF"[(b & 15) as usize] as u16);
        }
        if out.len() > MAX_STRING_LEN {
            return Err(vm.range_error("Invalid string length"));
        }
        vm.heap.budget.check_fits(2 * out.len() as u64)?;
    }
    let r = vm.heap.new_str(Chars::from_vec(out))?;
    Ok(Value::String(r))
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
    let h = vm.to_string(vm.arg(args, 0))?;
    let c = vm.heap.flat(h)?;
    vm.heap.budget.charge(Budget::copy_fuel(c.len() as u64))?;
    let s = c.to_units();
    let mut out: Vec<u16> = Vec::with_capacity(s.len());
    let mut k = 0;
    // `%XX` at `i`, as a byte.
    let byte_at = |i: usize| -> Option<u8> {
        if s.get(i) != Some(&(b'%' as u16)) {
            return None;
        }
        Some(hex(*s.get(i + 1)?)? << 4 | hex(*s.get(i + 2)?)?)
    };
    while k < s.len() {
        let u = s[k];
        if u != b'%' as u16 {
            out.push(u);
            k += 1;
            continue;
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
                out.extend_from_slice(&s[start..k]);
            } else {
                out.push(b as u16);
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
        let mut buf = [0u16; 2];
        out.extend_from_slice(ch.encode_utf16(&mut buf));
    }
    let r = vm.heap.new_str(Chars::from_vec(out))?;
    Ok(Value::String(r))
}
