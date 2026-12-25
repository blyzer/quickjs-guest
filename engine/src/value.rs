//! Values and the heap cells they point at.

use crate::arena::Handle;
use crate::atom::Atom;
use crate::bigint::Big;
use crate::budget::Budget;
use crate::chars::Chars;
use crate::index::REACH;
use crate::shape::Shape;
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Clone, Copy, Debug)]
pub enum Value {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(Handle<Str>),
    /// An arbitrary-precision integer, immutable once made.
    BigInt(Handle<Big>),
    /// A symbol is an atom no string equals; the value keeps the atom alive.
    Symbol(Atom),
    Object(Handle<Obj>),
    /// Internal, never visible to a script: an uninitialized binding (the
    /// temporal dead zone) or an array hole.
    Empty,
}

pub const STR_BASE: u64 = 24;
pub const ROPE_NODE: u64 = 16;
pub const OBJ_BASE: u64 = 32;
/// A `BigInt` cell, before its limbs.
pub const BIG_BASE: u64 = 24;
pub const SLOT_BYTES: u64 = 16;
/// Longest string, in code units.
pub const MAX_STRING_LEN: usize = (1 << 30) - 1;
/// Concatenations shorter than this are copied; longer ones become rope nodes.
pub const ROPE_THRESHOLD: usize = 32;

/// Cost-model bytes of a `BigInt` cell: fixed constants, so the same on every target.
pub fn big_size(b: &Big) -> u64 {
    BIG_BASE + 4 * b.limbs() as u64
}

pub enum StrRepr {
    Flat(Chars),
    Rope { left: Handle<Str>, right: Handle<Str> },
}

pub struct Str {
    pub len: u32,
    pub repr: StrRepr,
}

impl Str {
    pub fn size(&self) -> u64 {
        match &self.repr {
            StrRepr::Flat(c) => STR_BASE + c.byte_size(),
            StrRepr::Rope { .. } => STR_BASE + ROPE_NODE,
        }
    }
}

