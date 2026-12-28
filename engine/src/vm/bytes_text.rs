//! `Uint8Array` to and from text: `fromBase64`, `fromHex`, `setFromBase64`, `setFromHex`,
//! `toBase64` and `toHex`.
//!
//! The decoders work on a copy of the input's code units and return what they decoded together
//! with where they stopped, because `setFrom*` must store the bytes decoded before an error. Script
//! can only run while options are read, which is before any byte is touched, so nothing needs rooting
//! past that point. Work is charged like any other copy of the input.

use super::buffer::Ta;
use super::{Argv, Key, Vm, R};
use crate::arena::Handle;
use crate::budget::Budget;
use crate::chars::Chars;
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Value, MAX_STRING_LEN};

/// The index of `Uint8Array` in `buffer::KINDS`.
const UINT8: u8 = 1;
const STANDARD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

#[derive(Clone, Copy, PartialEq)]
pub(super) enum LastChunk {
    Loose,
    Strict,
    StopBeforePartial,
}

/// What a decoder produced: how much input it used, the bytes, and the error it stopped at.
pub(super) struct Decoded {
    read: usize,
    pub(super) bytes: Vec<u8>,
    pub(super) error: Option<&'static str>,
}

impl Vm {
    /// Install the methods on the `Uint8Array` constructor and prototype.
    pub(super) fn install_bytes_text(&mut self) -> R<()> {
        let Value::Object(ctor) = self.realm.typed_ctors[UINT8 as usize] else {
            return Ok(());
        };
        let proto = self.realm.typed_protos[UINT8 as usize];
        self.method(ctor, "fromBase64", 1, from_base64)?;
        self.method(ctor, "fromHex", 1, from_hex)?;
        self.method(proto, "setFromBase64", 1, set_from_base64)?;
        self.method(proto, "setFromHex", 1, set_from_hex)?;
        self.method(proto, "toBase64", 0, to_base64)?;
        self.method(proto, "toHex", 0, to_hex)?;
        Ok(())
    }

    /// `ValidateUint8Array`: the object, whether or not it is in bounds.
    fn this_u8(&mut self, this: Value) -> R<Handle<Obj>> {
        if let Value::Object(h) = this {
            if matches!(self.heap.class(h), Class::Typed { kind: UINT8, .. }) {
                return Ok(h);
            }
        }
        Err(self.type_error("this is not a Uint8Array"))
    }

    /// `this_u8` for a method that writes: the buffer is asked before any argument is read.
    fn this_u8_write(&mut self, this: Value) -> R<Handle<Obj>> {
        let h = self.this_u8(this)?;
        if self.ta_immutable(h) {
            return Err(self.type_error("the ArrayBuffer is immutable"));
        }
        Ok(h)
    }

    /// The array as it is now; a `TypeError` if it is detached or out of bounds.
    fn u8_in_bounds(&mut self, h: Handle<Obj>) -> R<Ta> {
        self.validate_ta(Value::Object(h))
    }

    /// Decode an argument that must already be a string, and hand `then` the result. The units and the
    /// decoded bytes are outside the heap, and counted until `then` returns.
    pub(super) fn with_decoded(
        &mut self,
        v: Value,
        decode: impl FnOnce(&[u16]) -> Decoded,
        then: impl FnOnce(&mut Vm, Decoded) -> R<Value>,
    ) -> R<Value> {
        let Value::String(s) = v else {
            return Err(self.type_error("expected a string"));
        };
        let chars = self.flat_in_room(s)?;
        let n = chars.len() as u64;
        self.heap.budget.charge(Budget::read_fuel(n))?;
        // The array of what was decoded is made next to them.
        self.room_beside(v, 4 * n);
        // The bytes come in a list that doubles.
        self.heap.check_real(5 * n)?;
        self.heap.reserve_external(3 * n)?;
        let d = decode(&chars.to_units());
        let r = then(self, d);
        self.heap.budget.release_external(3 * n);
        r
    }

    /// `GetOptionsObject`: an object, or nothing.
    fn options(&mut self, v: Value) -> R<Option<Handle<Obj>>> {
        match v {
            Value::Undefined => Ok(None),
            Value::Object(h) => Ok(Some(h)),
            _ => Err(self.type_error("options must be an object")),
        }
    }

