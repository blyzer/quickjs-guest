//! Subset of JavaScript regular expressions.
//!
//! Literals, `.`, greedy `* + ?`, `|`, groups, `^ $`, simple classes, and
//! `\d \w \s` run here. Property escapes, backreferences, and counted
//! quantifiers stay on the C engine: parsing them returns `None`.

#[derive(Clone)]
enum Re {
    Empty,
    Lit(char),
    Any,
    Digit,
    NotDigit,
    Word,
    NotWord,
    Space,
    NotSpace,
    Class {
        negated: bool,
        items: Vec<ClassItem>,
    },
    Bol,
    Eol,
    Cat(Vec<Re>),
    Alt(Vec<Re>),
    Star(Box<Re>),
    Plus(Box<Re>),
    Quest(Box<Re>),
}

#[derive(Clone)]
enum ClassItem {
    Char(char),
    Range(char, char),
}

struct Src<'a> {
    text: &'a [char],
    at: usize,
}

pub fn is_match(pattern: &str, text: &str) -> Option<bool> {
    let re = parse(pattern)?;
    let chars: Vec<char> = text.chars().collect();
    let start_only = anchored(&re);
    if start_only {
        return Some(run(&re, &chars, 0, &mut |_| true));
    }
    for index in 0..=chars.len() {
        if run(&re, &chars, index, &mut |_| true) {
            return Some(true);
        }
    }
    Some(false)
}

fn anchored(re: &Re) -> bool {
    match re {
        Re::Bol => true,
        Re::Cat(items) => items.first().is_some_and(anchored),
        Re::Alt(items) => !items.is_empty() && items.iter().all(anchored),
        Re::Star(inner) | Re::Plus(inner) | Re::Quest(inner) => anchored(inner),
        _ => false,
    }
}

fn run(re: &Re, text: &[char], index: usize, k: &mut dyn FnMut(usize) -> bool) -> bool {
    match re {
        Re::Empty => k(index),
        Re::Lit(ch) => text.get(index).copied() == Some(*ch) && k(index + 1),
        Re::Any => text.get(index).is_some_and(|ch| *ch != '\n') && k(index + 1),
        Re::Digit => text.get(index).is_some_and(|ch| ch.is_ascii_digit()) && k(index + 1),
        Re::NotDigit => text.get(index).is_some_and(|ch| !ch.is_ascii_digit()) && k(index + 1),
        Re::Word => text.get(index).is_some_and(|ch| is_word(*ch)) && k(index + 1),
        Re::NotWord => text.get(index).is_some_and(|ch| !is_word(*ch)) && k(index + 1),
        Re::Space => text.get(index).is_some_and(|ch| is_space(*ch)) && k(index + 1),
        Re::NotSpace => text.get(index).is_some_and(|ch| !is_space(*ch)) && k(index + 1),
        Re::Class { negated, items } => {
            let Some(ch) = text.get(index).copied() else {
                return false;
            };
            let inside = items.iter().any(|item| item.contains(ch));
            if inside == *negated {
                false
            } else {
                k(index + 1)
            }
        }
        Re::Bol => index == 0 && k(index),
        Re::Eol => index == text.len() && k(index),
        Re::Cat(items) => run_cat(items, text, index, k),
        Re::Alt(items) => {
            for item in items {
                if run(item, text, index, k) {
                    return true;
                }
            }
            false
        }
        Re::Star(inner) => run_star(inner, text, index, k),
        Re::Plus(inner) => run(inner, text, index, &mut |next| {
            if next <= index {
                false
            } else {
                run_star(inner, text, next, k)
            }
        }),
        Re::Quest(inner) => run(inner, text, index, k) || k(index),
    }
}

fn run_cat(items: &[Re], text: &[char], index: usize, k: &mut dyn FnMut(usize) -> bool) -> bool {
    if items.is_empty() {
        return k(index);
    }
    run(&items[0], text, index, &mut |next| {
        run_cat(&items[1..], text, next, k)
    })
}

fn run_star(inner: &Re, text: &[char], index: usize, k: &mut dyn FnMut(usize) -> bool) -> bool {
    let mut ends = vec![index];
    let mut at = index;
    loop {
        let mut best: Option<usize> = None;
        run(inner, text, at, &mut |next| {
            if next > at && best.is_none_or(|found| next > found) {
                best = Some(next);
            }
            false
        });
        let Some(next) = best else {
            break;
        };
        ends.push(next);
        at = next;
        if ends.len() > text.len() + 1 {
            break;
        }
    }
    for end in ends.into_iter().rev() {
        if k(end) {
            return true;
        }
    }
    false
}

fn is_word(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn is_space(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{000c}' | '\u{000b}')
}

impl ClassItem {
    fn contains(&self, ch: char) -> bool {
        match self {
            ClassItem::Char(item) => *item == ch,
            ClassItem::Range(from, to) => ch >= *from && ch <= *to,
        }
    }
}

fn parse(pattern: &str) -> Option<Re> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut src = Src {
        text: &chars,
        at: 0,
    };
    let re = parse_alt(&mut src)?;
    if src.at != src.text.len() {
        return None;
    }
    Some(re)
}

