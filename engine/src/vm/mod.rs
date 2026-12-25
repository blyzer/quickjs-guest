//! The M1 engine: bytecode compiler and interpreter.
//!
//! The value stack is the root set: every value an operation holds is on it, in
//! a frame, or in a registered root, so the collector can run between any two
//! instructions. Natives that call back into scripts keep their live values on
//! the stack (arguments) or in `temp_roots`.

mod arguments;
mod array;
mod async_fn;
mod async_gen;
mod bigint;
mod binops;
mod buffer;
mod bytes_text;
pub mod code;
mod collection;
pub mod compile;
mod date;
mod desc;
mod destruct;
mod error;
mod eval;
mod free;
mod from_async;
mod function;
mod fuse;
mod generator;
mod ic;
mod interp;
mod iter;
mod iter_helpers;
mod json;
mod math;
mod number;
mod promise;
mod proxy;
mod reflect;
mod regexp;
mod string;
mod sum_precise;
mod symbol;
mod text;
mod typed;
mod uri;
mod weakref;
mod with;
#[cfg(feature = "spike")]
pub use interp::reg;
mod object;
mod ops;
mod props;
mod realm;
mod render;

use crate::arena::Handle;
use crate::atom::Atom;
use crate::budget::{Budget, Trap};
use crate::chars::Chars;
use crate::heap::Heap;
use crate::lang::{Limits, Outcome, Report};
use crate::syntax::ParseContext;
use crate::value::{Obj, Str, Value};
use code::Code;
use std::rc::Rc;

/// A script-visible exception, or a resource limit.
#[derive(Clone, Copy, Debug)]
pub enum Ex {
    Throw(Value),
    Trap(Trap),
    /// A built-in met a case it does not implement yet. Like a trap, script
    /// cannot catch it: the run ends as `Outcome::Unsupported`, never a guess.
    Unsupported(&'static str),
    /// Not an error: the interpreter loop must change its frames before it goes on (push a
    /// generator's frame, or finish one), as `Vm::switch` says. It takes the way of an exception
    /// because that is the one exit every op and every native already has: the loop saves the pc
    /// and calls `unwind`, which does the switch and lets the loop go on with the frame now on
    /// top, so the hot ops carry no test for it. Only `call_at` and the ops of `rare_op` give it,
    /// and only `unwind` and `call_nested` take it; script and natives never see it.
    Switch,
}

/// What `Ex::Switch` asks for (`Vm::frame_switch`).
#[derive(Clone, Copy)]
pub(crate) enum Switch {
    None,
    /// Call the script function whose callee slot is `f_idx` (reached through a bound function).
    Call {
        f_idx: usize,
        argc: usize,
        construct: bool,
    },
    /// Resume the generator `g` with `v` (`mode` 0 `next`, 1 `throw`, 2 `return`), its frame
    /// starting at stack index `sp`. What happens to its result is up to the op that asked.
    Resume {
        g: Handle<Obj>,
        mode: u8,
        v: Value,
        sp: usize,
    },
    /// The running generator, at a `yield*`, hands on the result its delegate gave.
    StarYield(Value),
    /// The body of the running generator returned the value.
    Return(Value),
}

impl From<Trap> for Ex {
    fn from(t: Trap) -> Ex {
        Ex::Trap(t)
    }
}

pub type R<T> = Result<T, Ex>;

/// A property key: an array index, or an atom for everything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    Atom(Atom),
    Index(u32),
}

/// Where a native's arguments are on the value stack.
#[derive(Clone, Copy, Debug)]
pub struct Argv {
    pub base: usize,
    pub len: usize,
}

/// A built-in function: `this`, its arguments, and whether it was called with `new`.
pub type NativeFn = fn(&mut Vm, Value, Argv, bool) -> R<Value>;

pub(crate) struct NativeEntry {
    pub f: NativeFn,
    /// May be called with `new`.
    pub ctor: bool,
    /// Reads `new.target.prototype` itself, after it has checked its arguments (`Vm::take_new_target`).
    pub lazy: bool,
}

