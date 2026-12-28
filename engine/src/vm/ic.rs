//! Inline caches for named property reads and writes.
//!
//! Every `GetProp`, `SetProp` and their fused forms has a site number assigned when its code
//! loads; the site's entry remembers where the last receivers' property was. A hit is the
//! same answer the slow path would give, found without a hash lookup, and it charges the same
//! fuel (one unit per object visited, plus the one `heap.set` charges for a write), so a cache
//! never changes a result, a limit or a fuel total.
//!
//! What is cached, and why it stays valid:
//!
//! * The key is the receiver's **shape**. A *shared* shape is immutable: adding a key moves the
//!   object to a child shape, and changing attributes or deleting moves it to a private shape.
//!   So "this shape, this atom, this slot" can never go stale. A private (dictionary) shape is
//!   edited in place, so it is never cached.
//! * A shape handle carries a generation, so the handle of a collected shape never equals the
//!   handle of a new one that reuses its arena slot.
//! * A read may be an own data property, or a data property further up the prototype chain, and a
//!   write may add a property that nothing on the chain keeps from being added. Such an entry also
//!   checks the receiver's `proto` link (not part of its shape). The objects on the chain are
//!   *watched* (`Heap::watch_chain`): whatever changes the keys, the flags or the prototype of one of
//!   them moves `Heap::chain_epoch`, and an entry of an older epoch is not used.
//! * A primitive receiver has no shape: the entry is known by the prototype of its type.
//! * The values of the global object have copies. A write site for a shape of that object has its slot with
//!   `GLOBAL_SHAPE`, which no object has: the write then ends in `Heap::set_slot_and_copy`.
//! * Accessors, `length` (an array and a string wrapper answer it outside their shapes), and chains
//!   with an object that answers names outside its shape (`Vm::look`) take the slow path.
//! * A site that keeps missing (an object of a new shape each time) gives up caching, so a
//!   megamorphic site does not pay for fills it never uses.

use super::{Key, Vm, R};
use crate::arena::Handle;
use crate::atom::Atom;
use crate::heap::Heap;
use crate::shape::{PropFlags, Shape};
use crate::value::{Class, Obj, Value};
use crate::vm::code::{Code, Op};
use std::cell::Cell;

/// Bytes charged per site in the memory model (a constant, like the code's own costs).
pub const IC_BYTES: u64 = 64;

/// What a write site adds to the slot when its shape is one of the global object's.
const GLOBAL_SHAPE: u32 = 1 << 31;

/// A site that missed this many times is left uncached.
const GIVE_UP: u8 = 8;
/// The slot of an entry for a write that adds the property.
const ADDS: u32 = u32::MAX;
/// Longer prototype chains are not cached.
const LONG_CHAIN: u8 = 16;

/// Where the property is for one kind of receiver.
#[derive(Clone, Copy, Debug)]
struct Way {
    /// `NONE` for a primitive receiver.
    shape: Handle<Shape>,
    slot: u32,
    /// `NONE` for an own property. Else the prototype of the receiver, and the object that has the property.
    proto: Handle<Obj>,
    holder: Handle<Obj>,
}

impl Way {
    const NONE: Way = Way {
        shape: Handle::NONE,
        slot: 0,
        proto: Handle::NONE,
        holder: Handle::NONE,
    };
}

#[derive(Clone, Copy, Debug)]
pub struct Ic {
    /// The last kind of receiver, and the one before.
    ways: [Way; 2],
    /// The `Heap::chain_epoch` of what they say of prototype chains.
    epoch: u32,
    /// How many objects each visits.
    visits: [u8; 2],
    misses: u8,
}

impl Ic {
    pub const NONE: Ic = Ic {
        ways: [Way::NONE; 2],
        epoch: 0,
        visits: [0; 2],
        misses: 0,
    };

    fn add(&mut self, way: Way, visits: u8) {
        self.ways = [way, self.ways[0]];
        self.visits = [visits, self.visits[0]];
    }

