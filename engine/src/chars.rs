//! JavaScript string contents: Latin-1 when every unit is below 256, UTF-16
//! otherwise. The representation is *canonical*: a string whose units all fit
//! in a byte is always `Latin1`, so equal text has equal representation and the
//! derived `Eq` and `Hash` are correct.

use std::cmp::Ordering;
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Chars {
    Latin1(Box<[u8]>),
    Utf16(Box<[u16]>),
}

impl Chars {
    pub fn empty() -> Chars {
        Chars::Latin1(Box::new([]))
    }

    pub fn from_units(units: &[u16]) -> Chars {
        if units.iter().all(|&u| u < 256) {
            Chars::Latin1(units.iter().map(|&u| u as u8).collect())
        } else {
            Chars::Utf16(units.into())
        }
    }

    pub fn from_vec(units: Vec<u16>) -> Chars {
        if units.iter().all(|&u| u < 256) {
            Chars::Latin1(units.iter().map(|&u| u as u8).collect())
        } else {
            Chars::Utf16(units.into_boxed_slice())
        }
    }

    pub fn from_text(s: &str) -> Chars {
        if s.chars().all(|c| (c as u32) < 256) {
            Chars::Latin1(s.chars().map(|c| c as u8).collect())
        } else {
            Chars::Utf16(s.encode_utf16().collect())
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Chars::Latin1(b) => b.len(),
            Chars::Utf16(u) => u.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    pub fn unit(&self, i: usize) -> u16 {
        match self {
            Chars::Latin1(b) => b[i] as u16,
            Chars::Utf16(u) => u[i],
        }
    }

    pub fn units(&self) -> impl Iterator<Item = u16> + '_ {
        (0..self.len()).map(move |i| self.unit(i))
    }

    pub fn to_units(&self) -> Vec<u16> {
        self.units().collect()
    }

    /// The units `start..end`, in time proportional to their number.
    pub fn slice(&self, start: usize, end: usize) -> Chars {
        match self {
            Chars::Latin1(b) => Chars::Latin1(b[start..end].into()),
            Chars::Utf16(u) => Chars::from_units(&u[start..end]),
        }
    }

    /// The first index `>= from` where `pat` occurs, if any.
    pub fn find(&self, pat: &Chars, from: usize) -> Option<usize> {
        let (n, m) = (self.len(), pat.len());
        if from > n || m > n - from {
            return None;
        }
        if m == 0 {
            return Some(from);
        }
        let first = pat.unit(0);
        let last = n - m;
        let mut i = from;
        while i <= last {
            if self.unit(i) == first && (1..m).all(|j| self.unit(i + j) == pat.unit(j)) {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    /// The last index `<= from` where `pat` occurs, if any.
    pub fn rfind(&self, pat: &Chars, from: usize) -> Option<usize> {
        let (n, m) = (self.len(), pat.len());
        if m > n {
            return None;
        }
        let mut i = from.min(n - m);
        loop {
            if (0..m).all(|j| self.unit(i + j) == pat.unit(j)) {
                return Some(i);
            }
            if i == 0 {
                return None;
            }
            i -= 1;
        }
    }

    /// Lossy conversion: a lone surrogate becomes U+FFFD.
    pub fn to_rust_string(&self) -> String {
        match self {
            Chars::Latin1(b) => b.iter().map(|&c| c as char).collect(),
            Chars::Utf16(u) => String::from_utf16_lossy(u),
        }
    }

    pub fn concat(a: &Chars, b: &Chars) -> Chars {
        match (a, b) {
            (Chars::Latin1(x), Chars::Latin1(y)) => {
                let mut v = Vec::with_capacity(x.len() + y.len());
                v.extend_from_slice(x);
                v.extend_from_slice(y);
                Chars::Latin1(v.into_boxed_slice())
            }
            _ => {
                let mut v: Vec<u16> = Vec::with_capacity(a.len() + b.len());
                v.extend(a.units());
                v.extend(b.units());
                // Both halves cannot be Latin-1 here, but a UTF-16 half could
                // never narrow, so the result is already canonical.
                Chars::Utf16(v.into_boxed_slice())
            }
        }
    }

    /// Compare by UTF-16 code unit, as the language does.
    pub fn cmp_units(&self, other: &Chars) -> Ordering {
        match (self, other) {
            (Chars::Latin1(x), Chars::Latin1(y)) => x.cmp(y),
            _ => self.units().cmp(other.units()),
        }
    }

    /// Bytes this text occupies in the deterministic cost model.
    pub fn byte_size(&self) -> u64 {
        match self {
            Chars::Latin1(b) => b.len() as u64,
            Chars::Utf16(u) => 2 * u.len() as u64,
        }
    }
}

/// FNV-1a. Fixed seed, so hash tables behave the same in every run.
#[derive(Default)]
pub struct Fnv(u64);

impl Hasher for Fnv {
    fn write(&mut self, bytes: &[u8]) {
        let mut h = if self.0 == 0 { 0xcbf2_9ce4_8422_2325 } else { self.0 };
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self.0 = h;
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

pub type FnvBuild = BuildHasherDefault<Fnv>;

/// The only hash map and set the engine uses. `std`'s default `RandomState` seeds every map from the
/// operating system, so iteration order would differ between runs and platforms; this hasher is fixed, so
/// even code that did iterate would see the same order everywhere. `clippy.toml` forbids the `std` types
/// outside this alias, which keeps it that way.
#[allow(clippy::disallowed_types)]
pub type DetMap<K, V> = std::collections::HashMap<K, V, FnvBuild>;
#[allow(clippy::disallowed_types)]
pub type DetSet<T> = std::collections::HashSet<T, FnvBuild>;
