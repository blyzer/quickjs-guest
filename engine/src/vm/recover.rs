//! Going on with a machine after a limit, or something unsupported, has stopped a program.
//!
//! A stop takes the way of an error that no script can catch, so it leaves native code and frames in the middle of
//! what they did. What that leaves is of three kinds, and each has its place:
//!
//! * What only the running program had: operands, frames, roots, counters of depth, bytes held outside the heap.
//!   Between two programs all of it is empty, so `Vm::recover` empties it. It counts what lasts outside the heap
//!   from what is there and gives the rest back, whoever reserved it.
//! * Objects that say of themselves that they are busy: a generator or an iterator helper that is running, a module
//!   under evaluation, a registry that waits for its cleanup. The code that marks them so ends them when a stop
//!   passes through it.
//! * Promises that nobody will settle any more, because the job or the native that would have is gone. The stop finds
//!   them as it passes, and `recover` rejects them, and all that waits for nothing else, with one error. It runs no
//!   script: what a stopped program wanted to do then is not the next program's to pay for.
//!
//! The reason for the stop may be that there is no memory. So nothing here takes any before the collection has made
//! room: a promise that is given up is its own place on the list of them, and the error was made ahead.

use super::async_fn::{F_ASYNC_ERR, F_ASYNC_OK};
use super::async_gen::{F_AGRET_ERR, F_AGRET_OK, F_AG_ERR, F_AG_OK};
use super::promise::{Cap, Job, F_ALL_ELEM, F_ANY_ELEM, F_REJECT, F_RESOLVE, F_SETTLED_ERR, F_SETTLED_OK};
use super::{Ex, Vm, R};
use crate::arena::Handle;
use crate::budget::Trap;
use crate::heap::shrink_spare;
use crate::value::{list, Class, GenPhase, Obj, Value, AGREQ_BYTES, JOB_BYTES};

/// What the error for the next stop may take beyond the memory limit: a stopped program may have filled the heap for
/// good.
const LOAN_BYTES: u64 = 8 * 1024;

/// What the promises that a stopped program would have settled are rejected with.
const LOST_MESSAGE: &str = "The program was stopped before this was done";

/// What a machine whose host goes on after a stop keeps for that.
#[derive(Default)]
pub(crate) struct Recovery {
    /// Whether the host goes on.
    pub on: bool,
    /// A stop has ended a program that ran, or its jobs, since the last `recover`: what they left goes.
    pub stopped: bool,
    /// The first of the promises that were given up since then. Each says that it is rejected, and has the next one
    /// where its reason will be.
    given_up: Option<Handle<Obj>>,
    /// How many jobs the stop kept from running to their end, for a test.
    cut_jobs: usize,
    /// The reason they will get.
    error: Option<Value>,
    /// Bytes of the host's own that are counted outside the heap and stay there between two programs.
    host_bytes: u64,
}

impl Recovery {
    /// What the collector must keep.
    pub(super) fn roots(&self) -> impl Iterator<Item = Value> {
        self.error.into_iter().chain(self.given_up.map(Value::Object))
    }
}

impl Vm {
    // ---- the host's side ------------------------------------------------------------------------

    /// Say that the host will go on with this machine after a stop, with `recover`. From now on a stop ends the
    /// program at once: the jobs it queued do not run.
    pub fn keep_going(&mut self) {
        self.recovery.on = true;
        self.make_ready();
    }

    /// Make the machine ready for the next program after one ended with `Outcome::Trap` or `Outcome::Unsupported`.
    /// Its globals and what they lead to stay, its jobs do not. Nothing of this is charged, the host's gate is not
    /// asked, and no script runs. Not to be called while a script runs.
    ///
    /// The program stays stopped until `Budget::begin`.
    pub fn recover(&mut self) {
        self.recovery.on = true;
        let own = self.heap.budget.lend();
        self.drop_run();
        if std::mem::take(&mut self.recovery.stopped) {
            let jobs = std::mem::take(&mut self.jobs);
            self.heap.budget.release(JOB_BYTES * jobs.len() as u64);
            for job in jobs {
                self.lose_job(job);
            }
            self.drop_cleanups();
            self.cut_off_modules();
        }
        self.reject_given_up();
        self.recovery.cut_jobs = 0;
        self.collect_now();
        self.make_ready();
        self.heap.budget.give_back(own);
    }

