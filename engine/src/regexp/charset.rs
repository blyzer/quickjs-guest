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

/// The sets a `\p{...}` can name here, or `None` for a property this engine has no table for.
/// Each is built from the standard library's Unicode tables, which give the properties of the
/// same names exactly; general categories and scripts are not available from them.
pub fn property_set(name: &str, value: Option<&str>) -> Option<Set> {
    let (prop, _) = match value {
        None => (name, ()),
        Some(_) => return None,
    };
    let scan = |f: &dyn Fn(char) -> bool| -> Set {
        let mut s = Set::new();
        let mut start: Option<u32> = None;
        for c in 0..=MAX_CP {
            let hit = char::from_u32(c).is_some_and(f);
            match (hit, start) {
                (true, None) => start = Some(c),
                (false, Some(lo)) => {
                    s.ranges.push((lo, c - 1));
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(lo) = start {
            s.ranges.push((lo, MAX_CP));
        }
        s
    };
    Some(match prop {
        "Any" => Set::from_ranges(&[(0, MAX_CP)]),
        "ASCII" => Set::from_ranges(&[(0, 0x7F)]),
        "ASCII_Hex_Digit" | "AHex" => Set::from_ranges(&[(0x30, 0x39), (0x41, 0x46), (0x61, 0x66)]),
        "Alphabetic" | "Alpha" => scan(&|c| c.is_alphabetic()),
        "Lowercase" | "Lower" => scan(&|c| c.is_lowercase()),
        "Uppercase" | "Upper" => scan(&|c| c.is_uppercase()),
        "White_Space" | "space" => scan(&|c| c.is_whitespace()),
        _ => return None,
    })
}

// ---- case ----------------------------------------------------------------------------

fn upper1(c: u32) -> Option<u32> {
    let ch = char::from_u32(c)?;
    let mut it = ch.to_uppercase();
    let first = it.next()?;
    if it.next().is_some() {
        None
    } else {
        Some(first as u32)
    }
}

fn lower1(c: u32) -> Option<u32> {
    let ch = char::from_u32(c)?;
    let mut it = ch.to_lowercase();
    let first = it.next()?;
    if it.next().is_some() {
        None
    } else {
        Some(first as u32)
    }
}

/// `Canonicalize` when the pattern has no `u` flag: the upper-case form of a code unit, unless
/// that is more than one unit or would turn a non-ASCII unit into an ASCII one.
pub fn canon_unit(c: u32) -> u32 {
    match upper1(c) {
        Some(u) if u <= 0xFFFF && !(c >= 128 && u < 128) => u,
        _ => c,
    }
}

/// `Canonicalize` with the `u` flag: simple case folding. The standard library has the full
/// case mappings only, so a fold is made from them: the lower case of the upper case where
/// both are one character, which is the fold of nearly everything (final sigma, the long s,
/// the micro sign, the Greek symbol letters), with Cherokee, whose fold goes to the upper
/// case, put in by hand.
pub fn canon_unicode(c: u32) -> u32 {
    match c {
        0xAB70..=0xABBF => return c - 0xAB70 + 0x13A0,
        0x13F8..=0x13FD => return c - 8,
        0x13A0..=0x13F5 => return c,
        // The dotless i has an upper case (I) but no simple case fold: it stays itself.
        0x131 => return c,
        // Letters whose upper case is several characters but whose simple fold goes to one
        // (the iota-subscript capitals and the ligature pair).
        0x1F88..=0x1F8F | 0x1F98..=0x1F9F | 0x1FA8..=0x1FAF => return c - 8,
        0x1FBC | 0x1FCC | 0x1FFC => return c - 9,
        0xFB06 => return 0xFB05,
        0x1FD3 => return 0x390,
        0x1FE3 => return 0x3B0,
        _ => {}
    }
    match upper1(c) {
        Some(u) => lower1(u).unwrap_or(u),
        None => lower1(c).unwrap_or(c),
    }
}

/// Characters that are equal under case folding but cannot be reached from each other by
/// one upper-case and one lower-case step.
const EXTRA_EQUIV: &[&[u32]] = &[
    &[0x4B, 0x6B, 0x212A],
    &[0x53, 0x73, 0x17F],
    &[0xC5, 0xE5, 0x212B],
    &[0x3A9, 0x3C9, 0x2126],
    &[0xB5, 0x39C, 0x3BC],
    &[0x3A3, 0x3C2, 0x3C3],
    &[0x392, 0x3B2, 0x3D0],
    &[0x395, 0x3B5, 0x3F5],
    &[0x398, 0x3B8, 0x3D1, 0x3F4],
    &[0x399, 0x3B9, 0x345, 0x1FBE],
    &[0x39A, 0x3BA, 0x3F0],
    &[0x3A0, 0x3C0, 0x3D6],
    &[0x3A1, 0x3C1, 0x3F1],
    &[0x3A6, 0x3C6, 0x3D5],
    &[0x1E60, 0x1E61, 0x1E9B],
    &[0xDF, 0x1E9E],
    &[0x412, 0x432, 0x1C80],
    &[0x414, 0x434, 0x1C81],
    &[0x41E, 0x43E, 0x1C82],
    &[0x421, 0x441, 0x1C83],
    &[0x422, 0x442, 0x1C84, 0x1C85],
    &[0x42A, 0x44A, 0x1C86],
    &[0x462, 0x463, 0x1C87],
    &[0xA64A, 0xA64B, 0x1C88],
    &[0x390, 0x1FD3],
    &[0x3B0, 0x1FE3],
    &[0xFB05, 0xFB06],
    &[0x1FB3, 0x1FBC],
    &[0x1FC3, 0x1FCC],
    &[0x1FF3, 0x1FFC],
    &[0x1F80, 0x1F88],
    &[0x1F81, 0x1F89],
    &[0x1F82, 0x1F8A],
    &[0x1F83, 0x1F8B],
    &[0x1F84, 0x1F8C],
    &[0x1F85, 0x1F8D],
    &[0x1F86, 0x1F8E],
    &[0x1F87, 0x1F8F],
    &[0x1F90, 0x1F98],
    &[0x1F91, 0x1F99],
    &[0x1F92, 0x1F9A],
    &[0x1F93, 0x1F9B],
    &[0x1F94, 0x1F9C],
    &[0x1F95, 0x1F9D],
    &[0x1F96, 0x1F9E],
    &[0x1F97, 0x1F9F],
    &[0x1FA0, 0x1FA8],
    &[0x1FA1, 0x1FA9],
    &[0x1FA2, 0x1FAA],
    &[0x1FA3, 0x1FAB],
    &[0x1FA4, 0x1FAC],
    &[0x1FA5, 0x1FAD],
    &[0x1FA6, 0x1FAE],
    &[0x1FA7, 0x1FAF],
];

/// Every character that has the same canonical form as `c`, `c` included: what a class has to
/// be asked about, one by one, to know whether it matches `c` ignoring case.
pub fn equivalents(c: u32, unicode: bool, out: &mut Vec<u32>) {
    out.clear();
    let canon = |x: u32| if unicode { canon_unicode(x) } else { canon_unit(x) };
    let target = canon(c);
    let mut seen: Vec<u32> = vec![c];
    let mut i = 0;
    while i < seen.len() && seen.len() < 12 {
        let x = seen[i];
        i += 1;
        for y in [upper1(x), lower1(x), Some(canon_unicode(x)), Some(canon_unit(x))]
            .into_iter()
            .flatten()
        {
            if !seen.contains(&y) {
                seen.push(y);
            }
        }
        for group in EXTRA_EQUIV {
            if group.contains(&x) {
                for &y in *group {
                    if !seen.contains(&y) {
                        seen.push(y);
                    }
                }
            }
        }
    }
    for x in seen {
        if canon(x) == target {
            out.push(x);
        }
    }
    if !out.contains(&c) {
        out.push(c);
    }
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
