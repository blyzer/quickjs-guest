//! `ArrayBuffer`, `DataView`, and what both typed arrays and the view need: the byte codec of
//! each element type, the integer-indexed exotic behaviour of a typed array's own properties, and
//! the species lookup. Bytes are little-endian everywhere, so a run is the same on every host.

use super::array::to_integer;
use super::ops::{to_int32, to_uint32};
use super::{Argv, Key, NativeFn, Vm, R};
use crate::arena::{move_to_room, Handle};
use crate::atom::Atom;
use crate::bigint::Big;
use crate::budget::Budget;
use crate::float16;
use crate::num::{number_to_string, string_to_number, text_fuel};
use crate::shape::PropFlags;
use crate::value::{exact, Buf, Class, Obj, Value, LEN_AUTO};

/// The element types, in the order `Class::Typed::kind` numbers them: name and bytes per element.
pub(super) const KINDS: [(&str, usize); N_KINDS] = [
    ("Int8Array", 1),
    ("Uint8Array", 1),
    ("Uint8ClampedArray", 1),
    ("Int16Array", 2),
    ("Uint16Array", 2),
    ("Int32Array", 4),
    ("Uint32Array", 4),
    ("Float32Array", 4),
    ("Float64Array", 8),
    ("BigInt64Array", 8),
    ("BigUint64Array", 8),
    ("Float16Array", 2),
];
/// How many element types there are: the length of every per-kind table.
pub(super) const N_KINDS: usize = 12;

/// Whether `kind` stores BigInts (`BigInt64Array` is 9, `BigUint64Array` 10): the
/// `[[ContentType]]` of the typed array.
pub(super) fn is_big_kind(kind: u8) -> bool {
    matches!(kind, 9 | 10)
}

/// One element, as the algorithms that copy, reorder and compare them carry it: a Number for the
/// ten numeric types, the signed 64-bit value for `BigInt64Array`, the unsigned one for
/// `BigUint64Array`. A BigInt value is only made when script has to see one.
#[derive(Clone, Copy, Debug)]
pub(super) enum Raw {
    N(f64),
    I(i64),
    U(u64),
}
const MAX_SAFE: f64 = 9007199254740991.0;
/// The most bytes one buffer may hold. A request beyond it is a `RangeError`; one within it is
/// charged against the memory limit like any other allocation.
pub(super) const MAX_BUFFER: usize = 1 << 30;
const CONFIG: PropFlags = PropFlags(PropFlags::CONFIGURABLE);
/// Fuel for reading a name that starts like a number and writing the number again, beyond `text_fuel`.
const NUMERIC_NAME_FUEL: u64 = 3;

// ---- the codec -------------------------------------------------------------------

/// The value of one element, read from its bytes (`b` is exactly one element long).
pub(super) fn decode(kind: u8, b: &[u8]) -> f64 {
    match kind {
        0 => f64::from(b[0] as i8),
        1 | 2 => f64::from(b[0]),
        3 => f64::from(i16::from_le_bytes([b[0], b[1]])),
        4 => f64::from(u16::from_le_bytes([b[0], b[1]])),
        5 => f64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        6 => f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        7 => f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        11 => float16::to_f64(u16::from_le_bytes([b[0], b[1]])),
        _ => f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]),
    }
}

/// The element in `b` (exactly one element long) of any type.
pub(super) fn decode_raw(kind: u8, b: &[u8]) -> Raw {
    match kind {
        9 => Raw::I(i64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])),
        10 => Raw::U(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])),
        _ => Raw::N(decode(kind, b)),
    }
}

/// Store `r` into `b` as an element of `kind`. A 64-bit integer keeps its low 64 bits whichever of
/// the two BigInt types it came from. A Number stored in a BigInt array, or a 64-bit integer in a
/// numeric one, cannot happen (the callers check the content type first); they store zero.
pub(super) fn encode_raw(kind: u8, b: &mut [u8], r: Raw) {
    match (kind, r) {
        (9 | 10, Raw::I(x)) => b[..8].copy_from_slice(&x.to_le_bytes()),
        (9 | 10, Raw::U(x)) => b[..8].copy_from_slice(&x.to_le_bytes()),
        (0..=8 | 11, Raw::N(n)) => encode(kind, b, n),
        _ => b.fill(0),
    }
}

/// Store `n`, converted the way the element type says, into `b`. A NaN has one bit pattern.
pub(super) fn encode(kind: u8, b: &mut [u8], n: f64) {
    match kind {
        0 | 1 => b[0] = to_int32(n) as u8,
        2 => b[0] = clamp_u8(n),
        3 | 4 => b[..2].copy_from_slice(&(to_int32(n) as u16).to_le_bytes()),
        5 => b[..4].copy_from_slice(&to_int32(n).to_le_bytes()),
        6 => b[..4].copy_from_slice(&to_uint32(n).to_le_bytes()),
        7 => {
            let f = if n.is_nan() { f32::NAN } else { n as f32 };
            b[..4].copy_from_slice(&f.to_le_bytes());
        }
        11 => b[..2].copy_from_slice(&float16::from_f64(n).to_le_bytes()),
        _ => {
            let f = if n.is_nan() { f64::NAN } else { n };
            b[..8].copy_from_slice(&f.to_le_bytes());
        }
    }
}

/// `ToUint8Clamp`: round to nearest, ties to even.
fn clamp_u8(n: f64) -> u8 {
    if n.is_nan() || n <= 0.0 {
        return 0;
    }
    if n >= 255.0 {
        return 255;
    }
    let f = n.floor();
    let d = n - f;
    let r = if d < 0.5 {
        f
    } else if d > 0.5 {
        f + 1.0
    } else if f % 2.0 == 0.0 {
        f
    } else {
        f + 1.0
    };
    r as u8
}

