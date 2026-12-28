//! `import()`, `import.meta`, and the evaluation of modules that wait: the parts of modules that work with
//! promises. `vm::module` has the records and everything that is done at once.
//!
//! The steps the specification hangs on promises are one native, bound to the number of its step, a
//! module and the promise to settle. It is made at the first use, so a program without modules pays
//! nothing for it.

use super::module::{is, State};
use super::object::KeyKind;
use super::props::OwnProp;
use super::{Argv, Ex, Key, Vm, R};
use crate::arena::Handle;
use crate::chars::Chars;
use crate::shape::PropFlags;
use crate::value::{Class, Obj, Str, Value, OBJ_BASE, STR_BASE};

/// To an `import()` where the host does not let it work.
const NOT_ALLOWED: &str = "import() is not allowed here";

/// Index into `Realm::promise_fns`.
pub(super) const MODULE_STEP: usize = 25;

/// `import()`: the graph is loaded.
const LINK_AND_EVALUATE: u32 = 0;
/// `import()`: the module has run.
const GIVE_NAMESPACE: u32 = 1;
/// `import()`: something went wrong.
const REJECT: u32 = 2;
/// A body with `await` has come to its end, or thrown.
const BODY_DONE: u32 = 3;
const BODY_THREW: u32 = 4;

fn module_step(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let number = |v: Value| match v {
        Value::Number(n) => n as u32,
        _ => 0,
    };
    let (step, m) = (number(vm.arg(args, 0)), number(vm.arg(args, 1)));
    let (promise, value) = (vm.arg(args, 2), vm.arg(args, 3));
    let promise = match promise {
        Value::Object(p) => Some(p),
        _ => None,
    };
    let r = match (step, promise) {
        (LINK_AND_EVALUATE, Some(p)) => vm.link_and_evaluate(m, p),
        (GIVE_NAMESPACE, Some(p)) => vm.namespace(m).and_then(|ns| vm.resolve_promise(p, Value::Object(ns))),
        (REJECT, Some(p)) => vm.settle(p, 2, value),
        (BODY_DONE, _) => vm.body_done(m),
        (BODY_THREW, _) => vm.body_threw(m, value),
        _ => Ok(()),
    };
    if let (Err(Ex::Trap(_) | Ex::Unsupported(_)), Some(p)) = (&r, promise) {
        // `recover` finds the promise with the job.
        if !vm.recovery.on {
            vm.modules.leave_import(p);
        }
    }
    r.map(|()| Value::Undefined)
}

impl Vm {
    fn module_step(&mut self, step: u32, m: u32, promise: Value) -> R<Value> {
        if self.realm.promise_fns[MODULE_STEP].is_undefined() {
            let f = self.native("", 4, module_step, false)?;
            self.realm.promise_fns[MODULE_STEP] = Value::Object(f);
        }
        let args = vec![Value::Number(step.into()), Value::Number(m.into()), promise];
        self.promise_fn(MODULE_STEP, Value::Undefined, args, 1, false)
    }

    /// Take `step` when `on` is fulfilled and `failed` when it is rejected.
    fn then_steps(&mut self, on: Handle<Obj>, (step, failed): (u32, u32), m: u32, promise: Value) -> R<()> {
        let keep = self.temp_roots.len();
        self.temp_roots.extend([Value::Object(on), promise]);
        let r = (|| {
            let ok = self.module_step(step, m, promise)?;
            self.temp_roots.push(ok);
            let bad = self.module_step(failed, m, promise)?;
            self.temp_roots.push(bad);
            self.perform_then(on, ok, bad, None)
        })();
        self.temp_roots.truncate(keep);
        r
    }

    // ---- import() -------------------------------------------------------------------------------

