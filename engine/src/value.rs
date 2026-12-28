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
#[repr(u64)]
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

// The memory model. Every price is a fixed number, never `size_of`, so that all targets count the same. It
// covers what the value takes where it takes most, on a 64-bit target: its slot in an arena, and for each
// block of its own `BLOCK` bytes for the allocator, whose smallest block has 32 bytes. Tests keep the types
// within their prices (`vm::cost_tests`) and the prices close to what is held (`tests/real_memory.rs`). A
// list that doubles when it is full can hold up to twice what it counts for.

/// One slot of a string. A short text is inside it (`Chars::mem_size`), and so are the halves of a rope.
pub const STR_BASE: u64 = 40;
/// One slot of an object, of any class.
pub const OBJ_BASE: u64 = 104;
/// One slot of a `BigInt`, before its limbs.
pub const BIG_BASE: u64 = 40;
/// A property, an element or a captured variable.
pub const SLOT_BYTES: u64 = 16;
/// What a block of memory costs beside its contents.
pub const BLOCK: u64 = 16;

/// Bytes of `n` items of `each` bytes in a block that was made for them.
#[inline(always)]
pub fn exact(n: usize, each: u64) -> u64 {
    if n == 0 {
        0
    } else {
        BLOCK + (each * n as u64).max(16)
    }
}

/// Bytes of `n` items of `each` bytes in a list that grows: the first item makes room for four.
#[inline(always)]
pub fn list(n: usize, each: u64) -> u64 {
    if n == 0 {
        0
    } else {
        BLOCK + each * n.max(4) as u64
    }
}

/// What one more item adds to `list(n, each)`.
#[inline(always)]
pub fn list_step(n: usize, each: u64) -> u64 {
    match n {
        0 => BLOCK + 4 * each,
        1..=3 => 0,
        _ => each,
    }
}

/// Bytes of the reactions to a promise. A list of them starts with room for one: most promises have no more.
pub fn reactions(n: usize) -> u64 {
    if n == 1 {
        BLOCK + REACTION_BYTES
    } else {
        list(n, REACTION_BYTES)
    }
}
/// Longest string, in code units.
pub const MAX_STRING_LEN: usize = (1 << 30) - 1;
/// Concatenations shorter than this are copied; longer ones become rope nodes.
pub const ROPE_THRESHOLD: usize = 32;

/// Cost-model bytes of a `BigInt` cell: fixed constants, so the same on every target.
pub fn big_size(b: &Big) -> u64 {
    BIG_BASE + exact(b.limbs(), 4)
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
            StrRepr::Flat(c) => STR_BASE + c.mem_size(),
            StrRepr::Rope { .. } => STR_BASE,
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
    /// A `DisposableStack` or `AsyncDisposableStack`, or what a scope with a `using` has to dispose, which a
    /// script never sees (`vm::dispose`).
    Disposables(Box<Disposables>),
}

/// One thing to dispose: a method (`undefined` for the nothing of an `await using`) and the `this` it is called
/// with.
pub struct Resource {
    pub value: Value,
    pub method: Value,
    pub is_async: bool,
}

pub struct Disposables {
    /// Disposed from the end.
    pub items: Vec<Resource>,
    /// Which constructor made it, or that it is a scope's (`vm::dispose`).
    pub kind: u8,
    /// The stack is disposed, or its resources are moved to another.
    pub disposed: bool,
    /// The next scope that uses it takes it over for its own.
    pub handed: bool,
    /// The state of `DisposeResources`: something async was nothing, and something has been waited for.
    pub needs_await: bool,
    pub has_awaited: bool,
    /// What the method called last returned is to be waited for, and whether that counts for `has_awaited`.
    pub awaits: bool,
    pub counts: bool,
    /// How many calls of `use` read the method of a resource for this stack. If it is moved meanwhile, `moved_to`
    /// is the stack that gets the resource. That one counts the calls too, as it can be moved on.
    pub in_use: u32,
    pub moved_to: Option<Handle<Obj>>,
}

impl Disposables {
    pub fn new(kind: u8) -> Disposables {
        Disposables {
            items: Vec::new(),
            kind,
            disposed: false,
            handed: false,
            needs_await: false,
            has_awaited: false,
            awaits: false,
            counts: false,
            in_use: 0,
            moved_to: None,
        }
    }

    pub fn bytes(&self) -> u64 {
        DISPOSABLES_BYTES + list(self.items.len(), RESOURCE_BYTES)
    }
}

/// The box of a `Disposables`, and one resource in it.
pub const DISPOSABLES_BYTES: u64 = 64;
pub const RESOURCE_BYTES: u64 = 48;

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
    pub origin: ReOrigin,
}

/// Where a `RegExp` object is from. One word with its number, since `ReData` counts `RE_BYTES`.
#[derive(Clone, Copy, PartialEq)]
pub enum ReOrigin {
    /// A literal: the place of a code of its text, which counts the program and lives as long as the object.
    Literal(u32),
    /// `RegExp` itself. The program is the object's own.
    Own,
    /// A subclass, whose matches `RegExp.$1` and the like do not tell of. The program is the object's own.
    Subclass,
}

/// The box of a `RegExp`, of an `ArrayBuffer`, and of an iterator of `matchAll`.
pub const RE_BYTES: u64 = 32;
pub const BUF_BYTES: u64 = 48;
pub const REITER_BYTES: u64 = 48;