    fn option(&mut self, o: Option<Handle<Obj>>, name: &str) -> R<Value> {
        let Some(h) = o else { return Ok(Value::Undefined) };
        let k = self.heap.intern_permanent(name)?;
        self.get_obj(h, Key::Atom(k), Value::Object(h))
    }

    /// An option that must be one of a few strings. It is not converted: anything else is an error.
    fn option_text(&mut self, o: Option<Handle<Obj>>, name: &str) -> R<Option<String>> {
        match self.option(o, name)? {
            Value::Undefined => Ok(None),
            Value::String(s) => Ok(Some(self.short_text(s)?)),
            _ => Err(self.type_error(&format!("invalid {name} option"))),
        }
    }

    /// Whether the `alphabet` option asks for base64url.
    fn option_url(&mut self, o: Option<Handle<Obj>>) -> R<bool> {
        match self.option_text(o, "alphabet")?.as_deref() {
            None | Some("base64") => Ok(false),
            Some("base64url") => Ok(true),
            _ => Err(self.type_error("invalid alphabet option")),
        }
    }

    fn option_last_chunk(&mut self, o: Option<Handle<Obj>>) -> R<LastChunk> {
        match self.option_text(o, "lastChunkHandling")?.as_deref() {
            None | Some("loose") => Ok(LastChunk::Loose),
            Some("strict") => Ok(LastChunk::Strict),
            Some("stop-before-partial") => Ok(LastChunk::StopBeforePartial),
            _ => Err(self.type_error("invalid lastChunkHandling option")),
        }
    }

    fn new_u8(&mut self, d: Decoded) -> R<Value> {
        if let Some(e) = d.error {
            return Err(self.syntax_error(e));
        }
        let t = self.make_typed(UINT8, d.bytes.len(), None)?;
        self.store_bytes(&t, &d.bytes);
        Ok(Value::Object(t.obj))
    }

    /// Write `bytes`, which the caller has checked fit, at the start of `t`.
    fn store_bytes(&mut self, t: &Ta, bytes: &[u8]) {
        if let Class::ArrayBuffer(b) = self.heap.class_mut(t.buf) {
            b.data[t.offset..t.offset + bytes.len()].copy_from_slice(bytes);
        }
    }

    /// Store what was decoded, then throw or return `{read, written}`.
    fn finish_set(&mut self, t: &Ta, d: Decoded) -> R<Value> {
        self.store_bytes(t, &d.bytes);
        if let Some(e) = d.error {
            return Err(self.syntax_error(e));
        }
        let o = self.heap.new_object(Some(self.realm.object_proto))?;
        for (name, n) in [("read", d.read), ("written", d.bytes.len())] {
            let k = self.heap.intern_permanent(name)?;
            self.heap.define(o, k, Value::Number(n as f64), PropFlags::DEFAULT)?;
        }
        Ok(Value::Object(o))
    }

    /// The text `encode` makes of the bytes of `t`, at most two characters for each byte and four more.
    /// The copy and the text are outside the heap, and counted until the string is made.
    fn encoded(&mut self, t: &Ta, encode: impl FnOnce(&[u8]) -> Vec<u16>) -> R<Value> {
        let n = t.len as u64;
        self.heap.budget.charge(Budget::read_fuel(n))?;
        // The string is made next to them. The array is alive, as `this`.
        self.make_room(7 * n + 512);
        self.heap.check_real(7 * n + 512)?;
        self.heap.reserve_external(5 * n + 512)?;
        let bytes = match self.heap.class(t.buf) {
            Class::ArrayBuffer(b) => b.data[t.offset..t.offset + t.len].to_vec(),
            _ => Vec::new(),
        };
        let r = self.ascii_string(encode(&bytes));
        self.heap.budget.release_external(5 * n + 512);
        r
    }

    fn ascii_string(&mut self, out: Vec<u16>) -> R<Value> {
        if out.len() > MAX_STRING_LEN {
            return Err(crate::budget::Trap::StringTooLong.into());
        }
        Ok(Value::String(self.heap.new_str(Chars::from_vec(out))?))
    }
}

// ---- base64 ----------------------------------------------------------------------------------

