//! `Function.prototype`: `bind` and `toString`.

use super::{compile, Argv, Ex, Key, Vm, R};
use crate::arena::Handle;
use crate::chars::Chars;
use crate::shape::PropFlags;
use crate::syntax::ast::{Expr, Stmt};
use crate::syntax::{parse_script, ErrKind};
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
pub(super) fn dynamic_function(vm: &mut Vm, args: Argv, prefix: &str) -> R<Value> {
    let n = args.len;
    let mut params = String::new();
    for i in 0..n.saturating_sub(1) {
        let v = vm.arg(args, i);
        let h = vm.to_string(v)?;
        if i > 0 {
            params.push(',');
        }
        params.push_str(&vm.heap.to_rust_string(h)?);
    }
    let body = if n > 0 {
        let v = vm.arg(args, n - 1);
        let h = vm.to_string(v)?;
        vm.heap.to_rust_string(h)?
    } else {
        String::new()
    };
    let source = format!("({prefix} anonymous({params}\n) {{\n{body}\n}})");
    let program = match parse_script(&source, false) {
        Ok(p) => p,
        Err(e) => {
            return Err(match e.kind {
                ErrKind::Syntax => vm.syntax_error(&e.msg),
                ErrKind::Unsupported => Ex::Unsupported("a construct in dynamic function source"),
                ErrKind::TooDeep => Ex::Trap(crate::budget::Trap::TooDeep),
            })
        }
    };
    let single = matches!(program.body.as_slice(), [Stmt::Expr(Expr::Function(_))]);
    if !single {
        return Err(vm.syntax_error("invalid function parameters or body"));
    }
    let module = match compile::compile_program(&mut vm.heap, &program) {
        Ok(m) => m,
        Err(compile::CompileError::Syntax(m)) => return Err(vm.syntax_error(&m)),
        Err(compile::CompileError::Unsupported(_)) => {
            return Err(Ex::Unsupported("a construct in dynamic function source"))
        }
        Err(compile::CompileError::Trap(t)) => return Err(Ex::Trap(t)),
    };
    drop(program);
    vm.exec_module(module, &source)
}

pub(super) fn function_ctor(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    dynamic_function(vm, args, "function")
}
pub(super) fn async_function_ctor(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    dynamic_function(vm, args, "async function")
}
pub(super) fn generator_function_ctor(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    dynamic_function(vm, args, "function*")
}
pub(super) fn async_generator_function_ctor(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    dynamic_function(vm, args, "async function*")
}
