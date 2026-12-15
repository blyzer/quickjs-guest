//! Inline caches for named property reads and writes.
//!
//! Every `GetProp`, `SetProp` and their fused forms has a site number assigned when its code
//! loads; the site's entry remembers where the last receiver's property was. A hit is the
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
//! * A read may be an own data property, or a data property of the receiver's *direct*
//!   prototype. The prototype case also checks the receiver's `proto` link (not part of its
//!   shape) and the prototype's own shape.
//! * Accessors, `length` (an array and a string wrapper answer it outside their shapes) and
//!   anything on a private shape take the slow path.
//! * A site that keeps missing (an object of a new shape each time) gives up caching, so a
//!   megamorphic site does not pay for fills it never uses.

use super::{Key, Vm, R};
use crate::arena::Handle;
use crate::atom::Atom;
use crate::shape::Shape;
use crate::value::{Obj, Value};
use crate::vm::code::{Code, Op};

/// Bytes charged per site in the memory model (a constant, like the code's own costs).
pub const IC_BYTES: u64 = 64;

/// A site that missed this many times is left uncached.
const GIVE_UP: u8 = 8;

#[derive(Clone, Copy)]
pub struct Ic {
    shape: Option<Handle<Shape>>,
    slot: u32,
    /// For a read answered by the prototype: that object and its shape.
    holder: Option<(Handle<Obj>, Handle<Shape>)>,
    misses: u8,
}

impl Ic {
    pub const NONE: Ic = Ic {
        shape: None,
        slot: 0,
        holder: None,
        misses: 0,
    };
}

/// How many property sites `code` has.
pub fn sites(code: &Code) -> usize {
    code.ops
        .iter()
        .filter(|op| matches!(op, Op::GetProp(..) | Op::SetProp(..)))
        .count()
}

/// Give each property site its own cache entry, in the machine's table.
pub fn assign(code: &mut Code, table: &mut Vec<Ic>) {
    for op in code.ops.iter_mut() {
        if let Op::GetProp(_, ic) | Op::SetProp(_, ic) = op {
            *ic = table.len() as u32;
            table.push(Ic::NONE);
        }
    }
}

impl Vm {
    /// `base.a` at cache site `ic`.
    #[inline(always)]
    pub(super) fn get_prop_ic(&mut self, base: Value, a: Atom, ic: u32) -> R<Value> {
        if let Value::Object(h) = base {
            let e = self.ics[ic as usize];
            if e.shape == Some(self.heap.shape_of(h)) {
                match e.holder {
                    None => {
                        self.heap.budget.charge(1)?;
                        return Ok(self.heap.slot(h, e.slot as usize));
                    }
                    Some((p, ps)) => {
                        if self.heap.proto_of(h) == Some(p) && self.heap.shape_of(p) == ps {
                            self.heap.budget.charge(1)?;
                            self.heap.budget.charge(1)?;
                            return Ok(self.heap.slot(p, e.slot as usize));
                        }
                    }
                }
            }
            return self.get_prop_miss(h, base, a, ic);
        }
        self.get_value(base, Key::Atom(a))
    }

    #[inline(never)]
    fn get_prop_miss(&mut self, h: Handle<Obj>, base: Value, a: Atom, ic: u32) -> R<Value> {
        let i = ic as usize;
        if self.ics[i].misses < GIVE_UP && a != self.atoms.length {
            self.ics[i].misses += 1;
            let sh = self.heap.shape_of(h);
            if self.heap.shape(sh).shared {
                if let Some((idx, fl)) = self.heap.find_own(h, a) {
                    if !fl.accessor() {
                        self.ics[i].shape = Some(sh);
                        self.ics[i].slot = idx as u32;
                        self.ics[i].holder = None;
                    }
                } else if let Some(p) = self.heap.proto_of(h) {
                    let ps = self.heap.shape_of(p);
                    if self.heap.shape(ps).shared {
                        if let Some((idx, fl)) = self.heap.find_own(p, a) {
                            if !fl.accessor() {
                                self.ics[i].shape = Some(sh);
                                self.ics[i].slot = idx as u32;
                                self.ics[i].holder = Some((p, ps));
                            }
                        }
                    }
                }
            }
        }
        self.get_obj(h, Key::Atom(a), base)
    }

    /// `base.a = v` at cache site `ic`.
    #[inline(always)]
    pub(super) fn put_prop_ic(&mut self, base: Value, a: Atom, v: Value, ic: u32, strict: bool) -> R<()> {
        if let Value::Object(h) = base {
            let e = self.ics[ic as usize];
            if e.shape == Some(self.heap.shape_of(h)) {
                // An own writable data property: one unit for the object visited and one for the
                // store, as `set_obj` and `heap.set` charge.
                self.heap.budget.charge(1)?;
                self.heap.budget.charge(1)?;
                self.heap.set_slot(h, e.slot as usize, v);
                return Ok(());
            }
            return self.put_prop_miss(h, base, a, v, ic, strict);
        }
        self.put_value(base, Key::Atom(a), v, strict)
    }

    #[inline(never)]
    fn put_prop_miss(&mut self, h: Handle<Obj>, base: Value, a: Atom, v: Value, ic: u32, strict: bool) -> R<()> {
        let i = ic as usize;
        if self.ics[i].misses < GIVE_UP && a != self.atoms.length {
            self.ics[i].misses += 1;
            let sh = self.heap.shape_of(h);
            if self.heap.shape(sh).shared {
                if let Some((idx, fl)) = self.heap.find_own(h, a) {
                    if !fl.accessor() && fl.writable() {
                        self.ics[i].shape = Some(sh);
                        self.ics[i].slot = idx as u32;
                        self.ics[i].holder = None;
                    }
                }
            }
        }
        self.put_value(base, Key::Atom(a), v, strict)
    }
}
