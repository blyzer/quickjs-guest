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
mod clock;
pub mod code;
mod collection;
pub mod compile;
mod date;
mod desc;
mod destruct;
mod dispose;
mod error;
mod eval;
mod free;
mod from_async;
mod function;
mod fuse;
mod generator;
pub mod host;
mod host_globals;
mod ic;
mod import_call;
mod interp;
mod iter;
mod iter_helpers;
mod json;
mod math;
pub mod module;
mod number;
mod promise;
mod proxy;
mod reflect;
mod regexp;
mod regexp_statics;
mod set_methods;
pub mod steps;
mod string;
mod sum_precise;
mod symbol;
mod text;
mod typed;
pub(crate) mod units;
mod uri;
mod weakref;
mod with;
#[cfg(feature = "spike")]
pub use interp::reg;
mod object;
mod ops;
pub(crate) mod props;
mod realm;
mod recover;
mod render;

use crate::arena::Handle;
use crate::atom::Atom;
use crate::budget::{Budget, Gate, RoomFor, Trap, TIGHT};
use crate::chars::Chars;
use crate::heap::Heap;
use crate::lang::{Limits, Outcome, Report};
use crate::syntax::{ParseContext, Source};
use crate::value::{Obj, Str, Value, BLOCK, JOB_BYTES, KEPT_BYTES};
use code::Code;
pub(crate) use iter_helpers::is_helper_running;
use std::rc::Rc;
use units::{Parts, Unit};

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
    /// The short way of a call that needs neither a conversion nor a collection.
    pub quick: Option<QuickFn>,
}

/// The whole of a call without `new`, whose callee, `this` and this many arguments are on top of the stack. `None` if
/// nothing was done, and `NativeEntry::f` has to be called.
pub(crate) type QuickFn = fn(&mut Vm, usize) -> Option<Value>;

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
    pub dispose: Atom,
    pub async_dispose: Atom,
}

