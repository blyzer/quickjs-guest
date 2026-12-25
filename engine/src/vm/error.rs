//! What an Error object carries besides its properties: the `stack` accessor of `Error.prototype`,
//! the `cause` option, and `Error.isError`.
//!
//! The trace is the names of the calls that were running when the error was made, innermost first.
//! It has no line numbers: compiled code does not keep source positions.

use super::desc::Desc;
use super::realm::HIDDEN;
use super::{Argv, Key, Vm, R};
use crate::arena::Handle;
use crate::budget::Budget;
use crate::chars::{Chars, EXCERPT};
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Str, Value};

/// How many calls a trace lists, as in QuickJS.
const MAX_TRACE: usize = 10;

impl Vm {
    /// The class of a new error: `Class::Error` with the trace of the calls running now.
    pub(super) fn error_class(&mut self) -> R<Class> {
        Ok(Class::Error(self.trace()?))
    }

    fn trace(&mut self) -> R<Option<Handle<Str>>> {
        if self.frames.is_empty() {
            return Ok(None);
        }
        // A name can be as long as any string. Only its start is shown, so a trace never needs much memory.
        let named = |f: &super::Frame| f.code.name.map_or(0, |a| self.heap.atom_chars(a).len().min(EXCERPT));
        let len: usize = self.frames.iter().rev().take(MAX_TRACE).map(|f| 20 + named(f)).sum();
        self.heap.budget.charge(Budget::copy_fuel(len as u64))?;
        let mut out: Vec<u16> = Vec::with_capacity(len);
        for f in self.frames.iter().rev().take(MAX_TRACE) {
            out.extend("    at ".encode_utf16());
            match f.code.name {
                _ if f.code.is_program => out.extend("<eval>".encode_utf16()),
                Some(a) if !self.heap.atom_chars(a).is_empty() => {
                    out.extend(self.heap.atom_chars(a).excerpt().encode_utf16())
                }
                _ => out.extend("<anonymous>".encode_utf16()),
            }
            out.push(0x0a);
        }
        Ok(Some(self.heap.new_str(Chars::from_vec(out))?))
    }

    /// `InstallErrorCause(o, options)`.
    pub(super) fn install_cause(&mut self, o: Handle<Obj>, options: Value) -> R<()> {
        if let Value::Object(h) = options {
            let cause = Key::Atom(self.heap.intern_permanent("cause")?);
            if self.has_property(h, cause)? {
                let c = self.get_obj(h, cause, options)?;
                self.define_data(o, cause, c, HIDDEN)?;
            }
        }
        Ok(())
    }

    pub(super) fn install_error_extras(&mut self, error: Handle<Obj>) -> R<()> {
        self.method(error, "isError", 1, is_error)?;
        let get = self.native("get stack", 0, stack_get, false)?;
        let set = self.native("set stack", 1, stack_set, false)?;
        let k = Key::Atom(self.heap.intern_permanent("stack")?);
        let proto = self.realm.error_proto;
        self.define_accessor_prop(proto, k, Some(get), Some(set), PropFlags(PropFlags::CONFIGURABLE))?;
        Ok(())
    }
}

/// `Error.isError(v)`.
fn is_error(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    Ok(Value::Bool(
        matches!(v, Value::Object(h) if matches!(vm.heap.class(h), Class::Error(_))),
    ))
}

fn stack_get(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let Value::Object(h) = this else {
        return Err(vm.type_error("Error.prototype.stack getter called on a non-object"));
    };
    match vm.heap.class(h) {
        Class::Error(Some(s)) => Ok(Value::String(*s)),
        Class::Error(None) => vm.new_str(""),
        _ => Ok(Value::Undefined),
    }
}

/// `SetterThatIgnoresPrototypeProperties(this, %Error.prototype%, "stack", v)`, for a string `v`.
fn stack_set(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let Value::Object(h) = this else {
        return Err(vm.type_error("Error.prototype.stack setter called on a non-object"));
    };
    let v = vm.arg(args, 0);
    if !matches!(v, Value::String(_)) {
        return Err(vm.type_error("the stack of an error must be a string"));
    }
    if h == vm.realm.error_proto {
        return Err(vm.type_error("Cannot assign to the stack of Error.prototype"));
    }
    let k = Key::Atom(vm.heap.intern_permanent("stack")?);
    if vm.own_prop(h, k)?.is_none() {
        vm.define_or_throw(h, k, &Desc::data(v, PropFlags::DEFAULT))?;
    } else {
        vm.put_value(this, k, v, true)?;
    }
    Ok(Value::Undefined)
}