// ---- views of a typed array ----------------------------------------------------------

/// A typed array as the algorithms see it. `len` is 0 when it is out of bounds (`oob`): its
/// buffer is detached, or has shrunk below the end of the array.
#[derive(Clone, Copy)]
pub(super) struct Ta {
    pub obj: Handle<Obj>,
    pub buf: Handle<Obj>,
    pub kind: u8,
    pub offset: usize,
    pub len: usize,
    pub oob: bool,
}

impl Ta {
    pub fn size(&self) -> usize {
        KINDS[self.kind as usize].1
    }
}

/// What a property key means to a typed array.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum TaKey {
    /// An ordinary name or symbol.
    Ordinary,
    /// A canonical numeric string that is no element: `-0`, `1.5`, `NaN`, or past the end.
    Invalid,
    Index(usize),
}

impl Vm {
    pub(super) fn is_detached(&self, buf: Handle<Obj>) -> bool {
        matches!(self.heap.class(buf), Class::ArrayBuffer(b) if b.detached)
    }

    /// Whether nothing may write to `buf`. Every writer of a buffer's bytes asks first.
    pub(super) fn is_immutable(&self, buf: Handle<Obj>) -> bool {
        matches!(self.heap.class(buf), Class::ArrayBuffer(b) if b.immutable)
    }

    fn make_immutable(&mut self, buf: Handle<Obj>) {
        if let Class::ArrayBuffer(b) = self.heap.class_mut(buf) {
            b.immutable = true;
        }
    }

    /// Whether `h` is a typed array over an immutable buffer.
    pub(super) fn ta_immutable(&self, h: Handle<Obj>) -> bool {
        matches!(self.heap.class(h), Class::Typed { buf, .. } if self.is_immutable(*buf))
    }

    /// `ValidateTypedArray` with write access: the array is in bounds and its buffer takes writes.
    pub(super) fn validate_ta_write(&mut self, v: Value) -> R<Ta> {
        let t = self.validate_ta(v)?;
        if self.is_immutable(t.buf) {
            return Err(self.type_error("the ArrayBuffer is immutable"));
        }
        Ok(t)
    }

    pub(super) fn buffer_len(&self, buf: Handle<Obj>) -> usize {
        match self.heap.class(buf) {
            Class::ArrayBuffer(b) => b.data.len(),
            _ => 0,
        }
    }

    /// The typed array `h` is, with its length as of now.
    pub(super) fn ta_of(&self, h: Handle<Obj>) -> Option<Ta> {
        let Class::Typed { buf, kind, offset, len } = self.heap.class(h) else {
            return None;
        };
        let (offset, size) = (*offset as usize, KINDS[*kind as usize].1);
        let buf_len = self.buffer_len(*buf);
        // Out of bounds: detached, or the buffer no longer reaches the end of the array.
        let (len, oob) = if self.is_detached(*buf) {
            (0, true)
        } else if *len == LEN_AUTO {
            if offset > buf_len {
                (0, true)
            } else {
                ((buf_len - offset) / size, false)
            }
        } else if offset + *len as usize * size > buf_len {
            (0, true)
        } else {
            (*len as usize, false)
        };
        Some(Ta {
            obj: h,
            buf: *buf,
            kind: *kind,
            offset,
            len,
            oob,
        })
    }

    /// `ValidateTypedArray`: `this` must be a typed array that is in bounds.
    pub(super) fn validate_ta(&mut self, v: Value) -> R<Ta> {
        if let Value::Object(h) = v {
            if let Some(t) = self.ta_of(h) {
                if t.oob {
                    return Err(self.type_error("the typed array is detached or out of bounds"));
                }
                return Ok(t);
            }
        }
        Err(self.type_error("this is not a typed array"))
    }

    /// A DataView as the algorithms see it: buffer, byte offset, byte length, and whether it is
    /// out of bounds (then the length is 0).
    pub(super) fn view_of(&self, h: Handle<Obj>) -> Option<(Handle<Obj>, usize, usize, bool)> {
        let Class::DataView { buf, offset, len } = self.heap.class(h) else {
            return None;
        };
        let (offset, buf_len) = (*offset as usize, self.buffer_len(*buf));
        Some(if self.is_detached(*buf) {
            (*buf, offset, 0, true)
        } else if *len == LEN_AUTO {
            if offset > buf_len {
                (*buf, offset, 0, true)
            } else {
                (*buf, offset, buf_len - offset, false)
            }
        } else if offset + *len as usize > buf_len {
            (*buf, offset, 0, true)
        } else {
            (*buf, offset, *len as usize, false)
        })
    }

    pub(super) fn ta_read(&self, t: &Ta, i: usize) -> Raw {
        let s = t.size();
        let at = t.offset + i * s;
        match self.heap.class(t.buf) {
            Class::ArrayBuffer(b) => decode_raw(t.kind, &b.data[at..at + s]),
            _ => Raw::N(f64::NAN),
        }
    }

    /// Store into element `i`, which the caller has checked is in range.
    pub(super) fn ta_write(&mut self, t: &Ta, i: usize, r: Raw) {
        let s = t.size();
        let at = t.offset + i * s;
        if let Class::ArrayBuffer(b) = self.heap.class_mut(t.buf) {
            encode_raw(t.kind, &mut b.data[at..at + s], r);
        }
    }

    /// The script value of an element: a Number, or a new BigInt.
    pub(super) fn raw_value(&mut self, r: Raw) -> R<Value> {
        match r {
            Raw::N(n) => Ok(Value::Number(n)),
            Raw::I(x) => self.make_big(Big::from_i64(x)),
            Raw::U(x) => self.make_big(Big::from_u64(x)),
        }
    }

