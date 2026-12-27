//! JavaScript string contents: Latin-1 when every unit is below 256, UTF-16
//! otherwise. The representation is *canonical*: a string whose units all fit
//! in a byte is never `Utf16`, and one of at most `INLINE` such units is always
//! `Small` (its unused bytes zero), so equal text has equal representation and the
//! derived `Eq` is correct.
//!
//! Short text sits inside the value, with no allocation; long text is shared. Cloning is
//! therefore cheap either way. None of this shows in the cost model (`byte_size`).

use std::cmp::Ordering;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::rc::Rc;

/// The most Latin-1 units a string keeps inside itself: what makes `Chars` 24 bytes.
const INLINE: usize = 22;
/// What the block of a longer text costs beside the text: two counts, and the allocator (`value::BLOCK`).
const TEXT_BLOCK: u64 = 32;

#[derive(Clone, PartialEq, Eq, Debug)]
enum Repr {
    Small { len: u8, buf: [u8; INLINE] },
    Latin1(Rc<[u8]>),
    Utf16(Rc<[u16]>),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Chars(Repr);

/// The units of a string as a slice, for loops that should not ask per unit which width it has.
#[derive(Clone, Copy)]
pub enum Units<'a> {
    Latin1(&'a [u8]),
    Utf16(&'a [u16]),
}

/// The iterator behind [`Chars::units`].
#[derive(Clone)]
pub enum UnitsIter<'a> {
    Latin1(std::slice::Iter<'a, u8>),
    Utf16(std::slice::Iter<'a, u16>),
}

impl Iterator for UnitsIter<'_> {
    type Item = u16;
    #[inline]
    fn next(&mut self) -> Option<u16> {
        match self {
            UnitsIter::Latin1(i) => i.next().map(|&b| b as u16),
            UnitsIter::Utf16(i) => i.next().copied(),
        }
    }
    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            UnitsIter::Latin1(i) => i.size_hint(),
            UnitsIter::Utf16(i) => i.size_hint(),
        }
    }
    #[inline]
    fn nth(&mut self, n: usize) -> Option<u16> {
        match self {
            UnitsIter::Latin1(i) => i.nth(n).map(|&b| b as u16),
            UnitsIter::Utf16(i) => i.nth(n).copied(),
        }
    }
}

/// How many units of a text an error message repeats.
pub const EXCERPT: usize = 256;

impl Chars {
    /// The text for an error message: only its start when it is long. A script chooses the names and the values
    /// that messages mention, so none of them may take much memory or time.
    pub fn excerpt(&self) -> String {
        if self.len() <= EXCERPT {
            return self.to_rust_string();
        }
        self.slice(0, EXCERPT).to_rust_string() + "..."
    }

    pub fn empty() -> Chars {
        Chars(Repr::Small {
            len: 0,
            buf: [0; INLINE],
        })
    }

    /// Latin-1 text: one byte per unit.
    #[inline]
    pub fn from_latin1(b: &[u8]) -> Chars {
        if b.len() <= INLINE {
            Chars::inline(b, &[])
        } else {
            Chars(Repr::Latin1(b.into()))
        }
    }

    /// `a` then `b`, which together fit inside the value.
    #[inline]
    fn inline(a: &[u8], b: &[u8]) -> Chars {
        let mut buf = [0u8; INLINE];
        let total = a.len() + b.len();
        buf[..a.len()].copy_from_slice(a);
        buf[a.len()..total].copy_from_slice(b);
        Chars(Repr::Small { len: total as u8, buf })
    }

    pub fn from_units(units: &[u16]) -> Chars {
        if units.iter().fold(0, |a, &u| a | u) < 256 {
            if units.len() <= INLINE {
                let mut buf = [0u8; INLINE];
                for (to, &from) in buf.iter_mut().zip(units) {
                    *to = from as u8;
                }
                return Chars(Repr::Small {
                    len: units.len() as u8,
                    buf,
                });
            }
            Chars(Repr::Latin1(units.iter().map(|&u| u as u8).collect()))
        } else {
            Chars(Repr::Utf16(units.into()))
        }
    }

