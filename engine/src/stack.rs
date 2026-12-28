//! One account of the native stack. Everything in the engine that calls itself for something a script
//! made (nested source text, a pattern, JSON, a callback called from a built-in) counts here, in bytes,
//! before it goes deeper, and all of it counts against one limit, because it all shares one stack.
//!
//! The bytes are fixed numbers, never a real stack address, so every target stops at the same depth.
//! They were measured on wasm32, whose default stack is 1 MiB, by painting the stack of the probe
//! and nesting each construct (`corpus/determinism/nesting.js` has the shapes), and rounded up by a tenth
//! or so. A wasm engine keeps part of each frame on a stack of its own, about as large, and how large depends
//! on its version; where that part was the larger one (JSON, `flat`, static blocks), the number is for the worst of
//! Node 20, 22 and 24 with everything optimized. x86-64 needs 1.5 MiB for what fits here.
//! wasm64 needs 1.3 MiB, more than its default stack, so an embedder has to give it 2 (`probe/build.rs`).
//! `tools/stack.mjs` measures the worst case again.
//!
//! [`LIMIT`] leaves a fifth of the stack for what is not counted: the frames around the machine, the
//! functions called at the bottom, and the change in frame sizes from one build to the next.

pub const LIMIT: u32 = 840_000;

/// A call from native code back into a script, with the built-in that makes it.
pub const NATIVE_CALL: u32 = 4400;
/// The making of a session, which a host may ask for while another one runs.
pub const NEW_SESSION: u32 = 20_000;
/// A bound function called by a script, which calls its target from native code.
pub const INDIRECT_CALL: u32 = 2700;
/// An operation on a proxy whose target may be another proxy.
pub const PROXY: u32 = 600;
/// A level of `Array.prototype.flat`.
pub const FLATTEN: u32 = 370;
/// An object or array inside another in `JSON.parse` and `JSON.stringify`.
pub const JSON_VALUE: u32 = 600;

// The parser. An expression in parentheses is an assignment, a binary expression, a unary one, an operand
// and a primary expression, 2,690 bytes in all; the others stand for what each construct adds.
pub const ITEM: u32 = 500;
pub const STATEMENT: u32 = 880;
pub const IF: u32 = 100;
pub const FOR: u32 = 570;
pub const TRY: u32 = 460;
pub const SWITCH: u32 = 160;
pub const FUNCTION: u32 = 1000;
pub const CLASS: u32 = 1100;
/// A `static { }` block, on top of its class.
pub const STATIC_BLOCK: u32 = 900;
pub const PATTERN: u32 = 840;
pub const ASSIGN: u32 = 840;
pub const CONDITIONAL: u32 = 400;
pub const BINARY: u32 = 390;
pub const UNARY: u32 = 440;
pub const OPERAND: u32 = 850;
pub const PRIMARY: u32 = 170;
pub const NEW: u32 = 450;
pub const ARRAY: u32 = 290;
pub const OBJECT: u32 = 520;
/// The expression in a computed key of an object literal or a pattern, on top of those.
pub const COMPUTED_KEY: u32 = 550;
/// The same in a pattern that declares, such as a parameter: the function around it takes more than its number.
pub const PATTERN_KEY: u32 = 750;
pub const TEMPLATE: u32 = 310;
pub const DEFAULT: u32 = 320;

/// A level of the compiler: any statement, expression, pattern, function or class.
pub const COMPILE: u32 = 900;

/// A group, lookaround or nested class of a regular expression.
pub const PATTERN_GROUP: u32 = 650;
