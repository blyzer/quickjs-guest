//! The host of a session: the functions a script calls it with (`hostCall`, `hostSync`, `print`), the promises
//! it owes an answer to, and what a session needs of the machine to run programs and read their values.
//!
//! A host function never gets hold of the machine. What it does meanwhile to the session that called it is
//! left in [`Shared`], in the order in which it came, and done when the function has returned.
//!
//! All bytes that are for the host or from it are counted. Those that only a running program has (`HostText`) are
//! given back by `Vm::recover` with everything else of a program that was stopped; those that last (a result, an
//! answer that waits) are held with `Vm::hold_for_host`.
//!
//! Text goes to the host as UTF-8, each half of a surrogate pair as three replacement characters, and comes
//! back as `Units` reads it: that is what QuickJS and the Rust around it make of the same text.

use super::clock::Clock;
use super::compile::compile_script;
use super::{Argv, Ex, Key, Vm, R};
use crate::arena::Handle;
use crate::budget::{Budget, Room, RoomFor, Trap};
use crate::chars::Chars;
use crate::shape::PropFlags;
use crate::stack;
use crate::syntax::{ParseContext, Source};
use crate::value::{Class, Obj, Str, Value, MAX_STRING_LEN, OBJ_BASE, PROMISE_BYTES, STR_BASE};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

/// What a program is run for. The host gets text it may keep only a copy of. Whether to stop a program is another
/// question, asked by `budget::Gate`.
pub trait Host {
    /// A script called `hostCall`. `promise` names the promise it got, which the host settles sooner or later.
    fn call(&mut self, promise: u32, reference: &str, args_json: &str);
    /// A script called `hostSync`. With an empty `out` the host does nothing and says how many bytes its answer
    /// has; asked again with that much room it does it, writes the answer, and says how much that was. A number
    /// that is not positive is no answer. In two steps, so that the bytes count as memory before they exist.
    fn sync(&mut self, op: &str, arg: &str, out: &mut [u8]) -> i32;
    fn print(&mut self, line: &str);
    /// The time in microseconds since the epoch.
    fn now_us(&mut self) -> f64;
}

/// What the host did to the session while it was called.
enum Due {
    /// It settled the promise of a `hostCall`, with a `kind` as in `qg_settle`: 0 resolves with undefined, 1 with the
    /// JSON in `payload`, 2 rejects with an error of that message, 3 also with the JSON in `extra` as its `cause`.
    Settle {
        promise: u32,
        kind: i32,
        payload: Vec<u8>,
        extra: Vec<u8>,
        /// The bytes did not fit in memory and are not here.
        lost: bool,
    },
    /// It gave a global a value.
    Set { name: Vec<u8>, value: NewValue },
}

/// The value of a global. The JSON was read once already and has no errors.
pub enum NewValue {
    Number(f64),
    Json(Vec<u8>),
}

/// What one of them takes besides its bytes, in two lists that double.
const DUE_BYTES: u64 = 256;

impl Due {
    fn bytes(&self) -> u64 {
        let texts = match self {
            Due::Settle { payload, extra, .. } => payload.len() + extra.len(),
            Due::Set { name, value } => {
                name.len()
                    + match value {
                        NewValue::Number(_) => 0,
                        NewValue::Json(json) => json.len(),
                    }
            }
        };
        DUE_BYTES + texts as u64
    }
}

/// What the owner of a session can reach while the session runs.
#[derive(Default)]
pub struct Shared {
    /// What the host did while it was called last.
    inbox: RefCell<Vec<Due>>,
    /// The bytes that may still go in there: at first as many as the session may use at all. What fits beside the
    /// rest is only known when the garbage is gone, which has to wait.
    room: Cell<u64>,
    /// The bytes that are in there.
    taken: Cell<u64>,
    /// Something did not go in there at all, not even without its bytes.
    is_full: Cell<bool>,
    /// The machine's own memory, if that can run out.
    room_for: Option<RoomFor>,
    /// The bytes the session used, and the native stack in use, when the host was called.
    used: Cell<u64>,
    native_stack: Cell<u32>,
    /// How many loops and calls a program may take, and whether the machine was not told of that yet.
    turns: Cell<u64>,
    new_turns: Cell<bool>,
    /// The session was given a program.
    began: Cell<bool>,
    /// The host has let go of the session.
    closed: Cell<bool>,
}

impl Shared {
    pub fn new(room_for: Option<RoomFor>, turns: u64) -> Shared {
        Shared {
            room_for,
            turns: Cell::new(turns),
            ..Shared::default()
        }
    }

    /// The host is called now. From here on it can do things to the session.
    pub fn publish(&self, limit: u64, used: u64, native_stack: u32) {
        self.room.set(limit.saturating_sub(self.taken.get()));
        self.used.set(used);
        self.native_stack.set(native_stack.saturating_add(stack::NATIVE_CALL));
    }

    /// Whether there may be so many bytes more here. They are counted when the machine takes them over.
    fn fits(&self, bytes: u64) -> bool {
        bytes <= self.room.get() && self.room_for.is_none_or(|f| f(bytes as usize) != Room::None)
    }

    /// The texts of `due` are there already.
    fn put(&self, due: Due) -> bool {
        let mut inbox = self.inbox.borrow_mut();
        let bytes = due.bytes();
        let there_is_room = bytes <= self.room.get() && self.fits(DUE_BYTES) && inbox.try_reserve(1).is_ok();
        if there_is_room {
            self.room.set(self.room.get() - bytes);
            self.taken.set(self.taken.get() + bytes);
            inbox.push(due);
        }
        there_is_room
    }

