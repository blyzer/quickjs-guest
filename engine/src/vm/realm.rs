//! The realm: the global object, the intrinsic prototypes, and the built-ins.
//! This is the minimal set the interpreter itself needs; the library grows in
//! `builtins` as the test262 harness and tests demand it.

use super::{Argv, Atoms, Key, NativeEntry, NativeFn, QuickFn, Realm, Vm, R};
use crate::arena::Handle;
use crate::budget::{Budget, Trap};
use crate::chars::Chars;
use crate::heap::Heap;
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Value};

/// Non-enumerable, writable, configurable: the flags of built-in methods.
pub const HIDDEN: PropFlags = PropFlags(PropFlags::WRITABLE | PropFlags::CONFIGURABLE);

impl Vm {
    pub fn new(budget: Budget) -> Result<Vm, Trap> {
        let mut heap = Heap::new(budget);
        let atoms = Atoms {
            length: heap.intern_permanent("length")?,
            prototype: heap.intern_permanent("prototype")?,
            constructor: heap.intern_permanent("constructor")?,
            name: heap.intern_permanent("name")?,
            message: heap.intern_permanent("message")?,
            to_string: heap.intern_permanent("toString")?,
            value_of: heap.intern_permanent("valueOf")?,
            proto: heap.intern_permanent("__proto__")?,
            get: heap.intern_permanent("get")?,
            set: heap.intern_permanent("set")?,
            value: heap.intern_permanent("value")?,
            writable: heap.intern_permanent("writable")?,
            enumerable: heap.intern_permanent("enumerable")?,
            configurable: heap.intern_permanent("configurable")?,
            done: heap.intern_permanent("done")?,
            next: heap.intern_permanent("next")?,
            ret: heap.intern_permanent("return")?,
            throw: heap.intern_permanent("throw")?,
            then: heap.intern_permanent("then")?,
            errors: heap.intern_permanent("errors")?,
            status: heap.intern_permanent("status")?,
            reason: heap.intern_permanent("reason")?,
            last_index: heap.intern_permanent("lastIndex")?,
            index: heap.intern_permanent("index")?,
            input: heap.intern_permanent("input")?,
            groups: heap.intern_permanent("groups")?,
            indices: heap.intern_permanent("indices")?,
            exec: heap.intern_permanent("exec")?,
            flags: heap.intern_permanent("flags")?,
            source: heap.intern_permanent("source")?,
            t_get_prototype_of: heap.intern_permanent("getPrototypeOf")?,
            t_set_prototype_of: heap.intern_permanent("setPrototypeOf")?,
            t_is_extensible: heap.intern_permanent("isExtensible")?,
            t_prevent_extensions: heap.intern_permanent("preventExtensions")?,
            t_get_own_property_descriptor: heap.intern_permanent("getOwnPropertyDescriptor")?,
            t_define_property: heap.intern_permanent("defineProperty")?,
            t_has: heap.intern_permanent("has")?,
            t_delete_property: heap.intern_permanent("deleteProperty")?,
            t_own_keys: heap.intern_permanent("ownKeys")?,
            t_apply: heap.intern_permanent("apply")?,
            t_construct: heap.intern_permanent("construct")?,
        };
        let well_known = |heap: &mut Heap, name: &str| -> Result<crate::atom::Atom, Trap> {
            let d = crate::chars::Chars::from_text(&format!("Symbol.{name}"));
            heap.atoms.new_symbol(Some(&d), true, &mut heap.budget)
        };
        let sym = super::WellKnown {
            iterator: well_known(&mut heap, "iterator")?,
            async_iterator: well_known(&mut heap, "asyncIterator")?,
            has_instance: well_known(&mut heap, "hasInstance")?,
            is_concat_spreadable: well_known(&mut heap, "isConcatSpreadable")?,
            match_: well_known(&mut heap, "match")?,
            match_all: well_known(&mut heap, "matchAll")?,
            replace: well_known(&mut heap, "replace")?,
            search: well_known(&mut heap, "search")?,
            species: well_known(&mut heap, "species")?,
            split: well_known(&mut heap, "split")?,
            to_primitive: well_known(&mut heap, "toPrimitive")?,
            to_string_tag: well_known(&mut heap, "toStringTag")?,
            unscopables: well_known(&mut heap, "unscopables")?,
            dispose: well_known(&mut heap, "dispose")?,
            async_dispose: well_known(&mut heap, "asyncDispose")?,
        };
        let object_proto = heap.new_object(None)?;
        let proto = |heap: &mut Heap, parent: Handle<Obj>| heap.new_object(Some(parent));
        let function_proto = heap.new_object_of(Some(object_proto), Class::Native(0))?;
        let array_proto = heap.new_object_of(Some(object_proto), Class::array(Vec::new()))?;
        let string_proto = heap.new_object_of(Some(object_proto), Class::Primitive(Value::Undefined))?;
        let iterator_proto = proto(&mut heap, object_proto)?;
        let array_iter_proto = proto(&mut heap, iterator_proto)?;
        let string_iter_proto = proto(&mut heap, iterator_proto)?;
        let generator_proto = proto(&mut heap, iterator_proto)?;
        let generator_function_proto = proto(&mut heap, function_proto)?;
        let async_iterator_proto = proto(&mut heap, object_proto)?;
        let async_generator_proto = proto(&mut heap, async_iterator_proto)?;
        let async_generator_function_proto = proto(&mut heap, function_proto)?;
        let async_from_sync_proto = proto(&mut heap, async_iterator_proto)?;
        let map_proto = proto(&mut heap, object_proto)?;
        let date_proto = proto(&mut heap, object_proto)?;
        let regexp_proto = proto(&mut heap, object_proto)?;
        let regexp_iter_proto = proto(&mut heap, iterator_proto)?;
        let array_buffer_proto = proto(&mut heap, object_proto)?;
        let data_view_proto = proto(&mut heap, object_proto)?;
        let typed_array_proto = proto(&mut heap, object_proto)?;
        let mut typed_protos = [typed_array_proto; super::buffer::N_KINDS];
        for p in typed_protos.iter_mut() {
            *p = proto(&mut heap, typed_array_proto)?;
        }
        let set_proto = proto(&mut heap, object_proto)?;
        let map_iter_proto = proto(&mut heap, iterator_proto)?;
        let set_iter_proto = proto(&mut heap, iterator_proto)?;
        let symbol_proto = proto(&mut heap, object_proto)?;
        let number_proto = proto(&mut heap, object_proto)?;
        let bigint_proto = proto(&mut heap, object_proto)?;
        let boolean_proto = proto(&mut heap, object_proto)?;
        let error_proto = proto(&mut heap, object_proto)?;
        let type_error_proto = proto(&mut heap, error_proto)?;
        let range_error_proto = proto(&mut heap, error_proto)?;
        let reference_error_proto = proto(&mut heap, error_proto)?;
        let syntax_error_proto = proto(&mut heap, error_proto)?;
        let eval_error_proto = proto(&mut heap, error_proto)?;
        let uri_error_proto = proto(&mut heap, error_proto)?;
        let aggregate_error_proto = proto(&mut heap, error_proto)?;
        let suppressed_error_proto = proto(&mut heap, error_proto)?;
        let disposable_protos = [proto(&mut heap, object_proto)?, proto(&mut heap, object_proto)?];
        let async_function_proto = proto(&mut heap, function_proto)?;
        let promise_proto = proto(&mut heap, object_proto)?;
        let global = heap.new_object(Some(object_proto))?;
        let global_lex = heap.new_object(None)?;
        let mut vm = Vm {
            heap,
            stack: Vec::new(),
            frames: Vec::new(),
            natives: vec![NativeEntry {
                lazy: false,
                quick: None,
                f: native_noop,
                ctor: false,
            }],
            global,
            global_this: Value::Object(global),
            global_lex,
            realm: Realm {
                sym,
                symbol_proto,
                default_has_instance: Value::Undefined,
                thrower: Value::Undefined,
                array_values: Value::Undefined,
                coll_iter_next: [Value::Undefined; 2],
                eval: Value::Undefined,
                proxy_revoke: Value::Undefined,
                iterator_ctor: Value::Undefined,
                iterator_helper_proto: Value::Undefined,
                wrap_iter_proto: Value::Undefined,
                weak_ref_proto: Value::Undefined,
                fin_reg_proto: Value::Undefined,
                object_proto,
                function_proto,
                array_proto,
                iterator_proto,
                array_iter_proto,
                generator_proto,
                generator_function_proto,
                async_iterator_proto,
                async_generator_proto,
                async_generator_function_proto,
                async_from_sync_proto,
                string_iter_proto,
                map_proto,
                date_proto,
                regexp_proto,
                regexp_iter_proto,
                regexp_ctor: Value::Undefined,
                regexp_exec: Value::Undefined,
                array_buffer_proto,
                data_view_proto,
                typed_array_proto,
                typed_protos,
                typed_ctors: [Value::Undefined; super::buffer::N_KINDS],
                typed_array_ctor: Value::Undefined,
                object_ctor: Value::Undefined,
                array_buffer_ctor: Value::Undefined,
                set_proto,
                map_iter_proto,
                set_iter_proto,
                string_proto,
                number_proto,
                bigint_proto,
                boolean_proto,
                error_proto,
                type_error_proto,
                range_error_proto,
                reference_error_proto,
                syntax_error_proto,
                eval_error_proto,
                uri_error_proto,
                aggregate_error_proto,
                suppressed_error_proto,
                disposable_protos,
                async_function_proto,
                promise_proto,
                promise_ctor: Value::Undefined,
                promise_fns: [Value::Undefined; 28],
            },
            atoms,
            temp_roots: Vec::new(),
            temp_atoms: Vec::new(),
            room_taken: false,
            listed_indices: 0,
            kept_bytes: 0,
            kept_counted: 0,
            numeric_name: None,
            symbol_registry: Default::default(),
            rng: Vm::default_rng(),
            clock: super::clock::Clock::Fixed(0),
            time_origin: 0.0,
            native_depth: 0,
            native_stack: 0,
            last_match: Default::default(),
            modules: Default::default(),
            overflow_text: "Maximum call stack size exceeded",
            proxy_depth: 0,
            pending_nt: Value::Undefined,
            lazy_nt: Value::Undefined,
            nt_stack: Vec::new(),
            stack_counted: super::interp::STACK_UNCOUNTED,
            handlers: Vec::new(),
            handlers_counted: super::interp::HANDLERS_UNCOUNTED,
            gen_stack: Vec::new(),
            switch: super::Switch::None,
            jobs: std::collections::VecDeque::new(),
            kept: Vec::new(),
            kept_set: Default::default(),
            cleanup_queue: std::collections::VecDeque::new(),
            gen_yielded: None,
            ag_yield: false,
            recovery: Default::default(),
            #[cfg(feature = "spike")]
            mode: super::reg::mode(),
            #[cfg(feature = "spike")]
            dispatched: 0,
            #[cfg(feature = "spike_count")]
            hist: Default::default(),
            #[cfg(feature = "spike_count")]
            rhist: Default::default(),
        };
        vm.heap.watch_layout(global, global_lex);
        vm.install().map_err(|e| match e {
            super::Ex::Trap(t) => t,
            _ => Trap::OutOfMemory,
        })?;
        Ok(vm)
    }

