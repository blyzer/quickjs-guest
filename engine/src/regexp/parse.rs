//! The pattern grammar of ES2023, with the web-compatibility syntax of Annex B (the forgiving
//! parse a pattern without the `u` flag gets): to a tree of [`Node`]s.

use super::charset::{self, Set, MAX_CP, MAX_UNIT};
use super::{Error, Flags, NODE_BYTES, RANGE_BYTES};
use crate::budget::Meter;
use crate::stack;
use std::collections::BTreeMap;

/// `max` of a quantifier with no upper bound.
pub const INF: u32 = u32::MAX;
/// Groups and lookarounds nested deeper than this are refused (a recursive parser).
const MAX_DEPTH: u32 = 300;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassData {
    pub set: Set,
    pub neg: bool,
}

#[derive(Clone, Debug)]
pub enum Node {
    Empty,
    Char(u32),
    Dot,
    Class(ClassData),
    /// A `v`-flag class that holds strings: the single code points, and the other strings
    /// (any length but one, the empty string included), sorted and without repeats.
    Strings(Set, Vec<Vec<u32>>),
    /// Alternatives that each start with a different character, then what to try when none of
    /// them fits: the compiler picks the one that starts with the next character instead of
    /// trying them in turn. Built only for the `v` flag's classes of strings.
    Dispatch(Vec<(u32, Node)>, Box<Node>),
    Seq(Vec<Node>),
    Alt(Vec<Node>),
    /// A capturing group; `0` is never used (that is the whole match).
    Group(u32, Box<Node>),
    Quant {
        node: Box<Node>,
        min: u32,
        max: u32,
        greedy: bool,
        /// The capture groups inside the atom, `first..last`, which each iteration clears.
        first: u32,
        last: u32,
    },
    Bol,
    Eol,
    WordBoundary(bool),
    BackRef(u32),
    NamedBackRef(String),
    /// A group with modifiers, `(?i-m:...)`: the flags that apply inside it, already resolved
    /// against the ones outside.
    Modify(Mods, Box<Node>),
    Look {
        ahead: bool,
        neg: bool,
        node: Box<Node>,
    },
}

/// The flags a modifier group can change: `i`, `m` and `s`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mods {
    pub ic: bool,
    pub multi: bool,
    pub dotall: bool,
}

pub struct Parsed {
    pub node: Node,
    /// The number of capture groups, not counting the whole match.
    pub ncap: u32,
    pub names: Vec<(String, u32)>,
}

type R<T> = Result<T, Error>;

fn syntax<T>(m: &str) -> R<T> {
    Err(Error::Syntax(m.to_string()))
}

/// A class atom: one character or a set (`\d`, `\p{...}`).
enum Atom {
    Char(u32),
    Set(Set),
}

/// A set of strings of a `v`-flag class: single code points in `set`, every other string (the
/// empty one too) in `strings`. `mcs` is the static `MayContainStrings`: it is a property of the
/// pattern text, not of the set, so `[\q{ab}&&\q{cd}]` is empty but still may contain strings.
#[derive(Clone, Default)]
struct VSet {
    set: Set,
    strings: Vec<Vec<u32>>,
    mcs: bool,
}

impl VSet {
    fn of_set(set: Set) -> VSet {
        VSet {
            set,
            strings: Vec::new(),
            mcs: false,
        }
    }

    fn union(mut self, o: VSet) -> VSet {
        self.set.push_set(&o.set);
        self.set.normalize();
        self.strings.extend(o.strings);
        self.strings.sort();
        self.strings.dedup();
        self.mcs |= o.mcs;
        self
    }

    fn intersect(self, o: VSet) -> VSet {
        VSet {
            set: self.set.intersect(&o.set),
            strings: self
                .strings
                .into_iter()
                .filter(|q| o.strings.binary_search(q).is_ok())
                .collect(),
            mcs: self.mcs && o.mcs,
        }
    }

    fn subtract(self, o: VSet) -> VSet {
        VSet {
            set: self.set.subtract(&o.set),
            strings: self
                .strings
                .into_iter()
                .filter(|q| o.strings.binary_search(q).is_err())
                .collect(),
            mcs: self.mcs,
        }
    }

    /// From strings: those of one code point join the set.
    fn of_strings(list: Vec<Vec<u32>>, mcs: bool) -> VSet {
        let mut set = Set::new();
        let mut strings = Vec::new();
        for q in list {
            if q.len() == 1 {
                set.push(q[0], q[0]);
            } else {
                strings.push(q);
            }
        }
        set.normalize();
        strings.sort();
        strings.dedup();
        VSet { set, strings, mcs }
    }
}

/// What a `v`-flag class operand is: one character (which may start a range) or a set.
enum Operand {
    Char(u32),
    Set(VSet),
}