    pub fn from_vec(units: Vec<u16>) -> Chars {
        Chars::from_units(&units)
    }

    pub fn from_text(s: &str) -> Chars {
        if s.is_ascii() {
            Chars::from_latin1(s.as_bytes())
        } else if s.chars().all(|c| (c as u32) < 256) {
            Chars::from_latin1(&s.chars().map(|c| c as u8).collect::<Vec<u8>>())
        } else {
            Chars(Repr::Utf16(s.encode_utf16().collect()))
        }
    }

    /// The text of the parts `next` gives, **last one first**, whose lengths add up to `total`:
    /// one allocation, filled from the end. `wide` says that some part is UTF-16 (which then never
    /// narrows); `None` when it was not said and one is.
    pub fn join_back<'a>(mut next: impl FnMut() -> Option<Units<'a>>, total: usize, wide: bool) -> Option<Chars> {
        if wide {
            let mut out: Rc<[u16]> = std::iter::repeat_n(0u16, total).collect();
            let to = Rc::get_mut(&mut out).expect("just made");
            let mut end = total;
            while let Some(p) = next() {
                match p {
                    Units::Latin1(b) => {
                        let start = end - b.len();
                        to[start..end].iter_mut().zip(b).for_each(|(t, &u)| *t = u as u16);
                        end = start;
                    }
                    Units::Utf16(u) => {
                        let start = end - u.len();
                        to[start..end].copy_from_slice(u);
                        end = start;
                    }
                }
            }
            return Some(Chars(Repr::Utf16(out)));
        }
        let mut fill = |to: &mut [u8]| {
            let mut end = total;
            while let Some(p) = next() {
                let Units::Latin1(b) = p else { return false };
                to[end - b.len()..end].copy_from_slice(b);
                end -= b.len();
            }
            true
        };
        if total <= INLINE {
            let mut buf = [0u8; INLINE];
            return fill(&mut buf).then_some(Chars(Repr::Small { len: total as u8, buf }));
        }
        let mut out: Rc<[u8]> = std::iter::repeat_n(0u8, total).collect();
        fill(Rc::get_mut(&mut out).expect("just made")).then_some(Chars(Repr::Latin1(out)))
    }

    #[inline]
    pub fn view(&self) -> Units<'_> {
        match &self.0 {
            Repr::Small { len, buf } => Units::Latin1(&buf[..*len as usize]),
            Repr::Latin1(b) => Units::Latin1(b),
            Repr::Utf16(u) => Units::Utf16(u),
        }
    }

    pub fn is_wide(&self) -> bool {
        matches!(self.0, Repr::Utf16(_))
    }

    #[inline]
    pub fn len(&self) -> usize {
        match &self.0 {
            Repr::Small { len, .. } => *len as usize,
            Repr::Latin1(b) => b.len(),
            Repr::Utf16(u) => u.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    pub fn unit(&self, i: usize) -> u16 {
        match self.view() {
            Units::Latin1(b) => b[i] as u16,
            Units::Utf16(u) => u[i],
        }
    }

    #[inline]
    pub fn units(&self) -> UnitsIter<'_> {
        self.units_in(0, self.len())
    }

    /// The units `start..end`, in order.
    #[inline]
    pub fn units_in(&self, start: usize, end: usize) -> UnitsIter<'_> {
        match self.view() {
            Units::Latin1(b) => UnitsIter::Latin1(b[start..end].iter()),
            Units::Utf16(u) => UnitsIter::Utf16(u[start..end].iter()),
        }
    }

    pub fn to_units(&self) -> Vec<u16> {
        match self.view() {
            Units::Latin1(b) => b.iter().map(|&b| b as u16).collect(),
            Units::Utf16(u) => u.to_vec(),
        }
    }

    /// Append the units `start..end` to `out`.
    pub fn append_to(&self, out: &mut Vec<u16>, start: usize, end: usize) {
        match self.view() {
            Units::Latin1(b) => out.extend(b[start..end].iter().map(|&b| b as u16)),
            Units::Utf16(u) => out.extend_from_slice(&u[start..end]),
        }
    }

    /// Every unit is below 128.
    pub fn is_ascii(&self) -> bool {
        matches!(self.view(), Units::Latin1(b) if b.is_ascii())
    }

    /// ASCII text with its letters in the other case, or `None` when that changes nothing.
    pub fn ascii_case(&self, upper: bool) -> Option<Chars> {
        let Units::Latin1(b) = self.view() else { return None };
        let changes = if upper {
            u8::is_ascii_lowercase
        } else {
            u8::is_ascii_uppercase
        };
        if !b.iter().any(changes) {
            return None;
        }
        // The two cases of a letter are one bit apart.
        let map = |u: &u8| if changes(u) { u ^ 0x20 } else { *u };
        if b.len() > INLINE {
            return Some(Chars(Repr::Latin1(b.iter().map(map).collect())));
        }
        let mut buf = [0u8; INLINE];
        buf.iter_mut().zip(b).for_each(|(to, u)| *to = map(u));
        Some(Chars(Repr::Small {
            len: b.len() as u8,
            buf,
        }))
    }

    /// The units `start..end`, in time proportional to their number.
    pub fn slice(&self, start: usize, end: usize) -> Chars {
        match self.view() {
            Units::Latin1(b) => Chars::from_latin1(&b[start..end]),
            Units::Utf16(u) => Chars::from_units(&u[start..end]),
        }
    }

    /// The array index this text is the canonical form of ("0", "17", never "07"), if any.
    #[inline]
    pub fn array_index(&self) -> Option<u32> {
        // Almost every name starts with a non-digit.
        match self.view() {
            Units::Latin1(b) if b.first().is_some_and(u8::is_ascii_digit) => index_of_digits(b),
            _ => None,
        }
    }

    /// The first index `>= from` where `pat` occurs, if any. Linear in the lengths.
    pub fn find(&self, pat: &Chars, from: usize) -> Option<usize> {
        let (n, m) = (self.len(), pat.len());
        if from > n || m > n - from {
            return None;
        }
        if m == 0 {
            return Some(from);
        }
        match (self.view(), pat.view()) {
            (Units::Latin1(h), Units::Latin1(p)) => find_latin1(&h[from..], p),
            (Units::Utf16(h), Units::Utf16(p)) => find_units(&h[from..], |i| p[i], m),
            (Units::Utf16(h), Units::Latin1(p)) => find_units(&h[from..], |i| p[i] as u16, m),
            // A unit above 255 cannot occur in Latin-1 text.
            (Units::Latin1(_), Units::Utf16(_)) => None,
        }
        .map(|i| from + i)
    }

    /// The last index `<= from` where `pat` occurs, if any. Linear in the lengths.
    pub fn rfind(&self, pat: &Chars, from: usize) -> Option<usize> {
        let (n, m) = (self.len(), pat.len());
        if m > n {
            return None;
        }
        // The first occurrence of the reversed pattern in the reversed text.
        let end = from.min(n - m) + m;
        let hay = |i: usize| self.unit(end - 1 - i);
        let needle = |i: usize| pat.unit(m - 1 - i);
        search(hay, end, needle, m).map(|i| end - i - m)
    }

    /// Lossy conversion: a lone surrogate becomes U+FFFD.
    pub fn to_rust_string(&self) -> String {
        match self.view() {
            Units::Latin1(b) => b.iter().map(|&c| c as char).collect(),
            Units::Utf16(u) => String::from_utf16_lossy(u),
        }
    }

    #[inline(always)]
    pub fn concat(a: &Chars, b: &Chars) -> Chars {
        let total = a.len() + b.len();
        match (a.view(), b.view()) {
            (Units::Latin1(x), Units::Latin1(y)) if total <= INLINE => Chars::inline(x, y),
            _ => {
                let mut parts = [a, b].into_iter();
                Chars::join_back(|| parts.next_back().map(Chars::view), total, a.is_wide() || b.is_wide())
                    .expect("the width is right")
            }
        }
    }

    /// Compare by UTF-16 code unit, as the language does.
    pub fn cmp_units(&self, other: &Chars) -> Ordering {
        fn mixed(x: &[u8], y: &[u16]) -> Ordering {
            let differs = x.iter().zip(y).map(|(&a, b)| (a as u16).cmp(b)).find(|o| o.is_ne());
            differs.unwrap_or(x.len().cmp(&y.len()))
        }
        match (self.view(), other.view()) {
            (Units::Latin1(x), Units::Latin1(y)) => x.cmp(y),
            (Units::Utf16(x), Units::Utf16(y)) => x.cmp(y),
            (Units::Latin1(x), Units::Utf16(y)) => mixed(x, y),
            (Units::Utf16(x), Units::Latin1(y)) => mixed(y, x).reverse(),
        }
    }

    /// The first units packed so that comparing two of these numbers agrees with
    /// [`Chars::cmp_units`] whenever they differ (a missing unit counts as 0, so equal numbers
    /// decide nothing). Eight units when `narrow`, which says all the strings compared are
    /// Latin-1; else four.
    #[inline]
    pub fn sort_prefix(&self, narrow: bool) -> u64 {
        match self.view() {
            Units::Latin1(b) if narrow => {
                let mut w = [0u8; 8];
                w.iter_mut().zip(b).for_each(|(w, &b)| *w = b);
                u64::from_be_bytes(w)
            }
            _ => {
                let mut units = self.units();
                (0..4).fold(0, |p, _| p << 16 | units.next().unwrap_or(0) as u64)
            }
        }
    }

    /// Bytes outside the value in the memory model: none for a short text. A long one has a block of its own, with
    /// the counts of its owners in front.
    pub fn mem_size(&self) -> u64 {
        match &self.0 {
            Repr::Small { .. } => 0,
            _ => TEXT_BLOCK + self.byte_size(),
        }
    }

    /// The most that `mem_size` can be for `units` units out of a text that `is_wide` or not.
    pub fn most_mem_size(units: usize, is_wide: bool) -> u64 {
        if units <= INLINE && !is_wide {
            0
        } else {
            TEXT_BLOCK + ((units as u64) << u32::from(is_wide))
        }
    }

    /// Bytes of the text itself.
    pub fn byte_size(&self) -> u64 {
        match &self.0 {
            Repr::Small { len, .. } => *len as u64,
            Repr::Latin1(b) => b.len() as u64,
            Repr::Utf16(u) => 2 * u.len() as u64,
        }
    }
}