    /// Whether a stop has left something for `recover`.
    pub fn needs_recovery(&self) -> bool {
        self.recovery.stopped || self.recovery.given_up.is_some()
    }

    /// Nobody will settle `p` any more, so `recover` rejects it with the others: for a promise that the host was to
    /// settle for the program that was just stopped. One that is settled stays as it is. Only between the stop and
    /// `recover`.
    pub fn give_up(&mut self, p: Handle<Obj>) {
        if let Class::Promise(ps) = self.heap.class_mut(p) {
            if ps.state == 0 {
                let next = self.recovery.given_up.replace(p);
                (ps.state, ps.result) = (2, next.map_or(Value::Undefined, Value::Object));
            }
        }
    }

    /// Count `bytes` of the host's own for as long as it has them, through the end of a program and a stop: the text of
    /// a result, or an answer that waits to be taken.
    pub fn hold_for_host(&mut self, bytes: u64) -> Result<(), Trap> {
        self.heap.reserve_external(bytes)?;
        self.recovery.host_bytes += bytes;
        Ok(())
    }

    /// `hold_for_host` for bytes that `reserve_external` counted already.
    pub(super) fn hold_counted(&mut self, bytes: u64) {
        self.recovery.host_bytes += bytes;
    }

    /// Give back what `hold_for_host` counted.
    pub fn release_for_host(&mut self, bytes: u64) {
        debug_assert!(bytes <= self.recovery.host_bytes, "{bytes} bytes were never held");
        let bytes = bytes.min(self.recovery.host_bytes);
        self.recovery.host_bytes -= bytes;
        self.heap.budget.release_external(bytes);
    }

    /// The bytes that are held for the host.
    pub fn host_bytes(&self) -> u64 {
        self.recovery.host_bytes
    }

    /// Have the error for the next stop. If there is not even memory for that, the next `recover` or program tries again.
    pub(super) fn make_ready(&mut self) {
        if !self.recovery.on || self.recovery.error.is_some() {
            return;
        }
        let own = self.heap.budget.lend();
        let limit = self.heap.budget.mem_limit();
        let is_full = self.heap.budget.room() < LOAN_BYTES;
        if is_full {
            // More than the limit can be in use, if it was lowered.
            let used = self.heap.budget.total_used();
            self.heap.set_mem_limit(used.saturating_add(LOAN_BYTES));
        }
        if let Ex::Throw(e) = self.range_error(LOST_MESSAGE) {
            self.recovery.error = Some(e);
        }
        if is_full {
            self.heap.set_mem_limit(limit);
        }
        self.heap.budget.give_back(own);
    }

    /// Empty what only a running program has.
    fn drop_run(&mut self) {
        self.truncate_frames(0);
        for g in std::mem::take(&mut self.gen_stack) {
            if self.heap.gen_phase(g) == Some(GenPhase::Running) {
                self.gen_finish(g);
            }
        }
        self.stack.clear();
        self.handlers.clear();
        self.nt_stack.clear();
        self.temp_roots.clear();
        self.temp_atoms = Vec::new();
        (self.listed_indices, self.kept_bytes, self.kept_counted) = (0, 0, 0);
        (self.native_depth, self.proxy_depth) = (0, 0);
        self.heap.budget.native_stack = self.native_base();
        (self.pending_nt, self.lazy_nt) = (Value::Undefined, Value::Undefined);
        self.switch = super::Switch::None;
        (self.gen_yielded, self.ag_yield, self.room_taken) = (None, false, false);
        self.heap.units.running.clear();
        self.clear_kept();
        // An object whose place on the list was not paid for is only in the set.
        self.kept_set.clear();
        let lasting = self.lasting_bytes();
        let held = self.heap.budget.ext_used();
        debug_assert!(
            held >= lasting,
            "{held} bytes outside the heap, and {lasting} that last"
        );
        self.heap.budget.release_external(held.saturating_sub(lasting));
    }

    /// The native stack in use below the machine.
    fn native_base(&self) -> u32 {
        self.host.as_ref().map_or(0, |h| h.base)
    }

