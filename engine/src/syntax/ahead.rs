//! What a look-ahead knows about the tokens it goes over without parsing them: the brackets open, and
//! whether a `/` that comes next divides or starts a regular expression.
//!
//! After most tokens the token itself tells. After a `}` it depends on what the `{` began: a `/` divides an
//! object or a function expression, and starts a regular expression after a block or a declaration; and a `{`
//! begins a block only where a statement can start. So this follows where statements start: after `;`, a
//! block, the head of an `if`, a label, and at a new line after a complete expression.
//!
//! `await` and `yield` are operators in some functions and names in others, so this also follows which
//! function a token is in. Only an arrow function with no braces has no bracket to tell its end: it is taken
//! to end at a `,`, a `;`, a new statement, or the `:` of a condition around it, and what follows to be outside
//! of all such functions. So where one is inside another, in the middle of a condition, and the outer one
//! goes on with one of the two words, the word can be taken for the wrong thing.

use super::lexer::{Tok, Token};
use super::parser::KEYWORDS;
use super::ParseError;
use crate::budget::Meter;

/// What the counted storage of a look-ahead costs for each open bracket.
const OPEN_BYTES: u64 = 32;

/// Which of the words `await` and `yield` are operators in a function, as bits.
pub const AWAIT: u8 = 1;
pub const YIELD: u8 = 2;

/// What the tokens directly inside a bracket are.
#[derive(Clone, Copy, PartialEq)]
enum Inside {
    Expression,
    Statements,
    /// The members of an object literal, or of a pattern.
    Object,
    Class,
}

/// What stands before the token after a closing bracket.
#[derive(Clone, Copy, PartialEq)]
enum After {
    Operand,
    /// A statement that is over, or the head of one: another starts.
    Statement,
    /// An arrow function with a body in braces. It is a complete expression that nothing can divide.
    Arrow,
    /// The parameters of a function: its body follows.
    DeclarationParams,
    ExpressionParams,
    /// A template substitution: the template goes on.
    Template,
}

struct Open {
    /// The place in the text of a `(`.
    paren: Option<u32>,
    inside: Inside,
    after: After,
    /// `?` directly inside that still wait for their `:`.
    conditions: u32,
    /// `class` directly inside whose body has not begun. More than one: `class A extends class B {} {}`.
    classes: u32,
    /// The first of those is a declaration.
    class_declared: bool,
    /// The words that are operators at this place, and those that are anywhere inside but in an arrow
    /// function with no braces.
    words: u8,
    own_words: u8,
    /// How many conditions were open where such an arrow function began.
    arrow: Option<u32>,
    /// In an object or a class: the operators of the method whose name is being read.
    method: u8,
    /// The `(` came right after `async`.
    after_async: bool,
}

impl Open {
    /// An arrow function with no braces ends here, if one is open.
    fn end_arrow(&mut self) {
        self.words = self.own_words;
        self.arrow = None;
    }
}

/// The last token, where the next one needs to know.
#[derive(Clone, Copy, PartialEq)]
enum Last {
    /// `.`, `?.` or `#`: a name after it is a property.
    Dot,
    /// `if`, `while`, `for`, `with`, `switch`, `catch` or `for await`: a `(` after it begins the head of
    /// a statement.
    Head,
    /// `return`, `break`, `continue` or `debugger`, which end at a line break.
    Jump,
    /// `async`, and whether a statement started there.
    Async(bool),
    /// The name after `async`: the parameter of an arrow function.
    AsyncName,
    Class,
    Static,
    Let,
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
    /// The outermost bracket first.
    stack: Vec<Open>,
    last: Last,
    /// A complete expression ends with the last token.
    operand: bool,
    /// A `/` after the last token divides.
    divides: bool,
    /// The last token ended a statement, or a member of an object or a class.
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

/// Whether `t`, on a new line, starts a statement when what stands before it is complete.
fn starts_statement(t: &Tok) -> bool {
    match t {
        Tok::Punct(p) => matches!(*p, "{" | "++" | "--" | "!" | "~"),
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
        self.stack.iter().filter_map(|o| o.paren).map(|at| at as usize)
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
            self.open(None, Inside::Expression, After::Template, meter)?;
        }
        Ok(())
    }