    /// What storing `v` into an array of `kind` keeps: `ToNumber` for the numeric types, `ToBigInt`
    /// (then the low 64 bits) for the BigInt ones. A Number in a BigInt array is a `TypeError`, and a
    /// BigInt in a numeric one too, as `ToNumber` says.
    pub(super) fn coerce_element(&mut self, kind: u8, v: Value) -> R<Raw> {
        match kind {
            9 => {
                let h = self.to_bigint(v)?;
                Ok(Raw::I(self.heap.big(h).to_i64_wrapping()))
            }
            10 => {
                let h = self.to_bigint(v)?;
                Ok(Raw::U(self.heap.big(h).to_u64_wrapping()))
            }
            _ => Ok(Raw::N(self.to_number(v)?)),
        }
    }

    /// `TypedArraySetElement`, for a numeric key: coerce first, then store if `key` names an element.
    /// Only the length after the coercion counts, which may have grown or shrunk the buffer.
    pub(super) fn ta_set_element(&mut self, h: Handle<Obj>, key: Key, v: Value) -> R<()> {
        let Some(mut t) = self.ta_of(h) else { return Ok(()) };
        let r = match v {
            // Nothing runs, so the length just read still holds.
            Value::Number(n) if !is_big_kind(t.kind) => Raw::N(n),
            _ => {
                let r = match v {
                    Value::Object(_) | Value::String(_) => self.coerce_rooted(h, key, t.kind, v)?,
                    _ => self.coerce_element(t.kind, v)?,
                };
                t = self.ta_of(h).unwrap_or(t);
                r
            }
        };
        let i = match key {
            Key::Index(i) => i as usize,
            Key::Atom(_) => match self.ta_key(h, key)? {
                TaKey::Index(i) => i,
                _ => return Ok(()),
            },
        };
        if i < t.len {
            self.ta_write(&t, i, r);
        }
        Ok(())
    }

    /// `coerce_element` of an object, which runs user code, or a string, which can collect: the array, the value
    /// and the key may be held by nothing else (an assignment has already popped its operands).
    #[inline(never)]
    fn coerce_rooted(&mut self, h: Handle<Obj>, key: Key, kind: u8, v: Value) -> R<Raw> {
        let (roots, atoms) = (self.temp_roots.len(), self.key_mark());
        self.temp_roots.push(Value::Object(h));
        self.temp_roots.push(v);
        if let Key::Atom(a) = key {
            self.temp_atoms.push(a);
        }
        let r = self.coerce_element(kind, v);
        self.temp_roots.truncate(roots);
        self.unroot_atoms(atoms);
        r
    }

    /// The numeric meaning of `key` for the typed array `h`.
    #[inline]
    pub(super) fn ta_key(&mut self, h: Handle<Obj>, key: Key) -> R<TaKey> {
        let len = self.ta_of(h).map_or(0, |t| t.len);
        let n = match key {
            Key::Index(i) if (i as usize) < len => return Ok(TaKey::Index(i as usize)),
            Key::Index(_) => return Ok(TaKey::Invalid),
            Key::Atom(a) => match self.canonical_numeric(a)? {
                Some(n) => n,
                None => return Ok(TaKey::Ordinary),
            },
        };
        Ok(
            if n.fract() == 0.0 && n >= 0.0 && !(n == 0.0 && n.is_sign_negative()) && n < len as f64 {
                TaKey::Index(n as usize)
            } else {
                TaKey::Invalid
            },
        )
    }

    /// Whether a typed array has to see if the name `a` is a number, which it answers itself.
    pub(super) fn may_be_numeric(&self, a: Atom) -> bool {
        // As in `canonical_numeric`.
        let starts = |u: u16| matches!(u, 0x30..=0x39 | 0x2d | 0x49 | 0x4e);
        self.heap.atom_chars(a).units().next().is_some_and(starts)
    }

    /// `CanonicalNumericIndexString`: the number a name spells, if it round-trips exactly.
    fn canonical_numeric(&mut self, a: Atom) -> R<Option<f64>> {
        let c = self.heap.atom_chars(a);
        // Only these can start a canonical number: a digit, `-`, `Infinity`, `NaN`. No text of a number has
        // more than 25 units.
        let starts = |u: u16| matches!(u, 0x30..=0x39 | 0x2d | 0x49 | 0x4e);
        if c.len() > 25 || !c.units().next().is_some_and(starts) || self.heap.atoms.is_symbol(a) {
            return Ok(None);
        }
        if let Some((_, n)) = self.numeric_name.filter(|&(last, _)| last == a) {
            return Ok(n);
        }
        let n = self.read_canonical(a)?;
        self.numeric_name = Some((a, n));
        Ok(n)
    }

    /// `canonical_numeric` for a name of at most 25 units that starts like a number, paid for. A lookup asks
    /// for the same name at each typed array on its way, so the last answer is kept.
    #[inline(never)]
    fn read_canonical(&mut self, a: Atom) -> R<Option<f64>> {
        let units = self.heap.atom_chars(a).to_units();
        let is = |text: &str| units.iter().copied().eq(text.encode_utf16());
        if is("-0") {
            return Ok(Some(-0.0));
        }
        if matches!(units[0], 0x49 | 0x4e) {
            return Ok(match () {
                _ if is("Infinity") => Some(f64::INFINITY),
                _ if is("NaN") => Some(f64::NAN),
                _ => None,
            });
        }
        self.heap.budget.charge(NUMERIC_NAME_FUEL)?;
        // At most 17 of its digits count. Nothing with more is read, which could take long.
        let zero = |u: &u16| *u == u16::from(b'0') || *u == u16::from(b'.');
        let mantissa = units.split(|&u| u == u16::from(b'e')).next().unwrap_or_default();
        let from = mantissa
            .iter()
            .position(|u| !zero(u) && *u != u16::from(b'-'))
            .unwrap_or(0);
        let to = mantissa.iter().rposition(|u| !zero(u)).map_or(0, |i| i + 1);
        if mantissa[from.min(to)..to].len() > 18 {
            return Ok(None);
        }
        let n = string_to_number(&units);
        self.heap.budget.charge(text_fuel(n))?;
        Ok(is(&number_to_string(n)).then_some(n))
    }