    fn take(&self) -> (Vec<Due>, bool) {
        self.taken.set(0);
        (self.inbox.take(), self.is_full.take())
    }

    /// Settle a promise once the host function that runs now has returned. An answer for which there is no memory
    /// rejects it.
    pub fn settle(&self, promise: u32, kind: i32, payload: &[u8], extra: &[u8]) {
        let texts = self
            .fits(DUE_BYTES + payload.len() as u64 + extra.len() as u64)
            .then(|| Some((copy(payload)?, copy(extra)?)))
            .flatten();
        let lost = texts.is_none();
        let (payload, extra) = texts.unwrap_or_default();
        let there_is_room = self.put(Due::Settle {
            promise,
            kind,
            payload,
            extra,
            lost,
        });
        if !there_is_room {
            self.is_full.set(true);
        }
    }

    /// Give a global a value once the host function that runs now has returned. False if there is no memory for it, or
    /// if it is no JSON.
    pub fn set(&self, name: &[u8], value: Result<f64, &[u8]>) -> bool {
        let json: &[u8] = value.err().unwrap_or_default();
        if name.contains(&0)
            || !self.fits(DUE_BYTES + (name.len() + json.len()) as u64)
            || (value.is_err() && !is_json(json))
        {
            return false;
        }
        let (Some(name), Some(json)) = (copy(name), copy(json)) else {
            return false;
        };
        let value = value.map_or(NewValue::Json(json), NewValue::Number);
        self.put(Due::Set { name, value })
    }

    /// Another limit for the loops and calls of a program, also for the one that runs or waits.
    pub fn set_turns(&self, turns: u64) {
        self.turns.set(turns);
        self.new_turns.set(true);
    }

    pub fn turns(&self) -> u64 {
        self.turns.get()
    }

    pub fn begin(&self) {
        self.began.set(true);
    }

    pub fn began(&self) -> bool {
        self.began.get()
    }

    /// End what the session runs when the host has returned.
    pub fn close(&self) {
        self.closed.set(true);
    }

    pub fn is_closed(&self) -> bool {
        self.closed.get()
    }

    /// The bytes the session used where the host was called.
    pub fn used(&self) -> u64 {
        self.used.get()
    }

    /// The native stack in use there.
    pub fn native_stack(&self) -> u32 {
        self.native_stack.get()
    }
}

fn copy(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut v = Vec::new();
    v.try_reserve_exact(bytes.len()).ok()?;
    v.extend_from_slice(bytes);
    Some(v)
}

/// Whether the bytes are JSON that `Vm::host_json` can read.
fn is_json(bytes: &[u8]) -> bool {
    !decoded_len(bytes).bad && super::json::is_json(Units::new(bytes))
}

/// A promise the host owes an answer to: its number and place in the list. A node of the tree has room for
/// eleven and at least five of them.
pub const PENDING_BYTES: u64 = 64;

pub(crate) struct HostState {
    host: Box<dyn Host>,
    shared: Rc<Shared>,
    /// The promises of `hostCall` that are not settled, by number. Nothing but the host can settle one, so it
    /// needs no functions for that.
    pending: BTreeMap<u32, Handle<Obj>>,
    /// The number of the next one: they count up from 0 and none is used twice.
    next: u32,
    /// The first number of the program that runs. A stop takes its promises out of the list.
    first: u32,
    /// Taken over from the inbox, and held.
    due: VecDeque<Due>,
    /// The promise that the last program's value was, until it is settled.
    result: Option<Handle<Obj>>,
    /// The native stack in use below the machine: that of another session, whose host function called.
    pub(super) base: u32,
}

impl HostState {
    pub(super) fn pending(&self) -> usize {
        self.pending.len()
    }

    /// The last promise of those from `first` on.
    fn last_pending(&self, first: u32) -> Option<u32> {
        self.pending
            .last_key_value()
            .map(|(&id, _)| id)
            .filter(|&id| id >= first)
    }

    /// Whether `due` is an answer that nobody waits for.
    fn is_late(&self, due: &Due) -> bool {
        matches!(due, Due::Settle { promise, .. } if !self.pending.contains_key(promise))
    }

    /// The promises, which are too many for a list.
    pub(super) fn roots(&self) -> impl Iterator<Item = &Handle<Obj>> {
        self.pending.values().chain(&self.result)
    }
}

/// Why a program ended without a value of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// `Interrupted` stands also for too many jobs, and for a session that the host let go of.
    Trap(Trap),
    Unsupported(&'static str),
}

/// How a promise is.
pub enum Settled {
    No,
    Fulfilled(Value),
    Rejected(Value),
}

/// Fuel of a call of a host function, on top of the text that is copied.
const HOST_FUEL: u64 = 16;
/// The promise of a `hostCall` and its place in the list.
const CALL_BYTES: u64 = OBJ_BASE + PROMISE_BYTES + PENDING_BYTES;

/// Text for the host, whose bytes count until `Vm::release_text`.
#[derive(Default)]
pub struct HostText {
    pub text: String,
    held: u64,
}

impl Vm {
    /// Give scripts a host: its functions, its clock, and the globals that come with one. `session` is what sets this
    /// machine apart from others with the same clock.
    pub fn install_host(&mut self, host: Box<dyn Host>, shared: Rc<Shared>, session: u32) -> R<()> {
        self.host = Some(Box::new(HostState {
            host,
            shared,
            pending: BTreeMap::new(),
            next: 0,
            first: 0,
            due: VecDeque::new(),
            result: None,
            base: self.heap.budget.native_stack,
        }));
        self.clock = Clock::Session;
        self.seed_random_from_clock(session)?;
        self.install_host_globals()?;
        for (name, len, f) in [
            ("hostCall", 2, host_call as super::NativeFn),
            ("hostSync", 2, host_sync),
            ("print", 1, host_print),
        ] {
            let f = self.native(name, len, f, false)?;
            let name = self.heap.intern_permanent(name)?;
            self.heap
                .define(self.global, name, Value::Object(f), PropFlags::DEFAULT)?;
        }
        Ok(())
    }