    /// The operators where the next token stands.
    fn words(&self) -> u8 {
        self.stack.last().map_or(self.words, |o| o.words)
    }

    fn open(&mut self, paren: Option<u32>, inside: Inside, after: After, meter: &Meter) -> Result<(), ParseError> {
        let words = self.words();
        let open = Open {
            paren,
            inside,
            after,
            conditions: 0,
            classes: 0,
            class_declared: false,
            words,
            own_words: words,
            arrow: None,
            method: 0,
            after_async: false,
        };
        Ok(meter.push(&mut self.stack, open, OPEN_BYTES)?)
    }

    /// Go over the token `t`. A template has to be read by the caller, who then calls `template`.
    pub fn next(&mut self, t: &Token, meter: &Meter) -> Result<Closed, ParseError> {
        let inside = self.stack.last().map_or(Inside::Expression, |o| o.inside);
        let last = std::mem::replace(&mut self.last, Last::Other);
        let operand = std::mem::replace(&mut self.operand, ends_operand(&t.tok, last == Last::Dot));
        let start = std::mem::replace(&mut self.start, false);
        let (function, body) = (self.function.take(), self.body.take());
        self.divides = self.operand;
        // Whether `t` begins a statement, if it is a token that can.
        let statement = inside == Inside::Statements && (start || (t.nl_before && (operand || last == Last::Jump)));
        if let (Last::Class, false) = (last, matches!(t.tok, Tok::Name { .. } | Tok::Punct("{"))) {
            // It was a property's name.
            self.top(|o| o.classes = o.classes.saturating_sub(1));
        }
        if statement && (start || starts_statement(&t.tok)) {
            self.top(Open::end_arrow);
        }
        if let (Some((_, words)), false) = (body, matches!(t.tok, Tok::Punct("{"))) {
            // An arrow function with no braces.
            self.top(|o| (o.words, o.arrow) = (words, Some(o.conditions)));
        }
        let after_async = matches!(last, Last::Async(_)) && !t.nl_before;
        let member = matches!(inside, Inside::Object | Inside::Class);
        if let (true, Last::Async(_)) = (member, last) {
            // `async` was a member's own name, unless the name follows.
            if !after_async || matches!(t.tok, Tok::Punct(p) if !matches!(p, "*" | "[" | "#")) {
                self.top(|o| o.method = 0);
            }
        }
        match &t.tok {
            Tok::Name { name, escaped: false } if last != Last::Dot => {
                self.function = function;
                // A member's name, or what stands before one.
                let key = member && (start || operand);
                let words = self.words();
                match name.as_str() {
                    "if" | "while" | "for" | "with" | "switch" => self.last = Last::Head,
                    "catch" => {
                        self.last = Last::Head;
                        self.start = true;
                    }
                    "await" if last == Last::Head => self.last = Last::Head,
                    "else" | "do" | "try" | "finally" => self.start = true,
                    "return" | "break" | "continue" | "debugger" => self.last = Last::Jump,
                    "await" if words & AWAIT != 0 && !key => (self.operand, self.divides) = (false, false),
                    // Its operand has to start on the same line.
                    "yield" if words & YIELD != 0 && !key => {
                        self.last = Last::Jump;
                        (self.operand, self.divides) = (false, false);
                    }
                    "async" if !after_async => {
                        self.last = Last::Async(statement);
                        if key {
                            self.top(|o| o.method = AWAIT);
                        }
                    }
                    "static" => self.last = Last::Static,
                    "let" => self.last = Last::Let,
                    // `for (a of b)`, but not `for (async of => {};;)` or `for (let of = 1;;)`
                    "of" if operand
                        && !after_async
                        && last != Last::Let
                        && self
                            .stack
                            .last()
                            .is_some_and(|o| o.paren.is_some() && o.after == After::Statement) =>
                    {
                        (self.operand, self.divides) = (false, false);
                    }
                    "function" if !key => {
                        let declared = match last {
                            Last::Async(began) if !t.nl_before => began,
                            _ => statement,
                        };
                        let params = if declared {
                            After::DeclarationParams
                        } else {
                            After::ExpressionParams
                        };
                        self.function = Some((params, if after_async { AWAIT } else { 0 }));
                    }
                    "class" if !key => {
                        self.last = Last::Class;
                        self.top(|o| {
                            o.classes += 1;
                            if o.classes == 1 {
                                o.class_declared = statement;
                            }
                        });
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
            Tok::Punct("*") => {
                self.function = function.map(|(params, words)| (params, words | YIELD));
                // (In a class this can be a multiplication; but there `yield` is never a name.)
                if member && (start || after_async || inside == Inside::Class) {
                    self.top(|o| o.method |= YIELD);
                }
            }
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
            Tok::Punct(";") => self.start = true,
            Tok::Punct(",") => {
                self.start = inside == Inside::Object;
                self.top(Open::end_arrow);
            }
            Tok::Punct("?") => self.top(|o| o.conditions += 1),
            Tok::Punct(":") => {
                let open = self.stack.last_mut();
                match open {
                    Some(o) if o.conditions > 0 => {
                        if o.arrow == Some(o.conditions) {
                            o.end_arrow();
                        }
                        o.conditions -= 1;
                    }
                    // A label or a `case`.
                    _ => self.start = inside == Inside::Statements,
                }
            }
            Tok::Punct("(") => {
                let (after, words) = match (function, last) {
                    (Some(function), _) => function,
                    (None, Last::Head) => (After::Statement, self.words()),
                    _ => (After::Operand, self.words()),
                };
                self.open(Some(t.start as u32), Inside::Expression, after, meter)?;
                self.top(|o| (o.words, o.own_words, o.after_async) = (words, words, after_async));
            }
            Tok::Punct("[") => self.open(None, Inside::Expression, After::Operand, meter)?,
            Tok::Punct("{") => {
                let mut words = self.words();
                let class = self
                    .stack
                    .last_mut()
                    .filter(|o| o.classes > 0 && (operand || last == Last::Class));
                let (inside, after) = if let Some((after, own)) = body {
                    words = own;
                    (Inside::Statements, after)
                } else if let Some(o) = class {
                    o.classes -= 1;
                    let declared = o.classes == 0 && o.class_declared;
                    (Inside::Class, if declared { After::Statement } else { After::Operand })
                } else if statement {
                    (Inside::Statements, After::Statement)
                } else {
                    match (inside, last) {
                        // The body of a method, or a static block.
                        (Inside::Object | Inside::Class, Last::Paren(_)) | (Inside::Class, Last::Static) => {
                            words = self.stack.last_mut().map_or(0, |o| std::mem::take(&mut o.method));
                            (Inside::Statements, After::Operand)
                        }
                        _ => (Inside::Object, After::Operand),
                    }
                };
                self.open(None, inside, after, meter)?;
                self.top(|o| (o.words, o.own_words) = (words, words));
                self.start = true;
            }
            Tok::Punct(p @ (")" | "]" | "}")) => return Ok(self.close(p)),
            _ => {}
        }
        Ok(Closed::Nothing)
    }

    fn top(&mut self, f: impl FnOnce(&mut Open)) {
        if let Some(o) = self.stack.last_mut() {
            f(o);
        }
    }

    /// Any closing bracket closes the last one open, whatever its kind; but only a `}` ends a substitution.
    fn close(&mut self, p: &str) -> Closed {
        let open = match self.stack.pop() {
            Some(o) if o.after == After::Template && p != "}" => {
                self.stack.push(o);
                return Closed::Nothing;
            }
            Some(o) => o,
            None => return Closed::Nothing,
        };
        if p == ")" {
            self.last = Last::Paren(open.after_async);
        }
        self.operand = matches!(open.after, After::Operand | After::Arrow);
        self.divides = open.after == After::Operand;
        self.start = open.after == After::Statement;
        self.body = match open.after {
            After::DeclarationParams => Some((After::Statement, open.own_words)),
            After::ExpressionParams => Some((After::Operand, open.own_words)),
            _ => None,
        };
        match open.paren {
            Some(at) => Closed::Paren(at as usize),
            None if open.after == After::Template => Closed::Substitution,
            None => Closed::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cost_of_an_open_bracket_is_not_an_under_estimate() {
        assert!(std::mem::size_of::<Open>() as u64 <= OPEN_BYTES);
    }
}
