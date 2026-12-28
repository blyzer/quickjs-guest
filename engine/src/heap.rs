//! The heap: arenas for strings, objects and shapes, the atom table, resource
//! accounting, and a precise non-moving mark and sweep collector.
//!
//! Collection happens only when the embedder calls [`Heap::collect`], at a point
//! where it can name every root. That is the whole safety contract: anything not
//! reachable from the roots passed in, the persistent roots, or the realm's base
//! shape is freed.

use crate::arena::{move_to_room, Arena, Handle};
use crate::atom::{Atom, AtomTable, ATOM_BASE};
use crate::bigint::Big;
use crate::budget::{grow_list, Budget, Trap};
use crate::chars::{Chars, DetMap, Fnv};
use crate::shape::{
    index_keys, key_of, PropFlags, Shape, Transition, INDEX_THRESHOLD, SHAPE_BASE, SHAPE_INDEX_ENTRY, SHAPE_KEY,
    SHAPE_TRANSITION,
};
use crate::value::{
    big_size, list, list_step, AgData, AgReq, Class, Coll, GenPhase, GenState, Obj, Str, StrRepr, Value, AGREQ_BYTES,
    AG_BYTES, BIG_BASE, BLOCK, COLL_ENTRY_BYTES, COLL_SLOT_BYTES, FIN_CELL_BYTES, HANDLER_BYTES, MAX_STRING_LEN,
    OBJ_BASE, REACTION_BYTES, RESOURCE_BYTES, ROPE_THRESHOLD, SLOT_BYTES, STR_BASE,
};
use crate::vm::props::MAX_DENSE_LEN;
use crate::vm::units::{Parts, Unit, Units, UNIT_BASE};
use std::cell::Cell;
use std::hash::Hasher;

/// The least that has to be taken since the last collection for one that is the last chance (`Heap::has_taken_since`).
const LEAST_TAKEN: u64 = 512;

/// A shape with this many keys moves to a private "dictionary" shape that is
/// edited in place, so building a large object is linear, not quadratic.
pub const DICT_THRESHOLD: usize = 64;
/// Garbage that a collection for want of room has to be worth, unless there is no other way.
const GC_LEAST_GAIN: u64 = 2048;
/// The collector does not run before this much was allocated since it last ran, as long as the limit is far.
pub const GC_LEAST_GAP: u64 = 1024 * 1024;
/// Fuel of an unpaid collection for each slot of the arenas, which it visits, used or not.
const GC_SLOT_FUEL: u64 = 1;
/// Values that it marks for one fuel.
const GC_VALUES_PER_FUEL: u64 = 8;
/// Roots that any collection marks for free. A deep stack or a long list of names that native code keeps
/// has more of them, which are walked again each time.
const GC_FREE_ROOTS: u64 = 4096;
/// Roots beyond those that it marks for one fuel. Most were marked already, or need no mark.
const GC_ROOTS_PER_FUEL: u64 = 16;
/// Live entries of a weak collection that find their places again for one fuel, as dead ones went.
const GC_MOVED_PER_FUEL: u64 = 2;
/// Free slots, beyond those the allocations have paid for, that it visits for one fuel.
const GC_FREE_SLOTS_PER_FUEL: u64 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RootId(u32);

#[derive(Clone, Debug, Default)]
pub struct GcStats {
    pub collections: u32,
    pub freed_strings: u64,
    pub freed_bigints: u64,
    pub freed_objects: u64,
    pub freed_shapes: u64,
    pub freed_atoms: u64,
    pub freed_units: u64,
    pub freed_bytes: u64,
    /// Keys looked at or moved to delete a key or to make room for one, which no fuel is charged
    /// for: in proportion to the calls, whatever the size of the object. For tests.
    pub keys_moved: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetResult {
    Done,
    ReadOnly,
    NotExtensible,
}

/// Something marked whose references were not followed yet. Each value is marked before it gets on the list
/// of these, so the list is never longer than the number of values, however often they are referred to. What
/// refers to nothing else, or only to names, does not get on it.
enum Edge {
    Rope(Handle<Str>),
    Obj(Handle<Obj>),
    Unit(Handle<Unit>),
}

/// Rounds of the ephemeron pass that look at every entry, before `Waiting` is made.
const PLAIN_ROUNDS: u32 = 3;

/// Weak maps and sets met by the marking so far: their entries are not edges (see the ephemeron pass). The
/// same for the weak references and finalization registries, whose targets are not edges.
#[derive(Default)]
struct WeakMet {
    colls: Vec<Handle<Obj>>,
    refs: Vec<Handle<Obj>>,
    regs: Vec<Handle<Obj>>,
}

/// The values of weak entries whose key was not reached yet, by the slot of the key: what an object that is
/// reached late keeps alive, without a look at all the other entries.
#[derive(Default)]
struct Waiting {
    /// The last value of a key in `values`.
    last: DetMap<u32, u32>,
    /// Each with the value before it of the same key.
    values: Vec<(Value, Option<u32>)>,
}

impl Waiting {
    fn add(&mut self, key: Handle<Obj>, v: Value) {
        let before = self.last.insert(key.index(), self.values.len() as u32);
        self.values.push((v, before));
    }
}

/// The own keys of an object, each with whether it is enumerable. `Heap::list_keys` makes it.
pub struct OwnKeys {
    /// The array indices, ascending.
    pub indices: Vec<(u32, Atom, bool)>,
    /// The other names in the order they were added, then the symbols.
    pub named: Vec<(Atom, bool)>,
}

/// Keys that a call lists for the price of the call.
const FREE_KEYS: u64 = 16;

/// Fuel of listing `n` keys, beyond the call: one for four keys. What the caller makes of each key
/// has its own price.
pub(crate) fn list_fuel(n: usize) -> u64 {
    (n as u64).saturating_sub(FREE_KEYS) / 4
}

/// Give storage back once a list uses less than half of it. Storage is counted by the length
/// of the list, so what an emptied one held on to would escape the memory limit. Room for half as many
/// items again is left, so adding and removing in turn moves a constant number of items a call. Storage of
/// a few bytes stays: a list that is emptied and filled again and again would ask for it each time.
#[inline]
pub(crate) fn shrink_spare<T>(list: &mut Vec<T>) {
    const FEW: usize = 64;
    // Rare, and out of the way of the callers, which are hot.
    #[cold]
    #[inline(never)]
    fn shrink<T>(list: &mut Vec<T>) {
        move_to_room(list, list.len() + list.len() / 2);
    }
    if list.capacity() * std::mem::size_of::<T>() > FEW && list.len() < list.capacity() / 2 {
        shrink(list);
    }
}

/// `Obj::watch`: the object holds global names, or was found on a prototype chain.
const WATCH_GLOBAL: u8 = 1;
const WATCH_CHAIN: u8 = 2;

/// Places of `Heap::added`: 5 KB in all, which do not count as memory.
const ADDED: usize = 256;

/// The transition `key`, with `PropFlags::DEFAULT`, of the shape `from` leads to `to`.
#[derive(Clone, Copy)]
struct Added {
    from: Handle<Shape>,
    key: Atom,
    to: Handle<Shape>,
}

impl Added {
    const NONE: Added = Added {
        from: Handle::NONE,
        key: Atom::NONE,
        to: Handle::NONE,
    };

    #[inline(always)]
    fn place(from: Handle<Shape>, key: Atom) -> usize {
        (from.index().wrapping_mul(31) ^ key.id()) as usize % ADDED
    }
}

/// The getter and setter of an accessor property.
pub type AccessorPair = (Option<Handle<Obj>>, Option<Handle<Obj>>);

/// The most places of `Heap::global_cache`: programs with more names are rare, and the others are found without it.
pub(crate) const GLOBAL_SLOTS: usize = 1 << 15;

/// What `Heap::global_cache` knows of the global that an atom names: a copy of its value, and where the value itself is.
/// It holds while `epoch` is `Heap::layout_epoch`: a key that is added, deleted or gets other flags changes that, and
/// every other write to a slot of the two objects writes the copy as well (`Heap::note_global`).
#[derive(Clone, Copy)]
pub(crate) struct GlobalSlot {
    value: Value,
    epoch: u32,
    /// The slot times four, and `GLOBAL_LEXICAL` and `GLOBAL_WRITABLE`.
    place: u32,
}

/// The binding is in the global lexical table.
const GLOBAL_LEXICAL: u32 = 1;
const GLOBAL_WRITABLE: u32 = 2;

pub struct Heap {
    pub budget: Budget,
    strs: Arena<Str>,
    bigs: Arena<Big>,
    objs: Arena<Obj>,
    shapes: Arena<Shape>,
    pub atoms: AtomTable,
    /// The compiled code.
    pub units: Units,
    /// Bumped whenever the property layout (keys, order or flags) of a watched
    /// object changes, so a cache of slot positions can tell it is stale.
    layout_epoch: u32,
    /// The same for the objects that property caches found on a prototype chain (`watch_chain`), and for the
    /// chain itself. It stops at the last number, with which nothing is cached.
    pub chain_epoch: u32,
    /// Shapes that a plain property was lately added to, and what they became (`next_shape`).
    added: Box<[Added; ADDED]>,
    /// The shapes of a new function without a `prototype` and with one, and of that object, if they are known
    /// (`new_function`). Forgotten by every collection.
    fn_shapes: [Handle<Shape>; 3],
    /// The globals that were used last, by the number of their atom.
    global_cache: Vec<GlobalSlot>,
    /// The global object took a shape that other objects had before it, so a cached write may not know that the
    /// shape is the global object's: no global has a copy any more.
    no_copies: bool,
    watched: [Handle<Obj>; 2],
    roots: Vec<Option<Value>>,
    free_roots: Vec<u32>,
    empty_shape: Handle<Shape>,
    pub stats: GcStats,
    /// Bytes in use when the last collection ended.
    live: u64,
    /// Bytes to allocate until the next collection has paid for itself (`price_of_collection`).
    price: u64,
    /// The next collection comes before it has paid for itself.
    due_early: bool,
    /// The last collection was asked for because of too little room, and there still is not twice as much (`is_short`).
    short: bool,
    /// Since `will_take_frame`: the bytes of the frames that were given back and are not saved again yet.
    frames_out: Option<u64>,
    /// Collect at every point where a collection may run (`stress_gc`).
    stress: bool,
    /// The last string used as a property key and its atom: forgotten by every collection, which
    /// is the only thing that frees either.
    last_key: Option<(Handle<Str>, Atom)>,
    /// Registries a collection found a dead cell in (see `take_dead_registries`).
    dead_registries: Vec<Handle<Obj>>,
    /// A list of the running collection could not grow.
    lost: Cell<bool>,
}

/// Calls what it is given with every root.
pub(crate) type EachRoot<'a> = &'a dyn Fn(&mut dyn FnMut(&Value));

/// The index that `n` names, if it is below `len`. Adding 2^52 leaves an integer from 0 to 2^52 in the low bits, and
/// anything else is not below `len` or not the same number when it is taken off again.
#[inline(always)]
fn index_below(n: f64, len: usize) -> Option<usize> {
    const TWO_52: f64 = 4_503_599_627_370_496.0;
    let sum = n + TWO_52;
    let i = sum.to_bits() ^ TWO_52.to_bits();
    if i < len as u64 && sum - TWO_52 == n {
        Some(i as usize)
    } else {
        None
    }
}

impl Heap {
    pub fn new(mut budget: Budget) -> Heap {
        let mut shapes = Arena::new();
        let base = Shape::empty();
        budget.force_reserve(base.size());
        let empty_shape = shapes.alloc(base, || 0).expect("room for a first shape");
        budget.set_soft_limit(GC_LEAST_GAP.min(budget.mem_limit() / 2));
        Heap {
            budget,
            strs: Arena::new(),
            bigs: Arena::new(),
            objs: Arena::new(),
            shapes,
            atoms: AtomTable::new(),
            units: Units::default(),
            layout_epoch: 1,
            chain_epoch: 1,
            added: Box::new([Added::NONE; ADDED]),
            fn_shapes: [Handle::NONE; 3],
            global_cache: Vec::new(),
            no_copies: false,
            watched: [Handle::NONE; 2],
            roots: Vec::new(),
            free_roots: Vec::new(),
            empty_shape,
            stats: GcStats::default(),
            live: 0,
            price: 0,
            due_early: false,
            short: false,
            frames_out: None,
            stress: false,
            last_key: None,
            dead_registries: Vec::new(),
            lost: Cell::new(false),
        }
    }

    /// Track layout changes of these two objects (the global object and the
    /// global lexical table) in `layout_epoch`.
    pub fn watch_layout(&mut self, a: Handle<Obj>, b: Handle<Obj>) {
        for h in [a, b] {
            self.obj_mut(h).watch |= WATCH_GLOBAL;
        }
        self.watched = [a, b];
        self.touch_layout(a);
    }

    /// Track changes of the layout and the prototype of `h` in `chain_epoch`.
    pub(crate) fn watch_chain(&mut self, h: Handle<Obj>) {
        self.obj_mut(h).watch |= WATCH_CHAIN;
    }

    #[inline]
    fn touch_layout(&mut self, h: Handle<Obj>) {
        let watch = self.obj(h).watch;
        if watch != 0 {
            self.layout_changed(watch);
        }
    }