    fn host_state(&mut self) -> &mut HostState {
        self.host.as_mut().expect("a session has a host")
    }

    /// Call the host, unless it has stopped the program. It cannot reach the machine meanwhile, only `Shared`.
    pub(super) fn ask_host<T>(&mut self, f: impl FnOnce(&mut dyn Host) -> T) -> R<T> {
        self.heap.budget.check_stop()?;
        let b = &self.heap.budget;
        let (limit, used, native_stack) = (b.mem_limit(), b.total_used(), b.native_stack);
        let h = self.host_state();
        h.shared.publish(limit, used, native_stack);
        let r = f(&mut *h.host);
        self.check_closed()?;
        self.heap.budget.check_left()?;
        Ok(r)
    }

    /// Fail if the host has let go of the session: script cannot catch that.
    fn check_closed(&mut self) -> R<()> {
        match self.host_state().shared.closed.get() {
            true => Err(self.heap.budget.interrupt().into()),
            false => Ok(()),
        }
    }

    /// Ask the host whether to stop, between two jobs.
    fn ask_interrupt(&mut self) -> R<()> {
        self.heap.budget.poll()?;
        self.after_host()
    }

    /// Do what the host asked for while it was called. Everything that is needed later has to be a root.
    #[inline]
    pub fn after_host(&mut self) -> R<()> {
        self.check_closed()?;
        let h = self.host_state();
        if h.shared.new_turns.take() {
            let turns = h.shared.turns();
            self.heap.budget.set_turn_limit(turns);
        }
        let h = self.host_state();
        if h.due.is_empty() && h.shared.inbox.borrow().is_empty() && !h.shared.is_full.get() {
            return Ok(());
        }
        let r = self.do_what_is_due();
        self.note_stop(r)
    }

    #[inline(never)]
    fn do_what_is_due(&mut self) -> R<()> {
        let before = self.host_state().due.len();
        self.take_inbox()?;
        // Script can run here and call the host, who does more. That is done when that call returns, after what is left
        // here, so all of it is done in the order in which the host did it.
        let r = self.deeper(stack::NATIVE_CALL, |vm| {
            while let Some(due) = vm.host_state().due.pop_front() {
                let bytes = due.bytes();
                let r = match due {
                    Due::Set { name, value } => vm.set_global(&name, value),
                    Due::Settle {
                        promise,
                        kind,
                        payload,
                        extra,
                        lost,
                    } => vm.settle_host_call(promise, (!lost).then_some(kind), &payload, &extra),
                };
                vm.release_for_host(bytes);
                r?;
            }
            Ok(())
        });
        let Err(Ex::Throw(e)) = r else { return r };
        // Too deep to begin. What was there before is for whoever left it. No script runs for a rejection, so this needs no
        // more of the stack. To give a global a value can run script, which would have failed in the same way.
        self.with_root(e, |vm| {
            while let Some(due) = vm.host_state().due.remove(before) {
                vm.release_for_host(due.bytes());
                if let Due::Settle { promise, .. } = due {
                    if let Some(p) = vm.take_pending(promise) {
                        let r = vm.with_root(Value::Object(p), |vm| vm.settle(p, 2, e));
                        vm.or_lose(Value::Object(p), r)?;
                    }
                }
            }
            Ok(())
        })
    }

    /// Take over what is in the inbox, and count it.
    fn take_inbox(&mut self) -> R<()> {
        let (inbox, is_full) = self.host_state().shared.take();
        self.make_room(inbox.iter().map(Due::bytes).sum());
        let mut r = Ok(());
        for due in inbox {
            if r.is_ok() {
                r = self.take_over(due);
            } else {
                self.drop_due(due);
            }
        }
        match is_full {
            true => Err(Trap::OutOfMemory.into()),
            false => Ok(r?),
        }
    }

    fn take_over(&mut self, mut due: Due) -> Result<(), Trap> {
        if self.host_state().is_late(&due) {
            return Ok(());
        }
        let is_there = self.host_state().due.try_reserve(1).is_ok();
        if is_there && self.hold_for_host(due.bytes()).is_err() {
            // An answer can be one that did not fit. Nothing else would tell of a value that is missing.
            if let Due::Settle {
                payload, extra, lost, ..
            } = &mut due
            {
                (*payload, *extra, *lost) = (Vec::new(), Vec::new(), true);
            }
            if matches!(due, Due::Set { .. }) || self.hold_for_host(due.bytes()).is_err() {
                self.drop_due(due);
                return Err(Trap::OutOfMemory);
            }
        }
        if !is_there {
            self.drop_due(due);
            return Err(Trap::OutOfMemory);
        }
        self.host_state().due.push_back(due);
        Ok(())
    }

    /// The program is about to end for want of memory, and `due` will not be done.
    fn drop_due(&mut self, due: Due) {
        if let Due::Settle { promise, .. } = due {
            if let Some(p) = self.take_pending(promise) {
                self.give_up(p);
            }
        }
    }

    /// Take a promise out of the list of those that wait. Until it is settled it has to be a root.
    fn take_pending(&mut self, promise: u32) -> Option<Handle<Obj>> {
        let p = self.host_state().pending.remove(&promise)?;
        self.heap.budget.release(PENDING_BYTES);
        Some(p)
    }

