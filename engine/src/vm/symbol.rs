//! `Symbol`: the constructor-less function, the global registry, the well-known symbols,
//! and `Symbol.prototype`. A symbol is a unique atom, so it is also a property key.

use super::{Argv, Key, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::atom::Atom;
use crate::budget::Budget;
use crate::chars::Chars;
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Configurable only: how the spec marks accessors and `@@` properties on built-ins.
pub(super) const CONFIG: PropFlags = PropFlags(PropFlags::CONFIGURABLE);

/// Bytes of a symbol in the registry, for its places in both tables.
const REGISTERED_BYTES: u64 = 80;

/// The symbols `Symbol.for` made, by their keys. They are permanent atoms, so the registry never dangles.
#[derive(Default)]
pub(crate) struct Registry {
    by_key: BTreeMap<Chars, Atom>,
    symbols: BTreeSet<Atom>,
}

impl Registry {
    /// What it counts outside the heap.
    pub(crate) fn lasting_bytes(&self) -> u64 {
        REGISTERED_BYTES * self.by_key.len() as u64
    }

    pub(crate) fn contains(&self, a: Atom) -> bool {
        self.symbols.contains(&a)
    }
}

impl Vm {
    pub(super) fn install_symbol(&mut self) -> R<()> {
        let sp = self.realm.symbol_proto;
        let symbol = self.constructor("Symbol", 0, symbol_ctor, sp)?;
        self.mark_lazy(symbol);
        self.method(symbol, "for", 1, symbol_for)?;
        self.method(symbol, "keyFor", 1, symbol_key_for)?;

        let w = self.realm.sym;
        for (name, atom) in [
            ("asyncIterator", w.async_iterator),
            ("hasInstance", w.has_instance),
            ("isConcatSpreadable", w.is_concat_spreadable),
            ("iterator", w.iterator),
            ("match", w.match_),
            ("matchAll", w.match_all),
            ("replace", w.replace),
            ("search", w.search),
            ("species", w.species),
            ("split", w.split),
            ("toPrimitive", w.to_primitive),
            ("toStringTag", w.to_string_tag),
            ("unscopables", w.unscopables),
            ("dispose", w.dispose),
            ("asyncDispose", w.async_dispose),
        ] {
            let a = self.heap.intern_permanent(name)?;
            self.heap
                .define(symbol, a, Value::Symbol(atom), PropFlags::FROZEN_HIDDEN)?;
        }

        self.method(sp, "toString", 0, symbol_to_string)?;
        self.method(sp, "valueOf", 0, symbol_value_of)?;
        let description = self.atoms_description()?;
        self.getter(sp, Key::Atom(description), "description", symbol_description)?;
        let tp = self.native("[Symbol.toPrimitive]", 1, symbol_value_of, false)?;
        self.heap.define(sp, w.to_primitive, Value::Object(tp), CONFIG)?;
        let tag = self.new_str("Symbol")?;
        self.heap.define(sp, w.to_string_tag, tag, CONFIG)?;

        // Function.prototype[@@hasInstance]
        let hi = self.native("[Symbol.hasInstance]", 1, function_has_instance, false)?;
        let fp = self.realm.function_proto;
        self.heap
            .define(fp, w.has_instance, Value::Object(hi), PropFlags::FROZEN_HIDDEN)?;
        self.realm.default_has_instance = Value::Object(hi);
        Ok(())
    }

    fn atoms_description(&mut self) -> R<Atom> {
        Ok(self.heap.intern_permanent("description")?)
    }

    /// An accessor property with only a getter, named `get <name>`, configurable.
    pub(super) fn getter(&mut self, target: Handle<Obj>, key: Key, name: &str, f: NativeFn) -> R<Handle<Obj>> {
        let g = self.native(&format!("get {name}"), 0, f, false)?;
        self.define_accessor_prop(target, key, Some(g), None, CONFIG)?;
        Ok(g)
    }

    /// `thisSymbolValue`: a symbol, or a wrapper object around one.
    fn this_symbol(&mut self, this: Value) -> R<Atom> {
        match this {
            Value::Symbol(a) => Ok(a),
            Value::Object(h) => match self.heap.class(h) {
                Class::Primitive(Value::Symbol(a)) => Ok(*a),
                _ => Err(self.type_error("not a symbol")),
            },
            _ => Err(self.type_error("not a symbol")),
        }
    }

    /// `Symbol(desc)` text: `Symbol(desc)`.
    pub(super) fn symbol_descriptive_string(&mut self, a: Atom) -> R<Value> {
        let d = self.heap.atoms.symbol_description(a).cloned();
        let d = d.unwrap_or_else(Chars::empty);
        self.heap.budget.charge(1)?;
        let parts = [&Chars::from_text("Symbol("), &d, &Chars::from_text(")")];
        Ok(Value::String(self.join_in_room(&parts)?))
    }
}

fn symbol_ctor(vm: &mut Vm, _this: Value, args: Argv, construct: bool) -> R<Value> {
    vm.take_new_target(construct);
    if construct {
        return Err(vm.type_error("Symbol is not a constructor"));
    }
    let d = vm.arg(args, 0);
    let desc: Option<Chars> = if matches!(d, Value::Undefined) {
        None
    } else {
        let s = vm.to_string(d)?;
        let text = vm.flat_in_room(s)?;
        vm.room_beside(Value::String(s), text.byte_size());
        // The symbol counts the text as its own, so it costs what a new string of that size does.
        vm.heap.budget.charge(Budget::alloc_fuel(text.byte_size()) - 1)?;
        Some(text)
    };
    let a = vm.heap.new_symbol(desc.as_ref(), false)?;
    Ok(Value::Symbol(a))
}

fn symbol_for(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let k = vm.to_string(vm.arg(args, 0))?;
    let key: Chars = vm.flat_in_room(k)?;
    // The table compares the key with one other at each step down, and may read all of it each time.
    let steps = 1 + (vm.symbol_registry.by_key.len() + 1).ilog2() as u64;
    vm.heap
        .budget
        .charge(1 + steps * (1 + Budget::copy_fuel(key.len() as u64)))?;
    if let Some(&a) = vm.symbol_registry.by_key.get(&key) {
        return Ok(Value::Symbol(a));
    }
    // Registered symbols are permanent: the registry must never lose one. The atom table counts the
    // description.
    vm.room_beside(Value::String(k), key.byte_size());
    vm.heap.reserve_external(REGISTERED_BYTES)?;
    let a = vm.heap.new_symbol(Some(&key), true)?;
    vm.symbol_registry.by_key.insert(key, a);
    vm.symbol_registry.symbols.insert(a);
    Ok(Value::Symbol(a))
}

fn symbol_key_for(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let Value::Symbol(a) = vm.arg(args, 0) else {
        let what = vm.describe(vm.arg(args, 0));
        return Err(vm.type_error(&format!("{what} is not a symbol")));
    };
    vm.heap.budget.charge(1)?;
    if !vm.symbol_registry.contains(a) {
        return Ok(Value::Undefined);
    }
    let d = vm
        .heap
        .atoms
        .symbol_description(a)
        .cloned()
        .unwrap_or_else(Chars::empty);
    Ok(Value::String(vm.new_str_in_room(d)?))
}

fn symbol_to_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let a = vm.this_symbol(this)?;
    vm.symbol_descriptive_string(a)
}

fn symbol_value_of(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let a = vm.this_symbol(this)?;
    Ok(Value::Symbol(a))
}

fn symbol_description(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let a = vm.this_symbol(this)?;
    match vm.heap.atoms.symbol_description(a).cloned() {
        Some(d) => Ok(Value::String(vm.new_str_in_room(d)?)),
        None => Ok(Value::Undefined),
    }
}

fn function_has_instance(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    Ok(Value::Bool(vm.ordinary_has_instance(this, v)?))
}