    /// A native function object, defined on `target` under `name` unless `target` is None.
    pub fn native(&mut self, name: &str, len: u32, f: NativeFn, ctor: bool) -> R<Handle<Obj>> {
        let known = self.natives.len();
        // One that could not be finished is never called, and whoever needs it makes another.
        self.native_entry(name, len, f, ctor)
            .inspect_err(|_| self.natives.truncate(known))
    }

    fn native_entry(&mut self, name: &str, len: u32, f: NativeFn, ctor: bool) -> R<Handle<Obj>> {
        self.natives.push(NativeEntry {
            f,
            ctor,
            lazy: false,
            quick: None,
        });
        let idx = (self.natives.len() - 1) as u32;
        let o = self
            .heap
            .new_object_of(Some(self.realm.function_proto), Class::Native(idx))?;
        let configurable = PropFlags(PropFlags::CONFIGURABLE);
        self.heap
            .define(o, self.atoms.length, Value::Number(len as f64), configurable)?;
        let n = self.heap.new_str_from(name)?;
        self.heap.define(o, self.atoms.name, Value::String(n), configurable)?;
        Ok(o)
    }

    pub fn method(&mut self, target: Handle<Obj>, name: &str, len: u32, f: NativeFn) -> R<Handle<Obj>> {
        let o = self.native(name, len, f, false)?;
        let a = self.heap.intern_permanent(name)?;
        self.heap.define(target, a, Value::Object(o), HIDDEN)?;
        Ok(o)
    }