    /// Settle the promise of a `hostCall`, as `Due::Settle` says; without a `kind` its answer was lost. One that is not
    /// waiting is left alone.
    pub fn settle_host_call(&mut self, promise: u32, kind: Option<i32>, payload: &[u8], extra: &[u8]) -> R<()> {
        self.heap.budget.charge(HOST_FUEL)?;
        let Some(p) = self.take_pending(promise) else {
            return Ok(());
        };
        let r = self.with_root(Value::Object(p), |vm| {
            let r = vm.settlement(kind, payload, extra);
            match r {
                Ok(v) => vm.with_root(v, |vm| vm.resolve_promise(p, v)),
                Err(Ex::Throw(e)) => vm.with_root(e, |vm| vm.settle(p, 2, e)),
                Err(e) => Err(e),
            }
        });
        self.or_lose(Value::Object(p), r)
    }

    /// The value to resolve a promise with, or the error to reject it with.
    fn settlement(&mut self, kind: Option<i32>, payload: &[u8], extra: &[u8]) -> R<Value> {
        let e = match kind {
            Some(0) => return Ok(Value::Undefined),
            Some(1) => match self.host_json(payload) {
                Ok(v) => return Ok(v),
                Err(Ex::Throw(e)) => {
                    let text = self.describe_thrown_value(e)?;
                    let r = self.host_error(&text.text);
                    self.release_text(text);
                    r?
                }
                Err(e) => return Err(e),
            },
            Some(kind @ (2 | 3)) => {
                let e = self.host_error_lossy(payload)?;
                if kind == 3 {
                    self.with_root(e, |vm| match vm.host_json(extra) {
                        Ok(cause) => vm.with_root(cause, |vm| {
                            let k = Key::Atom(vm.heap.intern_permanent("cause")?);
                            vm.ignore_throw(|vm| vm.put_value(e, k, cause, false))
                        }),
                        Err(Ex::Throw(_)) => Ok(()),
                        Err(e) => Err(e),
                    })?;
                }
                e
            }
            Some(_) => self.host_error("unknown host settlement")?,
            None => self.host_error("the answer of the host does not fit in memory")?,
        };
        Err(Ex::Throw(e))
    }

    fn ignore_throw(&mut self, f: impl FnOnce(&mut Vm) -> R<()>) -> R<()> {
        match f(self) {
            Err(Ex::Throw(_)) => Ok(()),
            r => r,
        }
    }

    /// `host_error` with the text that Rust makes of bytes which may be no UTF-8.
    fn host_error_lossy(&mut self, message: &[u8]) -> R<Value> {
        if let Ok(message) = std::str::from_utf8(message) {
            return self.host_error(message);
        }
        // A bad byte becomes three, in a text that doubles.
        let bytes = 6 * message.len() as u64;
        self.make_room(bytes);
        self.heap.reserve_external(bytes)?;
        let r = self.host_error(&String::from_utf8_lossy(message));
        self.heap.budget.release_external(bytes);
        r
    }

    /// `new Error(message)` with the global `Error` of the script, whatever that is, and an error without a
    /// message if that fails.
    fn host_error(&mut self, message: &str) -> R<Value> {
        let m = self.host_str(message.as_bytes())?;
        self.with_root(Value::String(m), |vm| {
            let k = Key::Atom(vm.heap.intern_permanent("Error")?);
            let made = vm.get_value(Value::Object(vm.global), k).and_then(|ctor| match ctor {
                Value::Object(h) if vm.is_constructor(h) => vm.construct_value(ctor, &[Value::String(m)]),
                _ => Err(Ex::Throw(Value::Undefined)),
            });
            match made {
                Err(Ex::Throw(_)) => vm.make_error(vm.realm.error_proto, ""),
                r => r,
            }
        })
    }

    // ---- text ------------------------------------------------------------------------------

    /// A string of the bytes the host gave.
    fn host_str(&mut self, bytes: &[u8]) -> R<Handle<Str>> {
        self.heap.budget.charge(Budget::read_fuel(bytes.len() as u64))?;
        let Decoded { units, wide, .. } = decoded_len(bytes);
        if units > MAX_STRING_LEN {
            return Err(Ex::Trap(Trap::StringTooLong));
        }
        let size = (units as u64) << u32::from(wide);
        // The text is copied once more, unless it is ASCII.
        self.make_room(STR_BASE + 2 * size);
        self.heap.budget.check_fits(2 * size)?;
        let chars = if units == bytes.len() && bytes.is_ascii() {
            Chars::from_latin1(bytes)
        } else if wide {
            let mut out: Vec<u16> = Vec::with_capacity(units);
            out.extend(Units::new(bytes));
            Chars::from_vec(out)
        } else {
            let mut out: Vec<u8> = Vec::with_capacity(units);
            out.extend(Units::new(bytes).map(|u| u as u8));
            Chars::from_latin1(&out)
        };
        Ok(self.heap.new_str(chars)?)
    }

    /// The value of JSON text the host gave.
    fn host_json(&mut self, bytes: &[u8]) -> R<Value> {
        let Decoded { units: n, bad, .. } = decoded_len(bytes);
        if bad {
            return Err(self.syntax_error("Bad UTF-8 sequence in JSON"));
        }
        let held = 2 * n as u64;
        self.make_room(held);
        self.heap.reserve_external(held)?;
        let mut units: Vec<u16> = Vec::with_capacity(n);
        units.extend(Units::new(bytes));
        let r = self.json_of_units(&units);
        self.heap.budget.release_external(held);
        r
    }