fn parse_alt(src: &mut Src<'_>) -> Option<Re> {
    let mut items = vec![parse_seq(src)?];
    while src.eat('|') {
        items.push(parse_seq(src)?);
    }
    Some(flatten_alt(items))
}

fn parse_seq(src: &mut Src<'_>) -> Option<Re> {
    let mut items = Vec::new();
    while src.peek().is_some_and(|ch| ch != '|' && ch != ')') {
        items.push(parse_quant(src)?);
    }
    Some(flatten_cat(items))
}

fn parse_quant(src: &mut Src<'_>) -> Option<Re> {
    let atom = parse_atom(src)?;
    let wrapped = match src.peek() {
        Some('*') => {
            src.bump();
            Re::Star(Box::new(atom))
        }
        Some('+') => {
            src.bump();
            Re::Plus(Box::new(atom))
        }
        Some('?') => {
            src.bump();
            Re::Quest(Box::new(atom))
        }
        Some('{') => return None,
        _ => atom,
    };
    if matches!(src.peek(), Some('*' | '+' | '?' | '{')) {
        return None;
    }
    Some(wrapped)
}

fn parse_atom(src: &mut Src<'_>) -> Option<Re> {
    let ch = src.bump()?;
    match ch {
        '(' => {
            if src.peek() == Some('?') {
                return None;
            }
            let inner = parse_alt(src)?;
            if !src.eat(')') {
                return None;
            }
            Some(inner)
        }
        '[' => parse_class(src),
        '.' => Some(Re::Any),
        '^' => Some(Re::Bol),
        '$' => Some(Re::Eol),
        '\\' => parse_escape(src),
        ')' | '|' | '*' | '+' | '?' => None,
        _ => Some(Re::Lit(ch)),
    }
}

fn parse_escape(src: &mut Src<'_>) -> Option<Re> {
    match src.bump()? {
        'd' => Some(Re::Digit),
        'D' => Some(Re::NotDigit),
        'w' => Some(Re::Word),
        'W' => Some(Re::NotWord),
        's' => Some(Re::Space),
        'S' => Some(Re::NotSpace),
        'n' => Some(Re::Lit('\n')),
        't' => Some(Re::Lit('\t')),
        'r' => Some(Re::Lit('\r')),
        'f' => Some(Re::Lit('\u{000c}')),
        'v' => Some(Re::Lit('\u{000b}')),
        ch @ ('\\' | '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '^'
        | '$' | '/' | '-') => Some(Re::Lit(ch)),
        _ => None,
    }
}

fn parse_class(src: &mut Src<'_>) -> Option<Re> {
    let negated = src.eat('^');
    let mut items = Vec::new();
    if src.peek() == Some(']') {
        items.push(ClassItem::Char(src.bump()?));
    }
    while src.peek().is_some_and(|ch| ch != ']') {
        let ch = src.bump()?;
        let ch = if ch == '\\' {
            match src.bump()? {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                esc @ ('\\' | ']' | '-' | '^') => esc,
                _ => return None,
            }
        } else {
            ch
        };
        if src.peek() == Some('-') && src.peek_at(1).is_some_and(|next| next != ']') {
            src.bump();
            let end = src.bump()?;
            if end < ch {
                return None;
            }
            items.push(ClassItem::Range(ch, end));
        } else {
            items.push(ClassItem::Char(ch));
        }
    }
    if !src.eat(']') {
        return None;
    }
    Some(Re::Class { negated, items })
}

fn flatten_alt(mut items: Vec<Re>) -> Re {
    if items.len() == 1 {
        items.pop().unwrap_or(Re::Empty)
    } else {
        Re::Alt(items)
    }
}

fn flatten_cat(mut items: Vec<Re>) -> Re {
    if items.is_empty() {
        Re::Empty
    } else if items.len() == 1 {
        items.pop().unwrap_or(Re::Empty)
    } else {
        Re::Cat(items)
    }
}

impl<'a> Src<'a> {
    fn peek(&self) -> Option<char> {
        self.text.get(self.at).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.text.get(self.at + offset).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.at += 1;
        Some(ch)
    }

    fn eat(&mut self, ch: char) -> bool {
        if self.peek() == Some(ch) {
            self.at += 1;
            true
        } else {
            false
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn qg_re_probe() -> i32 {
    if is_match("a.c", "zzabc") != Some(true) || is_match("a.c", "ab") != Some(false) {
        return 0;
    }
    if is_match("^a+", "aaab") != Some(true) || is_match("^a+", "ba") != Some(false) {
        return 0;
    }
    if is_match("a*a", "aaa") != Some(true) || is_match("a+", "bbb") != Some(false) {
        return 0;
    }
    if is_match(r"\d+", "12x") != Some(true) || is_match("a|b", "b") != Some(true) {
        return 0;
    }
    if is_match("[a-c]+", "bc") != Some(true) || is_match("[^0-9]", "a") != Some(true) {
        return 0;
    }
    if is_match(r"\p{L}", "a").is_some()
        || is_match(r"\q", "q").is_some()
        || is_match(r"\c", "c").is_some()
    {
        return 0;
    }
    1
}