    /// The value of the global `a`, if the cache knows it.
    #[inline(always)]
    pub(crate) fn cached_global(&self, a: Atom) -> Option<&Value> {
        match self.global_cache.get(a.id() as usize) {
            Some(e) if e.epoch == self.layout_epoch => Some(&e.value),
            _ => None,
        }
    }

    /// Write the global `a`. False when the cache does not know it, or knows that it is read-only.
    #[inline(always)]
    pub(crate) fn set_cached_global(&mut self, a: Atom, v: Value) -> bool {
        match self.global_cache.get_mut(a.id() as usize) {
            Some(e) if e.epoch == self.layout_epoch && e.place & GLOBAL_WRITABLE != 0 => {
                let h = self.watched[(e.place & GLOBAL_LEXICAL) as usize];
                self.objs.get_mut(h).expect("live").slots[(e.place >> 2) as usize] = v;
                e.value = v;
                true
            }
            _ => false,
        }
    }

    /// `cached_global(a)` when it is a number that can be written.
    #[inline(always)]
    pub(crate) fn cached_number(&self, a: Atom) -> Option<f64> {
        match self.global_cache.get(a.id() as usize) {
            Some(e) if e.epoch == self.layout_epoch && e.place & GLOBAL_WRITABLE != 0 => match e.value {
                Value::Number(n) => Some(n),
                _ => None,
            },
            _ => None,
        }
    }

    /// Remember the global `a`: the data property at `idx` of a watched object, and not in its temporal dead zone.
    pub(crate) fn remember_global(&mut self, a: Atom, lexical: bool, idx: usize, writable: bool) {
        let i = a.id() as usize;
        // The cache does not count as memory: how far it reaches depends on the free places in the table of names, and
        // so on the limit. It has 24 bytes for a place of the table, 768 KB at most.
        if i >= GLOBAL_SLOTS || self.no_copies || idx > (u32::MAX >> 2) as usize {
            return;
        }
        if i >= self.global_cache.len() {
            if i >= self.global_cache.capacity() {
                let places = (2 * i).clamp(i + 1, GLOBAL_SLOTS);
                let more = places - self.global_cache.len();
                let bytes = places * size_of::<GlobalSlot>();
                // It works without the cache as well.
                if !self.budget.is_real(bytes as u64) || self.global_cache.try_reserve_exact(more).is_err() {
                    return;
                }
            }
            let none = GlobalSlot {
                value: Value::Empty,
                epoch: 0,
                place: 0,
            };
            self.global_cache.resize(i + 1, none);
        }
        let h = self.watched[lexical as usize];
        let place =
            (idx as u32) << 2 | if lexical { GLOBAL_LEXICAL } else { 0 } | if writable { GLOBAL_WRITABLE } else { 0 };
        self.global_cache[i] = GlobalSlot {
            value: self.slot(h, idx),
            epoch: self.layout_epoch,
            place,
        };
    }

    /// `v` was written over the property `a` of `h`: when that is a global, the cache may have a copy.
    #[inline]
    fn note_global(&mut self, h: Handle<Obj>, a: Atom, v: Value) {
        if h == self.watched[0] || h == self.watched[1] {
            if let Some(e) = self.global_cache.get_mut(a.id() as usize) {
                if self.watched[(e.place & GLOBAL_LEXICAL) as usize] == h {
                    e.value = v;
                }
            }
        }
    }

    #[cold]
    #[inline(never)]
    fn layout_changed(&mut self, watch: u8) {
        if watch & WATCH_GLOBAL != 0 {
            self.layout_epoch = self.layout_epoch.checked_add(1).unwrap_or_else(|| {
                self.global_cache.clear();
                1
            });
        }
        self.chain_epoch = self.chain_epoch.saturating_add(u32::from(watch & WATCH_CHAIN != 0));
    }

    pub(crate) fn alloc_charge(&mut self, bytes: u64) -> Result<(), Trap> {
        self.budget.charge(Budget::alloc_fuel(bytes))?;
        self.budget.reserve(bytes)
    }

    /// `made` cost `bytes`, which are given back when there was no memory for it.
    #[inline(always)]
    fn paid<T>(&mut self, made: Result<Handle<T>, Trap>, bytes: u64) -> Result<Handle<T>, Trap> {
        #[cold]
        #[inline(never)]
        fn give_back(budget: &mut Budget, bytes: u64) {
            budget.release(bytes);
        }
        if made.is_err() {
            give_back(&mut self.budget, bytes);
        }
        made
    }

    // ---- roots ---------------------------------------------------------

    pub fn add_root(&mut self, v: Value) -> RootId {
        if let Some(i) = self.free_roots.pop() {
            self.roots[i as usize] = Some(v);
            RootId(i)
        } else {
            self.roots.push(Some(v));
            RootId((self.roots.len() - 1) as u32)
        }
    }

    pub fn set_root(&mut self, id: RootId, v: Value) {
        self.roots[id.0 as usize] = Some(v);
    }

    pub fn root(&self, id: RootId) -> Value {
        self.roots[id.0 as usize].unwrap_or(Value::Undefined)
    }

    pub fn remove_root(&mut self, id: RootId) {
        self.roots[id.0 as usize] = None;
        self.free_roots.push(id.0);
    }

    // ---- strings -------------------------------------------------------

    pub fn new_str(&mut self, chars: Chars) -> Result<Handle<Str>, Trap> {
        if chars.len() > MAX_STRING_LEN {
            return Err(Trap::StringTooLong);
        }
        let size = STR_BASE + chars.mem_size();
        self.alloc_charge(size)?;
        let len = chars.len() as u32;
        let v = Str {
            len,
            repr: StrRepr::Flat(chars),
        };
        let h = self.strs.alloc(v, || self.budget.room() / STR_BASE);
        self.paid(h, size)
    }

    pub fn new_str_from(&mut self, s: &str) -> Result<Handle<Str>, Trap> {
        self.new_str(Chars::from_text(s))
    }

    /// A new `BigInt` cell. The caller has checked the size against `bigint::MAX_BITS`.
    pub fn new_big(&mut self, mut b: Big) -> Result<Handle<Big>, Trap> {
        let size = big_size(&b);
        self.alloc_charge(size)?;
        // The difference of two long numbers can be a short one in a long buffer.
        b.shrink();
        let h = self.bigs.alloc(b, || self.budget.room() / BIG_BASE);
        self.paid(h, size)
    }

    pub fn big(&self, h: Handle<Big>) -> &Big {
        self.bigs.get(h).expect("live bigint handle")
    }

    pub fn str_len(&self, h: Handle<Str>) -> u32 {
        self.strs
            .get(h)
            .unwrap_or_else(|| panic!("stale string handle {h:?}"))
            .len
    }

    /// The flat contents of `h`, flattening a rope in place the first time.
    pub fn flat(&mut self, h: Handle<Str>) -> Result<Chars, Trap> {
        Ok(self.flat_ref(h)?.clone())
    }

    /// `flat` without the copy: the contents where they are.
    #[inline]
    pub fn flat_ref(&mut self, h: Handle<Str>) -> Result<&Chars, Trap> {
        match self.strs.get(h) {
            Some(Str {
                repr: StrRepr::Flat(_), ..
            }) => {}
            Some(_) => self.flatten(h)?,
            None => panic!("stale string handle {h:?}"),
        }
        Ok(self.flat_chars(h).expect("just flattened"))
    }

    /// The contents of a string that is already flat; `None` for a rope.
    #[inline]
    pub fn flat_chars(&self, h: Handle<Str>) -> Option<&Chars> {
        match self.strs.get(h) {
            Some(Str {
                repr: StrRepr::Flat(c), ..
            }) => Some(c),
            _ => None,
        }
    }

    #[inline(never)]
    fn flatten(&mut self, h: Handle<Str>) -> Result<(), Trap> {
        let total = self.strs.get(h).map_or(0, |s| s.len as usize);
        self.budget.charge(Budget::copy_fuel(total as u64))?;
        // A rope of a few nodes can stand for a gigabyte, so its text has to fit before it is made.
        self.budget.check_fits(32 + total as u64)?;
        let flat = match self.gather_leaves::<false>(h, total)? {
            Some(c) => c,
            None => {
                self.budget.check_fits(32 + 2 * total as u64)?;
                self.gather_leaves::<true>(h, total)?
                    .expect("a wide copy takes any leaf")
            }
        };
        self.budget.reserve(flat.mem_size())?;
        if let Some(s) = self.strs.get_mut(h) {
            s.repr = StrRepr::Flat(flat);
        }
        Ok(())
    }

    /// The text of a rope, last leaf first and without recursion; `None` when it is not `WIDE`
    /// and a leaf is. The caller has paid for the copy, which pays for finding a leaf in every sixteen
    /// units; beyond that, `LEAVES_PER_FUEL` leaves cost one.
    fn gather_leaves<const WIDE: bool>(&mut self, h: Handle<Str>, total: usize) -> Result<Option<Chars>, Trap> {
        /// Pay for the next leaves. Out of line, so that the walk stays small.
        #[cold]
        #[inline(never)]
        fn pay(budget: &mut Budget, paid: &mut u64, trap: &mut Option<Trap>) -> bool {
            *paid = LEAVES_PER_FUEL;
            *trap = budget.charge_one().err();
            trap.is_none()
        }
        const LEAVES_PER_FUEL: u64 = 4;
        let (strs, budget) = (&self.strs, &mut self.budget);
        let mut paid = Budget::copy_fuel(total as u64);
        let mut trap = None;
        // Most ropes were built by appending, so taking the right side first keeps this short.
        let mut stack = vec![h];
        let next = || {
            let mut n = stack.pop()?;
            if paid == 0 && !pay(budget, &mut paid, &mut trap) {
                return None;
            }
            paid -= 1;
            loop {
                match &strs.get(n).expect("live rope child").repr {
                    StrRepr::Flat(c) => return Some(c.view()),
                    StrRepr::Rope { left, right } => {
                        stack.push(*left);
                        n = *right;
                    }
                }
            }
        };
        let text = Chars::join_back(next, total, WIDE);
        trap.map_or(Ok(text), Err)
    }

    pub fn concat(&mut self, a: Handle<Str>, b: Handle<Str>) -> Result<Handle<Str>, Trap> {
        let la = self.str_len(a) as usize;
        let lb = self.str_len(b) as usize;
        let total = la + lb;
        if total > MAX_STRING_LEN {
            return Err(Trap::StringTooLong);
        }
        if la == 0 {
            return Ok(b);
        }
        if lb == 0 {
            return Ok(a);
        }
        if total < ROPE_THRESHOLD {
            // A result this short always has flat parents.
            self.budget.charge(Budget::copy_fuel(total as u64))?;
            let (Some(ca), Some(cb)) = (self.flat_chars(a), self.flat_chars(b)) else {
                unreachable!("a rope is never this short")
            };
            let c = Chars::concat(ca, cb);
            return self.new_str(c);
        }
        self.alloc_charge(STR_BASE)?;
        let v = Str {
            len: total as u32,
            repr: StrRepr::Rope { left: a, right: b },
        };
        let h = self.strs.alloc(v, || self.budget.room() / STR_BASE);
        self.paid(h, STR_BASE)
    }

    /// `str_eq` of two strings that are both flat.
    #[inline]
    pub(crate) fn str_eq_flat(&mut self, a: Handle<Str>, b: Handle<Str>) -> Option<Result<bool, Trap>> {
        let (x, y) = (self.flat_chars(a)?, self.flat_chars(b)?);
        if a == b {
            return Some(Ok(true));
        }
        let n = x.len();
        if n != y.len() {
            return Some(Ok(false));
        }
        let same = x == y;
        Some(self.budget.charge(Budget::copy_fuel(n as u64)).map(|()| same))
    }

    pub fn str_eq(&mut self, a: Handle<Str>, b: Handle<Str>) -> Result<bool, Trap> {
        if a == b {
            return Ok(true);
        }
        if self.str_len(a) != self.str_len(b) {
            return Ok(false);
        }
        self.flat_ref(a)?;
        let n = self.flat_ref(b)?.len();
        self.budget.charge(Budget::copy_fuel(n as u64))?;
        Ok(self.flat_chars(a) == self.flat_chars(b))
    }

    pub fn str_cmp(&mut self, a: Handle<Str>, b: Handle<Str>) -> Result<std::cmp::Ordering, Trap> {
        let n = self.flat_ref(a)?.len();
        let n = n.min(self.flat_ref(b)?.len());
        self.budget.charge(Budget::copy_fuel(n as u64))?;
        let (Some(ca), Some(cb)) = (self.flat_chars(a), self.flat_chars(b)) else {
            unreachable!("both are flat now")
        };
        Ok(ca.cmp_units(cb))
    }

    pub fn to_rust_string(&mut self, h: Handle<Str>) -> Result<String, Trap> {
        Ok(self.flat(h)?.to_rust_string())
    }

    // ---- atoms ---------------------------------------------------------

    pub fn intern_chars(&mut self, c: &Chars) -> Result<Atom, Trap> {
        self.budget.charge(1 + Budget::copy_fuel(c.len() as u64))?;
        self.atoms.intern(c, false, &mut self.budget)
    }

    pub fn intern(&mut self, s: &str) -> Result<Atom, Trap> {
        self.intern_chars(&Chars::from_text(s))
    }

    /// An atom that survives every collection (names the realm itself uses).
    pub fn intern_permanent(&mut self, s: &str) -> Result<Atom, Trap> {
        let c = Chars::from_text(s);
        self.budget.charge(1 + Budget::copy_fuel(c.len() as u64))?;
        self.atoms.intern(&c, true, &mut self.budget)
    }