    /// The text of `h`.
    fn text_of(&mut self, h: Handle<Str>) -> R<HostText> {
        let c = self.flat_in_room(h)?;
        self.heap.budget.charge(Budget::read_fuel(c.len() as u64))?;
        let halves = |c: Result<char, _>| c.map_or(3 * char::REPLACEMENT_CHARACTER.len_utf8(), char::len_utf8);
        let bytes: usize = char::decode_utf16(c.units()).map(halves).sum();
        self.room_beside(Value::String(h), bytes as u64);
        self.heap.reserve_external(bytes as u64)?;
        let mut text = String::with_capacity(bytes);
        for c in char::decode_utf16(c.units()) {
            match c {
                Ok(c) => text.push(c),
                Err(_) => text.extend([char::REPLACEMENT_CHARACTER; 3]),
            }
        }
        Ok(HostText {
            text,
            held: bytes as u64,
        })
    }

    /// The text for `String(v)`, and of an error that cannot be converted its message. Empty if that fails as
    /// well: what a script throws on the way is lost.
    fn text_of_value(&mut self, v: Value) -> R<HostText> {
        self.with_root(v, |vm| {
            let s = match vm.to_string(v) {
                Ok(s) => s,
                Err(Ex::Throw(_)) => {
                    let Value::Object(h) = v else {
                        return Ok(HostText::default());
                    };
                    if !matches!(vm.heap.class(h), Class::Error(_)) {
                        return Ok(HostText::default());
                    }
                    match vm.get_obj(h, Key::Atom(vm.atoms.message), v) {
                        Ok(Value::String(s)) => s,
                        Ok(_) | Err(Ex::Throw(_)) => return Ok(HostText::default()),
                        Err(e) => return Err(e),
                    }
                }
                Err(e) => return Err(e),
            };
            vm.text_of(s)
        })
    }

    /// `JSON.stringify(v)` as text, if there is one.
    fn value_json(&mut self, v: Value) -> R<Option<HostText>> {
        Ok(self.json_for_host(v)?.map(|text| HostText {
            held: text.len() as u64,
            text,
        }))
    }

    /// The result of a program whose value is `v`: its JSON, if it has any.
    pub fn result_text(&mut self, v: Value) -> R<Option<HostText>> {
        let r = match v {
            Value::Undefined => Ok(None),
            v => self.value_json(v),
        };
        let r = r.and_then(|text| Ok(self.heap.budget.check_stop().map(|()| text)?));
        self.note_stop(r)
    }

    /// The result of a program that threw `v`.
    pub fn error_text(&mut self, v: Value) -> R<HostText> {
        let r = self.describe_thrown_value(v);
        let r = r.and_then(|text| Ok(self.heap.budget.check_stop().map(|()| text)?));
        self.note_stop(r)
    }

    /// What a thrown value is told as: its text, then its stack if it has one and that does not repeat the text.
    fn describe_thrown_value(&mut self, v: Value) -> R<HostText> {
        self.with_root(v, |vm| {
            let mut message = vm.text_of_value(v)?;
            let r = vm.add_stack(v, &mut message);
            match r {
                Ok(()) => Ok(message),
                Err(e) => {
                    vm.release_text(message);
                    Err(e)
                }
            }
        })
    }

    fn add_stack(&mut self, v: Value, message: &mut HostText) -> R<()> {
        let k = Key::Atom(self.heap.intern_permanent("stack")?);
        let stack = match self.get_value(v, k) {
            Ok(Value::String(s)) => self.text_of(s)?,
            Ok(_) | Err(Ex::Throw(_)) => HostText::default(),
            Err(e) => return Err(e),
        };
        let r = self.join_stack(message, &stack);
        self.release_text(stack);
        r
    }

    fn join_stack(&mut self, message: &mut HostText, stack: &HostText) -> R<()> {
        if stack.text.is_empty() {
            return match message.text.is_empty() {
                true => self.append(message, "Error"),
                false => Ok(()),
            };
        }
        let both = (message.text.len() + stack.text.len()) as u64;
        self.heap.budget.charge(Budget::read_fuel(both))?;
        if stack.text.starts_with(&message.text) {
            message.text.clear();
        } else if !message.text.ends_with('\n') {
            self.append(message, "\n")?;
        }
        self.append(message, &stack.text)
    }

    /// Append to a text. It doubles, and both copies count while it does.
    fn append(&mut self, to: &mut HostText, more: &str) -> R<()> {
        self.heap.budget.charge(Budget::copy_fuel(more.len() as u64))?;
        let len = to.text.len() + more.len();
        if len as u64 > to.held {
            let bytes = (len as u64).max(2 * to.held);
            self.make_room(bytes);
            self.heap.reserve_external(bytes)?;
            let mut text = String::with_capacity(bytes as usize);
            text.push_str(&to.text);
            to.text = text;
            self.heap.budget.release_external(to.held);
            to.held = bytes;
        }
        to.text.push_str(more);
        Ok(())
    }

    pub fn release_text(&mut self, text: HostText) {
        self.heap.budget.release_external(text.held);
    }

    /// Keep `text` through the end of the program, and through a stop, until `drop_text`.
    pub fn keep_text(&mut self, text: &HostText) {
        self.hold_counted(text.held);
    }

    pub fn drop_text(&mut self, text: HostText) {
        self.release_for_host(text.held);
    }

    // ---- what a session does ---------------------------------------------------------------

