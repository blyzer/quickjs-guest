//! `Function.prototype`: `bind` and `toString`.

use super::array::{list_push, new_list};
use super::compile::{compile_program_metered, CompileError};
use super::string::Text;
use super::text::Piece;
use super::{Argv, Key, Vm, R};
use crate::arena::Handle;
use crate::budget::Budget;
use crate::chars::Chars;
use crate::shape::PropFlags;
use crate::syntax::ast::{Expr, Stmt};
use crate::syntax::{id_part, id_start, ParseContext, Source};
use crate::value::{exact, Class, Obj, Value, OBJ_BASE, SLOT_BYTES};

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
    vm.make_room(OBJ_BASE + exact(args.len, SLOT_BYTES));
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
            Value::String(s) => vm.flat_in_room(s)?,
            _ => Chars::empty(),
        };
        let n = vm.join_in_room(&[&Chars::from_text("bound "), &name])?;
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
            let c = vm.heap.units.code(*code);
            let (start, end) = (c.src.0 as usize, c.src.1 as usize);
            let source = &vm.heap.units.get(c.unit).source;
            (start < end && end <= source.len()).then(|| (source.clone(), start..end))
        }
        Class::Native(_) | Class::Bound { .. } | Class::Proxy { call: true, .. } => None,
        _ => return Err(vm.type_error("Function.prototype.toString requires that 'this' be a Function")),
    };
    if let Some((source, at)) = text {
        // Each character is looked at on top of the copy, which the text is paid for.
        vm.heap.budget.charge(Budget::read_fuel(at.len() as u64))?;
        return Text::build_near(vm, at.len(), false, |vm, out| {
            source.units_of(at, |units| out.push_units(vm, units))
        });
    }
    // A proxy has no name of its own, and asking would run its traps.
    let name = if vm.is_proxy(h) {
        Chars::empty()
    } else {
        match vm.get_obj(h, Key::Atom(vm.atoms.name), this)? {
            Value::String(s) if !matches!(vm.heap.class(h), Class::Bound { .. }) => vm.flat_in_room(s)?,
            _ => Chars::empty(),
        }
    };
    // The text has to be a function's, which it is not with a name like `get $&`.
    vm.heap.budget.charge(Budget::read_fuel(name.len() as u64))?;
    let name = if can_be_written(&name) { name } else { Chars::empty() };
    let parts = [
        &Chars::from_text("function "),
        &name,
        &Chars::from_text("() { [native code] }"),
    ];
    Ok(Value::String(vm.join_in_room(&parts)?))
}

/// Whether the name of a built-in function can stand in its text: an identifier, or names with dots between them in `[]`,
/// maybe after `get` or `set`.
fn can_be_written(name: &Chars) -> bool {
    let after = |word: &str| name.len() > 4 && name.units_in(0, 4).eq(word.encode_utf16());
    let mut from = if after("get ") || after("set ") { 4 } else { 0 };
    let mut to = name.len();
    let bracket = to > from + 2 && name.unit(from) == u16::from(b'[') && name.unit(to - 1) == u16::from(b']');
    if bracket {
        (from, to) = (from + 1, to - 1);
    }
    let mut starts = true;
    let good = char::decode_utf16(name.units_in(from, to)).all(|c| match c {
        Ok('.') if bracket && !starts => {
            starts = true;
            true
        }
        Ok(c) => {
            let good = if starts { id_start(c) } else { id_part(c) };
            starts = false;
            good
        }
        Err(_) => false,
    });
    good && (!starts || name.is_empty())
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
    let keep = vm.temp_roots.len();
    let source: R<Source> = (|| {
        // Converting a later argument may run a script, and so a collection.
        let strings = new_list(vm)?;
        for i in 0..n {
            let h = vm.to_string(vm.arg(args, i))?;
            list_push(vm, strings, Value::String(h))?;
        }
        let mut pieces = vec![Piece::Text("("), Piece::Text(prefix), Piece::Text(" anonymous(")];
        for i in 0..n {
            if i + 1 == n {
                pieces.push(Piece::Text("\n) {\n"));
            } else if i > 0 {
                pieces.push(Piece::Text(","));
            }
            if let Value::String(h) = vm.heap.array_get(strings, i) {
                pieces.push(Piece::Str(h));
            }
        }
        if n == 0 {
            pieces.push(Piece::Text("\n) {\n"));
        }
        pieces.push(Piece::Text("\n})"));
        vm.source_text(&pieces)
    })();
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
