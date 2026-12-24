//! Source text to syntax tree: lexer, AST and parser.

pub mod ast;
mod lexer;
mod parser;

pub use parser::{parse_script, parse_text};

use crate::budget::Trap;
use crate::chars::DetSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrKind {
    /// The program is not valid ECMAScript.
    Syntax,
    /// The program uses a construct a later milestone implements.
    Unsupported,
    /// Nesting beyond the parser's limits.
    TooDeep,
    /// The meter ran out of fuel or memory.
    Stopped(Trap),
}

/// What surrounds a source text. The default is a plain script; direct `eval` describes the code that
/// calls it. The flags seed the outermost context only: a function in the text has its own.
/// `return`, `yield` and `await` are never operators at the top level of a text.
#[derive(Clone, Debug, Default)]
pub struct ParseContext {
    /// Start in strict mode.
    pub strict: bool,
    /// `new.target` is allowed.
    pub new_target: bool,
    /// 0: `super.x` is not allowed; 1: in an object literal method (not built); 2: in a class.
    pub super_prop: u8,
    /// `super(...)` is allowed.
    pub super_call: bool,
    /// Inside a class field's initializer: `arguments` is a SyntaxError.
    pub in_field: bool,
    /// The private names (each with its `#`) of the classes around the text.
    pub private_names: DetSet<ast::Name>,
}

#[derive(Clone, Debug)]
pub struct ParseError {
    pub kind: ErrKind,
    pub msg: String,
    /// Character offset in the source.
    pub pos: usize,
}