impl ReData {
    pub fn bytes(&self) -> u64 {
        RE_BYTES
            + if self.code().is_none() {
                self.prog.mem_bytes()
            } else {
                0
            }
    }

    pub fn code(&self) -> Option<u32> {
        match self.origin {
            ReOrigin::Literal(place) => Some(place),
            _ => None,
        }
    }
}

/// The state of an iterator made by `matchAll`.
pub struct ReIter {
    pub matcher: Value,
    pub string: Value,
    pub global: bool,
    pub unicode: bool,
    pub done: bool,
}

/// The box of a `Map` or `Set` and one entry of it. Its index has `COLL_SLOT_BYTES` a place.
pub const COLL_BASE: u64 = 96;
pub const COLL_ENTRY_BYTES: u64 = 48;
pub const COLL_SLOT_BYTES: u64 = 4;
/// The box of a `FinalizationRegistry`, one cell of it, and one object on the keep-alive list of a job.
pub const FIN_REG_BYTES: u64 = 80;
pub const FIN_CELL_BYTES: u64 = 48;
pub const KEPT_BYTES: u64 = 32;
/// The box of a promise, one reaction waiting on it, and one queued job.
pub const PROMISE_BYTES: u64 = 80;
pub const REACTION_BYTES: u64 = 64;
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

impl FinReg {
    pub fn bytes(&self) -> u64 {
        FIN_REG_BYTES + list(self.cells.len(), FIN_CELL_BYTES)
    }
}

impl PState {
    /// Bytes of the two lists, in the cost model.
    pub fn reaction_bytes(&self) -> u64 {
        reactions(self.fulfill.len()) + reactions(self.reject.len())
    }

    pub fn bytes(&self) -> u64 {
        PROMISE_BYTES + self.reaction_bytes()
    }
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
/// A key in the ordered index of a collection, and the box of that index.
pub const COLL_ORDERED_BYTES: u64 = 96;
pub const COLL_ORDERED_BASE: u64 = 48;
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
            CollKey::Big(_, limbs) => COLL_ORDERED_BYTES + exact(limbs.len(), 4),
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
        Coll::price(self.entries.len(), self.table.len())
            + self.ordered.as_ref().map_or(0, |o| COLL_ORDERED_BASE + o.bytes)
    }

    /// The places of the index that is made when one more entry than these `live` ones has to go in.
    pub fn grown_table(live: usize) -> usize {
        (4 * (live + 1)).max(8).next_power_of_two()
    }

    /// Bytes for so many entries and places in the index.
    pub fn price(entries: usize, slots: usize) -> u64 {
        COLL_BASE + list(entries, COLL_ENTRY_BYTES) + exact(slots, COLL_SLOT_BYTES)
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
/// owned (callee, `this`, locals and temporaries). The code is a place in the code table, and `callee` is a
/// function with it, which keeps it. While there is no frame here it is a number without a meaning.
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
pub const AGREQ_BYTES: u64 = 32;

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
pub const GEN_BYTES: u64 = 128;
/// Bytes of one saved `try` handler.
pub const HANDLER_BYTES: u64 = 20;

pub struct Obj {
    pub shape: Handle<Shape>,
    pub slots: Vec<Value>,
    pub proto: Option<Handle<Obj>>,
    pub extensible: bool,
    /// Which caches a change of its layout ends (`Heap::touch_layout`).
    pub watch: u8,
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
            + exact(g.stack.len(), SLOT_BYTES)
            + exact(g.handlers.len(), HANDLER_BYTES)
            + g.ag.as_ref().map_or(0, |a| AG_BYTES + list(a.queue.len(), AGREQ_BYTES))
    }

    pub fn extra_size(&self) -> u64 {
        match self {
            Class::Array { elems, .. } => list(elems.len(), SLOT_BYTES),
            Class::Env { vars, .. } => exact(vars.len(), SLOT_BYTES),
            Class::Bound { args, .. } => exact(args.len(), SLOT_BYTES),
            Class::Generator(g) => Class::extra_size_of_gen(g),
            Class::Arguments { map, .. } => exact(map.len(), 4),
            Class::ArrayBuffer(b) => BUF_BYTES + exact(b.data.len(), 1),
            Class::RegExp(r) => r.bytes(),
            Class::ReIter(_) => REITER_BYTES,
            Class::Promise(p) => p.bytes(),
            Class::Collection(c) => c.bytes(),
            Class::FinReg(f) => f.bytes(),
            Class::Disposables(d) => d.bytes(),
            _ => 0,
        }
    }
}

impl Obj {
    /// How many values the collector looks at in it.
    pub fn values(&self) -> usize {
        self.slots.len()
            + match &self.class {
                Class::Array { elems, .. } => elems.len(),
                Class::Env { vars, .. } => vars.len(),
                Class::Bound { args, .. } => args.len(),
                Class::Generator(g) => {
                    6 + g.stack.len() + g.handlers.len() + g.ag.as_ref().map_or(0, |a| 2 * a.queue.len())
                }
                Class::Promise(p) => 5 * (p.fulfill.len() + p.reject.len()),
                Class::Collection(c) => 3 * c.entries.len(),
                Class::FinReg(f) => 3 * f.cells.len(),
                Class::Disposables(d) => 2 * d.items.len(),
                _ => 0,
            }
    }

    pub fn size(&self) -> u64 {
        OBJ_BASE + list(self.slots.len(), SLOT_BYTES) + self.class.extra_size()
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