    /// `atom_of_str` for a text that takes little memory: `None`, and nothing done, for a rope and a long one.
    #[inline]
    pub(crate) fn atom_of_small(&mut self, h: Handle<Str>) -> Result<Option<Atom>, Trap> {
        const LONG: usize = 256;
        if !matches!(self.last_key, Some((s, _)) if s == h) && !self.flat_chars(h).is_some_and(|c| c.len() < LONG) {
            return Ok(None);
        }
        self.atom_of_str(h).map(Some)
    }

    pub fn atom_of_str(&mut self, h: Handle<Str>) -> Result<Atom, Trap> {
        // The same string is often a key several times in a row (`if (k in o) o[k] = o[k] + 1`).
        if let Some((s, a)) = self.last_key {
            if s == h {
                let n = self.str_len(h);
                self.budget.charge(1 + Budget::copy_fuel(n as u64))?;
                return Ok(a);
            }
        }
        let n = self.flat_ref(h)?.len();
        self.budget.charge(1 + Budget::copy_fuel(n as u64))?;
        // Not through `flat_chars`, so the text can be read while the table changes.
        let Some(Str {
            repr: StrRepr::Flat(c), ..
        }) = self.strs.get(h)
        else {
            unreachable!("just flattened")
        };
        let a = self.atoms.intern(c, false, &mut self.budget)?;
        self.last_key = Some((h, a));
        Ok(a)
    }

    pub fn atom_chars(&self, a: Atom) -> &Chars {
        self.atoms.chars(a)
    }

    /// A new unique symbol.
    pub fn new_symbol(&mut self, description: Option<&Chars>, permanent: bool) -> Result<Atom, Trap> {
        self.budget.charge(1)?;
        self.atoms.new_symbol(description, permanent, &mut self.budget)
    }

    /// A fresh private name (`#x`): a symbol that own-key listing never shows.
    pub fn new_private(&mut self, description: &Chars) -> Result<Atom, Trap> {
        self.budget.charge(1)?;
        self.atoms.new_private(description, &mut self.budget)
    }

    /// A symbol's description for messages (empty when it has none), cut like `Chars::excerpt`.
    pub fn symbol_description_text(&self, a: Atom) -> String {
        self.atoms.symbol_description(a).map(Chars::excerpt).unwrap_or_default()
    }

    /// The text of `h` for a message, cut like `Chars::excerpt`. A rope stays one: its first leaves are enough.
    /// Finding them is paid for, and when that is too much for the fuel, making the error stops the run.
    pub fn str_excerpt(&mut self, h: Handle<Str>) -> String {
        let mut start = Chars::empty();
        let (mut stack, mut steps) = (vec![h], 0u64);
        while let Some(mut n) = stack.pop() {
            while let Some(StrRepr::Rope { left, right }) = self.strs.get(n).map(|s| &s.repr) {
                stack.push(*right);
                n = *left;
                steps += 1;
            }
            if let Some(c) = self.flat_chars(n) {
                start = Chars::concat(&start, &c.slice(0, c.len().min(crate::chars::EXCERPT + 1)));
            }
            if start.len() > crate::chars::EXCERPT {
                break;
            }
        }
        let _ = self.budget.charge(steps / 2);
        start.excerpt()
    }

    // ---- objects -------------------------------------------------------

    pub fn new_object(&mut self, proto: Option<Handle<Obj>>) -> Result<Handle<Obj>, Trap> {
        self.new_object_of(proto, Class::Ordinary)
    }

    /// A new object with a class payload. The payload's own bytes are charged too.
    pub fn new_object_of(&mut self, proto: Option<Handle<Obj>>, class: Class) -> Result<Handle<Obj>, Trap> {
        let size = OBJ_BASE + class.extra_size();
        self.alloc_charge(size)?;
        let v = Obj {
            shape: self.empty_shape,
            slots: Vec::new(),
            proto,
            extensible: true,
            watch: 0,
            class,
        };
        let h = self.objs.alloc(v, || self.budget.room() / OBJ_BASE);
        self.paid(h, size)
    }

    /// What `Vm::closure_of` makes of a function that is no generator, in one step: the function, its name and, for a
    /// constructor (`protos.1`), its `prototype`. `None`, and nothing done, if a shape is not known or a limit is near.
    #[inline]
    pub(crate) fn new_function(
        &mut self,
        protos: (Handle<Obj>, Option<Handle<Obj>>),
        class: Class,
        length: Value,
        name: Chars,
    ) -> Option<Handle<Obj>> {
        let [method, function, prototype] = self.fn_shapes;
        let shape = if protos.1.is_some() { function } else { method };
        if shape == Handle::NONE {
            return None;
        }
        // An object, its first property and one more, and the name.
        const OBJECT: u64 = OBJ_BASE + BLOCK + 4 * SLOT_BYTES;
        let name_bytes = STR_BASE + name.mem_size();
        let mut fuel = Budget::alloc_fuel(OBJ_BASE) + 2 + Budget::alloc_fuel(name_bytes);
        let mut bytes = OBJECT + name_bytes;
        if protos.1.is_some() {
            fuel += Budget::alloc_fuel(OBJ_BASE) + 2;
            bytes += OBJECT;
        }
        // Places for all of it first: nothing is to fail half way.
        let two = usize::from(protos.1.is_some()) + 1;
        let (more_objs, more_strs) = (|| self.budget.room() / OBJ_BASE, || self.budget.room() / STR_BASE);
        if self.objs.make_places(two, more_objs).is_err() || self.strs.make_places(1, more_strs).is_err() {
            return None;
        }
        if !self.budget.take(fuel, bytes) {
            return None;
        }
        let object = |shape, proto, class| Obj {
            shape,
            slots: Vec::with_capacity(4),
            proto: Some(proto),
            extensible: true,
            watch: 0,
            class,
        };
        let f = object(shape, protos.0, class);
        let f = self.objs.alloc(f, || 0).ok()?;
        let name = Str {
            len: name.len() as u32,
            repr: StrRepr::Flat(name),
        };
        let name = self.strs.alloc(name, || 0).ok()?;
        self.obj_mut(f).slots.extend_from_slice(&[length, Value::String(name)]);
        if let Some(parent) = protos.1 {
            let mut p = object(prototype, parent, Class::Ordinary);
            p.slots.push(Value::Object(f));
            let p = self.objs.alloc(p, || 0).ok()?;
            self.obj_mut(f).slots.push(Value::Object(p));
        }
        Some(f)
    }

    /// Remember the shapes of `f`, which `Vm::closure_of` has just made for a function that is no generator.
    #[cold]
    #[inline(never)]
    pub(crate) fn remember_function(&mut self, f: Handle<Obj>, prototype: Atom) {
        let shape = self.obj(f).shape;
        match self.get_own(f, prototype) {
            Some((Value::Object(p), _)) => {
                self.fn_shapes[1] = shape;
                self.fn_shapes[2] = self.obj(p).shape;
            }
            _ => self.fn_shapes[0] = shape,
        }
    }

    #[inline]
    pub(crate) fn obj(&self, h: Handle<Obj>) -> &Obj {
        self.objs.get(h).unwrap_or_else(|| panic!("stale object handle {h:?}"))
    }

    /// The class payload, for an in-place update that keeps its accounted size
    /// (an iterator's position, say).
    pub fn class_mut(&mut self, h: Handle<Obj>) -> &mut Class {
        &mut self.obj_mut(h).class
    }

    pub fn class(&self, h: Handle<Obj>) -> &Class {
        &self.obj(h).class
    }

    fn obj_mut(&mut self, h: Handle<Obj>) -> &mut Obj {
        self.objs
            .get_mut(h)
            .unwrap_or_else(|| panic!("stale object handle {h:?}"))
    }

    /// Change an object's class to one that counts for as many bytes.
    pub fn set_class(&mut self, h: Handle<Obj>, class: Class) {
        let o = self.obj_mut(h);
        assert_eq!(
            o.class.extra_size(),
            class.extra_size(),
            "set_class must not change the object's size"
        );
        o.class = class;
    }

    /// `set_class` to one that holds at least as much, which is charged.
    pub fn set_class_charged(&mut self, h: Handle<Obj>, class: Class) -> Result<(), Trap> {
        let (old, new) = (self.obj(h).class.extra_size(), class.extra_size());
        self.alloc_charge(new - old)?;
        self.obj_mut(h).class = class;
        Ok(())
    }

    /// How many values and open handlers a suspended generator has saved.
    #[inline]
    pub fn gen_saved(&self, h: Handle<Obj>) -> (usize, usize) {
        match &self.obj(h).class {
            Class::Generator(b) => (b.stack.len(), b.handlers.len()),
            _ => panic!("a generator"),
        }
    }

    /// Take a generator's saved state to run it, leaving a `Running` placeholder and giving the
    /// payload's bytes back to the budget.
    pub fn gen_take(&mut self, h: Handle<Obj>) -> GenState {
        let o = self.obj_mut(h);
        let Class::Generator(b) = &mut o.class else {
            panic!("a generator")
        };
        let old = Class::extra_size_of_gen(b);
        let mut st = std::mem::replace(&mut **b, GenState::running());
        // An async generator's request queue stays on the object while its body runs.
        b.ag = st.ag.take();
        let new = Class::extra_size_of_gen(b);
        self.budget.release(old - new);
        if let Some(out) = &mut self.frames_out {
            *out += old - new;
            let limit = self.budget.soft_limit().saturating_sub(old - new);
            self.budget.set_soft_limit(limit);
        }
        st
    }

    /// Store a generator's state, charging for the payload it now holds.
    pub fn gen_put(&mut self, h: Handle<Obj>, mut st: GenState) -> Result<(), Trap> {
        let (old, kept) = match &self.obj(h).class {
            Class::Generator(b) => (
                Class::extra_size_of_gen(b),
                b.ag.as_ref().map_or(0, |a| AG_BYTES + list(a.queue.len(), AGREQ_BYTES)),
            ),
            _ => panic!("a generator"),
        };
        let new = Class::extra_size_of_gen(&st) + kept;
        if new > old {
            self.budget.charge(Budget::copy_fuel(st.stack.len() as u64))?;
            self.alloc_charge(new - old)?;
            if let Some(out) = &mut self.frames_out {
                let back = (new - old).min(*out);
                *out -= back;
                self.budget.set_soft_limit(self.budget.soft_limit() + back);
            }
        }
        let Class::Generator(b) = &mut self.obj_mut(h).class else {
            panic!("a generator")
        };
        st.ag = b.ag.take();
        **b = st;
        if new < old {
            self.budget.release(old - new);
        }
        Ok(())
    }

    /// Mark an object as an async generator and give it its (empty) request queue.
    pub fn ag_init(&mut self, h: Handle<Obj>) -> Result<(), Trap> {
        self.alloc_charge(AG_BYTES)?;
        let Class::Generator(b) = &mut self.obj_mut(h).class else {
            panic!("a generator")
        };
        b.ag = Some(Box::new(AgData {
            queue: std::collections::VecDeque::new(),
            executing: false,
            awaiting_return: false,
        }));
        Ok(())
    }

    pub fn ag(&self, h: Handle<Obj>) -> Option<&AgData> {
        match &self.obj(h).class {
            Class::Generator(b) => b.ag.as_deref(),
            _ => None,
        }
    }

    pub fn ag_mut(&mut self, h: Handle<Obj>) -> Option<&mut AgData> {
        match &mut self.obj_mut(h).class {
            Class::Generator(b) => b.ag.as_deref_mut(),
            _ => None,
        }
    }

    /// Queue a request, charging for it.
    pub fn ag_enqueue(&mut self, h: Handle<Obj>, r: AgReq) -> Result<(), Trap> {
        let n = self.ag(h).expect("an async generator").queue.len();
        let queue = &mut self.ag_mut(h).expect("an async generator").queue;
        if n == queue.capacity() && (crate::budget::real_refused() || queue.try_reserve(1).is_err()) {
            return Err(Trap::OutOfMemory);
        }
        self.alloc_charge(list(n + 1, AGREQ_BYTES) - list(n, AGREQ_BYTES))?;
        self.ag_mut(h).expect("an async generator").queue.push_back(r);
        Ok(())
    }

    /// Take the request at the front, giving its bytes back.
    pub fn ag_dequeue(&mut self, h: Handle<Obj>) -> Option<AgReq> {
        let queue = &mut self.ag_mut(h)?.queue;
        let r = queue.pop_front();
        let left = queue.len();
        // As `shrink_spare` does for a list.
        if left < queue.capacity() / 4 {
            let mut small = std::collections::VecDeque::new();
            if small.try_reserve_exact(2 * left).is_ok() {
                small.append(queue);
                *queue = small;
            }
        }
        if r.is_some() {
            self.budget
                .release(list(left + 1, AGREQ_BYTES) - list(left, AGREQ_BYTES));
        }
        r
    }

    pub fn gen_phase(&self, h: Handle<Obj>) -> Option<GenPhase> {
        match &self.obj(h).class {
            Class::Generator(b) => Some(b.phase),
            _ => None,
        }
    }

    pub fn set_proto(&mut self, h: Handle<Obj>, proto: Option<Handle<Obj>>) {
        self.touch_layout(h);
        self.obj_mut(h).proto = proto;
    }

