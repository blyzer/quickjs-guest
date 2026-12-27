//! Compiling `using`. A scope that declares one runs like the block of a `try` whose `finally` disposes what the
//! scope holds, last first. What there is to dispose is in an object that no script sees, in a frame slot
//! (`vm::dispose`), and the `finally` is a loop here: the methods are called, and what `await using` waits for is
//! awaited, by ordinary instructions.

use super::*;

/// A scope with a `using`, from its start to its end.
pub(super) struct Disposal {
    table: u32,
    entry: Label,
    handler: Label,
    awaits: bool,
    /// The slot of the scope around it.
    outer: u32,
}

impl Compiler<'_> {
    /// Compile the statements of a scope, and the end of what they declare with `using`.
    pub(super) fn stmts_disposing(&mut self, stmts: &[Stmt]) -> CR<()> {
        self.meter.step(stmts.len() as u64 >> 3)?;
        let mut using = None;
        for s in stmts {
            match s {
                Stmt::Var(VarKind::AwaitUsing, _) => using = Some(VarKind::AwaitUsing),
                Stmt::Var(VarKind::Using, _) if using.is_none() => using = Some(VarKind::Using),
                _ => {}
            }
        }
        let disposal = self.begin_disposal(using, false)?;
        self.stmts(stmts)?;
        self.end_disposal(disposal);
        Ok(())
    }

    /// Start a scope that disposes at its end, if it declares with `using`. `value`: the value of its variable is
    /// on top of the stack.
    #[inline(never)]
    pub(super) fn begin_disposal(&mut self, using: Option<VarKind>, value: bool) -> CR<Option<Disposal>> {
        let Some(using) = using else {
            return Ok(None);
        };
        let slot = self.alloc_slot();
        self.emit(Op::Undef);
        self.emit(Op::InitLocal(slot));
        let f = self.stack.last_mut().expect("a function is being compiled");
        let outer = std::mem::replace(&mut f.resources, slot);
        let table = f.fin_tables.len() as u32;
        self.meter.push(&mut f.fin_tables, Vec::new(), FIN_TABLE_BYTES)?;
        let (entry, handler) = (self.label(), self.label());
        self.f().ctl.push(Ctl::FinTry { table, entry });
        self.emit(if value {
            Op::TryEnterBelow(handler)
        } else {
            Op::TryEnter(handler)
        });
        self.f().ctl.push(Ctl::Try);
        Ok(Some(Disposal {
            table,
            entry,
            handler,
            awaits: using == VarKind::AwaitUsing,
            outer,
        }))
    }

    /// Add the value on top of the stack, which stays there, to what the scope disposes.
    pub(super) fn add_resource(&mut self, kind: VarKind) {
        let slot = self.f().resources;
        self.emit(Op::GetLocal(slot));
        self.emit(Op::Dispose(if kind == VarKind::AwaitUsing {
            DISPOSE_ADD_ASYNC
        } else {
            DISPOSE_ADD
        }));
        self.emit(Op::InitLocal(slot));
    }

    #[inline(never)]
    pub(super) fn end_disposal(&mut self, disposal: Option<Disposal>) {
        let Some(d) = disposal else { return };
        let slot = std::mem::replace(&mut self.f().resources, d.outer);
        self.f().ctl.pop(); // the handler
        self.f().ctl.pop(); // the `finally`
        self.emit(Op::TryLeave);
        self.emit(Op::Undef);
        self.emit(Op::Num(KIND_NORMAL as f64));
        self.emit(Op::Jump(d.entry));
        self.bind(d.handler);
        self.emit(Op::Num(KIND_THROW as f64));
        // From here the stack holds how the scope ended: a value and its kind.
        self.bind(d.entry);
        let (threw, done) = (self.label(), self.label());
        self.emit(Op::TryEnter(threw));
        self.emit(Op::GetLocal(slot));
        self.emit(Op::Dispose(DISPOSE_NEXT));
        self.emit(Op::JumpIfFalse(done));
        self.emit(Op::Call(0));
        if d.awaits {
            let skip = self.label();
            self.emit(Op::GetLocal(slot));
            self.emit(Op::Dispose(DISPOSE_AWAITS));
            self.emit(Op::JumpIfFalse(skip));
            self.emit_await();
            self.bind(skip);
        }
        self.emit(Op::Pop);
        self.emit(Op::TryLeave);
        self.emit(Op::Jump(d.entry));
        self.bind(threw);
        self.emit(Op::Dispose(DISPOSE_THREW));
        self.emit(Op::Jump(d.entry));
        self.bind(done);
        self.emit(Op::TryLeave);
        self.emit(Op::Pop);
        self.emit(Op::Pop);
        self.emit(Op::EndFinally(d.table));
    }
}