    /// Forget what an older epoch said, and count the miss if that was not the reason for it.
    fn start_fill(&mut self, epoch: u32) {
        let old = self.epoch != epoch;
        self.epoch = epoch;
        let mut stale = false;
        for w in &mut self.ways {
            if old && (w.proto != Handle::NONE || w.slot == ADDS) {
                *w = Way::NONE;
                stale = true;
            }
        }
        self.misses += u8::from(!stale);
    }
}

/// How many property sites `code` has.
pub fn sites(code: &Code) -> usize {
    code.ops
        .iter()
        .filter(|op| matches!(op, Op::GetProp(..) | Op::SetProp(..)))
        .count()
}

/// Give each property site its own cache entry, in the code itself.
pub fn assign(code: &mut Code) {
    let mut n = 0;
    for op in code.ops.iter_mut() {
        if let Op::GetProp(_, ic) | Op::SetProp(_, ic) = op {
            *ic = n;
            n += 1;
        }
    }
    code.ics = vec![Cell::new(Ic::NONE); n as usize].into();
}

impl Heap {
    /// The value of the property that the cache names and how many objects were visited, which the caller charges.
    /// `Empty` where the slow way has to look.
    #[inline(always)]
    pub(super) fn prop_hit(&self, base: &Value, ic: &Cell<Ic>) -> (Value, u64) {
        const MISS: (Value, u64) = (Value::Empty, 0);
        let Value::Object(h) = *base else {
            return MISS;
        };
        let e = ic.get();
        let w = e.ways[0];
        let Some(o) = self.live(h) else {
            return MISS;
        };
        if o.shape != w.shape {
            return MISS;
        }
        if w.proto == Handle::NONE {
            return match o.slots.get(w.slot as usize) {
                Some(v) => (*v, 1),
                None => MISS,
            };
        }
        if o.proto != Some(w.proto) || e.epoch != self.chain_epoch {
            return MISS;
        }
        match self.live(w.holder).and_then(|p| p.slots.get(w.slot as usize)) {
            Some(v) => (*v, u64::from(e.visits[0])),
            None => MISS,
        }
    }

    /// Store in the own writable data property that the cache names. False, with nothing charged or written, where the
    /// slow way has to look.
    #[inline(always)]
    pub(super) fn prop_store(&mut self, base: &Value, v: &Value, ic: &Cell<Ic>) -> bool {
        let Value::Object(h) = *base else {
            return false;
        };
        // No object has the slot `ADDS`, or one with `GLOBAL_SHAPE`.
        let w = ic.get().ways[0];
        self.slot_store(h, w.shape, w.slot, v)
    }
}

impl Vm {
    /// `base.a` at cache site `ic`, after `prop_hit` if `base` is an object.
    #[inline(never)]
    pub(super) fn get_prop_ic(&mut self, base: Value, a: Atom, ic: &Cell<Ic>) -> R<Value> {
        if let Value::Object(h) = base {
            return self.get_prop_miss(h, base, a, ic);
        }
        self.get_prop_primitive(base, a, ic)
    }

    fn get_prop_miss(&mut self, h: Handle<Obj>, base: Value, a: Atom, ic: &Cell<Ic>) -> R<Value> {
        // As in `prop_hit`, for the other way.
        let (o, e) = (self.heap.obj(h), ic.get());
        let w = e.ways[1];
        if o.shape == w.shape {
            if w.proto == Handle::NONE {
                let v = o.slots[w.slot as usize];
                self.heap.budget.charge_one()?;
                return Ok(v);
            }
            if o.proto == Some(w.proto) && e.epoch == self.heap.chain_epoch {
                self.heap.budget.charge_each(u64::from(e.visits[1]))?;
                return Ok(self.heap.obj(w.holder).slots[w.slot as usize]);
            }
        }
        if e.misses < GIVE_UP {
            self.fill_read(h, a, ic, false);
        }
        self.get_obj(h, Key::Atom(a), base)
    }

