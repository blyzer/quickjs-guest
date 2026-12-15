//! The register-VM spike. See `docs/reg-spike.md` for what it measures and what
//! it found. Everything here is behind the `spike` cargo feature; with it off
//! the engine is exactly the stack machine. This directory can be deleted.
//!
//! Three ways to run the same bytecode, chosen per machine by [`set_mode`]:
//!
//! * `Stack`: the shipped interpreter, unchanged.
//! * `Fused`: the same interpreter after a peephole pass of superinstructions
//!   (`vm/fuse.rs`, now also the shipped default). This was the control: the cheap
//!   stack-machine fixes.
//! * `Reg`: functions lowered to register code (`lower.rs`) and run by `run.rs`.
//!   A function that cannot be lowered keeps running on the stack interpreter,
//!   and the two kinds of frame call each other freely.

pub mod ir;
pub mod lower;
mod run;

pub use ir::RegCode;

use crate::vm::code::Code;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Stack = 0,
    Fused = 1,
    Reg = 2,
}

/// Process-wide, so a harness that runs programs on worker threads sees it too.
static MODE: AtomicU8 = AtomicU8::new(1);

thread_local! {
    static LAST_DISPATCH: Cell<u64> = const { Cell::new(0) };
    static LOWER: RefCell<LowerStats> = RefCell::new(LowerStats::default());
}

/// The mode every machine created after this call on this thread starts in.
pub fn set_mode(m: Mode) {
    MODE.store(m as u8, Ordering::Relaxed);
}

pub fn mode() -> Mode {
    match MODE.load(Ordering::Relaxed) {
        1 => Mode::Fused,
        2 => Mode::Reg,
        _ => Mode::Stack,
    }
}

/// Instructions dispatched by the last `Vm::run` on this thread (needs `spike_count`).
pub fn last_dispatches() -> u64 {
    LAST_DISPATCH.with(|c| c.get())
}

thread_local! {
    static LAST_HIST: RefCell<(Vec<(String, u64)>, Vec<(String, u64)>)> = const { RefCell::new((Vec::new(), Vec::new())) };
}

#[cfg(feature = "spike_count")]
pub(crate) fn set_last_hist(vm: &crate::vm::Vm) {
    let mut a: Vec<(String, u64)> = vm.hist.values().cloned().collect();
    let mut b: Vec<(String, u64)> = vm.rhist.values().cloned().collect();
    a.sort_by(|x, y| y.1.cmp(&x.1));
    b.sort_by(|x, y| y.1.cmp(&x.1));
    LAST_HIST.with(|h| *h.borrow_mut() = (a, b));
}

/// Dispatch counts per instruction kind of the last run: (stack ops, register ops).
pub fn last_hist() -> (Vec<(String, u64)>, Vec<(String, u64)>) {
    LAST_HIST.with(|h| h.borrow().clone())
}

pub(crate) fn set_last_dispatches(n: u64) {
    LAST_DISPATCH.with(|c| c.set(n));
}

/// How many functions lowered, and why the others did not.
#[derive(Default, Clone, Debug)]
pub struct LowerStats {
    pub lowered: u32,
    pub unsupported: BTreeMap<&'static str, u32>,
}

pub fn take_lower_stats() -> LowerStats {
    LOWER.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

pub(crate) fn lower_code(code: &Code) -> Option<std::rc::Rc<RegCode>> {
    match lower::lower(code) {
        Ok(rc) => {
            LOWER.with(|l| l.borrow_mut().lowered += 1);
            Some(std::rc::Rc::new(rc))
        }
        Err(lower::Unsupported(why)) => {
            LOWER.with(|l| *l.borrow_mut().unsupported.entry(why).or_insert(0) += 1);
            None
        }
    }
}

/// Both listings of a program, for `jsr --dump`.
pub fn dump(source: &str) -> String {
    use crate::budget::Budget;
    use crate::syntax::parse_script;
    use crate::vm::{compile, Vm};
    use std::fmt::Write;
    let mut out = String::new();
    let Ok(mut vm) = Vm::new(Budget::new(u64::MAX, 1 << 30)) else {
        return out;
    };
    let Ok(program) = parse_script(source, false) else {
        return "parse error".into();
    };
    let Ok(module) = compile::compile_program(&mut vm.heap, &program) else {
        return "compile error".into();
    };
    for (i, c) in module.codes.iter().enumerate() {
        let _ = writeln!(out, "== code {i}: {} stack ops, {} locals", c.ops.len(), c.nlocals);
        for (pc, op) in c.ops.iter().enumerate() {
            let _ = writeln!(out, "  {pc:4}  {op:?}");
        }
        match lower::lower(c) {
            Ok(rc) => {
                let _ = writeln!(out, "-- register code: {} ops, {} registers", rc.ops.len(), rc.nregs);
                for (pc, op) in rc.ops.iter().enumerate() {
                    let _ = writeln!(out, "  {pc:4}  {op:?}");
                }
            }
            Err(e) => {
                let _ = writeln!(out, "-- not lowered: {}", e.0);
            }
        }
    }
    out
}