    /// Run `source` as a script and give its value, which nothing else keeps. The jobs it queued wait.
    pub fn run_script(&mut self, source: &[u8]) -> R<Value> {
        self.fail_cut_off()?;
        let chars = source.len() as u64;
        self.heap.budget.charge(1 + Budget::copy_fuel(chars))?;
        self.make_room(chars * super::SOURCE_CHAR_BYTES);
        self.heap.budget.check_fits(chars * super::SOURCE_CHAR_BYTES)?;
        let mut text = Source::with_capacity(source.len(), 0);
        match std::str::from_utf8(source) {
            Ok(s) => text.push_str(s),
            // The halves of surrogate pairs are the one thing that a script may have and UTF-8 has not.
            Err(_) => {
                let Decoded { units: n, bad, .. } = decoded_len(source);
                if bad {
                    return Err(self.syntax_error("invalid UTF-8 sequence"));
                }
                let mut units: Vec<u16> = Vec::with_capacity(n);
                units.extend(Units::new(source));
                text.push_utf16(&units);
            }
        }
        let what = "a construct in a script";
        // A stop up to here leaves nothing: no script ran.
        let (compiled, decls) = self.compile_text(text, ParseContext::default(), what, compile_script)?;
        let r = self
            .check_global_decls(&decls)
            .and_then(|()| self.exec_module(compiled));
        self.note_stop(r)
    }

    /// Keep `v` as the result to wait for if it is a promise.
    pub fn hold_result(&mut self, v: Value) -> bool {
        let promise = match v {
            Value::Object(h) if matches!(self.heap.class(h), Class::Promise(_)) => Some(h),
            _ => None,
        };
        self.host_state().result = promise;
        promise.is_some()
    }

    /// Whether there is a promise to wait for, and how it is.
    pub fn held_result(&mut self) -> Option<Settled> {
        let p = self.host_state().result?;
        let Class::Promise(s) = self.heap.class(p) else {
            return None;
        };
        Some(match s.state {
            0 => Settled::No,
            1 => Settled::Fulfilled(s.result),
            _ => Settled::Rejected(s.result),
        })
    }

    pub fn drop_result(&mut self) {
        self.host_state().result = None;
    }

    /// A value for `set_global_value`: the caller holds a root of it. The error of a script is that of the JSON.
    pub fn new_value(&mut self, value: Result<f64, &[u8]>) -> R<Value> {
        match value {
            Ok(n) => Ok(Value::Number(n)),
            Err(json) => self.host_json(json),
        }
    }

    /// `globalThis[name] = v`. What a setter throws is lost.
    pub fn set_global_value(&mut self, name: &[u8], v: Value) -> R<()> {
        let r = self.with_root(v, |vm| {
            let name = vm.host_str(name)?;
            let keys = vm.key_mark();
            let r = vm
                .to_key(Value::String(name))
                .and_then(|k| vm.ignore_throw(|vm| vm.put_value(Value::Object(vm.global), k, v, false)));
            vm.unroot_atoms(keys);
            r
        });
        let r = r.and_then(|()| Ok(self.heap.budget.check_stop()?));
        self.note_stop(r)
    }

    /// The same for a value that waited: its JSON has no errors, but this can be too deep in the stack to read it, which
    /// then is as if a setter had thrown that.
    fn set_global(&mut self, name: &[u8], value: NewValue) -> R<()> {
        self.ignore_throw(|vm| {
            let v = match value {
                NewValue::Number(n) => vm.new_value(Ok(n))?,
                NewValue::Json(json) => vm.new_value(Err(&json))?,
            };
            vm.set_global_value(name, v)
        })
    }

    // ---- between programs ------------------------------------------------------------------

    /// From here on what a script asks of the host belongs to another program.
    pub fn begin_host_calls(&mut self) {
        let h = self.host_state();
        h.first = h.next;
    }

    /// Ask the host whether to go on, do what it asked for, and run one job that waits. An error of a script ends the
    /// job and no more. False if there is none.
    pub fn run_job_for_host(&mut self) -> R<bool> {
        match self.ask_interrupt().and_then(|()| self.run_next_job()) {
            Err(Ex::Throw(_)) => {
                self.clear_kept();
                Ok(true)
            }
            r => self.note_stop(r),
        }
    }

    /// What ran before the jobs has ended.
    pub fn before_jobs(&mut self) -> R<()> {
        self.clear_kept();
        let r = self.fail_cut_off();
        self.note_stop(r)
    }

    /// Run no jobs, but do what the host asked for, and see whether it stopped the program at the last moment.
    pub fn end_without_jobs(&mut self) -> R<()> {
        self.clear_kept();
        let r = self.after_host().and_then(|()| Ok(self.heap.budget.check_stop()?));
        self.note_stop(r)
    }

    /// Too many jobs ran, and those that wait are not to.
    pub fn stop_jobs(&mut self) -> Stop {
        self.recovery.stopped = true;
        Stop::Trap(self.heap.budget.interrupt())
    }

    /// After a program was stopped the shipped module asks its host once more. The answer changes nothing.
    pub fn ask_after_stop(&mut self) {
        if self.check_closed().is_ok() {
            self.heap.budget.question();
            if self.take_inbox().is_err() {
                self.recover();
            }
        }
    }

    /// Whether the program that ran last was stopped, and nothing was begun since.
    pub fn is_stopped(&self) -> bool {
        self.heap.budget.check_stop().is_err()
    }

    /// Whether the host owes an answer to this promise.
    pub fn is_pending(&self, promise: u32) -> bool {
        self.host.as_ref().is_some_and(|h| h.pending.contains_key(&promise))
    }