    /// `[[GetOwnProperty]]` of a valid element.
    pub(super) fn ta_element(&mut self, h: Handle<Obj>, i: usize) -> R<Value> {
        match self.ta_of(h) {
            Some(t) if i < t.len => {
                let r = self.ta_read(&t, i);
                self.raw_value(r)
            }
            _ => Ok(Value::Undefined),
        }
    }

    /// Copy all of `src` into `dst` from element `at` on; the caller has checked that it fits. Between
    /// arrays of one element type the bytes move as they are, so a NaN keeps its bits; otherwise each
    /// element is converted, from the source as it was before the copy.
    pub(super) fn ta_copy(&mut self, src: &Ta, dst: &Ta, at: usize) -> R<()> {
        let (from, to, n) = (src.offset, dst.offset + at * dst.size(), src.len * src.size());
        if src.kind == dst.kind {
            return self.copy_bytes(src.buf, from, dst.buf, to, n);
        }
        self.heap.budget.charge(src.len as u64)?;
        // One buffer: the two ranges may overlap, so the source is read from a copy.
        let own: Vec<u8> = if src.buf == dst.buf {
            self.make_room(n as u64);
            self.heap.budget.check_fits(n as u64)?;
            self.buffer_bytes(src.buf)[from..from + n].to_vec()
        } else {
            self.take_bytes(src.buf)
        };
        let bytes = if src.buf == dst.buf {
            &own[..]
        } else {
            &own[from..from + n]
        };
        if let Class::ArrayBuffer(b) = self.heap.class_mut(dst.buf) {
            let out = b.data[to..to + src.len * dst.size()].chunks_exact_mut(dst.size());
            for (x, y) in bytes.chunks_exact(src.size()).zip(out) {
                encode_raw(dst.kind, y, decode_raw(src.kind, x));
            }
        }
        if src.buf != dst.buf {
            self.put_bytes(src.buf, own);
        }
        Ok(())
    }

    fn buffer_bytes(&self, buf: Handle<Obj>) -> &[u8] {
        match self.heap.class(buf) {
            Class::ArrayBuffer(b) => &b.data,
            _ => &[],
        }
    }

    /// Take the bytes out of `buf`, to read them while another buffer is written. They must go back
    /// (`put_bytes`) before anything else looks at the buffer.
    pub(super) fn take_bytes(&mut self, buf: Handle<Obj>) -> Vec<u8> {
        match self.heap.class_mut(buf) {
            Class::ArrayBuffer(b) => std::mem::take(&mut b.data),
            _ => Vec::new(),
        }
    }

    pub(super) fn put_bytes(&mut self, buf: Handle<Obj>, bytes: Vec<u8>) {
        if let Class::ArrayBuffer(b) = self.heap.class_mut(buf) {
            b.data = bytes;
        }
    }

    /// Copy `n` bytes from one buffer to another or within one, charged before it starts. Both ranges
    /// must be in bounds.
    pub(super) fn copy_bytes(&mut self, src: Handle<Obj>, from: usize, dst: Handle<Obj>, to: usize, n: usize) -> R<()> {
        if n == 0 {
            return Ok(());
        }
        self.heap.budget.charge(Budget::copy_fuel(n as u64))?;
        if src == dst {
            if let Class::ArrayBuffer(b) = self.heap.class_mut(dst) {
                b.data.copy_within(from..from + n, to);
            }
            return Ok(());
        }
        let bytes = self.take_bytes(src);
        if let Class::ArrayBuffer(b) = self.heap.class_mut(dst) {
            b.data[to..to + n].copy_from_slice(&bytes[from..from + n]);
        }
        self.put_bytes(src, bytes);
        Ok(())
    }

    // ---- buffers --------------------------------------------------------------------

    /// A new zeroed buffer of `n` bytes.
    pub(super) fn new_buffer(&mut self, proto: Handle<Obj>, n: usize) -> R<Handle<Obj>> {
        self.new_buffer_max(proto, n, None)
    }

    /// A new zeroed buffer of `n` bytes that may grow to `max` (a resizable one) or not. A collection can run
    /// first, with `proto` as a root.
    pub(super) fn new_buffer_max(&mut self, proto: Handle<Obj>, n: usize, max: Option<u32>) -> R<Handle<Obj>> {
        if n > MAX_BUFFER {
            return Err(self.range_error("Array buffer allocation failed"));
        }
        let b = Buf {
            data: Vec::new(),
            detached: false,
            immutable: false,
            max,
        };
        self.room_beside(Value::Object(proto), exact(n, 1));
        // The bytes are charged before they are allocated and cleared.
        let h = self.heap.new_object_of(Some(proto), Class::ArrayBuffer(Box::new(b)))?;
        if n > 0 {
            self.heap.alloc_charge(exact(n, 1))?;
            self.put_bytes(h, vec![0; n]);
        }
        Ok(h)
    }

