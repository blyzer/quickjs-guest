//! The pattern grammar of ES2023, with the web-compatibility syntax of Annex B (the forgiving
//! parse a pattern without the `u` flag gets): to a tree of [`Node`]s.

use super::charset::{self, Set, MAX_CP, MAX_UNIT};
use super::{Error, Flags};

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

struct P {
    s: Vec<u32>,
    i: usize,
    unicode: bool,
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
    /// The disjunctions open at the cursor: its number and the alternative being read.
    open: Vec<(u32, u32)>,
    disjunctions: u32,
    depth: u32,
}

pub fn parse(src: &[u16], flags: Flags) -> R<Parsed> {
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
        open: Vec::new(),
        disjunctions: 0,
        depth: 0,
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

    // ---- structure -------------------------------------------------------------

    fn disjunction(&mut self) -> R<Node> {
        self.disjunctions += 1;
        self.open.push((self.disjunctions, 0));
        let mut alts = vec![self.alternative()?];
        while self.eat('|') {
            self.open.last_mut().expect("this disjunction").1 += 1;
            alts.push(self.alternative()?);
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
            terms.push(self.term()?);
        }
        Ok(match terms.len() {
            0 => Node::Empty,
            1 => terms.pop().expect("one"),
            _ => Node::Seq(terms),
        })
    }

    fn term(&mut self) -> R<Node> {
        let caps_before = self.ncap;
        let c = self.next().expect("a term starts at a character");
        // Whether a quantifier may follow, and the atom.
        let (atom, quantifiable) = match char::from_u32(c).unwrap_or('\u{FFFD}') {
            '^' => (Node::Bol, false),
            '$' => (Node::Eol, false),
            '(' => self.group()?,
            '.' => (Node::Dot, true),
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
        let out = self.group_body();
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
                        for (i, (n, _)) in self.names.iter().enumerate() {
                            if *n == name && !apart(&self.name_paths[i], &here) {
                                return syntax("duplicate capture group name");
                            }
                        }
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

    /// After `\p` or `\P`: `{Name}` or `{Name=Value}`.
    fn property(&mut self, negate: bool) -> R<Set> {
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
            let a = self.class_atom()?;
            if self.peek() == Some('-' as u32) && self.peek_at(1).is_some_and(|c| c != ']' as u32) {
                self.i += 1;
                let b = self.class_atom()?;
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
}
