//! The compiled code of a machine, and when it goes.
//!
//! What one text compiled to is a *unit*: the code of the text itself and of its functions, the text, the names
//! it uses and what its sites hold. Any of its code can make functions of the rest, show the text or name a
//! function, so a unit lives and dies as a whole. The heap owns the units and collects them with everything
//! else. A unit is alive while one of its functions is, or a `RegExp` that shares the program of one of its
//! literals, or a unit that was compiled inside it and has records of its scopes, and as long as it is on one
//! of two lists: `Units::running`, from when it is loaded until it has run, and `Units::kept`, for modules,
//! which stay.
//!
//! A function names its code by a place in one table for all units. A place has no generation, so nothing may
//! keep one without keeping the unit alive.

use super::code::{Code, Module, Op};
use super::compile::eval::EvalSite;
use super::{ic, CODE_BASE_BYTES, CODE_OP_BYTES, FIN_ACTION_BYTES, FIN_TABLE_BYTES, SOURCE_CHAR_BYTES};
use crate::arena::{shrink_to_double, Arena, Handle};
use crate::atom::{Atom, AtomTable};
use crate::syntax::{Source, HALF_BYTES};
use crate::value::{exact, Obj, BLOCK};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// A unit beside its lists: its slot, and the blocks of the text and of the short lists.
pub const UNIT_BASE: u64 = 288;
/// The place of a code in the table and in the list of its unit.
const CODE_PLACE_BYTES: u64 = 16;
/// A name in the list of a unit. The atom is counted by its table.
const NAME_BYTES: u64 = 4;
/// A string of the code beside its text, and the handle of a regular expression.
pub(crate) const CODE_STR_BYTES: u64 = 24;
const CODE_RE_BYTES: u64 = 8;
/// A tagged template that was run once, beside its two arrays.
pub(crate) const TEMPLATE_BYTES: u64 = 48;

/// A string of the code of more units than this makes room for its copy first.
pub(crate) const LONG_TEXT: usize = 1024;

/// See the module's documentation.
pub struct Unit {
    /// The places of its codes, in the order they were compiled in: the text itself is the first.
    codes: Box<[u32]>,
    /// The text, for `Function.prototype.toString`.
    pub source: Rc<Source>,
    /// The module the text belongs to, if it is not a script's.
    pub module: Option<u32>,
    /// Its direct calls of `eval`, by the second operand of their `Op::DirectEval`.
    pub evals: Box<[Rc<EvalSite>]>,
    /// The template objects of the tagged templates that have run, by the number of their site in the text: one
    /// object for each site, whatever is called.
    pub templates: BTreeMap<u32, Handle<Obj>>,
    /// The names its code and its declarations use, pinned as long as it lives. One may be there twice.
    names: Box<[Atom]>,
    /// The unit it was compiled inside of, if its own `evals` lead to records of the scopes there. They are
    /// counted once, with the unit that made them.
    pub outer: Option<Handle<Unit>>,
}

/// What a unit is made of, before it has places.
pub struct Parts {
    pub module: Module,
    pub source: Rc<Source>,
    pub origin: Option<u32>,
    pub outer: Option<Handle<Unit>>,
}

impl Parts {
    /// What the unit will count.
    pub fn bytes(&self) -> u64 {
        let m = &self.module;
        let codes: u64 = m.codes.iter().map(|c| code_bytes(c, ic::sites(c))).sum();
        list_bytes(m.names.len(), m.evals.iter(), &self.source, 0) + codes
    }
}

/// Fixed prices and not `size_of`: struct sizes differ between targets, and the cost model must not.
fn code_bytes(c: &Code, cache_sites: usize) -> u64 {
    let block = |n: usize| if n == 0 { 0 } else { BLOCK };
    let tables = c.fin_tables.iter();
    CODE_BASE_BYTES
        + CODE_PLACE_BYTES
        + c.ops.len() as u64 * CODE_OP_BYTES
        + block(c.strs.len())
        + c.strs.iter().map(|s| CODE_STR_BYTES + s.mem_size()).sum::<u64>()
        + block(c.regexps.len())
        + c.regexps.iter().map(|p| CODE_RE_BYTES + p.mem_bytes()).sum::<u64>()
        + exact(c.args_map.len(), 8)
        + block(c.fin_tables.len())
        + tables
            .map(|t| FIN_TABLE_BYTES + t.len() as u64 * FIN_ACTION_BYTES)
            .sum::<u64>()
        + cache_sites as u64 * ic::IC_BYTES
}