/// The language's order of strings.
impl Ord for Chars {
    fn cmp(&self, other: &Chars) -> Ordering {
        self.cmp_units(other)
    }
}

impl PartialOrd for Chars {
    fn partial_cmp(&self, other: &Chars) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Equal text has equal representation, so each form may hash its own way.
impl Hash for Chars {
    #[inline]
    fn hash<H: Hasher>(&self, h: &mut H) {
        match &self.0 {
            Repr::Small { len, buf } => {
                let word = |at: usize, n: usize| {
                    let mut w = [0u8; 8];
                    w[..n].copy_from_slice(&buf[at..at + n]);
                    u64::from_le_bytes(w)
                };
                // The length fills the two bytes the last word has over.
                h.write_u64(word(16, 6) | (*len as u64) << 56);
                h.write_u64(word(0, 8));
                if *len > 8 {
                    h.write_u64(word(8, 8));
                }
            }
            Repr::Latin1(b) => {
                h.write_u64(b.len() as u64);
                for c in b.chunks(8) {
                    h.write_u64(c.iter().fold(0, |w, &u| w << 8 | u as u64));
                }
            }
            Repr::Utf16(u) => {
                h.write_u64(u.len() as u64);
                for c in u.chunks(4) {
                    h.write_u64(c.iter().fold(0, |w, &u| w << 16 | u as u64));
                }
            }
        }
    }
}

/// The canonical array index (0 to 2^32 - 2) these characters spell.
pub(crate) fn index_of_digits(b: &[u8]) -> Option<u32> {
    if b.is_empty() || b.len() > 10 || (b[0] == b'0' && b.len() > 1) {
        return None;
    }
    let mut v: u64 = 0;
    for &c in b {
        if !c.is_ascii_digit() {
            return None;
        }
        v = v * 10 + (c - b'0') as u64;
    }
    (v < u32::MAX as u64).then_some(v as u32)
}

// ---- searching ----------------------------------------------------------------------------

/// The position of the first byte `b` in `h`, eight bytes at a time.
#[inline]
fn position_of(h: &[u8], b: u8) -> Option<usize> {
    const LOW: u64 = 0x0101_0101_0101_0101;
    let same = LOW * b as u64;
    let (chunks, rest) = h.as_chunks::<8>();
    for (i, c) in chunks.iter().enumerate() {
        let x = u64::from_le_bytes(*c) ^ same;
        // The lowest set high bit marks the first zero byte of `x`: a match.
        let zero = x.wrapping_sub(LOW) & !x & (LOW << 7);
        if zero != 0 {
            return Some(8 * i + (zero.trailing_zeros() / 8) as usize);
        }
    }
    rest.iter().position(|&x| x == b).map(|i| h.len() - rest.len() + i)
}

/// How many units the plain search may compare at false starts, beyond four per unit it moved,
/// before it hands the rest to the search that is linear for every input.
const PATIENCE: usize = 64;

fn find_latin1(h: &[u8], p: &[u8]) -> Option<usize> {
    let (n, m) = (h.len(), p.len());
    let last = n - m;
    let (mut i, mut wasted) = (0, 0);
    while i <= last {
        i += position_of(&h[i..=last], p[0])?;
        let same = h[i..i + m].iter().zip(p).take_while(|(a, b)| a == b).count();
        if same == m {
            return Some(i);
        }
        i += 1;
        wasted += same;
        if wasted > PATIENCE + 4 * i {
            return search(|j| h[i + j], n - i, |j| p[j], m).map(|j| i + j);
        }
    }
    None
}

fn find_units(h: &[u16], p: impl Fn(usize) -> u16 + Copy, m: usize) -> Option<usize> {
    let (n, first) = (h.len(), p(0));
    let last = n - m;
    let (mut i, mut wasted) = (0, 0);
    while i <= last {
        i += h[i..=last].iter().position(|&u| u == first)?;
        let same = (0..m).take_while(|&j| h[i + j] == p(j)).count();
        if same == m {
            return Some(i);
        }
        i += 1;
        wasted += same;
        if wasted > PATIENCE + 4 * i {
            return search(|j| h[i + j], n - i, p, m).map(|j| i + j);
        }
    }
    None
}

/// The first place the `m` units of `p` occur in the `n` units of `h`: the two-way algorithm of
/// Crochemore and Perrin, linear in `n + m` with no table. The plain search is faster on ordinary
/// text but quadratic on text like "aaaa...", and a script pays fuel for a linear one.
fn search<T: Ord + Copy>(h: impl Fn(usize) -> T, n: usize, p: impl Fn(usize) -> T, m: usize) -> Option<usize> {
    if m == 0 {
        return Some(0);
    }
    if m > n {
        return None;
    }
    // The critical factorization: the later of the greatest suffixes under both orders.
    let suffix = |reversed: bool| {
        let (mut start, mut at, mut k, mut period) = (0usize, 1usize, 0usize, 1usize);
        while at + k < m {
            let (a, b) = (p(at + k), p(start + k));
            if a == b {
                if k + 1 == period {
                    at += period;
                    k = 0;
                } else {
                    k += 1;
                }
            } else if (a < b) != reversed {
                at += k + 1;
                k = 0;
                period = at - start;
            } else {
                start = at;
                at += 1;
                k = 0;
                period = 1;
            }
        }
        (start, period)
    };
    let (a, b) = (suffix(false), suffix(true));
    let (cut, period) = if a.0 > b.0 { a } else { b };
    let periodic = cut + period <= m && (0..cut).all(|i| p(i) == p(i + period));
    // When the pattern repeats, how much of its start the last shift is known to have matched.
    let shift = if periodic { period } else { cut.max(m - cut) + 1 };
    let (mut pos, mut known) = (0, 0);
    while pos <= n - m {
        let mut i = cut.max(known);
        while i < m && p(i) == h(pos + i) {
            i += 1;
        }
        if i < m {
            pos += i - cut + 1;
            known = 0;
            continue;
        }
        let mut j = cut;
        while j > known && p(j - 1) == h(pos + j - 1) {
            j -= 1;
        }
        if j <= known {
            return Some(pos);
        }
        pos += shift;
        known = if periodic { m - period } else { 0 };
    }
    None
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
    // Eight bytes at once. Every input bit has to reach the low bits, where a table takes its
    // bucket, and the top ones, where it takes its tag; so two rounds of folding and multiplying.
    #[inline]
    fn write_u64(&mut self, n: u64) {
        let mut h = self.0.rotate_left(5) ^ n;
        h = (h ^ (h >> 32)).wrapping_mul(0xff51_afd7_ed55_8ccd);
        h = (h ^ (h >> 32)).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        self.0 = h ^ (h >> 32);
    }
    // A small number, such as an atom's: one round spreads it.
    #[inline]
    fn write_u32(&mut self, n: u32) {
        let h = (self.0.rotate_left(5) ^ n as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = h ^ (h >> 32);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixed sequence of numbers that look random.
    fn numbers() -> impl FnMut(u32) -> u32 {
        let mut x = 1u64;
        move |below| {
            x = x * 48271 % 2147483647;
            (x % below as u64) as u32
        }
    }

    /// Texts of every width around the inline limit, from few units so that many share a start.
    fn texts() -> Vec<Vec<u16>> {
        let mut next = numbers();
        let mut all = vec![vec![]];
        for alphabet in [
            &[0, 97, 98][..],
            &[97, 98, 0xff],
            &[97, 0x100, 0xd800, 0xdc00],
            &[0x61, 0x6100, 0xffff],
        ] {
            for len in [1, 2, 3, 4, 5, 7, 8, 9, 16, 21, 22, 23, 24, 40] {
                for _ in 0..6 {
                    let same = next(len as u32 + 1);
                    all.push(
                        (0..len as u32)
                            .map(|i| {
                                if i < same {
                                    97
                                } else {
                                    alphabet[next(alphabet.len() as u32) as usize]
                                }
                            })
                            .collect(),
                    );
                }
            }
        }
        all
    }

    #[test]
    fn equal_text_is_equal_however_it_was_made() {
        for u in texts() {
            let c = Chars::from_units(&u);
            assert_eq!(c.to_units(), u);
            assert_eq!(c.units().collect::<Vec<_>>(), u);
            assert_eq!(c.is_wide(), u.iter().any(|&u| u > 255));
            assert_eq!(c.byte_size() as usize, u.len() * if c.is_wide() { 2 } else { 1 });
            for cut in [0, u.len() / 3, u.len()] {
                let (a, b) = (c.slice(0, cut), c.slice(cut, u.len()));
                let joined = Chars::concat(&a, &b);
                assert!(joined == c && a == Chars::from_units(&u[..cut]));
                let hash = |c: &Chars| {
                    let mut h = Fnv::default();
                    c.hash(&mut h);
                    h.finish()
                };
                assert_eq!(hash(&joined), hash(&c));
            }
        }
    }

    #[test]
    fn order_is_by_code_unit_and_the_prefix_agrees() {
        let all = texts();
        for a in &all {
            for b in &all {
                let (x, y) = (Chars::from_units(a), Chars::from_units(b));
                assert_eq!(x.cmp_units(&y), a.cmp(b));
                assert_eq!(x == y, a == b);
                for narrow in [false, !x.is_wide() && !y.is_wide()] {
                    let (p, q) = (x.sort_prefix(narrow), y.sort_prefix(narrow));
                    assert!(p == q || p.cmp(&q) == a.cmp(b), "{a:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn searching_finds_what_a_plain_loop_finds() {
        let mut next = numbers();
        for round in 0..6000 {
            // Two or three different units, so that partial matches and periods are common.
            let units: &[u16] = [&[97, 98][..], &[97, 98, 0xe9], &[97, 0x4e00], &[97, 97, 97, 98]][round % 4];
            let mut text = |n: u32| -> Vec<u16> { (0..n).map(|_| units[next(units.len() as u32) as usize]).collect() };
            let mut hay = text(70);
            hay.truncate(round % 71);
            let mut pat = text(1 + round as u32 % 9);
            if round % 5 == 0 {
                pat = pat.repeat(3);
            }
            let (h, p) = (Chars::from_units(&hay), Chars::from_units(&pat));
            let at = |i: usize| hay[i..].starts_with(&pat);
            for from in [0, 1, hay.len() / 2, hay.len()] {
                let forward = (from..=hay.len()).find(|&i| at(i));
                assert_eq!(h.find(&p, from), forward, "{hay:?} {pat:?} {from}");
                let back = (0..=from.min(hay.len())).rev().find(|&i| at(i));
                assert_eq!(h.rfind(&p, from), back, "{hay:?} {pat:?} {from}");
                // The linear search by itself, which the plain one only falls back on.
                if from <= hay.len() {
                    let linear = search(|i| hay[from + i], hay.len() - from, |i| pat[i], pat.len());
                    assert_eq!(linear.map(|i| from + i), forward, "{hay:?} {pat:?} {from}");
                }
            }
        }
    }

    #[test]
    fn repetitive_text_is_searched_in_linear_time() {
        // A plain search compares 2.5e11 units here: this test ends only when the search is linear.
        let n = 1_000_000;
        let hay = Chars::from_units(&vec![97; n]);
        let wide = Chars::from_units(&vec![0x4e00; n]);
        for (h, u, other) in [(&hay, 97, 98), (&wide, 0x4e00, 98)] {
            let mut p = vec![u; n / 2];
            p.push(other);
            assert_eq!(h.find(&Chars::from_units(&p), 0), None);
            p.reverse();
            assert_eq!(h.find(&Chars::from_units(&p), 0), None);
            assert_eq!(h.rfind(&Chars::from_units(&p), n), None);
        }
    }

    #[test]
    fn ascii_case_changes_letters_only() {
        let all: Vec<u16> = (0..128).collect();
        for text in [&all[..], &all[60..70], &all[90..100], &all[..22], &all[80..103]] {
            let s = String::from_utf16(text).unwrap();
            let c = Chars::from_units(text);
            let upper = c.ascii_case(true).unwrap_or_else(|| c.clone());
            let lower = c.ascii_case(false).unwrap_or_else(|| c.clone());
            assert!(
                upper == Chars::from_text(&s.to_ascii_uppercase())
                    && lower == Chars::from_text(&s.to_ascii_lowercase())
            );
        }
        assert!(Chars::from_text("abc 1").ascii_case(false).is_none());
    }

    #[test]
    fn index_text_is_canonical() {
        for (s, want) in [
            ("0", Some(0)),
            ("10", Some(10)),
            ("4294967294", Some(4294967294)),
            ("4294967295", None),
            ("99999999999", None),
            ("01", None),
            ("", None),
            ("-1", None),
            ("1a", None),
            ("1\u{4e00}", None),
        ] {
            assert_eq!(Chars::from_text(s).array_index(), want, "{s:?}");
        }
    }
}