    /// What stopped a program, if `e` is no error of a script.
    pub fn stop_of(e: Ex) -> Result<Value, Stop> {
        match e {
            Ex::Throw(v) => Ok(v),
            Ex::Trap(t) => Err(Stop::Trap(t)),
            Ex::Unsupported(what) => Err(Stop::Unsupported(what)),
            Ex::Switch => unreachable!("the interpreter loop takes every switch"),
        }
    }

    /// Nothing runs, and `base` bytes of the native stack are in use.
    pub fn at_rest(&mut self, base: u32) {
        self.heap.budget.native_stack = base;
        self.host_state().base = base;
    }

    /// `recover` for a machine with a host. The promises of the stopped program go out of the list: an answer to one is
    /// too late. What else the host did meanwhile is done before the next program.
    pub fn recover_for_host(&mut self) {
        let h = self.host_state();
        h.result = None;
        let first = h.first;
        while let Some(id) = self.host_state().last_pending(first) {
            if let Some(p) = self.take_pending(id) {
                self.give_up(p);
            }
        }
        self.recover();
        for _ in 0..self.host_state().due.len() {
            let Some(due) = self.host_state().due.pop_front() else {
                break;
            };
            if self.host_state().is_late(&due) {
                self.release_for_host(due.bytes());
            } else {
                self.host_state().due.push_back(due);
            }
        }
        if self.take_inbox().is_err() {
            // More promises were given up.
            self.recover();
        }
    }

    /// Check that `text` and what waits to be done are all that is held for the host.
    pub fn check_held(&self, text: &HostText) -> Result<(), String> {
        let due: u64 = self.host.iter().flat_map(|h| &h.due).map(Due::bytes).sum();
        match self.host_bytes() == text.held + due {
            true => Ok(()),
            false => Err(format!("{} bytes held, not {} and {due}", self.host_bytes(), text.held)),
        }
    }

    /// How many promises wait for the host.
    pub fn pending_host_calls(&self) -> usize {
        self.host.as_ref().map_or(0, |h| h.pending.len())
    }
}

/// The UTF-16 of UTF-8 as QuickJS reads it: a surrogate stands for itself, and every byte that is no part of a
/// character is a replacement character.
struct Units<'a> {
    bytes: &'a [u8],
    i: usize,
    /// The second half of a pair, unless it is 0.
    low: u16,
    /// Whether there was a byte that is no part of a character.
    bad: bool,
}

impl Units<'_> {
    fn new(bytes: &[u8]) -> Units<'_> {
        Units {
            bytes,
            i: 0,
            low: 0,
            bad: false,
        }
    }
}

impl Iterator for Units<'_> {
    type Item = u16;

    #[inline]
    fn next(&mut self) -> Option<u16> {
        if self.low != 0 {
            return Some(std::mem::take(&mut self.low));
        }
        let (bytes, i) = (self.bytes, self.i);
        let &lead = bytes.get(i)?;
        let tail = |n: usize| {
            bytes
                .get(i + n)
                .filter(|b| (0x80..0xc0).contains(*b))
                .map(|b| u32::from(b & 0x3f))
        };
        let lead = u32::from(lead);
        let read = match lead {
            0..0x80 => Some((1, lead)),
            0xc2..0xe0 => tail(1).map(|a| (2, (lead & 0x1f) << 6 | a)),
            0xe0..0xf0 => tail(1)
                .zip(tail(2))
                .map(|(a, b)| (3, (lead & 0xf) << 12 | a << 6 | b))
                .filter(|c| c.1 >= 0x800),
            0xf0..0xf5 => tail(1)
                .zip(tail(2))
                .zip(tail(3))
                .map(|((a, b), c)| (4, (lead & 7) << 18 | a << 12 | b << 6 | c))
                .filter(|c| (0x1_0000..0x11_0000).contains(&c.1)),
            _ => None,
        };
        self.bad |= read.is_none();
        let (n, c) = read.unwrap_or((1, 0xfffd));
        self.i += n;
        if c > 0xffff {
            self.low = (0xdc00 | (c & 0x3ff)) as u16;
            return Some((0xd7c0 + (c >> 10)) as u16);
        }
        Some(c as u16)
    }
}

/// What `Units` makes of a text: how many units, whether some need two bytes, and whether some bytes were no
/// part of a character.
#[derive(Debug, PartialEq)]
struct Decoded {
    units: usize,
    wide: bool,
    bad: bool,
}

fn decoded_len(bytes: &[u8]) -> Decoded {
    if bytes.is_ascii() {
        return Decoded {
            units: bytes.len(),
            wide: false,
            bad: false,
        };
    }
    let (mut n, mut all) = (0, 0);
    let mut units = Units::new(bytes);
    for u in &mut units {
        n += 1;
        all |= u;
    }
    Decoded {
        units: n,
        wide: all > 0xff,
        bad: units.bad,
    }
}

// ---- the functions -------------------------------------------------------------------------

/// `hostCall(reference, args)`: a promise that the host settles.
fn host_call(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    vm.heap.budget.charge(HOST_FUEL)?;
    let reference = match args.len {
        0 => HostText::default(),
        _ => vm.text_of_value(vm.arg(args, 0))?,
    };
    let r = host_call_with(vm, args, &reference);
    vm.release_text(reference);
    let p = r?;
    vm.with_root(p, |vm| vm.after_host())?;
    Ok(p)
}