#[derive(Clone, Copy)]
pub struct Atoms {
    pub length: Atom,
    pub prototype: Atom,
    pub constructor: Atom,
    pub name: Atom,
    pub message: Atom,
    pub to_string: Atom,
    pub value_of: Atom,
    pub proto: Atom,
    pub get: Atom,
    pub set: Atom,
    pub value: Atom,
    pub writable: Atom,
    pub enumerable: Atom,
    pub configurable: Atom,
    pub done: Atom,
    pub next: Atom,
    /// `return`
    pub ret: Atom,
    /// `throw`
    pub throw: Atom,
    pub then: Atom,
    pub errors: Atom,
    pub status: Atom,
    pub reason: Atom,
    pub last_index: Atom,
    pub index: Atom,
    pub input: Atom,
    pub groups: Atom,
    pub indices: Atom,
    pub exec: Atom,
    pub flags: Atom,
    pub source: Atom,
    /// The names of the proxy traps (`get` and `set` are `get` and `set` above).
    pub t_get_prototype_of: Atom,
    pub t_set_prototype_of: Atom,
    pub t_is_extensible: Atom,
    pub t_prevent_extensions: Atom,
    pub t_get_own_property_descriptor: Atom,
    pub t_define_property: Atom,
    pub t_has: Atom,
    pub t_delete_property: Atom,
    pub t_own_keys: Atom,
    pub t_apply: Atom,
    pub t_construct: Atom,
}

/// The well-known symbols, created with the realm and never collected.
#[derive(Clone, Copy)]
pub struct WellKnown {
    pub iterator: Atom,
    pub async_iterator: Atom,
    pub has_instance: Atom,
    pub is_concat_spreadable: Atom,
    pub match_: Atom,
    pub match_all: Atom,
    pub replace: Atom,
    pub search: Atom,
    pub species: Atom,
    pub split: Atom,
    pub to_primitive: Atom,
    pub to_string_tag: Atom,
    pub unscopables: Atom,
}

pub struct Realm {
    pub sym: WellKnown,
    pub symbol_proto: Handle<Obj>,
    /// The intrinsic `Function.prototype[@@hasInstance]`, which `instanceof` skips calling.
    pub default_has_instance: Value,
    /// %ThrowTypeError% and %Array.prototype.values%, which every arguments object points at.
    pub thrower: Value,
    pub array_values: Value,
    /// The intrinsic `eval`: a call of it by that name is a direct one.
    pub eval: Value,
    pub object_proto: Handle<Obj>,
    pub function_proto: Handle<Obj>,
    pub array_proto: Handle<Obj>,
    pub iterator_proto: Handle<Obj>,
    pub array_iter_proto: Handle<Obj>,
    /// `%GeneratorFunction.prototype.prototype%`, the prototype of generator objects.
    pub generator_proto: Handle<Obj>,
    /// `%GeneratorFunction.prototype%`, the prototype of generator functions.
    pub generator_function_proto: Handle<Obj>,
    /// `%AsyncIteratorPrototype%`.
    pub async_iterator_proto: Handle<Obj>,
    /// `%AsyncGeneratorFunction.prototype.prototype%`, the prototype of async generator objects.
    pub async_generator_proto: Handle<Obj>,
    /// `%AsyncGeneratorFunction.prototype%`.
    pub async_generator_function_proto: Handle<Obj>,
    /// `%AsyncFromSyncIteratorPrototype%`.
    pub async_from_sync_proto: Handle<Obj>,
    pub string_iter_proto: Handle<Obj>,
    pub map_proto: Handle<Obj>,
    pub date_proto: Handle<Obj>,
    pub regexp_proto: Handle<Obj>,
    pub regexp_iter_proto: Handle<Obj>,
    /// The intrinsic `RegExp`, and `RegExp.prototype.exec`, which the matching methods run without
    /// a call when `exec` is still the original.
    pub regexp_ctor: Value,
    pub regexp_exec: Value,
    pub array_buffer_proto: Handle<Obj>,
    pub data_view_proto: Handle<Obj>,
    /// `%TypedArray%.prototype`, and the prototype and constructor of each element type.
    pub typed_array_proto: Handle<Obj>,
    pub typed_protos: [Handle<Obj>; buffer::N_KINDS],
    pub typed_ctors: [Value; buffer::N_KINDS],
    pub typed_array_ctor: Value,
    pub object_ctor: Value,
    pub array_buffer_ctor: Value,
    pub set_proto: Handle<Obj>,
    pub map_iter_proto: Handle<Obj>,
    pub set_iter_proto: Handle<Obj>,
    pub string_proto: Handle<Obj>,
    pub number_proto: Handle<Obj>,
    pub bigint_proto: Handle<Obj>,
    pub boolean_proto: Handle<Obj>,
    pub error_proto: Handle<Obj>,
    pub type_error_proto: Handle<Obj>,
    pub range_error_proto: Handle<Obj>,
    pub reference_error_proto: Handle<Obj>,
    pub syntax_error_proto: Handle<Obj>,
    pub eval_error_proto: Handle<Obj>,
    pub uri_error_proto: Handle<Obj>,
    pub aggregate_error_proto: Handle<Obj>,
    /// `%AsyncFunction.prototype%`, the prototype of async functions.
    pub async_function_proto: Handle<Obj>,
    pub promise_proto: Handle<Obj>,
    /// The intrinsic `Promise`, which `Promise.resolve` and species checks compare against.
    pub promise_ctor: Value,
    /// The natives behind the functions a promise hands out (`vm::promise::F_*`).
    pub promise_fns: [Value; 25],
    /// The native `Proxy.revocable`'s revoke functions are bound over.
    pub proxy_revoke: Value,
    /// The `Iterator` constructor, `%IteratorHelperPrototype%` and `%WrapForValidIteratorPrototype%`.
    pub iterator_ctor: Value,
    pub iterator_helper_proto: Value,
    pub wrap_iter_proto: Value,
    /// `%WeakRef.prototype%` and `%FinalizationRegistry.prototype%`.
    pub weak_ref_proto: Value,
    pub fin_reg_proto: Value,
}