    /// What counts as memory outside the heap when nothing runs.
    fn lasting_bytes(&self) -> u64 {
        super::interp::room_bytes(self.stack_counted, self.handlers_counted)
            + self.symbol_registry.lasting_bytes()
            + self.modules.lasting_bytes()
            + self.recovery.host_bytes
    }

    /// The callbacks of finalization registries that were due are jobs too.
    fn drop_cleanups(&mut self) {
        for r in std::mem::take(&mut self.cleanup_queue) {
            if let Class::FinReg(f) = self.heap.class_mut(r) {
                let before = f.bytes();
                f.cells.retain(|c| !c.is_due() && !c.is_spent());
                f.queued = false;
                let freed = before - f.bytes();
                shrink_spare(&mut f.cells);
                self.heap.budget.release(freed);
            }
        }
    }

    // ---- what a stop passes through -------------------------------------------------------------

    /// Whether `r` is a stop that the machine is to go on after.
    #[inline]
    pub(super) fn is_cut<T>(&self, r: &R<T>) -> bool {
        self.recovery.on && matches!(r, Err(Ex::Trap(_) | Ex::Unsupported(_)))
    }

    /// Pass on what became of a script, or of a job: if it is a stop, what it left has to go.
    #[inline]
    pub(super) fn note_stop<T>(&mut self, r: R<T>) -> R<T> {
        self.recovery.stopped |= self.is_cut(&r);
        r
    }

    /// `job` will not run, or not to its end.
    #[cold]
    pub(super) fn lose_job(&mut self, job: Job) {
        if !self.recovery.on {
            return;
        }
        self.recovery.cut_jobs += 1;
        match job.kind {
            2 => self.give_up_on(job.a),
            _ => self.lose_waiter(job.a, (job.c, job.e)),
        }
    }

    fn give_up_on(&mut self, p: Value) {
        if let Value::Object(p) = p {
            self.give_up(p);
        }
    }

    /// Pass `r` on; if it is a stop, nobody will settle `p`.
    #[inline]
    pub(super) fn or_lose<T>(&mut self, p: Value, r: R<T>) -> R<T> {
        if self.is_cut(&r) {
            self.give_up_on(p);
        }
        r
    }

    /// The same for the promise of a capability: a subclass can have shown it to the program already.
    pub(super) fn or_lose_cap<T>(&mut self, cap: Cap, r: R<T>) -> R<T> {
        if self.is_cut(&r) {
            self.lose_waiter(Value::Undefined, (cap.promise, cap.reject));
        }
        r
    }

    /// Pass `r` on; if it is a stop, the async generator `g` was cut off: it is done, and so are its requests.
    #[inline]
    pub(super) fn or_close(&mut self, g: Handle<Obj>, r: R<()>) -> R<()> {
        if self.is_cut(&r) {
            self.close_async_gen(g);
        }
        r
    }

    #[cold]
    fn close_async_gen(&mut self, g: Handle<Obj>) {
        self.gen_finish(g);
        let a = self.heap.ag_mut(g).expect("an async generator");
        (a.executing, a.awaiting_return) = (false, false);
        let queue = std::mem::take(&mut a.queue);
        self.heap.budget.release(list(queue.len(), AGREQ_BYTES));
        for req in queue {
            self.give_up(req.promise);
        }
    }

    // ---- lost promises --------------------------------------------------------------------------

    /// Reject the promises that were given up, and what waits for one and has no other way to go on.
    fn reject_given_up(&mut self) {
        if self.recovery.given_up.is_none() && !self.modules.any_cut_off() {
            return;
        }
        if self.recovery.error.is_none() {
            self.make_ready();
        }
        let e = self.recovery.error.take().unwrap_or(Value::Undefined);
        while let Some(p) = self.modules.next_cut_off(e) {
            self.give_up(p);
        }
        while let Some(p) = self.recovery.given_up.take() {
            // Nothing else is ever put there.
            let Class::Promise(ps) = self.heap.class_mut(p) else {
                return;
            };
            self.recovery.given_up = match std::mem::replace(&mut ps.result, e) {
                Value::Object(next) => Some(next),
                _ => None,
            };
            let freed = ps.reaction_bytes();
            ps.fulfill = Vec::new();
            let waiting = std::mem::take(&mut ps.reject);
            self.heap.budget.release(freed);
            for r in waiting {
                self.lose_waiter(r.handler, (r.promise, r.reject));
            }
        }
    }