    pub(super) fn detach_buffer(&mut self, buf: Handle<Obj>) {
        let n = self.buffer_len(buf);
        if let Class::ArrayBuffer(b) = self.heap.class_mut(buf) {
            b.data = Vec::new();
            b.detached = true;
        }
        self.heap.budget.release(exact(n, 1));
    }

    pub(super) fn buffer_max(&self, buf: Handle<Obj>) -> Option<u32> {
        match self.heap.class(buf) {
            Class::ArrayBuffer(b) => b.max,
            _ => None,
        }
    }

    /// Mark the native constructor `c` as one that reads `new.target.prototype` itself.
    pub(super) fn mark_lazy(&mut self, c: Handle<Obj>) {
        if let Class::Native(i) = self.heap.class(c) {
            let i = *i as usize;
            self.natives[i].lazy = true;
        }
    }

    /// The `new.target` a lazy constructor was called with, `undefined` for a plain call. Take it first
    /// thing: running script (a `valueOf`) may enter another constructor and replace it.
    pub(super) fn take_new_target(&mut self, construct: bool) -> Value {
        let nt = std::mem::replace(&mut self.lazy_nt, Value::Undefined);
        if construct {
            nt
        } else {
            Value::Undefined
        }
    }

    /// `GetPrototypeFromConstructor(nt, default)`.
    pub(super) fn proto_from_nt(&mut self, nt: Value, default: Handle<Obj>) -> R<Handle<Obj>> {
        let Value::Object(n) = nt else { return Ok(default) };
        match self.get_obj(n, Key::Atom(self.atoms.prototype), nt)? {
            Value::Object(p) => Ok(p),
            _ => self.check_function_realm(n).map(|()| default),
        }
    }

    /// `GetFunctionRealm`, of which only the failure can be seen where there is one realm: a revoked
    /// proxy has none.
    pub(super) fn check_function_realm(&mut self, f: Handle<Obj>) -> R<()> {
        let mut h = f;
        loop {
            self.heap.budget.charge(1)?;
            h = match self.heap.class(h) {
                Class::Bound { target, .. }
                | Class::Proxy {
                    target: Some(target), ..
                } => *target,
                Class::Proxy { target: None, .. } => {
                    return Err(self.type_error("Cannot perform 'construct' on a proxy that has been revoked"))
                }
                _ => return Ok(()),
            };
        }
    }

    /// `SpeciesConstructor(o, default)`.
    pub(super) fn species_constructor(&mut self, o: Handle<Obj>, default: Value) -> R<Value> {
        let c = self.get_obj(o, Key::Atom(self.atoms.constructor), Value::Object(o))?;
        if c.is_undefined() {
            return Ok(default);
        }
        let Value::Object(co) = c else {
            return Err(self.type_error("object.constructor is not an object"));
        };
        let s = self.with_root(c, |vm| vm.get_obj(co, Key::Atom(vm.realm.sym.species), c))?;
        if matches!(s, Value::Undefined | Value::Null) {
            return Ok(default);
        }
        if let Value::Object(so) = s {
            if self.is_constructor(so) {
                return Ok(s);
            }
        }
        Err(self.type_error("object.constructor[Symbol.species] is not a constructor"))
    }

    pub(super) fn install_buffers(&mut self) -> R<()> {
        let w = self.realm.sym;
        // ---- ArrayBuffer -------------------------------------------------------------
        let proto = self.realm.array_buffer_proto;
        let ctor = self.constructor("ArrayBuffer", 1, array_buffer_ctor, proto)?;
        self.mark_lazy(ctor);
        self.realm.array_buffer_ctor = Value::Object(ctor);
        self.method(ctor, "isView", 1, array_buffer_is_view)?;
        self.getter(ctor, Key::Atom(w.species), "[Symbol.species]", species_getter)?;
        for (name, f) in [
            ("byteLength", ab_byte_length as NativeFn),
            ("maxByteLength", ab_max_byte_length),
            ("resizable", ab_resizable),
            ("detached", ab_detached),
            ("immutable", ab_immutable),
        ] {
            let k = self.heap.intern_permanent(name)?;
            self.getter(proto, Key::Atom(k), name, f)?;
        }
        self.method(proto, "slice", 2, ab_slice)?;
        self.method(proto, "resize", 1, ab_resize)?;
        self.method(proto, "transfer", 0, ab_transfer)?;
        self.method(proto, "transferToFixedLength", 0, ab_transfer_fixed)?;
        self.method(proto, "sliceToImmutable", 2, ab_slice_to_immutable)?;
        self.method(proto, "transferToImmutable", 0, ab_transfer_immutable)?;
        let tag = self.new_str("ArrayBuffer")?;
        self.heap.define(proto, w.to_string_tag, tag, CONFIG)?;

        // ---- DataView ----------------------------------------------------------------
        let dp = self.realm.data_view_proto;
        let dv = self.constructor("DataView", 1, data_view_ctor, dp)?;
        self.mark_lazy(dv);
        for (name, f) in [
            ("buffer", dv_buffer as NativeFn),
            ("byteLength", dv_byte_length),
            ("byteOffset", dv_byte_offset),
        ] {
            let k = self.heap.intern_permanent(name)?;
            self.getter(dp, Key::Atom(k), name, f)?;
        }
        let getters: [(&str, NativeFn); 11] = [
            ("getInt8", dv_get_0),
            ("getUint8", dv_get_1),
            ("getInt16", dv_get_3),
            ("getUint16", dv_get_4),
            ("getInt32", dv_get_5),
            ("getUint32", dv_get_6),
            ("getFloat32", dv_get_7),
            ("getFloat64", dv_get_8),
            ("getBigInt64", dv_get_9),
            ("getBigUint64", dv_get_10),
            ("getFloat16", dv_get_11),
        ];
        let setters: [(&str, NativeFn); 11] = [
            ("setInt8", dv_set_0),
            ("setUint8", dv_set_1),
            ("setInt16", dv_set_3),
            ("setUint16", dv_set_4),
            ("setInt32", dv_set_5),
            ("setUint32", dv_set_6),
            ("setFloat32", dv_set_7),
            ("setFloat64", dv_set_8),
            ("setBigInt64", dv_set_9),
            ("setBigUint64", dv_set_10),
            ("setFloat16", dv_set_11),
        ];
        for ((g, gf), (s, sf)) in getters.into_iter().zip(setters) {
            self.method(dp, g, 1, gf)?;
            self.method(dp, s, 2, sf)?;
        }
        let tag = self.new_str("DataView")?;
        self.heap.define(dp, w.to_string_tag, tag, CONFIG)?;
        Ok(())
    }
}