    /// `method` with a short way for the calls that a script makes.
    pub(super) fn quick_method(
        &mut self,
        target: Handle<Obj>,
        name: &str,
        len: u32,
        f: NativeFn,
        quick: Option<QuickFn>,
    ) -> R<()> {
        self.method(target, name, len, f)?;
        self.natives.last_mut().expect("just added").quick = quick;
        Ok(())
    }

    /// A global constructor wired to its prototype.
    pub(super) fn constructor(&mut self, name: &str, len: u32, f: NativeFn, proto: Handle<Obj>) -> R<Handle<Obj>> {
        let c = self.native(name, len, f, true)?;
        self.heap
            .define(c, self.atoms.prototype, Value::Object(proto), PropFlags::FROZEN_HIDDEN)?;
        self.heap
            .define(proto, self.atoms.constructor, Value::Object(c), HIDDEN)?;
        let a = self.heap.intern_permanent(name)?;
        self.heap.define(self.global, a, Value::Object(c), HIDDEN)?;
        Ok(c)
    }

    pub fn arg(&self, args: Argv, i: usize) -> Value {
        if i < args.len {
            self.stack[args.base + i]
        } else {
            Value::Undefined
        }
    }

    pub fn args_vec(&self, args: Argv) -> Vec<Value> {
        self.stack[args.base..args.base + args.len].to_vec()
    }