/// What a source text counts, while it is compiled and as part of its unit.
pub(super) fn source_bytes(s: &Source) -> u64 {
    s.len() as u64 * SOURCE_CHAR_BYTES + s.halves() as u64 * HALF_BYTES
}

fn list_bytes<'a>(names: usize, evals: impl Iterator<Item = &'a EvalSite>, source: &Source, templates: usize) -> u64 {
    UNIT_BASE
        + names as u64 * NAME_BYTES
        + evals.map(EvalSite::bytes).sum::<u64>()
        + source_bytes(source)
        + templates as u64 * TEMPLATE_BYTES
}

/// The units of a machine and the table of their codes.
#[derive(Default)]
pub struct Units {
    units: Arena<Unit>,
    codes: Vec<Rc<Code>>,
    /// What a free place has: a code of no unit, without a single op.
    nothing: Rc<Code>,
    /// The free places of `codes`. The lowest is used first, so that the end comes free.
    free: BTreeSet<u32>,
    /// Leave the places of freed codes empty (`Heap::stress_gc`), so that a stale one is noticed.
    keep_free: bool,
    /// What all units count beyond `UNIT_BASE`.
    pub(crate) extra: u64,
    /// The units that are being loaded or run, the innermost last.
    pub running: Vec<Handle<Unit>>,
    /// The units that stay.
    pub kept: Vec<Handle<Unit>>,
}

impl Units {
    /// The code at `place`.
    #[inline(always)]
    pub fn code(&self, place: u32) -> &Rc<Code> {
        let code = &self.codes[place as usize];
        debug_assert!(code.unit != Handle::NONE, "the code of a live unit");
        code
    }

    pub fn get(&self, u: Handle<Unit>) -> &Unit {
        self.units.get(u).expect("a live unit")
    }

    /// The place of code number `i` of `u`.
    pub fn place(&self, u: Handle<Unit>, i: u32) -> u32 {
        self.get(u).codes[i as usize]
    }

    /// Whether `place` has a code of a live unit.
    pub fn is_live(&self, place: u32) -> bool {
        self.codes
            .get(place as usize)
            .is_some_and(|c| self.units.get(c.unit).is_some())
    }

    pub fn never_reuse(&mut self) {
        self.keep_free = true;
    }

    pub fn len(&self) -> u32 {
        self.units.len()
    }

    pub fn is_empty(&self) -> bool {
        self.units.is_empty()
    }

    pub fn slot_count(&self) -> u64 {
        self.units.slot_count()
    }

    pub fn free_count(&self) -> u64 {
        self.units.free_count()
    }

    /// Memory for `parts` in the lists here. There is room for `more` units.
    pub(crate) fn make_room(
        &mut self,
        parts: &Parts,
        more: u64,
        budget: &crate::budget::Budget,
    ) -> Result<(), crate::budget::Trap> {
        budget.more(&mut self.codes, parts.module.codes.len())?;
        self.units.make_places(1, || more)
    }

    /// Forget the marks and free nothing.
    pub(crate) fn unmark(&mut self) {
        self.units.unmark();
    }

    /// Give the parts places and make them a unit, which the caller has accounted for. `finish` is the last to
    /// change each code. `make_room` comes first.
    pub fn add(&mut self, parts: Parts, atoms: &mut AtomTable, mut finish: impl FnMut(&mut Code)) -> Handle<Unit> {
        let Parts {
            module: Module { codes, evals, names },
            source,
            origin,
            outer,
        } = parts;
        names.iter().for_each(|&a| atoms.pin(a));
        let places: Box<[u32]> = codes.iter().map(|_| self.free_place()).collect();
        let unit = Unit {
            codes: places.clone(),
            source,
            module: origin,
            outer: outer.filter(|_| !evals.is_empty()),
            evals: evals.into_iter().map(Rc::new).collect(),
            templates: BTreeMap::new(),
            names: names.into(),
        };
        let h = self.units.alloc(unit, || 0).expect("`make_room` was called");
        for (mut c, &place) in codes.into_iter().zip(&*places) {
            c.unit = h;
            c.long_name = c.name.is_some_and(|a| atoms.chars(a).len() > LONG_TEXT);
            for op in &mut c.ops {
                if let Op::Closure(i) | Op::ClassDef(i, _) = op {
                    *i = places[*i as usize];
                }
            }
            finish(&mut c);
            self.codes[place as usize] = Rc::new(c);
        }
        self.extra += self.bytes(self.get(h)) - UNIT_BASE;
        h
    }

