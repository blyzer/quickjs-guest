//! What a look-ahead knows about the tokens it goes over without parsing them: the brackets open, and
//! whether a `/` that comes next divides or starts a regular expression.
//!
//! After most tokens the token itself tells. After a `}` it depends on what the `{` began: a `/` divides an
//! object or a function expression, and starts a regular expression after a block or a declaration; and a `{`
//! begins a block only where a statement can start. So this follows where statements start: after `;`, a
//! block, the head of an `if`, a label, and at a new line after a complete expression.
//!
//! `await` and `yield` are operators in some functions and names in others, so this also follows which
//! function a token is in.
//!
//! All of it hangs on what the innermost open construct is. Four constructs have no bracket at their end:
//! a condition up to its `:`, the head of a class, the body of an arrow function without braces, and the
//! value of a member of an object or a class. They are on the same stack as the brackets, so what a token
//! ends, and what holds after it, is what the grammar says. A token opens two constructs at most, and each
//! is closed once, so going over a text takes time in proportion to its tokens.

use super::lexer::{Tok, Token};
use super::parser::KEYWORDS;
use super::ParseError;
use crate::budget::Meter;

/// What the counted storage of a look-ahead costs for each open construct.
const OPEN_BYTES: u64 = 32;

/// Which of the words `await` and `yield` are operators in a function, as bits.
pub const AWAIT: u8 = 1;
pub const YIELD: u8 = 2;

/// What stands before the token after a closing bracket.
#[derive(Clone, Copy, PartialEq)]
enum After {
    Operand,
    /// A statement or a member that is over, or the head of a statement: another starts.
    Statement,
    /// An arrow function with a body in braces. It is a complete expression that nothing can divide.
    Arrow,
    /// The parameters of a function: its body follows, and then a new statement or member, or an operand.
    DeclarationParams,
    ExpressionParams,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// A `(`: its place in the text, and whether it came right after `async`.
    Paren {
        at: u32,
        after: After,
        is_async: bool,
    },
    /// A `[`, of any kind.
    Square,
    Statements(After),
    /// The members of an object literal, or of a pattern: directly inside are only their names.
    Object,
    /// The same for a class.
    Class {
        declared: bool,
    },
    /// A template substitution: the template goes on after it.
    Substitution,
    /// From a `?` to its `:`.
    Condition,
    /// From `class` to the `{` of its body.
    ClassHead {
        declared: bool,
    },
    /// The body of an arrow function without braces, or a member's value. It goes on as far as it can: to
    /// a `,` or a `;`, the end of what is around it, or a new line that starts a statement or a member.
    Tail,
}

struct Open {
    kind: Kind,
    /// The words that are operators here.
    words: u8,
    /// In an object or a class: the operators of the method whose name is being read.
    method: u8,
}

/// The last token, where the next one needs to know.
#[derive(Clone, Copy, PartialEq)]
enum Last {
    /// `.`, `?.` or `#`: a name after it is a property.
    Dot,
    /// `if`, `while`, `with`, `switch` or `catch`: a `(` after it begins the head of a statement.
    Head,
    /// `for`, and its `(`: whether `await` is between them.
    For(bool),
    ForParen(bool),
    /// `return`, `break`, `continue` or `debugger`, which end at a line break.
    Jump,
    /// `async`: whether a statement started there, and whether an `of` after it is a name, as in
    /// `for (async of => {};;)`.
    Async {
        statement: bool,
        of: bool,
    },
    /// The name after `async`: the parameter of an arrow function.
    AsyncName,
    Class,
    Static,
    /// `let` at the start of the head of a `for`: an `of` after it is a name.
    ForLet,
    /// A `)`, and whether its `(` came right after `async`.
    Paren(bool),
    Other,
}

/// What the token given to `Ahead::next` closed.
pub enum Closed {
    Nothing,
    /// The `(` at this place.
    Paren(usize),
    /// A template substitution.
    Substitution,
}

pub struct Ahead {
    /// The outermost construct first. A bracket is at the bottom, and never two `Tail`s in a row: they
    /// end together.
    stack: Vec<Open>,
    last: Last,
    /// A complete expression ends with the last token.
    operand: bool,
    /// A `/` after the last token divides.
    divides: bool,
    /// The last token ended a statement or a member, or a statement has to follow it.
    start: bool,
    /// After `function` and until its `(`: what its parameters are, and its operators.
    function: Option<(After, u8)>,
    /// The next token begins the body of a function; what comes after a body in braces, and its operators.
    body: Option<(After, u8)>,
    /// The operators outside every bracket.
    words: u8,
}