/// The index of the first code unit at or after `i` that is not ASCII white space.
fn skip_space(u: &[u16], mut i: usize) -> usize {
    while matches!(u.get(i), Some(0x09 | 0x0a | 0x0c | 0x0d | 0x20)) {
        i += 1;
    }
    i
}

fn sextet(c: u16, url: bool) -> Option<u32> {
    Some(match u8::try_from(c).ok()? {
        c @ b'A'..=b'Z' => c - b'A',
        c @ b'a'..=b'z' => c - b'a' + 26,
        c @ b'0'..=b'9' => c - b'0' + 52,
        b'+' if !url => 62,
        b'/' if !url => 63,
        b'-' if url => 62,
        b'_' if url => 63,
        _ => return None,
    } as u32)
}

/// Append the one or two bytes of a chunk of two or three characters. False if `strict` and the
/// bits that do not make a whole byte are not zero.
fn final_chunk(out: &mut Vec<u8>, bits: u32, n: usize, strict: bool) -> bool {
    let (bits, spare) = if n == 2 {
        (bits << 12, 0xffff)
    } else {
        (bits << 6, 0xff)
    };
    if strict && bits & spare != 0 {
        return false;
    }
    out.push((bits >> 16) as u8);
    if n == 3 {
        out.push((bits >> 8) as u8);
    }
    true
}

/// The specification's `FromBase64`, stopping once `max` bytes are decoded.
pub(super) fn decode_base64(u: &[u16], url: bool, last: LastChunk, max: usize) -> Decoded {
    let mut d = Decoded {
        read: 0,
        bytes: Vec::with_capacity(max.min(u.len() / 4 * 3 + 2)),
        error: None,
    };
    if max == 0 {
        return d;
    }
    // The current chunk: its characters' bits, and how many there are.
    let (mut bits, mut n, mut i) = (0u32, 0usize, 0usize);
    let fail = |mut d: Decoded, why| {
        d.error = Some(why);
        d
    };
    loop {
        i = skip_space(u, i);
        let Some(&c) = u.get(i) else {
            if n > 0 {
                match last {
                    LastChunk::StopBeforePartial => return d,
                    LastChunk::Strict => return fail(d, "missing base64 padding"),
                    LastChunk::Loose if n == 1 => return fail(d, "incomplete base64 chunk"),
                    LastChunk::Loose => {
                        final_chunk(&mut d.bytes, bits, n, false);
                    }
                }
            }
            d.read = u.len();
            return d;
        };
        i += 1;
        if c == b'=' as u16 {
            if n < 2 {
                return fail(d, "unexpected base64 padding");
            }
            i = skip_space(u, i);
            if n == 2 {
                match u.get(i) {
                    None if last == LastChunk::StopBeforePartial => return d,
                    None => return fail(d, "incomplete base64 padding"),
                    Some(&c) if c == b'=' as u16 => i = skip_space(u, i + 1),
                    Some(_) => {}
                }
            }
            if i < u.len() {
                return fail(d, "unexpected character after base64 padding");
            }
            if !final_chunk(&mut d.bytes, bits, n, last == LastChunk::Strict) {
                return fail(d, "unused bits in the last base64 chunk are not zero");
            }
            d.read = u.len();
            return d;
        }
        let Some(v) = sextet(c, url) else {
            return fail(d, "invalid base64 character");
        };
        // A chunk that could only end with more bytes than there is room for is left unread.
        let room = max - d.bytes.len();
        if (room == 1 && n == 2) || (room == 2 && n == 3) {
            return d;
        }
        bits = bits << 6 | v;
        n += 1;
        if n == 4 {
            d.bytes.extend([(bits >> 16) as u8, (bits >> 8) as u8, bits as u8]);
            (bits, n) = (0, 0);
            d.read = i;
            if d.bytes.len() == max {
                return d;
            }
        }
    }
}

/// `Uint8Array.fromBase64(string, options)`.
fn from_base64(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let text = vm.arg(args, 0);
    if !matches!(text, Value::String(_)) {
        return Err(vm.type_error("Uint8Array.fromBase64 requires a string"));
    }
    let o = vm.options(vm.arg(args, 1))?;
    let url = vm.option_url(o)?;
    let last = vm.option_last_chunk(o)?;
    vm.with_decoded(text, |u| decode_base64(u, url, last, usize::MAX), Vm::new_u8)
}

