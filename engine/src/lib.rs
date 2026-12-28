//! fabric-engine: the foundation of a Rust JavaScript engine.
//!
//! M0 is the substrate every later milestone stands on, plus the harnesses that
//! measure it: an arena heap with a precise collector, interned atoms, flat and
//! rope strings, hidden-class shapes, and deterministic fuel and memory
//! accounting. [`lang`] is a deliberately tiny evaluator so the harnesses have
//! something to run; it is replaced by the real interpreter in M1.
#![forbid(unsafe_code)]

pub mod arena;
pub mod atom;
pub mod bigint;
pub mod budget;
pub mod chars;
pub mod float16;
pub mod heap;
pub mod index;
pub mod lang;
pub mod num;
pub mod numfmt;
pub mod regexp;
pub mod selftest;
pub mod session;
pub mod shape;
pub mod stack;
pub mod syntax;
pub mod unicode;
pub mod value;
pub mod vm;