/// What an object is, beyond its properties. Everything here is plain data in
/// the heap, so a snapshot of the heap is a snapshot of the program.
pub enum Class {
    Ordinary,
    /// An array. Indices below `elems.len()` live in `elems` (all plain writable, enumerable,
    /// configurable data; `Value::Empty` marks a hole). Every other index lives in the
    /// object's ordinary properties, which is where accessors, read-only elements and far-away
    /// indices go. `len` is the `length`, never below `elems.len()`.
    Array {
        elems: Vec<Value>,
        len: u32,
        /// Some index above `elems` may be stored as an ordinary property.
        sparse: bool,
        /// `length` is not writable.
        len_ro: bool,
    },
    /// A closure: an index into the interpreter's code table, and its captured scope.
    Function {
        code: u32,
        env: Option<Handle<Obj>>,
    },
    /// A built-in function, by its index in the interpreter's native table.
    Native(u32),
    /// A scope of captured variables.
    Env {
        parent: Option<Handle<Obj>>,
        vars: Vec<Value>,
    },
    /// The getter and setter of an accessor property (the value of its slot).
    Accessor {
        get: Option<Handle<Obj>>,
        set: Option<Handle<Obj>>,
    },
    /// An error, with the text its `stack` accessor gives.
    Error(Option<Handle<Str>>),
    /// The object `JSON.rawJSON` makes; its text is its `rawJSON` property.
    RawJson,
    /// A function made by `Function.prototype.bind`.
    Bound {
        target: Handle<Obj>,
        this: Value,
        args: Box<[Value]>,
        /// Whether the target can be used with `new`.
        ctor: bool,
    },
    /// A Boolean, Number or String wrapper object.
    Primitive(Value),
    /// An ArrayBuffer: its bytes, which an `ArrayBuffer.prototype.transfer` takes away.
    ArrayBuffer(Box<Buf>),
    /// An integer-indexed exotic object: element type (`vm::buffer::KINDS`), the buffer it views, and
    /// where in it the elements start and how many there are. `len` is `LEN_AUTO` for an array
    /// that follows the length of a resizable buffer.
    Typed {
        buf: Handle<Obj>,
        kind: u8,
        offset: u32,
        len: u32,
    },
    /// A DataView over `len` bytes of `buf` from `offset` (`LEN_AUTO` follows a resizable buffer).
    DataView {
        buf: Handle<Obj>,
        offset: u32,
        len: u32,
    },
    /// A Date: its time value in milliseconds since the epoch, `NaN` if invalid.
    Date(f64),
    /// A regular expression: its compiled pattern and the text it was made from.
    RegExp(Box<ReData>),
    /// A `RegExp` string iterator (`matchAll`).
    ReIter(Box<ReIter>),
    /// An array or string iterator: what it walks (`undefined` once it is done), the next
    /// position, and `keys`/`values`/`entries`/string (`vm::iter`).
    Iter {
        target: Value,
        pos: u32,
        kind: u8,
    },
    /// A generator: its saved frame and operand stack while it is suspended.
    Generator(Box<GenState>),
    /// An arguments object. A sloppy function with simple parameters has a mapped one: `map[i]`
    /// is the slot in `env` that argument `i` shares with its parameter, or `ARG_UNMAPPED`.
    Arguments {
        env: Option<Handle<Obj>>,
        map: Vec<u32>,
    },
    /// A `Map` or a `Set` (`vm::collection`).
    Collection(Box<Coll>),
    /// A promise (`vm::promise`).
    Promise(Box<PState>),
    /// A `Map` or `Set` iterator: the collection (`undefined` once done), the sequence number of
    /// the first entry it has not yet produced, a position hint valid while the collection's
    /// `epoch` has not moved, and `keys`/`values`/`entries`.
    CollIter {
        target: Value,
        next_seq: u64,
        hint: u32,
        epoch: u32,
        kind: u8,
        map: bool,
    },
    /// A proxy (`vm::proxy`): its target and handler (both `None` once revoked), and whether it
    /// can be called or constructed, which is decided by its target when it is made and kept
    /// after revocation.
    Proxy {
        target: Option<Handle<Obj>>,
        handler: Option<Handle<Obj>>,
        call: bool,
        ctor: bool,
    },
    /// Inside a module's scope, never seen by a script: an imported name's variable, in the scope of
    /// the module that exports it (`vm::module`).
    ModRef {
        env: Handle<Obj>,
        slot: u16,
    },
    /// The namespace object of a module, by its number (`vm::module`). Its exports are not
    /// properties of the object.
    Namespace(u32),
    /// A `WeakRef` (`vm::weakref`): its target, an object or a symbol, which the collector clears
    /// to `Empty` once nothing else reaches it. A symbol target is never cleared (see `Heap::collect`).
    WeakRef {
        target: Value,
    },
    /// A `FinalizationRegistry` (`vm::weakref`).
    FinReg(Box<FinReg>),
}

/// One thing registered with a `FinalizationRegistry`. `target` and `token` are weak: the
/// collector sets `target` to `Empty` when the target is gone (the cell is then due for cleanup),
/// and `token` to `Empty` when the token is gone (it can no longer be unregistered). `held` is
/// strong, as long as the registry is.
pub struct FinCell {
    pub target: Value,
    pub held: Value,
    /// `Undefined` when none was given.
    pub token: Value,
}

/// A `FinalizationRegistry`: the callback it was made with and its cells in registration order.
/// `queued` is set while the registry waits in the machine's cleanup queue, so it is there once.
/// `epoch` counts the times `unregister` removed cells, so a cleanup that is walking the cells
/// (with a cursor) can tell they moved.
pub struct FinReg {
    pub cleanup: Value,
    pub cells: Vec<FinCell>,
    pub queued: bool,
    pub epoch: u32,
}

impl FinCell {
    /// A cell a cleanup job has already handed to the callback and not yet compacted away: its
    /// held value is `Empty`, which no registration can have.
    pub fn is_spent(&self) -> bool {
        self.held.is_empty()
    }

