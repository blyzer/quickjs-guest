//! Sessions: programs of a host, run one after another on one machine, with results the host reads and promises
//! it settles. This is what the `qg_*` functions of a WASM module do, without the module: no pointers here.
//!
//! [`Session`] is one machine and its last result. [`Sessions`] is the table of them by number, which a host can
//! call again from inside a host function. The session that runs is out of the table then, so nothing can reach
//! it: what the host settles waits until the function returns, letting go of the session ends the program, and
//! anything else is refused.

use crate::budget::{Budget, Gate, Question, Room, RoomFor, Trap};
use crate::stack;
use crate::value::Value;
use crate::vm::host::{Host, HostText, Settled, Shared, Stop};
use crate::vm::{Ex, Vm};
use std::cell::RefCell;
use std::rc::Rc;

/// How a program is. The numbers are those of the `qg_*` functions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum State {
    Pending = 0,
    Ok = 1,
    Err = 2,
}

/// What the bytes of a result are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Kind {
    Undefined = 0,
    Json = 1,
    Text = 2,
}

/// The most jobs that run for one program, or one poll.
pub const MAX_JOBS: u32 = 200_000;
/// The loops and calls a program may take unless the host sets another limit.
pub const DEFAULT_TURNS: u64 = 100_000_000;
/// The part of a memory limit that a program gets only when the ones before it have filled the rest: enough for a
/// small one that lets go of something.
pub const GRACE: u64 = 32 * 1024;

impl Stop {
    /// The error text of a program that was stopped.
    pub fn text(self) -> &'static str {
        match self {
            Stop::Trap(Trap::Interrupted) => "interrupted",
            Stop::Trap(Trap::OutOfFuel) => "instruction budget exceeded",
            Stop::Trap(Trap::OutOfMemory) => "InternalError: out of memory",
            Stop::Trap(Trap::TooDeep) => "RangeError: stack overflow",
            Stop::Trap(Trap::StringTooLong) => "InternalError: string too long",
            Stop::Unsupported(what) => what,
        }
    }
}

/// What a session is made with.
#[derive(Clone, Copy)]
pub struct Options {
    /// The bytes it may use.
    pub memory: u64,
    /// The fuel of each program. A host has turns for that (`Session::set_turns`); this is for tests.
    pub fuel: u64,
    /// Asked now and then whether to stop, as soon as the session is made.
    pub gate: Option<Gate>,
    /// See `budget::real`.
    pub room_for: Option<RoomFor>,
    /// What sets the session apart from others at the same time.
    pub seed: u32,
    /// Collect wherever a collection may run, for tests.
    pub stress_gc: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            memory: u64::MAX,
            fuel: u64::MAX,
            gate: None,
            room_for: None,
            seed: 0,
            stress_gc: false,
        }
    }
}

pub struct Session {
    vm: Vm,
    shared: Rc<Shared>,
    options: Options,
    /// Whether the last program was stopped.
    cut: bool,
    state: State,
    kind: Kind,
    /// Kept by the machine through the end of a program (`Vm::keep_text`).
    result: HostText,
    /// The text of an error that needs no memory. It goes before `result`.
    fixed: Option<&'static str>,
}

impl Session {
    /// The host is asked for the time meanwhile, and for nothing else.
    pub fn new(host: Box<dyn Host>, options: Options) -> Result<Session, Trap> {
        let shared = Rc::new(Shared::new(options.room_for, DEFAULT_TURNS));
        Session::with(host, options, shared, 0)
    }