pub struct Realm {
    pub sym: WellKnown,
    pub symbol_proto: Handle<Obj>,
    /// The intrinsic `Function.prototype[@@hasInstance]`, which `instanceof` skips calling.
    pub default_has_instance: Value,
    /// %ThrowTypeError% and %Array.prototype.values%, which every arguments object points at.
    pub thrower: Value,
    pub array_values: Value,
    /// The `next` of `Set` and of `Map` iterators, which needs no call where a `Set` method takes a set's keys.
    pub coll_iter_next: [Value; 2],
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
    pub suppressed_error_proto: Handle<Obj>,
    /// The prototypes of `DisposableStack` and `AsyncDisposableStack`.
    pub disposable_protos: [Handle<Obj>; 2],
    /// `%AsyncFunction.prototype%`, the prototype of async functions.
    pub async_function_proto: Handle<Obj>,
    pub promise_proto: Handle<Obj>,
    /// The intrinsic `Promise`, which `Promise.resolve` and species checks compare against.
    pub promise_ctor: Value,
    /// The natives behind the functions a promise hands out (`vm::promise::F_*`).
    pub promise_fns: [Value; 28],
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

impl Realm {
    /// Everything the realm keeps alive: script can delete each global that leads to one of these. The pattern names every
    /// field, so that a new one does not compile before it is here (or is a permanent atom).
    fn push_roots(&self, roots: &mut Vec<Value>) {
        let Realm {
            sym: _,
            symbol_proto,
            default_has_instance,
            thrower,
            array_values,
            coll_iter_next,
            eval,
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
            regexp_ctor,
            regexp_exec,
            array_buffer_proto,
            data_view_proto,
            typed_array_proto,
            typed_protos,
            typed_ctors,
            typed_array_ctor,
            object_ctor,
            array_buffer_ctor,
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
            promise_ctor,
            promise_fns,
            proxy_revoke,
            iterator_ctor,
            iterator_helper_proto,
            wrap_iter_proto,
            weak_ref_proto,
            fin_reg_proto,
        } = self;
        roots.extend(
            [
                symbol_proto,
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
                array_buffer_proto,
                data_view_proto,
                typed_array_proto,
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
                &disposable_protos[0],
                &disposable_protos[1],
                async_function_proto,
                promise_proto,
            ]
            .map(|&h| Value::Object(h)),
        );
        roots.extend(typed_protos.map(Value::Object));
        roots.extend([
            default_has_instance,
            thrower,
            array_values,
            eval,
            regexp_ctor,
            regexp_exec,
            typed_array_ctor,
            object_ctor,
            array_buffer_ctor,
            promise_ctor,
            proxy_revoke,
            iterator_ctor,
            iterator_helper_proto,
            wrap_iter_proto,
            weak_ref_proto,
            fin_reg_proto,
        ]);
        roots.extend(typed_ctors);
        roots.extend(coll_iter_next);
        roots.extend(promise_fns);
    }
}

pub(crate) struct Handler {
    pub pc: u32,
    /// The height of the value stack, which has less than 2^32 values, as a generator that is saved assumes too.
    pub sp: u32,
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
    /// Its open `try` handlers are those of `Vm::handlers` from here on.
    pub handlers: usize,
    /// What this frame does when it finishes besides handing back a value: 0 for a plain call,
    /// else a combination of the `FK_*` bits. One byte, tested once on the hot return path.
    pub kind: u8,
    /// The register code this frame runs, when the spike lowered its function.
    #[cfg(feature = "spike")]
    pub reg: Option<Rc<reg::RegCode>>,
}

/// The keys native code holds, as they were: the length of `temp_atoms`, `listed_indices` and `kept_bytes`.
#[derive(Clone, Copy)]
pub(crate) struct KeyMark {
    atoms: usize,
    indices: usize,
    bytes: u64,
}

/// What a run is told of the host behind it (`Vm::run_watched`): by default nothing.
#[derive(Clone, Copy, Debug)]
pub struct Watch {
    pub gate: Option<Gate>,
    /// How many loops and calls the program may take (`Budget::begin`).
    pub turns: u64,
    /// The host's own memory (`Budget::with_memory`).
    pub room_for: Option<RoomFor>,
}

impl Default for Watch {
    fn default() -> Watch {
        Watch {
            gate: None,
            turns: u64::MAX,
            room_for: None,
        }
    }
}

pub struct Vm {
    pub heap: Heap,
    pub(crate) stack: Vec<Value>,
    /// How many values `stack` has room for that is counted as memory (`stack_room`).
    pub(crate) stack_counted: usize,
    /// The open `try` handlers of all frames, and how many of them there is counted room for (`handler_room`).
    pub(crate) handlers: Vec<Handler>,
    pub(crate) handlers_counted: usize,
    pub(crate) frames: Vec<Frame>,
    pub(crate) natives: Vec<NativeEntry>,
    pub global: Handle<Obj>,
    /// The same as a value: the `this` of a plain call.
    pub(crate) global_this: Value,
    /// Top-level `let` and `const`, as properties of a hidden object.
    pub(crate) global_lex: Handle<Obj>,
    pub realm: Realm,
    pub atoms: Atoms,
    /// Values a native keeps alive across a call back into script.
    pub temp_roots: Vec<Value>,
    /// Property-name atoms a native keeps across a call back into script: a
    /// collection must not free them, or the id could name something else.
    pub(crate) temp_atoms: Vec<Atom>,
    /// `room_to_take` gave away room since the last `room_after_growth`.
    pub(crate) room_taken: bool,
    /// How many index keys the lists of keys in use hold, next to the names on `temp_atoms`: an index has
    /// no atom, but its place in a list takes memory too.
    pub(crate) listed_indices: usize,
    /// The bytes of the keys in use and of what natives keep next to them, and how many of these count as
    /// memory (`count_kept`).
    pub(crate) kept_bytes: u64,
    pub(crate) kept_counted: u64,
    /// The last name that started like a number, and the number it spells, if any (`Vm::ta_key`). Forgotten by
    /// every collection: the atom may go.
    pub(crate) numeric_name: Option<(Atom, Option<f64>)>,
    pub(crate) symbol_registry: symbol::Registry,
    /// `Math.random`'s state: part of the machine, so a run is reproducible.
    pub(crate) rng: [u64; 2],
    /// The clock `Date.now()` reads.
    pub(crate) clock: clock::Clock,
    /// What `performance.now()` counts from.
    pub(crate) time_origin: f64,
    pub(crate) native_depth: u32,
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
    /// Going on after a stop (`vm::recover`).
    pub(crate) recovery: recover::Recovery,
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
    /// What `RegExp.$1` and the like tell of.
    pub(crate) last_match: regexp_statics::LastMatch,
    /// The host's modules, and those that were loaded (`vm::module`).
    pub(crate) modules: module::Modules,
    /// The host of a session, and what it owes answers to (`vm::host`).
    pub(crate) host: Option<Box<host::HostState>>,
    /// The message of the `RangeError` for a stack overflow. A host whose scripts know other words sets them.
    pub overflow_text: &'static str,
}

/// What compiled code and source text cost in the memory model, with the prices in `units.rs`. Constants on
/// purpose (see `units::code_bytes`); a test checks they are not under-estimates on the host.
pub const CODE_OP_BYTES: u64 = 16;
pub const CODE_BASE_BYTES: u64 = 256;
/// The jump table of a `finally`, and one entry of it.
pub const FIN_TABLE_BYTES: u64 = 24 + BLOCK;
pub const FIN_ACTION_BYTES: u64 = 24;
pub const SOURCE_CHAR_BYTES: u64 = 4;

/// Script call depth, and native (re-entrant) depth.
pub const MAX_FRAMES: usize = 1000;
pub const MAX_NATIVE_DEPTH: u32 = 120;
/// Proxy operations nested in one another before the engine gives up with a `RangeError`.
pub const MAX_PROXY_DEPTH: u32 = 400;

/// What `Vm::make_room` leaves next to the bytes it is asked for: enough for the few small things that are
/// made right after them, before the next instruction may collect.
const ROOM_SLACK: u64 = 12 * 1024;
/// The part of it that is asked for even if a collection may gain little: a few records, like the shape and the
/// property after a long name.
const LEAST_SLACK: u64 = 1024;
/// How many turns of a loop `room_each` asks for at once.
const ROOM_TURNS: u32 = 64;

impl Vm {
    /// Run `f`, a level of a recursion that takes `bytes` of the native stack each (see `stack`). When
    /// there is no room it is a `RangeError`, like calls nested too deeply.
    #[inline]
    pub(super) fn deeper<T>(&mut self, bytes: u32, f: impl FnOnce(&mut Vm) -> R<T>) -> R<T> {
        if self.heap.budget.native_stack + bytes > crate::stack::LIMIT {
            return Err(self.stack_overflow());
        }
        self.heap.budget.native_stack += bytes;
        let r = f(self);
        self.heap.budget.native_stack -= bytes;
        r
    }

