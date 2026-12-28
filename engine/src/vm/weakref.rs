//! `WeakRef` and `FinalizationRegistry`.
//!
//! What the specification leaves to the host is *when* the collector runs, and a program can see
//! that: `deref` answers `undefined` once the target is gone, and a cleanup callback runs only
//! after a target is. On this engine both are a function of the program alone:
//!
//! * A collection runs only where the interpreter checks `Heap::should_collect`, which depends on
//!   the bytes the program has allocated in the fixed cost model (never on `size_of`, an address
//!   or a clock). The same program therefore collects at the same instruction on every platform,
//!   and what a collection finds dead is the same everywhere. `tools/determinism.mjs` runs
//!   programs that watch it.
//! * `WeakRef` and `deref` follow `KeepDuringJob`: an object that was made a `WeakRef`'s target, or
//!   that `deref` returned, is held until the host calls `ClearKeptObjects`. This machine's host
//!   (`Vm::run_jobs`) does that when the script is done and after every job, so within one
//!   synchronous run a target that was seen cannot vanish, and `deref` answers the same thing
//!   twice in a row. (The list is a set: asking again costs nothing.)
//! * A cell of a registry whose target died is not called back from inside the collector or the
//!   instruction that triggered it. The collector marks the cell (target `Empty`) and puts its
//!   registry on a list; the machine moves it to `cleanup_queue` right after the collection, and
//!   `run_jobs` runs one registry's due cells as one job when no promise job is waiting. The order
//!   is the order of the queue, then the order of registration. Callbacks are held by their
//!   registry, so they and their held values live until the job has run them.
//!
//! A symbol target is held, never cleared: the collector has no weak edge to an atom (the same is
//! true of a symbol key of a `WeakMap`), which the specification permits. `cleanupSome` is a
//! stage 2 proposal and is not provided.

