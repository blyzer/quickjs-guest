//! Tokens for the M0 evaluator's tiny language.

use super::Fail;

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Num(f64),
    Str(Vec<u16>),
    Ident(String),
    Punct(&'static str),
    Eof,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    /// A line terminator came between the previous token and this one.
    pub nl_before: bool,
    pub pos: usize,
}

const PUNCT: &[&str] = &[
    ">>>=", "===", "!==", "**=", "<<=", ">>=", ">>>", "...", "&&=", "||=", "??=", "==", "!=", "<=", ">=", "&&", "||",
    "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "=>", "??", "?.", "**", "<<", ">>", "+", "-", "*", "/",
    "%", "<", ">", "=", "!", "?", ":", ";", ",", ".", "(", ")", "{", "}", "[", "]", "&", "|", "^", "~", "@", "#",
];

fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\u{b}' | '\u{c}' | ' ' | '\u{a0}' | '\u{feff}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

fn ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c == '$'
}

fn ident_part(c: char) -> bool {
    ident_start(c) || c.is_ascii_digit()
}

pub fn lex(src: &str) -> Result<Vec<Token>, Fail> {
    let chars: Vec<char> = src.chars().collect();
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0usize;
    let mut nl = false;
    if chars.starts_with(&['#', '!']) {
        while i < chars.len() && !is_line_terminator(chars[i]) {
            i += 1;
        }
    }
    while i < chars.len() {
        let c = chars[i];
        if is_line_terminator(c) {
            nl = true;
            i += 1;
            continue;
        }
        if is_space(c) {
            i += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && !is_line_terminator(chars[i]) {
                i += 1;
            }
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            let mut j = i + 2;
            loop {
                if j + 1 >= chars.len() {
                    return Err(Fail::syntax("unterminated comment"));
                }
                if is_line_terminator(chars[j]) {
                    nl = true;
                }
                if chars[j] == '*' && chars[j + 1] == '/' {
                    break;
                }
                j += 1;
            }
            i = j + 2;
            continue;
        }
        let pos = i;
        let tok;
        if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let (t, next) = number(&chars, i)?;
            tok = t;
            i = next;
        } else if c == '"' || c == '\'' {
            let (t, next) = string(&chars, i)?;
            tok = t;
            i = next;
        } else if ident_start(c) {
            let mut j = i;
            while j < chars.len() && ident_part(chars[j]) {
                j += 1;
            }
            tok = Tok::Ident(chars[i..j].iter().collect());
            i = j;
        } else if c == '`' {
            return Err(Fail::unsupported("template literal"));
        } else if c == '\\' || (c as u32) > 0x7f {
            return Err(Fail::unsupported("non-ASCII or escaped identifier"));
        } else if c == '/' && regex_allowed(out.last()) {
            return Err(Fail::unsupported("regular expression literal"));
        } else {
            let rest: String = chars[i..chars.len().min(i + 4)].iter().collect();
            let mut found: Option<&'static str> = None;
            for p in PUNCT {
                if rest.starts_with(p) {
                    // `a?.5:1` is a conditional, not optional chaining.
                    if *p == "?." && chars.get(i + 2).is_some_and(|d| d.is_ascii_digit()) {
                        continue;
                    }
                    found = Some(p);
                    break;
                }
            }
            match found {
                Some(p) => {
                    tok = Tok::Punct(p);
                    i += p.len();
                }
                None => return Err(Fail::syntax(format!("unexpected character {c:?}"))),
            }
        }
        out.push(Token {
            tok,
            nl_before: nl,
            pos,
        });
        nl = false;
    }
    out.push(Token {
        tok: Tok::Eof,
        nl_before: nl,
        pos: chars.len(),
    });
    Ok(out)
}

fn regex_allowed(prev: Option<&Token>) -> bool {
    match prev.map(|t| &t.tok) {
        None => true,
        Some(Tok::Num(_)) | Some(Tok::Str(_)) => false,
        Some(Tok::Ident(w)) => matches!(
            w.as_str(),
            "return" | "typeof" | "case" | "do" | "else" | "in" | "of" | "void" | "delete" | "throw" | "new"
        ),
        Some(Tok::Punct(p)) => !matches!(*p, ")" | "]" | "}"),
        Some(Tok::Eof) => true,
    }
}