    /// `import(specifier, options)`: a promise. The operands are rooted by the caller. Nothing of the
    /// module runs before the promise is given out.
    pub(super) fn import_call(&mut self, specifier: Value, options: Value) -> R<Value> {
        let promise = self.new_promise()?;
        let atoms = self.key_mark();
        self.with_root(Value::Object(promise), |vm| {
            let loaded = vm.import_load(specifier, options);
            vm.unroot_atoms(atoms);
            match loaded {
                Ok(m) => {
                    // The graph below the module: an error in it takes one more job to come out.
                    let loaded = vm.new_promise()?;
                    vm.with_root(Value::Object(loaded), |vm| {
                        match vm.load_graph(m) {
                            Ok(()) => vm.settle(loaded, 1, Value::Undefined)?,
                            Err(Ex::Throw(e)) => vm.settle(loaded, 2, e)?,
                            Err(e) => return Err(e),
                        }
                        vm.then_steps(loaded, (LINK_AND_EVALUATE, REJECT), m, Value::Object(promise))
                    })?;
                }
                Err(Ex::Throw(e)) => vm.settle(promise, 2, e)?,
                Err(e) => return Err(e),
            }
            Ok(Value::Object(promise))
        })
    }

    /// The module that an `import()` names, loaded without those it needs.
    fn import_load(&mut self, specifier: Value, options: Value) -> R<u32> {
        let from = self.running_module();
        // The options run script. Until that is over the text is held by its handle, so that it counts.
        let specifier = self.to_string(specifier)?;
        self.with_root(Value::String(specifier), |vm| {
            let kind = vm.import_type(options)?;
            if !vm.modules.dynamic {
                return Err(vm.type_error(NOT_ALLOWED));
            }
            let kind = kind.map(|k| vm.flat_in_room(k)).transpose()?;
            let specifier = vm.flat_in_room(specifier)?;
            vm.load_specifier(from, &specifier, kind.as_ref())
        })
    }

    /// The `type` that the second argument of an `import()` asks for. Every attribute is read before
    /// anything is wrong with one. The caller runs no script while it has the string.
    fn import_type(&mut self, options: Value) -> R<Option<Handle<Str>>> {
        if options.is_undefined() {
            return Ok(None);
        }
        let Value::Object(options) = options else {
            return Err(self.type_error("The second argument of import() must be an object"));
        };
        let with = Key::Atom(self.heap.intern_permanent("with")?);
        let with = match self.get_obj(options, with, Value::Object(options))? {
            Value::Undefined => return Ok(None),
            Value::Object(with) => with,
            _ => return Err(self.type_error("The 'with' option of import() must be an object")),
        };
        self.with_root(Value::Object(with), |vm| {
            let (mut all_strings, mut kind, mut unknown) = (true, None, None);
            // The names stay alive until the caller of `import_load` lets go of them.
            for k in vm.own_key_list(with, false, KeyKind::Strings)? {
                vm.heap.budget.charge(1)?;
                if !vm.own_prop(with, k)?.is_some_and(|p: OwnProp| p.flags.enumerable()) {
                    continue;
                }
                let v = vm.get_obj(with, k, Value::Object(with))?;
                let is_type = matches!(k, Key::Atom(a) if is(vm.heap.atom_chars(a), "type"));
                match v {
                    Value::String(s) if is_type => {
                        vm.temp_roots.push(v);
                        kind = Some(s);
                    }
                    Value::String(_) => unknown = unknown.or(Some(k)),
                    _ => all_strings = false,
                }
            }
            if !all_strings {
                return Err(vm.type_error("The value of an import attribute must be a string"));
            }
            if let Some(k) = unknown {
                let name = match k {
                    Key::Atom(a) => vm.heap.atom_chars(a).clone(),
                    Key::Index(i) => Chars::from_text(&i.to_string()),
                };
                let message = vm.unknown_attribute(&name)?;
                return Err(vm.type_error(&message));
            }
            Ok(kind)
        })
    }

    fn link_and_evaluate(&mut self, m: u32, promise: Handle<Obj>) -> R<()> {
        // The host can have turned `import()` off since the call, between two runs.
        let linked = match self.modules.dynamic {
            true => self.link(m),
            false => Err(self.type_error(NOT_ALLOWED)),
        };
        match linked {
            Ok(()) => {
                let done = self.evaluate(m)?;
                self.then_steps(done, (GIVE_NAMESPACE, REJECT), m, Value::Object(promise))
            }
            Err(Ex::Throw(e)) => self.settle(promise, 2, e),
            Err(e) => Err(e),
        }
    }