/// Whether an expression can end with `t`, a bracket aside. `property`: a name here is a property's.
fn ends_operand(t: &Tok, property: bool) -> bool {
    match t {
        Tok::Punct(_) => false,
        Tok::Name { name, escaped } => {
            *escaped
                || property
                || !KEYWORDS.contains(&name.as_str())
                || matches!(name.as_str(), "this" | "super" | "null" | "true" | "false")
        }
        _ => true,
    }
}

/// Whether `t`, on a new line, starts a statement or a member when what stands before it is complete.
fn starts_anew(t: &Tok) -> bool {
    match t {
        Tok::Punct(p) => matches!(*p, "{" | "++" | "--" | "!" | "~" | "#"),
        Tok::Name { name, escaped } => *escaped || !matches!(name.as_str(), "in" | "instanceof"),
        Tok::Template => false,
        _ => true,
    }
}

impl Ahead {
    /// `words`: which of `AWAIT` and `YIELD` are operators where this starts.
    pub fn new(words: u8) -> Ahead {
        Ahead {
            stack: Vec::new(),
            last: Last::Other,
            operand: false,
            divides: false,
            start: false,
            function: None,
            body: None,
            words,
        }
    }

    pub fn divides(&self) -> bool {
        self.divides
    }

    /// Every bracket is closed.
    pub fn is_empty(&self) -> bool {
        self.stack.is_empty()
    }

