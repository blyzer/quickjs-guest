//! `eval`: the text runs as code of its own. Called as an ordinary function ("indirect") it runs in
//! the global scope; a call written `eval(...)` ("direct") runs it in the scope of the call.

use super::code::EVAL_SPREAD;
use super::compile::compile_script;
use super::compile::eval::{compile_eval, EvalSite, GlobalDecls};
use super::text::Piece;
use super::units::Unit;
use super::{Argv, Vm, R};
use crate::arena::Handle;
use crate::atom::Atom;
use crate::budget::Meter;
use crate::heap::Heap;
use crate::shape::PropFlags;
use crate::stack;
use crate::syntax::ast::Program;
use crate::syntax::ParseContext;
use crate::value::{Str, Value};

impl Vm {
    pub(super) fn install_eval(&mut self) -> R<()> {
        self.realm.eval = Value::Object(self.method(self.global, "eval", 1, eval_fn)?);
        Ok(())
    }

    /// `Op::DirectEval`: when the callee on the stack is the intrinsic `eval`, evaluate its argument here,
    /// leave the value in place of the call, and return true.
    pub(super) fn direct_eval(&mut self, argc: u32, site: u32) -> R<bool> {
        let args = if argc == EVAL_SPREAD { 1 } else { argc as usize };
        let at = self.stack.len() - args - 2;
        match (self.stack[at], self.realm.eval) {
            (Value::Object(callee), Value::Object(eval)) if callee == eval => {}
            _ => return Ok(false),
        }
        let arg = match self.stack.get(at + 2) {
            Some(Value::Object(list)) if argc == EVAL_SPREAD => match self.heap.array_len(*list) {
                0 => Value::Undefined,
                _ => self.heap.array_get(*list, 0),
            },
            Some(v) => *v,
            None => Value::Undefined,
        };
        let v = match arg {
            Value::String(h) => {
                let unit = self.frames.last().expect("a frame").code.unit;
                let site = self.heap.units.get(unit).evals[site as usize].clone();
                self.eval_text(h, Some((&site, unit)))?
            }
            v => v,
        };
        self.stack.truncate(at);
        self.stack.push(v);
        Ok(true)
    }

    /// Run `text` (which the caller keeps rooted) as eval code and return its completion value. With a
    /// site, of the given unit, it runs there, in the scope of the running function; without one, in the global scope.
    fn eval_text(&mut self, text: Handle<Str>, site: Option<(&EvalSite, Handle<Unit>)>) -> R<Value> {
        self.nested(|vm| vm.eval_text_inner(text, site))
    }

    /// Run `f`, which runs code in a nested interpreter loop.
    #[inline]
    fn nested(&mut self, f: impl FnOnce(&mut Vm) -> R<Value>) -> R<Value> {
        if !self.may_call() {
            return Err(self.range_error("Maximum call stack size exceeded"));
        }
        // The text is compiled a level deeper too: what called it is on the stack by then.
        self.native_depth += 1;
        self.native_stack += stack::NATIVE_CALL;
        let r = f(self);
        self.native_depth -= 1;
        self.native_stack -= stack::NATIVE_CALL;
        r
    }

    /// The global function `evalScript(text)`, for a host that asks for it (`steps::Program::eval_script`): the text
    /// runs as a script of its own, whose `let` and `const` stay.
    pub(super) fn install_eval_script(&mut self) -> R<()> {
        self.method(self.global, "evalScript", 1, eval_script).map(|_| ())
    }

    fn eval_text_inner(&mut self, text: Handle<Str>, site: Option<(&EvalSite, Handle<Unit>)>) -> R<Value> {
        let (site, outer) = site.unzip();
        let source = self.source_text(&[Piece::Str(text)])?;
        let what = "a construct in eval source";
        let ctx = match site {
            Some(s) => {
                // Every text pays for the names in sight. The compiler charges more when it opens their scopes
                // again, but it never sees a text with a SyntaxError.
                self.heap.budget.charge(s.names() + s.long_names())?;
                s.context()
            }
            None => ParseContext::default(),
        };
        let compile = |heap: &mut Heap, p: &Program, m: &Meter| compile_eval(heap, p, m, site);
        let (compiled, decls) = self.compile_text(source, ctx, what, compile)?;
        self.check_global_decls(&decls)?;
        let module = self.running_module();
        self.with_loaded(compiled, module, outer, |vm, unit| {
            vm.make_global_decls(&decls)?;
            let env = site.and_then(|_| vm.frames.last().expect("a frame").env);
            vm.run_unit(unit, env)
        })
    }

    /// Whether the global scope can take the declarations of a script or of sloppy eval code. Nothing
    /// has been declared yet, so an error leaves no trace.
    pub(super) fn check_global_decls(&mut self, d: &GlobalDecls) -> R<()> {
        let names = d.lexical.len() + d.functions.len() + d.vars.len();
        self.heap.budget.charge(names as u64)?;
        let g = self.global;
        for &a in &d.lexical {
            let fixed = self.heap.get_own(g, a).is_some_and(|(_, f)| !f.configurable());
            if fixed || self.heap.get_own(self.global_lex, a).is_some() {
                let n = self.atom_text(a);
                return Err(self.syntax_error(&format!("Identifier '{n}' has already been declared")));
            }
        }
        for &a in d.functions.iter().chain(&d.vars) {
            if self.heap.get_own(self.global_lex, a).is_some() {
                let n = self.atom_text(a);
                return Err(self.syntax_error(&format!("Identifier '{n}' has already been declared")));
            }
        }
        for &a in &d.functions {
            let ok = match self.heap.get_own(g, a) {
                None => self.heap.is_extensible(g),
                Some((_, f)) => f.configurable() || (!f.accessor() && f.writable() && f.enumerable()),
            };
            if !ok {
                let n = self.atom_text(a);
                return Err(self.type_error(&format!("Cannot define global function '{n}'")));
            }
        }
        for &a in &d.vars {
            if self.heap.get_own(g, a).is_none() && !self.heap.is_extensible(g) {
                let n = self.atom_text(a);
                return Err(self.type_error(&format!("Cannot define global variable '{n}'")));
            }
        }
        Ok(())
    }

    /// Create the global variables of eval code, which `delete` can remove. The code itself gives the
    /// functions their values, before anything else in it runs.
    fn make_global_decls(&mut self, d: &GlobalDecls) -> R<()> {
        let g = self.global;
        let define = |vm: &mut Vm, a: Atom| vm.heap.define(g, a, Value::Undefined, PropFlags::DEFAULT);
        for &a in &d.functions {
            if self.heap.get_own(g, a).is_none_or(|(_, f)| f.configurable()) {
                define(self, a)?;
            }
        }
        for &a in &d.vars {
            if self.heap.get_own(g, a).is_none() {
                define(self, a)?;
            }
        }
        Ok(())
    }
}

/// `eval(x)` called as an ordinary function. Anything but a string is its own value.
fn eval_fn(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    match vm.arg(args, 0) {
        Value::String(h) => vm.eval_text(h, None),
        v => Ok(v),
    }
}

fn eval_script(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let h = vm.to_string(vm.arg(args, 0))?;
    vm.with_root(Value::String(h), |vm| {
        vm.nested(|vm| {
            let source = vm.source_text(&[Piece::Str(h)])?;
            let what = "a construct in a script";
            let (compiled, decls) = vm.compile_text(source, ParseContext::default(), what, compile_script)?;
            vm.check_global_decls(&decls)?;
            vm.exec_module(compiled)
        })
    })
}