struct P {
    s: Vec<u32>,
    i: usize,
    unicode: bool,
    /// The `v` flag: classes are sets with operators and strings.
    v: bool,
    /// The flags in force at the cursor: the pattern's, changed by any enclosing modifier group.
    mods: Mods,
    /// The number of capture groups in the whole pattern (found before parsing).
    total: u32,
    /// Some group has a name, which makes `\k` mean a reference.
    named: bool,
    ncap: u32,
    names: Vec<(String, u32)>,
    /// For each entry of `names`, the disjunctions around the group and which alternative of
    /// each it is in: two groups can share a name only if some disjunction puts them in
    /// different alternatives.
    name_paths: Vec<Vec<(u32, u32)>>,
    /// The places in `names` of each name. An ordered map: a script cannot make it slow by choosing names.
    by_name: BTreeMap<String, Vec<usize>>,
    /// The disjunctions open at the cursor: its number and the alternative being read.
    open: Vec<(u32, u32)>,
    disjunctions: u32,
    depth: u32,
    meter: Meter,
}

/// Fuel for a term: reading it, and compiling it later.
const TERM_FUEL: u64 = 4;
/// Fuel for finding a property's characters in the tables, and for case folding a set.
const PROPERTY_FUEL: u64 = 512;
/// What a table of properties takes at most when it is read for the first time, and what all emoji take: their table,
/// and the list for a class. Neither is counted, so there is a question instead where memory can run out.
const TABLE_BYTES: usize = 160 * 1024;
const EMOJI_BYTES: usize = 640 * 1024;
const FOLD_FUEL: u64 = 1024;

pub fn parse(src: &[u16], flags: Flags, meter: &Meter) -> R<Parsed> {
    // The characters are counted twice over for the list that grows, and read once before the parse.
    meter.step(1 + (src.len() as u64 >> 2))?;
    meter.hold(src.len() as u64 * 12)?;
    let unicode = flags.unicode || flags.unicode_sets;
    let s: Vec<u32> = if unicode {
        char::decode_utf16(src.iter().copied())
            .map(|r| match r {
                Ok(c) => c as u32,
                Err(e) => e.unpaired_surrogate() as u32,
            })
            .collect()
    } else {
        src.iter().map(|&u| u as u32).collect()
    };
    let mut p = P {
        s,
        i: 0,
        unicode,
        v: flags.unicode_sets,
        mods: Mods {
            ic: flags.ignore_case,
            multi: flags.multiline,
            dotall: flags.dot_all,
        },
        total: 0,
        named: false,
        ncap: 0,
        names: Vec::new(),
        name_paths: Vec::new(),
        by_name: BTreeMap::new(),
        open: Vec::new(),
        disjunctions: 0,
        depth: 0,
        meter: meter.clone(),
    };
    p.prescan();
    let node = p.disjunction()?;
    if p.i < p.s.len() {
        // Only an unbalanced `)` stops the top-level disjunction early.
        return syntax("unmatched ')'");
    }
    Ok(Parsed {
        node,
        ncap: p.ncap,
        names: p.names,
    })
}

impl P {
    /// `/iu`: the class escapes take the extra word characters.
    fn fold_word(&self) -> bool {
        self.unicode && self.mods.ic
    }

    fn peek(&self) -> Option<u32> {
        self.s.get(self.i).copied()
    }

    fn peek_at(&self, n: usize) -> Option<u32> {
        self.s.get(self.i + n).copied()
    }