    /// Whether native code may call a script: both the number of such calls and the stack are limited.
    #[inline]
    fn may_call(&self) -> bool {
        self.native_depth < MAX_NATIVE_DEPTH
            && self.heap.budget.native_stack + crate::stack::NATIVE_CALL <= crate::stack::LIMIT
    }

    /// An allowance for one compilation, which starts at this depth of the native stack.
    fn open_meter(&self) -> crate::budget::Meter {
        self.heap.budget.open_meter()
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
        Vm::run_program(steps::Program::scripts(sources), limits, stress)
    }

    /// Run the steps of a program, as `run_steps_with` does for scripts, on a machine with its modules.
    pub fn run_program(program: steps::Program, limits: Limits, stress: bool) -> Report {
        Vm::run_watched(program, limits, stress, &Watch::default())
    }

    /// `run_program` with a host behind it.
    pub fn run_watched(program: steps::Program, limits: Limits, stress: bool, watch: &Watch) -> Report {
        let budget = match watch.room_for {
            Some(f) => Budget::with_memory(limits.fuel, limits.memory, f),
            None => Budget::new(limits.fuel, limits.memory),
        };
        let mut vm = match Vm::new(budget) {
            Ok(vm) => vm,
            Err(t) => {
                return Report {
                    outcome: Outcome::Trap(t),
                    fuel_used: 0,
                    mem_peak: 0,
                    collections: 0,
                    fingerprint: 0,
                    turns: 0,
                }
            }
        };
        // `limits.fuel` is that of the whole run, the making of the machine included.
        let left = limits.fuel.saturating_sub(vm.heap.budget.fuel_used());
        vm.heap.budget.begin(left, watch.turns);
        vm.set_gate(watch.gate);
        if stress {
            vm.heap.stress_gc();
        }
        let mut outcome = Outcome::Ok { value: String::new() };
        let mut steps = program.steps;
        if let Err(e) = vm.set_modules(program.modules) {
            let message = format!("{e:?}");
            let name = "ModuleConfigError".to_string();
            outcome = Outcome::Error { name, message };
            steps.clear();
        }
        if program.eval_script && vm.install_eval_script().is_err() {
            outcome = Outcome::Trap(Trap::OutOfMemory);
            steps.clear();
        }
        for step in &steps {
            outcome = match step {
                steps::Step::Script(source) => vm.run_source(source),
                steps::Step::Module(key) => vm.run_module(key),
            };
            if stress {
                // Nothing that survived may point at something that was freed.
                vm.heap.verify().expect("a consistent heap");
                // A run that a limit stopped can leave jobs, and targets of `WeakRef`s that its last job looked at.
                let waiting = JOB_BYTES * vm.jobs.len() as u64 + KEPT_BYTES * vm.kept.len() as u64;
                assert_eq!(
                    vm.heap.recount() + waiting,
                    vm.heap.budget.mem_used(),
                    "bytes miscounted"
                );
                // And nothing may stay a root once the script is done.
                if !matches!(outcome, Outcome::Trap(_) | Outcome::Unsupported { .. }) {
                    let left = (vm.temp_roots.len(), vm.temp_atoms.len(), vm.listed_indices);
                    assert_eq!(left, (0, 0, 0), "roots left behind");
                    assert_eq!((vm.kept_bytes, vm.kept_counted), (0, 0), "keys still counted");
                    assert!(vm.heap.units.running.is_empty(), "code still kept");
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
            turns: vm.heap.budget.turns(),
        }
    }

    /// Ask `gate` now and then from here on whether to stop. A program that it lets go on does not change by it.
    pub fn set_gate(&mut self, gate: Option<Gate>) {
        self.heap.budget.set_gate(gate);
    }

    /// Before another program of a host that keeps the machine: it may use memory up to `limit`. When a program before it
    /// left too little to start with, or `is_short` says that the last one met a limit, garbage goes first, at nobody's
    /// expense. If that is not it, this one gets `grace` more bytes: a program that lets go of something is small, but
    /// not nothing. `Budget::begin` is for its fuel, before or after this.
    pub fn start_program(&mut self, limit: u64, grace: u64, is_short: bool) {
        self.heap.set_mem_limit(limit);
        if self.needs_recovery() {
            self.recover();
        }
        self.make_ready();
        if is_short || self.heap.budget.is_starved() || self.heap.budget.room() < grace {
            let own = self.heap.budget.lend();
            self.collect_now();
            self.heap.budget.give_back(own);
            if self.heap.budget.room() < grace {
                self.heap.set_mem_limit(limit.saturating_add(grace));
            }
        }
    }

    pub fn run_source(&mut self, source: &str) -> Outcome {
        if let Some(stopped) = self.fail_cut_off().err().and_then(|e| Vm::stopped(&e)) {
            return stopped;
        }
        let count = source.chars().count();
        // The text would not fit: `compile_source` finds that too, but only once it is here.
        if self.heap.check_real(SOURCE_CHAR_BYTES * count as u64).is_err() {
            return Outcome::Trap(Trap::OutOfMemory);
        }
        let mut text = Source::with_capacity(count, 0);
        text.push_str(source);
        let source = text;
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
        self.finish_run(result)
    }

    /// The outcome for the host if `e` is a limit or something unsupported.
    fn stopped(e: &Ex) -> Option<Outcome> {
        match e {
            Ex::Trap(t) => Some(Outcome::Trap(*t)),
            Ex::Unsupported(what) => Some(Outcome::Unsupported { what: what.to_string() }),
            _ => None,
        }
    }

    /// Run the jobs a script or module queued, and give the outcome of its own `result`.
    fn finish_run(&mut self, result: R<String>) -> Outcome {
        // What the text for the host takes counts as long as anything can run.
        let held = result.as_ref().map_or(0, |text| text.len() as u64);
        // The host runs the jobs the script queued once the script is done, as a host does. Its
        // result is already captured, so a job that throws changes nothing; one that meets a limit
        // or something unsupported ends the run, and the host is told that and not the result: jobs
        // are left. A value the script threw is reported after the jobs.
        let keep = self.temp_roots.len();
        if let Err(Ex::Throw(v)) = &result {
            self.temp_roots.push(*v);
        }
        if matches!(result, Err(Ex::Trap(_) | Ex::Unsupported(_))) {
            self.cut_off_modules();
        }
        self.recovery.stopped |= self.is_cut(&result);
        let jobs = if self.recovery.stopped { Ok(()) } else { self.run_jobs() };
        if jobs.is_err() {
            self.cut_off_modules();
        }
        let result = match (jobs, result) {
            (Err(stop), Ok(_) | Err(Ex::Throw(_))) => Err(stop),
            (_, r) => r,
        };
        self.temp_roots.truncate(keep);
        self.heap.budget.release_external(held);
        match result {
            Ok(value) => Outcome::Ok { value },
            Err(Ex::Trap(t)) => Outcome::Trap(t),
            Err(Ex::Unsupported(what)) => Outcome::Unsupported { what: what.to_string() },
            Err(Ex::Switch) => unreachable!("the interpreter loop takes every switch"),
            Err(Ex::Throw(v)) => self.describe_thrown(v),
        }
    }

    /// Load a compiled text and go on with `f`, which runs it or keeps it: until `f` returns the unit stays. The
    /// text belongs to `module`, and `outer` is the unit it was compiled inside of, if any.
    fn with_loaded<T>(
        &mut self,
        compiled: text::Compiled,
        module: Option<u32>,
        outer: Option<Handle<Unit>>,
        f: impl FnOnce(&mut Vm, Handle<Unit>) -> R<T>,
    ) -> R<T> {
        let text::Compiled { module: code, source } = compiled;
        let parts = Parts {
            module: code,
            source,
            origin: module,
            outer,
        };
        let bytes = parts.bytes();
        if self.lacks_room(bytes, true) {
            // Nothing keeps its names yet.
            let atoms = self.temp_atoms.len();
            self.temp_atoms.extend_from_slice(&parts.module.names);
            self.collect_for(bytes);
            self.temp_atoms.truncate(atoms);
        }
        #[cfg(feature = "spike")]
        let mode = self.mode;
        let unit = self.heap.add_unit(parts, |c| {
            ic::assign(c);
            #[cfg(not(feature = "spike"))]
            fuse::fuse(c);
            #[cfg(feature = "spike")]
            match mode {
                reg::Mode::Fused => fuse::fuse(c),
                reg::Mode::Reg => c.reg = reg::lower_code(c),
                reg::Mode::Stack => {}
            }
            c.rare_entry |= c.nlocals >= interp::MANY_LOCALS;
        })?;
        let running = self.heap.units.running.len();
        self.heap.units.running.push(unit);
        let r = f(self, unit);
        self.heap.units.running.truncate(running);
        r
    }

    /// Load a compiled text and run it as a script, in the global scope. What `Function` and `eval` compile
    /// belongs to the module that calls them.
    fn exec_module(&mut self, compiled: text::Compiled) -> R<Value> {
        let module = self.running_module();
        self.with_loaded(compiled, module, None, |vm, unit| vm.run_unit(unit, None))
    }

    /// What `Budget::step_due` found to do before the next instruction. If the host says stop, that instruction is
    /// the last (see `Budget::check_stop`).
    #[inline(never)]
    pub(crate) fn attend(&mut self) {
        let _ = self.heap.budget.ask();
        let wants_memory = self.heap.budget.is_look_due() && self.look_around();
        if wants_memory || self.heap.should_collect() {
            self.collect();
        }
        self.heap.budget.aim();
    }

    /// Where the host's memory can run out: see to what an instruction takes without a question, and say whether to
    /// collect.
    #[cold]
    #[inline(never)]
    fn look_around(&mut self) -> bool {
        // An instruction pushes without a test. Before the next look here they push so many values at most.
        const PUSHES: usize = 2 * crate::budget::LOOK_EVERY as usize;
        fn keep_spare<T>(list: &mut Vec<T>) -> Result<(), Trap> {
            if list.capacity() >= PUSHES && list.capacity() - list.len() < PUSHES {
                let twice = list.len();
                crate::budget::grow_list(list, PUSHES, twice)?;
            }
            Ok(())
        }
        let spare = keep_spare(&mut self.stack)
            .and_then(|()| keep_spare(&mut self.temp_roots))
            .and_then(|()| keep_spare(&mut self.temp_atoms));
        if spare.is_err() {
            self.heap.budget.starve();
            return false;
        }
        self.heap.look_at_places();
        self.heap.budget.look()
    }

    /// Run the collector on everything it must keep.
    #[inline(never)]
    pub(crate) fn collect(&mut self) {
        self.numeric_name = None;
        self.shrink_stack();
        self.shrink_handlers();
        // The few that are not in a list.
        let mut few: Vec<Value> = Vec::with_capacity(256);
        few.extend([self.pending_nt, self.lazy_nt]);
        for f in &self.frames {
            few.push(f.this);
            few.push(f.callee);
            few.extend(f.env.map(Value::Object));
        }
        few.push(Value::Object(self.global));
        few.push(Value::Object(self.global_lex));
        self.realm.push_roots(&mut few);
        self.modules.roots(&mut few);
        few.extend(self.last_match.roots());
        few.extend(self.recovery.roots());
        // Handlers opened one inside the other have the same scope as a rule.
        let mut last = None;
        let mut scopes = 0;
        for h in &self.handlers {
            if h.env != last {
                last = h.env;
                scopes += usize::from(last.is_some());
            }
        }
        let count = few.len()
            + self.stack.len()
            + self.temp_roots.len()
            + self.gen_stack.len()
            + self.nt_stack.len()
            + scopes
            + 5 * self.jobs.len()
            + self.kept.len()
            + self.cleanup_queue.len()
            + self.host.as_ref().map_or(0, |h| h.roots().count());
        let each_root = |f: &mut dyn FnMut(&Value)| {
            for list in [&few, &self.stack, &self.temp_roots, &self.nt_stack] {
                list.iter().for_each(&mut *f);
            }
            let mut object = |o: &Handle<Obj>| f(&Value::Object(*o));
            self.gen_stack.iter().for_each(&mut object);
            self.kept.iter().for_each(&mut object);
            self.cleanup_queue.iter().for_each(&mut object);
            self.host.iter().flat_map(|h| h.roots()).for_each(&mut object);
            let mut last = None;
            for h in &self.handlers {
                if h.env != last {
                    last = h.env;
                    last.iter().for_each(&mut object);
                }
            }
            for j in &self.jobs {
                [j.a, j.b, j.c, j.d, j.e].iter().for_each(&mut *f);
            }
        };
        self.heap.collect_from(count, &each_root, &self.temp_atoms);
        self.queue_dead_registries();
        // One call may have needed a long list; its room is not kept for the next.
        if self.temp_roots.capacity() > 4096 && self.temp_roots.len() < 1024 {
            self.temp_roots.shrink_to(1024);
        }
        if self.temp_atoms.capacity() > 4096 && self.temp_atoms.len() < 1024 {
            self.temp_atoms.shrink_to(1024);
        }
    }

    /// Whether to collect before `bytes` more are taken: they do not fit now with `ROOM_SLACK` to spare. `exact` is
    /// what is really taken and not a guess, so if it does not fit with `LEAST_SLACK` either, a collection is the only way.
    /// Otherwise it has to be worth it (`Heap::is_short`).
    #[inline(always)]
    pub(crate) fn lacks_room(&self, bytes: u64, exact: bool) -> bool {
        (self.heap.is_stressed() || self.heap.budget.check_fits(bytes.saturating_add(ROOM_SLACK)).is_err())
            && self.is_worth_a_collection(bytes, exact)
    }

    #[cold]
    #[inline(never)]
    fn is_worth_a_collection(&self, bytes: u64, exact: bool) -> bool {
        self.heap.is_stressed()
            || !self.heap.is_short(if exact { bytes } else { 0 })
            || (exact && self.heap.budget.check_fits(bytes.saturating_add(LEAST_SLACK)).is_err())
    }

    #[cold]
    #[inline(never)]
    pub(super) fn collect_for(&mut self, bytes: u64) {
        self.collect_now();
        // Barely enough is too little as well: the next request would find it gone.
        let short = self
            .heap
            .budget
            .check_fits(bytes.saturating_add(ROOM_SLACK).saturating_mul(2))
            .is_err();
        self.heap.set_short(short);
    }

    /// Collect if `bytes` more do not fit now. Native code asks this before it takes much at once, so that
    /// whether it fits depends on what is alive and not on how much garbage waits, which the limit decides:
    /// a limit that works keeps working when it is raised. Only where script could run as well: what the
    /// caller goes on with has to be rooted. A stress run (`Heap::stress_gc`) collects here every time.
    #[inline]
    pub(crate) fn make_room(&mut self, bytes: u64) {
        if self.lacks_room(bytes, true) {
            self.collect_for(bytes);
        }
    }

    /// `make_room` for what may take less than `bytes`.
    #[inline]
    pub(crate) fn expect_room(&mut self, bytes: u64) {
        if self.lacks_room(bytes, false) {
            self.collect_for(bytes);
        }
    }

    /// Collect if exactly `bytes`, which are taken next, do not fit. Nothing else may keep the values `held`. If they fit
    /// there is no reason to: the interpreter collects before its next instruction if little is left then, and a loop
    /// that was promised room asks again (`room_after_growth`). So what grows again and again with nothing dying
    /// is not a reason to collect again and again. As the bytes are taken, they are no reason for another collection.
    #[inline]
    pub(crate) fn room_to_take(&mut self, held: &[Value], bytes: u64) {
        self.room_taken |= bytes > 0;
        if self.heap.budget.check_fits(bytes).is_err() || self.heap.is_stressed() {
            self.collect_to_take(held, bytes);
        }
    }

    #[cold]
    #[inline(never)]
    fn collect_to_take(&mut self, held: &[Value], bytes: u64) {
        let keep = self.temp_roots.len();
        self.temp_roots.extend_from_slice(held);
        self.collect_now();
        self.temp_roots.truncate(keep);
        self.heap.will_take(bytes);
    }

    /// Whether a loop asks for room before it makes its value number `i`, for `ROOM_TURNS` at once. A stress run of a
    /// debug build asks every time, as few tests have long loops.
    #[inline(always)]
    pub(crate) fn is_room_turn(&self, i: usize) -> bool {
        (i as u32).is_multiple_of(ROOM_TURNS) || self.is_eager()
    }

    /// Whether what asks for room only now and then, or only for something large, is to do it always.
    #[inline(always)]
    pub(crate) fn is_eager(&self) -> bool {
        cfg!(debug_assertions) && self.heap.is_stressed()
    }

    /// Room in a loop that makes a value of at most `each` bytes on every turn, before turn `i`: now and then for many
    /// turns at once, if that is worth it, and always for this one.
    #[inline]
    pub(crate) fn room_each(&mut self, i: usize, each: u64) {
        if self.is_room_turn(i) {
            self.expect_room(u64::from(ROOM_TURNS) * each);
        }
        self.last_room(each);
    }

    /// Collect if `bytes` more do not fit with `LEAST_SLACK` to spare, however little the last collection gave: what the caller
    /// goes on with takes up to that much, and nothing can collect before it is done. `expect_room` may have found that
    /// it would gain little, as it cannot see that something large has died.
    #[inline(always)]
    pub(crate) fn last_room(&mut self, bytes: u64) {
        if self.lacks_last_room(bytes) || self.is_eager() {
            self.collect_for(bytes);
        }
    }

    /// `last_room` where nothing else keeps `v`.
    #[inline(always)]
    pub(crate) fn last_room_beside(&mut self, v: Value, bytes: u64) {
        if self.lacks_last_room(bytes) || self.is_eager() {
            self.collect_beside(v, bytes);
        }
    }

    #[inline(always)]
    pub(crate) fn lacks_last_room(&self, bytes: u64) -> bool {
        // Decided when this is compiled for most callers, which leaves one comparison where there is much room.
        (bytes + LEAST_SLACK > TIGHT || self.heap.budget.is_tight())
            && self.heap.budget.check_fits(bytes + LEAST_SLACK).is_err()
            && self.heap.has_taken_since(bytes)
    }

    /// In a loop that asks with `room_each` and adds to a collection, right after it added: the index may have grown and
    /// taken the room of the next turn, all of it if it just fitted. Nothing is to be made before this.
    #[inline]
    pub(crate) fn room_after_growth(&mut self, each: u64) {
        if std::mem::take(&mut self.room_taken) {
            if self.heap.is_stressed() {
                self.collect_for(each);
            }
            self.last_room(each);
        }
    }

    /// `room_each` where nothing else keeps `v`.
    #[inline]
    pub(crate) fn room_each_beside(&mut self, v: Value, i: usize, each: u64) {
        if self.is_room_turn(i) {
            let bytes = u64::from(ROOM_TURNS) * each;
            if self.lacks_room(bytes, false) {
                self.collect_beside(v, bytes);
            }
        }
        if self.lacks_last_room(each) {
            self.collect_beside(v, each);
        }
    }

    /// Collect after work that ran out of memory and changed nothing. True if there is more room now, so that
    /// trying once more can end differently.
    #[cold]
    pub(crate) fn collect_for_retry(&mut self) -> bool {
        let before = self.heap.budget.room();
        self.collect_now();
        self.heap.budget.room() > before
    }

    /// `make_room` where nothing else keeps `v`.
    #[inline]
    pub(crate) fn room_beside(&mut self, v: Value, bytes: u64) {
        if self.lacks_room(bytes, true) {
            self.collect_beside(v, bytes);
        }
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn collect_beside(&mut self, v: Value, bytes: u64) {
        self.temp_roots.push(v);
        self.collect_for(bytes);
        self.temp_roots.pop();
    }

    /// Collect though it may not be time to.
    fn collect_now(&mut self) {
        self.heap.collect_early();
        self.collect();
    }

    /// Make a rope flat, where script could run as well: its text is counted while the garbage is out of the
    /// way if it does not fit otherwise (see `make_room`). Only the rope itself is a root meanwhile.
    #[inline]
    pub(crate) fn flatten_in_room(&mut self, h: Handle<Str>) -> Result<(), Trap> {
        // A stress run of a debug build collects here for any string: few texts of a test are ropes, and every
        // caller has to be ready for one.
        if self.heap.flat_chars(h).is_none() || (cfg!(debug_assertions) && self.heap.is_stressed()) {
            self.flatten_rope(h)?;
        }
        Ok(())
    }

    #[cold]
    #[inline(never)]
    fn flatten_rope(&mut self, h: Handle<Str>) -> Result<(), Trap> {
        // Whether a unit takes one byte or two shows when the leaves are read: ask for two, need one.
        self.room_beside(Value::String(h), 2 * u64::from(self.heap.str_len(h)));
        self.heap.flat_ref(h).map(|_| ())
    }

    /// `Heap::flat` where script could run as well (see `flatten_in_room`).
    #[inline]
    pub(crate) fn flat_in_room(&mut self, h: Handle<Str>) -> Result<Chars, Trap> {
        if !(cfg!(debug_assertions) && self.heap.is_stressed()) {
            if let Some(c) = self.heap.flat_chars(h) {
                return Ok(c.clone());
            }
        }
        self.flatten_in_room(h)?;
        self.heap.flat(h)
    }

    /// `flatten_in_room` for two strings that are about to be compared.
    #[inline]
    fn flatten_pair(&mut self, a: Handle<Str>, b: Handle<Str>) -> Result<(), Trap> {
        let flat = self.heap.flat_chars(a).is_some() && self.heap.flat_chars(b).is_some();
        if flat && !(cfg!(debug_assertions) && self.heap.is_stressed()) {
            return Ok(());
        }
        let keep = self.temp_roots.len();
        self.temp_roots.extend([Value::String(a), Value::String(b)]);
        let r = self.flatten_in_room(a).and_then(|()| self.flatten_in_room(b));
        self.temp_roots.truncate(keep);
        r
    }

    /// `Heap::str_eq` where script could run as well.
    #[inline]
    pub(crate) fn str_eq_in_room(&mut self, a: Handle<Str>, b: Handle<Str>) -> Result<bool, Trap> {
        if !(cfg!(debug_assertions) && self.heap.is_stressed()) {
            if let Some(r) = self.heap.str_eq_flat(a, b) {
                return r;
            }
        }
        self.ropes_eq(a, b)
    }

    #[cold]
    #[inline(never)]
    fn ropes_eq(&mut self, a: Handle<Str>, b: Handle<Str>) -> Result<bool, Trap> {
        if a != b && self.heap.str_len(a) == self.heap.str_len(b) {
            self.flatten_pair(a, b)?;
        }
        self.heap.str_eq(a, b)
    }

    /// `Heap::str_cmp` where script could run as well.
    #[inline]
    pub(crate) fn str_cmp_in_room(&mut self, a: Handle<Str>, b: Handle<Str>) -> Result<std::cmp::Ordering, Trap> {
        self.flatten_pair(a, b)?;
        self.heap.str_cmp(a, b)
    }

    /// `Heap::atom_of_str` where script could run as well: the name may be a rope, and a long name is copied.
    #[inline]
    pub(crate) fn atom_in_room(&mut self, h: Handle<Str>) -> Result<Atom, Trap> {
        match self.atom_of_small(h)? {
            Some(a) => Ok(a),
            None => self.atom_of_large(h),
        }
    }

    /// The atom of `h` if no room has to be made for it.
    #[inline]
    pub(crate) fn atom_of_small(&mut self, h: Handle<Str>) -> Result<Option<Atom>, Trap> {
        if cfg!(debug_assertions) && self.heap.is_stressed() {
            return Ok(None);
        }
        self.heap.atom_of_small(h)
    }

    #[cold]
    #[inline(never)]
    fn atom_of_large(&mut self, h: Handle<Str>) -> Result<Atom, Trap> {
        self.flatten_in_room(h)?;
        let bytes = crate::atom::ATOM_BASE + self.heap.flat_ref(h)?.mem_size();
        self.room_beside(Value::String(h), bytes);
        self.heap.atom_of_str(h)
    }

    /// A new string where script could run as well.
    pub(crate) fn new_str_in_room(&mut self, c: Chars) -> Result<Handle<Str>, Trap> {
        self.make_room(crate::value::STR_BASE + c.mem_size());
        self.heap.new_str(c)
    }

    /// `parts` one after another as a new string, where script could run as well. The copy is paid for.
    pub(crate) fn join_in_room(&mut self, parts: &[&Chars]) -> Result<Handle<Str>, Trap> {
        let (mut units, mut wide) = (0, false);
        for c in parts {
            units += c.len();
            wide |= c.is_wide();
        }
        if units > crate::value::MAX_STRING_LEN {
            return Err(Trap::StringTooLong);
        }
        self.heap.budget.charge(Budget::copy_fuel(units as u64))?;
        self.make_room(crate::value::STR_BASE + ((units as u64) << u32::from(wide)));
        self.heap.budget.check_fits((units as u64) << u32::from(wide))?;
        let mut last_first = parts.iter().rev();
        let text = Chars::join_back(|| last_first.next().map(|c| c.view()), units, wide);
        self.heap.new_str(text.expect("the width is right"))
    }

    /// The text of a string that has to be one of a few names: empty for one too long to be any of them.
    pub(crate) fn short_text(&mut self, h: Handle<Str>) -> Result<String, Trap> {
        if self.heap.str_len(h) as usize >= crate::value::ROPE_THRESHOLD {
            return Ok(String::new());
        }
        self.heap.to_rust_string(h)
    }

    /// The name and message of a thrown value, for the outcome.
    fn describe_thrown(&mut self, v: Value) -> Outcome {
        let is_error = matches!(v, Value::Object(h) if matches!(self.heap.class(h), crate::value::Class::Error(_)));
        let mut held = 0;
        // Getters and `toString` can run here.
        let (keep, keys) = (self.temp_roots.len(), self.key_mark());
        self.temp_roots.push(v);
        let texts = if is_error {
            let n = self.get_text(v, self.atoms.name, &mut held);
            let m = self.get_text(v, self.atoms.message, &mut held);
            match (n, m) {
                (Ok(n), Ok(m)) => Ok((n, m)),
                (Err(e), _) | (_, Err(e)) if self.is_stop(&e) => Err(e),
                _ => Ok(("Error".to_string(), String::new())),
            }
        } else {
            match self.to_string(v).and_then(|s| Ok(self.host_text(s, &mut held)?)) {
                Ok(m) => Ok(("Uncaught".to_string(), m)),
                Err(e) if self.is_stop(&e) => Err(e),
                Err(_) => Ok(("Uncaught".to_string(), "?".to_string())),
            }
        };
        self.temp_roots.truncate(keep);
        self.unroot_atoms(keys);
        self.heap.budget.release_external(held);
        let texts = texts.and_then(|texts| Ok(self.heap.budget.check_stop().map(|()| texts)?));
        match texts {
            Ok((name, message)) => Outcome::Error { name, message },
            Err(e) => {
                self.recovery.stopped |= self.recovery.on;
                Vm::stopped(&e).expect("a limit, or something unsupported")
            }
        }
    }

    /// Whether what a thrown value did as its text was made ends the program. Something unsupported does if the
    /// machine goes on after a stop; without that it always was an error without a text.
    fn is_stop(&self, e: &Ex) -> bool {
        matches!(e, Ex::Trap(_)) || (self.recovery.on && matches!(e, Ex::Unsupported(_)))
    }

    fn get_text(&mut self, v: Value, key: Atom, held: &mut u64) -> R<String> {
        let x = self.get_value(v, Key::Atom(key))?;
        let s = self.to_string(x)?;
        Ok(self.host_text(s, held)?)
    }

    /// The text of `h` for the host. The copy is paid for, and counted in `held`, which the caller gives back.
    fn host_text(&mut self, h: Handle<Str>, held: &mut u64) -> Result<String, Trap> {
        let c = self.flat_in_room(h)?;
        self.heap.budget.charge(Budget::read_fuel(c.len() as u64))?;
        let bytes = json::utf8_len(c.units()) as u64;
        self.room_beside(Value::String(h), bytes);
        self.heap.reserve_external(bytes)?;
        *held += bytes;
        let mut text = String::with_capacity(bytes as usize);
        text.extend(char::decode_utf16(c.units()).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
        Ok(text)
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
        assert!(std::mem::size_of::<code::FinAction>() as u64 <= FIN_ACTION_BYTES);
        assert!(std::mem::size_of::<Vec<code::FinAction>>() as u64 + BLOCK <= FIN_TABLE_BYTES);
        use crate::arena::Arena;
        use crate::value::*;
        use std::mem::size_of;
        // A block of `n` bytes, as the allocator of glibc makes it.
        fn block<T>() -> u64 {
            ((size_of::<T>() as u64 + 23) & !15).max(32)
        }
        // One slot of each arena.
        assert!(Arena::<Str>::SLOT as u64 <= STR_BASE);
        assert!(Arena::<crate::bigint::Big>::SLOT as u64 <= BIG_BASE);
        assert!(Arena::<Obj>::SLOT as u64 <= OBJ_BASE);
        assert!(Arena::<crate::shape::Shape>::SLOT as u64 + BLOCK <= crate::shape::SHAPE_BASE);
        assert!(crate::atom::PLACE as u64 + 8 <= crate::atom::ATOM_BASE);
        // What a class keeps in a box, and what its lists hold.
        assert!(block::<ReData>() <= RE_BYTES);
        assert!(block::<Buf>() <= BUF_BYTES);
        assert!(block::<ReIter>() <= REITER_BYTES);
        assert!(block::<Coll>() <= COLL_BASE);
        assert!(block::<FinReg>() <= FIN_REG_BYTES);
        assert!(block::<PState>() <= PROMISE_BYTES);
        assert!(block::<Disposables>() <= DISPOSABLES_BYTES);
        assert!(block::<GenState>() <= GEN_BYTES);
        assert!(block::<AgData>() <= AG_BYTES);
        assert!(size_of::<Value>() as u64 <= SLOT_BYTES);
        assert!(size_of::<CollEntry>() as u64 <= COLL_ENTRY_BYTES);
        assert!(size_of::<Reaction>() as u64 <= REACTION_BYTES);
        assert!(size_of::<FinCell>() as u64 <= FIN_CELL_BYTES);
        assert!(size_of::<Resource>() as u64 <= RESOURCE_BYTES);
        assert!(size_of::<AgReq>() as u64 <= AGREQ_BYTES);
        assert!(size_of::<promise::Job>() as u64 <= JOB_BYTES);
        let code = size_of::<code::Code>() as u64;
        assert!(
            code <= CODE_BASE_BYTES,
            "Code is {code} bytes, the constant is {CODE_BASE_BYTES}"
        );
        // What the comment in `Heap::remember_global` says.
        assert!(size_of::<crate::heap::GlobalSlot>() * crate::heap::GLOBAL_SLOTS <= 768 << 10);
        assert!(std::mem::size_of::<Chars>() as u64 <= units::CODE_STR_BYTES);
        // Its slot, the text's box, and what the allocator adds to four lists.
        let unit = Arena::<Unit>::SLOT as u64 + block::<[usize; 5]>() + 4 * BLOCK;
        assert!(unit <= units::UNIT_BASE, "a unit is {unit} bytes");
        assert!(std::mem::size_of::<ic::Ic>() as u64 <= ic::IC_BYTES);
        assert_eq!(std::mem::size_of::<char>() as u64, SOURCE_CHAR_BYTES);
    }
}
