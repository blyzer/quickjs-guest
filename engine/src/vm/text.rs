//! Source text that arrives while a script runs, and the host's own scripts: the one way from text to
//! loaded code. Every step is charged as it goes and stops in the middle when a limit is reached, since
//! the text can be anything a script can build.

use super::compile::CompileError;
use super::units::source_bytes;
use super::{code::Module, Ex, Vm, R, SOURCE_CHAR_BYTES};
use crate::arena::Handle;
use crate::budget::{Budget, Meter, Trap};
use crate::chars::Units;
use crate::heap::Heap;
use crate::syntax::ast::Program;
use crate::syntax::{parse_text, ErrKind, ParseContext, ParseError, Source, HALF_BYTES};
use crate::value::Str;
use std::rc::Rc;

/// A part of a source text: fixed text, or a string of the script's.
pub(super) enum Piece<'a> {
    Text(&'a str),
    Str(Handle<Str>),
}

/// Compiled code with the text it came from, not in the machine yet (see `Vm::with_loaded`).
pub(super) struct Compiled {
    pub module: Module,
    pub source: Rc<Source>,
}

impl Vm {
    /// The characters of `pieces`, one after another. The copy is
    /// charged; the bytes are counted from `compile_source` on. The strings are rooted by the caller.
    pub(super) fn source_text(&mut self, pieces: &[Piece]) -> R<Source> {
        let units: u64 = pieces
            .iter()
            .map(|p| match p {
                Piece::Text(t) => t.len() as u64,
                Piece::Str(h) => u64::from(self.heap.str_len(*h)),
            })
            .sum();
        self.heap.budget.charge(1 + Budget::copy_fuel(units))?;
        let mut halves = 0;
        for p in pieces {
            if let Piece::Str(h) = p {
                self.flatten_in_room(*h)?;
                let text = self.heap.flat(*h)?;
                if let Units::Utf16(u) = text.view() {
                    self.heap.budget.charge(Budget::read_fuel(u.len() as u64))?;
                    halves += Source::halves_in(u);
                }
            }
        }
        let bytes = units.saturating_mul(SOURCE_CHAR_BYTES) + halves as u64 * HALF_BYTES;
        self.make_room(bytes);
        self.heap.budget.check_fits(bytes)?;
        let mut out = Source::with_capacity(units as usize, halves);
        for p in pieces {
            match p {
                Piece::Text(t) => out.push_str(t),
                Piece::Str(h) => match self.heap.flat(*h)?.view() {
                    Units::Latin1(b) => out.push_latin1(b),
                    Units::Utf16(u) => out.push_utf16(u),
                },
            }
        }
        Ok(out)
    }

    /// Parse `source` and compile it with `compile`, which gets the heap (for atoms), the tree and the
    /// meter to hand to the compiler, and may return something of its own next to the module. The
    /// syntax tree and everything else held on the way are counted against the memory limit while they
    /// exist and given back at the end, whatever the result.
    ///
    /// Nothing is added to the machine: `with_loaded` does that. No collection may run before, as nothing keeps
    /// the names in the code.
    pub(super) fn compile_source<T>(
        &mut self,
        source: Source,
        ctx: ParseContext,
        compile: impl Fn(&mut Heap, &Program, &Meter) -> Result<(Module, T), CompileError>,
    ) -> Result<(Compiled, T), CompileError> {
        self.compile_in_room(source, |s, m| parse_text(s, ctx.clone(), m), compile)
    }

    /// `compile_source` with any parser. A text is not refused for want of memory because garbage was in the
    /// way: then it is compiled once more, and paid for once more, after a collection. All that the first time
    /// left behind are names, which that collection frees.
    fn compile_in_room<P, T>(
        &mut self,
        mut source: Source,
        parse: impl Fn(Rc<Source>, &Meter) -> Result<P, ParseError>,
        compile: impl Fn(&mut Heap, &P, &Meter) -> Result<(Module, T), CompileError>,
    ) -> Result<(Compiled, T), CompileError> {
        // It is counted by its length.
        source.shrink_to_fit();
        let source = Rc::new(source);
        let r = self.compile_tree(source.clone(), &parse, &compile);
        // The text is not in the budget between the two. It is no more than it was then, and there.
        if matches!(r, Err(CompileError::Trap(Trap::OutOfMemory))) && self.collect_for_retry() {
            return self.compile_tree(source, parse, compile);
        }
        r
    }

    /// One try at `compile_in_room`.
    fn compile_tree<P, T>(
        &mut self,
        source: Rc<Source>,
        parse: impl FnOnce(Rc<Source>, &Meter) -> Result<P, ParseError>,
        compile: impl FnOnce(&mut Heap, &P, &Meter) -> Result<(Module, T), CompileError>,
    ) -> Result<(Compiled, T), CompileError> {
        let meter = self.open_meter();
        let r = self.compile_metered(source, parse, compile, &meter);
        // A limit reached on the way decides the result, even if the code that met it went on.
        self.heap.budget.close_meter(&meter)?;
        r
    }

    fn compile_metered<P, T>(
        &mut self,
        source: Rc<Source>,
        parse: impl FnOnce(Rc<Source>, &Meter) -> Result<P, ParseError>,
        compile: impl FnOnce(&mut Heap, &P, &Meter) -> Result<(Module, T), CompileError>,
        meter: &Meter,
    ) -> Result<(Compiled, T), CompileError> {
        meter.hold(source_bytes(&source))?;
        let program = parse(source.clone(), meter).map_err(|e| match e.kind {
            ErrKind::Syntax => CompileError::Syntax(e.msg),
            ErrKind::TooDeep => CompileError::Trap(Trap::TooDeep),
            ErrKind::Stopped(t) => CompileError::Trap(t),
        })?;
        self.heap.budget.settle(meter)?;
        let (module, extra) = compile(&mut self.heap, &program, meter)?;
        Ok((Compiled { module, source }, extra))
    }

    /// `compile_source` for text a script hands to a built-in (`what` names it for a construct the
    /// engine does not support): a syntax error is a `SyntaxError` the script can catch, and text
    /// nested too deeply a `RangeError`, like calls nested too deeply. Running out of fuel or memory
    /// still ends the run.
    pub(super) fn compile_text<T>(
        &mut self,
        source: Source,
        ctx: ParseContext,
        what: &'static str,
        compile: impl Fn(&mut Heap, &Program, &Meter) -> Result<(Module, T), CompileError>,
    ) -> R<(Compiled, T)> {
        self.compile_parsed(source, |s, m| parse_text(s, ctx.clone(), m), what, compile)
    }

    /// `compile_text` with any parser.
    pub(super) fn compile_parsed<P, T>(
        &mut self,
        source: Source,
        parse: impl Fn(Rc<Source>, &Meter) -> Result<P, ParseError>,
        what: &'static str,
        compile: impl Fn(&mut Heap, &P, &Meter) -> Result<(Module, T), CompileError>,
    ) -> R<(Compiled, T)> {
        self.compile_in_room(source, parse, compile).map_err(|e| match e {
            CompileError::Syntax(m) => self.syntax_error(&m),
            CompileError::Unsupported(_) => Ex::Unsupported(what),
            CompileError::Trap(Trap::TooDeep) => self.range_error("Maximum call stack size exceeded"),
            CompileError::Trap(t) => Ex::Trap(t),
        })
    }
}
