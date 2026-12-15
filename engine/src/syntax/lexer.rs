//! Tokens. A pull lexer: the parser asks for the next token, and re-lexes a `/`
//! as a regular expression when the grammar says an expression may start there.

use super::{ErrKind, ParseError};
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

const PUNCT: &[&str] = &[
    ">>>=", "===", "!==", "**=", "<<=", ">>=", ">>>", "...", "&&=", "||=", "??=", "==", "!=", "<=", ">=", "&&", "||",
    "??", "?.", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "=>", "**", "<<", ">>", "{", "}", "(", ")",
    "[", "]", ";", ",", "<", ">", "+", "-", "*", "/", "%", "&", "|", "^", "!", "~", "?", ":", "=", ".", "@", "#",
];

pub fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn is_whitespace(c: char) -> bool {
    matches!(c, '\t' | '\u{b}' | '\u{c}' | ' ' | '\u{a0}' | '\u{feff}')
        || (c as u32 > 0x7f && c.is_whitespace() && !is_line_terminator(c))
}

pub fn id_start(c: char) -> bool {
    c == '$' || c == '_' || c.is_ascii_alphabetic() || (c as u32 > 0x7f && (c.is_alphabetic() || is_other_id_start(c)))
}

pub fn id_part(c: char) -> bool {
    id_start(c)
        || c.is_ascii_digit()
        || c == '\u{200c}'
        || c == '\u{200d}'
        || (c as u32 > 0x7f && (c.is_alphanumeric() || is_mark(c) || is_other_id_continue(c)))
}

/// The code points Unicode's `Other_ID_Start` adds to `ID_Start`.
fn is_other_id_start(c: char) -> bool {
    matches!(c as u32, 0x1885 | 0x1886 | 0x2118 | 0x212e | 0x309b | 0x309c)
}

/// The code points Unicode's `Other_ID_Continue` adds to `ID_Continue`.
fn is_other_id_continue(c: char) -> bool {
    matches!(c as u32, 0xb7 | 0x387 | 0x1369..=0x1371 | 0x19da | 0x30fb | 0xff65)
}

/// Combining marks and connector punctuation, which `char` does not classify.
/// A conservative set: the ranges of the common combining blocks.
fn is_mark(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36f | 0x483..=0x487 | 0x591..=0x5bd | 0x610..=0x61a | 0x64b..=0x65f | 0x900..=0x903 | 0x93a..=0x94f
        | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x203f | 0x2040 | 0x20d0..=0x20ff | 0x3099 | 0x309a | 0xfe00..=0xfe0f | 0xfe20..=0xfe2f | 0xff3f)
}

/// One piece of a template literal: see `Lexer::template_chunk`.
pub struct TemplateChunk {
    pub cooked: Option<Vec<u16>>,
    /// The text as written, for the `raw` strings of a tagged template (not built yet).
    #[allow(dead_code)]
    pub raw: Vec<u16>,
    pub tail: bool,
}

#[derive(Clone)]
pub struct Lexer {
    chars: Rc<Vec<char>>,
    pub pos: usize,
    emitted: bool,
}

type R<T> = Result<T, ParseError>;

fn syntax(msg: impl Into<String>, pos: usize) -> ParseError {
    ParseError {
        kind: ErrKind::Syntax,
        msg: msg.into(),
        pos,
    }
}

impl Lexer {
    pub fn new(src: &str) -> Lexer {
        Lexer {
            chars: Rc::new(src.chars().collect()),
            pos: 0,
            emitted: false,
        }
    }

    pub fn source(&self) -> Rc<Vec<char>> {
        self.chars.clone()
    }

    fn at(&self, i: usize) -> Option<char> {
        self.chars.get(i).copied()
    }

    fn starts(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(k, c)| self.at(self.pos + k) == Some(c))
    }

    /// Skip whitespace and comments. Returns whether a line terminator was seen.
    fn trivia(&mut self) -> R<bool> {
        let mut nl = false;
        if self.pos == 0 && self.starts("#!") {
            while self.at(self.pos).is_some_and(|c| !is_line_terminator(c)) {
                self.pos += 1;
            }
        }
        loop {
            let Some(c) = self.at(self.pos) else { return Ok(nl) };
            if is_line_terminator(c) {
                nl = true;
                self.pos += 1;
            } else if is_whitespace(c) {
                self.pos += 1;
            } else if self.starts("//") || self.starts("<!--") || (self.starts("-->") && (nl || !self.emitted)) {
                while self.at(self.pos).is_some_and(|c| !is_line_terminator(c)) {
                    self.pos += 1;
                }
            } else if self.starts("/*") {
                let begin = self.pos;
                self.pos += 2;
                loop {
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
            } else {
                return Ok(nl);
            }
        }
    }

    pub fn next_token(&mut self) -> R<Token> {
        let nl = self.trivia()?;
        let start = self.pos;
        let tok = self.scan(start)?;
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
        for p in PUNCT {
            if self.starts(p) {
                if *p == "?." && self.at(self.pos + 2).is_some_and(|d| d.is_ascii_digit()) {
                    continue;
                }
                self.pos += p.chars().count();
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
                    }
                }
                self.exponent(&mut s, at)?;
                tok = Tok::Num {
                    value: s.parse().unwrap_or(f64::NAN),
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
                value: s.parse().map_err(|_| syntax("bad number", at))?,
                legacy_octal: false,
            };
        }
        let _ = legacy;
        self.after_number(at)?;
        Ok(tok)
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
        self.pos = from;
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
            self.pos += 1;
            match c {
                '`' => {
                    return Ok(TemplateChunk {
                        cooked: valid.then_some(cooked),
                        raw,
                        tail: true,
                    })
                }
                '$' if self.at(self.pos) == Some('{') => {
                    self.pos += 1;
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
        self.pos = start + 1;
        let mut in_class = false;
        let mut body = String::new();
        loop {
            let Some(c) = self.at(self.pos) else {
                return Err(syntax("unterminated regular expression", start));
            };
            if is_line_terminator(c) {
                return Err(syntax("line break in a regular expression", start));
            }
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
        }
        self.emitted = true;
        Ok(Token {
            tok: Tok::Regex { pattern: body, flags },
            nl_before: false,
            start,
            end: self.pos,
        })
    }
}
