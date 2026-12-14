//! Lexer. `++` and `--` are one token, so `1--2` is a postfix update.
//! A raw newline inside a string is a syntax error, the same as QuickJS.

use crate::unicode;

#[derive(Clone, Debug)]
pub enum Tok {
    End,
    Ident(String),
    Num(f64),
    Str(String),
    Regex(String),
    Semi,
    Comma,
    Colon,
    Question,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    PlusPlus,
    MinusMinus,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    Assign,
    EqEq,
    EqEqEq,
    Bang,
    BangEq,
    BangEqEq,
    Lt,
    Gt,
    Le,
    Ge,
    AndAnd,
    OrOr,
    Dot,
}

pub enum LexFail {
    Unsupported,
    Error(&'static str),
}

pub struct Lexer<'a> {
    text: &'a str,
    at: usize,
    start: usize,
    newline: bool,
}

impl<'a> Lexer<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            at: 0,
            start: 0,
            newline: false,
        }
    }

    /// Where the last token began, after any whitespace before it.
    pub fn start(&self) -> usize {
        self.start
    }

    /// Where the last token ended.
    pub fn end(&self) -> usize {
        self.at
    }

    pub fn newline_before(&self) -> bool {
        self.newline
    }

    pub fn next(&mut self, regex_ok: bool) -> Result<Tok, LexFail> {
        self.skip()?;
        self.start = self.at;
        let Some(ch) = self.peek_char() else {
            return Ok(Tok::End);
        };
        if regex_ok && ch == '/' {
            return self.regex();
        }
        if ch == '"' || ch == '\'' {
            return self.string(ch);
        }
        if ch.is_ascii_digit()
            || (ch == '.' && self.peek_at(1).is_some_and(|byte| byte.is_ascii_digit()))
        {
            return self.number();
        }
        if crate::unicode::is_id_start(ch) {
            return Ok(self.ident());
        }
        self.bump_char();
        let tok = match ch {
            ';' => Tok::Semi,
            ',' => Tok::Comma,
            ':' => Tok::Colon,
            // `??` and `?.` are other operators, so they stay with QuickJS. A `.`
            // before a digit is a number, as in `a ?.5 : 1`.
            '?' => match self.peek_at(0) {
                Some(b'?') => return Err(LexFail::Unsupported),
                Some(b'.') if !self.peek_at(1).is_some_and(|byte| byte.is_ascii_digit()) => {
                    return Err(LexFail::Unsupported);
                }
                _ => Tok::Question,
            },
            '(' => Tok::LParen,
            ')' => Tok::RParen,
            '{' => Tok::LBrace,
            '}' => Tok::RBrace,
            '[' => Tok::LBracket,
            ']' => Tok::RBracket,
            '.' => Tok::Dot,
            '+' => self.compound('+', Tok::PlusPlus, Tok::PlusEq, Tok::Plus)?,
            '-' => self.compound('-', Tok::MinusMinus, Tok::MinusEq, Tok::Minus)?,
            '*' => self.suffix('=', Tok::StarEq, Tok::Star),
            '/' => self.suffix('=', Tok::SlashEq, Tok::Slash),
            '%' => self.suffix('=', Tok::PercentEq, Tok::Percent),
            '=' => {
                if self.eat('=') {
                    if self.eat('=') {
                        Tok::EqEqEq
                    } else {
                        Tok::EqEq
                    }
                } else {
                    Tok::Assign
                }
            }
            '!' => {
                if self.eat('=') {
                    if self.eat('=') {
                        Tok::BangEqEq
                    } else {
                        Tok::BangEq
                    }
                } else {
                    Tok::Bang
                }
            }
            '<' => self.suffix('=', Tok::Le, Tok::Lt),
            '>' => self.suffix('=', Tok::Ge, Tok::Gt),
            '&' => {
                if self.eat('&') {
                    Tok::AndAnd
                } else {
                    return Err(LexFail::Unsupported);
                }
            }
            '|' => {
                if self.eat('|') {
                    Tok::OrOr
                } else {
                    return Err(LexFail::Unsupported);
                }
            }
            _ => return Err(LexFail::Unsupported),
        };
        Ok(tok)
    }

    fn compound(&mut self, ch: char, twice: Tok, eq: Tok, one: Tok) -> Result<Tok, LexFail> {
        if self.eat(ch) {
            Ok(twice)
        } else if self.eat('=') {
            Ok(eq)
        } else {
            Ok(one)
        }
    }

    fn suffix(&mut self, extra: char, with: Tok, without: Tok) -> Tok {
        if self.eat(extra) {
            with
        } else {
            without
        }
    }

    fn regex(&mut self) -> Result<Tok, LexFail> {
        self.bump_char();
        let mut pattern = String::new();
        loop {
            let Some(ch) = self.peek_char() else {
                return Err(LexFail::Unsupported);
            };
            if ch == '\n' || ch == '\r' {
                return Err(LexFail::Unsupported);
            }
            self.bump_char();
            if ch == '/' {
                break;
            }
            if ch == '\\' {
                let Some(esc) = self.bump_char() else {
                    return Err(LexFail::Unsupported);
                };
                pattern.push('\\');
                pattern.push(esc);
            } else {
                pattern.push(ch);
            }
        }
        if self.peek_char().is_some_and(|ch| ch.is_ascii_alphabetic()) {
            return Err(LexFail::Unsupported);
        }
        if crate::regexp::is_match(&pattern, "").is_none() {
            return Err(LexFail::Unsupported);
        }
        Ok(Tok::Regex(pattern))
    }

    fn string(&mut self, quote: char) -> Result<Tok, LexFail> {
        self.bump_char();
        let mut text = String::new();
        loop {
            let Some(ch) = self.bump_char() else {
                return Err(LexFail::Unsupported);
            };
            if ch == quote {
                break;
            }
            if ch == '\n' || ch == '\r' {
                return Err(LexFail::Error("SyntaxError: unexpected end of string"));
            }
            if ch != '\\' {
                text.push(ch);
                continue;
            }
            let Some(esc) = self.bump_char() else {
                return Err(LexFail::Unsupported);
            };
            let decoded = match esc {
                '"' => '"',
                '\'' => '\'',
                '\\' => '\\',
                '/' => '/',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'b' => '\u{0008}',
                'f' => '\u{000c}',
                '\n' => continue,
                'u' => {
                    let mut code = 0u32;
                    for _ in 0..4 {
                        let Some(hex) = self.bump_char() else {
                            return Err(LexFail::Unsupported);
                        };
                        code = code * 16 + hex_digit(hex).ok_or(LexFail::Unsupported)?;
                    }
                    char::from_u32(code).ok_or(LexFail::Unsupported)?
                }
                _ => return Err(LexFail::Unsupported),
            };
            text.push(decoded);
        }
        Ok(Tok::Str(text))
    }

    fn number(&mut self) -> Result<Tok, LexFail> {
        let start = self.at;
        if self.peek_char() == Some('.') {
            self.bump_char();
        }
        while self.peek_char().is_some_and(|ch| ch.is_ascii_digit()) {
            self.bump_char();
        }
        if self.peek_char() == Some('.')
            && self
                .text
                .as_bytes()
                .get(start)
                .is_some_and(|b| b.is_ascii_digit())
        {
            self.bump_char();
            while self.peek_char().is_some_and(|ch| ch.is_ascii_digit()) {
                self.bump_char();
            }
        }
        if matches!(self.peek_char(), Some('e' | 'E')) {
            let mark = self.at;
            self.bump_char();
            if matches!(self.peek_char(), Some('+' | '-')) {
                self.bump_char();
            }
            if !self.peek_char().is_some_and(|ch| ch.is_ascii_digit()) {
                self.at = mark;
            } else {
                while self.peek_char().is_some_and(|ch| ch.is_ascii_digit()) {
                    self.bump_char();
                }
            }
        }
        let text = self.text.get(start..self.at).ok_or(LexFail::Unsupported)?;
        let number = text.parse().map_err(|_| LexFail::Unsupported)?;
        Ok(Tok::Num(number))
    }

    fn ident(&mut self) -> Tok {
        let start = self.at;
        self.bump_char();
        while self.peek_char().is_some_and(unicode::is_id_continue) {
            self.bump_char();
        }
        Tok::Ident(self.text[start..self.at].to_string())
    }

    fn skip(&mut self) -> Result<(), LexFail> {
        self.newline = false;
        loop {
            match self.peek_char() {
                Some(ch) if ch.is_whitespace() => {
                    if ch == '\n' || ch == '\r' {
                        self.newline = true;
                    }
                    self.bump_char();
                }
                Some('/') if self.peek_at(1) == Some(b'/') => {
                    self.at += 2;
                    while self.peek_char().is_some_and(|ch| ch != '\n') {
                        self.bump_char();
                    }
                }
                Some('/') if self.peek_at(1) == Some(b'*') => {
                    self.at += 2;
                    while self.at < self.text.len()
                        && !(self.peek_char() == Some('*') && self.peek_at(1) == Some(b'/'))
                    {
                        if matches!(self.peek_char(), Some('\n' | '\r')) {
                            self.newline = true;
                        }
                        self.at += 1;
                    }
                    if self.peek_char() == Some('*') {
                        self.at += 2;
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn peek_char(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }

    fn peek_at(&self, offset: usize) -> Option<u8> {
        self.text.as_bytes().get(self.at + offset).copied()
    }

    fn bump_char(&mut self) -> Option<char> {
        let ch = self.peek_char()?;
        self.at += ch.len_utf8();
        Some(ch)
    }

    fn eat(&mut self, ch: char) -> bool {
        if self.peek_char() == Some(ch) {
            self.bump_char();
            true
        } else {
            false
        }
    }
}

fn hex_digit(ch: char) -> Option<u32> {
    match ch {
        '0'..='9' => Some(ch as u32 - '0' as u32),
        'a'..='f' => Some(ch as u32 - 'a' as u32 + 10),
        'A'..='F' => Some(ch as u32 - 'A' as u32 + 10),
        _ => None,
    }
}
