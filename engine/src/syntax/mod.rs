//! Source text to syntax tree: lexer, AST and parser.

mod ahead;
pub mod ast;
mod lexer;
mod parser;
mod source;

pub use lexer::{id_part, id_start};
pub use parser::{parse_module, parse_script, parse_text};
pub use source::{Source, HALF_BYTES};

use crate::budget::{Meter, Trap};
use ast::{Name, NameSet};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrKind {
    /// The program is not valid ECMAScript.
    Syntax,
    /// Nesting beyond the parser's limits.
    TooDeep,
    /// The meter ran out of fuel or memory.
    Stopped(Trap),
}

/// What surrounds a source text. The default is a plain script; direct `eval` describes the code that
/// calls it. The flags seed the outermost context only: a function in the text has its own.
/// `return` and `yield` are never operators at the top level of a text, and `await` only in a module's.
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
    pub private_names: Option<Rc<PrivateNames>>,
}

/// The private names of a class, and of the classes around it. Many texts can share it.
#[derive(Debug)]
pub struct PrivateNames {
    names: NameSet,
    outer: Option<Rc<PrivateNames>>,
}

/// Fuel for looking for a name in one class.
const PRIVATE_FUEL: u64 = 6;

impl PrivateNames {
    pub fn new(names: NameSet, outer: Option<Rc<PrivateNames>>) -> PrivateNames {
        PrivateNames { names, outer }
    }

    /// Whether one of the classes, from the innermost `class` outwards, declares `n`.
    fn declare(class: &Option<Rc<PrivateNames>>, n: &Name, meter: &Meter) -> Result<bool, Trap> {
        for class in std::iter::successors(class.as_deref(), |c| c.outer.as_deref()) {
            meter.step(PRIVATE_FUEL)?;
            if class.names.contains(n) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// The classes around one are let go in a loop: a chain can be longer than the native stack is deep.
impl Drop for PrivateNames {
    fn drop(&mut self) {
        let mut next = self.outer.take();
        while let Some(mut class) = next.and_then(|c| Rc::try_unwrap(c).ok()) {
            next = class.outer.take();
        }
    }
}

#[derive(Clone, Debug)]
pub struct ParseError {
    pub kind: ErrKind,
    pub msg: String,
    /// Character offset in the source.
    pub pos: usize,
}