    /// `base.a` where `base` is no object: a method of its prototype as a rule.
    #[inline(never)]
    fn get_prop_primitive(&mut self, base: Value, a: Atom, ic: &Cell<Ic>) -> R<Value> {
        let proto = match base {
            Value::String(s) if a == self.atoms.length => return Ok(Value::Number(f64::from(self.heap.str_len(s)))),
            Value::String(_) => self.realm.string_proto,
            Value::Number(_) => self.realm.number_proto,
            Value::Bool(_) => self.realm.boolean_proto,
            _ => return self.get_value(base, Key::Atom(a)),
        };
        let e = ic.get();
        if e.epoch == self.heap.chain_epoch {
            for (w, visits) in e.ways.iter().zip(e.visits) {
                if w.shape == Handle::NONE && w.proto == proto {
                    self.heap.budget.charge_each(u64::from(visits))?;
                    return Ok(self.heap.slot(w.holder, w.slot as usize));
                }
            }
        }
        if e.misses < GIVE_UP {
            self.fill_read(proto, a, ic, true);
        }
        self.get_value(base, Key::Atom(a))
    }

    /// Remember where the receiver `h` has `a`, or, if `primitive`, a primitive value with the prototype `h`.
    fn fill_read(&mut self, h: Handle<Obj>, a: Atom, ic: &Cell<Ic>, primitive: bool) {
        let mut e = ic.get();
        e.start_fill(self.heap.chain_epoch);
        let shape = self.heap.shape_of(h);
        // The place on a prototype is good for one epoch, and the last one does not end.
        let known = if primitive {
            self.heap.chain_epoch != u32::MAX
        } else {
            self.heap.shape(shape).shared
        };
        if a != self.atoms.length && known {
            if let Some((visits, Some((holder, slot, flags)))) = self.look(h, a) {
                if !flags.accessor() {
                    let proto = if primitive {
                        Some(h)
                    } else {
                        self.heap.proto_of(h).filter(|_| holder != h)
                    };
                    self.watch(proto, holder);
                    let way = Way {
                        shape: if primitive { Handle::NONE } else { shape },
                        slot: slot as u32,
                        proto: proto.unwrap_or_default(),
                        holder,
                    };
                    e.add(way, visits);
                }
            }
        }
        ic.set(e);
    }

    /// Where the chain from `h` has `a`, if anywhere, and how many objects a lookup visits. `None` if one of them can
    /// answer for a name that is not in its shape, or if there are many. Typed arrays do so for numbers, and one can have the
    /// shape and the prototype of another object, so such a name is only cached as an own property.
    #[allow(clippy::type_complexity)]
    fn look(&self, h: Handle<Obj>, a: Atom) -> Option<(u8, Option<(Handle<Obj>, usize, PropFlags)>)> {
        let mut cur = h;
        for visits in 1..=LONG_CHAIN {
            if matches!(self.heap.class(cur), Class::Proxy { .. } | Class::Namespace(_)) {
                return None;
            }
            if let Some((slot, flags)) = self.heap.find_own(cur, a) {
                return Some((visits, Some((cur, slot, flags))));
            }
            if visits == 1 && (self.may_be_numeric(a) || self.heap.chain_epoch == u32::MAX) {
                return None;
            }
            match self.heap.proto_of(cur) {
                Some(p) => cur = p,
                None => return Some((visits, None)),
            }
        }
        None
    }

    /// Watch the objects from `from` up the chain to `last`, or to its end.
    fn watch(&mut self, from: Option<Handle<Obj>>, last: Handle<Obj>) {
        let mut next = from;
        while let Some(o) = next {
            self.heap.watch_chain(o);
            next = self.heap.proto_of(o).filter(|_| o != last);
        }
    }

    /// `base.a = v` at cache site `ic`, after `prop_store` if `base` is an object.
    #[inline(never)]
    pub(super) fn put_prop_ic(&mut self, base: Value, a: Atom, v: Value, ic: &Cell<Ic>, strict: bool) -> R<()> {
        if let Value::Object(h) = base {
            return self.put_prop_miss(h, base, a, v, ic, strict);
        }
        self.put_value(base, Key::Atom(a), v, strict)
    }