    /// The places of the `(` still open.
    pub fn parens(&self) -> impl Iterator<Item = usize> + '_ {
        self.stack.iter().filter_map(|o| match o.kind {
            Kind::Paren { at, .. } => Some(at as usize),
            _ => None,
        })
    }

    pub fn free(&self, meter: &Meter) {
        meter.free(self.stack.capacity() as u64 * OPEN_BYTES);
    }

    /// The piece of a template just read: its end, or the start of a substitution.
    pub fn template(&mut self, tail: bool, meter: &Meter) -> Result<(), ParseError> {
        self.last = Last::Other;
        self.operand = tail;
        self.divides = tail;
        if !tail {
            self.open(Kind::Substitution, self.words(), meter)?;
        }
        Ok(())
    }

    /// The operators where the next token stands.
    fn words(&self) -> u8 {
        self.stack.last().map_or(self.words, |o| o.words)
    }

    /// The innermost open construct.
    fn kind(&self) -> Option<Kind> {
        self.stack.last().map(|o| o.kind)
    }

    fn open(&mut self, kind: Kind, words: u8, meter: &Meter) -> Result<(), ParseError> {
        let open = Open { kind, words, method: 0 };
        Ok(meter.push(&mut self.stack, open, OPEN_BYTES)?)
    }

    fn open_tail(&mut self, words: u8, meter: &Meter) -> Result<(), ParseError> {
        match self.stack.last_mut() {
            Some(o) if o.kind == Kind::Tail => o.words = words,
            _ => self.open(Kind::Tail, words, meter)?,
        }
        Ok(())
    }

    fn end_tail(&mut self) {
        if self.kind() == Some(Kind::Tail) {
            self.stack.pop();
        }
    }

    /// Set the operators of the method whose name comes.
    fn method(&mut self, words: u8) {
        if let Some(o) = self.stack.last_mut() {
            o.method = words;
        }
    }

    /// Go over the token `t`. A template has to be read by the caller, who then calls `template`.
    pub fn next(&mut self, t: &Token, meter: &Meter) -> Result<Closed, ParseError> {
        let last = std::mem::replace(&mut self.last, Last::Other);
        let operand = std::mem::replace(&mut self.operand, ends_operand(&t.tok, last == Last::Dot));
        // An arrow function with a body in braces ends with the last token. Nothing can go on from it.
        let arrow = operand && !self.divides;
        let start = std::mem::replace(&mut self.start, false);
        let (function, body) = (self.function.take(), self.body.take());
        self.divides = self.operand;
        if let (Some((_, words)), false) = (body, matches!(t.tok, Tok::Punct("{"))) {
            self.open_tail(words, meter)?;
        }
        // Whether `t` begins a statement, if it is a token that can.
        let mut statement = false;
        if start || (t.nl_before && (operand || last == Last::Jump)) {
            let around = match &*self.stack {
                [.., o, Open { kind: Kind::Tail, .. }] | [.., o] => Some(o.kind),
                [] => None,
            };
            statement = matches!(around, Some(Kind::Statements(_)));
            if (statement || matches!(around, Some(Kind::Class { .. }))) && (arrow || starts_anew(&t.tok)) {
                self.end_tail();
            }
        }
        let after_async = matches!(last, Last::Async { .. }) && !t.nl_before;
        if let Some(kind @ (Kind::Object | Kind::Class { .. })) = self.kind() {
            return self.member(kind, t, last, after_async, body, meter);
        }
        match &t.tok {
            Tok::Name { name, escaped: false } if last != Last::Dot && function.is_none() => {
                let words = self.words();
                match name.as_str() {
                    "if" | "while" | "with" | "switch" => self.last = Last::Head,
                    "for" => self.last = Last::For(false),
                    "catch" => {
                        self.last = Last::Head;
                        self.start = true;
                    }
                    "await" if last == Last::For(false) => self.last = Last::For(true),
                    "else" | "do" | "try" | "finally" => self.start = true,
                    "return" | "break" | "continue" | "debugger" => self.last = Last::Jump,
                    "await" if words & AWAIT != 0 => (self.operand, self.divides) = (false, false),
                    // Its operand has to start on the same line.
                    "yield" if words & YIELD != 0 => {
                        self.last = Last::Jump;
                        (self.operand, self.divides) = (false, false);
                    }
                    "let" if matches!(last, Last::ForParen(_)) => self.last = Last::ForLet,
                    "async" if !after_async => {
                        let of = last == Last::ForParen(false);
                        self.last = Last::Async { statement, of };
                    }
                    // `for (a of b)`, but not `for (let of = 1;;)`
                    "of" if operand
                        && !matches!(last, Last::ForLet | Last::Async { of: true, .. })
                        && matches!(
                            self.kind(),
                            Some(Kind::Paren {
                                after: After::Statement,
                                ..
                            })
                        ) =>
                    {
                        (self.operand, self.divides) = (false, false);
                    }
                    "function" => {
                        let declared = match last {
                            Last::Async { statement, .. } if after_async => statement,
                            _ => statement,
                        };
                        let params = if declared {
                            After::DeclarationParams
                        } else {
                            After::ExpressionParams
                        };
                        self.function = Some((params, if after_async { AWAIT } else { 0 }));
                    }
                    "class" => {
                        self.last = Last::Class;
                        self.open(Kind::ClassHead { declared: statement }, words, meter)?;
                    }
                    _ if after_async => self.last = Last::AsyncName,
                    _ => {}
                }
            }
            Tok::Name { .. } => {
                self.function = function;
                if after_async {
                    self.last = Last::AsyncName;
                }
            }
            Tok::Punct("*") => self.function = function.map(|(params, words)| (params, words | YIELD)),
            // After an operand on the same line it belongs to that; otherwise to the one that follows.
            Tok::Punct("++" | "--") => {
                self.operand = operand && !t.nl_before;
                self.divides = self.operand;
            }
            Tok::Punct("." | "?." | "#") => self.last = Last::Dot,
            Tok::Punct("=>") => {
                let is_async = matches!(last, Last::Paren(true) | Last::AsyncName);
                self.body = Some((After::Arrow, if is_async { AWAIT } else { 0 }));
            }
            Tok::Punct(";") => {
                self.end_tail();
                self.start = true;
            }
            Tok::Punct(",") => self.end_tail(),
            Tok::Punct("?") => self.open(Kind::Condition, self.words(), meter)?,
            Tok::Punct(":") => {
                self.end_tail();
                match self.kind() {
                    Some(Kind::Condition) => drop(self.stack.pop()),
                    // A label or a `case`.
                    _ => self.start = true,
                }
            }
            Tok::Punct("(") => {
                let (after, words) = match (function, last) {
                    (Some(function), _) => function,
                    (None, Last::Head | Last::For(_)) => (After::Statement, self.words()),
                    _ => (After::Operand, self.words()),
                };
                if let Last::For(awaits) = last {
                    self.last = Last::ForParen(awaits);
                }
                self.open_paren(t, after, words, after_async, meter)?;
            }
            Tok::Punct("[") => self.open(Kind::Square, self.words(), meter)?,
            Tok::Punct("{") => {
                let mut words = self.words();
                let kind = match (body, self.kind()) {
                    (Some((after, own)), _) => {
                        words = own;
                        Kind::Statements(after)
                    }
                    // Not an object in the heritage.
                    (None, Some(Kind::ClassHead { declared })) if operand || last == Last::Class => {
                        self.stack.pop();
                        Kind::Class { declared }
                    }
                    _ if statement => Kind::Statements(After::Statement),
                    _ => Kind::Object,
                };
                self.open(kind, words, meter)?;
                self.start = true;
            }
            Tok::Punct(p @ (")" | "]" | "}")) => return Ok(self.close(p)),
            _ => {}
        }
        Ok(Closed::Nothing)
    }

    /// `next` for a token directly in an object or a class: in the name of a member, or right after it.
    fn member(
        &mut self,
        kind: Kind,
        t: &Token,
        last: Last,
        after_async: bool,
        body: Option<(After, u8)>,
        meter: &Meter,
    ) -> Result<Closed, ParseError> {
        let in_class = matches!(kind, Kind::Class { .. });
        // `async` was a member's own name, unless the name follows on the line.
        if matches!(last, Last::Async { .. })
            && (!after_async || matches!(t.tok, Tok::Punct(p) if !matches!(p, "*" | "[" | "#")))
        {
            self.method(0);
        }
        match &t.tok {
            Tok::Name { name, escaped: false } if last != Last::Dot => match name.as_str() {
                "async" if !after_async => {
                    self.last = Last::Async {
                        statement: false,
                        of: false,
                    };
                    self.method(AWAIT);
                }
                "static" => self.last = Last::Static,
                _ => {}
            },
            Tok::Punct("*") => {
                if let Some(o) = self.stack.last_mut() {
                    o.method |= YIELD;
                }
            }
            Tok::Punct("#") => self.last = Last::Dot,
            Tok::Punct("(") => {
                let words = self.stack.last_mut().map_or(0, |o| std::mem::take(&mut o.method));
                self.open_paren(t, After::DeclarationParams, words, false, meter)?;
            }
            // Both words are names in a field's value.
            Tok::Punct("=") if in_class => self.open_tail(0, meter)?,
            Tok::Punct("=" | ":" | "...") => self.open_tail(self.words(), meter)?,
            Tok::Punct("[") => self.open(Kind::Square, self.words(), meter)?,
            Tok::Punct("{") => {
                // The body of a method, or a static block.
                let (after, words) = body.unwrap_or((After::Statement, 0));
                self.open(Kind::Statements(after), words, meter)?;
                self.start = true;
            }
            Tok::Punct(p @ (")" | "]" | "}")) => return Ok(self.close(p)),
            _ => {}
        }
        Ok(Closed::Nothing)
    }

    fn open_paren(
        &mut self,
        t: &Token,
        after: After,
        words: u8,
        is_async: bool,
        meter: &Meter,
    ) -> Result<(), ParseError> {
        let at = t.start as u32;
        self.open(Kind::Paren { at, after, is_async }, words, meter)
    }

    /// Any closing bracket closes the last one open, whatever its kind; but only a `}` ends a substitution.
    fn close(&mut self, p: &str) -> Closed {
        while let Some(Kind::Tail | Kind::Condition | Kind::ClassHead { .. }) = self.kind() {
            self.stack.pop();
        }
        if self.kind() == Some(Kind::Substitution) && p != "}" {
            return Closed::Nothing;
        }
        let Some(open) = self.stack.pop() else {
            return Closed::Nothing;
        };
        let after = match open.kind {
            Kind::Paren { after, .. } | Kind::Statements(after) => after,
            Kind::Class { declared: true } => After::Statement,
            _ => After::Operand,
        };
        self.operand = matches!(after, After::Operand | After::Arrow);
        self.divides = after == After::Operand;
        self.start = after == After::Statement;
        self.body = match after {
            After::DeclarationParams => Some((After::Statement, open.words)),
            After::ExpressionParams => Some((After::Operand, open.words)),
            _ => None,
        };
        match open.kind {
            Kind::Paren { at, is_async, .. } => {
                self.last = Last::Paren(is_async);
                Closed::Paren(at as usize)
            }
            Kind::Substitution => Closed::Substitution,
            _ => Closed::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cost_of_an_open_construct_is_not_an_under_estimate() {
        assert!(std::mem::size_of::<Open>() as u64 <= OPEN_BYTES);
    }
}