    pub fn is_extensible(&self, h: Handle<Obj>) -> bool {
        self.obj(h).extensible
    }

    pub fn set_extensible(&mut self, h: Handle<Obj>, on: bool) {
        self.obj_mut(h).extensible = on;
    }

    // ---- environments ----------------------------------------------------

    /// A scope of `n` captured variables, all uninitialized.
    pub fn new_env(&mut self, parent: Option<Handle<Obj>>, n: usize) -> Result<Handle<Obj>, Trap> {
        self.new_object_of(
            None,
            Class::Env {
                parent,
                vars: vec![Value::Empty; n],
            },
        )
    }

    pub fn env_parent(&self, h: Handle<Obj>) -> Option<Handle<Obj>> {
        match &self.obj(h).class {
            Class::Env { parent, .. } => *parent,
            _ => panic!("not an environment"),
        }
    }

    /// How many variables a scope has.
    pub(crate) fn env_len(&self, h: Handle<Obj>) -> u32 {
        match &self.obj(h).class {
            Class::Env { vars, .. } => vars.len() as u32,
            _ => panic!("not an environment"),
        }
    }

    pub fn env_get(&self, h: Handle<Obj>, i: usize) -> Value {
        match &self.obj(h).class {
            Class::Env { vars, .. } => vars[i],
            _ => panic!("not an environment"),
        }
    }

    pub fn env_set(&mut self, h: Handle<Obj>, i: usize, v: Value) {
        match &mut self.obj_mut(h).class {
            Class::Env { vars, .. } => vars[i] = v,
            _ => panic!("not an environment"),
        }
    }

    /// A copy of a scope (a `for (let ...)` loop gets a fresh one per iteration).
    pub fn clone_env(&mut self, h: Handle<Obj>) -> Result<Handle<Obj>, Trap> {
        let (parent, vars) = match &self.obj(h).class {
            Class::Env { parent, vars } => (*parent, vars.clone()),
            _ => panic!("not an environment"),
        };
        self.budget.charge(Budget::copy_fuel(vars.len() as u64))?;
        self.new_object_of(None, Class::Env { parent, vars })
    }

    // ---- arrays -----------------------------------------------------------

    /// How many elements are stored densely (not the `length`: see `array_length`).
    pub fn array_len(&self, h: Handle<Obj>) -> usize {
        match &self.obj(h).class {
            Class::Array { elems, .. } => elems.len(),
            _ => panic!("not an array"),
        }
    }

    /// Like `array_len`, but 0 for an object that is not an array.
    pub fn array_dense_len(&self, h: Handle<Obj>) -> usize {
        match &self.obj(h).class {
            Class::Array { elems, .. } => elems.len(),
            _ => 0,
        }
    }

    /// The array's `length`.
    pub fn array_length(&self, h: Handle<Obj>) -> u32 {
        match &self.obj(h).class {
            Class::Array { len, .. } => *len,
            _ => panic!("not an array"),
        }
    }

    pub fn array_is_sparse(&self, h: Handle<Obj>) -> bool {
        matches!(&self.obj(h).class, Class::Array { sparse: true, .. })
    }

    /// Whether `h` is an array without a single element, and `proto` its prototype: one lookup.
    #[inline(always)]
    pub(crate) fn is_bare_array_under(&self, h: Handle<Obj>, proto: Handle<Obj>) -> bool {
        let o = self.obj(h);
        matches!(&o.class, Class::Array { elems, sparse: false, .. } if elems.is_empty()) && o.proto == Some(proto)
    }

    pub fn array_len_ro(&self, h: Handle<Obj>) -> bool {
        matches!(&self.obj(h).class, Class::Array { len_ro: true, .. })
    }

    /// Set the `length` field alone. The caller keeps the invariant that it covers the
    /// dense elements and every index stored as a property.
    pub fn array_set_length(&mut self, h: Handle<Obj>, n: u32) {
        if let Class::Array { len, .. } = &mut self.obj_mut(h).class {
            *len = n;
        }
    }

    pub fn array_mark_sparse(&mut self, h: Handle<Obj>) {
        if let Class::Array { sparse, .. } = &mut self.obj_mut(h).class {
            *sparse = true;
        }
    }

    pub fn array_make_len_ro(&mut self, h: Handle<Obj>) {
        if let Class::Array { len_ro, .. } = &mut self.obj_mut(h).class {
            *len_ro = true;
        }
    }

    /// The dense element `i` of an array, or `Empty` for a hole, an index past the dense part,
    /// or an object that is not an array: one lookup of the object.
    #[inline]
    pub fn array_dense_get(&self, h: Handle<Obj>, i: usize) -> Value {
        match &self.obj(h).class {
            Class::Array { elems, .. } => elems.get(i).copied().unwrap_or(Value::Empty),
            _ => Value::Empty,
        }
    }

    /// The dense element of an array that `k` names, or `Empty` where the slow way has to look: a hole, any other
    /// index or object. The caller charges for the one object visited, as `get_obj` would.
    #[inline(always)]
    pub(crate) fn elem_hit(&self, base: &Value, k: &Value) -> Value {
        if let (Value::Object(h), Value::Number(n)) = (base, k) {
            if let Some(Obj {
                class: Class::Array { elems, .. },
                ..
            }) = self.objs.get(*h)
            {
                if let Some(v) = index_below(*n, elems.len()).and_then(|i| elems.get(i)) {
                    return *v;
                }
            }
        }
        Value::Empty
    }

    /// Store `v` in the dense element that `k` names when it is present, for the same charge. False, with nothing
    /// charged or written, where the slow way has to look.
    #[inline(always)]
    pub(crate) fn elem_store(&mut self, base: &Value, k: &Value, v: &Value) -> bool {
        if let (Value::Object(h), Value::Number(n)) = (base, k) {
            if let Some(Obj {
                class: Class::Array { elems, .. },
                ..
            }) = self.objs.get_mut(*h)
            {
                if let Some(slot) = index_below(*n, elems.len()).and_then(|i| elems.get_mut(i)) {
                    if !slot.is_empty() && self.budget.spend(1) {
                        *slot = *v;
                        return true;
                    }
                }
            }
        }
        false
    }

    /// The object of `h`, if there is one: a stale handle is for the slow way to complain about.
    #[inline(always)]
    pub(crate) fn live(&self, h: Handle<Obj>) -> Option<&Obj> {
        self.objs.get(h)
    }

    /// Store `v` in slot `slot` of an object of shape `sh`, for one unit for the object and one for the store. False,
    /// with nothing charged or written, for any other object and without the fuel.
    #[inline(always)]
    pub(crate) fn slot_store(&mut self, h: Handle<Obj>, sh: Handle<Shape>, slot: u32, v: &Value) -> bool {
        match self.objs.get_mut(h) {
            Some(o) if o.shape == sh => match o.slots.get_mut(slot as usize) {
                Some(s) if self.budget.spend(2) => {
                    *s = *v;
                    true
                }
                _ => false,
            },
            _ => false,
        }
    }

    pub fn array_get(&self, h: Handle<Obj>, i: usize) -> Value {
        match &self.obj(h).class {
            Class::Array { elems, .. } => elems.get(i).copied().unwrap_or(Value::Empty),
            _ => panic!("not an array"),
        }
    }

    /// Remove and return the dense elements from `from` on, releasing their cost.
    pub fn array_split_off(&mut self, h: Handle<Obj>, from: usize) -> Vec<Value> {
        let tail = match &mut self.obj_mut(h).class {
            Class::Array { elems, .. } if from < elems.len() => {
                let tail = elems.split_off(from);
                shrink_spare(elems);
                tail
            }
            _ => Vec::new(),
        };
        self.budget
            .release(list(from + tail.len(), SLOT_BYTES) - list(from, SLOT_BYTES));
        tail
    }

    /// How many elements the dense part has from `from` on, holes not counted.
    pub fn array_dense_count(&self, h: Handle<Obj>, from: usize) -> usize {
        match &self.obj(h).class {
            Class::Array { elems, .. } => elems[from.min(elems.len())..].iter().filter(|v| !v.is_empty()).count(),
            _ => 0,
        }
    }

    /// Memory for `n` more elements of an array, before they are paid for.
    #[inline]
    pub(crate) fn make_array_room(&mut self, h: Handle<Obj>, n: usize) -> Result<(), Trap> {
        match self.objs.get_mut(h).map(|o| &mut o.class) {
            Some(Class::Array { elems, .. }) => self.budget.more(elems, n),
            _ => Ok(()),
        }
    }

    /// A list or table of so many bytes is made next, beside what a price says: whether there is memory for it.
    pub(crate) fn check_real(&self, bytes: u64) -> Result<(), Trap> {
        if self.budget.is_real(bytes) {
            Ok(())
        } else {
            Err(Trap::OutOfMemory)
        }
    }

    /// `f` gets the payload of `h` to make a list in it longer.
    pub(crate) fn grow_in(
        &mut self,
        h: Handle<Obj>,
        f: impl FnOnce(&Budget, &mut Class) -> Result<(), Trap>,
    ) -> Result<(), Trap> {
        match self.objs.get_mut(h) {
            Some(o) => f(&self.budget, &mut o.class),
            None => Ok(()),
        }
    }

    /// Resize the dense part to `n` elements (new ones are holes), charging the difference.
    /// Growing also raises the `length` to cover them; shrinking leaves it alone.
    pub fn array_resize(&mut self, h: Handle<Obj>, n: usize) -> Result<(), Trap> {
        let old = self.array_len(h);
        if n > old {
            self.make_array_room(h, n - old)?;
            let bytes = list(n, SLOT_BYTES) - list(old, SLOT_BYTES);
            self.budget.charge(Budget::copy_fuel((n - old) as u64))?;
            self.alloc_charge(bytes)?;
        }
        if let Class::Array { elems, len, .. } = &mut self.obj_mut(h).class {
            if n < old {
                elems.truncate(n);
                shrink_spare(elems);
                self.budget.release(list(old, SLOT_BYTES) - list(n, SLOT_BYTES));
                return Ok(());
            }
            elems.resize(n, Value::Empty);
            if n > *len as usize {
                *len = n as u32;
            }
        }
        Ok(())
    }

    /// Store element `i` of an array that is not sparse and may take any element, over a hole or an element or right
    /// after the last one, for `fuel` and what the growth costs. False, with nothing done, for any other array or
    /// index, and at a limit.
    #[inline(always)]
    pub(crate) fn array_put(&mut self, h: Handle<Obj>, i: usize, v: Value, fuel: u64) -> bool {
        let Some(o) = self.objs.get_mut(h) else { return false };
        let Class::Array {
            elems,
            len,
            sparse: false,
            len_ro: false,
        } = &mut o.class
        else {
            return false;
        };
        if !o.extensible || i > elems.len() || i >= MAX_DENSE_LEN {
            return false;
        }
        if i < elems.len() {
            if !self.budget.take(fuel, 0) {
                return false;
            }
            elems[i] = v;
            return true;
        }
        let step = list_step(i, SLOT_BYTES);
        if self.budget.one_more(elems).is_err() || !self.budget.take(fuel + Budget::alloc_fuel(step), step) {
            return false;
        }
        elems.push(v);
        *len = (*len).max(i as u32 + 1);
        true
    }

    /// `array_put` at the `length`, when every element before it is in the dense part. Gives the new length.
    #[inline(always)]
    pub(crate) fn array_append(&mut self, h: Handle<Obj>, v: Value, fuel: u64) -> Option<u32> {
        let o = self.objs.get_mut(h)?;
        let Class::Array {
            elems,
            len,
            sparse: false,
            len_ro: false,
        } = &mut o.class
        else {
            return None;
        };
        let n = elems.len();
        if !o.extensible || n != *len as usize || n >= MAX_DENSE_LEN {
            return None;
        }
        let step = list_step(n, SLOT_BYTES);
        if self.budget.one_more(elems).is_err() || !self.budget.take(fuel + Budget::alloc_fuel(step), step) {
            return None;
        }
        elems.push(v);
        *len += 1;
        Some(*len)
    }

    /// Put `v` after the last element of an array that native code fills, which takes `step` more bytes.
    #[inline(always)]
    pub(crate) fn list_add(&mut self, h: Handle<Obj>, v: Value, step: u64) -> Result<(), Trap> {
        if let Some(Class::Array { elems, len, .. }) = self.objs.get_mut(h).map(|o| &mut o.class) {
            self.budget.one_more(elems)?;
            self.budget.reserve(step)?;
            elems.push(v);
            *len = elems.len() as u32;
        }
        Ok(())
    }

    /// Take the last element off an array whose elements are all in the dense part, for `fuel`. `None`, with nothing
    /// done, for any other array, an empty one, a hole at the end, and at the limit.
    #[inline]
    pub(crate) fn array_take_last(&mut self, h: Handle<Obj>, fuel: u64) -> Option<Value> {
        let o = self.objs.get_mut(h)?;
        let Class::Array {
            elems,
            len,
            sparse: false,
            len_ro: false,
        } = &mut o.class
        else {
            return None;
        };
        let v = *elems.last()?;
        if !o.extensible || elems.len() != *len as usize || v.is_empty() || !self.budget.take(fuel, 0) {
            return None;
        }
        elems.pop();
        *len -= 1;
        shrink_spare(elems);
        self.budget.release(list_step(elems.len(), SLOT_BYTES));
        Some(v)
    }