    fn free_place(&mut self) -> u32 {
        self.free.pop_first().unwrap_or_else(|| {
            self.codes.push(self.nothing.clone());
            self.codes.len() as u32 - 1
        })
    }

    /// Remember the template object of a site of `u`. The caller accounts for `TEMPLATE_BYTES`.
    pub fn set_template(&mut self, u: Handle<Unit>, site: u32, template: Handle<Obj>) {
        let unit = self.units.get_mut(u).expect("a live unit");
        if unit.templates.insert(site, template).is_none() {
            self.extra += TEMPLATE_BYTES;
        }
    }

    /// Mark `u`: the unit if it was not marked before and refers to something.
    #[inline(always)]
    pub(crate) fn mark(&self, u: Handle<Unit>) -> Option<Handle<Unit>> {
        let unit = self.units.mark(u)?;
        (unit.outer.is_some() || !unit.templates.is_empty()).then_some(u)
    }

    /// Mark the unit of the code at `place`, as `mark` does.
    #[inline(always)]
    pub(crate) fn mark_code(&self, place: u32) -> Option<Handle<Unit>> {
        self.mark(self.codes.get(place as usize)?.unit)
    }

    /// Free the units that were not marked, and unpin their names, which the sweep of the atoms frees next.
    /// Returns how many there were and their bytes.
    pub(crate) fn sweep(&mut self, atoms: &mut AtomTable) -> (u32, u64) {
        let mut bytes = 0;
        for (h, unit) in self.units.iter() {
            if self.units.is_marked(h) {
                continue;
            }
            // The places are cleared below: the size of the unit needs its codes.
            bytes += self.bytes(unit);
            unit.names.iter().for_each(|&a| atoms.unpin(a));
        }
        let mut places = Vec::new();
        for (h, unit) in self.units.iter() {
            if !self.units.is_marked(h) {
                places.extend_from_slice(&unit.codes);
            }
        }
        for &p in &places {
            self.codes[p as usize] = self.nothing.clone();
        }
        if !self.keep_free {
            self.free.extend(&places);
            while self.codes.last().is_some_and(|c| Rc::ptr_eq(c, &self.nothing)) {
                self.codes.pop();
                self.free.remove(&(self.codes.len() as u32));
            }
            shrink_to_double(&mut self.codes);
        }
        let (freed, _) = self.units.sweep(|_| 0);
        self.extra -= bytes - u64::from(freed) * UNIT_BASE;
        (freed, bytes)
    }

    fn bytes(&self, u: &Unit) -> u64 {
        let codes = u.codes.iter().map(|&p| self.code(p));
        codes.map(|c| code_bytes(c, c.ics.len())).sum::<u64>()
            + list_bytes(
                u.names.len(),
                u.evals.iter().map(|e| &**e),
                &u.source,
                u.templates.len(),
            )
    }

    /// What all units count, from what they hold. For tests.
    pub fn total_bytes(&self) -> u64 {
        self.units.iter().map(|(_, u)| self.bytes(u)).sum()
    }

    /// Check that what is counted and what the units refer to is there. For tests.
    pub fn verify(&self, atoms: &AtomTable, is_live: impl Fn(Handle<Obj>) -> bool) -> Result<(), String> {
        let mut pins: BTreeMap<Atom, u32> = BTreeMap::new();
        let mut codes = 0;
        for (h, u) in self.units.iter() {
            codes += u.codes.len();
            for &p in &*u.codes {
                match self.codes.get(p as usize) {
                    Some(c) if c.unit == h => {}
                    _ => return Err(format!("unit {h:?} has lost its code {p}")),
                }
            }
            if u.outer.is_some_and(|o| self.units.get(o).is_none()) {
                return Err(format!("unit {h:?} is inside a dead one"));
            }
            if !u.templates.values().all(|&t| is_live(t)) {
                return Err(format!("unit {h:?} has a dead template object"));
            }
            u.names.iter().for_each(|&a| *pins.entry(a).or_default() += 1);
        }
        if codes != self.codes.iter().filter(|c| !Rc::ptr_eq(c, &self.nothing)).count() {
            return Err("a code without a unit".into());
        }
        if self.extra + u64::from(self.len()) * UNIT_BASE != self.total_bytes() {
            return Err("the units are miscounted".into());
        }
        if self
            .running
            .iter()
            .chain(&self.kept)
            .any(|&u| self.units.get(u).is_none())
        {
            return Err("a dead unit is to be kept".into());
        }
        atoms.verify_pins(&pins)
    }
}