pub(super) fn species_getter(_: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(this)
}

/// `ToIndex`: a non-negative integer no larger than 2^53 - 1, else a `RangeError`.
pub(super) fn to_index(vm: &mut Vm, v: Value) -> R<f64> {
    if v.is_undefined() {
        return Ok(0.0);
    }
    let n = to_integer(vm, v)?;
    if !(0.0..=MAX_SAFE).contains(&n) {
        return Err(vm.range_error("Invalid index"));
    }
    Ok(n)
}

// ---- ArrayBuffer -----------------------------------------------------------------

fn this_buffer(vm: &mut Vm, this: Value) -> R<Handle<Obj>> {
    if let Value::Object(h) = this {
        if matches!(vm.heap.class(h), Class::ArrayBuffer(_)) {
            return Ok(h);
        }
    }
    Err(vm.type_error("this is not an ArrayBuffer"))
}

fn array_buffer_ctor(vm: &mut Vm, _: Value, args: Argv, construct: bool) -> R<Value> {
    let nt = vm.take_new_target(construct);
    if !construct {
        return Err(vm.type_error("Constructor ArrayBuffer requires 'new'"));
    }
    let n = to_index(vm, vm.arg(args, 0))?;
    // `{ maxByteLength }` makes a resizable buffer.
    let mut max = None;
    if let Value::Object(opts) = vm.arg(args, 1) {
        let k = vm.heap.intern_permanent("maxByteLength")?;
        let m = vm.get_obj(opts, Key::Atom(k), Value::Object(opts))?;
        if !m.is_undefined() {
            max = Some(to_index(vm, m)?);
        }
    }
    // Checked before the prototype is read; whether so many bytes can be had, after.
    if max.is_some_and(|m| n > m) {
        return Err(vm.range_error("byteLength exceeds maxByteLength"));
    }
    let proto = vm.proto_from_nt(nt, vm.realm.array_buffer_proto)?;
    if n.max(max.unwrap_or(0.0)) > MAX_BUFFER as f64 {
        return Err(vm.range_error("Array buffer allocation failed"));
    }
    Ok(Value::Object(vm.new_buffer_max(
        proto,
        n as usize,
        max.map(|m| m as u32),
    )?))
}

fn array_buffer_is_view(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    Ok(Value::Bool(match vm.arg(args, 0) {
        Value::Object(h) => matches!(vm.heap.class(h), Class::Typed { .. } | Class::DataView { .. }),
        _ => false,
    }))
}

fn ab_byte_length(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let b = this_buffer(vm, this)?;
    Ok(Value::Number(vm.buffer_len(b) as f64))
}

fn ab_max_byte_length(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let b = this_buffer(vm, this)?;
    Ok(Value::Number(if vm.is_detached(b) {
        0.0
    } else {
        vm.buffer_max(b).map_or(vm.buffer_len(b), |m| m as usize) as f64
    }))
}

fn ab_resizable(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let b = this_buffer(vm, this)?;
    Ok(Value::Bool(vm.buffer_max(b).is_some()))
}

fn ab_resize(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let o = this_buffer(vm, this)?;
    let Some(max) = vm.buffer_max(o) else {
        return Err(vm.type_error("this ArrayBuffer is not resizable"));
    };
    let n = to_index(vm, vm.arg(args, 0))?;
    if vm.is_detached(o) {
        return Err(vm.type_error("the ArrayBuffer is detached"));
    }
    if n > f64::from(max) {
        return Err(vm.range_error("Invalid length"));
    }
    let (cur, n) = (vm.buffer_len(o), n as usize);
    if n == cur {
        return Ok(Value::Undefined);
    }
    // The bytes that stay may have to move: the vector never holds more than it is charged for.
    vm.heap.budget.charge(Budget::copy_fuel(n.min(cur) as u64))?;
    if n > cur {
        vm.make_room((n - cur) as u64);
        vm.heap.grow_in(o, |budget, class| match class {
            Class::ArrayBuffer(b) => crate::budget::grow_list(&mut b.data, n - cur, n - cur).and(budget.check_fits(0)),
            _ => Ok(()),
        })?;
        vm.heap.alloc_charge(exact(n, 1) - exact(cur, 1))?;
    } else {
        vm.heap.budget.release(exact(cur, 1) - exact(n, 1));
    }
    if let Class::ArrayBuffer(b) = vm.heap.class_mut(o) {
        if n > cur {
            b.data.reserve_exact(n - cur);
        }
        b.data.resize(n, 0);
        if b.data.capacity() > n {
            move_to_room(&mut b.data, 0);
        }
    }
    Ok(Value::Undefined)
}