pub(crate) struct Handler {
    pub pc: u32,
    pub sp: usize,
    pub env: Option<Handle<Obj>>,
}

/// Frame kinds (`Frame::kind`). A frame with a kind of 0 is a plain call, and that is the only test
/// the hot return path makes: every other frame sets bit 0 (`FK_NEW`) and sorts itself out on the
/// cold path.
///
/// Called with `new`: a non-object result is replaced by `this`, and the frame owns an entry of
/// `nt_stack`.
pub(crate) const FK_NEW: u8 = 1;
/// The bit that tells an async frame from a constructor frame.
pub(crate) const FK_ASYNC_BIT: u8 = 4;
/// The first segment of an async function, run on the caller's frame stack: the call's value is
/// the function's promise, and the body is saved into its state object at the first `await`.
pub(crate) const FK_ASYNC: u8 = FK_NEW | FK_ASYNC_BIT;
/// The bit that tells a resumed generator's frame.
pub(crate) const FK_GEN_BIT: u8 = 8;
/// The body of a generator, resumed on the frame stack of the code that asked for its next value.
/// Its generator object is the frame's entry of `gen_stack`, and what a `yield`, a `return` or a
/// throw does to the frame below is decided by the op that frame stopped at (`gen_deliver`).
pub(crate) const FK_GEN: u8 = FK_NEW | FK_GEN_BIT;
/// The frames whose body runs inline and suspends into its caller's frame.
pub(crate) const FK_INLINE: u8 = FK_ASYNC_BIT | FK_GEN_BIT;

/// A frame that was called with `new` (and owns an entry of `nt_stack`).
#[inline(always)]
pub(crate) const fn fk_construct(kind: u8) -> bool {
    kind & (FK_NEW | FK_INLINE) == FK_NEW
}

pub(crate) struct Frame {
    pub code: Rc<Code>,
    pub pc: usize,
    /// Stack index of local slot 0.
    pub base: usize,
    /// Stack length to restore when this frame returns.
    pub ret_sp: usize,
    pub env: Option<Handle<Obj>>,
    pub this: Value,
    pub callee: Value,
    pub handlers: Vec<Handler>,
    /// What this frame does when it finishes besides handing back a value: 0 for a plain call,
    /// else a combination of the `FK_*` bits. One byte, tested once on the hot return path.
    pub kind: u8,
    /// The register code this frame runs, when the spike lowered its function.
    #[cfg(feature = "spike")]
    pub reg: Option<Rc<reg::RegCode>>,
}

