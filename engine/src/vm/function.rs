//! `Function.prototype`: `bind` and `toString`.

use super::compile::{compile_program_metered, CompileError};
use super::text::Piece;
use super::{Argv, Key, Vm, R};
use crate::arena::Handle;
use crate::chars::Chars;
use crate::shape::PropFlags;
use crate::syntax::ast::{Expr, Stmt};
use crate::syntax::ParseContext;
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
    let proto = vm.get_prototype_of(target)?;
    let f = vm.heap.new_object_of(
        proto,
        Class::Bound {
            target,
            this: bound_this,
            args: bound_args.into(),
            ctor: vm.is_constructor(target),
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
        Class::Native(_) | Class::Bound { .. } | Class::Proxy { call: true, .. } => None,
        _ => return Err(vm.type_error("Function.prototype.toString requires that 'this' be a Function")),
    };
    let text = match text {
        Some(t) => t,
        None => {
            // A proxy has no name of its own, and asking would run its traps.
            let name = if vm.is_proxy(h) {
                String::new()
            } else {
                match vm.get_obj(h, Key::Atom(vm.atoms.name), this)? {
                    Value::String(s) if !matches!(vm.heap.class(h), Class::Bound { .. }) => {
                        vm.heap.to_rust_string(s)?
                    }
                    _ => String::new(),
                }
            };
            format!("function {name}() {{ [native code] }}")
        }
    };
    Ok(Value::String(vm.heap.new_str(Chars::from_text(&text))?))
}

/// `Function`, `AsyncFunction` and `GeneratorFunction`: build the source text the way the
/// spec does and run it as a script in the global scope. The text must parse as exactly one
/// function expression, so parameters or a body cannot close the function early and add
/// code of their own. Source and compiled code are charged like any script.
///
/// `new.target.prototype` is read last, when the text has turned out to be a function; `default` is
/// what the function has for a prototype already.
pub(super) fn dynamic_function(
    vm: &mut Vm,
    args: Argv,
    construct: bool,
    prefix: &str,
    default: Handle<Obj>,
) -> R<Value> {
    let nt = vm.take_new_target(construct);
    let n = args.len;
    let mut pieces = vec![Piece::Text("("), Piece::Text(prefix), Piece::Text(" anonymous(")];
    let keep = vm.temp_roots.len();
    let strings: R<()> = (0..n).try_for_each(|i| {
        let v = vm.arg(args, i);
        let h = vm.to_string(v)?;
        // Converting a later argument may run a script, and so a collection.
        vm.temp_roots.push(Value::String(h));
        if i + 1 == n {
            pieces.push(Piece::Text("\n) {\n"));
        } else if i > 0 {
            pieces.push(Piece::Text(","));
        }
        pieces.push(Piece::Str(h));
        Ok(())
    });
    if n == 0 {
        pieces.push(Piece::Text("\n) {\n"));
    }
    pieces.push(Piece::Text("\n})"));
    let source = strings.and_then(|()| vm.source_text(&pieces));
    vm.temp_roots.truncate(keep);
    let what = "a construct in dynamic function source";
    let (compiled, ()) = vm.compile_text(source?, ParseContext::default(), what, |heap, program, meter| {
        if !matches!(program.body.as_slice(), [Stmt::Expr(Expr::Function(_))]) {
            return Err(CompileError::Syntax("invalid function parameters or body".into()));
        }
        Ok((compile_program_metered(heap, program, meter)?, ()))
    })?;
    let f = vm.exec_module(compiled)?;
    if let Value::Object(o) = f {
        vm.with_root(f, |vm| vm.proto_from_nt_for(o, nt, default))?;
    }
    Ok(f)
}

pub(super) fn function_ctor(vm: &mut Vm, _: Value, args: Argv, construct: bool) -> R<Value> {
    dynamic_function(vm, args, construct, "function", vm.realm.function_proto)
}
pub(super) fn async_function_ctor(vm: &mut Vm, _: Value, args: Argv, construct: bool) -> R<Value> {
    dynamic_function(vm, args, construct, "async function", vm.realm.async_function_proto)
}
pub(super) fn generator_function_ctor(vm: &mut Vm, _: Value, args: Argv, construct: bool) -> R<Value> {
    dynamic_function(vm, args, construct, "function*", vm.realm.generator_function_proto)
}
pub(super) fn async_generator_function_ctor(vm: &mut Vm, _: Value, args: Argv, construct: bool) -> R<Value> {
    dynamic_function(
        vm,
        args,
        construct,
        "async function*",
        vm.realm.async_generator_function_proto,
    )
}