    fn with(host: Box<dyn Host>, options: Options, shared: Rc<Shared>, base: u32) -> Result<Session, Trap> {
        let budget = match options.room_for {
            Some(f) => Budget::with_memory(u64::MAX, options.memory, f),
            None => Budget::new(u64::MAX, options.memory),
        };
        let mut vm = Vm::new(budget)?;
        if options.stress_gc {
            vm.heap.stress_gc();
        }
        // The words of the shipped module, which hosts look for.
        vm.overflow_text = "stack overflow";
        vm.heap.budget.native_stack = base;
        vm.install_host(host, shared.clone(), options.seed)
            .map_err(|e| match e {
                Ex::Trap(t) => t,
                _ => Trap::OutOfMemory,
            })?;
        vm.keep_going();
        vm.set_gate(options.gate);
        Ok(Session {
            vm,
            shared,
            options,
            cut: false,
            state: State::Pending,
            kind: Kind::Undefined,
            result: HostText::default(),
            fixed: None,
        })
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// The bytes of the result. They stay where they are until the next program begins or the state changes.
    pub fn result(&self) -> &[u8] {
        self.fixed.unwrap_or(&self.result.text).as_bytes()
    }

    pub fn vm(&self) -> &Vm {
        &self.vm
    }

    /// `Vm::check_at_rest`, and that the text of the result is all that is held besides what waits to be done. For tests.
    /// Jobs may wait after a program that is not over or failed.
    pub fn check(&self) -> Result<(), String> {
        let left = self.vm.left_over();
        match left.into_iter().find(|what| !what.ends_with(" jobs left")) {
            Some(what) => Err(what),
            None => self.vm.check_held(&self.result).and_then(|()| self.vm.heap.verify()),
        }
    }

    /// How many loops and calls a program may take, from the start of it or the last answer from outside to one of its
    /// `hostCall`s. `None` is any number. For one that waits it counts from there as well.
    pub fn set_turns(&mut self, turns: Option<u64>) {
        self.shared.set_turns(turns.unwrap_or(u64::MAX));
    }

    /// The host begins something new: a program, or what follows an answer of its own. It gets the memory and the turns
    /// of a new program, whatever became of the last one.
    fn start(&mut self) {
        let is_short = self.options.room_for.is_some_and(|f| f(0) != Room::Plenty);
        let limit = self.options.memory;
        self.vm.start_program(limit - GRACE.min(limit), GRACE, is_short);
        self.vm.heap.budget.begin(self.options.fuel, self.shared.turns());
    }

    /// Run a program and the jobs it queued. A promise is a result to poll for, and its jobs run then.
    pub fn eval(&mut self, source: &[u8], _filename: &[u8]) -> State {
        match self.run(source) {
            Ok(v) if self.vm.hold_result(v) => match self.vm.end_without_jobs() {
                Ok(()) => return self.state,
                Err(e) => self.fail(e),
            },
            Ok(v) => self.capture(v),
            Err(e) => self.fail(e),
        }
        match self.cut {
            true => self.vm.ask_after_stop(),
            false => self.run_queued_jobs(),
        }
        self.state
    }

    /// `eval`, whose result is never waited for: a promise is an object like any other. A program that fails
    /// leaves its jobs for later.
    pub fn eval_now(&mut self, source: &[u8], _filename: &[u8]) -> State {
        match self.run(source) {
            Ok(v) => self.capture(v),
            Err(e) => {
                self.fail(e);
                if !self.cut {
                    self.end_without_jobs();
                    return self.state;
                }
            }
        }
        match self.cut {
            true => self.vm.ask_after_stop(),
            false => self.run_queued_jobs(),
        }
        self.state
    }

    /// The host has no program to give after all, for the reason `why`.
    pub fn reject(&mut self, why: &'static str) -> State {
        self.vm.drop_result();
        self.set_fixed(why);
        self.state
    }

    fn too_deep(&mut self) -> State {
        self.reject(Stop::Trap(Trap::TooDeep).text())
    }

    /// Run the jobs that wait, and see whether the promise that is the result is settled.
    pub fn poll(&mut self) -> State {
        if self.state != State::Pending {
            return self.state;
        }
        if let Err(stop) = self.drain() {
            self.stopped(stop);
            return self.state;
        }
        match self.vm.held_result() {
            None => self.set_fixed("guest produced no result"),
            Some(Settled::No) => {}
            // The promise keeps the value until it is told.
            Some(Settled::Fulfilled(v)) => {
                self.capture(v);
                self.vm.drop_result();
            }
            Some(Settled::Rejected(v)) => {
                self.fail(Ex::Throw(v));
                self.vm.drop_result();
            }
        }
        if !self.cut {
            self.end_without_jobs();
        }
        self.state
    }

    /// Settle the promise of a `hostCall`, as `qg_settle` does. One that is not waiting is left alone.
    pub fn settle(&mut self, promise: u32, kind: i32, payload: &[u8], extra: &[u8]) {
        if !self.vm.is_pending(promise) {
            return;
        }
        if self.state != State::Pending {
            // What this runs is not part of the program that ended.
            self.vm.begin_host_calls();
        }
        self.start();
        let r = self
            .vm
            .after_host()
            .and_then(|()| self.vm.settle_host_call(promise, Some(kind), payload, extra));
        self.end_between(r);
    }

    /// Give a global the value of a JSON text. False if there is no such value; then the error is the result, unless a
    /// program waits.
    pub fn set_json(&mut self, name: &[u8], json: &[u8]) -> bool {
        self.set(name, Err(json))
    }

    pub fn set_f64(&mut self, name: &[u8], value: f64) -> bool {
        // As in the shipped module, this fails without a text.
        !name.contains(&0) && self.set(name, Ok(value))
    }

    fn set(&mut self, name: &[u8], value: Result<f64, &[u8]>) -> bool {
        let waits = self.waits();
        if name.contains(&0) {
            if !waits {
                self.set_fixed("global name is not a C string");
            }
            return false;
        }
        if !waits {
            self.vm.begin_host_calls();
            self.start();
        }
        if let Err(e) = self.vm.after_host() {
            self.end_between(Err(e));
            return false;
        }
        let r = match self.vm.new_value(value) {
            Ok(v) => self.vm.set_global_value(name, v),
            Err(e) if waits && !self.vm.is_stopped() => {
                // Nothing of the program has changed. What a limit left here goes.
                if !matches!(e, Ex::Throw(_)) {
                    self.vm.recover();
                }
                return false;
            }
            Err(e) => {
                self.fail(e);
                return false;
            }
        };
        let done = r.is_ok();
        self.end_between(r);
        done
    }

    // ---- results ---------------------------------------------------------------------------

    /// Whether the last program is not over.
    fn waits(&mut self) -> bool {
        self.state == State::Pending && self.vm.held_result().is_some()
    }

    fn run(&mut self, source: &[u8]) -> Result<Value, Ex> {
        self.vm.drop_result();
        self.clear();
        (self.state, self.cut) = (State::Pending, false);
        self.shared.begin();
        self.vm.begin_host_calls();
        self.start();
        // First what is left of what the host did, if a limit came before it.
        self.vm.after_host()?;
        self.vm.run_script(source)
    }

    fn clear(&mut self) {
        self.vm.drop_text(std::mem::take(&mut self.result));
        self.fixed = None;
        self.kind = Kind::Undefined;
    }

    fn set_fixed(&mut self, text: &'static str) {
        self.clear();
        (self.state, self.kind, self.fixed) = (State::Err, Kind::Text, Some(text));
    }

    fn set_text(&mut self, state: State, kind: Kind, text: HostText) {
        self.clear();
        self.vm.keep_text(&text);
        (self.state, self.kind, self.result) = (state, kind, text);
    }

    /// The value of a program is `v`: tell it as JSON.
    fn capture(&mut self, v: Value) {
        match self.vm.result_text(v) {
            Ok(Some(text)) => self.set_text(State::Ok, Kind::Json, text),
            Ok(None) => {
                self.clear();
                self.state = State::Ok;
            }
            Err(e) => self.fail(e),
        }
    }

    /// A program ended with `e`.
    fn fail(&mut self, e: Ex) {
        let r = Vm::stop_of(e).and_then(|thrown| {
            let r = self.vm.error_text(thrown);
            // Nothing is thrown on the way.
            r.map_err(|e| Vm::stop_of(e).err().unwrap_or(Stop::Trap(Trap::Interrupted)))
        });
        match r {
            Ok(text) => self.set_text(State::Err, Kind::Text, text),
            Err(stop) => self.stopped(stop),
        }
    }

    fn stopped(&mut self, stop: Stop) {
        self.cut = true;
        self.set_fixed(stop.text());
        self.vm.recover_for_host();
    }

    /// Something stopped what came after the value of a program, its jobs or what the host did last. One that has failed
    /// keeps its own error.
    fn late_stop(&mut self, stop: Stop) {
        match self.state {
            State::Err => self.vm.recover_for_host(),
            _ => self.stopped(stop),
        }
    }

    fn end_without_jobs(&mut self) {
        if let Err(Err(stop)) = self.vm.end_without_jobs().map_err(Vm::stop_of) {
            self.late_stop(stop);
        }
    }

    /// The end of what the host began between two programs. If something stopped it, that is the error of a program that
    /// waits; one that has ended keeps its result.
    fn end_between(&mut self, r: Result<(), Ex>) {
        let r = r.and_then(|()| self.vm.end_without_jobs());
        if let Err(e) = r {
            match Vm::stop_of(e) {
                Err(stop) if self.state == State::Pending => self.stopped(stop),
                _ => self.vm.recover_for_host(),
            }
        }
    }

    // ---- jobs ------------------------------------------------------------------------------

    fn run_queued_jobs(&mut self) {
        if let Err(stop) = self.drain() {
            self.late_stop(stop);
        }
    }

    fn drain(&mut self) -> Result<(), Stop> {
        if let Err(Err(stop)) = self.vm.before_jobs().map_err(Vm::stop_of) {
            return Err(stop);
        }
        for _ in 0..MAX_JOBS {
            match self.vm.run_job_for_host().map_err(Vm::stop_of) {
                Ok(true) => {}
                Ok(false) => return Ok(()),
                Err(Err(stop)) => return Err(stop),
                // An error of a script ends a job and nothing else.
                Err(Ok(_)) => {}
            }
        }
        Err(self.vm.stop_jobs())
    }
}

/// The sessions of a module by number, from 1.
#[derive(Default)]
pub struct Sessions {
    slots: RefCell<Vec<Slot>>,
    /// Those that run, each inside a call to the host of the one before.
    running: RefCell<Vec<Rc<Shared>>>,
}

#[derive(Default)]
enum Slot {
    #[default]
    Free,
    /// A session that is being made: its number is taken.
    Making,
    Idle(Box<Session>),
    Running(Rc<Shared>),
    /// The host let go of the session while it runs. Its number is free when it has ended.
    Leaving,
}

impl Sessions {
    /// Make a session with the number it gets, which the host gets as well and is also its seed and the number of its
    /// gate. 0 if that fails.
    pub fn open(&self, host: impl FnOnce(u32) -> Box<dyn Host>, options: Options) -> u32 {
        let below = self.native_stack();
        let has_room = options.room_for.is_none_or(|f| f(0) != Room::None);
        if !has_room || below + stack::NEW_SESSION > stack::LIMIT {
            return 0;
        }
        let id = {
            let mut slots = self.slots.borrow_mut();
            if slots.is_empty() {
                // No session has the number 0.
                slots.push(Slot::Making);
            }
            let free = slots.iter().position(|s| matches!(s, Slot::Free));
            let id = free.unwrap_or(slots.len());
            if id == slots.len() {
                slots.push(Slot::Making);
            } else {
                slots[id] = Slot::Making;
            }
            id
        };
        let number = id as u32;
        let options = Options {
            seed: number,
            gate: options.gate.map(|g| Gate { id: number, ..g }),
            ..options
        };
        let shared = Rc::new(Shared::new(options.room_for, DEFAULT_TURNS));
        // The host is asked for the time, and can call here meanwhile.
        self.running.borrow_mut().push(shared.clone());
        // What the host does then starts above the frames of `Vm::new`.
        let made = Session::with(host(number), options, shared, below + stack::NEW_SESSION);
        self.running.borrow_mut().pop();
        match made {
            Ok(mut s) => {
                s.vm.at_rest(0);
                self.slots.borrow_mut()[id] = Slot::Idle(Box::new(s));
                number
            }
            Err(_) => {
                self.vacate(id);
                0
            }
        }
    }