    // ---- import.meta ----------------------------------------------------------------------------

    /// The module whose text the running code is from.
    pub(super) fn running_module(&self) -> Option<u32> {
        self.heap.units.get(self.frames.last()?.code.unit).module
    }

    pub(super) fn import_meta(&mut self) -> R<Value> {
        let m = self.running_module().expect("only a module has import.meta");
        if let Some(o) = self.module_at(m).meta {
            return Ok(Value::Object(o));
        }
        let url = self.module_at(m).url.clone();
        self.make_room(url.as_ref().map_or(0, |u| OBJ_BASE + STR_BASE + 2 * u.len() as u64));
        let o = self.heap.new_object(None)?;
        if let Some(url) = url {
            let key = self.heap.intern_permanent("url")?;
            let url = self.new_str(&url)?;
            self.heap.define(o, key, url, PropFlags::DEFAULT)?;
        }
        self.modules.records[m as usize].meta = Some(o);
        Ok(Value::Object(o))
    }

    // ---- modules that wait ----------------------------------------------------------------------

    /// `ExecuteAsyncModule`: start the body of a module that has `await`, and go on when it is done.
    pub(super) fn start_body(&mut self, m: u32) -> R<()> {
        let Value::Object(done) = self.run_body(m)? else {
            unreachable!("an async body gives a promise")
        };
        debug_assert!(matches!(self.heap.class(done), Class::Promise(_)));
        self.then_steps(done, (BODY_DONE, BODY_THREW), m, Value::Undefined)
    }

    /// The module is done, and so are all it waited for: `import()`s and hosts that wait for it are told.
    fn finish_module(&mut self, m: u32) -> R<()> {
        let r = &mut self.modules.records[m as usize];
        r.state = State::Evaluated;
        r.order = None;
        match r.done {
            Some(p) => self.settle(p, 1, Value::Undefined),
            None => Ok(()),
        }
    }

    /// `AsyncModuleExecutionFulfilled`.
    fn body_done(&mut self, m: u32) -> R<()> {
        if self.module_at(m).state == State::Evaluated {
            return Ok(());
        }
        self.finish_module(m)?;
        // The modules that waited for nothing else, in the order in which they began to wait.
        let mut ready: Vec<u32> = Vec::new();
        let mut todo = vec![m];
        while let Some(x) = todo.pop() {
            for i in 0..self.module_at(x).waiting.len() {
                self.heap.budget.charge(1)?;
                let w = self.module_at(x).waiting[i];
                let root = self.module_at(w).cycle_root;
                if root.is_some_and(|r| self.module_at(r).error.is_some()) {
                    continue;
                }
                let r = &mut self.modules.records[w as usize];
                r.pending -= 1;
                if r.pending == 0 {
                    ready.push(w);
                    if !r.code.has_await {
                        todo.push(w);
                    }
                }
            }
        }
        ready.sort_by_key(|&w| self.module_at(w).order);
        for w in ready {
            if self.module_at(w).state == State::Evaluated {
                continue;
            }
            if self.module_at(w).code.has_await {
                self.start_body(w)?;
                continue;
            }
            match self.run_body(w) {
                Ok(_) => self.finish_module(w)?,
                Err(Ex::Throw(e)) => self.with_root(e, |vm| vm.body_threw(w, e))?,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// `AsyncModuleExecutionRejected`: the module and all that wait for it fail with `e`.
    fn body_threw(&mut self, m: u32, e: Value) -> R<()> {
        let mut todo = vec![m];
        while let Some(x) = todo.pop() {
            self.heap.budget.charge(1)?;
            let r = &mut self.modules.records[x as usize];
            if r.state == State::Evaluated {
                continue;
            }
            (r.state, r.order, r.error) = (State::Evaluated, None, Some(e));
            todo.extend(r.waiting.iter().rev());
            if let Some(p) = r.done {
                self.settle(p, 2, e)?;
            }
        }
        Ok(())
    }
}
