//! What a look-ahead knows about the tokens it goes over without parsing them: the brackets open, and
//! whether a `/` that comes next divides or starts a regular expression.
//!
//! After most tokens the token itself tells. After a `}` it depends on what the `{` began: a `/` divides an
//! object or a function expression, and starts a regular expression after a block or a declaration; and a `{`
//! begins a block only where a statement can start. So this follows where statements start: after `;`, a
//! block, the head of an `if`, a label, and at a new line after a complete expression. It is right for every
//! valid program but one kind: `await` and `yield` are taken for ordinary names, so a regular expression
//! right after one of them is not seen.

use super::lexer::{Tok, Token};
use super::parser::KEYWORDS;
use super::ParseError;
use crate::budget::Meter;

/// What the counted storage of a look-ahead costs for each open bracket.
const OPEN_BYTES: u64 = 24;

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
    Class,
    Static,
    /// A `)`.
    Paren,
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
    /// After `function` and until its `(`: what its parameters are.
    function: Option<After>,
    /// The next `{` begins the body of a function, and this comes after it.
    body: Option<After>,
}

/// Whether an expression can end with `t`, a bracket aside. `property`: a name here is a property's.
fn ends_operand(t: &Tok, property: bool) -> bool {
    match t {
        Tok::Punct(p) => matches!(*p, "++" | "--"),
        Tok::Name { name, escaped } => {
            *escaped
                || property
                || !KEYWORDS.contains(&name.as_str())
                || matches!(name.as_str(), "this" | "super" | "null" | "true" | "false")
        }
        _ => true,
    }
}

impl Ahead {
    pub fn new() -> Ahead {
        Ahead {
            stack: Vec::new(),
            last: Last::Other,
            operand: false,
            divides: false,
            start: false,
            function: None,
            body: None,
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

    fn open(&mut self, paren: Option<u32>, inside: Inside, after: After, meter: &Meter) -> Result<(), ParseError> {
        let open = Open {
            paren,
            inside,
            after,
            conditions: 0,
            classes: 0,
            class_declared: false,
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
        match &t.tok {
            Tok::Name { name, escaped: false } if last != Last::Dot => {
                self.function = function;
                // A member's name, or what stands before one.
                let key = matches!(inside, Inside::Object | Inside::Class) && (start || operand);
                match name.as_str() {
                    "if" | "while" | "for" | "with" | "switch" => self.last = Last::Head,
                    "catch" => {
                        self.last = Last::Head;
                        self.start = true;
                    }
                    "await" if last == Last::Head => self.last = Last::Head,
                    "else" | "do" | "try" | "finally" => self.start = true,
                    "return" | "break" | "continue" | "debugger" => self.last = Last::Jump,
                    "async" => self.last = Last::Async(statement),
                    "static" => self.last = Last::Static,
                    // `for (a of b)`
                    "of" if operand && self.stack.last().is_some_and(|o| o.after == After::Statement) => {
                        (self.operand, self.divides) = (false, false);
                    }
                    "function" if !key => {
                        let declared = match last {
                            Last::Async(began) if !t.nl_before => began,
                            _ => statement,
                        };
                        self.function = Some(if declared {
                            After::DeclarationParams
                        } else {
                            After::ExpressionParams
                        });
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
                    _ => {}
                }
            }
            Tok::Name { .. } => self.function = function,
            Tok::Punct("*") => self.function = function,
            Tok::Punct("." | "?." | "#") => self.last = Last::Dot,
            Tok::Punct("=>") => self.body = Some(After::Arrow),
            Tok::Punct(";") => self.start = true,
            Tok::Punct(",") => self.start = inside == Inside::Object,
            Tok::Punct("?") => self.top(|o| o.conditions += 1),
            Tok::Punct(":") => {
                let open = self.stack.last_mut();
                match open {
                    Some(o) if o.conditions > 0 => o.conditions -= 1,
                    // A label or a `case`.
                    _ => self.start = inside == Inside::Statements,
                }
            }
            Tok::Punct("(") => {
                let after = match (function, last) {
                    (Some(params), _) => params,
                    (None, Last::Head) => After::Statement,
                    _ => After::Operand,
                };
                self.open(Some(t.start as u32), Inside::Expression, after, meter)?;
            }
            Tok::Punct("[") => self.open(None, Inside::Expression, After::Operand, meter)?,
            Tok::Punct("{") => {
                let class = self
                    .stack
                    .last_mut()
                    .filter(|o| o.classes > 0 && (operand || last == Last::Class));
                let (inside, after) = if let Some(after) = body {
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
                        (Inside::Object | Inside::Class, Last::Paren) | (Inside::Class, Last::Static) => {
                            (Inside::Statements, After::Operand)
                        }
                        _ => (Inside::Object, After::Operand),
                    }
                };
                self.open(None, inside, after, meter)?;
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
            self.last = Last::Paren;
        }
        self.operand = matches!(open.after, After::Operand | After::Arrow);
        self.divides = open.after == After::Operand;
        self.start = open.after == After::Statement;
        self.body = match open.after {
            After::DeclarationParams => Some(After::Statement),
            After::ExpressionParams => Some(After::Operand),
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
