//! The text of a program.

use std::ops::{Deref, Range};

/// The characters of a source text. A string can hold half of a surrogate pair, which is no character: the text
/// has U+FFFD in its place, and what the half was is noted beside it. Literals and the text of a function are read
/// with [`Source::push_units`], which gives the half back; to the grammar it is a character like U+FFFD, which
/// belongs to no name.
#[derive(Debug, Default, PartialEq)]
pub struct Source {
    chars: Vec<char>,
    /// Where the halves are, in order.
    halves: Vec<(u32, u16)>,
}

/// What one of the halves takes in the memory model.
pub const HALF_BYTES: u64 = 8;

impl Source {
    pub fn with_capacity(chars: usize, halves: usize) -> Source {
        Source {
            chars: Vec::with_capacity(chars),
            halves: Vec::with_capacity(halves),
        }
    }

    pub fn push_str(&mut self, text: &str) {
        self.chars.extend(text.chars());
    }

    pub fn push_latin1(&mut self, text: &[u8]) {
        self.chars.extend(text.iter().map(|&c| c as char));
    }

    pub fn push_utf16(&mut self, text: &[u16]) {
        for c in char::decode_utf16(text.iter().copied()) {
            self.chars.push(c.unwrap_or_else(|e| {
                self.halves.push((self.chars.len() as u32, e.unpaired_surrogate()));
                char::REPLACEMENT_CHARACTER
            }));
        }
    }

    /// How many halves of a pair `text` has.
    pub fn halves_in(text: &[u16]) -> usize {
        char::decode_utf16(text.iter().copied()).filter(|c| c.is_err()).count()
    }

    pub fn halves(&self) -> usize {
        self.halves.len()
    }

    pub fn shrink_to_fit(&mut self) {
        self.chars.shrink_to_fit();
        self.halves.shrink_to_fit();
    }

    /// Append the characters in `range` as UTF-16 with `put`, in pieces of at most 128 units.
    pub fn units_of<E>(&self, range: Range<usize>, mut put: impl FnMut(&[u16]) -> Result<(), E>) -> Result<(), E> {
        // The halves come in order, so none is searched for.
        let mut halves = self.halves[self.halves.partition_point(|h| (h.0 as usize) < range.start)..].iter();
        let mut next = halves.next();
        let mut units = [0u16; 128];
        let mut n = 0;
        for (i, c) in range.clone().zip(&self.chars[range]) {
            match next {
                Some(&(at, half)) if at as usize == i => {
                    units[n] = half;
                    n += 1;
                    next = halves.next();
                }
                _ => n += c.encode_utf16(&mut units[n..]).len(),
            }
            if n > units.len() - 2 {
                put(&units[..n])?;
                n = 0;
            }
        }
        put(&units[..n])
    }

    /// Append the character at `i` as UTF-16.
    #[inline]
    pub fn push_units(&self, i: usize, out: &mut Vec<u16>) {
        let c = self.chars[i];
        if c == char::REPLACEMENT_CHARACTER {
            if let Ok(at) = self.halves.binary_search_by_key(&(i as u32), |h| h.0) {
                out.push(self.halves[at].1);
                return;
            }
        }
        out.extend_from_slice(c.encode_utf16(&mut [0u16; 2]));
    }
}

impl Deref for Source {
    type Target = [char];

    fn deref(&self) -> &[char] {
        &self.chars
    }
}

impl FromIterator<char> for Source {
    fn from_iter<I: IntoIterator<Item = char>>(text: I) -> Source {
        Source {
            chars: text.into_iter().collect(),
            halves: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_are_kept() {
        let units = [0x61, 0xd800, 0xfffd, 0xd83d, 0xde00, 0xdc00, 0xd800];
        let mut s = Source::default();
        s.push_utf16(&units);
        assert_eq!((s.len(), s.halves(), Source::halves_in(&units)), (6, 3, 3));
        assert!(s.iter().all(|c| matches!(c, 'a' | '\u{fffd}' | '\u{1f600}')));
        let mut out = Vec::new();
        for i in 0..s.len() {
            s.push_units(i, &mut out);
        }
        assert_eq!(out, units);
        let long = units.repeat(100);
        let mut s = Source::default();
        s.push_utf16(&long);
        for (from, to) in [(0, s.len()), (0, 0), (1, 2), (2, 5), (3, 599), (s.len(), s.len())] {
            let (mut whole, mut single) = (Vec::new(), Vec::new());
            s.units_of(from..to, |u| {
                whole.extend_from_slice(u);
                Ok::<(), ()>(())
            })
            .unwrap();
            (from..to).for_each(|i| s.push_units(i, &mut single));
            assert_eq!(whole, single, "{from}..{to}");
        }
    }
}