/// The keys native code holds, as they were: the length of `temp_atoms`, and `listed_indices`.
#[derive(Clone, Copy)]
pub(crate) struct KeyMark {
    atoms: usize,
    indices: usize,
}

pub struct Vm {
    pub heap: Heap,
    pub(crate) codes: Vec<Rc<Code>>,
    pub(crate) stack: Vec<Value>,
    /// How many values `stack` has room for that is counted as memory (`stack_room`).
    pub(crate) stack_counted: usize,
    pub(crate) frames: Vec<Frame>,
    pub(crate) natives: Vec<NativeEntry>,
    pub global: Handle<Obj>,
    /// Top-level `let` and `const`, as properties of a hidden object.
    pub(crate) global_lex: Handle<Obj>,
    pub realm: Realm,
    pub atoms: Atoms,
    /// Values a native keeps alive across a call back into script.
    pub temp_roots: Vec<Value>,
    /// Property-name atoms a native keeps across a call back into script: a
    /// collection must not free them, or the id could name something else.
    pub(crate) temp_atoms: Vec<Atom>,
    /// How many index keys the lists of keys in use hold, next to the names on `temp_atoms`: an index has
    /// no atom, but its place in a list takes memory too.
    pub(crate) listed_indices: usize,
    /// The last name that started like a number, and the number it spells, if any (`Vm::ta_key`). Forgotten by
    /// every collection: the atom may go.
    pub(crate) numeric_name: Option<(Atom, Option<f64>)>,
    /// The template object of each tagged-template site that has run, by the module's base and the
    /// site's number: one object per site, whatever is called.
    pub(crate) template_cache: crate::chars::DetMap<(u32, u32), Handle<Obj>>,
    pub(crate) symbol_registry: symbol::Registry,
    /// `Math.random`'s state: part of the machine, so a run is reproducible.
    pub(crate) rng: [u64; 2],
    /// The clock `Date.now()` reads (`Vm::set_now`): a field of the machine, so a run repeats.
    pub(crate) now_ms: f64,
    pub(crate) native_depth: u32,
    /// Native stack in use, as `stack` counts it: the calls of `native_depth` and other recursion.
    pub(crate) native_stack: u32,
    /// Calls that native code has made so far, wrapping around: whether script can have run since some moment.
    pub(crate) native_calls: u32,
    /// How many proxy operations are running inside one another (a chain of proxies recurses).
    pub(crate) proxy_depth: u32,
    /// The `new.target` the next constructor frame takes, set by `super(...)`; `undefined` means
    /// the callee itself.
    pub(crate) pending_nt: Value,
    /// The `new.target` of the lazy native constructor just entered; it takes it at once.
    pub(crate) lazy_nt: Value,
    /// `new.target` of each frame that was called with `new`, innermost last. It is kept off
    /// the frame so an ordinary call does not pay for it; the frame on top, when it is a
    /// constructor frame, owns the last entry.
    pub(crate) nt_stack: Vec<Value>,
    /// The generators whose bodies are running, innermost last.
    pub(crate) gen_stack: Vec<Handle<Obj>>,
    /// What the `Ex::Switch` now on its way to the interpreter loop asks for.
    pub(crate) switch: Switch,