fn ab_detached(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let b = this_buffer(vm, this)?;
    Ok(Value::Bool(vm.is_detached(b)))
}

/// `start`/`end` as offsets into `len`: negative counts from the end, and both are clamped.
pub(super) fn relative(vm: &mut Vm, v: Value, len: f64, default: f64) -> R<f64> {
    if v.is_undefined() {
        return Ok(default);
    }
    let n = to_integer(vm, v)?;
    Ok(if n < 0.0 { (len + n).max(0.0) } else { n.min(len) })
}

fn ab_slice(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let o = this_buffer(vm, this)?;
    if vm.is_detached(o) {
        return Err(vm.type_error("the ArrayBuffer is detached"));
    }
    let len = vm.buffer_len(o) as f64;
    let first = relative(vm, vm.arg(args, 0), len, 0.0)?;
    let fin = relative(vm, vm.arg(args, 1), len, len)?;
    let new_len = (fin - first).max(0.0);
    let default = vm.realm.array_buffer_ctor;
    let ctor = vm.species_constructor(o, default)?;
    vm.temp_roots.push(ctor);
    let made = vm.construct_value(ctor, &[Value::Number(new_len)]);
    vm.temp_roots.pop();
    let made = made?;
    let Value::Object(n) = made else {
        return Err(vm.type_error("species constructor did not return an ArrayBuffer"));
    };
    if !matches!(vm.heap.class(n), Class::ArrayBuffer(_)) {
        return Err(vm.type_error("species constructor did not return an ArrayBuffer"));
    }
    if vm.is_detached(n) {
        return Err(vm.type_error("the new ArrayBuffer is detached"));
    }
    if n == o {
        return Err(vm.type_error("species constructor returned the same ArrayBuffer"));
    }
    if vm.is_immutable(n) {
        return Err(vm.type_error("species constructor returned an immutable ArrayBuffer"));
    }
    if (vm.buffer_len(n) as f64) < new_len {
        return Err(vm.type_error("species constructor returned a too small ArrayBuffer"));
    }
    if vm.is_detached(o) {
        return Err(vm.type_error("the ArrayBuffer is detached"));
    }
    let cur = vm.buffer_len(o) as f64;
    let count = new_len.min((cur - first).max(0.0)) as usize;
    vm.copy_bytes(o, first as usize, n, 0, count)?;
    Ok(made)
}

/// What `ArrayBufferCopyAndDetach` makes of the new buffer.
#[derive(Clone, Copy, PartialEq)]
enum Transfer {
    /// `transfer`: a resizable buffer stays resizable.
    KeepMax,
    Fixed,
    Immutable,
}

fn transfer(vm: &mut Vm, this: Value, args: Argv, to: Transfer) -> R<Value> {
    let o = this_buffer(vm, this)?;
    let new_len = match vm.arg(args, 0) {
        Value::Undefined => vm.buffer_len(o) as f64,
        v => to_index(vm, v)?,
    };
    if vm.is_detached(o) {
        return Err(vm.type_error("the ArrayBuffer is detached"));
    }
    if vm.is_immutable(o) {
        return Err(vm.type_error("the ArrayBuffer is immutable"));
    }
    let max = if to == Transfer::KeepMax {
        vm.buffer_max(o)
    } else {
        None
    };
    if new_len > MAX_BUFFER as f64 || max.is_some_and(|m| new_len > f64::from(m)) {
        return Err(vm.range_error("Array buffer allocation failed"));
    }
    let proto = vm.realm.array_buffer_proto;
    let n = vm.new_buffer_max(proto, new_len as usize, max)?;
    let keep = (vm.buffer_len(o)).min(new_len as usize);
    vm.copy_bytes(o, 0, n, 0, keep)?;
    vm.detach_buffer(o);
    if to == Transfer::Immutable {
        vm.make_immutable(n);
    }
    Ok(Value::Object(n))
}

fn ab_transfer(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    transfer(vm, this, args, Transfer::KeepMax)
}

fn ab_transfer_fixed(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    transfer(vm, this, args, Transfer::Fixed)
}

fn ab_transfer_immutable(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    transfer(vm, this, args, Transfer::Immutable)
}

fn ab_immutable(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let b = this_buffer(vm, this)?;
    Ok(Value::Bool(vm.is_immutable(b)))
}

fn ab_slice_to_immutable(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let o = this_buffer(vm, this)?;
    if vm.is_detached(o) {
        return Err(vm.type_error("the ArrayBuffer is detached"));
    }
    let len = vm.buffer_len(o) as f64;
    let first = relative(vm, vm.arg(args, 0), len, 0.0)?;
    let fin = relative(vm, vm.arg(args, 1), len, len)?;
    let count = (fin - first).max(0.0) as usize;
    // The coercions ran script, which may have detached or shrunk the buffer.
    if vm.is_detached(o) {
        return Err(vm.type_error("the ArrayBuffer is detached"));
    }
    if (vm.buffer_len(o) as f64) < fin {
        return Err(vm.range_error("the ArrayBuffer has shrunk below the end of the slice"));
    }
    let proto = vm.realm.array_buffer_proto;
    let n = vm.new_buffer(proto, count)?;
    vm.copy_bytes(o, first as usize, n, 0, count)?;
    vm.make_immutable(n);
    Ok(Value::Object(n))
}

// ---- DataView ----------------------------------------------------------------