    fn install(&mut self) -> R<()> {
        let g = self.global;
        for (name, v) in [
            ("undefined", Value::Undefined),
            ("NaN", Value::Number(f64::NAN)),
            ("Infinity", Value::Number(f64::INFINITY)),
        ] {
            let a = self.heap.intern_permanent(name)?;
            self.heap.define(g, a, v, PropFlags::FROZEN_HIDDEN)?;
        }
        let gt = self.heap.intern_permanent("globalThis")?;
        self.heap.define(g, gt, Value::Object(g), HIDDEN)?;

        // Object
        let op = self.realm.object_proto;
        let object = self.constructor("Object", 1, object_ctor, op)?;
        self.mark_lazy(object);
        self.realm.object_ctor = Value::Object(object);
        self.method(op, "hasOwnProperty", 1, object_has_own)?;
        self.method(op, "toString", 0, object_to_string)?;
        self.method(op, "valueOf", 0, object_value_of)?;
        self.method(op, "isPrototypeOf", 1, object_is_prototype_of)?;
        self.method(object, "getPrototypeOf", 1, object_get_prototype_of)?;
        self.install_object(object)?;

        self.install_array()?;
        self.install_symbol()?;
        self.install_string()?;
        self.install_iterators()?;
        self.install_iterator_helpers()?;
        self.install_generators()?;
        self.install_number()?;
        self.install_uri()?;
        self.install_bigint()?;
        self.install_math()?;
        self.install_json()?;
        self.install_collections()?;
        self.install_weakref()?;
        self.install_reflect()?;
        self.install_proxy()?;
        self.install_date()?;
        self.install_regexp()?;
        self.install_promises()?;
        self.install_async()?;
        self.install_async_gen()?;
        self.install_buffers()?;
        self.install_typed_arrays()?;

        // Function.prototype
        let fp = self.realm.function_proto;
        let fa = self.heap.intern_permanent("Function")?;
        let function = self.native("Function", 1, super::function::function_ctor, true)?;
        self.mark_lazy(function);
        self.heap.define(
            function,
            self.atoms.prototype,
            Value::Object(fp),
            PropFlags::FROZEN_HIDDEN,
        )?;
        self.heap
            .define(fp, self.atoms.constructor, Value::Object(function), HIDDEN)?;
        self.heap.define(g, fa, Value::Object(function), HIDDEN)?;
        self.method(fp, "call", 1, function_call)?;
        self.method(fp, "apply", 2, function_apply)?;
        self.install_function(function)?;
        self.install_eval()?;
        // %AsyncFunction%, %GeneratorFunction% and %AsyncGeneratorFunction% are not globals; they
        // are reached through the prototype of a function of that kind. Each inherits from
        // `Function`.
        for (name, f, proto) in [
            (
                "AsyncFunction",
                super::function::async_function_ctor as NativeFn,
                self.realm.async_function_proto,
            ),
            (
                "GeneratorFunction",
                super::function::generator_function_ctor,
                self.realm.generator_function_proto,
            ),
            (
                "AsyncGeneratorFunction",
                super::function::async_generator_function_ctor,
                self.realm.async_generator_function_proto,
            ),
        ] {
            let c = self.native(name, 1, f, true)?;
            self.mark_lazy(c);
            self.heap.set_proto(c, Some(function));
            self.heap
                .define(c, self.atoms.prototype, Value::Object(proto), PropFlags::FROZEN_HIDDEN)?;
            self.heap.define(
                proto,
                self.atoms.constructor,
                Value::Object(c),
                PropFlags(PropFlags::CONFIGURABLE),
            )?;
        }

        // Errors
        let ep = self.realm.error_proto;
        let error = self.constructor("Error", 1, error_ctor, ep)?;
        let empty = self.heap.new_str_from("")?;
        for (proto, name, f) in [
            (ep, "Error", error_ctor as NativeFn),
            (self.realm.type_error_proto, "TypeError", type_error_ctor),
            (self.realm.range_error_proto, "RangeError", range_error_ctor),
            (self.realm.reference_error_proto, "ReferenceError", reference_error_ctor),
            (self.realm.syntax_error_proto, "SyntaxError", syntax_error_ctor),
            (self.realm.eval_error_proto, "EvalError", eval_error_ctor),
            (self.realm.uri_error_proto, "URIError", uri_error_ctor),
        ] {
            if proto != ep {
                let c = self.constructor(name, 1, f, proto)?;
                self.heap.set_proto(c, Some(error));
            }
            let n = self.heap.new_str_from(name)?;
            self.heap.define(proto, self.atoms.name, Value::String(n), HIDDEN)?;
            self.heap
                .define(proto, self.atoms.message, Value::String(empty), HIDDEN)?;
        }
        self.method(ep, "toString", 0, error_to_string)?;
        self.install_error_extras(error)?;
        // `AggregateError` is made with the promises, before `Error` exists; link it now.
        let agg = self.heap.intern_permanent("AggregateError")?;
        if let Value::Object(c) = self.get_obj(g, Key::Atom(agg), Value::Undefined)? {
            self.heap.set_proto(c, Some(error));
        }
        self.install_dispose()
    }
}