    fn put_prop_miss(&mut self, h: Handle<Obj>, base: Value, a: Atom, v: Value, ic: &Cell<Ic>, strict: bool) -> R<()> {
        let e = ic.get();
        let o = self.heap.obj(h);
        let shape = o.shape;
        let mut adds = false;
        if o.extensible && matches!(o.class, Class::Ordinary) && e.epoch == self.heap.chain_epoch {
            let proto = o.proto.unwrap_or_default();
            for (w, visits) in e.ways.iter().zip(e.visits) {
                if w.slot == ADDS && w.shape == shape && w.proto == proto {
                    if let Some(to) = self.heap.next_shape(shape, a) {
                        // The objects `set_obj` visits, and one for `define`.
                        self.heap.budget.charge_each(u64::from(visits) + 1)?;
                        return Ok(self.heap.add_known(h, to, v)?);
                    }
                    adds = true;
                }
            }
        }
        let w = e.ways[1];
        if self.heap.slot_store(h, w.shape, w.slot, &v) {
            return Ok(());
        }
        for w in e.ways {
            if w.shape == shape && w.slot != ADDS && w.slot & GLOBAL_SHAPE != 0 && self.heap.budget.spend(2) {
                self.heap.set_slot_and_copy(h, a, (w.slot & !GLOBAL_SHAPE) as usize, v);
                return Ok(());
            }
        }
        if !adds && e.misses < GIVE_UP {
            adds = self.fill_write(h, a, ic);
        }
        self.put_value(base, Key::Atom(a), v, strict)?;
        if adds {
            self.heap.remember_added(shape, a, h);
        }
        Ok(())
    }

    /// Remember what a write of `a` to `h` does. True if it adds the property and runs no script.
    fn fill_write(&mut self, h: Handle<Obj>, a: Atom, ic: &Cell<Ic>) -> bool {
        let mut e = ic.get();
        e.start_fill(self.heap.chain_epoch);
        let mut adds = false;
        let shape = self.heap.shape_of(h);
        let global = self.heap.shape(shape).global;
        if a != self.atoms.length && self.heap.shape(shape).shared {
            match self.look(h, a) {
                Some((visits, Some((holder, slot, flags)))) if holder == h => {
                    if !flags.accessor() && flags.writable() {
                        let way = Way {
                            shape,
                            slot: slot as u32 | if global { GLOBAL_SHAPE } else { 0 },
                            ..Way::NONE
                        };
                        e.add(way, visits);
                    }
                }
                Some((visits, found)) if found.is_none_or(|(_, _, f)| !f.accessor() && f.writable()) => {
                    let o = self.heap.obj(h);
                    if o.extensible && matches!(o.class, Class::Ordinary) && !global {
                        let proto = o.proto;
                        let holder = found.map_or(Handle::NONE, |f| f.0);
                        self.watch(proto, holder);
                        let way = Way {
                            shape,
                            slot: ADDS,
                            proto: proto.unwrap_or_default(),
                            holder,
                        };
                        e.add(way, visits);
                        adds = true;
                    }
                }
                _ => {}
            }
        }
        ic.set(e);
        adds
    }

    /// The property `a: v` of an object literal.
    #[inline(never)]
    pub(super) fn init_prop(&mut self, o: Handle<Obj>, a: Atom, v: Value) -> R<()> {
        let shape = self.heap.shape_of(o);
        if let Some(to) = self.heap.next_shape(shape, a) {
            self.heap.budget.charge_one()?;
            return Ok(self.heap.add_known(o, to, v)?);
        }
        let key = self.key_of_atom(a);
        self.define_data(o, key, v, PropFlags::DEFAULT)?;
        self.heap.remember_added(shape, a, o);
        Ok(())
    }
}
