//! Sets of code points, the class escapes, and the case rules of `/i`.

use std::cmp::Ordering;

pub const MAX_CP: u32 = 0x10FFFF;
pub const MAX_UNIT: u32 = 0xFFFF;

/// A set of code points as sorted, disjoint, non-adjacent inclusive ranges.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Set {
    pub ranges: Vec<(u32, u32)>,
}

impl Set {
    pub fn new() -> Set {
        Set { ranges: Vec::new() }
    }

    pub fn from_ranges(r: &[(u32, u32)]) -> Set {
        let mut s = Set { ranges: r.to_vec() };
        s.normalize();
        s
    }

    /// Add `lo..=hi`. The set is not valid again until `normalize`.
    pub fn push(&mut self, lo: u32, hi: u32) {
        self.ranges.push((lo, hi));
    }

    pub fn push_set(&mut self, other: &Set) {
        self.ranges.extend_from_slice(&other.ranges);
    }

    /// Sort and merge the ranges.
    pub fn normalize(&mut self) {
        if self.ranges.len() < 2 {
            return;
        }
        self.ranges.sort_unstable();
        let mut out: Vec<(u32, u32)> = Vec::with_capacity(self.ranges.len());
        for &(lo, hi) in &self.ranges {
            match out.last_mut() {
                Some(last) if lo <= last.1.saturating_add(1) => {
                    if hi > last.1 {
                        last.1 = hi;
                    }
                }
                _ => out.push((lo, hi)),
            }
        }
        self.ranges = out;
    }

    pub fn contains(&self, c: u32) -> bool {
        self.ranges
            .binary_search_by(|&(lo, hi)| {
                if c < lo {
                    Ordering::Greater
                } else if c > hi {
                    Ordering::Less
                } else {
                    Ordering::Equal
                }
            })
            .is_ok()
    }

    /// Everything in `0..=max` that is not in the set.
    pub fn complement(&self, max: u32) -> Set {
        let mut out = Vec::new();
        let mut next = 0u32;
        for &(lo, hi) in &self.ranges {
            if lo > max {
                break;
            }
            if lo > next {
                out.push((next, lo - 1));
            }
            next = hi.saturating_add(1);
            if next > max {
                return Set { ranges: out };
            }
        }
        if next <= max {
            out.push((next, max));
        }
        Set { ranges: out }
    }

    pub fn len_ranges(&self) -> usize {
        self.ranges.len()
    }
}

// ---- class escapes --------------------------------------------------------------------

pub fn digit_set() -> Set {
    Set::from_ranges(&[(0x30, 0x39)])
}

/// `WordCharacters`: the ASCII word characters, plus U+017F and U+212A when matching
/// case-insensitively in Unicode mode (they fold onto `s` and `k`).
pub fn word_set(extra: bool) -> Set {
    let mut s = Set::from_ranges(&[(0x30, 0x39), (0x41, 0x5A), (0x5F, 0x5F), (0x61, 0x7A)]);
    if extra {
        s.push(0x17F, 0x17F);
        s.push(0x212A, 0x212A);
        s.normalize();
    }
    s
}

/// White space and line terminators.
pub fn space_set() -> Set {
    Set::from_ranges(&[
        (0x09, 0x0D),
        (0x20, 0x20),
        (0xA0, 0xA0),
        (0x1680, 0x1680),
        (0x2000, 0x200A),
        (0x2028, 0x2029),
        (0x202F, 0x202F),
        (0x205F, 0x205F),
        (0x3000, 0x3000),
        (0xFEFF, 0xFEFF),
    ])
}

/// `WhiteSpace` or `LineTerminator`: the same characters as `space_set`.
pub fn is_space(c: u32) -> bool {
    matches!(c, 0x09..=0x0D | 0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000 | 0xFEFF)
}

pub fn is_line_terminator(c: u32) -> bool {
    matches!(c, 0x0A | 0x0D | 0x2028 | 0x2029)
}

/// The set a `\p{name}` or `\p{name=value}` names, or `None` when ECMAScript has no such
/// property. The data is the engine's own, pinned to one Unicode version (`crate::unicode`).
pub fn property_set(name: &str, value: Option<&str>) -> Option<Set> {
    crate::unicode::property_ranges(name, value).map(|ranges| Set { ranges })
}

// ---- case ----------------------------------------------------------------------------

/// `Canonicalize` when the pattern has no `u` flag: the upper-case form of a code unit, unless
/// that is more than one unit or would turn a non-ASCII unit into an ASCII one.
pub fn canon_unit(c: u32) -> u32 {
    crate::unicode::canonical_unit(c)
}

/// `Canonicalize` with the `u` flag: simple case folding.
pub fn canon_unicode(c: u32) -> u32 {
    crate::unicode::simple_fold(c)
}

/// Every character that has the same canonical form as `c`, `c` included: what a class has to
/// be asked about, one by one, to know whether it matches `c` ignoring case.
pub fn equivalents(c: u32, unicode: bool, out: &mut Vec<u32>) {
    crate::unicode::case_equivalents(c, unicode, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_merge_and_complement() {
        let s = Set::from_ranges(&[(5, 9), (1, 3), (4, 4), (20, 30)]);
        assert_eq!(s.ranges, vec![(1, 9), (20, 30)]);
        assert!(s.contains(1) && s.contains(9) && s.contains(25) && !s.contains(10) && !s.contains(0));
        assert_eq!(s.complement(40).ranges, vec![(0, 0), (10, 19), (31, 40)]);
        assert_eq!(Set::new().complement(5).ranges, vec![(0, 5)]);
    }

    #[test]
    fn case_forms() {
        assert_eq!(canon_unit('a' as u32), 'A' as u32);
        assert_eq!(
            canon_unit(0x17F),
            0x17F,
            "the long s does not become ASCII without the u flag"
        );
        assert_eq!(canon_unicode(0x17F), 's' as u32);
        assert_eq!(canon_unicode(0x212A), 'k' as u32);
        assert_eq!(canon_unicode(0x3C2), 0x3C3);
        let mut v = Vec::new();
        equivalents('k' as u32, true, &mut v);
        v.sort();
        assert_eq!(v, vec![0x4B, 0x6B, 0x212A]);
        equivalents('k' as u32, false, &mut v);
        v.sort();
        assert_eq!(v, vec![0x4B, 0x6B]);
    }
}
