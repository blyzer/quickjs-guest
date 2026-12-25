//! Tokens. A pull lexer: the parser asks for the next token, and re-lexes a `/`
//! as a regular expression when the grammar says an expression may start there.

use super::{ErrKind, ParseError};
use crate::budget::{Meter, Trap};
use crate::num::digits_fuel;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    /// An identifier or keyword. `escaped` is true when it was written with a
    /// `\u` escape (an escaped keyword is not a keyword).
    Name {
        name: String,
        escaped: bool,
    },
    Num {
        value: f64,
        legacy_octal: bool,
    },
    BigInt(String),
    Str {
        value: Vec<u16>,
        octal: bool,
    },
    Regex {
        pattern: String,
        flags: String,
    },
    Punct(&'static str),
    Template,
    Eof,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub nl_before: bool,
    pub start: usize,
    pub end: usize,
}

/// The punctuators that start with `c`, longest first.
fn puncts(c: char) -> &'static [&'static str] {
    match c {
        '{' => &["{"],
        '}' => &["}"],
        '(' => &["("],
        ')' => &[")"],
        '[' => &["["],
        ']' => &["]"],
        ';' => &[";"],
        ',' => &[","],
        ':' => &[":"],
        '~' => &["~"],
        '@' => &["@"],
        '#' => &["#"],
        '.' => &["...", "."],
        '=' => &["===", "=>", "==", "="],
        '!' => &["!==", "!=", "!"],
        '<' => &["<<=", "<=", "<<", "<"],
        '>' => &[">>>=", ">>>", ">>=", ">=", ">>", ">"],
        '&' => &["&&=", "&&", "&=", "&"],
        '|' => &["||=", "||", "|=", "|"],
        '?' => &["??=", "??", "?.", "?"],
        '*' => &["**=", "**", "*=", "*"],
        '+' => &["++", "+=", "+"],
        '-' => &["--", "-=", "-"],
        '/' => &["/=", "/"],
        '%' => &["%=", "%"],
        '^' => &["^=", "^"],
        _ => &[],
    }
}

/// Fuel for reading one token, and for every 4 characters read, spaces and comments included.
const TOKEN_FUEL: u64 = 5;
const CHAR_FUEL_SHIFT: u32 = 2;
/// A token longer than this is paid for in blocks of this many characters while it is read.
const BLOCK: usize = 1024;
/// While a token is read, its text exists several times over: in the buffer that grows, in the token,
/// in the copy the parser takes and in the tree. Bytes counted for each byte of a block.
const TEXT_COPIES: u64 = 6;

pub fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// ECMAScript `WhiteSpace`: tab, VT, FF, SP, ZWNBSP and any code point whose General_Category is `Zs`
/// (which includes NBSP). It is not Unicode's `White_Space` property, which also holds U+0085 and the
/// line terminators.
fn is_whitespace(c: char) -> bool {
    matches!(c, '\t' | '\u{b}' | '\u{c}' | ' ' | '\u{feff}')
        || (c as u32 > 0x7f && crate::unicode::category_name(c as u32) == "Zs")
}

/// `$`, `_`, or a code point with the Unicode `ID_Start` property (from the pinned tables).
pub fn id_start(c: char) -> bool {
    c == '$' || c == '_' || c.is_ascii_alphabetic() || (c as u32 > 0x7f && crate::unicode::is_id_start(c as u32))
}

/// `$`, ZWNJ, ZWJ, or a code point with the Unicode `ID_Continue` property.
pub fn id_part(c: char) -> bool {
    c == '$'
        || c == '\u{200c}'
        || c == '\u{200d}'
        || c.is_ascii_alphanumeric()
        || c == '_'
        || (c as u32 > 0x7f && crate::unicode::is_id_continue(c as u32))
}

/// One piece of a template literal: see `Lexer::template_chunk`.
pub struct TemplateChunk {
    pub cooked: Option<Vec<u16>>,
    /// The text as written, for the `raw` strings of a tagged template.
    pub raw: Vec<u16>,
    pub tail: bool,
}

pub struct Lexer {
    chars: Rc<Vec<char>>,
    /// Shared by every copy, so text a look-ahead reads is paid for too.
    meter: Meter,
    pub pos: usize,
    emitted: bool,
    /// The characters before this one are paid for.
    paid: usize,
    /// Bytes counted for the text of the token read last (only a long one's).
    text_held: u64,
    /// The text is a module, where `<!--` and `-->` do not start comments.
    pub module: bool,
}

