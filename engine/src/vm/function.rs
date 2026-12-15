//! `Function.prototype`: `bind` and `toString`.

use super::{Argv, Key, Vm, R};
use crate::arena::Handle;
use crate::chars::Chars;
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Value};

impl Vm {
    pub(super) fn install_function(&mut self, _function: Handle<Obj>) -> R<()> {
        let fp = self.realm.function_proto;
        self.method(fp, "bind", 1, bind)?;
        self.method(fp, "toString", 0, to_string)?;
        let c = PropFlags(PropFlags::CONFIGURABLE);
        self.heap.define(fp, self.atoms.length, Value::Number(0.0), c)?;
        let empty = self.heap.new_str_from("")?;
        self.heap.define(fp, self.atoms.name, Value::String(empty), c)?;
        // `caller` and `arguments` are accessors that throw, shared by every strict function:
        // %ThrowTypeError%, whose own `length` and `name` cannot change and which is not extensible.
        let thrower = self.native("", 0, throw_type_error, false)?;
        self.heap
            .define(thrower, self.atoms.length, Value::Number(0.0), PropFlags::FROZEN_HIDDEN)?;
        let name = self.heap.new_str_from("")?;
        self.heap
            .define(thrower, self.atoms.name, Value::String(name), PropFlags::FROZEN_HIDDEN)?;
        self.heap.set_extensible(thrower, false);
        self.realm.thrower = Value::Object(thrower);
        for key in ["caller", "arguments"] {
            let a = self.heap.intern_permanent(key)?;
            self.heap
                .define_accessor(fp, a, Some(thrower), Some(thrower), PropFlags(PropFlags::CONFIGURABLE))?;
        }
        Ok(())
    }
}

/// %ThrowTypeError%.
fn throw_type_error(vm: &mut Vm, _: Value, _: Argv, _: bool) -> R<Value> {
    Err(vm.type_error(
        "'caller', 'callee', and 'arguments' properties may not be accessed on strict mode functions or the arguments objects for calls to them",
    ))
}

/// `Function.prototype.bind`.
fn bind(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let Value::Object(target) = this else {
        return Err(vm.type_error("Bind must be called on a function"));
    };
    if !vm.is_callable(this) {
        return Err(vm.type_error("Bind must be called on a function"));
    }
    let all = vm.args_vec(args);
    let bound_this = all.first().copied().unwrap_or(Value::Undefined);
    let bound_args: Vec<Value> = all.get(1..).unwrap_or(&[]).to_vec();
    let nbound = bound_args.len() as f64;
    let proto = vm.heap.proto_of(target);
    let f = vm.heap.new_object_of(
        proto,
        Class::Bound {
            target,
            this: bound_this,
            args: bound_args,
        },
    )?;
    vm.with_root(Value::Object(f), |vm| {
        // length: the target's, less the arguments already bound.
        let mut len = 0.0;
        if vm.own_prop(target, Key::Atom(vm.atoms.length))?.is_some() {
            if let Value::Number(n) = vm.get_obj(target, Key::Atom(vm.atoms.length), this)? {
                len = if n == f64::INFINITY {
                    f64::INFINITY
                } else if n == f64::NEG_INFINITY || n.is_nan() {
                    0.0
                } else {
                    (n.trunc() - nbound).max(0.0)
                };
            }
        }
        let c = PropFlags(PropFlags::CONFIGURABLE);
        vm.heap.define(f, vm.atoms.length, Value::Number(len), c)?;
        let name = match vm.get_obj(target, Key::Atom(vm.atoms.name), this)? {
            Value::String(s) => vm.heap.to_rust_string(s)?,
            _ => String::new(),
        };
        let n = vm.heap.new_str_from(&format!("bound {name}"))?;
        vm.heap.define(f, vm.atoms.name, Value::String(n), c)?;
        Ok(Value::Object(f))
    })
}

/// `Function.prototype.toString`: the source text of a function, or a native stub.
fn to_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let Value::Object(h) = this else {
        return Err(vm.type_error("Function.prototype.toString requires that 'this' be a Function"));
    };
    let text = match vm.heap.class(h) {
        Class::Function { code, .. } => {
            let c = &vm.codes[*code as usize];
            let (start, end) = (c.src.0 as usize, c.src.1 as usize);
            match vm.sources.get(c.source as usize) {
                Some(src) if start < end && end <= src.len() => Some(src[start..end].iter().collect::<String>()),
                _ => None,
            }
        }
        Class::Native(_) | Class::Bound { .. } => None,
        _ => return Err(vm.type_error("Function.prototype.toString requires that 'this' be a Function")),
    };
    let text = match text {
        Some(t) => t,
        None => {
            let name = match vm.get_obj(h, Key::Atom(vm.atoms.name), this)? {
                Value::String(s) if !matches!(vm.heap.class(h), Class::Bound { .. }) => vm.heap.to_rust_string(s)?,
                _ => String::new(),
            };
            format!("function {name}() {{ [native code] }}")
        }
    };
    Ok(Value::String(vm.heap.new_str(Chars::from_text(&text))?))
}