fn host_call_with(vm: &mut Vm, args: Argv, reference: &HostText) -> R<Value> {
    let json = match vm.arg(args, 1) {
        Value::Undefined => None,
        v => match vm.value_json(v) {
            Err(Ex::Throw(e)) => {
                let text = vm.describe_thrown_value(e)?;
                let e = vm.host_error(&text.text);
                vm.release_text(text);
                return Err(Ex::Throw(e?));
            }
            r => r?,
        },
    };
    let r = start_host_call(vm, &reference.text, json.as_ref().map_or("{}", |j| &j.text));
    if let Some(j) = json {
        vm.release_text(j);
    }
    r
}

fn start_host_call(vm: &mut Vm, reference: &str, args_json: &str) -> R<Value> {
    // The host may answer at once.
    vm.make_room(CALL_BYTES + DUE_BYTES);
    let p = vm.new_promise()?;
    vm.heap.alloc_charge(PENDING_BYTES)?;
    let h = vm.host_state();
    let id = h.next;
    let Some(next) = id.checked_add(1) else {
        vm.heap.budget.release(PENDING_BYTES);
        return Err(vm.range_error("too many host calls"));
    };
    h.next = next;
    h.pending.insert(id, p);
    vm.ask_host(|h| h.call(id, reference, args_json))?;
    Ok(Value::Object(p))
}

/// `hostSync(op, arg)`: the host's answer, as a string.
fn host_sync(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    vm.heap.budget.charge(HOST_FUEL)?;
    let op = match args.len {
        0 => HostText::default(),
        _ => vm.text_of_value(vm.arg(args, 0))?,
    };
    let arg = match args.len {
        0 | 1 => Ok(HostText::default()),
        _ => vm.text_of_value(vm.arg(args, 1)),
    };
    let r = arg.and_then(|arg| {
        let r = read_sync(vm, &op.text, &arg.text);
        vm.release_text(arg);
        r
    });
    vm.release_text(op);
    let s = Value::String(r?);
    vm.with_root(s, |vm| vm.after_host())?;
    Ok(s)
}

fn read_sync(vm: &mut Vm, op: &str, arg: &str) -> R<Handle<Str>> {
    let need = vm.ask_host(|h| h.sync(op, arg, &mut []))?.max(0) as usize;
    // Before there is a buffer for it.
    vm.make_room(need as u64);
    vm.heap.reserve_external(need as u64)?;
    let r = match need {
        0 => vm.host_str(&[]),
        _ => {
            let mut out = vec![0; need];
            let wrote = vm.ask_host(|h| h.sync(op, arg, &mut out))?.max(0) as usize;
            vm.host_str(&out[..wrote.min(need)])
        }
    };
    vm.heap.budget.release_external(need as u64);
    r
}

/// `print(...values)`: strings as they are, other values as JSON, or as a string if they have none.
fn host_print(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    vm.heap.budget.charge(HOST_FUEL)?;
    let mut line = HostText::default();
    let r = print_line(vm, args, &mut line).and_then(|()| vm.ask_host(|h| h.print(&line.text)));
    vm.release_text(line);
    r?;
    vm.after_host()?;
    Ok(Value::Undefined)
}

fn print_line(vm: &mut Vm, args: Argv, line: &mut HostText) -> R<()> {
    for i in 0..args.len {
        vm.heap.budget.charge(1)?;
        if i > 0 {
            vm.append(line, " ")?;
        }
        let v = vm.arg(args, i);
        if v.is_undefined() {
            vm.append(line, "undefined")?;
            continue;
        }
        let text = match v {
            Value::String(_) => vm.text_of_value(v)?,
            _ => match vm.value_json(v) {
                Ok(Some(text)) => text,
                Ok(None) | Err(Ex::Throw(_)) => vm.text_of_value(v)?,
                Err(e) => return Err(e),
            },
        };
        let r = vm.append(line, &text.text);
        vm.release_text(text);
        r?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(bytes: &[u8]) -> Vec<u16> {
        let mut read = Units::new(bytes);
        let out: Vec<u16> = (&mut read).collect();
        let bad = read.bad;
        let units = out.len();
        let wide = out.iter().any(|&u| u > 0xff);
        assert_eq!(decoded_len(bytes), Decoded { units, wide, bad });
        out
    }

    #[test]
    fn text_is_decoded_as_quickjs_does() {
        // What the shipped module answered for the same bytes.
        let bad = 0xfffd;
        assert_eq!(read(b"a\xff\xed\xa0\x80b\xf0\x9f"), [0x61, bad, 0xd800, 0x62, bad, bad]);
        let mut want = vec![bad; 9];
        want.extend([0xd83d, 0xde00]);
        assert_eq!(read(b"\xf4\x90\x80\x80\xc0\x80\xe0\x80\x80\xf0\x9f\x98\x80"), want);
        for c in [
            '\u{80}',
            '\u{7ff}',
            '\u{800}',
            '\u{ffff}',
            '\u{10000}',
            '\u{10ffff}',
            '\u{d7ff}',
            '\u{e000}',
        ] {
            let text = format!("x{c}y");
            assert_eq!(read(text.as_bytes()), text.encode_utf16().collect::<Vec<u16>>());
        }
    }

    #[test]
    fn a_waiting_promise_takes_no_more_than_it_counts() {
        // A leaf has eleven keys and values and two more words; in the worst case five are used, and there is a
        // node above for every six of them, with twelve pointers.
        let leaf = 11 * (4 + size_of::<Handle<Obj>>()) + 16;
        let inner = leaf + 12 * 8;
        assert!((leaf + 16) as u64 / 6 + (inner + 16) as u64 / 36 <= PENDING_BYTES);
        // Each of its two texts is a block of its own, and a list can have room for twice as many.
        assert!(2 * size_of::<Due>() as u64 + 2 * 16 <= DUE_BYTES);
    }
}