/// A look-ahead copy: it holds nothing yet, and gives back what it comes to hold.
impl Clone for Lexer {
    fn clone(&self) -> Lexer {
        Lexer {
            chars: self.chars.clone(),
            meter: self.meter.clone(),
            pos: self.pos,
            emitted: self.emitted,
            paid: self.pos,
            text_held: 0,
            module: self.module,
        }
    }
}

impl Drop for Lexer {
    fn drop(&mut self) {
        self.meter.free(self.text_held);
    }
}

type R<T> = Result<T, ParseError>;

fn syntax(msg: impl Into<String>, pos: usize) -> ParseError {
    ParseError {
        kind: ErrKind::Syntax,
        msg: msg.into(),
        pos,
    }
}

/// The error for a meter that stopped.
pub fn stopped(t: Trap, pos: usize) -> ParseError {
    ParseError {
        kind: ErrKind::Stopped(t),
        msg: t.name().into(),
        pos,
    }
}

impl From<Trap> for ParseError {
    fn from(t: Trap) -> ParseError {
        stopped(t, 0)
    }
}

impl Lexer {
    pub fn new(chars: Rc<Vec<char>>, meter: Meter) -> Lexer {
        Lexer {
            chars,
            meter,
            pos: 0,
            emitted: false,
            paid: 0,
            text_held: 0,
            module: false,
        }
    }

    fn at(&self, i: usize) -> Option<char> {
        self.chars.get(i).copied()
    }