    /// A cell whose target is gone and whose callback has not run yet.
    pub fn is_due(&self) -> bool {
        self.target.is_empty() && !self.held.is_empty()
    }
}

/// What a `RegExp` object holds besides its `lastIndex`: the program (shared with nothing, but
/// behind an `Rc` so a native can run it while it still borrows the machine) and the source text,
/// which `source` and `compile` give back.
pub struct ReData {
    pub prog: Rc<crate::regexp::Program>,
    pub source: Handle<Str>,
}

/// The state of an iterator made by `matchAll`.
pub struct ReIter {
    pub matcher: Value,
    pub string: Value,
    pub global: bool,
    pub unicode: bool,
    pub done: bool,
}

/// Bytes a `RegExp` iterator costs in the model.
pub const REITER_BYTES: u64 = 48;

/// Bytes one entry of a `Map` or `Set` costs in the model, and one slot of its index.
pub const COLL_ENTRY_BYTES: u64 = 48;
/// What one cell of a `FinalizationRegistry` costs, and one object on the keep-alive list of a job.
pub const FIN_CELL_BYTES: u64 = 48;
pub const KEPT_BYTES: u64 = 24;
/// What one reaction waiting on a promise, and one queued job, cost in the model.
pub const REACTION_BYTES: u64 = 80;
pub const JOB_BYTES: u64 = 96;

/// A callback waiting on a promise, with the capability of the promise `then` returned (all three
/// `undefined` when nobody is to be told, as for `await`).
#[derive(Clone, Copy)]
pub struct Reaction {
    pub handler: Value,
    pub promise: Value,
    pub resolve: Value,
    pub reject: Value,
}

/// The internal state of a promise.
pub struct PState {
    /// 0 pending, 1 fulfilled, 2 rejected.
    pub state: u8,
    pub result: Value,
    pub fulfill: Vec<Reaction>,
    pub reject: Vec<Reaction>,
    pub handled: bool,
}

impl PState {
    #[allow(clippy::new_without_default)]
    pub fn new() -> PState {
        PState {
            state: 0,
            result: Value::Undefined,
            fulfill: Vec::new(),
            reject: Vec::new(),
            handled: false,
        }
    }
}
pub const COLL_SLOT_BYTES: u64 = 4;
/// A key in the ordered index of a collection.
pub const COLL_ORDERED_BYTES: u64 = 96;
/// An empty slot in a collection's index.
pub const COLL_EMPTY: u32 = u32::MAX;
/// An argument that no longer shares its parameter's variable.
pub const ARG_UNMAPPED: u32 = u32::MAX;

/// One entry in insertion order. A deleted entry keeps its place (and its `seq`) with an `Empty`
/// key until the table is next rebuilt.
pub struct CollEntry {
    pub key: Value,
    pub val: Value,
    pub hash: u32,
    /// Strictly increasing along `entries`, so an iterator can find its place again after the
    /// entries were compacted.
    pub seq: u64,
}

/// `len` of a typed array or DataView that tracks the length of its resizable buffer.
pub const LEN_AUTO: u32 = u32::MAX;

/// The bytes of an ArrayBuffer. A detached buffer has no bytes and says so.
pub struct Buf {
    pub data: Vec<u8>,
    pub detached: bool,
    /// Its bytes never change again, and it cannot be resized, detached or transferred.
    pub immutable: bool,
    /// The most bytes a resizable buffer may grow to; `None` for a fixed-length buffer.
    pub max: Option<u32>,
}

/// A key by its contents, for a collection's ordered index. Equal keys (`SameValueZero`) are equal.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum CollKey {
    /// A kind of value, and which one of that kind.
    Word(u8, u64),
    /// Shares its text with the string.
    Text(Chars),
    Big(bool, Vec<u32>),
}