use super::{Argv, Ex, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::heap::shrink_spare;
use crate::shape::PropFlags;
use crate::value::{list_step, Class, FinCell, FinReg, Obj, Value, FIN_CELL_BYTES, KEPT_BYTES};

const CONFIG: PropFlags = PropFlags(PropFlags::CONFIGURABLE);

/// Fuel one registry cleanup job costs, and one cell it visits, on top of the callbacks' own.
const CLEANUP_FUEL: u64 = 8;

impl Vm {
    pub(super) fn install_weakref(&mut self) -> R<()> {
        let tag = self.realm.sym.to_string_tag;
        let op = self.realm.object_proto;

        let wp = self.heap.new_object(Some(op))?;
        let weak_ref = self.constructor("WeakRef", 1, weak_ref_ctor, wp)?;
        self.mark_lazy(weak_ref);
        self.realm.weak_ref_proto = Value::Object(wp);
        self.method(wp, "deref", 0, weak_ref_deref)?;
        let t = self.new_str("WeakRef")?;
        self.heap.define(wp, tag, t, CONFIG)?;

        let fp = self.heap.new_object(Some(op))?;
        let fin_reg = self.constructor("FinalizationRegistry", 1, fin_reg_ctor, fp)?;
        self.mark_lazy(fin_reg);
        self.realm.fin_reg_proto = Value::Object(fp);
        for (name, len, f) in [
            ("register", 2, fin_reg_register as NativeFn),
            ("unregister", 1, fin_reg_unregister),
        ] {
            self.method(fp, name, len, f)?;
        }
        let t = self.new_str("FinalizationRegistry")?;
        self.heap.define(fp, tag, t, CONFIG)?;
        Ok(())
    }

    /// `AddToKeptObjects`: `o` is held until `clear_kept`.
    fn keep_during_job(&mut self, o: Handle<Obj>) -> R<()> {
        if !self.kept_set.contains(&o) {
            if self.kept_set.len() == self.kept_set.capacity() {
                // A place is an item and a byte.
                self.heap.check_real(4 * 9 * self.kept_set.len() as u64)?;
            }
            self.heap.budget.one_more(&mut self.kept)?;
            self.kept_set.insert(o);
            self.heap.alloc_charge(KEPT_BYTES)?;
            self.kept.push(o);
        }
        Ok(())
    }

    /// `ClearKeptObjects`.
    pub(crate) fn clear_kept(&mut self) {
        if self.kept.is_empty() {
            return;
        }
        self.heap.budget.release(KEPT_BYTES * self.kept.len() as u64);
        if self.kept.len() > 64 {
            (self.kept, self.kept_set) = Default::default();
        } else {
            self.kept.clear();
            self.kept_set.clear();
        }
    }

    /// Take what the collector that just ran found dead, and queue it. Called before anything
    /// allocates, so the registries it names are still the ones the collector marked.
    pub(super) fn queue_dead_registries(&mut self) {
        for r in self.heap.take_dead_registries() {
            self.cleanup_queue.push_back(r);
        }
    }

    /// One cleanup job: `CleanupFinalizationRegistry` on `reg`. Each due cell is removed, then its
    /// held value is handed to the callback; a throwing callback ends the job (its error is the
    /// host's to report, and there is no channel for it), and the registry goes back on the queue
    /// if cells are still due.
    pub(super) fn run_cleanup(&mut self, reg: Handle<Obj>) -> R<()> {
        self.heap.budget.charge(CLEANUP_FUEL)?;
        let keep = self.temp_roots.len();
        self.temp_roots.push(Value::Object(reg));
        let r = self.cleanup_cells(reg);
        self.temp_roots.truncate(keep);
        // The cells handed to the callback were only marked spent, so the walk above stays linear
        // (removing each from the middle of the list would be quadratic work that fuel never saw).
        // Drop them now, and charge for the pass.
        let len = match self.heap.class_mut(reg) {
            Class::FinReg(f) => f.cells.len() as u64,
            _ => 0,
        };
        let compact = self.heap.budget.charge(len);
        let mut freed = 0;
        let again = match self.heap.class_mut(reg) {
            Class::FinReg(f) => {
                let before = f.bytes();
                f.cells.retain(|c| !c.is_spent());
                freed = before - f.bytes();
                shrink_spare(&mut f.cells);
                f.queued = f.cells.iter().any(|c| c.is_due());
                f.queued
            }
            _ => false,
        };
        self.heap.budget.release(freed);
        if again {
            self.cleanup_queue.push_back(reg);
        }
        r.and(compact.map_err(Ex::from))
    }

    /// Hand each due cell to the callback, in registration order. `cursor` is where the walk is: no
    /// cell before it is due. A callback can `register` (which appends, so the cursor is still
    /// right) and `unregister` (which removes cells and bumps `epoch`, so the walk starts over).
    /// Fuel is charged for every cell the cursor passes, so a long list costs what it takes.
    fn cleanup_cells(&mut self, reg: Handle<Obj>) -> R<()> {
        let (mut cursor, mut epoch) = (0usize, None);
        loop {
            self.heap.budget.charge(1)?;
            let Class::FinReg(f) = self.heap.class_mut(reg) else {
                return Ok(());
            };
            if epoch != Some(f.epoch) {
                epoch = Some(f.epoch);
                cursor = 0;
            }
            let start = cursor;
            while cursor < f.cells.len() && !f.cells[cursor].is_due() {
                cursor += 1;
            }
            let passed = (cursor - start) as u64;
            if cursor == f.cells.len() {
                return self.heap.budget.charge(passed).map_err(Ex::from);
            }
            let held = f.cells[cursor].held;
            let cleanup = f.cleanup;
            f.cells[cursor] = FinCell {
                target: Value::Empty,
                held: Value::Empty,
                token: Value::Empty,
            };
            self.heap.budget.charge(passed)?;
            let keep = self.temp_roots.len();
            self.temp_roots.push(held);
            let r = self.call_value(cleanup, Value::Undefined, &[held]);
            self.temp_roots.truncate(keep);
            match r {
                Ok(_) => {}
                // The callback's error is not ours to deal with, and it ends this job only.
                Err(Ex::Throw(_)) => return Ok(()),
                Err(e) => return Err(e),
            }
        }
    }
}

fn weak_ref_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    let nt = vm.take_new_target(construct);
    let (true, Value::Object(o)) = (construct, this) else {
        return Err(vm.type_error("Constructor WeakRef requires 'new'"));
    };
    let target = vm.arg(args, 0);
    if !vm.held_weakly(target) {
        let what = vm.describe(target);
        return Err(vm.type_error(&format!("WeakRef: invalid target {what}")));
    }
    if let Value::Object(default) = vm.realm.weak_ref_proto {
        vm.proto_from_nt_for(o, nt, default)?;
    }
    if let Value::Object(t) = target {
        vm.keep_during_job(t)?;
    }
    vm.heap.set_class(o, Class::WeakRef { target });
    Ok(this)
}

fn this_weak_ref(vm: &mut Vm, this: Value, method: &str) -> R<Handle<Obj>> {
    if let Value::Object(h) = this {
        if matches!(vm.heap.class(h), Class::WeakRef { .. }) {
            return Ok(h);
        }
    }
    let what = vm.describe(this);
    Err(vm.type_error(&format!("Method {method} called on incompatible receiver {what}")))
}