fn number(chars: &[char], start: usize) -> Result<(Tok, usize), Fail> {
    let mut i = start;
    if chars[i] == '0' {
        if let Some(&p) = chars.get(i + 1) {
            let radix = match p {
                'x' | 'X' => Some(16),
                'o' | 'O' => Some(8),
                'b' | 'B' => Some(2),
                _ => None,
            };
            if let Some(r) = radix {
                i += 2;
                let from = i;
                let mut v = 0f64;
                while i < chars.len() && chars[i].is_ascii_alphanumeric() {
                    match chars[i].to_digit(r) {
                        Some(d) => v = v * r as f64 + d as f64,
                        None => {
                            if chars[i] == 'n' {
                                return Err(Fail::unsupported("BigInt literal"));
                            }
                            return Err(Fail::syntax("invalid digit in number"));
                        }
                    }
                    i += 1;
                }
                if i == from {
                    return Err(Fail::syntax("missing digits after number prefix"));
                }
                return Ok((Tok::Num(v), i));
            }
            if p.is_ascii_digit() {
                return Err(Fail::unsupported("legacy octal literal"));
            }
        }
    }
    while i < chars.len() && chars[i].is_ascii_digit() {
        i += 1;
    }
    if i < chars.len() && chars[i] == '.' {
        i += 1;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
    }
    if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
        let mut j = i + 1;
        if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
            j += 1;
        }
        let d0 = j;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        if j == d0 {
            return Err(Fail::syntax("missing exponent digits"));
        }
        i = j;
    }
    if i < chars.len() {
        if chars[i] == 'n' {
            return Err(Fail::unsupported("BigInt literal"));
        }
        if chars[i] == '_' {
            return Err(Fail::unsupported("numeric separator"));
        }
        if ident_part(chars[i]) || chars[i] == '\\' {
            return Err(Fail::syntax("identifier directly after a number"));
        }
    }
    let text: String = chars[start..i].iter().collect();
    match text.parse::<f64>() {
        Ok(v) => Ok((Tok::Num(v), i)),
        Err(_) => Err(Fail::syntax("bad number")),
    }
}

fn string(chars: &[char], start: usize) -> Result<(Tok, usize), Fail> {
    let quote = chars[start];
    let mut i = start + 1;
    let mut out: Vec<u16> = Vec::new();
    loop {
        let Some(&c) = chars.get(i) else {
            return Err(Fail::syntax("unterminated string"));
        };
        i += 1;
        if c == quote {
            return Ok((Tok::Str(out), i));
        }
        if c == '\n' || c == '\r' {
            return Err(Fail::syntax("line break in string"));
        }
        if c != '\\' {
            let mut buf = [0u16; 2];
            out.extend_from_slice(c.encode_utf16(&mut buf));
            continue;
        }
        let Some(&e) = chars.get(i) else {
            return Err(Fail::syntax("unterminated string"));
        };
        i += 1;
        match e {
            'n' => out.push(10),
            't' => out.push(9),
            'r' => out.push(13),
            'b' => out.push(8),
            'f' => out.push(12),
            'v' => out.push(11),
            '0' if !chars.get(i).is_some_and(|d| d.is_ascii_digit()) => out.push(0),
            '1'..='9' | '0' => return Err(Fail::unsupported("octal escape")),
            '\r' => {
                if chars.get(i) == Some(&'\n') {
                    i += 1;
                }
            }
            '\n' | '\u{2028}' | '\u{2029}' => {}
            'x' => {
                let h: String = chars.get(i..i + 2).unwrap_or(&[]).iter().collect();
                match (h.len() == 2).then(|| u16::from_str_radix(&h, 16)) {
                    Some(Ok(v)) => out.push(v),
                    _ => return Err(Fail::syntax("bad \\x escape")),
                }
                i += 2;
            }
            'u' => {
                if chars.get(i) == Some(&'{') {
                    let mut j = i + 1;
                    let mut v: u32 = 0;
                    let from = j;
                    while j < chars.len() && chars[j] != '}' {
                        match chars[j].to_digit(16) {
                            Some(d) => v = v.saturating_mul(16).saturating_add(d),
                            None => return Err(Fail::syntax("bad \\u{} escape")),
                        }
                        j += 1;
                    }
                    if j == from || j >= chars.len() || v > 0x10ffff {
                        return Err(Fail::syntax("bad \\u{} escape"));
                    }
                    match char::from_u32(v) {
                        Some(ch) => {
                            let mut buf = [0u16; 2];
                            out.extend_from_slice(ch.encode_utf16(&mut buf));
                        }
                        None => out.push(v as u16),
                    }
                    i = j + 1;
                } else {
                    let h: String = chars.get(i..i + 4).unwrap_or(&[]).iter().collect();
                    match (h.len() == 4).then(|| u16::from_str_radix(&h, 16)) {
                        Some(Ok(v)) => out.push(v),
                        _ => return Err(Fail::syntax("bad \\u escape")),
                    }
                    i += 4;
                }
            }
            other => {
                let mut buf = [0u16; 2];
                out.extend_from_slice(other.encode_utf16(&mut buf));
            }
        }
    }
}