    fn next(&mut self) -> Option<u32> {
        let c = self.s.get(self.i).copied();
        if c.is_some() {
            self.i += 1;
        }
        c
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c as u32) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    /// Count the capture groups and see whether any is named, without parsing.
    fn prescan(&mut self) {
        let s = &self.s;
        let (mut i, mut in_class) = (0, false);
        let (mut total, mut named) = (0, false);
        while i < s.len() {
            match s[i] {
                0x5C => i += 1,
                0x5B => in_class = true,
                0x5D => in_class = false,
                0x28 if !in_class => {
                    if s.get(i + 1) == Some(&0x3F) {
                        if s.get(i + 2) == Some(&0x3C) && !matches!(s.get(i + 3), Some(0x3D) | Some(0x21)) {
                            total += 1;
                            named = true;
                        }
                    } else {
                        total += 1;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        self.total = total;
        self.named = named;
    }

    /// A character set of `n` ranges is made or copied: the work, and its bytes in the tree, in the
    /// program and in the copies on the way.
    fn pay_set(&self, n: usize) -> R<()> {
        self.meter.step(2 + (n as u64 >> 1))?;
        Ok(self.meter.hold(3 * RANGE_BYTES * n as u64)?)
    }

    /// `pay_set` for a class of the `v` flag. The strings of `\q{..}` and of the properties are small.
    fn pay_vset(&self, v: &VSet) -> R<()> {
        let units: usize = v.strings.iter().map(|q| 8 + q.len()).sum();
        // Sorted, folded and put in a tree of shared beginnings.
        self.meter.step(units as u64)?;
        self.pay_set(v.set.len_ranges() + 2 * units)
    }

    /// Two classes are put together: a pass over both.
    fn merge(&self, a: &VSet, b: &VSet) -> R<()> {
        let n = a.set.len_ranges() + b.set.len_ranges() + 4 * (a.strings.len() + b.strings.len());
        Ok(self.meter.step(n as u64 >> 1)?)
    }

    // ---- structure -------------------------------------------------------------

    fn disjunction(&mut self) -> R<Node> {
        self.disjunctions += 1;
        self.open.push((self.disjunctions, 0));
        let mut alts = vec![self.alternative()?];
        while self.eat('|') {
            self.open.last_mut().expect("this disjunction").1 += 1;
            let a = self.alternative()?;
            self.meter.push(&mut alts, a, NODE_BYTES)?;
        }
        self.open.pop();
        Ok(if alts.len() == 1 {
            alts.pop().expect("one")
        } else {
            Node::Alt(alts)
        })
    }

    fn alternative(&mut self) -> R<Node> {
        let mut terms = Vec::new();
        while let Some(c) = self.peek() {
            if c == '|' as u32 || c == ')' as u32 {
                break;
            }
            let t = self.term()?;
            self.meter.push(&mut terms, t, NODE_BYTES)?;
        }
        Ok(match terms.len() {
            0 => Node::Empty,
            1 => terms.pop().expect("one"),
            _ => Node::Seq(terms),
        })
    }

    fn term(&mut self) -> R<Node> {
        // A quantifier and a group each box what they hold.
        self.meter.step(TERM_FUEL)?;
        self.meter.hold(2 * NODE_BYTES)?;
        let caps_before = self.ncap;
        let c = self.next().expect("a term starts at a character");
        // Whether a quantifier may follow, and the atom.
        let (atom, quantifiable) = match char::from_u32(c).unwrap_or('\u{FFFD}') {
            '^' => (Node::Bol, false),
            '$' => (Node::Eol, false),
            '(' => self.group()?,
            '.' => (Node::Dot, true),
            '[' if self.v => {
                let v = self.class_v()?;
                self.pay_vset(&v)?;
                (Self::vset_node(v), true)
            }
            '[' => (self.class()?, true),
            '\\' => self.atom_escape()?,
            '*' | '+' | '?' => return syntax("nothing to repeat"),
            '{' => {
                if self.unicode {
                    return syntax("nothing to repeat");
                }
                self.i -= 1;
                if self.try_braces()?.is_some() {
                    return syntax("nothing to repeat");
                }
                self.i += 1;
                (Node::Char(c), true)
            }
            '}' | ']' if self.unicode => return syntax("lone quantifier brackets"),
            _ => (Node::Char(c), true),
        };
        if let Node::Class(c) = &atom {
            self.pay_set(c.set.len_ranges())?;
        }
        let Some((min, max, greedy)) = self.quantifier()? else {
            return Ok(atom);
        };
        if !quantifiable {
            return syntax("nothing to repeat");
        }
        Ok(Node::Quant {
            node: Box::new(atom),
            min,
            max,
            greedy,
            first: caps_before + 1,
            last: self.ncap + 1,
        })
    }

    /// A `{n}`, `{n,}` or `{n,m}` at the cursor: its bounds, with the cursor after it, or `None`
    /// with the cursor where it was when this is not a quantifier.
    fn try_braces(&mut self) -> R<Option<(u32, u32)>> {
        let save = self.i;
        if !self.eat('{') {
            return Ok(None);
        }
        let digits = |p: &mut P| -> Option<u32> {
            let mut v: Option<u32> = None;
            while let Some(c) = p.peek() {
                if !(0x30..=0x39).contains(&c) {
                    break;
                }
                p.i += 1;
                v = Some(v.unwrap_or(0).saturating_mul(10).saturating_add(c - 0x30).min(INF - 1));
            }
            v
        };
        let Some(min) = digits(self) else {
            self.i = save;
            return Ok(None);
        };
        let max = if self.eat(',') {
            if self.peek() == Some('}' as u32) {
                INF
            } else {
                match digits(self) {
                    Some(m) => m,
                    None => {
                        self.i = save;
                        return Ok(None);
                    }
                }
            }
        } else {
            min
        };
        if !self.eat('}') {
            self.i = save;
            return Ok(None);
        }
        if max < min {
            return syntax("numbers out of order in {} quantifier");
        }
        Ok(Some((min, max)))
    }

    fn quantifier(&mut self) -> R<Option<(u32, u32, bool)>> {
        let Some(c) = self.peek() else { return Ok(None) };
        let (min, max) = match char::from_u32(c).unwrap_or('\0') {
            '*' => {
                self.i += 1;
                (0, INF)
            }
            '+' => {
                self.i += 1;
                (1, INF)
            }
            '?' => {
                self.i += 1;
                (0, 1)
            }
            '{' => match self.try_braces()? {
                Some(b) => b,
                None if self.unicode => return syntax("incomplete quantifier"),
                None => return Ok(None),
            },
            _ => return Ok(None),
        };
        let greedy = !self.eat('?');
        Ok(Some((min, max, greedy)))
    }

    /// After a `(`: the group or lookaround, and whether a quantifier may follow it.
    fn group(&mut self) -> R<(Node, bool)> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return syntax("pattern nested too deeply");
        }
        self.meter.enter(stack::PATTERN_GROUP)?;
        let out = self.group_body();
        self.meter.leave(stack::PATTERN_GROUP);
        self.depth -= 1;
        out
    }

    fn group_body(&mut self) -> R<(Node, bool)> {
        if self.eat('?') {
            let Some(c) = self.next() else {
                return syntax("invalid group");
            };
            match char::from_u32(c).unwrap_or('\0') {
                ':' => {
                    let n = self.disjunction()?;
                    self.close()?;
                    Ok((n, true))
                }
                '=' | '!' => {
                    let neg = c == '!' as u32;
                    let n = self.disjunction()?;
                    self.close()?;
                    // Annex B: a lookahead can be quantified when there is no `u` flag.
                    Ok((
                        Node::Look {
                            ahead: true,
                            neg,
                            node: Box::new(n),
                        },
                        !self.unicode,
                    ))
                }
                '<' => {
                    if self.peek() == Some('=' as u32) || self.peek() == Some('!' as u32) {
                        let neg = self.next() == Some('!' as u32);
                        let n = self.disjunction()?;
                        self.close()?;
                        Ok((
                            Node::Look {
                                ahead: false,
                                neg,
                                node: Box::new(n),
                            },
                            false,
                        ))
                    } else {
                        let name = self.group_name()?;
                        // The same name is allowed when the groups can never both take part.
                        let apart = |other: &Vec<(u32, u32)>, here: &Vec<(u32, u32)>| {
                            here.iter()
                                .any(|(d, alt)| other.iter().any(|(od, oalt)| od == d && oalt != alt))
                        };
                        let here = self.open.clone();
                        // The groups of this name before this one.
                        let same = self.by_name.get(&name).map_or(&[][..], Vec::as_slice);
                        self.meter.step(1 + (same.len() * (1 + here.len())) as u64)?;
                        self.meter
                            .hold(4 * (name.len() as u64 + 8 * here.len() as u64 + NODE_BYTES))?;
                        for &i in same {
                            self.meter.step((self.name_paths[i].len() * here.len()) as u64 >> 2)?;
                            if !apart(&self.name_paths[i], &here) {
                                return syntax("duplicate capture group name");
                            }
                        }
                        self.by_name.entry(name.clone()).or_default().push(self.names.len());
                        self.ncap += 1;
                        let idx = self.ncap;
                        self.names.push((name, idx));
                        self.name_paths.push(here);
                        let n = self.disjunction()?;
                        self.close()?;
                        Ok((Node::Group(idx, Box::new(n)), true))
                    }
                }
                'i' | 'm' | 's' | '-' => {
                    self.i -= 1;
                    self.modifier_group()
                }
                _ => syntax("invalid group"),
            }
        } else {
            self.ncap += 1;
            let idx = self.ncap;
            let n = self.disjunction()?;
            self.close()?;
            Ok((Node::Group(idx, Box::new(n)), true))
        }
    }

    /// `(?` has been read and the cursor is on the flags: `ims`, then optionally `-` and the flags
    /// to remove, then `:`. A flag may not repeat, appear on both sides, and `(?-:` is empty.
    fn modifier_group(&mut self) -> R<(Node, bool)> {
        const I: u8 = 1;
        const M: u8 = 2;
        const S: u8 = 4;
        let (mut add, mut rem, mut dash) = (0u8, 0u8, false);
        loop {
            let Some(c) = self.next() else {
                return syntax("invalid group");
            };
            let bit = match char::from_u32(c).unwrap_or('\0') {
                ':' => break,
                '-' if !dash => {
                    dash = true;
                    continue;
                }
                'i' => I,
                'm' => M,
                's' => S,
                _ => return syntax("invalid regular expression modifiers"),
            };
            let side = if dash { &mut rem } else { &mut add };
            if *side & bit != 0 {
                return syntax("repeated regular expression modifier");
            }
            *side |= bit;
        }
        if add & rem != 0 {
            return syntax("a regular expression modifier is both added and removed");
        }
        if dash && add == 0 && rem == 0 {
            return syntax("empty regular expression modifiers");
        }
        let apply = |on: bool, bit: u8| (on || add & bit != 0) && rem & bit == 0;
        let inside = Mods {
            ic: apply(self.mods.ic, I),
            multi: apply(self.mods.multi, M),
            dotall: apply(self.mods.dotall, S),
        };
        let outside = std::mem::replace(&mut self.mods, inside);
        let body = self.disjunction();
        self.mods = outside;
        let n = body?;
        self.close()?;
        Ok((Node::Modify(inside, Box::new(n)), true))
    }

    fn close(&mut self) -> R<()> {
        if self.eat(')') {
            Ok(())
        } else {
            syntax("unterminated group")
        }
    }

    /// `name>` after `(?<` or `\k<`.
    fn group_name(&mut self) -> R<String> {
        let mut name = String::new();
        loop {
            let Some(mut c) = self.next() else {
                return syntax("invalid capture group name");
            };
            if c == '>' as u32 {
                break;
            }
            if c == '\\' as u32 {
                if !self.eat('u') {
                    return syntax("invalid capture group name");
                }
                c = self.unicode_escape_always()?;
            } else if (0xD800..0xDC00).contains(&c) {
                // A surrogate pair written as two units in a non-Unicode pattern.
                if let Some(t) = self.peek() {
                    if (0xDC00..0xE000).contains(&t) {
                        self.i += 1;
                        c = 0x10000 + ((c - 0xD800) << 10) + (t - 0xDC00);
                    }
                }
            }
            let Some(ch) = char::from_u32(c) else {
                return syntax("invalid capture group name");
            };
            let ok = if name.is_empty() {
                ch == '$' || ch == '_' || crate::unicode::is_id_start(c)
            } else {
                ch == '$' || ch == '_' || crate::unicode::is_id_continue(c) || ch == '\u{200C}' || ch == '\u{200D}'
            };
            if !ok {
                return syntax("invalid capture group name");
            }
            name.push(ch);
        }
        if name.is_empty() {
            return syntax("invalid capture group name");
        }
        Ok(name)
    }

    // ---- escapes ---------------------------------------------------------------

    /// After a `\` outside a class.
    fn atom_escape(&mut self) -> R<(Node, bool)> {
        let Some(c) = self.next() else {
            return syntax("\\ at end of pattern");
        };
        let ch = char::from_u32(c).unwrap_or('\0');
        Ok(match ch {
            'b' => (Node::WordBoundary(false), false),
            'B' => (Node::WordBoundary(true), false),
            'd' | 'D' | 's' | 'S' | 'w' | 'W' | 'p' | 'P' if self.v => {
                let v = self.class_escape_v(ch)?;
                (Self::vset_node(v), true)
            }
            'd' => (self.class_node(charset::digit_set(), false), true),
            'D' => (self.class_node(charset::digit_set(), true), true),
            's' => (self.class_node(charset::space_set(), false), true),
            'S' => (self.class_node(charset::space_set(), true), true),
            'w' => (self.class_node(charset::word_set(self.fold_word()), false), true),
            'W' => (self.class_node(charset::word_set(self.fold_word()), true), true),
            '1'..='9' => {
                let save = self.i;
                self.i -= 1;
                let mut n: u32 = 0;
                while let Some(d) = self.peek() {
                    if !(0x30..=0x39).contains(&d) {
                        break;
                    }
                    self.i += 1;
                    n = n.saturating_mul(10).saturating_add(d - 0x30);
                }
                if n <= self.total {
                    (Node::BackRef(n), true)
                } else if self.unicode {
                    return syntax("invalid escape");
                } else {
                    // Annex B: not a group, so an octal escape or just the digit.
                    self.i = save;
                    if ch == '8' || ch == '9' {
                        (Node::Char(c), true)
                    } else {
                        (Node::Char(self.legacy_octal(c - 0x30)), true)
                    }
                }
            }
            '0' => {
                if matches!(self.peek(), Some(0x30..=0x39)) {
                    if self.unicode {
                        return syntax("invalid decimal escape");
                    }
                    (Node::Char(self.legacy_octal(0)), true)
                } else {
                    (Node::Char(0), true)
                }
            }
            'k' => {
                if self.unicode || self.named {
                    if !self.eat('<') {
                        return syntax("invalid named reference");
                    }
                    let name = self.group_name()?;
                    (Node::NamedBackRef(name), true)
                } else {
                    (Node::Char(c), true)
                }
            }
            'p' | 'P' if self.unicode => {
                let set = self.property(ch == 'P')?;
                (Node::Class(ClassData { set, neg: false }), true)
            }
            _ => {
                self.i -= 1;
                let c = self.char_escape(false)?;
                (Node::Char(c), true)
            }
        })
    }

    fn class_node(&self, set: Set, complement: bool) -> Node {
        let max = if self.unicode { MAX_CP } else { MAX_UNIT };
        let set = if complement { set.complement(max) } else { set };
        Node::Class(ClassData { set, neg: false })
    }

    fn legacy_octal(&mut self, first: u32) -> u32 {
        let mut v = first;
        if let Some(c) = self.peek() {
            if (0x30..=0x37).contains(&c) {
                self.i += 1;
                v = v * 8 + (c - 0x30);
                if first <= 3 {
                    if let Some(c2) = self.peek() {
                        if (0x30..=0x37).contains(&c2) {
                            self.i += 1;
                            v = v * 8 + (c2 - 0x30);
                        }
                    }
                }
            }
        }
        v
    }

    fn hex(&mut self, n: usize) -> Option<u32> {
        let mut v = 0u32;
        for k in 0..n {
            let d = char::from_u32(self.peek_at(k)?)?.to_digit(16)?;
            v = v * 16 + d;
        }
        self.i += n;
        Some(v)
    }

    /// After `\u`, in a context where the escape has to be valid: four hex digits, a braced code
    /// point, or a surrogate pair.
    fn unicode_escape_always(&mut self) -> R<u32> {
        if self.eat('{') {
            let mut v: u32 = 0;
            let mut any = false;
            loop {
                let Some(c) = self.next() else {
                    return syntax("invalid Unicode escape");
                };
                if c == '}' as u32 {
                    break;
                }
                let Some(d) = char::from_u32(c).and_then(|c| c.to_digit(16)) else {
                    return syntax("invalid Unicode escape");
                };
                v = v.saturating_mul(16).saturating_add(d);
                any = true;
                if v > MAX_CP {
                    return syntax("invalid Unicode escape");
                }
            }
            if !any {
                return syntax("invalid Unicode escape");
            }
            return Ok(v);
        }
        let Some(lead) = self.hex(4) else {
            return syntax("invalid Unicode escape");
        };
        if (0xD800..0xDC00).contains(&lead) && self.peek() == Some('\\' as u32) && self.peek_at(1) == Some('u' as u32) {
            let save = self.i;
            self.i += 2;
            if let Some(trail) = self.hex(4) {
                if (0xDC00..0xE000).contains(&trail) {
                    return Ok(0x10000 + ((lead - 0xD800) << 10) + (trail - 0xDC00));
                }
            }
            self.i = save;
        }
        Ok(lead)
    }

    /// The character after a `\` that is not a class escape or a backreference; the cursor is on
    /// the character after the backslash.
    fn char_escape(&mut self, in_class: bool) -> R<u32> {
        let c = self.next().expect("a character after a backslash");
        let ch = char::from_u32(c).unwrap_or('\0');
        Ok(match ch {
            'f' => 0x0C,
            'n' => 0x0A,
            'r' => 0x0D,
            't' => 0x09,
            'v' => 0x0B,
            'c' => {
                match self.peek().and_then(char::from_u32) {
                    Some(l) if l.is_ascii_alphabetic() => {
                        self.i += 1;
                        (l as u32) & 31
                    }
                    Some(l) if in_class && !self.unicode && (l.is_ascii_digit() || l == '_') => {
                        self.i += 1;
                        (l as u32) & 31
                    }
                    _ => {
                        if self.unicode {
                            return syntax("invalid unicode escape");
                        }
                        // Annex B: the backslash is a literal, and the `c` is read again.
                        self.i -= 1;
                        '\\' as u32
                    }
                }
            }
            'x' => match self.hex(2) {
                Some(v) => v,
                None if self.unicode => return syntax("invalid escape"),
                None => c,
            },
            'u' => {
                if self.unicode {
                    self.unicode_escape_always()?
                } else {
                    match self.hex(4) {
                        Some(v) => v,
                        None => c,
                    }
                }
            }
            '0' if !matches!(self.peek(), Some(0x30..=0x39)) => 0,
            _ => {
                if self.unicode {
                    let ok = matches!(
                        ch,
                        '^' | '$' | '\\' | '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '/'
                    ) || (in_class && ch == '-');
                    if !ok {
                        return syntax("invalid escape");
                    }
                }
                c
            }
        })
    }

    /// After `\p` or `\P`: `{Name}` or `{Name=Value}`, as (name, value).
    fn property_name(&mut self) -> R<(String, Option<String>)> {
        if !self.eat('{') {
            return syntax("invalid property name");
        }
        let mut name = String::new();
        let mut value: Option<String> = None;
        loop {
            let Some(c) = self.next() else {
                return syntax("invalid property name");
            };
            let Some(ch) = char::from_u32(c) else {
                return syntax("invalid property name");
            };
            match ch {
                '}' => break,
                '=' if value.is_none() && !name.is_empty() => value = Some(String::new()),
                c if c.is_ascii_alphanumeric() || c == '_' => match &mut value {
                    Some(v) => v.push(c),
                    None => name.push(c),
                },
                _ => return syntax("invalid property name"),
            }
        }
        if name.is_empty() || value.as_deref() == Some("") {
            return syntax("invalid property name");
        }
        Ok((name, value))
    }

    /// After `\p` or `\P` without the `v` flag.
    fn property(&mut self, negate: bool) -> R<Set> {
        self.meter.step(PROPERTY_FUEL)?;
        self.meter.check_real(TABLE_BYTES)?;
        let (name, value) = self.property_name()?;
        match charset::property_set(&name, value.as_deref()) {
            Some(s) => Ok(if negate { s.complement(MAX_CP) } else { s }),
            None => syntax("invalid property name"),
        }
    }

    // ---- classes ---------------------------------------------------------------

    /// After a `[`.
    fn class(&mut self) -> R<Node> {
        let neg = self.eat('^');
        let mut set = Set::new();
        loop {
            match self.peek() {
                None => return syntax("unterminated character class"),
                Some(c) if c == ']' as u32 => {
                    self.i += 1;
                    break;
                }
                _ => {}
            }
            self.pay_set(1)?;
            let a = self.class_atom()?;
            if let Atom::Set(s) = &a {
                self.pay_set(s.len_ranges())?;
            }
            if self.peek() == Some('-' as u32) && self.peek_at(1).is_some_and(|c| c != ']' as u32) {
                self.i += 1;
                let b = self.class_atom()?;
                if let Atom::Set(s) = &b {
                    self.pay_set(s.len_ranges())?;
                }
                match (a, b) {
                    (Atom::Char(x), Atom::Char(y)) => {
                        if x > y {
                            return syntax("range out of order in character class");
                        }
                        set.push(x, y);
                    }
                    (a, b) => {
                        if self.unicode {
                            return syntax("invalid character class");
                        }
                        for atom in [a, Atom::Char('-' as u32), b] {
                            match atom {
                                Atom::Char(c) => set.push(c, c),
                                Atom::Set(s) => set.push_set(&s),
                            }
                        }
                    }
                }
            } else {
                match a {
                    Atom::Char(c) => set.push(c, c),
                    Atom::Set(s) => set.push_set(&s),
                }
            }
        }
        set.normalize();
        Ok(Node::Class(ClassData { set, neg }))
    }

    fn class_atom(&mut self) -> R<Atom> {
        let c = self.next().expect("a character in a class");
        if c != '\\' as u32 {
            return Ok(Atom::Char(c));
        }
        let Some(e) = self.next() else {
            return syntax("\\ at end of pattern");
        };
        let ch = char::from_u32(e).unwrap_or('\0');
        let max = if self.unicode { MAX_CP } else { MAX_UNIT };
        Ok(match ch {
            'd' => Atom::Set(charset::digit_set()),
            'D' => Atom::Set(charset::digit_set().complement(max)),
            's' => Atom::Set(charset::space_set()),
            'S' => Atom::Set(charset::space_set().complement(max)),
            'w' => Atom::Set(charset::word_set(self.fold_word())),
            'W' => Atom::Set(charset::word_set(self.fold_word()).complement(max)),
            'b' => Atom::Char(8),
            '-' if self.unicode => Atom::Char('-' as u32),
            'p' | 'P' if self.unicode => Atom::Set(self.property(ch == 'P')?),
            '0'..='9' => {
                if ch == '0' && !matches!(self.peek(), Some(0x30..=0x39)) {
                    Atom::Char(0)
                } else if self.unicode {
                    return syntax("invalid class escape");
                } else if ch == '8' || ch == '9' {
                    Atom::Char(e)
                } else {
                    Atom::Char(self.legacy_octal(e - 0x30))
                }
            }
            _ => {
                self.i -= 1;
                Atom::Char(self.char_escape(true)?)
            }
        })
    }

    // ---- classes of the `v` flag --------------------------------------------------------------

    /// A set (or a class holding strings) as a node.
    fn vset_node(v: VSet) -> Node {
        if v.strings.is_empty() {
            Node::Class(ClassData { set: v.set, neg: false })
        } else {
            Node::Strings(v.set, v.strings)
        }
    }

    /// `MaybeSimpleCaseFolding` of a set: folded when the pattern ignores case.
    fn vfold(&self, set: Set) -> Set {
        if self.mods.ic {
            set.fold()
        } else {
            set
        }
    }

    /// `CharacterComplement`: everything the set leaves out, among the folded characters when the
    /// pattern ignores case.
    fn vcomplement(&self, set: &Set) -> Set {
        if self.mods.ic {
            charset::folded_universe().subtract(set)
        } else {
            set.complement(MAX_CP)
        }
    }

    fn vfold_char(&self, c: u32) -> u32 {
        if self.mods.ic {
            crate::unicode::simple_fold(c)
        } else {
            c
        }
    }

    /// `\d \D \s \S \w \W \p{..} \P{..}` in a `v`-flag pattern; `ch` is the letter after the backslash.
    fn class_escape_v(&mut self, ch: char) -> R<VSet> {
        // Folding a set or taking its complement goes over the folding table.
        self.meter.step(if self.mods.ic { FOLD_FUEL } else { 0 })?;
        let base = |s: Set| s;
        let set = match ch {
            'd' => base(charset::digit_set()),
            'D' => self.vcomplement(&charset::digit_set()),
            's' => base(charset::space_set()),
            'S' => self.vcomplement(&charset::space_set()),
            'w' => self.vfold(charset::word_set(self.fold_word())),
            'W' => {
                let w = self.vfold(charset::word_set(self.fold_word()));
                self.vcomplement(&w)
            }
            _ => return self.property_v(ch == 'P'),
        };
        Ok(VSet::of_set(set))
    }

    /// After `\p` or `\P` with the `v` flag, which also names the properties of strings.
    fn property_v(&mut self, negate: bool) -> R<VSet> {
        self.meter.step(PROPERTY_FUEL)?;
        self.meter.check_real(TABLE_BYTES)?;
        let (name, value) = self.property_name()?;
        if value.is_none() && crate::unicode::is_string_property(&name) {
            if negate {
                return syntax("a property of strings cannot be negated");
            }
            self.meter.check_real(EMOJI_BYTES)?;
            let mut list = crate::unicode::string_property(&name).expect("a known property of strings");
            if self.mods.ic {
                for q in &mut list {
                    for c in q.iter_mut() {
                        *c = crate::unicode::simple_fold(*c);
                    }
                }
            }
            return Ok(VSet::of_strings(list, true));
        }
        let Some(set) = charset::property_set(&name, value.as_deref()) else {
            return syntax("invalid property name");
        };
        self.meter.step(if self.mods.ic { 2 * FOLD_FUEL } else { 0 })?;
        let set = self.vfold(set);
        Ok(VSet::of_set(if negate { self.vcomplement(&set) } else { set }))
    }

    /// After a `[` of a `v`-flag pattern: the class through its `]`.
    fn class_v(&mut self) -> R<VSet> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return syntax("character classes nested too deeply");
        }
        self.meter.enter(stack::PATTERN_GROUP)?;
        let neg = self.eat('^');
        let v = self.class_contents_v()?;
        self.meter.leave(stack::PATTERN_GROUP);
        self.meter.step(if neg && self.mods.ic { FOLD_FUEL } else { 0 })?;
        self.depth -= 1;
        if !neg {
            return Ok(v);
        }
        if v.mcs {
            return syntax("a negated class cannot contain strings");
        }
        Ok(VSet::of_set(self.vcomplement(&v.set)))
    }

