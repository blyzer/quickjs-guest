//! Values and the heap cells they point at.

use crate::arena::Handle;
use crate::chars::Chars;
use crate::shape::Shape;
use std::rc::Rc;

#[derive(Clone, Copy, Debug)]
pub enum Value {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(Handle<Str>),
    Object(Handle<Obj>),
}

pub const STR_BASE: u64 = 24;
pub const ROPE_NODE: u64 = 16;
pub const OBJ_BASE: u64 = 32;
pub const SLOT_BYTES: u64 = 16;
/// Longest string, in code units.
pub const MAX_STRING_LEN: usize = (1 << 30) - 1;
/// Concatenations shorter than this are copied; longer ones become rope nodes.
pub const ROPE_THRESHOLD: usize = 32;

pub enum StrRepr {
    Flat(Rc<Chars>),
    Rope { left: Handle<Str>, right: Handle<Str> },
}

pub struct Str {
    pub len: u32,
    pub repr: StrRepr,
}

impl Str {
    pub fn size(&self) -> u64 {
        match &self.repr {
            StrRepr::Flat(c) => STR_BASE + c.byte_size(),
            StrRepr::Rope { .. } => STR_BASE + ROPE_NODE,
        }
    }
}

pub struct Obj {
    pub shape: Handle<Shape>,
    pub slots: Vec<Value>,
    pub proto: Option<Handle<Obj>>,
    pub extensible: bool,
}

impl Obj {
    pub fn size(&self) -> u64 {
        OBJ_BASE + SLOT_BYTES * self.slots.len() as u64
    }
}

impl Value {
    pub fn is_undefined(&self) -> bool {
        matches!(self, Value::Undefined)
    }
}