    /// Promise jobs waiting to run, oldest first (`vm::promise`).
    pub(crate) jobs: std::collections::VecDeque<promise::Job>,
    /// Objects a `WeakRef` was made over or dereferenced since the last `ClearKeptObjects`, in the
    /// order they were first seen, and the same as a set (`vm::weakref`).
    pub(crate) kept: Vec<Handle<Obj>>,
    pub(crate) kept_set: crate::chars::DetSet<Handle<Obj>>,
    /// Finalization registries with a dead cell, waiting to run their callbacks (`vm::weakref`).
    pub(crate) cleanup_queue: std::collections::VecDeque<Handle<Obj>>,
    /// Set by a `yield`: the run of a generator body stopped to yield (and whether the value is
    /// already an iterator result), not to return.
    pub(crate) gen_yielded: Option<bool>,
    /// The body that just suspended did it with `YieldAsync` (a `yield` of an async generator),
    /// not with an `await`.
    pub(crate) ag_yield: bool,
    /// Slot positions of global names, valid while `heap.layout_epoch` matches.
    pub(crate) gcache: Vec<GlobalSlot>,
    /// One inline cache per property site of every loaded function (`ic.rs`).
    pub(crate) ics: Vec<ic::Ic>,
    /// Register code per entry of `codes`, when the spike lowered it.
    #[cfg(feature = "spike")]
    pub(crate) rcodes: Vec<Option<Rc<reg::RegCode>>>,
    #[cfg(feature = "spike")]
    pub(crate) mode: reg::Mode,
    /// Instructions dispatched (stack and register), for the spike's report.
    #[cfg(feature = "spike")]
    pub dispatched: u64,
    /// Dispatch counts per instruction kind, for `vmrun --hist` (`spike_count` builds).
    #[cfg(feature = "spike_count")]
    pub(crate) hist: crate::chars::DetMap<std::mem::Discriminant<code::Op>, (String, u64)>,
    #[cfg(feature = "spike_count")]
    pub(crate) rhist: crate::chars::DetMap<std::mem::Discriminant<reg::ir::RI>, (String, u64)>,
    /// The place of each direct call of `eval` in the loaded code (`vm::eval`).
    pub(crate) eval_sites: Vec<Rc<compile::eval::EvalSite>>,
    /// Source texts, kept for `Function.prototype.toString`.
    pub(crate) sources: Vec<Rc<Vec<char>>>,
}

/// Where a global name was last found: `which` 1 is the global object, 2 the
/// lexical table, 0 means no entry.
#[derive(Clone, Copy)]
pub(crate) struct GlobalSlot {
    pub epoch: u32,
    pub idx: u32,
    pub which: u8,
    pub writable: bool,
}

impl GlobalSlot {
    pub const NONE: GlobalSlot = GlobalSlot {
        epoch: 0,
        idx: 0,
        which: 0,
        writable: false,
    };
}

/// What compiled code and source text cost in the memory model. Constants on purpose (see
/// `exec_module`); a test checks they are not under-estimates on the host.
pub const CODE_OP_BYTES: u64 = 16;
pub const CODE_BASE_BYTES: u64 = 192;
pub const SOURCE_CHAR_BYTES: u64 = 4;

/// Script call depth, and native (re-entrant) depth.
pub const MAX_FRAMES: usize = 1000;
pub const MAX_NATIVE_DEPTH: u32 = 120;
/// Proxy operations nested in one another before the engine gives up with a `RangeError`.
pub const MAX_PROXY_DEPTH: u32 = 400;

impl Vm {
    /// Run `f`, a level of a recursion that takes `bytes` of the native stack each (see `stack`). When
    /// there is no room it is a `RangeError`, like calls nested too deeply.
    #[inline]
    pub(super) fn deeper<T>(&mut self, bytes: u32, f: impl FnOnce(&mut Vm) -> R<T>) -> R<T> {
        if self.native_stack + bytes > crate::stack::LIMIT {
            return Err(self.range_error("Maximum call stack size exceeded"));
        }
        self.native_stack += bytes;
        let r = f(self);
        self.native_stack -= bytes;
        r
    }

    /// Whether native code may call a script: both the number of such calls and the stack are limited.
    #[inline]
    fn may_call(&self) -> bool {
        self.native_depth < MAX_NATIVE_DEPTH && self.native_stack + crate::stack::NATIVE_CALL <= crate::stack::LIMIT
    }

    /// An allowance for one compilation, which starts at this depth of the native stack.
    fn open_meter(&self) -> crate::budget::Meter {
        self.heap.budget.open_meter().at_stack(self.native_stack)
    }

    /// Run `source` as a script under `limits`.
    pub fn run(source: &str, limits: Limits) -> Report {
        Vm::run_steps(&[source], limits)
    }

    /// Run each source in turn on one machine, as a host that evaluates a script and later
    /// another does: the jobs a script queued run before the next starts. The report is that of
    /// the last step run (the first that does not succeed ends the run).
    pub fn run_steps(sources: &[&str], limits: Limits) -> Report {
        Vm::run_steps_with(sources, limits, false)
    }