    /// The `handler` for a rejection will not be called, and what it gives not go to the capability `cap`, its
    /// promise and its `reject`. Only what the machine itself hands out is known to do nothing else.
    fn lose_waiter(&mut self, handler: Value, cap: (Value, Value)) {
        match cap {
            (p, Value::Undefined) => self.give_up_on(p),
            (_, reject) => self.lose_function(reject),
        }
        self.lose_function(handler);
    }

    pub(super) fn lose_function(&mut self, f: Value) {
        let mut f = f;
        // What is found may lead to one more function: that of the capability of `Promise.allSettled` or `any`.
        while let Value::Object(h) = f {
            let Class::Bound { target, this, args, .. } = self.heap.class(h) else {
                return;
            };
            let target = Value::Object(*target);
            let which = |fns: &[usize]| {
                fns.iter()
                    .any(|&i| super::promise::same_object(self.realm.promise_fns[i], target))
            };
            let arg = |i: usize| args.get(i).copied().unwrap_or(Value::Undefined);
            let (this, a, b, c) = (*this, arg(0), arg(1), arg(2));
            f = Value::Undefined;
            if which(&[F_RESOLVE, F_REJECT]) {
                // Whoever settled the promise with another function of the pair, or tied it to a promise, was first.
                if !matches!(self.record_get(a, 0), Value::Bool(true)) {
                    self.record_set(a, 0, Value::Bool(true));
                    self.give_up_on(this);
                }
            } else if which(&[F_ASYNC_OK, F_ASYNC_ERR]) {
                self.give_up_on(b);
                if let Value::Object(g) = a {
                    self.gen_finish(g);
                }
            } else if which(&[F_AG_OK, F_AG_ERR, F_AGRET_OK, F_AGRET_ERR]) {
                if let Value::Object(g) = a {
                    self.close_async_gen(g);
                }
            } else if which(&[super::import_call::MODULE_STEP]) {
                self.give_up_on(c);
            } else if which(&[F_ALL_ELEM, F_SETTLED_OK, F_SETTLED_ERR]) {
                f = self.record_get(this, 2);
            } else if which(&[F_ANY_ELEM]) {
                // Another element can still fulfill it.
                let left = match self.record_get(this, 1) {
                    Value::Number(n) => n - 1.0,
                    _ => 0.0,
                };
                self.record_set(this, 1, Value::Number(left));
                if left <= 0.0 {
                    f = self.record_get(this, 2);
                }
            }
        }
    }

    /// How many jobs will not run, or not to their end, because of the stop that `recover` has not seen yet.
    pub fn jobs_cut(&self) -> usize {
        self.jobs.len() + self.recovery.cut_jobs
    }

    // ---- for tests ------------------------------------------------------------------------------

    /// Check that nothing of a program is left, as it is between two of them.
    pub fn check_at_rest(&self) -> Result<(), String> {
        match self.left_over().into_iter().next() {
            Some(what) => Err(what),
            None => self.heap.verify(),
        }
    }