/// `Uint8Array.prototype.setFromBase64(string, options)`.
fn set_from_base64(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_u8_write(this)?;
    let text = vm.arg(args, 0);
    if !matches!(text, Value::String(_)) {
        return Err(vm.type_error("Uint8Array.prototype.setFromBase64 requires a string"));
    }
    let o = vm.options(vm.arg(args, 1))?;
    let url = vm.option_url(o)?;
    let last = vm.option_last_chunk(o)?;
    let t = vm.u8_in_bounds(h)?;
    vm.with_decoded(
        text,
        |u| decode_base64(u, url, last, t.len),
        |vm, d| vm.finish_set(&t, d),
    )
}

/// `Uint8Array.prototype.toBase64(options)`.
fn to_base64(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_u8(this)?;
    let o = vm.options(vm.arg(args, 0))?;
    let url = vm.option_url(o)?;
    let omit = vm.option(o, "omitPadding")?;
    let omit = vm.to_boolean(omit);
    let t = vm.u8_in_bounds(h)?;
    vm.encoded(&t, |bytes| encode_base64(bytes, url, !omit))
}

/// The base64 text of `bytes`, with `=` at the end if `pad`.
pub(super) fn encode_base64<T: From<u8>>(bytes: &[u8], url: bool, pad: bool) -> Vec<T> {
    let table = if url { URL } else { STANDARD };
    let mut out = Vec::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let bits =
            (c[0] as u32) << 16 | (c.get(1).copied().unwrap_or(0) as u32) << 8 | c.get(2).copied().unwrap_or(0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                out.push(T::from(table[(bits >> (18 - 6 * k) & 63) as usize]));
            } else if pad {
                out.push(T::from(b'='));
            }
        }
    }
    out
}

// ---- hex -------------------------------------------------------------------------------------

fn hex_digit(c: u16) -> Option<u8> {
    Some(match u8::try_from(c).ok()? {
        c @ b'0'..=b'9' => c - b'0',
        c @ b'a'..=b'f' => c - b'a' + 10,
        c @ b'A'..=b'F' => c - b'A' + 10,
        _ => return None,
    })
}

/// The specification's `FromHex`, stopping once `max` bytes are decoded.
fn decode_hex(u: &[u16], max: usize) -> Decoded {
    let mut d = Decoded {
        read: 0,
        bytes: Vec::new(),
        error: None,
    };
    if !u.len().is_multiple_of(2) {
        d.error = Some("a hex string must have an even length");
        return d;
    }
    d.bytes.reserve_exact((u.len() / 2).min(max));
    for pair in u.chunks(2).take(max) {
        let (Some(a), Some(b)) = (hex_digit(pair[0]), hex_digit(pair[1])) else {
            d.error = Some("invalid hex character");
            return d;
        };
        d.bytes.push(a << 4 | b);
        d.read += 2;
    }
    d
}

/// `Uint8Array.fromHex(string)`.
fn from_hex(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    vm.with_decoded(vm.arg(args, 0), |u| decode_hex(u, usize::MAX), Vm::new_u8)
}

/// `Uint8Array.prototype.setFromHex(string)`.
fn set_from_hex(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.this_u8_write(this)?;
    let text = vm.arg(args, 0);
    if !matches!(text, Value::String(_)) {
        return Err(vm.type_error("Uint8Array.prototype.setFromHex requires a string"));
    }
    let t = vm.u8_in_bounds(h)?;
    vm.with_decoded(text, |u| decode_hex(u, t.len), |vm, d| vm.finish_set(&t, d))
}

/// `Uint8Array.prototype.toHex()`.
fn to_hex(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let h = vm.this_u8(this)?;
    let t = vm.u8_in_bounds(h)?;
    vm.encoded(&t, |bytes| {
        let mut out = Vec::with_capacity(bytes.len() * 2);
        for b in bytes {
            out.extend([DIGITS[(b >> 4) as usize] as u16, DIGITS[(b & 15) as usize] as u16]);
        }
        out
    })
}