fn weak_ref_deref(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let h = this_weak_ref(vm, this, "WeakRef.prototype.deref")?;
    let Class::WeakRef { target } = vm.heap.class(h) else {
        return Ok(Value::Undefined);
    };
    let target = *target;
    match target {
        Value::Object(t) => {
            vm.keep_during_job(t)?;
            Ok(target)
        }
        Value::Symbol(_) => Ok(target),
        _ => Ok(Value::Undefined),
    }
}

fn fin_reg_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    let nt = vm.take_new_target(construct);
    let (true, Value::Object(o)) = (construct, this) else {
        return Err(vm.type_error("Constructor FinalizationRegistry requires 'new'"));
    };
    let cleanup = vm.arg(args, 0);
    if !vm.is_callable(cleanup) {
        let what = vm.describe(cleanup);
        return Err(vm.type_error(&format!("FinalizationRegistry: {what} is not a function")));
    }
    if let Value::Object(default) = vm.realm.fin_reg_proto {
        vm.proto_from_nt_for(o, nt, default)?;
    }
    vm.heap.set_class_charged(
        o,
        Class::FinReg(Box::new(FinReg {
            cleanup,
            cells: Vec::new(),
            queued: false,
            epoch: 0,
        })),
    )?;
    Ok(this)
}

fn this_fin_reg(vm: &mut Vm, this: Value, method: &str) -> R<Handle<Obj>> {
    if let Value::Object(h) = this {
        if matches!(vm.heap.class(h), Class::FinReg(_)) {
            return Ok(h);
        }
    }
    let what = vm.describe(this);
    Err(vm.type_error(&format!("Method {method} called on incompatible receiver {what}")))
}

fn fin_reg_register(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = this_fin_reg(vm, this, "FinalizationRegistry.prototype.register")?;
    let (target, held, token) = (vm.arg(args, 0), vm.arg(args, 1), vm.arg(args, 2));
    if !vm.held_weakly(target) {
        let what = vm.describe(target);
        return Err(vm.type_error(&format!(
            "FinalizationRegistry.prototype.register: invalid target {what}"
        )));
    }
    if vm.same_value(target, held)? {
        return Err(
            vm.type_error("FinalizationRegistry.prototype.register: target and held value must not be the same")
        );
    }
    if !vm.held_weakly(token) && !token.is_undefined() {
        let what = vm.describe(token);
        return Err(vm.type_error(&format!(
            "FinalizationRegistry.prototype.register: invalid unregister token {what}"
        )));
    }
    let n = match vm.heap.class(h) {
        Class::FinReg(f) => f.cells.len(),
        _ => 0,
    };
    vm.heap.grow_in(h, |budget, class| match class {
        Class::FinReg(f) => budget.one_more(&mut f.cells),
        _ => Ok(()),
    })?;
    vm.heap.alloc_charge(list_step(n, FIN_CELL_BYTES))?;
    if let Class::FinReg(f) = vm.heap.class_mut(h) {
        f.cells.push(FinCell {
            target,
            held,
            token: if token.is_undefined() { Value::Undefined } else { token },
        });
    }
    Ok(Value::Undefined)
}

fn fin_reg_unregister(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let h = this_fin_reg(vm, this, "FinalizationRegistry.prototype.unregister")?;
    let token = vm.arg(args, 0);
    if !vm.held_weakly(token) {
        let what = vm.describe(token);
        return Err(vm.type_error(&format!(
            "FinalizationRegistry.prototype.unregister: invalid unregister token {what}"
        )));
    }
    let Class::FinReg(f) = vm.heap.class_mut(h) else {
        return Ok(Value::Bool(false));
    };
    let before = f.cells.len();
    let had = f.bytes();
    // A token the collector already cleared is `Empty` and matches nothing.
    f.cells.retain(|c| match (c.token, token) {
        (Value::Object(a), Value::Object(b)) => a != b,
        (Value::Symbol(a), Value::Symbol(b)) => a != b,
        _ => true,
    });
    shrink_spare(&mut f.cells);
    let removed = (before - f.cells.len()) as u64;
    let freed = had - f.bytes();
    if removed > 0 {
        // A cleanup walking the cells with a cursor starts over.
        f.epoch = f.epoch.wrapping_add(1);
    }
    // The cells are gone, whatever becomes of the charge.
    vm.heap.budget.release(freed);
    vm.heap.budget.charge(1 + before as u64)?;
    Ok(Value::Bool(removed > 0))
}