fn native_noop(_: &mut Vm, _: Value, _: Argv, _: bool) -> R<Value> {
    Ok(Value::Undefined)
}

// ---- Object ---------------------------------------------------------------------

fn object_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    let v = vm.arg(args, 0);
    if construct {
        // From a subclass the argument is ignored.
        let nt = vm.take_new_target(construct);
        let own = matches!((nt, vm.realm.object_ctor), (Value::Object(a), Value::Object(b)) if a == b);
        if !own && !nt.is_undefined() {
            let proto = vm.proto_from_nt(nt, vm.realm.object_proto)?;
            return Ok(Value::Object(vm.heap.new_object(Some(proto))?));
        }
    }
    match v {
        Value::Undefined | Value::Null => {
            if construct {
                Ok(this)
            } else {
                Ok(Value::Object(vm.heap.new_object(Some(vm.realm.object_proto))?))
            }
        }
        other => Ok(Value::Object(vm.to_object(other)?)),
    }
}

fn object_has_own(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let key = vm.to_key(vm.arg(args, 0))?;
    let o = vm.to_object(this)?;
    Ok(Value::Bool(vm.own_prop_exists(o, key)?))
}

pub(super) fn object_to_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    match this {
        Value::Undefined | Value::Empty => return vm.new_str("[object Undefined]"),
        Value::Null => return vm.new_str("[object Null]"),
        _ => {}
    }
    let o = vm.to_object(this)?;
    vm.with_root(Value::Object(o), |vm| {
        let is_array = vm.is_array(Value::Object(o))?;
        let builtin = match vm.heap.class(o) {
            _ if is_array => "Array",
            Class::Function { .. } | Class::Native(_) | Class::Bound { .. } | Class::Proxy { call: true, .. } => {
                "Function"
            }
            Class::Error(_) => "Error",
            Class::Arguments { .. } => "Arguments",
            Class::Date(_) => "Date",
            Class::RegExp(_) => "RegExp",
            Class::Primitive(Value::Bool(_)) => "Boolean",
            Class::Primitive(Value::Number(_)) => "Number",
            Class::Primitive(Value::String(_)) => "String",
            _ => "Object",
        };
        let tag = vm.get_obj(o, Key::Atom(vm.realm.sym.to_string_tag), Value::Object(o))?;
        let tag = match tag {
            Value::String(t) => vm.flat_in_room(t)?,
            _ => Chars::from_text(builtin),
        };
        let parts = [&Chars::from_text("[object "), &tag, &Chars::from_text("]")];
        Ok(Value::String(vm.join_in_room(&parts)?))
    })
}