    /// The native stack in use where the host was called last.
    fn native_stack(&self) -> u32 {
        self.running.borrow().last().map_or(0, |s| s.native_stack())
    }

    fn vacate(&self, id: usize) {
        let mut slots = self.slots.borrow_mut();
        slots[id] = Slot::Free;
        if slots[1..].iter().all(|s| matches!(s, Slot::Free)) {
            *slots = Vec::new();
        }
    }

    /// Let go of a session: now, or when the host function has returned that asks for it.
    pub fn free(&self, id: u32) {
        let gone = {
            let mut slots = self.slots.borrow_mut();
            let Some(slot) = slots.get_mut(id as usize) else { return };
            match slot {
                Slot::Idle(_) => std::mem::take(slot),
                Slot::Running(shared) => {
                    shared.close();
                    *slot = Slot::Leaving;
                    return;
                }
                _ => return,
            }
        };
        self.vacate(id as usize);
        // Outside of the borrow: the host goes too, and may call here once more.
        drop(gone);
    }

    /// Do `f` with a session, which is out of the table meanwhile, or `too_deep` if so many run inside of one another that
    /// no script can run in this one. `none` if there is no such session or it is running.
    fn with<T>(
        &self,
        id: u32,
        none: T,
        too_deep: impl FnOnce(&mut Session) -> T,
        f: impl FnOnce(&mut Session) -> T,
    ) -> T {
        let mut session = {
            let mut slots = self.slots.borrow_mut();
            let Some(slot @ Slot::Idle(_)) = slots.get_mut(id as usize) else {
                return none;
            };
            let Slot::Idle(session) = std::mem::take(slot) else {
                return none;
            };
            *slot = Slot::Running(session.shared.clone());
            session
        };
        // All machines share one native stack.
        let below = self.native_stack();
        self.running.borrow_mut().push(session.shared.clone());
        session.vm.at_rest(below);
        let r = match below + stack::NATIVE_CALL > stack::LIMIT {
            true => too_deep(&mut session),
            false => f(&mut session),
        };
        session.vm.at_rest(0);
        self.running.borrow_mut().pop();
        if session.shared.is_closed() {
            self.vacate(id as usize);
        } else {
            self.slots.borrow_mut()[id as usize] = Slot::Idle(session);
        }
        r
    }