    /// The text of a class through its `]`: a union, an intersection or a subtraction.
    fn class_contents_v(&mut self) -> R<VSet> {
        if self.eat(']') {
            return Ok(VSet::default());
        }
        let (first, is_range) = self.class_item_v()?;
        let double = |p: &P, c: char| p.peek() == Some(c as u32) && p.peek_at(1) == Some(c as u32);
        if !is_range && (double(self, '&') || double(self, '-')) {
            let op = if double(self, '&') { '&' } else { '-' };
            let mut acc = first;
            while double(self, op) {
                self.i += 2;
                if op == '&' && self.peek() == Some('&' as u32) {
                    return syntax("invalid class intersection");
                }
                let next = self.class_operand_v()?;
                let next = self.operand_set(next);
                self.pay_vset(&next)?;
                self.merge(&acc, &next)?;
                acc = if op == '&' {
                    acc.intersect(next)
                } else {
                    acc.subtract(next)
                };
            }
            if !self.eat(']') {
                return syntax("invalid character class");
            }
            return Ok(acc);
        }
        let mut acc = first;
        loop {
            match self.peek() {
                None => return syntax("unterminated character class"),
                Some(c) if c == ']' as u32 => {
                    self.i += 1;
                    return Ok(acc);
                }
                _ => {}
            }
            let (item, _) = self.class_item_v()?;
            self.pay_vset(&item)?;
            self.merge(&acc, &item)?;
            acc = acc.union(item);
        }
    }