fn object_value_of(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(Value::Object(vm.to_object(this)?))
}

fn object_is_prototype_of(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let Value::Object(mut v) = vm.arg(args, 0) else {
        return Ok(Value::Bool(false));
    };
    let o = vm.to_object(this)?;
    // Through a proxy the chain can even be a cycle, which the specification walks for ever.
    while let Some(p) = vm.get_prototype_of(v)? {
        vm.heap.budget.charge(1)?;
        if p == o {
            return Ok(Value::Bool(true));
        }
        v = p;
    }
    Ok(Value::Bool(false))
}

fn object_get_prototype_of(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let o = vm.to_object(vm.arg(args, 0))?;
    Ok(vm.get_prototype_of(o)?.map_or(Value::Null, Value::Object))
}

impl Vm {
    pub fn own_prop_exists(&mut self, h: Handle<Obj>, key: Key) -> R<bool> {
        Ok(self.own_prop(h, key)?.is_some())
    }
}

// ---- Function.prototype -----------------------------------------------------------

fn function_call(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    vm.room_for_args(args.len)?;
    let all = vm.args_vec(args);
    let this_arg = all.first().copied().unwrap_or(Value::Undefined);
    // They are on the stack, as the arguments of this call.
    vm.call_held(this, this_arg, all.get(1..).unwrap_or(&[]))
}

fn function_apply(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    if !vm.is_callable(this) {
        let what = vm.describe(this);
        return Err(vm.type_error(&format!("{what} is not a function")));
    }
    let this_arg = vm.arg(args, 0);
    match vm.arg(args, 1) {
        Value::Undefined | Value::Null => vm.call_value(this, this_arg, &[]),
        list => vm.call_list(this, this_arg, list),
    }
}

// ---- Errors -----------------------------------------------------------------------

fn make_error_object(vm: &mut Vm, this: Value, args: Argv, construct: bool, proto: Handle<Obj>) -> R<Value> {
    let class = vm.error_class()?;
    let o = match (construct, this) {
        (true, Value::Object(o)) => {
            vm.heap.set_class(o, class);
            o
        }
        _ => vm.heap.new_object_of(Some(proto), class)?,
    };
    vm.with_root(Value::Object(o), |vm| {
        let msg = vm.arg(args, 0);
        if !msg.is_undefined() {
            let s = vm.to_string(msg)?;
            vm.heap.define(o, vm.atoms.message, Value::String(s), HIDDEN)?;
        }
        vm.install_cause(o, vm.arg(args, 1))?;
        Ok(Value::Object(o))
    })
}

fn error_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    make_error_object(vm, this, args, construct, vm.realm.error_proto)
}
fn type_error_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    make_error_object(vm, this, args, construct, vm.realm.type_error_proto)
}
fn range_error_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    make_error_object(vm, this, args, construct, vm.realm.range_error_proto)
}
fn reference_error_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    make_error_object(vm, this, args, construct, vm.realm.reference_error_proto)
}
fn syntax_error_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    make_error_object(vm, this, args, construct, vm.realm.syntax_error_proto)
}
fn eval_error_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    make_error_object(vm, this, args, construct, vm.realm.eval_error_proto)
}
fn uri_error_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    make_error_object(vm, this, args, construct, vm.realm.uri_error_proto)
}

fn error_to_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let Value::Object(h) = this else {
        return Err(vm.type_error("Error.prototype.toString called on a non-object"));
    };
    let name = vm.get_obj(h, Key::Atom(vm.atoms.name), this)?;
    let name = if name.is_undefined() {
        vm.new_str("Error")?
    } else {
        Value::String(vm.to_string(name)?)
    };
    let msg = vm.with_root(name, |vm| {
        let msg = vm.get_obj(h, Key::Atom(vm.atoms.message), this)?;
        if msg.is_undefined() {
            return vm.new_str("");
        }
        Ok(Value::String(vm.to_string(msg)?))
    })?;
    let (Value::String(n), Value::String(m)) = (name, msg) else {
        unreachable!("strings")
    };
    if vm.heap.str_len(n) == 0 {
        return Ok(Value::String(m));
    }
    if vm.heap.str_len(m) == 0 {
        return Ok(Value::String(n));
    }
    let sep = vm.heap.new_str_from(": ")?;
    let head = vm.heap.concat(n, sep)?;
    Ok(Value::String(vm.heap.concat(head, m)?))
}