impl CollKey {
    /// What one key costs in the ordered index.
    pub fn bytes(&self) -> u64 {
        match self {
            CollKey::Big(_, limbs) => COLL_ORDERED_BYTES + 4 * limbs.len() as u64,
            _ => COLL_ORDERED_BYTES,
        }
    }

    /// Fuel for finding this key: a dozen or more comparisons, each as long as the key.
    pub fn fuel(&self) -> u64 {
        8 + 8 * Budget::copy_fuel(match self {
            CollKey::Word(..) => 0,
            CollKey::Text(c) => c.len() as u64,
            CollKey::Big(_, limbs) => limbs.len() as u64,
        })
    }
}

/// The index of a collection whose keys collide: positions in `entries` by key.
#[derive(Default)]
pub struct CollOrdered {
    pub map: BTreeMap<CollKey, u32>,
    /// The sum of the keys' `CollKey::bytes`.
    pub bytes: u64,
}

/// The state of a `Map` or `Set`: entries in insertion order and an open-addressing index over
/// them (indices into `entries`). Nothing here depends on addresses or on a random seed, so a script
/// can choose keys that collide: an entry lies at most `REACH` places from home, and when one does
/// not fit, an ordered index takes over from the table.
pub struct Coll {
    pub map: bool,
    /// A `WeakMap` or `WeakSet`: the collector drops an entry once its key is unreachable.
    pub weak: bool,
    pub entries: Vec<CollEntry>,
    /// Empty, or at most half full.
    pub table: Vec<u32>,
    /// In use while `table` is empty.
    pub ordered: Option<Box<CollOrdered>>,
    pub live: u32,
    /// Every entry before this position is a deleted one, so that taking the oldest entry again and again
    /// does not pass over the same ones each time.
    pub first: u32,
    pub next_seq: u64,
    /// Bumped whenever entries move to other positions (compaction, `clear`).
    pub epoch: u32,
}

impl Coll {
    pub fn new(map: bool) -> Coll {
        Coll::with(map, false)
    }

    pub fn with(map: bool, weak: bool) -> Coll {
        Coll {
            map,
            weak,
            entries: Vec::new(),
            table: Vec::new(),
            ordered: None,
            live: 0,
            first: 0,
            next_seq: 0,
            epoch: 0,
        }
    }

    /// Bytes of the entries and their index, in the cost model.
    pub fn bytes(&self) -> u64 {
        COLL_ENTRY_BYTES * self.entries.len() as u64
            + COLL_SLOT_BYTES * self.table.len() as u64
            + self.ordered.as_ref().map_or(0, |o| o.bytes)
    }

    /// Put position `i` into a table that is at most half full. False, with nothing changed, when
    /// every place in reach is taken.
    #[inline]
    pub fn place(table: &mut [u32], hash: u32, i: u32) -> bool {
        let mask = table.len() - 1;
        for probe in 0..=REACH {
            let slot = &mut table[(hash as usize).wrapping_add(probe) & mask];
            if *slot == COLL_EMPTY {
                *slot = i;
                return true;
            }
        }
        false
    }

    /// A table of `len` places for the positions `0, 1, ...` of entries with these hashes, or none when
    /// one is out of reach.
    pub fn table_for(hashes: impl Iterator<Item = u32>, len: usize) -> Option<Vec<u32>> {
        let mut table = vec![COLL_EMPTY; len];
        hashes
            .enumerate()
            .all(|(i, hash)| Coll::place(&mut table, hash, i as u32))
            .then_some(table)
    }
}

/// Where a generator is in its life.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GenPhase {
    /// Created; the body has not run.
    Start,
    /// Stopped at a `yield`.
    Suspended,
    /// Its body is running (a re-entrant `next` is a TypeError).
    Running,
    Done,
}