    /// Whether the program of a session has to stop: what `ask` says, or because the session is gone. For the function
    /// of its gate, whose question is `q`.
    pub fn should_stop(&self, q: &Question, ask: impl FnOnce() -> bool) -> bool {
        let shared = match self.slots.borrow().get(q.id as usize) {
            Some(Slot::Running(shared)) => shared.clone(),
            _ => return true,
        };
        shared.publish(q.used.saturating_add(q.room), q.used, q.native_stack);
        ask() || shared.is_closed()
    }

    pub fn eval(&self, id: u32, source: &[u8], filename: &[u8]) -> State {
        self.with(id, State::Err, Session::too_deep, |s| s.eval(source, filename))
    }

    pub fn eval_now(&self, id: u32, source: &[u8], filename: &[u8]) -> State {
        self.with(id, State::Err, Session::too_deep, |s| s.eval_now(source, filename))
    }

    pub fn reject(&self, id: u32, why: &'static str) -> State {
        self.with(id, State::Err, Session::too_deep, |s| s.reject(why))
    }

    pub fn poll(&self, id: u32) -> State {
        // It can still be polled from further up.
        self.with(id, State::Err, |s| s.state(), Session::poll)
    }

    /// What runs in this session now, if it does.
    fn running(&self, id: u32) -> Option<Rc<Shared>> {
        match self.slots.borrow().get(id as usize) {
            Some(Slot::Running(shared)) => Some(shared.clone()),
            _ => None,
        }
    }