    /// `array_set` of the element after the last one.
    #[inline(never)]
    pub(crate) fn array_push(&mut self, h: Handle<Obj>, v: Value) -> Result<(), Trap> {
        if self.array_append(h, v, 0).is_none() {
            let n = self.array_len(h);
            self.array_set(h, n, v)?;
        }
        Ok(())
    }

    pub fn array_set(&mut self, h: Handle<Obj>, i: usize, v: Value) -> Result<(), Trap> {
        if i >= self.array_len(h) {
            self.array_resize(h, i + 1)?;
        }
        if let Class::Array { elems, .. } = &mut self.obj_mut(h).class {
            elems[i] = v;
        }
        Ok(())
    }

    // ---- accessors --------------------------------------------------------

    /// Define (or replace) an accessor property.
    pub fn define_accessor(
        &mut self,
        h: Handle<Obj>,
        a: Atom,
        get: Option<Handle<Obj>>,
        set: Option<Handle<Obj>>,
        flags: PropFlags,
    ) -> Result<(), Trap> {
        let pair = self.new_object_of(None, Class::Accessor { get, set })?;
        self.define(h, a, Value::Object(pair), PropFlags(flags.0 | PropFlags::ACCESSOR))
    }

    /// The getter and setter of an own accessor property.
    pub fn accessor_of(&self, h: Handle<Obj>, a: Atom) -> Option<AccessorPair> {
        let (v, flags) = self.get_own(h, a)?;
        if !flags.accessor() {
            return None;
        }
        match v {
            Value::Object(p) => match &self.obj(p).class {
                Class::Accessor { get, set } => Some((*get, *set)),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn proto_of(&self, h: Handle<Obj>) -> Option<Handle<Obj>> {
        self.obj(h).proto
    }

    pub fn shape_of(&self, h: Handle<Obj>) -> Handle<Shape> {
        self.obj(h).shape
    }

    pub fn shape(&self, h: Handle<Shape>) -> &Shape {
        self.shapes.get(h).unwrap_or_else(|| panic!("stale shape handle {h:?}"))
    }

    /// Slot index and flags of an own property: one hash lookup.
    #[inline]
    pub fn find_own(&self, h: Handle<Obj>, a: Atom) -> Option<(usize, PropFlags)> {
        let o = self.obj(h);
        let sh = self.shape(o.shape);
        sh.find(a).map(|i| (i, sh.keys[i].1))
    }

    #[inline]
    pub fn slot(&self, h: Handle<Obj>, idx: usize) -> Value {
        self.obj(h).slots[idx]
    }

    /// The property is no global, or `remember_global` follows: a copy of the value stays as it is.
    #[inline]
    pub fn set_slot(&mut self, h: Handle<Obj>, idx: usize, v: Value) {
        self.objs.get_mut(h).expect("live").slots[idx] = v;
    }

    /// The shape that adding the plain property `a` gives an object of the shape `from`, if that is known. An entry is
    /// a transition of `from`, a shared shape without `a`. Transitions only go in a collection, which forgets them all.
    #[inline(always)]
    pub(crate) fn next_shape(&self, from: Handle<Shape>, a: Atom) -> Option<Handle<Shape>> {
        let e = &self.added[Added::place(from, a)];
        (e.from == from && e.key == a).then_some(e.to)
    }

    /// `define` has just added the plain property `a`, by this atom, to an object that had the shape `from`.
    pub(crate) fn remember_added(&mut self, from: Handle<Shape>, a: Atom, h: Handle<Obj>) {
        let to = self.obj(h).shape;
        let known = |s: &Shape| s.shared && s.find_transition(a, PropFlags::DEFAULT) == Some(to);
        // The name of an index is not the key it is given as.
        let is_index = self.atoms.chars(a).array_index().is_some();
        if self.shapes.get(from).is_some_and(known) && !is_index {
            self.added[Added::place(from, a)] = Added { from, key: a, to };
        }
    }

    /// What `add_property` does with a known shape.
    #[inline(always)]
    pub(crate) fn add_known(&mut self, h: Handle<Obj>, to: Handle<Shape>, v: Value) -> Result<(), Trap> {
        let o = self
            .objs
            .get_mut(h)
            .unwrap_or_else(|| panic!("stale object handle {h:?}"));
        let step = list_step(o.slots.len(), SLOT_BYTES);
        if step != 0 {
            self.budget.reserve(step)?;
        }
        if o.slots.capacity() == 0 {
            o.slots = Vec::with_capacity(4);
        }
        o.shape = to;
        o.slots.push(v);
        let watch = o.watch;
        if watch != 0 {
            self.layout_changed(watch);
        }
        Ok(())
    }

    /// `set_slot` for the property `a` of an object that may be the global object.
    #[inline(never)]
    pub(crate) fn set_slot_and_copy(&mut self, h: Handle<Obj>, a: Atom, idx: usize, v: Value) {
        self.set_slot(h, idx, v);
        self.note_global(h, a, v);
    }

    /// True when the object has no own properties at all.
    #[inline]
    pub fn has_no_own(&self, h: Handle<Obj>) -> bool {
        self.shape(self.obj(h).shape).is_empty()
    }

    pub fn get_own(&self, h: Handle<Obj>, a: Atom) -> Option<(Value, PropFlags)> {
        let o = self.obj(h);
        let sh = self.shape(o.shape);
        sh.find(a).map(|i| (o.slots[i], sh.keys[i].1))
    }

    /// Property lookup along the prototype chain. Charges fuel per hop.
    pub fn get(&mut self, h: Handle<Obj>, a: Atom) -> Result<Option<Value>, Trap> {
        let mut cur = Some(h);
        while let Some(o) = cur {
            self.budget.charge(1)?;
            if let Some((v, _)) = self.get_own(o, a) {
                return Ok(Some(v));
            }
            cur = self.obj(o).proto;
        }
        Ok(None)
    }

    pub fn set(&mut self, h: Handle<Obj>, a: Atom, v: Value) -> Result<SetResult, Trap> {
        self.budget.charge(1)?;
        if let Some((idx, flags)) = self.find_own(h, a) {
            if !flags.writable() {
                return Ok(SetResult::ReadOnly);
            }
            self.set_slot(h, idx, v);
            self.note_global(h, a, v);
            return Ok(SetResult::Done);
        }
        let mut cur = self.obj(h).proto;
        while let Some(p) = cur {
            if let Some((_, flags)) = self.get_own(p, a) {
                if !flags.writable() {
                    return Ok(SetResult::ReadOnly);
                }
                break;
            }
            cur = self.obj(p).proto;
        }
        if !self.obj(h).extensible {
            return Ok(SetResult::NotExtensible);
        }
        self.add_property(h, a, v, PropFlags::DEFAULT)?;
        Ok(SetResult::Done)
    }

    /// Create or overwrite an own data property with explicit flags.
    pub fn define(&mut self, h: Handle<Obj>, a: Atom, v: Value, flags: PropFlags) -> Result<(), Trap> {
        self.budget.charge(1)?;
        if let Some((_, old)) = self.get_own(h, a) {
            if old == flags {
                let idx = self.shape(self.obj(h).shape).find(a).expect("own key");
                self.objs.get_mut(h).expect("live").slots[idx] = v;
                self.note_global(h, a, v);
                return Ok(());
            }
            // Changing flags: give the object a private shape and edit it.
            self.touch_layout(h);
            self.make_private(h)?;
            let sid = self.obj(h).shape;
            let idx = self.shape(sid).find(a).expect("own key");
            self.shapes.get_mut(sid).expect("live").keys[idx].1 = flags;
            self.objs.get_mut(h).expect("live").slots[idx] = v;
            return Ok(());
        }
        self.add_property(h, a, v, flags)
    }

    fn make_private(&mut self, h: Handle<Obj>) -> Result<(), Trap> {
        self.touch_layout(h);
        let sid = self.obj(h).shape;
        if !self.shape(sid).shared {
            return Ok(());
        }
        let keys = self.shape(sid).keys.clone();
        let fresh = Shape::with_keys(keys, None, false);
        let size = fresh.size();
        self.budget.charge(Budget::copy_fuel(fresh.keys.len() as u64))?;
        self.alloc_charge(size)?;
        let nid = self.shapes.alloc(fresh, || self.budget.room() / SHAPE_BASE);
        let nid = self.paid(nid, size)?;
        self.objs.get_mut(h).expect("live").shape = nid;
        Ok(())
    }

    fn add_property(&mut self, h: Handle<Obj>, a: Atom, v: Value, flags: PropFlags) -> Result<(), Trap> {
        self.touch_layout(h);
        let sid = self.obj(h).shape;
        let shared = self.shape(sid).shared;
        let nkeys = self.shape(sid).len();
        if shared && nkeys >= DICT_THRESHOLD {
            self.make_private(h)?;
            return self.add_property(h, a, v, flags);
        }
        self.budget.one_more(&mut self.objs.get_mut(h).expect("live").slots)?;
        self.shapes
            .get_mut(sid)
            .expect("live")
            .make_room(!shared, &self.budget)?;
        if !shared {
            // Private shape: edit in place.
            self.budget.charge(1)?;
            let sh = self.shapes.get_mut(sid).expect("live");
            let slots = &mut self.objs.get_mut(h).expect("live").slots;
            if sh.must_compact_to_grow() {
                self.stats.keys_moved += sh.keys.len() as u64;
                let before = sh.size() + list(slots.len(), SLOT_BYTES);
                sh.compact(slots)?;
                self.budget.release(before - sh.size() - list(slots.len(), SLOT_BYTES));
            }
            // Deleted keys that are still there count as well.
            let nkeys = sh.keys.len();
            let indexed_after = nkeys + 1 > INDEX_THRESHOLD;
            let mut need = SHAPE_KEY + list_step(nkeys, SLOT_BYTES);
            if indexed_after {
                need += SHAPE_INDEX_ENTRY * if sh.index.is_some() { 1 } else { (nkeys + 1) as u64 };
            }
            self.budget.reserve(need)?;
            let at = nkeys as u32;
            sh.keys.push((a, flags));
            if indexed_after {
                match sh.index.as_mut() {
                    Some(m) => m.insert(at, key_of(&sh.keys)),
                    None => sh.index = Some(index_keys(&sh.keys)),
                }
            }
            slots.push(v);
            return Ok(());
        }
        let global = h == self.watched[0];
        let child = if let Some(c) = self.shape(sid).find_transition(a, flags) {
            self.budget.reserve(list_step(nkeys, SLOT_BYTES))?;
            if global && !self.shape(c).global {
                self.no_copies = true;
            }
            c
        } else {
            let mut keys = Vec::with_capacity(nkeys + 1);
            keys.extend_from_slice(&self.shape(sid).keys);
            keys.push((a, flags));
            let mut fresh = Shape::with_keys(keys, Some(sid), true);
            fresh.global = global;
            let size = fresh.size();
            self.budget.charge(Budget::copy_fuel(fresh.keys.len() as u64))?;
            self.alloc_charge(size + SHAPE_TRANSITION + list_step(nkeys, SLOT_BYTES))?;
            let cid = self.shapes.alloc(fresh, || self.budget.room() / SHAPE_BASE);
            let cid = self.paid(cid, size + SHAPE_TRANSITION + list_step(nkeys, SLOT_BYTES))?;
            self.shapes.get_mut(sid).expect("live").add_transition(a, flags, cid);
            cid
        };
        let o = self.objs.get_mut(h).expect("live");
        o.shape = child;
        o.slots.push(v);
        Ok(())
    }

    /// `delete`: false when the property is not configurable. In a large object the key only leaves
    /// a mark behind, and `Shape::compact` takes the marks out when there are enough of them to pay
    /// for it, so a call costs the same whatever the size.
    pub fn delete(&mut self, h: Handle<Obj>, a: Atom) -> Result<bool, Trap> {
        self.budget.charge(1)?;
        let Some((_, flags)) = self.get_own(h, a) else {
            return Ok(true);
        };
        if !flags.configurable() {
            return Ok(false);
        }
        self.touch_layout(h);
        self.make_private(h)?;
        let sid = self.obj(h).shape;
        let idx = self.shape(sid).find(a).expect("own key");
        let sh = self.shapes.get_mut(sid).expect("live");
        let slots = &mut self.objs.get_mut(h).expect("live").slots;
        let before = sh.size() + list(slots.len(), SLOT_BYTES);
        if sh.index.is_some() {
            slots[idx] = Value::Undefined;
            if sh.delete_key(idx) {
                self.stats.keys_moved += sh.keys.len() as u64;
                sh.compact(slots)?;
            }
        } else {
            self.stats.keys_moved += sh.keys.len() as u64;
            sh.keys.remove(idx);
            slots.remove(idx);
            shrink_spare(&mut sh.keys);
            shrink_spare(slots);
        }
        let after = sh.size() + list(slots.len(), SLOT_BYTES);
        self.budget.release(before - after);
        Ok(true)
    }

    /// The keys a script can list, in the language's order, with their flags: one walk of the
    /// shape. Fuel is spent before the list is built, and before the indices are sorted.
    pub fn list_keys(&mut self, h: Handle<Obj>, strings: bool, symbols: bool) -> Result<OwnKeys, Trap> {
        let sid = self.obj(h).shape;
        let n = self.shape(sid).len();
        self.budget.charge(1 + Budget::copy_fuel(n as u64) + list_fuel(n))?;
        self.check_real((n * size_of::<(Atom, bool)>()) as u64)?;
        let mut out = OwnKeys {
            indices: Vec::new(),
            named: Vec::with_capacity(if strings { n } else { 0 }),
        };
        let mut syms: Vec<(Atom, bool)> = Vec::new();
        let sh = self.shapes.get(sid).expect("live");
        for &(a, flags) in sh.keys.iter().filter(|(a, _)| *a != Atom::NONE) {
            if self.atoms.is_symbol(a) {
                // A private name is a key of the object, but never one a script can list.
                if symbols && !self.atoms.is_private(a) {
                    self.budget.one_more(&mut syms)?;
                    syms.push((a, flags.enumerable()));
                }
            } else if strings {
                match self.atoms.chars(a).array_index() {
                    Some(i) => {
                        self.budget.one_more(&mut out.indices)?;
                        out.indices.push((i, a, flags.enumerable()));
                    }
                    None => out.named.push((a, flags.enumerable())),
                }
            }
        }
        if !out.indices.is_sorted_by_key(|x| x.0) {
            self.budget.charge(4 * list_fuel(out.indices.len()))?;
            out.indices.sort_unstable_by_key(|x| x.0);
        }
        self.budget.more(&mut out.named, syms.len())?;
        out.named.append(&mut syms);
        Ok(out)
    }

    /// Own keys in language order: array indices ascending, then the rest in
    /// insertion order, the symbols last.
    pub fn own_keys(&mut self, h: Handle<Obj>) -> Result<Vec<Atom>, Trap> {
        let keys = self.list_keys(h, true, true)?;
        let indices = keys.indices.into_iter().map(|(_, a, _)| a);
        Ok(indices.chain(keys.named.into_iter().map(|(a, _)| a)).collect())
    }

    pub fn is_enumerable(&self, h: Handle<Obj>, a: Atom) -> bool {
        self.get_own(h, a).is_some_and(|(_, f)| f.enumerable())
    }

    pub fn object_len(&self) -> u32 {
        self.objs.len()
    }
    pub fn string_len(&self) -> u32 {
        self.strs.len()
    }
    pub fn shape_len(&self) -> u32 {
        self.shapes.len()
    }

    // ---- collection ----------------------------------------------------

    /// For tests: from now on collect at every point where a collection may run, and never use the place of
    /// a freed atom or code again. A value that native code holds without a root is then gone the next time script
    /// runs, instead of once in a while. Only `collect` and
    /// `Vm::make_room` look at the setting, so a normal run pays nothing.
    pub fn stress_gc(&mut self) {
        self.stress = true;
        self.budget.always_tight();
        self.budget.set_soft_limit(0);
        self.atoms.never_reuse();
        self.units.never_reuse();
    }

    /// Add a loaded text, whose `Parts::bytes` the caller has made room for. The caller sees to it that something
    /// keeps the unit.
    pub(crate) fn add_unit(
        &mut self,
        parts: Parts,
        finish: impl FnMut(&mut crate::vm::code::Code),
    ) -> Result<Handle<Unit>, Trap> {
        let more = self.budget.room() / UNIT_BASE;
        self.units.make_room(&parts, more, &self.budget)?;
        self.budget.reserve(parts.bytes())?;
        Ok(self.units.add(parts, &mut self.atoms, finish))
    }

    /// Say after a collection for want of room whether there is enough now.
    pub(crate) fn set_short(&mut self, short: bool) {
        self.short = short;
    }

    /// All of the `bytes` that a collection was made for are about to be taken. That is no reason for the next
    /// one, which is due half way from there to the limit. Only for what is really taken, and at once: garbage could
    /// fill the place of anything else, and leave little for what does not ask.
    pub(crate) fn will_take(&mut self, bytes: u64) {
        let (used, room) = (self.budget.mem_used(), self.budget.room());
        if bytes <= room && !self.stress {
            let spare = room - bytes;
            let due = used + bytes + (spare / 2).max(GC_LEAST_GAIN).min(spare);
            self.budget.set_soft_limit(self.budget.soft_limit().max(due));
        }
    }

    /// `will_take` for the frame of a generator: from now to the next collection the limit goes down when a frame is
    /// given back (`gen_take`) and up again when it is saved.
    pub(crate) fn will_take_frame(&mut self, bytes: u64) {
        self.will_take(bytes);
        if bytes <= self.budget.room() && !self.stress {
            self.frames_out = Some(0);
        }
    }

    /// Whether another collection for want of room would gain little: the last one was such a one and made barely
    /// enough or less, and less than a quarter of what it left beside the `bytes` that are asked for has been taken
    /// since. Without this a program with a nearly full heap would collect in every call that asks, though what the
    /// call makes fits.
    pub(crate) fn is_short(&self, bytes: u64) -> bool {
        let room = self.budget.mem_limit().saturating_sub(self.budget.ext_used());
        let fresh = self.budget.mem_used().saturating_sub(self.live);
        self.short
            && fresh
                < room
                    .saturating_sub(self.live)
                    .saturating_sub(bytes)
                    .max(4 * GC_LEAST_GAIN)
                    / 4
    }

    /// Whether anything worth a collection was taken since the last one, where `bytes` do not fit and nothing but a
    /// collection can help. If not, there is as little room as that one left.
    pub(crate) fn has_taken_since(&self, bytes: u64) -> bool {
        self.stress || self.budget.taken() >= LEAST_TAKEN.max(bytes / 4)
    }

    /// Whether `stress_gc` was called.
    #[inline]
    pub(crate) fn is_stressed(&self) -> bool {
        self.stress
    }

    /// The next collection comes before it is due, so what was not paid for of its cost is charged.
    pub(crate) fn collect_early(&mut self) {
        self.due_early = true;
    }

    /// Whether to collect now: a test for every instruction.
    pub fn should_collect(&self) -> bool {
        self.budget.collection_due()
    }

    /// Mark an object that something reached refers to.
    #[inline(always)]
    fn reach(&self, work: &mut Vec<Edge>, h: Handle<Obj>) {
        if self.objs.mark(h).is_some() {
            self.add_edge(work, Edge::Obj(h));
        }
    }

    #[inline(always)]
    fn add_edge(&self, work: &mut Vec<Edge>, e: Edge) {
        if self.is_listed(work) {
            work.push(e);
        }
    }

    /// Room for one more in a list of the collector. False when there is no memory: the collection fails then.
    #[inline(always)]
    fn is_listed<T>(&self, list: &mut Vec<T>) -> bool {
        #[cold]
        #[inline(never)]
        fn grow<T>(list: &mut Vec<T>, lost: &Cell<bool>) -> bool {
            let ok = grow_list(list, 1, list.len().max(64)).is_ok();
            lost.set(lost.get() || !ok);
            ok
        }
        list.len() < list.capacity() || grow(list, &self.lost)
    }

    #[inline(always)]
    fn reach_some(&self, work: &mut Vec<Edge>, h: Option<Handle<Obj>>) {
        if let Some(h) = h {
            self.reach(work, h);
        }
    }

    #[inline(always)]
    fn reach_str(&self, work: &mut Vec<Edge>, h: Handle<Str>) {
        if let Some(Str {
            repr: StrRepr::Rope { .. },
            ..
        }) = self.strs.mark(h)
        {
            self.add_edge(work, Edge::Rope(h));
        }
    }

    #[inline(always)]
    fn reach_unit(&self, work: &mut Vec<Edge>, u: Handle<Unit>) {
        if let Some(u) = self.units.mark(u) {
            self.add_edge(work, Edge::Unit(u));
        }
    }

    #[inline(always)]
    fn reach_code(&self, work: &mut Vec<Edge>, place: u32) {
        if let Some(u) = self.units.mark_code(place) {
            self.add_edge(work, Edge::Unit(u));
        }
    }

    // Called from every arm of the marking loop; a call per value costs real time.
    #[inline(always)]
    fn reach_value(&self, work: &mut Vec<Edge>, v: &Value) {
        match v {
            Value::String(s) => self.reach_str(work, *s),
            Value::BigInt(b) => {
                self.bigs.mark(*b);
            }
            Value::Symbol(a) => self.atoms.mark(*a),
            Value::Object(o) => self.reach(work, *o),
            _ => {}
        }
    }

    /// Mark a shape, the shapes it was made from, and their keys.
    #[inline]
    fn reach_shape(&self, h: Handle<Shape>) {
        let mut next = Some(h);
        while let Some(sh) = next.and_then(|h| self.shapes.mark(h)) {
            for a in sh.live_keys() {
                self.atoms.mark(a);
            }
            next = sh.parent;
        }
    }

    /// Mark what the edges in `work` lead to, and empty it. With `WAITS` the objects reached are listed.
    /// Compiled twice, as the test is on the path of every object. `work` is a local variable here, which
    /// keeps its parts in registers.
    #[inline(never)]
    fn mark_from<const WAITS: bool>(&self, list: &mut Vec<Edge>, weak: &mut WeakMet, reached: &mut Vec<Handle<Obj>>) {
        let mut work = std::mem::take(list);
        while let Some(e) = work.pop() {
            match e {
                Edge::Rope(h) => {
                    if let Some(Str {
                        repr: StrRepr::Rope { left, right },
                        ..
                    }) = self.strs.get(h)
                    {
                        self.reach_str(&mut work, *left);
                        self.reach_str(&mut work, *right);
                    }
                }
                Edge::Unit(u) => {
                    let u = self.units.get(u);
                    for &t in u.templates.values() {
                        self.reach(&mut work, t);
                    }
                    if let Some(o) = u.outer {
                        self.reach_unit(&mut work, o);
                    }
                }
                Edge::Obj(h) => {
                    if WAITS && self.is_listed(reached) {
                        reached.push(h);
                    }
                    if let Some(o) = self.objs.get(h) {
                        self.reach_shape(o.shape);
                        if let Some(p) = o.proto {
                            self.reach(&mut work, p);
                        }
                        for v in &o.slots {
                            self.reach_value(&mut work, v);
                        }
                        match &o.class {
                                Class::Ordinary
                                | Class::Native(_)
                                | Class::RawJson
                                // The table of modules is a root, with all their scopes.
                                | Class::Namespace(_)
                                | Class::Date(_)
                                | Class::ArrayBuffer(_) => {}
                                Class::Typed { buf, .. } | Class::DataView { buf, .. } => self.reach(&mut work, *buf),
                                Class::Array { elems, .. } => elems.iter().for_each(|v| self.reach_value(&mut work, v)),
                                Class::Function { code, env } => {
                                    self.reach_code(&mut work, *code);
                                    self.reach_some(&mut work, *env);
                                }
                                Class::ModRef { env, .. } => self.reach(&mut work, *env),
                                Class::Env { parent, vars } => {
                                    self.reach_some(&mut work, *parent);
                                    vars.iter().for_each(|v| self.reach_value(&mut work, v));
                                }
                                Class::Accessor { get, set } => {
                                    self.reach_some(&mut work, *get);
                                    self.reach_some(&mut work, *set);
                                }
                                Class::Primitive(v) => self.reach_value(&mut work, v),
                                Class::Error(trace) => {
                                    if let Some(s) = trace {
                                        self.reach_value(&mut work, &Value::String(*s));
                                    }
                                }
                                Class::RegExp(r) => {
                                    self.reach_str(&mut work, r.source);
                                    if let Some(place) = r.code() {
                                        self.reach_code(&mut work, place);
                                    }
                                }
                                Class::ReIter(r) => {
                                    self.reach_value(&mut work, &r.matcher);
                                    self.reach_value(&mut work, &r.string);
                                }
                                Class::Iter { target, .. } | Class::CollIter { target, .. } => {
                                    self.reach_value(&mut work, target)
                                }
                                Class::Arguments { env, .. } => self.reach_some(&mut work, *env),
                                // The function in `callee` keeps the code.
                                Class::Generator(g) => {
                                    self.reach_some(&mut work, g.env);
                                    self.reach_value(&mut work, &g.this);
                                    self.reach_value(&mut work, &g.callee);
                                    g.stack.iter().for_each(|v| self.reach_value(&mut work, v));
                                    g.handlers.iter().for_each(|h| self.reach_some(&mut work, h.2));
                                    if let Some(a) = &g.ag {
                                        for r in &a.queue {
                                            self.reach_value(&mut work, &r.value);
                                            self.reach(&mut work, r.promise);
                                        }
                                    }
                                }
                                Class::Collection(c) => {
                                    if c.weak {
                                        if self.is_listed(&mut weak.colls) {
                                            weak.colls.push(h);
                                        }
                                    } else {
                                        for e in &c.entries {
                                            self.reach_value(&mut work, &e.key);
                                            self.reach_value(&mut work, &e.val);
                                        }
                                    }
                                }
                                Class::Promise(ps) => {
                                    self.reach_value(&mut work, &ps.result);
                                    for r in ps.fulfill.iter().chain(ps.reject.iter()) {
                                        self.reach_value(&mut work, &r.handler);
                                        self.reach_value(&mut work, &r.promise);
                                        self.reach_value(&mut work, &r.resolve);
                                        self.reach_value(&mut work, &r.reject);
                                    }
                                }
                                Class::Proxy { target, handler, .. } => {
                                    if let Some(t) = target {
                                        self.reach(&mut work, *t);
                                    }
                                    if let Some(x) = handler {
                                        self.reach(&mut work, *x);
                                    }
                                }
                                Class::Bound { target, this, args, .. } => {
                                    self.reach(&mut work, *target);
                                    self.reach_value(&mut work, this);
                                    args.iter().for_each(|v| self.reach_value(&mut work, v));
                                }
                                Class::WeakRef { target } => {
                                    // An object target is not an edge. A symbol is held (like a
                                    // symbol key of a `WeakMap`), so it is never cleared.
                                    if let Value::Symbol(a) = target {
                                        self.atoms.mark(*a);
                                    }
                                    if self.is_listed(&mut weak.refs) {
                                        weak.refs.push(h);
                                    }
                                }
                                Class::Disposables(d) => {
                                    if let Some(to) = d.moved_to {
                                        self.reach_value(&mut work, &Value::Object(to));
                                    }
                                    for r in &d.items {
                                        self.reach_value(&mut work, &r.value);
                                        self.reach_value(&mut work, &r.method);
                                    }
                                }
                                Class::FinReg(f) => {
                                    self.reach_value(&mut work, &f.cleanup);
                                    for c in &f.cells {
                                        self.reach_value(&mut work, &c.held);
                                        // Symbols are held, as above. Objects are the weak edges.
                                        for v in [&c.target, &c.token] {
                                            if let Value::Symbol(a) = v {
                                                self.atoms.mark(*a);
                                            }
                                        }
                                    }
                                    if self.is_listed(&mut weak.regs) {
                                        weak.regs.push(h);
                                    }
                                }
                            }
                    }
                }
            }
        }
        *list = work;
    }

    /// Free everything not reachable from `roots`, `atom_roots`, the persistent
    /// roots or the base shape.
    pub fn collect(&mut self, roots: &[Value], atom_roots: &[Atom]) {
        self.collect_from(roots.len(), &|f| roots.iter().for_each(f), atom_roots);
    }

    /// `collect` with `count` roots that `each_root` goes through. It makes no list of them, as there may be no memory
    /// for one. Where there is none for the lists it does need, it frees nothing, and the program ends with `OutOfMemory`.
    pub(crate) fn collect_from(&mut self, count: usize, each_root: EachRoot, atom_roots: &[Atom]) {
        let walked = (count + atom_roots.len()) as u64;
        if self.charge_collection(walked).is_err() {
            // Out of fuel: the next instruction stops the run.
            return;
        }
        self.last_key = None;
        *self.added = [Added::NONE; ADDED];
        self.fn_shapes = [Handle::NONE; 3];
        let mut work: Vec<Edge> = Vec::new();
        self.reach_shape(self.empty_shape);
        for &u in self.units.running.iter().chain(&self.units.kept) {
            self.reach_unit(&mut work, u);
        }
        each_root(&mut |v| self.reach_value(&mut work, v));
        for v in self.roots.iter().flatten() {
            self.reach_value(&mut work, v);
        }
        for a in atom_roots {
            self.atoms.mark(*a);
        }
        let mut weak = WeakMet::default();
        // The ephemeron pass: its rounds, the weak collections it has looked at, and once it goes on for
        // long, the entries that wait for their key and the objects reached since.
        let (mut rounds, mut seen) = (0, 0);
        let mut waiting: Option<Waiting> = None;
        let mut reached: Vec<Handle<Obj>> = Vec::new();
        loop {
            if waiting.is_some() {
                self.mark_from::<true>(&mut work, &mut weak, &mut reached);
            } else {
                self.mark_from::<false>(&mut work, &mut weak, &mut reached);
            }
            if weak.colls.is_empty() {
                break;
            }
            // A chain of entries, each value the key of the next, can need a round for each of them. So
            // after a few rounds an entry is looked at once more, and then when its key is reached.
            if waiting.is_none() && rounds == PLAIN_ROUNDS {
                waiting = Some(Waiting::default());
            }
            rounds += 1;
            let woken = waiting.as_mut().is_some_and(|w| self.wake(w, &mut reached, &mut work));
            let found = self.ephemeron_round(&weak.colls[seen..], waiting.as_mut(), &mut work);
            if waiting.is_some() {
                seen = weak.colls.len();
            }
            if !woken && !found {
                break;
            }
        }
        if self.lost.replace(false) {
            // Something reached is not marked, so nothing can be freed.
            self.strs.unmark();
            self.bigs.unmark();
            self.objs.unmark();
            self.shapes.unmark();
            self.units.unmark();
            self.atoms.unmark();
            self.budget.starve();
            return;
        }
        if !weak.colls.is_empty() {
            self.clear_dead_weak_entries(&weak.colls);
        }
        if !weak.refs.is_empty() || !weak.regs.is_empty() {
            self.clear_dead_targets(&weak.refs, &weak.regs);
        }
        // Transitions are weak: forget the ones whose child did not survive.
        let mut pruned = 0u64;
        for i in 0..self.shapes.slot_count() as usize {
            let Some(h) = self.shapes.handle_at(i).filter(|&h| self.shapes.is_marked(h)) else {
                continue;
            };
            let dies = |t: &Transition| !self.shapes.is_marked(t.1);
            if !self.shape(h).transitions.iter().any(dies) {
                continue;
            }
            // Out of the shape, so that the marks of the others can be read.
            let mut keep = std::mem::take(&mut self.shapes.get_mut(h).expect("live").transitions);
            let before = keep.len();
            keep.retain(|(_, c)| self.shapes.is_marked(*c));
            pruned += (before - keep.len()) as u64;
            keep.shrink_to_fit();
            self.shapes.get_mut(h).expect("live").set_transitions(keep);
        }
        let (fs, bs) = self.strs.sweep(|s| s.size());
        let (fb, bb) = self.bigs.sweep(big_size);
        let (fo, bo) = self.objs.sweep(|o| o.size());
        let (fh, bh) = self.shapes.sweep(|s| s.size());
        // Before the atoms, so that the names of a unit go with it.
        let (fu, bu) = self.units.sweep(&mut self.atoms);
        let (fa, ba) = self.atoms.sweep();
        let freed = bs + bb + bo + bh + bu + ba + pruned * SHAPE_TRANSITION;
        self.budget.release(freed);
        self.stats.collections += 1;
        self.stats.freed_strings += fs as u64;
        self.stats.freed_bigints += fb as u64;
        self.stats.freed_objects += fo as u64;
        self.stats.freed_shapes += fh as u64;
        self.stats.freed_atoms += fa as u64;
        self.stats.freed_units += fu as u64;
        self.stats.freed_bytes += freed;
        self.live = self.budget.mem_used();
        self.budget.start_taking();
        self.budget.has_collected();
        self.price = self.price_of_collection();
        self.budget
            .set_soft_limit(self.live.saturating_add(self.price.max(GC_LEAST_GAP)));
        self.due_early = false;
        self.short = false;
        self.frames_out = None;
        self.keep_soft_limit_below_room();
        if self.stress {
            self.budget.set_soft_limit(0);
        }
    }

    fn free_slots(&self) -> [u64; 6] {
        [
            self.strs.free_count(),
            self.bigs.free_count(),
            self.objs.free_count(),
            self.shapes.free_count(),
            self.atoms.free_count(),
            self.units.free_count(),
        ]
    }

    /// Bytes of the free slots of each arena, each slot for as much as the smallest value of its kind.
    fn free_bytes(&self) -> [u64; 6] {
        let [strs, bigs, objs, shapes, atoms, units] = self.free_slots();
        [
            STR_BASE * strs,
            BIG_BASE * bigs,
            OBJ_BASE * objs,
            SHAPE_BASE * shapes,
            ATOM_BASE * atoms,
            UNIT_BASE * units,
        ]
    }

    /// Bytes to allocate between two collections, so that they pay for the second: as many as are alive, whose
    /// values it visits, or as the free slots of one arena, which it visits as well. Not of all together: work that
    /// goes from one kind of value to the next would add to one arena what is free in the others, again and again.
    /// `charge_collection` charges for the others. Of the compiled code it visits only the units, whatever is in
    /// them: a program is not to have more garbage for being long.
    fn price_of_collection(&self) -> u64 {
        self.free_bytes()
            .into_iter()
            .fold(self.live - self.units.extra, u64::max)
    }

    /// An allocation that does not fit stops the run, and a collection cannot run inside one, so the next
    /// collection is due no later than half way from the bytes in use to the limit. Room for the heap is what
    /// the limit leaves after the bytes held outside it.
    fn keep_soft_limit_below_room(&mut self) {
        let (used, room) = (self.budget.mem_used(), self.budget.room());
        let half_way = used + room.div_ceil(2);
        if room > 0 && half_way < self.budget.soft_limit() {
            self.budget.set_soft_limit(half_way);
            self.due_early = true;
        }
    }

    /// Have the next instruction collect if one of the arenas is full and there is no memory to make it larger.
    pub(crate) fn look_at_places(&mut self) {
        let b = &self.budget;
        if self.objs.is_cramped(b) || self.strs.is_cramped(b) || self.shapes.is_cramped(b) || self.bigs.is_cramped(b) {
            self.budget.cramped();
        }
    }

    pub(crate) fn set_mem_limit(&mut self, bytes: u64) {
        self.budget.set_mem_limit(bytes);
        self.keep_soft_limit_below_room();
    }

    /// Account for `bytes` kept outside the heap. They leave less room, so the next collection may be due
    /// earlier.
    pub fn reserve_external(&mut self, bytes: u64) -> Result<(), Trap> {
        self.budget.reserve_external(bytes)?;
        self.keep_soft_limit_below_room();
        Ok(())
    }

    /// A collection costs about what is alive and the free slots. The allocations since the last one paid for it when they
    /// added as much as either was then, which is so as long as the limit is far away. Near the limit
    /// collections come sooner, as they do where `Vm::make_room` asks for one, and the part that was not paid
    /// for is charged here. So are the `roots` that are walked, however soon.
    fn charge_collection(&mut self, roots: u64) -> Result<(), Trap> {
        if self.stress {
            return Ok(());
        }
        self.budget
            .charge_unasked(roots.saturating_sub(GC_FREE_ROOTS) / GC_ROOTS_PER_FUEL)?;
        let free: u64 = self.free_bytes().iter().sum();
        if free > self.price {
            let slots = self.free_slots().iter().sum::<u64>() / GC_FREE_SLOTS_PER_FUEL;
            self.budget
                .charge_unasked((slots as u128 * (free - self.price) as u128 / free as u128) as u64)?;
        }
        let missing = (self.live + self.price).saturating_sub(self.budget.mem_used());
        if missing == 0 || !self.due_early {
            return Ok(());
        }
        let slots = [
            self.strs.slot_count(),
            self.bigs.slot_count(),
            self.objs.slot_count(),
            self.shapes.slot_count(),
            self.atoms.slot_count(),
            self.units.slot_count(),
        ];
        let values: u64 = self.objs.iter().map(|(_, o)| 2 + o.values() as u64).sum();
        let work = GC_SLOT_FUEL * slots.iter().sum::<u64>() + values / GC_VALUES_PER_FUEL;
        self.budget
            .charge_unasked((work as u128 * missing as u128 / self.price.max(1) as u128) as u64)
    }

    /// One round of the ephemeron pass: an entry of a weak collection keeps its value alive only
    /// while its key is alive. Marking a value can make another key alive, so the collector
    /// repeats this until it adds nothing. Weak collections are rare, so this stays out of the
    /// marking loop. Values whose key is not alive yet go to `waiting`.
    #[cold]
    #[inline(never)]
    fn ephemeron_round(
        &self,
        weak_colls: &[Handle<Obj>],
        mut waiting: Option<&mut Waiting>,
        work: &mut Vec<Edge>,
    ) -> bool {
        let before = work.len();
        for &wc in weak_colls {
            if let Some(Obj {
                class: Class::Collection(c),
                ..
            }) = self.objs.get(wc)
            {
                for e in &c.entries {
                    let alive = match e.key {
                        Value::Object(k) => self.objs.is_marked(k),
                        Value::Empty => false,
                        _ => true,
                    };
                    if let (true, Value::Symbol(a)) = (alive, e.key) {
                        self.atoms.mark(a);
                    }
                    if !alive {
                        if let (Some(w), Value::Object(k)) = (&mut waiting, e.key) {
                            if self.is_listed(&mut w.values) && w.last.try_reserve(1).is_ok() {
                                w.add(k, e.val);
                            } else {
                                self.lost.set(true);
                            }
                        }
                        continue;
                    }
                    self.reach_value(work, &e.val);
                }
            }
        }
        work.len() > before
    }

    /// Go on with the values that waited for an object in `reached`.
    #[cold]
    #[inline(never)]
    fn wake(&self, waiting: &mut Waiting, reached: &mut Vec<Handle<Obj>>, work: &mut Vec<Edge>) -> bool {
        let before = work.len();
        for k in reached.drain(..) {
            let mut next = waiting.last.remove(&k.index());
            while let Some(i) = next {
                let (v, before) = waiting.values[i as usize];
                self.reach_value(work, &v);
                next = before;
            }
        }
        work.len() > before
    }

    /// The marking is done: a weak reference whose target was not reached loses it, and so does
    /// a registry cell (which is then due for cleanup, and its registry goes on `dead_registries`
    /// for the machine to queue). A token that was not reached is forgotten. Nothing is freed
    /// here; a held value was marked through its registry, so it outlives the target.
    #[cold]
    #[inline(never)]
    fn clear_dead_targets(&mut self, weak_refs: &[Handle<Obj>], fin_regs: &[Handle<Obj>]) {
        for &w in weak_refs {
            let dead = matches!(
                self.objs.get(w),
                Some(Obj { class: Class::WeakRef { target: Value::Object(t) }, .. }) if !self.objs.is_marked(*t)
            );
            if dead {
                if let Some(Obj {
                    class: Class::WeakRef { target },
                    ..
                }) = self.objs.get_mut(w)
                {
                    *target = Value::Empty;
                }
            }
        }
        for &r in fin_regs {
            let mut cells = match self.objs.get_mut(r) {
                Some(Obj {
                    class: Class::FinReg(f),
                    ..
                }) => std::mem::take(&mut f.cells),
                _ => continue,
            };
            let mut any = false;
            for c in &mut cells {
                for v in [&mut c.target, &mut c.token] {
                    if matches!(v, Value::Object(o) if !self.objs.is_marked(*o)) {
                        *v = Value::Empty;
                        any = true;
                    }
                }
            }
            if let Some(Obj {
                class: Class::FinReg(f),
                ..
            }) = self.objs.get_mut(r)
            {
                f.cells = cells;
                if !any {
                    continue;
                }
                if !f.queued && f.cells.iter().any(|c| c.is_due()) {
                    f.queued = true;
                    self.dead_registries.push(r);
                }
            }
        }
    }

    /// The registries that had a cell die in the last collection and are not yet queued for
    /// cleanup, in the order the collector met them. The machine takes them right after the
    /// collection, before it allocates.
    pub fn take_dead_registries(&mut self) -> Vec<Handle<Obj>> {
        std::mem::take(&mut self.dead_registries)
    }

    /// Entries whose key died are gone with it (their values and handles must not outlive it).
    #[cold]
    #[inline(never)]
    fn clear_dead_weak_entries(&mut self, weak_colls: &[Handle<Obj>]) {
        let (mut freed, mut moved) = (0u64, 0u64);
        for &wc in weak_colls {
            // Out of the object, so that the marks of the others can be read.
            let mut entries = match self.objs.get_mut(wc) {
                Some(Obj {
                    class: Class::Collection(c),
                    ..
                }) => std::mem::take(&mut c.entries),
                _ => continue,
            };
            let mut died = 0;
            for e in &mut entries {
                if matches!(e.key, Value::Object(k) if !self.objs.is_marked(k)) {
                    e.key = Value::Empty;
                    e.val = Value::Empty;
                    died += 1;
                }
            }
            if let Some(Obj {
                class: Class::Collection(c),
                ..
            }) = self.objs.get_mut(wc)
            {
                c.entries = entries;
                c.live -= died;
                // Their places go at once, and those of deleted ones, so that what is left in use follows from what is
                // alive and not from when the collections before this one ran. One whose keys collide waits for the
                // next key it is given.
                if c.ordered.is_none() && c.entries.len() > c.live as usize {
                    let tlen = (4 * (c.live as usize + 1))
                        .max(8)
                        .next_power_of_two()
                        .min(c.table.len());
                    let live = c.entries.iter().filter(|e| !e.key.is_empty());
                    let table = if self.budget.is_real(4 * tlen as u64) {
                        Coll::table_for(live.map(|e| e.hash), tlen)
                    } else {
                        None
                    };
                    if let Some(table) = table {
                        moved += (2 * u64::from(c.live)).saturating_sub(c.entries.len() as u64);
                        let before = c.bytes();
                        c.entries.retain(|e| !e.key.is_empty());
                        move_to_room(&mut c.entries, 0);
                        c.first = 0;
                        c.epoch = c.epoch.wrapping_add(1);
                        c.table = table;
                        freed += before.saturating_sub(c.bytes());
                    }
                }
            }
        }
        self.budget.release(freed);
        if !self.stress {
            // The entries that died paid for as many. If this was the last of the fuel, the next instruction stops the run.
            let _ = self.budget.charge(moved / GC_MOVED_PER_FUEL);
        }
    }

    /// Sum of cost-model bytes over every live cell. Equals `budget.mem_used()`
    /// at all times; tests check that.
    pub fn recount(&self) -> u64 {
        let s: u64 = self.strs.iter().map(|(_, s)| s.size()).sum();
        let g: u64 = self.bigs.iter().map(|(_, b)| big_size(b)).sum();
        let o: u64 = self.objs.iter().map(|(_, o)| o.size()).sum();
        let h: u64 = self.shapes.iter().map(|(_, s)| s.size()).sum();
        s + g + o + h + self.atoms.total_bytes() + self.units.total_bytes()
    }

    /// Bytes of storage that lists hold beyond their length, at the prices of the cost model, which
    /// does not count them. Differs between targets, so for tests only: it must stay in proportion
    /// to what is counted.
    pub fn spare_storage(&self) -> u64 {
        // The price of a short list has the storage of four items in it.
        fn spare<T>(v: &Vec<T>, each: u64) -> u64 {
            each * v
                .capacity()
                .saturating_sub(if v.is_empty() { 0 } else { v.len().max(4) }) as u64
        }
        let of_class = |c: &Class| match c {
            Class::Array { elems, .. } => spare(elems, SLOT_BYTES),
            Class::Env { vars, .. } => spare(vars, SLOT_BYTES),
            Class::Arguments { map, .. } => spare(map, 4),
            Class::ArrayBuffer(b) => spare(&b.data, 1),
            Class::Collection(c) => spare(&c.entries, COLL_ENTRY_BYTES) + spare(&c.table, COLL_SLOT_BYTES),
            Class::Promise(p) => spare(&p.fulfill, REACTION_BYTES) + spare(&p.reject, REACTION_BYTES),
            Class::FinReg(f) => spare(&f.cells, FIN_CELL_BYTES),
            Class::Disposables(d) => spare(&d.items, RESOURCE_BYTES),
            Class::Generator(g) => {
                let queue = g.ag.as_ref().map_or(0, |a| a.queue.capacity() - a.queue.len());
                spare(&g.stack, SLOT_BYTES) + spare(&g.handlers, HANDLER_BYTES) + AGREQ_BYTES * queue as u64
            }
            _ => 0,
        };
        let objs = self
            .objs
            .iter()
            .map(|(_, o)| spare(&o.slots, SLOT_BYTES) + of_class(&o.class));
        let shapes = self
            .shapes
            .iter()
            .map(|(_, s)| spare(&s.keys, SHAPE_KEY) + spare(&s.transitions, SHAPE_TRANSITION));
        let bigs = self.bigs.iter().map(|(_, b)| 4 * b.spare() as u64);
        objs.chain(shapes).chain(bigs).sum()
    }

    /// A hash of observable heap state. Two runs of the same program give the
    /// same value on any platform.
    pub fn fingerprint(&self) -> u64 {
        let mut h = Fnv::default();
        let mut put = |n: u64| h.write(&n.to_le_bytes());
        put(self.strs.len() as u64);
        put(self.bigs.len() as u64);
        put(self.objs.len() as u64);
        put(self.shapes.len() as u64);
        put(self.atoms.len() as u64);
        put(self.budget.mem_used());
        put(self.budget.fuel_used());
        put(self.stats.collections as u64);
        put(self.stats.freed_bytes);
        for (hd, o) in self.objs.iter() {
            put(hd.index() as u64);
            put(o.shape.index() as u64);
            put(o.slots.len() as u64);
            for v in &o.slots {
                match v {
                    Value::Undefined => put(0),
                    Value::Null => put(1),
                    Value::Bool(b) => put(2 + *b as u64),
                    Value::Number(n) => put(n.to_bits()),
                    Value::String(s) => put(1 << 40 | s.index() as u64),
                    Value::BigInt(b) => put(5 << 40 | b.index() as u64),
                    Value::Symbol(a) => put(4 << 40 | a.id() as u64),
                    Value::Object(p) => put(2 << 40 | p.index() as u64),
                    Value::Empty => put(3 << 40),
                }
            }
        }
        h.finish()
    }

    /// Check that no object says it is busy while nothing runs. A registry may wait if it `is_queued`. For tests.
    pub fn check_nothing_runs(&self, is_queued: impl Fn(Handle<Obj>) -> bool) -> Result<(), String> {
        for (h, o) in self.objs.iter() {
            let busy = match &o.class {
                Class::Generator(g) => {
                    let waits = g.ag.as_ref().map_or(0, |a| a.queue.len());
                    let idle = g.ag.as_ref().is_none_or(|a| !a.executing && !a.awaiting_return);
                    g.phase == GenPhase::Running
                        || (idle && waits > 0)
                        || (g.ag.as_ref().is_some_and(|a| a.executing) && g.phase != GenPhase::Suspended)
                }
                Class::FinReg(f) => f.queued != is_queued(h) || f.cells.iter().any(|c| c.is_spent()),
                Class::Disposables(d) => d.in_use > 0 || d.moved_to.is_some() || d.handed,
                Class::Iter { target, kind, .. } => crate::vm::is_helper_running(self, *target, *kind),
                _ => false,
            };
            if busy {
                let class = match &o.class {
                    Class::Generator(g) if g.ag.is_some() => "async generator",
                    Class::Generator(_) => "generator",
                    Class::FinReg(_) => "registry",
                    Class::Disposables(_) => "disposable stack",
                    _ => "iterator helper",
                };
                return Err(format!("the {class} {} is busy", h.index()));
            }
        }
        Ok(())
    }

    /// Check that no live cell points at a freed one. For tests.
    pub fn verify(&self) -> Result<(), String> {
        for (hd, o) in self.objs.iter() {
            if self.shapes.get(o.shape).is_none() {
                return Err(format!("object {hd:?} has a dead shape"));
            }
            if let Some(p) = o.proto {
                if self.objs.get(p).is_none() {
                    return Err(format!("object {hd:?} has a dead prototype"));
                }
            }
            let dead_obj = |p: &Handle<Obj>| self.objs.get(*p).is_none();
            match &o.class {
                Class::Function { env: Some(p), .. } if dead_obj(p) => {
                    return Err(format!("function {hd:?} has a dead scope"))
                }
                Class::Function { code, .. } if !self.units.is_live(*code) => {
                    return Err(format!("function {hd:?} has dead code"))
                }
                Class::RegExp(r) if r.code().is_some_and(|c| !self.units.is_live(c)) => {
                    return Err(format!("the program of {hd:?} is that of dead code"))
                }
                Class::Generator(g) if matches!(g.phase, GenPhase::Start | GenPhase::Suspended) => {
                    if !self.units.is_live(g.code) {
                        return Err(format!("generator {hd:?} waits in dead code"));
                    }
                }
                Class::ModRef { env, .. } if dead_obj(env) => {
                    return Err(format!("import {hd:?} leads to a dead scope"))
                }
                Class::Env { parent: Some(p), .. } if dead_obj(p) => {
                    return Err(format!("environment {hd:?} has a dead parent"))
                }
                Class::Env { vars, .. } => {
                    if vars.iter().any(|v| matches!(v, Value::Object(p) if dead_obj(p))) {
                        return Err(format!("environment {hd:?} holds a dead object"));
                    }
                }
                Class::Array { elems, .. } => {
                    if elems.iter().any(|v| matches!(v, Value::Object(p) if dead_obj(p))) {
                        return Err(format!("array {hd:?} holds a dead object"));
                    }
                }
                Class::Accessor { get, set } if get.iter().chain(set.iter()).any(dead_obj) => {
                    return Err(format!("accessor {hd:?} holds a dead function"));
                }
                _ => {}
            }
            for v in &o.slots {
                match v {
                    Value::String(s) if self.strs.get(*s).is_none() => {
                        return Err(format!("object {hd:?} holds a dead string"))
                    }
                    Value::Object(p) if self.objs.get(*p).is_none() => {
                        return Err(format!("object {hd:?} holds a dead object"))
                    }
                    _ => {}
                }
            }
            if o.slots.len() != self.shape(o.shape).keys.len() {
                return Err(format!("object {hd:?} slots and shape disagree"));
            }
        }
        for (i, e) in self.global_cache.iter().enumerate() {
            if e.epoch == self.layout_epoch {
                let v = self.slot(
                    self.watched[(e.place & GLOBAL_LEXICAL) as usize],
                    (e.place >> 2) as usize,
                );
                if v.is_empty() || format!("{v:?}") != format!("{:?}", e.value) {
                    return Err(format!("the global of atom {i} is {v:?}, and its copy {:?}", e.value));
                }
            }
        }
        for (hd, sh) in self.shapes.iter() {
            if sh.live_keys().count() != sh.len() {
                return Err(format!("shape {hd:?} miscounts its deleted keys"));
            }
            for a in sh.live_keys() {
                if !self.atoms.is_live(a) {
                    return Err(format!("shape {hd:?} names a dead atom"));
                }
            }
            for (_, c) in &sh.transitions {
                if self.shapes.get(*c).is_none() {
                    return Err(format!("shape {hd:?} has a dead transition"));
                }
            }
            if let Some(p) = sh.parent {
                if self.shapes.get(p).is_none() {
                    return Err(format!("shape {hd:?} has a dead parent"));
                }
            }
        }
        for (hd, s) in self.strs.iter() {
            if let StrRepr::Rope { left, right } = &s.repr {
                if self.strs.get(*left).is_none() || self.strs.get(*right).is_none() {
                    return Err(format!("rope {hd:?} has a dead child"));
                }
            }
        }
        self.units.verify(&self.atoms, |o| self.objs.get(o).is_some())
    }
}