    /// `run_steps`; with `stress` a collection runs wherever one may (`Heap::stress_gc`), which must
    /// change nothing but the fuel, the memory and the number of collections.
    pub fn run_steps_with(sources: &[&str], limits: Limits, stress: bool) -> Report {
        let budget = Budget::new(limits.fuel, limits.memory);
        let mut vm = match Vm::new(budget) {
            Ok(vm) => vm,
            Err(t) => {
                return Report {
                    outcome: Outcome::Trap(t),
                    fuel_used: 0,
                    mem_peak: 0,
                    collections: 0,
                    fingerprint: 0,
                }
            }
        };
        if stress {
            vm.heap.stress_gc();
        }
        let mut outcome = Outcome::Ok { value: String::new() };
        for source in sources {
            outcome = vm.run_source(source);
            if stress {
                // Nothing that survived may point at something that was freed.
                vm.heap.verify().expect("a consistent heap");
                // And nothing may stay a root once the script is done.
                if !matches!(outcome, Outcome::Trap(_) | Outcome::Unsupported { .. }) {
                    let left = (vm.temp_roots.len(), vm.temp_atoms.len(), vm.listed_indices);
                    assert_eq!(left, (0, 0, 0), "roots left behind");
                }
            }
            if !matches!(outcome, Outcome::Ok { .. }) {
                break;
            }
        }
        #[cfg(feature = "spike")]
        reg::set_last_dispatches(vm.dispatched);
        #[cfg(feature = "spike_count")]
        reg::set_last_hist(&vm);
        Report {
            outcome,
            fuel_used: vm.heap.budget.fuel_used(),
            mem_peak: vm.heap.budget.mem_peak(),
            collections: vm.heap.stats.collections,
            fingerprint: vm.heap.fingerprint(),
        }
    }

    pub fn run_source(&mut self, source: &str) -> Outcome {
        let source: Vec<char> = source.chars().collect();
        let (compiled, decls) = match self.compile_source(source, ParseContext::default(), compile::compile_script) {
            Ok(r) => r,
            Err(compile::CompileError::Syntax(message)) => return Outcome::SyntaxError { message },
            Err(compile::CompileError::Unsupported(what)) => return Outcome::Unsupported { what },
            Err(compile::CompileError::Trap(t)) => return Outcome::Trap(t),
        };
        let result = self
            .check_global_decls(&decls)
            .and_then(|()| self.exec_module(compiled));
        let result = result.and_then(|v| {
            let keep = self.temp_roots.len();
            self.temp_roots.push(v);
            let r = self.render(v);
            self.temp_roots.truncate(keep);
            r
        });
        // The host runs the jobs the script queued once the script is done, as a host does. Its
        // result is already captured, so a job that throws changes nothing; one that runs out
        // of fuel or memory ends the run. A value the script threw is reported after the jobs.
        let keep = self.temp_roots.len();
        if let Err(Ex::Throw(v)) = &result {
            self.temp_roots.push(*v);
        }
        let result = match (self.run_jobs(), result) {
            (Err(Ex::Trap(t)), Ok(_)) => Err(Ex::Trap(t)),
            (_, r) => r,
        };
        self.temp_roots.truncate(keep);
        match result {
            Ok(value) => Outcome::Ok { value },
            Err(Ex::Trap(t)) => Outcome::Trap(t),
            Err(Ex::Unsupported(what)) => Outcome::Unsupported { what: what.to_string() },
            Err(Ex::Switch) => unreachable!("the interpreter loop takes every switch"),
            Err(Ex::Throw(v)) => self.describe_thrown(v),
        }
    }