    /// False if there is no such session, or it is too deep inside of others to run.
    pub fn settle(&self, id: u32, promise: u32, kind: i32, payload: &[u8], extra: &[u8]) -> bool {
        if let Some(shared) = self.running(id) {
            shared.settle(promise, kind, payload, extra);
            return true;
        }
        self.with(
            id,
            false,
            |_| false,
            |s| {
                s.settle(promise, kind, payload, extra);
                true
            },
        )
    }

    pub fn set_json(&self, id: u32, name: &[u8], json: &[u8]) -> bool {
        match self.running(id) {
            Some(shared) => shared.set(name, Err(json)),
            None => self.with(id, false, |_| false, |s| s.set_json(name, json)),
        }
    }

    pub fn set_f64(&self, id: u32, name: &[u8], value: f64) -> bool {
        match self.running(id) {
            Some(shared) => shared.set(name, Ok(value)),
            None => self.with(id, false, |_| false, |s| s.set_f64(name, value)),
        }
    }

    /// `Session::set_turns`. False if there is no such session.
    pub fn set_turns(&self, id: u32, turns: Option<u64>) -> bool {
        self.shared(id, false, |s| {
            s.set_turns(turns.unwrap_or(u64::MAX));
            true
        })
    }

    /// Whether the session was given a program yet.
    pub fn began(&self, id: u32) -> bool {
        self.shared(id, false, Shared::began)
    }

    fn shared<T>(&self, id: u32, none: T, f: impl FnOnce(&Shared) -> T) -> T {
        match self.slots.borrow().get(id as usize) {
            Some(Slot::Idle(s)) => f(&s.shared),
            Some(Slot::Running(shared)) => f(shared),
            _ => none,
        }
    }

    /// Read the result. A program that runs has none yet.
    pub fn result<T>(&self, id: u32, f: impl FnOnce(Kind, &[u8]) -> T) -> T {
        match self.slots.borrow().get(id as usize) {
            Some(Slot::Idle(s)) => f(s.kind(), s.result()),
            Some(Slot::Running(_)) => f(Kind::Undefined, &[]),
            _ => f(Kind::Text, &[]),
        }
    }

    /// The bytes all sessions use.
    pub fn used(&self) -> u64 {
        let used = |s: &Slot| match s {
            Slot::Idle(s) => s.vm.heap.budget.total_used(),
            Slot::Running(shared) => shared.used(),
            _ => 0,
        };
        self.slots.borrow().iter().map(used).sum()
    }

    /// Look at a session that does not run.
    pub fn look<T>(&self, id: u32, f: impl FnOnce(&Session) -> T) -> Option<T> {
        match self.slots.borrow().get(id as usize) {
            Some(Slot::Idle(s)) => Some(f(s)),
            _ => None,
        }
    }
}