    /// One member of a class union: an operand, or a range `a-z`. Also whether it was a range.
    fn class_item_v(&mut self) -> R<(VSet, bool)> {
        let op = self.class_operand_v()?;
        if let Operand::Char(lo) = op {
            if self.peek() == Some('-' as u32) && self.peek_at(1) != Some('-' as u32) {
                self.i += 1;
                let Operand::Char(hi) = self.class_operand_v()? else {
                    return syntax("invalid character class range");
                };
                if lo > hi {
                    return syntax("range out of order in character class");
                }
                self.meter.step(if self.mods.ic { FOLD_FUEL } else { 0 })?;
                return Ok((VSet::of_set(self.vfold(Set::from_ranges(&[(lo, hi)]))), true));
            }
        }
        Ok((self.operand_set(op), false))
    }

    fn operand_set(&self, op: Operand) -> VSet {
        match op {
            Operand::Char(c) => {
                let c = self.vfold_char(c);
                VSet::of_set(Set::from_ranges(&[(c, c)]))
            }
            Operand::Set(v) => v,
        }
    }

    /// A class operand: a nested class, `\q{..}`, a class escape, or one character.
    fn class_operand_v(&mut self) -> R<Operand> {
        match self.peek() {
            None => return syntax("unterminated character class"),
            Some(c) if c == '[' as u32 => {
                self.i += 1;
                return Ok(Operand::Set(self.class_v()?));
            }
            Some(c) if c == '\\' as u32 => {
                if let Some(e) = self.peek_at(1).and_then(char::from_u32) {
                    match e {
                        'd' | 'D' | 's' | 'S' | 'w' | 'W' | 'p' | 'P' => {
                            self.i += 2;
                            return Ok(Operand::Set(self.class_escape_v(e)?));
                        }
                        'q' => {
                            self.i += 2;
                            return Ok(Operand::Set(self.class_strings()?));
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        Ok(Operand::Char(self.class_set_character()?))
    }

    /// After `\q`: `{abc|d|}`, the strings it lists.
    fn class_strings(&mut self) -> R<VSet> {
        if !self.eat('{') {
            return syntax("invalid escape");
        }
        let mut list: Vec<Vec<u32>> = vec![Vec::new()];
        let mut mcs = false;
        loop {
            match self.peek() {
                None => return syntax("unterminated class string disjunction"),
                Some(c) if c == '}' as u32 => {
                    self.i += 1;
                    break;
                }
                Some(c) if c == '|' as u32 => {
                    self.i += 1;
                    self.meter.step(1)?;
                    self.meter.push(&mut list, Vec::new(), 24)?;
                }
                _ => {
                    let c = self.class_set_character()?;
                    let c = self.vfold_char(c);
                    self.meter.step(1)?;
                    self.meter.hold(16)?;
                    list.last_mut().expect("a string").push(c);
                }
            }
        }
        for q in &list {
            mcs |= q.len() != 1;
        }
        Ok(VSet::of_strings(list, mcs))
    }

    /// `ClassSetCharacter`: a character that is not a syntax character (and does not start a
    /// reserved doubled punctuator), or an escape that stands for one.
    fn class_set_character(&mut self) -> R<u32> {
        let Some(c) = self.next() else {
            return syntax("unterminated character class");
        };
        let ch = char::from_u32(c).unwrap_or('\0');
        if c != '\\' as u32 {
            if "()[]{}/-|".contains(ch) {
                return syntax("invalid character in a character class");
            }
            if "&!#$%*+,.:;<=>?@^`~".contains(ch) && self.peek() == Some(c) {
                return syntax("invalid doubled punctuator in a character class");
            }
            return Ok(c);
        }
        let Some(e) = self.peek() else {
            return syntax("\\ at end of pattern");
        };
        let ech = char::from_u32(e).unwrap_or('\0');
        if "&-!#%,:;<=>@`~".contains(ech) {
            self.i += 1;
            return Ok(e);
        }
        if ech == 'b' {
            self.i += 1;
            return Ok(8);
        }
        self.char_escape(true)
    }
}