    /// Add a compiled text's code to the table, and return the index of its first code: the text
    /// itself, whose functions follow it. Code and text stay for the life of the machine.
    fn load(&mut self, compiled: text::Compiled) -> R<u32> {
        let text::Compiled { mut module, source } = compiled;
        self.load_eval_sites(&mut module)?;
        let base = self.codes.len() as u32;
        let source_id = self.sources.len() as u32;
        // Source text and compiled code live as long as the machine; count them.
        // Fixed per-item costs, not `size_of`: struct sizes differ between wasm32 and x86-64,
        // and the cost model must be identical on every target.
        let code_bytes: u64 = module
            .codes
            .iter()
            .map(|c| {
                c.ops.len() as u64 * CODE_OP_BYTES
                    + c.strs.iter().map(|s| s.byte_size()).sum::<u64>()
                    + c.regexps.iter().map(|p| p.mem_bytes()).sum::<u64>()
                    + CODE_BASE_BYTES
            })
            .sum();
        let sites: u64 = module.codes.iter().map(|c| ic::sites(c) as u64).sum();
        let source_bytes = source.len() as u64 * SOURCE_CHAR_BYTES;
        self.heap
            .reserve_external(code_bytes + source_bytes + sites * ic::IC_BYTES)?;
        self.sources.push(source);
        for mut c in module.codes {
            c.base = base;
            ic::assign(&mut c, &mut self.ics);
            #[cfg(not(feature = "spike"))]
            fuse::fuse(&mut c);
            #[cfg(feature = "spike")]
            {
                match self.mode {
                    reg::Mode::Fused => fuse::fuse(&mut c),
                    reg::Mode::Reg => {
                        let r = reg::lower_code(&c);
                        self.rcodes.push(r);
                    }
                    reg::Mode::Stack => {}
                }
                if self.mode != reg::Mode::Reg {
                    self.rcodes.push(None);
                }
            }
            c.source = source_id;
            c.rare_entry |= c.nlocals >= interp::MANY_LOCALS;
            self.codes.push(Rc::new(c));
        }
        Ok(base)
    }

    /// Run a loaded text as a script, in the global scope.
    fn run_loaded(&mut self, first: u32) -> R<Value> {
        let code = self.codes[first as usize].clone();
        self.run_code(code, None)
    }

    /// `load` and `run_loaded` together.
    fn exec_module(&mut self, compiled: text::Compiled) -> R<Value> {
        let first = self.load(compiled)?;
        self.run_loaded(first)
    }

    /// Run the collector on everything it must keep.
    #[inline(never)]
    pub(crate) fn collect(&mut self) {
        self.numeric_name = None;
        self.shrink_stack();
        let mut roots: Vec<Value> = Vec::with_capacity(self.stack.len() + 64);
        roots.extend_from_slice(&self.stack);
        roots.extend_from_slice(&self.temp_roots);
        roots.extend(self.gen_stack.iter().map(|g| Value::Object(*g)));
        roots.extend_from_slice(&self.nt_stack);
        roots.extend([self.pending_nt, self.lazy_nt]);
        for f in &self.frames {
            roots.push(f.this);
            roots.push(f.callee);
            roots.extend(f.env.map(Value::Object));
            roots.extend(f.handlers.iter().filter_map(|h| h.env).map(Value::Object));
        }
        roots.push(Value::Object(self.global));
        roots.push(Value::Object(self.global_lex));
        let r = &self.realm;
        for h in [
            r.object_proto,
            r.function_proto,
            r.array_proto,
            r.iterator_proto,
            r.array_iter_proto,
            r.generator_proto,
            r.generator_function_proto,
            r.async_iterator_proto,
            r.async_generator_proto,
            r.async_generator_function_proto,
            r.async_from_sync_proto,
            r.string_iter_proto,
            r.map_proto,
            r.date_proto,
            r.regexp_proto,
            r.regexp_iter_proto,
            r.array_buffer_proto,
            r.data_view_proto,
            r.typed_array_proto,
            r.set_proto,
            r.map_iter_proto,
            r.set_iter_proto,
            r.string_proto,
            r.number_proto,
            r.bigint_proto,
            r.boolean_proto,
            r.error_proto,
            r.type_error_proto,
            r.range_error_proto,
            r.reference_error_proto,
            r.syntax_error_proto,
            r.eval_error_proto,
            r.uri_error_proto,
            r.aggregate_error_proto,
            r.async_function_proto,
            r.promise_proto,
        ] {
            roots.push(Value::Object(h));
        }
        roots.extend(self.realm.typed_protos.iter().map(|&h| Value::Object(h)));
        roots.extend(self.realm.typed_ctors);
        roots.push(self.realm.typed_array_ctor);
        roots.push(self.realm.object_ctor);
        roots.push(self.realm.array_buffer_ctor);
        roots.push(self.realm.promise_ctor);
        roots.push(self.realm.regexp_ctor);
        roots.extend(self.template_cache.values().map(|&h| Value::Object(h)));
        roots.push(self.realm.regexp_exec);
        roots.extend(self.realm.promise_fns);
        for j in &self.jobs {
            roots.extend_from_slice(&[j.a, j.b, j.c, j.d, j.e]);
        }
        roots.extend(self.kept.iter().map(|&o| Value::Object(o)));
        roots.extend(self.cleanup_queue.iter().map(|&o| Value::Object(o)));
        roots.push(self.realm.thrower);
        roots.push(self.realm.array_values);
        roots.push(self.realm.eval);
        roots.push(self.realm.proxy_revoke);
        roots.push(self.realm.iterator_ctor);
        roots.push(self.realm.iterator_helper_proto);
        roots.push(self.realm.wrap_iter_proto);
        roots.push(self.realm.weak_ref_proto);
        roots.push(self.realm.fin_reg_proto);
        self.heap.collect(&roots, &self.temp_atoms);
        self.queue_dead_registries();
        // One call may have needed a long list of names; its room is not kept for the next.
        if self.temp_atoms.capacity() > 4096 && self.temp_atoms.len() < 1024 {
            self.temp_atoms.shrink_to(1024);
        }
    }