fn data_view_ctor(vm: &mut Vm, _: Value, args: Argv, construct: bool) -> R<Value> {
    let nt = vm.take_new_target(construct);
    if !construct {
        return Err(vm.type_error("Constructor DataView requires 'new'"));
    }
    let Value::Object(buf) = vm.arg(args, 0) else {
        return Err(vm.type_error("First argument to DataView constructor must be an ArrayBuffer"));
    };
    if !matches!(vm.heap.class(buf), Class::ArrayBuffer(_)) {
        return Err(vm.type_error("First argument to DataView constructor must be an ArrayBuffer"));
    }
    let offset = to_index(vm, vm.arg(args, 1))?;
    if vm.is_detached(buf) {
        return Err(vm.type_error("the ArrayBuffer is detached"));
    }
    let buf_len = vm.buffer_len(buf) as f64;
    if offset > buf_len {
        return Err(vm.range_error("Start offset is outside the bounds of the buffer"));
    }
    let length = vm.arg(args, 2);
    // `None`: the view follows the length of a resizable buffer.
    let len = if length.is_undefined() {
        if vm.buffer_max(buf).is_some() {
            None
        } else {
            Some(buf_len - offset)
        }
    } else {
        let l = to_index(vm, length)?;
        if offset + l > buf_len {
            return Err(vm.range_error("Invalid DataView length"));
        }
        Some(l)
    };
    // Reading the prototype may run user code, so the buffer is checked again.
    let proto = vm.proto_from_nt(nt, vm.realm.data_view_proto)?;
    if vm.is_detached(buf) {
        return Err(vm.type_error("the ArrayBuffer is detached"));
    }
    let buf_len = vm.buffer_len(buf) as f64;
    if offset > buf_len || len.is_some_and(|l| offset + l > buf_len) {
        return Err(vm.range_error("Invalid DataView length"));
    }
    let o = vm.heap.new_object_of(
        Some(proto),
        Class::DataView {
            buf,
            offset: offset as u32,
            len: len.map_or(LEN_AUTO, |l| l as u32),
        },
    )?;
    Ok(Value::Object(o))
}

fn this_view(vm: &mut Vm, this: Value) -> R<(Handle<Obj>, usize, usize, bool)> {
    if let Value::Object(h) = this {
        if let Some(v) = vm.view_of(h) {
            return Ok(v);
        }
    }
    Err(vm.type_error("this is not a DataView"))
}

fn dv_buffer(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(Value::Object(this_view(vm, this)?.0))
}

fn dv_byte_length(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let (_, _, len, _) = this_view(vm, this)?;
    // A view that is out of bounds reads as empty.
    Ok(Value::Number(len as f64))
}

fn dv_byte_offset(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let (_, offset, _, oob) = this_view(vm, this)?;
    Ok(Value::Number(if oob { 0.0 } else { offset as f64 }))
}

fn dv_get(vm: &mut Vm, this: Value, args: Argv, kind: u8) -> R<Value> {
    let (buf, _, _, _) = this_view(vm, this)?;
    let idx = to_index(vm, vm.arg(args, 0))?;
    let little = vm.to_boolean(vm.arg(args, 1));
    // Read after the coercions: they may have detached or resized the buffer.
    let (_, offset, len, oob) = this_view(vm, this)?;
    if oob {
        return Err(vm.type_error("the DataView is detached or out of bounds"));
    }
    let size = KINDS[kind as usize].1;
    if idx + size as f64 > len as f64 {
        return Err(vm.range_error("Offset is outside the bounds of the DataView"));
    }
    let at = offset + idx as usize;
    let mut bytes = [0u8; 8];
    if let Class::ArrayBuffer(b) = vm.heap.class(buf) {
        bytes[..size].copy_from_slice(&b.data[at..at + size]);
    }
    if !little {
        bytes[..size].reverse();
    }
    vm.raw_value(decode_raw(kind, &bytes[..size]))
}

fn dv_set(vm: &mut Vm, this: Value, args: Argv, kind: u8) -> R<Value> {
    let (buf, _, _, _) = this_view(vm, this)?;
    if vm.is_immutable(buf) {
        return Err(vm.type_error("the ArrayBuffer is immutable"));
    }
    let idx = to_index(vm, vm.arg(args, 0))?;
    let raw = vm.coerce_element(kind, vm.arg(args, 1))?;
    let little = vm.to_boolean(vm.arg(args, 2));
    let (_, offset, len, oob) = this_view(vm, this)?;
    if oob {
        return Err(vm.type_error("the DataView is detached or out of bounds"));
    }
    let size = KINDS[kind as usize].1;
    if idx + size as f64 > len as f64 {
        return Err(vm.range_error("Offset is outside the bounds of the DataView"));
    }
    let at = offset + idx as usize;
    let mut bytes = [0u8; 8];
    encode_raw(kind, &mut bytes[..size], raw);
    if !little {
        bytes[..size].reverse();
    }
    if let Class::ArrayBuffer(b) = vm.heap.class_mut(buf) {
        b.data[at..at + size].copy_from_slice(&bytes[..size]);
    }
    Ok(Value::Undefined)
}

macro_rules! dv_fns {
    ($($get:ident, $set:ident, $kind:expr;)*) => {$(
        fn $get(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
            dv_get(vm, this, args, $kind)
        }
        fn $set(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
            dv_set(vm, this, args, $kind)
        }
    )*};
}

dv_fns! {
    dv_get_0, dv_set_0, 0;
    dv_get_1, dv_set_1, 1;
    dv_get_3, dv_set_3, 3;
    dv_get_4, dv_set_4, 4;
    dv_get_5, dv_set_5, 5;
    dv_get_6, dv_set_6, 6;
    dv_get_7, dv_set_7, 7;
    dv_get_8, dv_set_8, 8;
    dv_get_9, dv_set_9, 9;
    dv_get_10, dv_set_10, 10;
    dv_get_11, dv_set_11, 11;
}
