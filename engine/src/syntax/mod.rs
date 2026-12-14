//! Source text to syntax tree: lexer, AST and parser.

pub mod ast;
mod lexer;
mod parser;

pub use parser::parse_script;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrKind {
    /// The program is not valid ECMAScript.
    Syntax,
    /// The program uses a construct a later milestone implements.
    Unsupported,
    /// Nesting beyond the parser's limits.
    TooDeep,
}

#[derive(Clone, Debug)]
pub struct ParseError {
    pub kind: ErrKind,
    pub msg: String,
    /// Character offset in the source.
    pub pos: usize,
}