    /// Collect if `bytes` more do not fit now. Native code asks this before it takes much at once, so that
    /// whether it fits depends on what is alive and not on how much garbage waits, which the limit decides.
    /// Only where script could run as well: what the caller goes on with has to be rooted.
    #[inline]
    pub(crate) fn make_room(&mut self, bytes: u64) {
        if self.heap.budget.check_fits(bytes).is_err() {
            self.collect();
        }
    }

    /// `Heap::flat` where script could run as well (see `make_room`): the text of a rope is made with the
    /// garbage out of the way if it does not fit otherwise.
    pub(crate) fn flat_in_room(&mut self, h: Handle<Str>) -> Result<Chars, Trap> {
        match self.heap.flat(h) {
            Err(Trap::OutOfMemory) => {
                self.temp_roots.push(Value::String(h));
                self.collect();
                self.temp_roots.pop();
                self.heap.flat(h)
            }
            r => r,
        }
    }

    /// The name and message of a thrown value, for the outcome.
    fn describe_thrown(&mut self, v: Value) -> Outcome {
        let is_error = matches!(v, Value::Object(h) if matches!(self.heap.class(h), crate::value::Class::Error(_)));
        let (name, message) = if is_error {
            let n = self.with_root(v, |vm| vm.get_text(v, vm.atoms.name));
            let m = self.get_text(v, self.atoms.message);
            match (n, m) {
                (Ok(n), Ok(m)) => (n, m),
                (Err(Ex::Trap(t)), _) | (_, Err(Ex::Trap(t))) => return Outcome::Trap(t),
                _ => ("Error".to_string(), String::new()),
            }
        } else {
            let m = self.to_string(v).and_then(|s| Ok(self.heap.to_rust_string(s)?));
            match m {
                Ok(m) => ("Uncaught".to_string(), m),
                Err(Ex::Trap(t)) => return Outcome::Trap(t),
                Err(_) => ("Uncaught".to_string(), "?".to_string()),
            }
        };
        Outcome::Error { name, message }
    }

    fn get_text(&mut self, v: Value, key: Atom) -> R<String> {
        let x = self.get_value(v, Key::Atom(key))?;
        let s = self.to_string(x)?;
        Ok(self.heap.to_rust_string(s)?)
    }
}

/// Run `source` on a fresh machine: the one entry point the harnesses use.
pub fn run(source: &str, limits: Limits) -> Report {
    Vm::run(source, limits)
}

#[cfg(test)]
mod cost_tests {
    use super::*;

    #[test]
    fn the_cost_constants_are_not_under_estimates() {
        assert!(std::mem::size_of::<code::Op>() as u64 <= CODE_OP_BYTES);
        let code = std::mem::size_of::<code::Code>() as u64;
        assert!(
            code <= CODE_BASE_BYTES,
            "Code is {code} bytes, the constant is {CODE_BASE_BYTES}"
        );
        assert!(std::mem::size_of::<ic::Ic>() as u64 <= ic::IC_BYTES);
        assert_eq!(std::mem::size_of::<char>() as u64, SOURCE_CHAR_BYTES);
    }
}