    /// What is left of a program that was stopped.
    pub fn left_over(&self) -> Vec<String> {
        let lists = [
            ("operands", self.stack.len()),
            ("handlers", self.handlers.len()),
            ("frames", self.frames.len()),
            ("roots", self.temp_roots.len()),
            ("names", self.temp_atoms.len()),
            ("indices", self.listed_indices),
            ("bytes of names", (self.kept_bytes + self.kept_counted) as usize),
            ("native calls", self.native_depth as usize),
            (
                "native stack",
                (self.heap.budget.native_stack - self.native_base()) as usize,
            ),
            ("proxies", self.proxy_depth as usize),
            ("new targets", self.nt_stack.len()),
            ("generators", self.gen_stack.len()),
            ("jobs", self.jobs.len()),
            ("lost jobs", self.recovery.cut_jobs),
            ("lost promises", usize::from(self.recovery.given_up.is_some())),
            ("kept targets", self.kept.len() + self.kept_set.len()),
            ("running units", self.heap.units.running.len()),
            ("yields", usize::from(self.gen_yielded.is_some() || self.ag_yield)),
            (
                "new target",
                usize::from(!self.pending_nt.is_undefined() || !self.lazy_nt.is_undefined()),
            ),
            ("switch", usize::from(!matches!(self.switch, super::Switch::None))),
        ];
        let mut out: Vec<String> = lists
            .into_iter()
            .filter(|(_, n)| *n > 0)
            .map(|(what, n)| format!("{n} {what} left"))
            .collect();
        let (held, lasting) = (self.heap.budget.ext_used(), self.lasting_bytes());
        if held != lasting {
            out.push(format!("{held} bytes held outside the heap, not {lasting}"));
        }
        let host_calls = self.host.as_ref().map_or(0, |h| h.pending() as u64);
        let waiting = JOB_BYTES * self.jobs.len() as u64
            + crate::value::KEPT_BYTES * self.kept.len() as u64
            + super::host::PENDING_BYTES * host_calls;
        let (used, there) = (self.heap.budget.mem_used(), self.heap.recount() + waiting);
        if used != there {
            out.push(format!("{used} bytes counted, and {there} there"));
        }
        out.extend(self.heap.check_nothing_runs(|r| self.cleanup_queue.contains(&r)).err());
        out
    }