/// A suspended generator: the frame, as plain data, and the slice of the operand stack it
/// owned (callee, `this`, locals and temporaries). The code is an index into the code table,
/// so a snapshot of the heap holds all of it.
pub struct GenState {
    pub phase: GenPhase,
    pub code: u32,
    pub pc: u32,
    pub env: Option<Handle<Obj>>,
    pub this: Value,
    pub callee: Value,
    /// Open `try` handlers: handler pc, stack height relative to the saved slice, scope.
    pub handlers: Vec<(u32, u32, Option<Handle<Obj>>)>,
    pub stack: Vec<Value>,
    /// Present on an async generator: the requests waiting for it (`vm::async_gen`). It stays on
    /// the object while its frame is taken out to run.
    pub ag: Option<Box<AgData>>,
}

/// One `next`, `throw` or `return` call waiting on an async generator.
#[derive(Clone, Copy)]
pub struct AgReq {
    /// 0 next, 1 throw, 2 return.
    pub mode: u8,
    pub value: Value,
    /// The promise the call returned.
    pub promise: Handle<Obj>,
}

/// What an async generator keeps besides its frame.
pub struct AgData {
    pub queue: std::collections::VecDeque<AgReq>,
    /// The body is running or waiting on an `await` (the frame is `Suspended` either way).
    pub executing: bool,
    /// A `return(v)` on a finished generator is waiting for `v` to settle.
    pub awaiting_return: bool,
}

/// Bytes of an async generator's extra part, and of one queued request.
pub const AG_BYTES: u64 = 48;
pub const AGREQ_BYTES: u64 = 40;

impl GenState {
    /// The state of a generator whose body is running: its frame is on the interpreter's stacks.
    pub fn running() -> GenState {
        GenState {
            phase: GenPhase::Running,
            code: 0,
            pc: 0,
            env: None,
            this: Value::Undefined,
            callee: Value::Undefined,
            handlers: Vec::new(),
            stack: Vec::new(),
            ag: None,
        }
    }
}

/// Bytes of a generator's fixed part in the cost model.
pub const GEN_BYTES: u64 = 96;
/// Bytes of one saved `try` handler.
pub const HANDLER_BYTES: u64 = 16;

pub struct Obj {
    pub shape: Handle<Shape>,
    pub slots: Vec<Value>,
    pub proto: Option<Handle<Obj>>,
    pub extensible: bool,
    pub class: Class,
}

impl Class {
    /// A fresh array holding exactly `elems`.
    pub fn array(elems: Vec<Value>) -> Class {
        Class::Array {
            len: elems.len() as u32,
            elems,
            sparse: false,
            len_ro: false,
        }
    }

    /// Heap bytes of the payload, in the cost model.
    pub fn extra_size_of_gen(g: &GenState) -> u64 {
        GEN_BYTES
            + SLOT_BYTES * g.stack.len() as u64
            + HANDLER_BYTES * g.handlers.len() as u64
            + g.ag
                .as_ref()
                .map_or(0, |a| AG_BYTES + AGREQ_BYTES * a.queue.len() as u64)
    }

    pub fn extra_size(&self) -> u64 {
        match self {
            Class::Array { elems, .. } => SLOT_BYTES * elems.len() as u64,
            Class::Env { vars, .. } => SLOT_BYTES * vars.len() as u64,
            Class::Bound { args, .. } => SLOT_BYTES * args.len() as u64,
            Class::Generator(g) => Class::extra_size_of_gen(g),
            Class::Arguments { map, .. } => 4 * map.len() as u64,
            Class::ArrayBuffer(b) => b.data.len() as u64,
            Class::RegExp(r) => r.prog.mem_bytes(),
            Class::ReIter(_) => REITER_BYTES,
            Class::Promise(p) => REACTION_BYTES * (p.fulfill.len() + p.reject.len()) as u64,
            Class::Collection(c) => c.bytes(),
            Class::FinReg(f) => FIN_CELL_BYTES * f.cells.len() as u64,
            _ => 0,
        }
    }
}

impl Obj {
    pub fn size(&self) -> u64 {
        OBJ_BASE + SLOT_BYTES * self.slots.len() as u64 + self.class.extra_size()
    }
}

impl Value {
    pub fn is_undefined(&self) -> bool {
        matches!(self, Value::Undefined)
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, Value::Empty)
    }
}