    fn starts(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(k, c)| self.at(self.pos + k) == Some(c))
    }

    /// Start reading at `from`: the text of the token before is not needed any more.
    fn begin(&mut self, from: usize) {
        self.pos = from;
        self.paid = from;
        self.meter.free(self.text_held);
        self.text_held = 0;
    }

    /// Pay for the characters read since the last time.
    fn pay(&mut self, extra: u64) -> R<()> {
        let n = self.pos.saturating_sub(self.paid) as u64;
        self.paid = self.pos;
        Ok(self.meter.step(extra + (n >> CHAR_FUEL_SHIFT))?)
    }

    /// Called for every character of a run with no other limit: stops in the middle of a long one.
    #[inline]
    fn tick(&mut self) -> R<()> {
        if self.pos - self.paid >= BLOCK {
            self.pay(0)?;
        }
        Ok(())
    }

    /// `tick` inside a token that has made `bytes` bytes of text so far.
    #[inline]
    fn tick_text(&mut self, bytes: usize) -> R<()> {
        if self.pos - self.paid >= BLOCK {
            // Text is copied, not only read.
            self.pay(BLOCK as u64)?;
            let want = (bytes + 4 * BLOCK) as u64 * TEXT_COPIES;
            if want > self.text_held {
                self.meter.hold(want - self.text_held)?;
                self.text_held = want;
            }
        }
        Ok(())
    }

    /// Skip to the end of the line.
    fn skip_line(&mut self) -> R<()> {
        while self.at(self.pos).is_some_and(|c| !is_line_terminator(c)) {
            self.pos += 1;
            self.tick()?;
        }
        Ok(())
    }

    /// Skip whitespace and comments. Returns whether a line terminator was seen.
    fn trivia(&mut self) -> R<bool> {
        let mut nl = false;
        if self.pos == 0 && self.starts("#!") {
            self.skip_line()?;
        }
        loop {
            self.tick()?;
            let Some(c) = self.at(self.pos) else { return Ok(nl) };
            if is_line_terminator(c) {
                nl = true;
                self.pos += 1;
            } else if is_whitespace(c) {
                self.pos += 1;
            } else if c == '/' && self.at(self.pos + 1) == Some('*') {
                let begin = self.pos;
                self.pos += 2;
                loop {
                    self.tick()?;
                    match self.at(self.pos) {
                        None => return Err(syntax("unterminated comment", begin)),
                        Some('*') if self.at(self.pos + 1) == Some('/') => {
                            self.pos += 2;
                            break;
                        }
                        Some(c) => {
                            if is_line_terminator(c) {
                                nl = true;
                            }
                            self.pos += 1;
                        }
                    }
                }
            } else if match c {
                '/' => self.starts("//"),
                '<' => !self.module && self.starts("<!--"),
                '-' => !self.module && self.starts("-->") && (nl || !self.emitted),
                _ => false,
            } {
                self.skip_line()?;
            } else {
                return Ok(nl);
            }
        }
    }

    pub fn next_token(&mut self) -> R<Token> {
        self.begin(self.pos);
        let nl = self.trivia()?;
        let start = self.pos;
        let tok = self.scan(start)?;
        self.pay(TOKEN_FUEL)?;
        self.emitted = true;
        Ok(Token {
            tok,
            nl_before: nl,
            start,
            end: self.pos,
        })
    }

    fn scan(&mut self, start: usize) -> R<Tok> {
        let Some(c) = self.at(self.pos) else {
            return Ok(Tok::Eof);
        };
        if c.is_ascii_digit() || (c == '.' && self.at(self.pos + 1).is_some_and(|d| d.is_ascii_digit())) {
            return self.number();
        }
        if c == '"' || c == '\'' {
            return self.string(c);
        }
        if c == '`' {
            return Ok(Tok::Template);
        }
        if id_start(c) || c == '\\' {
            let (name, escaped) = self.identifier()?;
            return Ok(Tok::Name { name, escaped });
        }
        for p in puncts(c) {
            if self.starts(p) {
                if *p == "?." && self.at(self.pos + 2).is_some_and(|d| d.is_ascii_digit()) {
                    continue;
                }
                self.pos += p.len();
                return Ok(Tok::Punct(p));
            }
        }
        Err(syntax(format!("unexpected character {c:?}"), start))
    }

    fn identifier(&mut self) -> R<(String, bool)> {
        let mut out = String::new();
        let mut escaped = false;
        let mut first = true;
        while let Some(c) = self.at(self.pos) {
            let ch = if c == '\\' {
                let at = self.pos;
                if self.at(self.pos + 1) != Some('u') {
                    return Err(syntax("bad escape in identifier", at));
                }
                self.pos += 2;
                escaped = true;
                let cp = self.unicode_escape_body(at)?;
                let ch = char::from_u32(cp).ok_or_else(|| syntax("bad identifier escape", at))?;
                if !(if first { id_start(ch) } else { id_part(ch) }) {
                    return Err(syntax("identifier escape is not an identifier character", at));
                }
                ch
            } else if if first { id_start(c) } else { id_part(c) } {
                self.pos += 1;
                c
            } else {
                break;
            };
            out.push(ch);
            first = false;
            self.tick_text(out.len())?;
        }
        Ok((out, escaped))
    }

    /// After `\u`: either `{hex+}` or four hex digits. Returns the code point.
    fn unicode_escape_body(&mut self, at: usize) -> R<u32> {
        if self.at(self.pos) == Some('{') {
            self.pos += 1;
            let mut v: u32 = 0;
            let mut n = 0;
            while let Some(c) = self.at(self.pos) {
                if c == '}' {
                    break;
                }
                let d = c.to_digit(16).ok_or_else(|| syntax("bad \\u{} escape", at))?;
                v = v.saturating_mul(16).saturating_add(d);
                if v > 0x10ffff {
                    return Err(syntax("code point out of range", at));
                }
                n += 1;
                self.pos += 1;
                self.tick()?;
            }
            if n == 0 || self.at(self.pos) != Some('}') {
                return Err(syntax("bad \\u{} escape", at));
            }
            self.pos += 1;
            Ok(v)
        } else {
            let mut v = 0u32;
            for _ in 0..4 {
                let d = self
                    .at(self.pos)
                    .and_then(|c| c.to_digit(16))
                    .ok_or_else(|| syntax("bad \\u escape", at))?;
                v = v * 16 + d;
                self.pos += 1;
            }
            Ok(v)
        }
    }

    fn digits(&mut self, radix: u32, at: usize) -> R<Vec<u32>> {
        let mut out = Vec::new();
        let mut last_sep = false;
        loop {
            self.tick_text(3 * out.len())?;
            match self.at(self.pos) {
                Some('_') => {
                    if out.is_empty() || last_sep {
                        return Err(syntax("misplaced numeric separator", at));
                    }
                    last_sep = true;
                    self.pos += 1;
                }
                Some(c) if c.is_digit(radix) => {
                    out.push(c.to_digit(radix).unwrap_or(0));
                    last_sep = false;
                    self.pos += 1;
                }
                _ => break,
            }
        }
        if last_sep {
            return Err(syntax("numeric separator at the end of a number", at));
        }
        Ok(out)
    }

    fn number(&mut self) -> R<Tok> {
        let at = self.pos;
        let c = self.at(self.pos).unwrap_or('0');
        let mut legacy = false;
        let tok;
        if c == '0' && matches!(self.at(self.pos + 1), Some('x' | 'X' | 'o' | 'O' | 'b' | 'B')) {
            let radix = match self.at(self.pos + 1) {
                Some('x' | 'X') => 16,
                Some('o' | 'O') => 8,
                _ => 2,
            };
            self.pos += 2;
            let ds = self.digits(radix, at)?;
            if ds.is_empty() {
                return Err(syntax("missing digits after the number prefix", at));
            }
            if self.at(self.pos) == Some('n') {
                self.pos += 1;
                let text: String = self.chars[at..self.pos - 1].iter().filter(|c| **c != '_').collect();
                self.after_number(at)?;
                return Ok(Tok::BigInt(text));
            }
            let mut v = 0f64;
            for d in ds {
                v = v * radix as f64 + d as f64;
            }
            tok = Tok::Num {
                value: v,
                legacy_octal: false,
            };
        } else if c == '0' && self.at(self.pos + 1).is_some_and(|d| d.is_ascii_digit()) {
            // 0123 (legacy octal) or 089 (decimal with a leading zero).
            legacy = true;
            let begin = self.pos;
            while self.at(self.pos).is_some_and(|d| d.is_ascii_digit()) {
                self.pos += 1;
                self.tick_text(self.pos - begin)?;
            }
            if self.at(self.pos) == Some('_') {
                return Err(syntax("numeric separator in a legacy octal literal", at));
            }
            let text: String = self.chars[begin..self.pos].iter().collect();
            if text.chars().all(|d| d <= '7') {
                let mut v = 0f64;
                for d in text.chars() {
                    v = v * 8.0 + d.to_digit(8).unwrap_or(0) as f64;
                }
                tok = Tok::Num {
                    value: v,
                    legacy_octal: true,
                };
            } else {
                // Decimal; may continue with a fraction or exponent.
                let mut s = text;
                if self.at(self.pos) == Some('.') {
                    s.push('.');
                    self.pos += 1;
                    while self.at(self.pos).is_some_and(|d| d.is_ascii_digit()) {
                        s.push(self.at(self.pos).unwrap_or('0'));
                        self.pos += 1;
                        self.tick_text(s.len())?;
                    }
                }
                self.exponent(&mut s, at)?;
                tok = Tok::Num {
                    value: self.decimal(&s, at)?,
                    legacy_octal: true,
                };
            }
        } else {
            if c == '0' && self.at(self.pos + 1) == Some('_') {
                return Err(syntax("numeric separator after a leading zero", at));
            }
            let mut s = String::new();
            let int = self.digits(10, at)?;
            for d in &int {
                s.push(char::from_digit(*d, 10).unwrap_or('0'));
            }
            if !int.is_empty() && self.at(self.pos) == Some('n') {
                self.pos += 1;
                self.after_number(at)?;
                return Ok(Tok::BigInt(s));
            }
            if self.at(self.pos) == Some('.') {
                self.pos += 1;
                s.push('.');
                if self.at(self.pos) == Some('_') {
                    return Err(syntax("misplaced numeric separator", at));
                }
                for d in self.digits(10, at)? {
                    s.push(char::from_digit(d, 10).unwrap_or('0'));
                }
            }
            self.exponent(&mut s, at)?;
            let s = if s.starts_with('.') { format!("0{s}") } else { s };
            tok = Tok::Num {
                value: self.decimal(&s, at)?,
                legacy_octal: false,
            };
        }
        let _ = legacy;
        self.after_number(at)?;
        Ok(tok)
    }

    /// The value of the decimal literal `s`. Its characters are paid for already.
    fn decimal(&self, s: &str, at: usize) -> R<f64> {
        let x = s.parse().map_err(|_| syntax("bad number", at))?;
        self.meter.step(digits_fuel(s.bytes().map(u16::from), x))?;
        Ok(x)
    }

    fn exponent(&mut self, s: &mut String, at: usize) -> R<()> {
        if matches!(self.at(self.pos), Some('e' | 'E')) {
            self.pos += 1;
            s.push('e');
            if let Some(sign @ ('+' | '-')) = self.at(self.pos) {
                s.push(sign);
                self.pos += 1;
            }
            let ds = self.digits(10, at)?;
            if ds.is_empty() {
                return Err(syntax("missing exponent digits", at));
            }
            for d in ds {
                s.push(char::from_digit(d, 10).unwrap_or('0'));
            }
        }
        Ok(())
    }

    /// A numeric literal must not run straight into an identifier or digit.
    fn after_number(&self, at: usize) -> R<()> {
        match self.at(self.pos) {
            Some(c) if id_start(c) || c.is_ascii_digit() || c == '\\' => {
                Err(syntax("identifier directly after a number", at))
            }
            _ => Ok(()),
        }
    }

    fn string(&mut self, quote: char) -> R<Tok> {
        let at = self.pos;
        self.pos += 1;
        let mut out: Vec<u16> = Vec::new();
        let mut octal = false;
        loop {
            let Some(c) = self.at(self.pos) else {
                return Err(syntax("unterminated string", at));
            };
            self.tick_text(2 * out.len())?;
            self.pos += 1;
            if c == quote {
                return Ok(Tok::Str { value: out, octal });
            }
            if c == '\n' || c == '\r' {
                return Err(syntax("line break in a string", at));
            }
            if c != '\\' {
                let mut buf = [0u16; 2];
                out.extend_from_slice(c.encode_utf16(&mut buf));
                continue;
            }
            let Some(e) = self.at(self.pos) else {
                return Err(syntax("unterminated string", at));
            };
            self.pos += 1;
            match e {
                'n' => out.push(10),
                't' => out.push(9),
                'r' => out.push(13),
                'b' => out.push(8),
                'f' => out.push(12),
                'v' => out.push(11),
                '\r' => {
                    if self.at(self.pos) == Some('\n') {
                        self.pos += 1;
                    }
                }
                '\n' | '\u{2028}' | '\u{2029}' => {}
                '0' if !self.at(self.pos).is_some_and(|d| d.is_ascii_digit()) => out.push(0),
                '0'..='7' => {
                    // Legacy octal escape: up to three digits, value <= 255.
                    octal = true;
                    let mut v = e.to_digit(8).unwrap_or(0);
                    let max = if e <= '3' { 2 } else { 1 };
                    for _ in 0..max {
                        match self.at(self.pos).and_then(|d| d.to_digit(8)) {
                            Some(d) => {
                                v = v * 8 + d;
                                self.pos += 1;
                            }
                            None => break,
                        }
                    }
                    out.push(v as u16);
                }
                '8' | '9' => {
                    octal = true;
                    out.push(e as u16);
                }
                'x' => {
                    let h1 = self.at(self.pos).and_then(|c| c.to_digit(16));
                    let h2 = self.at(self.pos + 1).and_then(|c| c.to_digit(16));
                    match (h1, h2) {
                        (Some(a), Some(b)) => {
                            out.push((a * 16 + b) as u16);
                            self.pos += 2;
                        }
                        _ => return Err(syntax("bad \\x escape", at)),
                    }
                }
                'u' => {
                    let cp = self.unicode_escape_body(at)?;
                    match char::from_u32(cp) {
                        Some(ch) => {
                            let mut buf = [0u16; 2];
                            out.extend_from_slice(ch.encode_utf16(&mut buf));
                        }
                        None => out.push(cp as u16),
                    }
                }
                other => {
                    let mut buf = [0u16; 2];
                    out.extend_from_slice(other.encode_utf16(&mut buf));
                }
            }
        }
    }

    /// Scan one piece of a template literal, starting just after the opening backtick or after the `}`
    /// that closes a substitution. Stops after the closing backtick (`tail`) or after `${`.
    /// `cooked` is `None` when the piece has an escape sequence that is not valid in an untagged
    /// template (a tagged template would see `undefined` there); `raw` is the source text with
    /// line breaks normalised to `\n`.
    pub fn template_chunk(&mut self, from: usize) -> R<TemplateChunk> {
        let at = from.saturating_sub(1);
        self.begin(from);
        let mut cooked: Vec<u16> = Vec::new();
        let mut raw: Vec<u16> = Vec::new();
        let mut valid = true;
        let push = |v: &mut Vec<u16>, c: char| {
            let mut buf = [0u16; 2];
            v.extend_from_slice(c.encode_utf16(&mut buf));
        };
        loop {
            let Some(c) = self.at(self.pos) else {
                return Err(syntax("unterminated template literal", at));
            };
            self.tick_text(2 * (cooked.len() + raw.len()))?;
            self.pos += 1;
            match c {
                '`' => {
                    self.pay(TOKEN_FUEL)?;
                    return Ok(TemplateChunk {
                        cooked: valid.then_some(cooked),
                        raw,
                        tail: true,
                    });
                }
                '$' if self.at(self.pos) == Some('{') => {
                    self.pos += 1;
                    self.pay(TOKEN_FUEL)?;
                    return Ok(TemplateChunk {
                        cooked: valid.then_some(cooked),
                        raw,
                        tail: false,
                    });
                }
                '\r' => {
                    if self.at(self.pos) == Some('\n') {
                        self.pos += 1;
                    }
                    cooked.push(10);
                    raw.push(10);
                }
                '\\' => {
                    let esc_start = self.pos;
                    let Some(e) = self.at(self.pos) else {
                        return Err(syntax("unterminated template literal", at));
                    };
                    self.pos += 1;
                    raw.push(b'\\' as u16);
                    match e {
                        'n' => cooked.push(10),
                        't' => cooked.push(9),
                        'r' => cooked.push(13),
                        'b' => cooked.push(8),
                        'f' => cooked.push(12),
                        'v' => cooked.push(11),
                        '\r' => {
                            if self.at(self.pos) == Some('\n') {
                                self.pos += 1;
                            }
                        }
                        '\n' | '\u{2028}' | '\u{2029}' => {}
                        '0' if !self.at(self.pos).is_some_and(|d| d.is_ascii_digit()) => cooked.push(0),
                        // Octal escapes and `\8`, `\9` are not allowed in templates.
                        '0'..='9' => valid = false,
                        'x' => {
                            let h1 = self.at(self.pos).and_then(|c| c.to_digit(16));
                            let h2 = self.at(self.pos + 1).and_then(|c| c.to_digit(16));
                            match (h1, h2) {
                                (Some(a), Some(b)) => {
                                    cooked.push((a * 16 + b) as u16);
                                    self.pos += 2;
                                }
                                _ => valid = false,
                            }
                        }
                        'u' => match self.unicode_escape_body(at) {
                            Ok(cp) => match char::from_u32(cp) {
                                Some(ch) => push(&mut cooked, ch),
                                None => cooked.push(cp as u16),
                            },
                            Err(_) => valid = false,
                        },
                        other => push(&mut cooked, other),
                    }
                    // The raw text is the escape exactly as written, with line breaks normalised.
                    let mut i = esc_start;
                    while i < self.pos {
                        let ch = self.chars[i];
                        if ch == '\r' {
                            if self.chars.get(i + 1) == Some(&'\n') && i + 1 < self.pos {
                                i += 1;
                            }
                            raw.push(10);
                        } else {
                            push(&mut raw, ch);
                        }
                        i += 1;
                    }
                }
                other => {
                    push(&mut cooked, other);
                    push(&mut raw, other);
                }
            }
        }
    }

    /// Re-scan from `start` (a `/` or `/=` token) as a regular expression literal.
    pub fn regex_from(&mut self, start: usize) -> R<Token> {
        self.begin(start + 1);
        let mut in_class = false;
        let mut body = String::new();
        loop {
            let Some(c) = self.at(self.pos) else {
                return Err(syntax("unterminated regular expression", start));
            };
            if is_line_terminator(c) {
                return Err(syntax("line break in a regular expression", start));
            }
            self.tick_text(body.len())?;
            self.pos += 1;
            match c {
                '\\' => {
                    body.push(c);
                    match self.at(self.pos) {
                        Some(n) if !is_line_terminator(n) => {
                            body.push(n);
                            self.pos += 1;
                        }
                        _ => return Err(syntax("unterminated regular expression", start)),
                    }
                }
                '[' => {
                    in_class = true;
                    body.push(c);
                }
                ']' => {
                    in_class = false;
                    body.push(c);
                }
                '/' if !in_class => break,
                _ => body.push(c),
            }
        }
        let mut flags = String::new();
        while let Some(c) = self.at(self.pos) {
            if c == '\\' {
                return Err(syntax("escape in regular expression flags", start));
            }
            if !id_part(c) {
                break;
            }
            flags.push(c);
            self.pos += 1;
            self.tick_text(body.len() + flags.len())?;
        }
        self.pay(TOKEN_FUEL)?;
        self.emitted = true;
        Ok(Token {
            tok: Tok::Regex { pattern: body, flags },
            nl_before: false,
            start,
            end: self.pos,
        })
    }
}