    /// Real storage that is counted nowhere, for a test that it does not grow.
    pub fn uncounted_storage(&self) -> [usize; 6] {
        [
            self.stack.capacity(),
            self.handlers.capacity(),
            self.temp_roots.capacity() + self.temp_atoms.capacity(),
            self.natives.len(),
            self.jobs.capacity(),
            self.frames.capacity() + self.nt_stack.capacity() + self.gen_stack.capacity(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::{Budget, Room, RoomFor};
    use crate::lang::Outcome;
    use std::cell::Cell;

    const MEMORY: u64 = 16 << 20;

    fn run(vm: &mut Vm, src: &str) -> Outcome {
        vm.start_program(MEMORY, 0, false);
        vm.heap.budget.begin(1_000_000, u64::MAX);
        vm.run_source(src)
    }

    fn says(vm: &mut Vm, src: &str, what: &str) {
        let value = what.to_string();
        assert_eq!(run(vm, src), Outcome::Ok { value }, "{src}");
    }

    /// A promise for the host to settle, as the global `name`.
    fn host_promise(vm: &mut Vm, name: &str) -> Handle<Obj> {
        let Ok(p) = vm.new_promise() else { panic!("no promise") };
        let key = vm.heap.intern_permanent(name).unwrap();
        let flags = crate::shape::PropFlags::DEFAULT;
        vm.heap.define(vm.global, key, Value::Object(p), flags).unwrap();
        p
    }

    fn machine(budget: Budget) -> Vm {
        let mut vm = Vm::new(budget).unwrap();
        vm.keep_going();
        vm
    }

    #[test]
    fn promises_of_the_host_are_given_up_with_the_program_they_were_for() {
        let mut vm = machine(Budget::new(u64::MAX, MEMORY));
        let old = host_promise(&mut vm, "old");
        says(
            &mut vm,
            "var log = [], n = async p => { try { log.push(await p) } catch (e) { log.push(e.name) } }; n(old); 0",
            "0",
        );
        let new: Vec<_> = ["a", "b", "c"].map(|n| host_promise(&mut vm, n)).into();
        // `c` has its answer already.
        assert!(vm.settle(new[2], 1, Value::Number(7.0)).is_ok());
        let src = "var all = Promise.all([a, 1]), any = Promise.any([b, old]), f = n(a); for (;;);";
        assert!(matches!(run(&mut vm, src), Outcome::Trap(Trap::OutOfFuel)));
        for &p in new.iter().chain(&new) {
            vm.give_up(p);
        }
        vm.give_up(vm.global);
        assert!(vm.needs_recovery());
        vm.recover();
        vm.check_at_rest().unwrap();
        // An answer that comes too late changes nothing.
        assert!(vm.settle(new[0], 1, Value::Number(1.0)).is_ok() && vm.jobs.is_empty());
        says(&mut vm, "log.length = 0; n(all); n(any); n(a); n(b); n(c); 0", "0");
        // One of `any` can still come, and what an earlier program waits for as well.
        says(&mut vm, "log.join()", "\"RangeError,RangeError,RangeError,7\"");
        assert!(vm.settle(old, 1, Value::Number(5.0)).is_ok());
        says(&mut vm, "log.length = 0; 0", "0");
        says(&mut vm, "log.join()", "\"5,5\"");
    }

    fn object(v: Option<Value>) -> Option<Handle<Obj>> {
        match v {
            Some(Value::Object(h)) => Some(h),
            _ => None,
        }
    }

    /// Each stop has an error of its own, which the program may change.
    #[test]
    fn the_error_is_made_ahead() {
        let mut vm = machine(Budget::new(u64::MAX, MEMORY));
        for i in 0..3 {
            let error = object(vm.recovery.error);
            assert!(error.is_some());
            let p = host_promise(&mut vm, "p");
            vm.recovery.stopped = true;
            vm.give_up(p);
            // Not one byte can be had, before the collection or after it.
            vm.collect_now();
            let full = vm.heap.budget.total_used();
            vm.heap.set_mem_limit(full);
            vm.recover();
            assert_eq!(vm.heap.budget.mem_limit(), full);
            assert!(vm.recovery.error.is_some(), "the next one");
            assert!(matches!(vm.heap.class(p), Class::Promise(p) if object(Some(p.result)) == error));
            says(&mut vm, "p.catch(e => { q = e.x + e.message; e.x = 1 }); var q; 0", "0");
            says(
                &mut vm,
                "q",
                "\"undefinedThe program was stopped before this was done\"",
            );
            assert!(object(vm.recovery.error) != error, "{i}");
        }
    }

    thread_local! {
        static ROOM: Cell<Room> = const { Cell::new(Room::Plenty) };
    }

    #[test]
    fn a_long_queue_needs_no_memory_to_be_given_up() {
        let room_for: RoomFor = |_| ROOM.get();
        let mut vm = machine(Budget::with_memory(u64::MAX, MEMORY, room_for));
        let src = "var n = 0, q = []; async function* g() { for (;;) yield 1 } var it = g();
            for (let i = 0; i < 2000; i++) q.push(it.next(), new Promise(r => r(1)).then(x => x)); for (;;);";
        let peak = vm.heap.budget.mem_peak();
        assert!(matches!(run(&mut vm, src), Outcome::Trap(Trap::OutOfFuel)));
        assert!(vm.heap.budget.mem_peak() > peak);
        let (used, peak) = (vm.heap.budget.total_used(), vm.heap.budget.mem_peak());
        ROOM.set(Room::None);
        vm.recover();
        ROOM.set(Room::Plenty);
        assert!(vm.heap.budget.total_used() < used);
        assert_eq!(vm.heap.budget.mem_peak(), peak);
        vm.start_program(MEMORY, 0, true);
        vm.check_at_rest().unwrap();
        says(&mut vm, "for (const p of q) p.then(() => n++, () => n++); 0", "0");
        says(&mut vm, "n", "4000");
    }

    /// A host that runs the jobs itself, as one does that has an answer for a program, can meet a stop there.
    #[test]
    fn a_module_that_goes_on_in_a_job_is_cut_off_with_it() {
        let mut vm = machine(Budget::new(u64::MAX, MEMORY));
        let src = "//@@ module m.js\nawait answer; for (;;);\n//@@ module main.js\nimport './m.js';";
        let program = crate::vm::steps::Program::parse(src).unwrap();
        vm.set_modules(program.modules.clone()).unwrap();
        let answer = host_promise(&mut vm, "answer");
        vm.heap.budget.begin(1_000_000, u64::MAX);
        vm.run_module("main.js");
        vm.start_program(MEMORY, 0, false);
        vm.heap.budget.begin(10_000, u64::MAX);
        assert!(vm.settle(answer, 1, Value::Number(1.0)).is_ok());
        assert!(matches!(vm.run_jobs(), Err(Ex::Trap(Trap::OutOfFuel))));
        vm.recover();
        vm.check_at_rest().unwrap();
        says(
            &mut vm,
            "var log = []; import('./m.js').catch(e => log.push(e.name)); 0",
            "0",
        );
        says(&mut vm, "log.join()", "\"RangeError\"");
    }
}
