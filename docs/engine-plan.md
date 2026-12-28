# A Rust JavaScript engine to replace QuickJS: plan

Status: **M0 is built and measured** (see "M0 result"); **M1 is in progress** (see "M1 progress"). M2 onward is proposal. The decision it needs is at the end.

## The requirement

- Run **third-party JavaScript**, so the engine must accept ordinary modern code,
  not a private subset. A refused construct cannot be an answer.
- **Like QuickJS, but better.** QuickJS is the bar for size, startup and
  conformance. "Better" has to be measurable, so it is defined below.
- Lives **in this repo**, behind the existing `qg_*` ABI.

## What the hybrid taught us

The module had a Rust machine in `src/vm/`, removed on 27 December 2026, that ran a
subset and fell through to QuickJS for the rest. Most bugs found in review (PRs #6 to #11) were seams between the two
engines: `let` mirroring, closure identity, replay after a host effect, reading
QuickJS's private refcount header, and a native-stack limit shared by both.
Everything left on QuickJS is the large part: the object model, prototypes,
arrays, JSON, `Date`, `Map`/`Set`, `Proxy`, generators, classes, `try`/`throw`.
Growing the subset has diminishing returns, and each step adds seam code that
the end state throws away.

## How QuickJS works (from `vendor/quickjs`, 0.18)

- `quickjs.c` is 65,401 lines, with `libregexp` (3.5k), `libunicode` (2k) and
  `dtoa` (1.6k). Roughly 74k lines in all.
- **Values** are tagged (`JS_TAG_*`: int, float64, bool, null, undefined, string,
  rope, symbol, BigInt, object). Objects and strings are reference counted.
- **Cycles** are collected by a separate pass (`JS_RunGC`: decref, then remove
  cycles). Memory use is counted per allocation and capped by `JS_SetMemoryLimit`.
- **Objects** are a `JSShape` (hidden class: prototype plus a hash of property
  atoms and flags) and a property array. Arrays have a fast path. Atoms are
  interned strings.
- **Code** is stack-machine bytecode, 252 opcodes, run by a computed-goto loop.
  The compiler is single-pass, with later passes that resolve variables and labels.
- **Limits** are an interrupt handler polled by the interpreter, a native stack
  limit (`JS_SetMaxStackSize`), and the memory limit. `JS_WriteObject` can
  serialize bytecode and objects, but not a whole heap.
- **Jobs** run only when the host calls `JS_ExecutePendingJob`.

## What "better" means

These are acceptance criteria, not slogans.

| Goal | Criterion |
|---|---|
| Conformance | At least QuickJS's test262 pass rate on the same revision, with the gaps listed. |
| Determinism | Same script, same inputs and same host answers give the same result, the same fuel use and the same heap, on any platform. Time and randomness come only from the host. |
| Exact resource control | Fuel is counted per instruction and per allocation, not sampled. Memory is charged exactly. Call depth is a counter, not the native stack. |
| Snapshots | The whole heap, including a booted realm, serializes to bytes and restores. A fresh session starts from a snapshot with no builtin setup. |
| Safety | The engine core is `#![forbid(unsafe_code)]`. The only unsafe code is the wasm ABI edge. |
| Size and speed | Within 1.5x of QuickJS's wasm size and within 2x of its time on a fixed benchmark set. Measured, not assumed. |

## Design

- **Heap:** an arena with typed handles (`u32` index plus generation), traced by
  a mark-and-sweep collector. No `Rc` cycles. Snapshot is a copy of plain data.
  Memory accounting is exact because every allocation goes through the arena.
- **Strings:** Latin-1 and UTF-16 representations and ropes, as in QuickJS,
  interned atoms for property keys.
- **Objects:** shapes with transition tables, inline caches added after the
  interpreter is correct.
- **Interpreter:** a stack machine with an explicit frame stack on the heap.
  JavaScript calls never recurse natively, so depth and fuel are deterministic.
  Generators and async functions are heap frames, which is what `await` already
  does here. Builtins that call back (`map`, `sort`) re-enter with a bounded depth.
- **Parser and compiler:** AST first, then bytecode. Slower than QuickJS's
  single pass, and easier to get right. Arena-allocated so its memory is bounded.
- **Numbers:** exact `Number::toString` and `parseFloat` (shortest round trip,
  JavaScript's exponent thresholds). `src/unicode.rs` and `src/regexp.rs`, since
  removed from the module, were to be seeds, with tables generated from the Unicode data.
- **Host boundary:** the current `qg_*` exports stay. `hostCall` and `hostSync`
  become journaled effects, which is what makes replay and determinism cheap.
- **Oracles:** test262 for conformance, and differential runs against QuickJS,
  which stays in the repo as a dev-only dependency and is not linked into the
  shipped module until the last milestone removes it.

## Milestones

Each one was to ship behind the module's fall-through to QuickJS, removed with
`src/vm/`. Progress is the test262 pass rate.

1. **M0, foundation:** arena heap and collector, values, atoms, strings, shapes,
   fuel and memory accounting, a test262 runner, a differential runner, and a
   benchmark set. Gate: the harness runs and reports on a trivial engine.
2. **M1, core language:** the full statement and expression set, functions,
   closures, `try`/`throw`, `new`, `typeof`, `in`, `instanceof`, `switch`,
   `Object`, `Function`, `Error` and the other core builtins.
3. **M2, data builtins:** `Array`, `String`, `Number`, `Math`, `JSON`, `RegExp`,
   destructuring, spread, template literals, getters and setters.
4. **M3, control flow:** iterators, generators, classes, `Symbol`, `Promise`,
   async functions, job queue.
5. **M4, the long tail:** `Map`, `Set`, weak collections, `Date`, `BigInt`,
   `Proxy`, `Reflect`, typed arrays, Annex B.
6. **M5, the "better" features:** snapshots and the booted-realm snapshot,
   journaled effects, determinism tests across platforms.
7. **M6, switch over:** the new engine is the only engine, `vendor/quickjs` and
   the old `src/vm/` are removed from the shipped build.

## Risks

- **Size of the job.** QuickJS is about 74k dense lines. A Rust equivalent is
  likely 70k to 120k lines. This is an estimate, not a measurement. It is months
  of sustained work, not days.
- **Speed.** A new interpreter is slower than QuickJS at first. The criterion
  above is a gate, and the benchmark set exists from M0 for that reason.
- **The long tail.** Date parsing, `Number` formatting, `RegExp` backtracking
  and Unicode data take longer than their size suggests.
- **Boa.** A pure-Rust engine that already exists (test262 about 94%, per its
  v0.21 notes, and much slower than QuickJS in the benchmarks I found). Adopting
  it avoids the work and loses the criteria above: determinism, snapshots and
  exact fuel are not what it is built for.

## M0 result

M0 is in `engine/` (its own Cargo workspace; the shipped wasm module does not
depend on it yet). Gate: the harnesses run and report on a trivial engine. They do.

| Item | Where | State |
|---|---|---|
| Arena heap, typed generational handles, mark-and-sweep | `src/arena.rs`, `src/heap.rs` | built; `#![forbid(unsafe_code)]` |
| Atoms (interned, collected) | `src/atom.rs` | built |
| Strings: Latin-1 / UTF-16 canonical, ropes, iterative flatten | `src/chars.rs`, `src/heap.rs` | built |
| Shapes: transitions, weak, parent-held, dictionary mode past 64 keys | `src/shape.rs` | built |
| Fuel and memory accounting, exact, from a cost model not `size_of` | `src/budget.rs` | built |
| Number to string and string to number | `src/num.rs` | built, tested against QuickJS |
| Trivial evaluator (the thing the harnesses drive; thrown away in M1) | `src/lang/` | built |
| test262 runner with a baseline ratchet | `src/bin/t262.rs` | built; ran on the real suite |
| Differential runner against QuickJS | `tools/diff.mjs`, `corpus/` | built; 8,180 cases |
| Benchmarks, native and wasm32, against QuickJS | `src/bin/ebench.rs`, `bench/` | built |
| Native and wasm32 determinism check | `tools/determinism.mjs`, `probe/` | built; they agree |

Measured, not estimated:

- **test262** (revision in `baselines/test262-passing.tsv`; `language` and
  `built-ins`, 47,888 tests, 3 s on 4 cores): 72 pass, **0 wrong**,
  40,048 unsupported, 7,768 skipped on purpose. The pass rate is 0.18%, and
  that is the honest M0 number: nearly every test needs the harness's
  `function`, which the evaluator does not have. The *wrong-result* rate is
  0.00%: a test the engine claims to run, it runs correctly. The ratchet fails the
  build if any of the 72 stops passing.
- **Differential**: 8,180 programs (130 hand-written plus an operator-by-operand
  matrix over 23 operands) give 8,178 agreements, 0 mismatches, and 2 reported
  as unsupported (`--0` and `--1`, which the lexer reads as a decrement). A
  deliberately wrong case is caught and fails the run.
- **Determinism**: native (x86-64) and wasm32 give the same fuel, the same peak
  memory and the same heap fingerprint for the same program. This is the first
  evidence for the determinism criterion, and it holds because the cost model
  uses fixed constants and the heap iterates in index order.
- **Speed** (wasm32 in the same Node as QuickJS, naive tree-walker): geometric mean
  **2.4x** QuickJS over seven programs, from 1.4x (allocation, ropes) to 3.7x
  (property access). That is above the 2x bar, and it is a tree-walker with a
  hash lookup per global access. Bytecode with slot-resolved locals is where
  M1 earns the 2x. The number is recorded in `bench/baseline.json`.
- **Size**: the engine core plus the evaluator is 230 KB of wasm (release). The
  shipped `fabric-guest.wasm` is 1.3 MB with QuickJS and the Rust VM. These are not
  comparable yet: the engine has no builtins, so the size criterion is
  unmeasured until M2.

What M0 found, so M1 starts informed:

1. **Shapes must hold their parent.** With weak transitions only, a collection
   freed the intermediate shapes and later objects with identical keys stopped
   sharing a shape. Found by a test; fixed.
2. **Collection needs a root discipline.** The evaluator collects only at
   statement boundaries, where the one live temporary is the completion value.
   That is safe and trivially checkable, and it does not scale to M1: the
   interpreter must collect at allocation sites, so it needs a precise stack map
   or a shadow stack of roots. That is the first M1 design decision.
3. **Atoms need an owner.** An atom held only in a Rust local is dead after a
   collection. Source-level names are kept by the code that uses them; computed keys are safe only
   because no collection runs mid-statement. M1 must pin atoms on the shadow stack.
4. **Property order and `-0`** needed explicit handling (array indices first;
   `-0` prints `0`). The differential corpus caught both.
5. **Early errors are real work.** Strict-mode reserved words and `eval = 1` are
   the first failures the real suite showed. The long tail starts at the parser.

Known limits of the M0 evaluator, all in scope for M1: no prototypes (so
`({}).toString` is undefined, which the differential runner reports as a
divergence if used), no functions, arrays, `new`, `try`, regular expressions, or
template literals; `use strict` affects only assignment to undeclared names and
read-only properties.

## M1 progress

Design approved: AST to stack bytecode, locals resolved to frame slots, and a
shadow stack of roots. Work goes in stages; each ends with the checks green.

**Stage 1, syntax layer (done).** `engine/src/syntax/`: lexer, AST and a
recursive-descent parser for ES5 plus `let`/`const`, `**`, `??` and logical
assignment, with strict-mode early errors, ASI, labels, and a nesting limit that
returns `TooDeep` instead of overflowing the native stack. Constructs that
belong to a later stage (classes, generators, async, destructuring,
modules, private names, `new.target`) are reported as
`Unsupported`, never misparsed. Measured with `t262 --parse-only` (the harness
is parsed with each test): 19,573 pass, 102 fail, 20,034 unsupported, 0 crash of
40,120 eligible tests. The remaining failures are known: 70 are scope early errors
(lexical redeclaration) that the Stage 2 scope pass owns, and about 32 are the
Unicode ID_Start/ID_Continue tables. The parser does not validate regular
expression bodies, so a negative regexp test counts as unsupported. The ratchet is
`baselines/test262-parse-passing.tsv`, run by `tools/check.sh`.

**Stage 2 (done).** `engine/src/vm/`: a scope-aware compiler to stack bytecode
(`compile.rs`, `code.rs`, `free.rs`) and the interpreter (`interp.rs`, `ops.rs`,
`props.rs`, `realm.rs`). Locals are frame slots; variables captured by a closure
live in heap scopes; `finally` uses completion records; JS calls never recurse
natively, so call depth is a counter (`MAX_FRAMES`). The value stack is the
collector's root set. Constructs that are not built yet (`with`, regexp, BigInt,
`arguments`, direct `eval`, classes, arrows, generators, async, destructuring,
spread, templates) are reported as `Unsupported`, never guessed. 16 compile and
interpreter tests cover scoping, closures, exceptions, completion values, fuel and
memory traps, collection under load, and run-to-run determinism.

**Stage 3, first gate (done).** The real `harness/assert.js` and `sta.js` run and
behave correctly, and `t262`, the wasm probe and `ebench` use the new interpreter.
Measured on the full suite: **3,530 tests pass** (the M0 evaluator passed 72) with
no regressions, 11,340 fail, 24,839 are unsupported, 0 crash, of 39,709 eligible.
Most failures are missing built-ins (`Array`, `String`, `Number`, `Math`, `Date`,
`Symbol`, typed arrays, `Proxy`), not interpreter bugs: the single largest bucket
is `undefined is not a function`, and the next ones are `X is not defined`. The
differential corpus still agrees with QuickJS on all 8,180 cases, and native and
wasm32 results are identical.

**Speed.** The first interpreter was 4.46x QuickJS (geometric mean, wasm32), worse
than the M0 tree-walker, because a global name was copied into a fresh vector on
every access, global reads did three hash lookups, and `%` fell into a software
`fmod`. Profiling with callgrind found each; the fixes are an allocation-free
index check, one lookup per global access, a slot cache for global names that is
invalidated by a layout epoch on the global object and the lexical table, and an
integer fast path for `%`. Now **1.74x** (loop-sum 1.60x, branchy 1.60x,
object-alloc 1.28x, string-concat 0.88x), under the 2x bar. Still above it:
dynamic-keys 2.81x, gc-live-set 2.55x, prop-access 2.37x. Those need inline
caches on property access, which come after the built-ins. Fuel for global access
is lower than before because the fast path no longer charges each lookup; the
model is per instruction and per allocation, and is identical on every platform.

**Stage 3a: `Object` statics and `Function.prototype` (done).** Property
descriptors with the full validate-and-apply rules (`desc.rs`), `Object.defineProperty`,
`defineProperties`, `getOwnPropertyDescriptor(s)`, `getOwnPropertyNames`, `keys`,
`values`, `entries`, `create`, `assign`, `setPrototypeOf`, `preventExtensions`,
`freeze`/`seal` and their tests, `is`, `hasOwn`, `fromEntries` (arrays only), the
`__proto__` accessor, and `Function.prototype.bind` (a bound-function class that works
through `call`, `new` and `instanceof`) and `toString` (source text kept per module).
A built-in can now end a run as `Unsupported` (`Ex::Unsupported`), which script cannot
catch: arrays keep dense elements with default attributes, so a non-default element,
an accessor element, a read-only `length`, or freezing an array is declared unsupported
instead of guessed. test262: **5,030 pass** (was 3,530). 118 new differential cases
agree with QuickJS; the engine deliberately differs in two places and follows the
specification there: `defineProperties` validates every descriptor before defining any
(QuickJS defines as it goes), and a native or bound function's `toString` is
`function name() { [native code] }`, which matches the grammar.

Eleven tests that "passed" before no longer do, and the baseline was regenerated on
purpose: they passed by accident because `Object.defineProperty` was `undefined`, so
`assert.throws(TypeError, ...)` was satisfied by calling it. Ten now reach the honest
array limit above (they come back with the Array stage), and one needs indirect `eval`.

Review follow-ups for this stage, all fixed with tests:
- A long chain of bound functions (about 7,000 deep) overflowed the native stack, because
  each layer recursed. `call_at` now peels the whole chain in a loop.
- `Object.prototype` has an immutable prototype: `Object.setPrototypeOf` and the
  `__proto__` setter throw a `TypeError` instead of changing it (setting the same value
  succeeds).
- Atoms held in Rust locals across a getter call (`assign`, `values`/`entries`,
  `defineProperties`) are now rooted. Names built at run time are collected and their ids
  reused, so an unrooted one could resolve to a name added later.
- Source text (4 bytes a character) and compiled code count against the memory limit, so a
  long-lived session cannot grow outside the budget. They used to stay for good; see "Dropped code".
- `Object.assign` skips a key that an earlier getter deleted, as the specification says.
  QuickJS still copies it (as `undefined`), so this is a second deliberate difference
  and is not in the differential corpus; `entries` and `values` agree and are.

Constraint to remember when the engine becomes the default: a built-in that ends a run as
`Unsupported` may do so after side effects, so the run cannot be replayed on QuickJS.
Either every such case must be made supported first, or the fallback has to check that
the run had no effects.

### Stage 3b: `Array`

`Array` (the constructor, `isArray`, `of`, `from`) and every `Array.prototype` method in
`vm/array.rs`: `at`, `concat`, `copyWithin`, `every`, `fill`, `filter`, `find*`, `flat`,
`flatMap`, `forEach`, `includes`, `indexOf`, `join`, `lastIndexOf`, `map`, `pop`, `push`,
`reduce`, `reduceRight`, `reverse`, `shift`, `slice`, `some`, `sort`, `splice`,
`toLocaleString`, `toReversed`, `toSorted`, `toSpliced`, `toString`, `unshift` and `with`.
They are written against `Get`/`Set`/`HasProperty`/`DeleteProperty`, as the specification
is, so they work on any array-like. Every value held across a call back into script is
rooted, and the stress cases in `corpus/arrays.js` allocate heavily inside callbacks, a sort
comparator, a `toString` and getters. `sort` is a stable merge sort whose comparator may throw.

The dense-array limit is gone. An array keeps its low indices in a dense vector (plain
data, holes allowed) and every other index as an ordinary property, so it can hold accessor
elements, read-only and non-configurable elements, a read-only `length`, and a length up to
2^32 - 1 that costs nothing until elements exist. Defining attributes in the middle moves
the elements after it into properties (the invariant: an index below the dense length lives
in the dense vector, any other in the properties). `length` follows `ArraySetLength`,
including its two conversions of the value and stopping a cut at a non-configurable element.
`Object.freeze`, `seal` and `preventExtensions` now work on arrays.

test262: **7,228 pass** (was 5,030); `built-ins/Array` alone went from 0 to 2,022. 8,368
differential cases agree with QuickJS, 65 of them new.

Not built, because they need other stages: `entries`/`keys`/`values` and `Array.from` over
iterables (iterators), `Array.fromAsync`. (`Symbol.species` and `Symbol.isConcatSpreadable`
arrived with Stage 3c.)
`Array.from` on a string with surrogates is `Unsupported`, because iterating by code point
needs the iterator protocol. A `join` over a cyclic array overflows to a
`RangeError`, where QuickJS returns an empty string. `flat` follows nesting only 100 deep
(it recurses natively) and then throws a `RangeError`; QuickJS goes deeper. (Elements
past index 2^32 - 2 were `Unsupported` at first and work since the language gaps below.)

**Register bytecode spike (measured, not adopted).** `docs/reg-spike.md`: a register interpreter lowered from
this bytecode, against the stack machine with the cheap fixes applied. On the benchmark set it is 3% faster
than the fused stack machine (wasm32), nowhere near the 15% rule, and it does not help the three programs
over the bar; the time there is in global and property lookup and allocation. With locals in functions it is
15% faster. Decision: keep the stack machine, land the fused ops, then inline caches. The spike lives behind
the `spike` cargo feature and can be deleted.

**Fused ops and operator fast paths (landed).** The peephole pass (`vm/fuse.rs`) now runs on every function
when it loads, and the fused ops (`BinK`, `JNotK`, `JNot`, `LocalBinK`, `SetGlobalPop`, `SetLocalPop`,
`SetPropPop`, `GetGlobalProp`, `GetLocalProp`) are ordinary ops, not behind the `spike` feature (which now
starts in `fused` mode, so it matches the shipped interpreter). Alongside them, the operators write their
result over their left operand instead of popping and pushing, `+`, `==`, `===`, unary `-`, `++`, `--` and the
bit operators take a number-number path with no call, and `a[i]` on a dense array reads the element directly
(charging the one object visit that `get_obj` charges, so fuel is unchanged by that path).
Fused ops are one instruction, so **fuel is lower than before** (the benchmark programs use 15% to 24% less);
that is the only fuel change, and the fuel and peak-memory baselines were regenerated for it on purpose. Native
instructions retired against QuickJS (geometric mean over the 14 workloads): 2.16x before, 1.99x now, with
`matmul` 3.36x to 2.68x and `quicksort` 2.11x to 1.87x. The three slowest are property-heavy (`nbody` 3.07x,
`sieve` 2.79x, `matmul` 2.68x): the time there is in `own_prop`, `get_obj` and shape lookup, so the next
step is the inline cache. Wall-clock time on the micro programs is about 1.8x QuickJS and moves within the
noise of this machine (runs range 1.70x to 1.95x), so the instruction count is the number to trust.

**Property inline caches (landed).** `vm/ic.rs`. Every `GetProp`, `SetProp` and fused form gets a cache site
when its code loads (a list in the function's code, 64 bytes per site in the memory model). A site remembers the
receiver's *shape* and the slot, so a hit is a shape compare and a slot read. It caches an own data property, a
data property of the receiver's direct prototype (checking the `proto` link and the prototype's shape too), and
an own writable data property for a write. A shared shape is immutable and a shape handle carries a generation,
so a cached entry cannot go stale; private (dictionary) shapes, accessors and `length` are never cached, and a
site that keeps missing gives up after 8 fills. A hit charges the fuel the slow path charged, so **fuel is
identical with and without the cache** (checked on every benchmark program); only peak memory moved, by the
site table. `corpus/ic.js` has 31 cases that change a cached property's shape, prototype, attributes or
kind after the site is hot. Instructions against QuickJS (geometric mean, 14 workloads): 1.99x to 1.82x, `nbody`
3.07x to 1.80x, `objects-oop` 1.79x to 1.53x; wall clock on the micro programs 1.70x, on the larger workloads 1.91x.
`matmul` (2.68x) and `sieve` (2.55x) are now dispatch-bound: array element access and the operand stack.

### Stage 3c: `Symbol`

A symbol is a **unique atom**: `Value::Symbol(Atom)`. That makes it a property key with no new
key type, makes the shape and property-lookup machinery work unchanged, and lets the existing
atom collector free it. Atom entries carry `symbol` and `has_description` flags; a symbol atom
is never in the string-to-atom map, so no string can ever collide with it, and `key_of_atom`
never parses a symbol's description as an index (`Symbol('0')` is not `0`). The collector marks
the atom of every `Value::Symbol` it reaches, so a symbol key or value stays alive exactly as
long as something holds it, and its id is reused after a sweep like any other atom.

- **`Symbol`** is callable and not constructible (`new Symbol` is a `TypeError`), with
  `Symbol.for`/`Symbol.keyFor` and the 13 well-known symbols as read-only statics.
  `Symbol.prototype` has `toString`, `valueOf`, a `description` getter, `@@toPrimitive` and
  `@@toStringTag`. `Object(sym)` makes a wrapper object with `Symbol.prototype`.
- **Conversions:** a symbol converts to boolean (true), to object (a wrapper), and to a property
  key; `+sym`, `sym + ''` and `String`-style conversion throw a `TypeError`, as the spec says.
  `ToPrimitive` now honours `@@toPrimitive` (hint `default`/`number`/`string`; an object result
  or a non-callable method is a `TypeError`) before the ordinary `valueOf`/`toString` order.
- **Where symbols show up:** own keys come out as indices, then strings, then symbols.
  `Object.getOwnPropertySymbols` is real; `getOwnPropertyNames`, `keys`, `values`, `entries` and
  `for-in` skip symbols; `assign`, `getOwnPropertyDescriptors`, `defineProperties`, `freeze` and
  `seal` include them. `JSON` rendering omits them.
- **Protocols wired in:** `@@toStringTag` in `Object.prototype.toString`; `@@hasInstance` in
  `instanceof` (with `Function.prototype[@@hasInstance]` doing `OrdinaryHasInstance`, skipped when it
  is the intrinsic one, so the common path is unchanged); `Array[@@species]` and a real
  `ArraySpeciesCreate` for every method that makes a result array; `@@isConcatSpreadable` in `concat`.
- **Registry:** `Symbol.for` makes **permanent** atoms so the registry can never dangle. Its cost is
  charged to the memory budget, and it is bounded by that budget, not by collection: a script that
  registers a million distinct keys keeps a million symbols. The lookup is linear in the number of
  registered symbols (charged as fuel). That is acceptable for the registries real code builds; a hash
  index is the fix if one ever matters.

test262: **7,455 pass** (was 7,228); `built-ins/Symbol` went from 0 to 69. 8,436 differential cases
agree with QuickJS, 35 of them new in `corpus/symbols.js`; `tests/symbols.rs` covers collection of
symbol keys, id reuse, the registry across collections, descriptor and `this` checks, and
determinism. The benchmark is unchanged (1.73x QuickJS on the last run, bar 2x).

`@@match`, `@@matchAll`, `@@replace`, `@@search` and `@@split` are read by the `String` methods and implemented
by `RegExp.prototype` (stage 6d); `@@iterator` and `@@asyncIterator` are read by iteration (stage 5a). A symbol-keyed
property on an array element index is not special; a symbol never becomes an index.

### Stage 3d: `String`

`src/vm/string.rs`: the `String` constructor (`String(sym)` is allowed, `new String` makes a wrapper with
an exotic own `length` and index properties), `fromCharCode`/`fromCodePoint`/`raw`, and the prototype:
`at`, `charAt`, `charCodeAt`, `codePointAt`, `concat`, `endsWith`, `includes`, `indexOf`,
`lastIndexOf`, `isWellFormed`, `toWellFormed`, `padStart`/`padEnd`, `repeat`, `slice`, `startsWith`,
`substring`, `substr`, `toString`, `valueOf`, `trim*`, `toLowerCase`/`toUpperCase` (Latin-1 and the
BMP simple mappings), and the legacy HTML methods.

- **Pattern methods** (`replace`, `replaceAll`, `split`, `match`, `matchAll`, `search`) look up the
  protocol symbol method **only when the argument is an object**, as the current spec says. The string
  forms of `replace`, `replaceAll` and `split` are real. The string fallbacks of `match`, `matchAll`
  and `search` build a RegExp and call its symbol method (stage 6d).
- **`localeCompare` and `normalize`** are ASCII-only; any other input is `Unsupported`, not a guess.
- **Cost:** `repeat`, `padStart`/`padEnd` and any result past the string cap end the run with
  `Trap::StringTooLong`, and the memory use is checked before the buffer is built.

test262: 8,449 pass after this stage (+994), 0 regressions; `corpus/strings.js` has 52 differential
cases, all agreeing with QuickJS, and `tests/strings.rs` has 8 tests.

### Stage 3e: `Number`, `Boolean`, the global parse functions

`src/vm/number.rs` and `src/numfmt.rs`. `Number` (constructor, the constants, `isFinite`, `isInteger`,
`isNaN`, `isSafeInteger`, `parseFloat`, `parseInt`) and `Number.prototype` (`toString(radix)`,
`toFixed`, `toExponential`, `toPrecision`, `toLocaleString`, `valueOf`); `Boolean` and its prototype; and
the globals `parseFloat`, `parseInt`, `isNaN`, `isFinite` (`Number.parseFloat === parseFloat`, as in the
spec). `Number.prototype` and `Boolean.prototype` are primitive wrappers, as specified.

`numfmt.rs` holds a small arbitrary-precision integer (`Big`) so `toFixed`, `toExponential`,
`toPrecision` and radix output are **exact** rather than rounded through a double. `toString(radix)`
prints the integer part exactly and the fraction with the shortest digits that round-trip.

- **Deliberate difference:** `(2**53).toString(3)` is exact here; QuickJS is off in the last digits
  (checked with Python integers). The case is not in the differential corpus.

### Stage 3f: `Math`, and determinism of floating-point

`src/vm/math.rs`: the constants and every function, including `hypot` (scaled to avoid overflow),
`fround`, `imul`, `clz32`, `max`/`min` (with the `-0` and NaN rules) and `random`.

- **Why the `libm` dependency.** `f64::sin`, `exp`, `powf` and friends call the platform libm, so native
  and wasm32 can differ in the last bit, which breaks the plan's "identical results on any platform"
  rule. The engine now depends on the pure-Rust `libm` crate (the only dependency) for the transcendental
  functions and for `**`, so both targets run the same code. Results agree with QuickJS to the printed
  precision in the differential corpus (`corpus/math.js`, 20 cases).
- **`Math.random` is deterministic.** It is xorshift128+ seeded from a fixed default, state held in the
  VM, reseedable with `Vm::seed_random`. Two runs of the same program give the same numbers, which is the
  point; a host that wants entropy seeds it, or has `Vm::seed_random_from_clock` do it from its clock and the
  number of a session.

**A determinism check that did not check enough, and what it found.** The earlier "native and wasm32
agree" claim ran only the M0 evaluator, because `jsr` and `determinism.mjs` still drove `lang::run`, not
the VM. Running the VM natively against the wasm probe over 358 corpus programs showed peak memory
differing by about 40 bytes on **every** program: `exec_module` charged memory with
`std::mem::size_of::<Op>()` and `size_of::<Code>()`, which depend on the target. That came in with the
Object stage (PR #12). It is fixed with fixed per-item constants (`CODE_OP_BYTES`, `CODE_BASE_BYTES`,
`SOURCE_CHAR_BYTES`) and a unit test in `cost_tests`. `jsr` now runs the VM, and `tools/determinism.mjs`
compares status, text, fuel, peak memory and collection count for every case of the corpus files
(358 programs; they all agree). Also found by the broader run: `Array.from` produced a `Number` wrapper
for `Array.from.call(Object, [])` once `Number.prototype.constructor` existed; `array_from` now treats
arrays and strings as iterables, constructs `C` with no arguments and reads to the live length.

**wasm64.** The same check runs against a `wasm64-unknown-unknown` build of the probe
(`node tools/determinism.mjs --wasm64`): all 361 corpus programs and the four self-test fingerprints
agree with native, on result, fuel, peak memory and collection count. Notes:

- wasm64 is a tier-3 Rust target, so the probe builds with `cargo +nightly build --release --target
  wasm64-unknown-unknown -Zbuild-std=std,panic_abort`.
- Node 22's V8 rejects the module (`invalid table elements limits flags`, the 64-bit table form), so the
  harness runs it in the playwright Chromium (158), which accepts it. Pointers and lengths cross the
  boundary as BigInt.
- Native x86-64 already has a 64-bit `usize`, so native-against-wasm32 already covers pointer-width
  differences; wasm64 adds the check that a 64-bit *wasm* build, with its own allocator and memory
  model, gives the same numbers. It is its own CI job (`wasm64` in `.github/workflows/engine.yml`): a
  pinned nightly with `rust-src`, and a pinned playwright with its Chromium. The pins are deliberate, so
  a new nightly or browser cannot turn the job red by itself; bump them on purpose.
- **Hash maps.** std's `HashMap` and `HashSet` seed their hasher from the operating system, so their
  iteration order differs between runs and platforms. The engine's only iteration was order-independent
  (it copies a set into another set), so nothing was wrong, but it was safe by accident. Every map and
  set is now `chars::DetMap`/`DetSet` (a fixed FNV hasher), and `engine/clippy.toml` makes clippy reject
  the `std` types, so a new one fails CI instead of becoming a latent nondeterminism bug.
- Not measured: wasm64 speed and size.

test262: **10,080 pass** (25.38% of eligible; was 7,455 after Symbol), **0 regressions**, 2,625 newly
passing, results in `baselines/test262-passing.tsv` (47,888 entries; `Boolean` 28, `Math` 162, `Number` 268,
`String` 820, `Array` 2,326). The benchmark is 1.76x QuickJS (bar 2x); `dynamic-keys` (2.81x),
`gc-live-set` (2.17x) and `prop-access` (2.57x) are still over.

### Stage 4a: arrow functions and template literals

**Arrows** (`x => e`, `(a, b) => { ... }`, trailing commas, expression and block bodies). An arrow has no
`this` of its own, and the compiler does not need a new runtime concept for that: `this` becomes a hidden
variable `%this`. Every non-arrow function that has an arrow inside it declares `%this` (only when an
arrow actually reads it, found by the same free-variable analysis closures use) and sets it from `this` on
entry; an arrow reads it like any captured variable, through any number of nested arrows. At the top level
there is no function to capture from, so an arrow reads the global object through a new `GlobalThis` op.
An arrow's code is marked `is_method`, which already means "not a constructor and no `prototype`".
`arguments` and `new.target` inside an arrow stay unsupported, as they are everywhere.

**Template literals** (untagged). The lexer returns a template token and the parser scans it on demand, the
way it does regular expressions: `Lexer::template_chunk` reads one piece (up to the closing backtick or
`${`) and reports its cooked text and raw text; each substitution is a normal expression. Escapes follow
the spec (octal escapes and bad `\x`/`\u` are errors in an untagged template), `\r\n` and `\r` become `\n`,
and the compiler uses a new `ToStr` op (ToString with the string hint, so `${obj}` calls `toString` before
`valueOf` and `${symbol}` throws) and ordinary string concatenation. Tagged templates are `Unsupported`:
the lexer already keeps the raw text for them.

**A bug the new code found in old code.** `arrow_follows`, the scan that decides whether a `(` starts
arrow parameters, ran only on an error path before; arrows put it on every parenthesis. It looped forever on
a template token (a template token does not advance the lexer by itself). It now skips whole template
literals, nested ones included.

**Deliberate differences from QuickJS**
- An arrow's expression body in a `for (` initializer does not take the `in` operator (the grammar's
  `ConciseBody[?In]`): `for (var f = () => 'a' in o, ...)` is a SyntaxError here and QuickJS accepts it.
  Covered by `tests/arrows.rs`.

test262: **10,465 pass** (was 10,080), 0 lost, 385 gained. `corpus/arrows.js` (65 cases) and
`corpus/templates.js` (57) agree with QuickJS; both are also in the native-against-wasm32 check, which now
covers 483 programs.

### Stage 4b: default and rest parameters

`function f(a, b = a + 1, ...rest)`, on functions, methods' accessors and arrows. The AST keeps `params`
(names), `defaults` (one optional initializer per name) and `rest`. The parser shares one parameter-list
routine between functions and arrows and applies the early errors the grammar needs: a duplicate name
is an error whenever the list has a default or a rest (and always in arrows and strict code), `"use strict"` over
a non-simple list is an error, a rest parameter must be last with no initializer and no trailing comma, and a
setter takes one plain parameter.

- **Defaults** run on entry, in order, into the argument's own slot (`GetLocal i; JumpIfNotUndef done;
  <initializer>; SetLocal i; Pop`), so an earlier parameter is visible to a later default, and a captured
  parameter is copied to its heap slot right after its own default, before the next one runs. An anonymous
  function used as a default is named after the parameter.
- **Rest** takes the arguments past the named ones. `push_frame` builds the array before it drops the extra
  arguments and stores it in the slot just after the named parameters; that slot is captured like any other
  parameter when a closure needs it.
- **`length`** is now its own field on the code (`Code.length`): the parameters before the first default or
  rest, which is not the number of arguments the frame copies (`nparams`).
- A default that reads itself or a later parameter, and a scope of its own for the body, came later: see
  "Scopes: `super()` in arrows, `let` without checks, parameters".

**Deliberate differences from QuickJS** (`tests/arrows.rs`): `function f(a, g = () => a) { a = 99; return g(); }`
returns 99, as the specification says (the body has no `var a`, so the assignment is to the parameter that the
closure also reads); QuickJS returns 1. `({ set s(...v) {} })` is a SyntaxError here; QuickJS accepts it.

test262: **10,519 pass** (was 10,465), 0 lost, 54 gained.

`corpus/params.js` has 80 cases: 76 agree with QuickJS, 4 are `Unsupported` (two reads of a later parameter,
two object-literal method shorthands, which belong to the class stage).

### Stage 5a: iterators, `for-of`, spread, computed keys and methods

**The iterator protocol.** `GetIterator`, `IteratorStep`/`IteratorValue` and `IteratorClose` are VM
helpers (`vm/iter.rs`) that the interpreter ops and the built-ins share. `%IteratorPrototype%`,
`%ArrayIteratorPrototype%` and `%StringIteratorPrototype%` exist, with `next`, `@@toStringTag` and
`@@iterator`; `Array.prototype.keys/values/entries/@@iterator` and `String.prototype[@@iterator]`
(by code point) use them. An iterator is `Class::Iter { target, pos, kind }`, so it is plain heap
data, and a finished one drops its target.

**`for-of`.** The iterator and its `next` sit on the stack as two values under a `Ctl::Iter`
entry. An error from `next`, from the result's `done` or from its `value` does not close the
iterator; one from the binding or the body does, through a handler that runs `return` and drops
its errors before rethrowing. Leaving the loop early (`break`, `continue` to an outer label,
`return`) closes it with a normal completion, so an error or a non-object from `return` is an
error. `jump_out` walks the control entries innermost first and emits each entry's exit in
order. When a `finally` sits between the jump and an enclosing `for-of`, the iterator's exit
runs as a trampoline after that `finally`, with the pending completion record kept on the stack.

**Spread.** `[...a]`, `f(...a)` and `new C(...a)` build one argument array with `ArraySpread` and
then call through `CallSpread`/`NewSpread`, which put the elements on the stack. A spread call is
capped at 65,536 arguments (a `RangeError`), so a huge array can't flood the stack.
`Array.from` follows the spec: it reads `@@iterator` once, drains the iterator, closes it if the map
function throws, and falls back to an array-like only when there is no iterator.

**Object literals.** Computed keys (`ToKey` converts the key once, before the value), method
shorthand, shorthand properties and computed accessors. Anonymous functions under a computed key
are named from it at run time (`SetFnName`, with the `get `/`set ` prefix for accessors).
A method is not a constructor, has no `prototype`, and takes no duplicate parameters.

**Two fixes found on the way.**
- Assigning to `o[k]` as a `for-in` target stored nothing: the stack order was wrong. `Rot3` fixes it.
- A `var` in a `for` loop body that redeclares the loop's own `let`/`const` is now the early
  error it should be (for `for`, `for-in` and `for-of`).

**test262:** **11,036 pass** (was 10,519), 0 lost, 517 gained; the parse-only ratchet has 0 regressions
(2,827 more tests now parse, since arrows, templates, spread and `for-of` are no longer `Unsupported`).
Speed is 1.82x QuickJS on the micro programs (bar 2x) and 2.20x on the larger workloads.
The fuel and peak-memory baselines moved by the realm's new objects (155 fuel, about 6.6 KB) and were
regenerated on purpose.

**Verification.** `corpus/iterators.js` has 115 cases (111 agree, 4 are `Unsupported` for
`arguments`), including `break`/`continue`/`return`/`throw` through nested loops and `finally`, a
throwing or non-object `return`, a `next` that throws, GC pressure inside `next`, the body and
`return`, and the computed-key order of evaluation.

**Limits.** The spike's register lowering (`--features spike`) reports the new ops as unsupported and
keeps those functions on the stack machine. Spread arguments are materialized as an array first.
There is no fast path for arrays in `for-of` or spread yet; the plan is an inline cache keyed on
the array iterator being unmodified, once correctness is settled.

### Stage 5b: destructuring

**Patterns.** `Pattern` is a name, an assignment target (`a.b`, `a[i]`), an array pattern or an object
pattern, each with defaults and an optional rest. They work in `var`/`let`/`const` declarations, function
and arrow parameters (including a rest pattern), `catch` parameters, the heads of `for`, `for-in` and
`for-of`, and assignment (`[a, b] = [b, a]`, `({a} = o)`). Object literals gained `{...x}`. The parser reads an
assignment pattern as the expression it looks like first and converts it (`cover_pattern`), with the usual
early errors: `{a = 1}` outside a pattern, a rest that is not last or is followed by a comma, a
parenthesized literal as a pattern (`[({a})] = x`), a repeated name in a `let`/`const`/`catch`/parameter
pattern. A parenthesized array or object literal, and a spread followed by a comma, are marked in the AST
with a one-element sequence, which evaluates the same and is never a valid pattern.

**Compiling.** `bind_pattern` consumes the value on top of the stack, in declaration mode (`init_name`) or
assignment mode (`store_name`). A pattern's temporaries live in frame slots that are released when it ends,
so a long function with many patterns does not grow its frame. An object pattern copies its source into a
slot, reads each property with `GetProp` (a plain name) or `GetElem` (a string, number or computed key,
evaluated once), and a rest element leaves out the keys it named (`ObjRest`). An array pattern keeps its
iterator, `next` and a done flag in three slots and runs inside a handler: `DStep` and `DRest` read from it,
`DClose` closes it after a normal end, and `DAbort` closes it while an exception passes, dropping errors from
`return` as the specification says. The done flag is set before `next` is called, so an error from `next`
itself does not close the iterator, while an error from a default or a store does. A member target
(`[o.x] = v`) evaluates its object and key before the value is fetched, as the specification orders it.

**Differences from QuickJS** (each has a unit test in `tests/destructuring.rs`, not a corpus case):
- `{...'ab'}` is `{0: 'a', 1: 'b'}` here and `{}` in QuickJS, which ignores every primitive source in an object
  spread. `Object.assign` agrees with the specification in both.
- `function f([a]) { let a; }` and `catch ([a]) { let a; }` are SyntaxErrors here, as the specification says;
  QuickJS accepts both.
- A default that reads the name of its own or a later parameter, including one a pattern binds, was
  `Unsupported` in this stage; it is a ReferenceError now.

**Verification.** `corpus/destructuring.js` has 111 cases, all agreeing with QuickJS (iterator closing on every
path, getter order, defaults, nested patterns, member targets, `for` heads, closures per iteration, early
errors). The full differential is 1,006 cases with 0 mismatches and 6 `Unsupported`. Native and wasm32 agree
on 848 programs. Fuel and peak memory of every existing benchmark program are unchanged, and the
instruction count against QuickJS is still 1.82x. test262: **12,965 pass** (was 11,036), 0 lost, 1,929 gained;
the parse-only ratchet is 24,512 (was 22,410), 0 lost.

**Next (as written then):** generators and `async`, then the regexp engine (which unlocks the regexp-dependent
`String` methods). `Function` constructor, `Reflect`, `Error` extras, `JSON`, `Map`/`Set` and `arguments` are the
other big test262 buckets. Each stage keeps the differential corpus and both ratchets green.

### Stage 5c: classes

**What runs.** Class declarations and expressions: a constructor (explicit, or the default one), methods,
getters and setters, `static` members, computed keys (strings, numbers, symbols), `extends` (a constructor,
`null`, or a built-in such as `Array`, `Number` and `String`), `super(...)`, `super.x` and `super[x]`, public
instance fields and static fields, `new.target` in a function or constructor, and the class body being strict
code. A class's name is also a `const` binding inside the class, and in its temporal dead zone while the
heritage and the computed keys run.

**Parsing.** A class becomes one AST node (`Class`) holding the constructor, the members, and two synthesized
functions: `init`, whose body defines the instance fields in order, and `static_init`, which defines the static
fields. A computed field key is evaluated when the class is defined, so it is stored in a hidden variable
(`%fk0`, ...) that the initializer reads. The default constructors are synthesized too: an empty one for a base
class, and one that forwards its rest array to `super` for a derived class (the specification's rule that does
not observe `Array.prototype[Symbol.iterator]`). The early errors are the specification's: a duplicate
constructor, a constructor that is an accessor or a field, a static `prototype`, `super()` outside a derived
constructor, `super.x` outside a method, `arguments` in a field initializer, and a `"use strict"` directive
over a non-simple parameter list (now an error in strict code as well, which also fixed object-literal and
plain methods).

**Compiling.** `class_inner` opens a scope that holds the inner name and the hidden variables `%proto`,
`%ctor`, `%init` and the field keys; the functions inside reach them like any captured variable, so `super.x`
needs no home-object slot on the function. Evaluation order follows `ClassDefinitionEvaluation`: heritage, the
constructor's closure, then each member in order (a computed key is converted once), then `%init`, then the
inner name is initialized, then the static fields run with the class as `this`. Ops: `ClassDef` (validates the
heritage and makes the constructor and the prototype object), `ClassMember`/`ClassMemberElem` (define a method
or accessor through `[[DefineOwnProperty]]`, so a non-configurable key such as `prototype` is a TypeError),
`DefField` (`CreateDataPropertyOrThrow`, so a frozen `this` is a TypeError), `ProtoOf`, `SuperGetProp`/
`SuperGetElem`, `SuperCall`/`SuperCallSpread` and `NewTarget`. All of them are rare ops, out of line, so the
hot loop did not change: fuel and peak memory of every existing benchmark are identical.

**Construction.** A frame now carries `new_target`. `new_this_for` makes the object from the new target's
`prototype`, and a derived class's constructor starts with no `this` (`Value::Empty`): reading it before
`super(...)` returns is a ReferenceError (`Op::This` checks), `super(...)` constructs the parent with the same
new target (a built-in parent makes its own object, which then gets the new target's prototype), and a second
`super()` is a ReferenceError. What a derived constructor returns is checked in the caller's context: an
object is used, `undefined` gives `this`, anything else is a TypeError. Arrow functions read `this` through the
hidden `%this` cell as before; in a derived constructor that cell is a `let`, initialized right after `super`
returns and before the fields are defined, since a field initializer may call such an arrow. Calling a class
without `new` is a TypeError. `super(...)` pushes the parent's frame on the interpreter's frame stack, as `new`
does (see "Recursion caps" below), so a chain of derived classes goes as deep as plain calls. The register spike
declines a derived constructor.

**Also fixed, because test262's class tests found them:** `Function.prototype.caller` and `.arguments` are
accessors that throw (%ThrowTypeError%, non-extensible, with a frozen `length` and `name`), so a class or any
strict function has no own `caller`/`arguments` and reading either is a TypeError; identifier characters
outside `ID_Start`/`ID_Continue` that Unicode adds through `Other_ID_Start`/`Other_ID_Continue` (for example
U+2118) are accepted. A stack-balance bug in field definitions (an extra `Pop`) showed up as a panic with
more than a few fields; `corpus/classes.js` now has a case with ten.

**Not built (`Unsupported`, never guessed):** `accessor` fields, `super` in an object-literal method, `super()` and
`new.target` inside an arrow function, `super.x = v` and `delete super.x`.

**Differences from QuickJS:** none in the corpus. Two places follow the specification and QuickJS happens to
agree today; they are covered by `tests/classes.rs`.

**Resolved (see "Recursion caps"):** `super(...)` used to run the parent constructor through a nested interpreter loop,
so a chain of derived classes shared the 120-deep native cap and the 120th class threw a `RangeError`. It is now an
ordinary construct frame and a chain goes as deep as plain calls (998 on every target).

**Verification.** `corpus/classes.js` has 84 cases (inheritance, fields, computed keys, symbols, accessors, new.target,
`super` in arrows and static members, derived-constructor returns, built-in parents, a 400-class chain,
GC pressure in keys and fields, early errors), all agreeing with QuickJS. The full differential is 1,090 cases (1,084 agree, 6 unsupported) with 0
mismatches. `tests/classes.rs` (16 tests) covers the limits, resource accounting and error text.
Native and wasm32 agree on 932 programs. test262: **14,809 pass** (was 12,965), 1,860 gained; the
parse-only ratchet is 26,856 (was 24,512). The only baseline entries that moved from pass to skip are 16 (full) and
23 (parse-only) tests with `features: [caller]`: they passed by accident while no `caller` property existed, and with
the specified throwing accessor on `Function.prototype` a sloppy function's `f.caller` is a TypeError, which those
tests do not expect. The runner now skips the `caller` feature on purpose (`DEFAULT_SKIP_FEATURES`), so nothing
regressed silently. The thrower and its two accessors grow the realm: every program uses 26 more fuel and about 900
more bytes of peak memory, so `bench/baseline.json` and `bench/workloads-baseline.json` were regenerated on purpose
(`tools/baseline-check.mjs` passes; instructions against QuickJS are unchanged at 1.82x). The class directories now fail on missing built-ins
(`eval`, `Map`, `Proxy`, `Date`, ...) and on one scoping gap: a function with parameter expressions should give
the body's `var`s their own environment (`scope-*-paramsbody-var-open`, 8 tests), which the compiler does not
do for plain functions either.

### Stage 5d: `JSON`

**What runs.** `JSON.parse` (with a reviver) and `JSON.stringify` (with a replacer function or array, `space`
as a number or string, `toJSON`, and the primitive wrappers), plus `JSON[@@toStringTag]`. The code is
`src/vm/json.rs`, about 600 lines, no `unsafe`.

**Parsing.** A strict JSON grammar over the UTF-16 text: no trailing commas, no leading zeros, no raw control
characters, no comments, and only the four JSON whitespace characters. `__proto__` is an ordinary own key and
a duplicate key keeps its first position with the last value. The reviver walks bottom-up, takes the keys
before it recurses (as the specification does), and treats a refused `CreateDataProperty` (a non-configurable
property, a non-extensible holder) as a silent no-op, which test262 checks.

**Stringifying.** Output is built in one buffer and charged per code unit through `copy_fuel`, so the output
length is bounded by fuel and by `MAX_STRING_LEN` (`StringTooLong`), not only by memory. Lone surrogates are
written as `\udXXX` escapes (well-formed `JSON.stringify`). A cycle is a `TypeError`.

**Limits.** Nesting is capped at 512 levels in both directions and gives a `RangeError`, instead of growing the
native stack (the one place where a deep value would have recursed natively).

**Not built.** `JSON.rawJSON` and `JSON.isRawJSON` (QuickJS-NG has them; test262 at this revision has 8 tests for
them, which stay failures on purpose), and nothing that needs `Proxy` (18 tests fail with `Proxy is not defined`).

**Verification.** `corpus/json.js` has 112 cases against QuickJS: grammar errors by name, escapes, numbers, the
reviver (order, `this`, deletion, mutation, non-configurable and frozen holders), `toJSON`, replacers, every
`space` form, cycles, sparse arrays, wrappers and surrogates. All agree. The full differential is 9,292 cases
(9,286 agree, 6 unsupported, 0 mismatch). test262 `built-ins/JSON`: 109 pass (was 0), 29 fail (18 need `Proxy`, 8
are `rawJSON`, 3 are language gaps), 26 unsupported. Overall **37.76%** of eligible tests (was 37.32%), 176 gained,
0 lost. The realm gains a `JSON` object, so every program uses about 37 more fuel and 1.4 KB more peak memory:
`tests/golden/fuel-exact.txt`, `bench/baseline.json` and `bench/workloads-baseline.json` were regenerated on purpose.
Native and wasm32 still agree on all 932 programs.

### Stage 5e: `Map`, `Set`, `WeakMap`, `WeakSet`

**What runs.** `Map` and `Set` with the constructors (any iterable, through the possibly overridden `set` /
`add`, closing the iterator on failure), `get`/`set`/`has`/`delete`/`clear`/`size`/`forEach`, the three iterators,
`@@species`, `@@toStringTag`, subclassing, `Map.groupBy`, and `Map.prototype.getOrInsert` /
`getOrInsertComputed`. `WeakMap` and `WeakSet` have the same tables and no iteration. The code is
`src/vm/collection.rs` (about 700 lines) plus the collector change below; no `unsafe`.

**Layout.** A collection is `Class::Collection(Box<Coll>)`: its entries in insertion order in a `Vec`, and an
open-addressing index of `u32` positions over them. Hashing reads only the key's contents (a string's code units,
a number's bits with `-0` and `NaN` normalized, an object's arena index), so the layout, the order and the
bytes charged are the same on every platform and in every run. The model charges 48 bytes per entry and 4 per
index slot, exactly as the vectors grow and shrink; deleting leaves a tombstone, and the entries are compacted
when the index fills.

**Iterators.** An iterator holds no position into the entries. It holds the sequence number of the first entry
it has not yet produced (each entry gets a larger number than every earlier one, tombstones keep theirs), and a
position hint that is used while the collection's `epoch` has not moved. Deleting, adding, clearing and
compacting while iterating all follow the specification, a deleted-and-re-added key is visited again, and
nothing has to track which iterators a collection has.

**Weak collections.** The collector does not treat their entries as edges. After the ordinary marking it runs an
ephemeron pass: an entry keeps its value alive only while its key is marked, and marking a value can make
another key alive, so the pass repeats until nothing is added. Entries whose key did not survive are then
emptied (value and key both, so no stale handle remains), and compaction releases their bytes at the next insert.
A key can be an object or a symbol outside the global registry; a symbol key is held strongly, which nothing in
the language can observe.

**Not built.** `Map`/`Set` fast paths for array arguments. (The set methods, `union` and the others, came later; see the
section of that name.) (`WeakRef` and `FinalizationRegistry` came later; see
the section of that name.)

**Verification.** `corpus/collections.js` has 125 cases against QuickJS (SameValueZero keys, ordering,
iteration while deleting, adding, clearing and compacting, constructors and overridden adders, subclasses,
receiver checks on every method, property attributes, weak keys, and values reachable only through other
values after collections), all agreeing. `tests/collections.rs` (12 tests) covers the resource limits, memory
returned on `clear` and on death, a queue pattern that must not leak tombstones, determinism of two runs,
the JSON depth and output limits, and the weak-map reclamation, including an ephemeron chain across several
collections. The full differential is 9,417 cases (9,411 agree, 6 unsupported, 0 mismatch). test262:
**39.08%** of eligible tests (was 37.76%), 525 gained, 0 lost. The three failures left in `built-ins/Map` and
`Set` need `Reflect.construct`. The realm grows by about 12 KB and 600 fuel at startup, so the goldens and the
two benchmark baselines were regenerated on purpose.

### Stage 5f: `Reflect`

**What runs.** All thirteen methods and `@@toStringTag`, in `src/vm/reflect.rs`. `Reflect.construct` takes a new
target (`Vm::construct_with`, which also gives a built-in's result the new target's prototype, as `super()` does),
and treats a bound function and a new target equal to it as the bound function's target with its bound arguments in
front. `Reflect.set` with a receiver follows `OrdinarySet`: a setter runs with the receiver as `this`, a data
property is written on the receiver (or created there), and a frozen, read-only, accessor or non-object receiver
gives `false`. An argument list over 65,536 entries is a `RangeError` instead of being cut short.

**Verification.** `corpus/reflect.js` has 45 cases against QuickJS, all agreeing. The full differential is 9,462
cases (9,456 agree, 6 unsupported, 0 mismatch). test262: **39.40%** of eligible tests (was 39.08%), 128 gained,
0 lost. Startup grows by about 300 fuel, so the goldens and benchmark baselines were regenerated on purpose.

### Stage 5g: the `arguments` object

**What runs.** `arguments` in every non-arrow function, mapped or unmapped as the specification says: a sloppy
function with simple parameters gets a mapped object (writing `arguments[i]` changes parameter `i` and the
reverse), everything else (strict code, a default, rest or pattern parameter) gets a plain copy whose `callee` is
the shared %ThrowTypeError%. An arrow reads the object of the function around it, and at the top level the name is
an ordinary global lookup. A parameter, a function declaration or a `let` named `arguments` hides the object; a bare
`var arguments` keeps it. `length`, `callee`, `@@iterator` (the intrinsic `Array.prototype.values`) and the
`[object Arguments]` tag are as in the specification.

**How.** The scope analysis no longer pretends every function declares `arguments`: a function that is not an
arrow declares it only when its own code or an arrow inside it names it (`free.rs`). Such a function keeps all its
arguments in an array in a hidden local slot, made in the rare-entry part of `push_frame` before the extra
arguments are cut (an ordinary call pays one more flag test, not a branch). `MakeArguments` turns the array
into the object after the scope is opened. For a mapped object the parameters are forced into the function's heap
scope, and `Code::args_map` says which scope slot stands for which index; the object holds the scope and the map
(`Class::Arguments`). Four places know about it: `own_prop` reads a mapped index from the scope, `write_own`
writes through, `define_own_property` follows 10.4.4.2 (a value is written through, `writable: false` or an
accessor breaks the link), and `delete_property` breaks it.

**Verification.** `corpus/arguments.js` has 77 cases against QuickJS (aliasing both ways, duplicate names, the
`defineProperty` and `freeze` transitions, arrows and nested functions, hiding by a parameter, `var`, `let` or a
function, strict and non-simple parameters, `callee`, a long-lived object under garbage collection), all
agreeing. The full differential is 9,539 cases (9,537 agree, 2 unsupported, 0 mismatch). test262: **45.34%** of
eligible tests (was 39.40%), 2,354 gained, 0 lost. Fuel and memory of every benchmark program are unchanged.

### Stage 6a: generators

**What runs.** `function*` declarations and expressions, generator methods in object literals and classes
(plain, computed and `static`), `yield`, `yield*` over any iterable, and the generator object's `next`,
`return` and `throw`. `yield` is a reserved word inside a generator, in its parameters and in arrows nested in
it, and an ordinary identifier elsewhere in sloppy code. Generator functions are not constructors; each has
its own `prototype` (writable, not configurable, no `constructor`) that inherits from `%GeneratorPrototype%`,
and they inherit from `%GeneratorFunction.prototype%`. There is no `GeneratorFunction` constructor global.

**How a generator is stored.** A generator is a heap object (`Class::Generator`) holding plain data: the code
index, the saved pc, the scope, `this`, the callee, the open `try` handlers (their stack heights relative to
the saved slice) and the slice of the operand stack the frame owned. Nothing in it is a Rust pointer or a
native stack, so a snapshot of the heap is a snapshot of the suspended generators, the collector traces the
values in it, and it is charged in the cost model like an array of the same size (a fixed part plus 16 bytes
a slot).

**How it runs.** `GenStart`, the first op of a generator's body (after the parameters and their defaults, so
a parameter error throws at the call), copies the frame into a generator object, pops the frame and returns
the object as if the call had returned. `yield` copies the frame back into the generator it belongs to and
hands the value out. `next`, `return` and `throw` copy the slice back onto the stack, push the frame and run a
nested interpreter loop until the body yields or ends. The resumed `yield` finds `received mode` on the
stack: `ResumeNext` continues with the value, `ResumeThrow` throws it, and anything else is a `return`, which
leaves through the enclosing `finally` blocks like any other. `yield*` is one op that stays on itself: it
forwards the received value, `throw` or `return` to the delegate and, while the delegate is not done, hands
the delegate's own result object out unwrapped, as the specification requires.

**Resources.** Resuming runs one nested loop, so it shares the native-depth limit (120) with callbacks; deep
recursion through generators ends in a `RangeError`, never a crash. Saving and restoring a
frame is charged fuel in proportion to the slice (`copy_fuel`), and a finished generator drops its slice and
gives the bytes back. A generator that resumes itself is a `TypeError`.

**Not built in this stage:** async generators, `for await` and the `GeneratorFunction` constructor; stage 6c has them.

**Known limit: recursion through generators is 119 levels deep.** Resuming a generator runs a nested interpreter
loop. A `yield*` to another generator or a `for-of` over one now resumes it directly (see "Recursion caps"), one
level of the native-depth cap each, so `function* d(n) { if (n) yield* d(n - 1); }` throws a `RangeError` at
`d(120)` where QuickJS runs 454 levels for `yield*` and 908 for `for-of`. It ends in an error, not a crash
(`tests/generators.rs` and `tests/recursion.rs` pin that). The fix that would remove the limit is the one `new`
already uses: when the callee is the intrinsic `next` and the receiver is a suspended generator, push its frame
on the interpreter's own frame stack and let `yield` and `return` deliver the iterator result to the caller's
frame, in `IterNext` and `YieldStar`. That is a stage of its own.

**Verification.** `corpus/generators.js` has 73 cases: next, return and throw before the start, while
suspended and after the end; `finally` that yields or overrides during `return`; `yield*` forwarding of all
three, with arrays, strings and generators and a delegate with no `throw`; closures and local state across
yields; spread, destructuring and `Array.from` from a generator; early exit from `for-of`; the prototype
chains and property attributes; generator methods in classes and objects; GC while many generators are
suspended. 70 agree with QuickJS and 3 are `Unsupported` (they need direct `eval` to check early errors).
`tests/generators.rs` covers those early errors, the memory and fuel accounting, collections while suspended,
re-entrance and the depth limits. The full differential, with the other stages merged in, is 1,625 cases
(1,620 agree, 5 unsupported, 0 mismatches), and native and wasm32 agree on 1,242 programs (the generator, `JSON`
and collection corpora are all part of the determinism check now). test262: **21,246 pass** (18,739 on the branch before
this stage, 14,985 on `main`) with 0 lost; the parse-only ratchet is 29,532 (was 26,856). The gains
are mostly in `language/statements/generators` and `language/expressions/generators` (508), `yield` (54) and
`for-of` (101); the `class` directories (1,042) and object literals (285) gained mostly through their
generator-method fixtures. `built-ins/GeneratorPrototype` passes 50 of 61. The new protos and natives grow the
realm, so the goldens and both fuel and memory baselines were re-recorded on purpose.

**The instruction gate.** The stages merged into this branch since `main` (collections, `Reflect`, `arguments`, `Date`
and this one) together put the allocation-heavy workloads over the 1% gate on the engine's own instructions in
`bench/ir-baseline.json`: against the baseline recorded on `main`, `binary-trees` is +2.7%, `closures` +2.1%,
`text-processing` +2.1%, `word-count` +1.6%, `array-pipeline` +1.5%, and `objects-oop`, `string-sort`,
`string-scan` and `tokenizer` between +0.4% and +1.0%; `interpreter`, `matmul`, `nbody`, `quicksort` and `sieve` moved
−0.5% to −1.9%. The geometric mean against QuickJS is 1.82x, as it was. `callgrind` on `binary-trees` points at the
collector and the allocator, not the interpreter: `Class` now has several more variants that own heap data
(`Collection`, `Generator`, `Arguments`), so its drop glue is no longer small enough to be inlined into the sweep (a
call per freed object, +4.7 M of 1.3 G instructions), and the marking loop in `collect` is larger. Moving the
weak-collection ephemeron pass into two cold functions and forcing `push` inline recovered part of it. I did not find
the rest in the time I gave it, so the baseline was re-recorded on purpose (the policy in `docs/vs-quickjs.md`) and the
number above is the cost to look at: a good next step is to put the rare classes behind one boxed variant so the
common drop glue stays small. The register spike declines generators.

### Stage 6b: async functions, and `await` (on top of stage 6a's `Promise`)

Two sessions built a `Promise` at the same time. This tree keeps the other session's (stage 6a, below: the job
queue, the combinators, `AggregateError`, `Promise.try`) and adds the async functions on it; there is one `Promise`.

**What runs.** `async` function declarations and expressions, `async` arrows, `async` methods in object literals and
classes, and `await`. A promise's job queue, its reaction order and `Symbol.species` are stage 6a's. A script is
judged the way stage 6a judges it: the value is read before the queued jobs run, and a test that wants the settled
value says so with `//@@` steps. A call that never settles stays pending; it is not a hang.

**How an async function runs.** The call goes through the same op as a generator's start (`GenStart`, then a test of
`code.is_async` in one out-of-line function, `gen_start`): it makes a hidden generator object around the running
frame, makes the result promise, and runs the body to its first `await`. `await e` is `Yield`, so the frame is saved
the way a generator's is, and the awaited value goes through `PromiseResolve` (`promise_resolve_with`) and a reaction
(`perform_then`) whose handlers are two bound natives that resume the body from a job. The order of effects is
therefore the order of the job queue, by construction. A rejected `await` throws into the body at the `await`, so
`try`/`catch` and `finally` work; a body that returns resolves the promise and one that throws rejects it. Parameter
defaults run inside the promise, so an error there rejects it instead of throwing at the call. Async functions are
not constructors, have no `prototype`, and their `[[Prototype]]` is `%AsyncFunction.prototype%` (its
`@@toStringTag` is "AsyncFunction"). The code is `vm/async_fn.rs`.

**Resources.** An async function called from script runs its first segment on the caller's frame stack (see
"Recursion caps"), so `async function f(n) { if (n) await f(n - 1); }` works to 998 levels and then rejects with a
`RangeError` (QuickJS runs 467), an error and not a crash. An async function called from a native (a `then`
callback, `Array.prototype.map`) still runs a nested loop and shares the native-depth cap. A call suspended on a promise that never
settles stays in memory until the session ends.

**Not built:** async generators, `for await` and top-level `await` (stage 6c), the `AsyncFunction` and
`GeneratorFunction` constructors and a working `Function` (held back: `wellKnownIntrinsicObjects.js` builds
`async function* () {}` through it, which is unsupported until 6c, so a real `Function` would end those runs), `Array.fromAsync`, `Promise.allKeyed` and `allSettledKeyed`, and unhandled-rejection
tracking.

**Where it follows the specification and QuickJS does not.** `await` of a value whose `constructor` getter throws:
the error is thrown into the body at the `await` (where a `try` can catch it), as `PromiseResolve` says; QuickJS lets
it escape past the `try`. It is pinned in `tests/async.rs`, not the differential corpus.

**Verification.** `corpus/async.js` has 54 cases (4 need direct `eval`, so they are unsupported) and
`corpus/promises-extra.js` 52 more `Promise` cases (the first session's own 39 are `corpus/promises.js`). Both are
run through `tools/diff.mjs`'s `toSteps`, which turns each program into two `//@@` steps: the first records what its
last expression settles with, the second reads it after the queue has drained, on QuickJS and on the engine alike, so
the order of effects is compared, not only the final value. Reaction order across `then`, `catch`, `finally`,
thenables, `await` of values, promises and thenables, rejection through `await` and `try`, interleaved async
functions, 2,000-long `then` chains, 3,000 sequential awaits, strings held across a suspension, subclasses and
species, and `hostCall`-style promises settled later are all in there. The full differential is 1,868 cases, 0
mismatches, 9 unsupported, and native and wasm32 agree on 1,738 programs. `tests/async.rs` covers a throwing
`PromiseResolve` inside `await`, a never-settling promise, memory coming back after 20,000 async calls, determinism
and the early errors. test262: **24,156 pass** (23,645 on the other session's head), 511 more, with 0 lost; 60.87% of eligible. The
parse-only ratchet is **30,213**, unchanged, 0 lost.

**An early error the review found:** `await` was accepted as a plain parameter name in async code
(`async (a, await) => 1`, `async function f(await) {}`, `async (await = 1) => 1`); `param_name` now rejects it, and
`corpus/await-names.js` (25 cases, all agreeing with QuickJS) pins it, with seven more test262 passes.

**A bug the differential found:** `AggregateError` is made with the promises, before `Error` exists, so its
`[[Prototype]]` was never linked to `Error`; `Object.getPrototypeOf(AggregateError) === Error` was false. It is linked
after the error constructors now.

**The instruction gate, and a codegen cliff.** Adding the async functions cost the interpreter loop up to 2.75% in
instructions retired (`matmul`; `sieve` 2.5%, `quicksort` 2.3%, `nbody` 2.0%, `interpreter` 1.6%) when measured alone
on `f30bb27`, and moved the geometric mean against QuickJS from 1.82x to 1.85x. The cause is not a cost of promises:
nothing in the new code runs in an ordinary loop. The experiments, each on a clean worktree of the previous commit:
adding only a new `Op` variant and an arm that traps costs `matmul` 3.6%; adding `Class::Promise`, `Code.is_async`,
the new `Realm`, `Atoms` and `Vm` fields, or the `make_closure` branch alone costs nothing; the new arm's body costs
nothing. `callgrind` shows one more instruction on the dispatch path of every op (7 became 8): `pc` was in a register
and is now reloaded from the stack, so the interpreter loop, one function with hundreds of arms, crossed a
register-allocation threshold where one more live value spills. Dropping the new variant (async functions share
`GenStart`), moving `collect` out of line and marking the cold `class_def`, `make_arguments`, `for_in_prep` and
iterator setup `#[inline(never)]` recovered most of it; moving the `tri!` error path into one cold function made it
worse (+7%), so it was reverted.

On the merged tree the other session's `Promise` commit (`b853746`) already sat 2% to 4% over the committed
`bench/ir-baseline.json` on eleven workloads (`sieve` 1613M against a baseline of 1551M, `objects-oop` +4.0%,
`quicksort` +3.7%, `tokenizer` +3.3%), before any async code, so the merged tree was at 1.86x.

**The `run_loop` split, and what actually fixed it.** Two changes recovered all of it and a little more (engine's
own instructions, native x86-64, before and after: `matmul` 379.1M to 364.2M, `sieve` 1,573M to 1,504M, `quicksort`
800.0M to 771.8M, `nbody` 2,063M to 1,989M, `interpreter` 1,238M to 1,203M, `objects-oop` 813.8M to 802.5M; the
geometric mean against QuickJS is back to 1.82x and every workload is under the baseline from before the async stage):

1. **The op slice is a local.** `let ops: &[Op] = &code.ops;` once per frame, and the loop reads `ops[pc]`. The loop
   had been going through `code` (an `Rc<Code>` held on the stack) for the slice's pointer and length on every op, three
   dependent loads before the bounds check. By itself this is worth 1.0% to 1.6% on every workload.
2. **Thirteen cold arms moved out of the hot `match`** into the existing out-of-line `rare_op`: `MakeArguments`,
   `TypeofGlobal`, `DeleteGlobal`, `DeclGlobalVar`/`Fn`/`Lex`, `InitGlobalLex`, `DeleteProp`, `DeleteElem`,
   `ArrayHole`, `InitProto`, `ForInPrep` and `ConstAssign`. Alone this was no better (+0.5%: the function is not
   slow because of its size); together with (1) it is worth another 2% to 3%.

It is still a lottery, not a design: a second batch of eight more arms (`ForInNext`, `InitGetter`/`Setter`,
`InitElem`, `In`, `Instanceof`, `ToStr`, `Callee`, `GlobalThis`) made `matmul` 1.7% worse and was dropped. Whatever
the next op costs is found by measuring, not predicted, and `tools/irbench.mjs --check` is what catches it. The
structural alternatives (a hot loop of the common ops and a cold one for the rest, or tail-call dispatch) were not
needed to get here and were not tried.

## Decision needed

Approve **M1** and its first decision. M1 is the real parser and interpreter. The
proposal:

- **Parse to an AST, compile to register-less stack bytecode**, with locals
  resolved to frame slots at compile time. This is where the speed comes from.
- **Roots: a shadow stack.** The interpreter's value stack lives in the heap and
  is the root set; native frames hold handles only through it. Collection is then
  allowed at any allocation, and `Atom`s are pinned the same way.
- **First target:** make the real test262 `harness/assert.js` and `sta.js` run, which
  unlocks the 35,101 tests now blocked on `function`, and measure the pass rate
  from there. That is a concrete, checkable M1 gate.

If you would rather start from a different interpreter design (register machine,
or a closure-compiled tree), say so before M1 begins: it is the one decision that
is expensive to change later.

### Stage 5h: `Date`

**What runs.** The whole of `Date`: the constructor (no arguments, a time value, a string, another Date, or up to
seven components, with the two-digit-year rule), `Date.now`, `Date.parse`, `Date.UTC`, every getter, setter and UTC
variant (including the legacy `getYear` and `setYear`), `toISOString`, `toJSON` (generic), `toString`,
`toDateString`, `toTimeString`, `toUTCString` (and `toGMTString`, the very same function), `toLocale*String`, and
`@@toPrimitive`, which makes a Date add as a string and compare as a number. A Date is `Class::Date(f64)`: the
time value, `NaN` when invalid, no space beyond the object.

**Two decisions that keep a run reproducible.** The local zone is UTC (no offset, no daylight saving), so
`getHours` and `getUTCHours` agree and a program gives the same answer on every host; QuickJS, built for the guest,
behaves the same. The clock is a field of the machine (`Vm::set_now`), starting at 0: `Date.now()` and `new Date()`
never read the host, so fuel, memory and result repeat exactly. A host that wants real time sets it before a run, or
gives a function to ask (`Vm::set_clock`), which `src/vm/clock.rs` calls at every reading. Then a run repeats exactly
if the answers do. Whatever the function answers is taken for a time a `Date` can hold: NaN for 0, and what is out of
range for the nearest end of it.

**Parsing.** `Date.parse` takes the ISO format strictly (expanded years, `T` or a space, `Z` or an offset with or
without a colon, `24:00:00`, any number of fraction digits) and then the looser forms QuickJS reads: `Jan 15 2020
10:00 PM`, `15 Jan 2020`, `1/15/2020`, `2020/01/15`, and what `toString` and `toUTCString` print (so every date
round-trips, including negative and six-digit years). A word it does not know is `NaN`, not a guess. It is stricter
than QuickJS in one place: a day the month does not have (`2020-02-30`, `Feb 30 2020`) or month 0 is `NaN`, where
QuickJS rolls it over; `tests/date.rs` records that on purpose.

**Verification.** `corpus/date.js` has 63 cases against QuickJS, all agreeing (the calendar at its limits, leap
years, every setter with missing, `NaN` and out-of-order arguments, the coercion order, the string forms before the
epoch and beyond year 9999, parse and round-trips, subclassing and `Reflect.construct`). The full differential is
9,602 cases (9,600 agree, 2 unsupported, 0 mismatch). test262: **47.22%** of eligible tests (was 45.34%), 747
gained, 0 lost. The realm grows by a prototype and a constructor, so the fuel and memory goldens and the benchmark
baselines were regenerated on purpose.

### Stage 5i: `ArrayBuffer`, typed arrays and `DataView`

`Class::ArrayBuffer` owns its bytes (charged to the heap budget and returned on `transfer` and on death);
`Class::Typed` and `Class::DataView` are views holding the buffer, a byte offset and a length. The nine numeric element
kinds (`Int8Array` to `Float64Array`) are little-endian with a canonical NaN; the two BigInt kinds are in
"`BigInt64Array`, `BigUint64Array` and the `DataView` BigInt accessors" below. Integer-indexed exotic behaviour is in
`props.rs`, `desc.rs` and `reflect.rs`. The constructors read `new.target.prototype` lazily so validation errors
come first.

**Resizable buffers.** `new ArrayBuffer(n, { maxByteLength })`, `resize`, `transfer` (keeps the maximum),
`transferToFixedLength`. A typed array or DataView over a resizable buffer with no length tracks the buffer
(`LEN_AUTO`); a fixed one goes out of bounds when the buffer shrinks below its end and comes back when it grows.
Methods on an out-of-bounds array throw `TypeError`, its `length`, `byteLength` and `byteOffset` read 0.

**Not built:** `Float16Array` and `DataView.getFloat16`/`setFloat16`, immutable buffers,
`SharedArrayBuffer` and `Atomics`.

**Verification.** `corpus/typed-arrays.js` has 98 cases against QuickJS, all agreeing; `tests/typed_arrays.rs` has 9
tests on memory charge, limits, transfer, GC and byte layout. On the tree merged with generators: differential 9,773
cases (9,768 agree, 5 unsupported, 0 mismatch); native and wasm32 agree on all 1,242 programs. test262: **57.91%** of
eligible, 0 lost (typed arrays alone took it from 47.22% to 51.59%, 1,736 tests, before the merge). Known quirks of the oracle, kept out of the corpus: QuickJS treats `'NaN'` as an ordinary key on a
typed array, and its `DataView.byteLength` throws on a detached buffer where test262 expects 0.

**Addendum (a second review of 6b).** A parallel implementation of the same stage was compared against this one and
what it had that this did not was ported:
- Two parser errors: `await x ** y` is a SyntaxError like `-x ** y`, and `function await() {}` inside an async function
  is one too (a declaration's name is bound in the enclosing code).
- `corpus/async-more.js` (31 differential cases: ordering against `then`, thenables, `finally`, parameters, `this`
  and `arguments`, `super`, early errors; run natively and on wasm32 by the determinism check) and
  `tests/async_limits.rs` (a loop that never settles runs out of fuel, calls that never settle run out of memory,
  memory returns when calls finish, unreachable suspended calls are collected, a chain of 20,000 awaits, deep
  recursion ends in an error, repeat runs cost the same).

### Stage 6c: async generators, `for await` and the `Function` constructors

**What runs.** `async function*` declarations and expressions, `async *m() {}` in object literals and classes,
`yield`, `yield*` and `await` inside them, `for await (… of …)` over async iterables and (through an
`AsyncFromSyncIterator`) sync ones, `%AsyncIteratorPrototype%`, `%AsyncGeneratorFunction%` and its prototype, and real
`Function`, `AsyncFunction`, `GeneratorFunction` and `AsyncGeneratorFunction` constructors (`Function` was a no-op).

**How an async generator runs.** It is a stage-6a generator: the frame is saved as plain heap data. `GenState` gains
an optional `AgData` (the queue of waiting `next`, `throw` and `return` calls, whether the body is executing, whether a
`return(v)` is waiting for `v`). It stays on the object while the frame is taken out to run, so identity and the
memory accounting do not change. Each call returns a promise and queues a request (`AGREQ_BYTES`, returned when it is
served); `ag_drain` serves the queue front to back. The body stops either at an `await` (the ordinary `Yield` op, as in
an async function) or at a `yield` (`YieldAsync`, which sets `Vm::ag_yield`); the driver tells them apart by that flag.
An await registers a reaction on the awaited promise and leaves the generator marked executing, so calls that arrive
meanwhile only queue. A yield fulfills the front request with `{ value, done: false }` and the loop goes on to the
next request. `yield v` awaits `v` first, `return v` awaits `v`, and a `return` sent to a suspended generator awaits
the value before it runs the `finally` blocks, as the spec says.

**`for await`.** Compiled to a loop over `[iterator next]` with four ops: `GetAsyncIterator`, `AsyncIterCall`, the
await, and `AsyncIterStep`. Leaving the loop by `break`, `return` or an outer `continue` calls the iterator's `return`
and awaits it (`AsyncIterReturn`, `AsyncIterCloseCheck`); leaving by a throw does the same and drops every error
(`AsyncIterReturnQuiet`). An error from `next` or from the result does not close the iterator.

**`yield*`.** The spec's loop, compiled with `[iterator next received mode]` on the stack and four small ops
(`AsyncYsCall`, `AsyncYsStep`, `AsyncYsUnwrap`, `AsyncYsFinish`): each step is awaited, a `return` sent to the
generator is awaited before it is passed on, a missing `throw` closes the delegate and throws a TypeError, and a
missing `return` returns the awaited value.

**`Function` and friends.** The source text is built as the spec does and must parse as exactly one function expression,
so a parameter or body cannot close the function early and append code. It runs as a global script and is charged as
source and compiled code. Held back from stage 6b until now because `wellKnownIntrinsicObjects.js` builds
`async function* () {}` through `Function`. Not built: the `newTarget` prototype lookup for subclasses of these
constructors.

**Where it follows the specification and QuickJS does not** (pinned in `tests/async_gen.rs`, not in the differential
corpus): `return(v)` on a finished generator drains the requests queued behind it once `v` has settled (QuickJS never
settles them); an error thrown by `next` in `for await` does not close the iterator (QuickJS calls `return`); the text
of a dynamic function cannot close the function early (QuickJS accepts it); and `async await => 1` is a SyntaxError (its
parameter is a `BindingIdentifier[+Await]`; QuickJS accepts it; pinned in `tests/syntax.rs`); and an async-from-sync
iterator whose sync `next` throws is not closed by `for await` (`tests/async_gen.rs`).

**An independent check.** A second implementation of this stage (written without sight of this one) was run against this
one through the differential harness: 64 cases (`corpus/async-gen-more.js` and `corpus/async-for-await.js`, now part of
the corpus) agreed except for two bugs here, both fixed: `Generator.prototype.next` and its siblings accepted an
async generator object (they now throw a `TypeError`, as in QuickJS), and `for (let of x)` and `for (async of x)`
were accepted (SyntaxErrors in QuickJS and the spec; an escaped `\u0061sync` is an identifier and stays valid, and
`for await (async of x)` has no `async of` rule). Pinned in `tests/syntax.rs`.

**Verification.** `corpus/async-gen.js` has 53 cases and `corpus/function-ctor.js` 14, all agreeing with QuickJS and run
natively and on wasm32 by the determinism check. `tests/async_gen.rs` has 10 tests: a loop that never ends runs out of
fuel, requests that pile up run out of memory, memory returns when requests are served, unreachable suspended
generators with waiting requests are collected, 10,000 yields through `for await`, nested delegation, and repeatable
cost. test262: `language/statements/async-generator` 98%, `expressions/async-generator` 98%, `statements/for-await-of`
99.9%, `built-ins/AsyncGeneratorPrototype`, `AsyncFromSyncIteratorPrototype`, `AsyncGeneratorFunction`, `AsyncFunction`
and `GeneratorFunction` 100%.

**Not built / left.** Private names (the class-element fixtures are mostly waiting on them), a `yield` inside an array
destructuring pattern does not close the pattern's iterator when the generator is told to return (the same failure
exists for sync generators), `Array.fromAsync`, and top-level `await`.

### Stage 6a: `Promise`, the job queue and `AggregateError`

`Class::Promise` holds the state, the result and the reactions waiting on it. The functions a promise hands out (the
resolving functions, the `finally` thunks, the element functions of `all`, `allSettled` and `any`) are bound
functions over a native and a small `Env` record, so they need no class of their own and are traced like any
object. When a caller only settles the promise itself (`then`, `Promise.resolve`, `reject`) and the constructor is the
intrinsic `Promise`, no functions are made at all and the promise is settled directly; that halved the memory and a
quarter of the fuel of `Promise.resolve(i).then(f)`.

**The queue** is a deque of jobs. Queuing one is charged to the memory budget and returned when it runs; running one
costs fuel, so a chain that never ends stops on the budget, not on a cap. The host drains it after a script
(`Vm::run_jobs`, called by `run_source`); the script's value is read before the jobs run, as QuickJS does, and a job
that throws changes nothing. `Vm::run_steps` runs several sources on one machine, each followed by its jobs.

**Built:** the constructor (subclassable, `Reflect.construct`), `then`, `catch`, `finally`, `resolve`, `reject`, `all`,
`allSettled`, `any`, `race`, `withResolvers`, `try`, `Symbol.species`, and `AggregateError` (with `errors` and `cause`).
Not built: `Promise.allKeyed` and `allSettledKeyed` (a proposal at the pinned revision; QuickJS lacks them too).

**Verification.** `corpus/promises.js` has 39 cases against QuickJS, all agreeing; a case that needs the jobs to have run
is split at a line `//@@` into steps run one after another in one session (`tools/diff.mjs`, the probe and `jsr` all
honour it). `tests/promises.rs` has 9 tests: a runaway chain and a runaway fan-out end in a trap, bytes for reactions
and jobs come back, pending reactions survive collection, 20,000 chained `then`s use no native stack, and the same
program costs the same every time. The test262 runner now judges async tests: `print` collects into a string and the
test passes when it reported `Test262:AsyncTestComplete` after the jobs; `tools/t262-qjs.mjs` judges QuickJS the same
way. `built-ins/Promise`: 86.32% of eligible tests on the engine (QuickJS 87.55%); what is left is the keyed family,
tests that need `eval`, and one that needs `Proxy`. Determinism now also covers the date, typed-array, reflect,
arguments, inline-cache and array-fastpath corpora (1,632 programs, native and wasm32 identical). Full differential:
9,812 cases (9,807 agree, 5 unsupported, 0 mismatch); test262 **59.58%** of eligible, 661 gained, 0 lost.

### Stage 6d: regular expressions

**The matcher** (`src/regexp/`, no `unsafe`, no dependency) is a backtracking matcher over a compiled program, written for
this engine's budget instead of ported from `libregexp`. `parse.rs` reads ES2023 patterns with Annex B in non-unicode mode
(legacy octal escapes, `\8`, literal `{`, `]` and `}`, `\c`, an identity `\k` without named groups, a quantified
lookahead) and the strict grammar under `u`; `compile.rs` lowers the tree to instructions; `exec.rs` runs them.
- **No recursion.** The matcher keeps an explicit backtrack stack (`Branch`, `Cap`, `Reg`, `Look` entries), so nesting
  depth and input length cost memory, not native stack. A 200,000-character input and 5,000-deep groups (refused by
  the parser's nesting limit of 300) are both safe. The parser's own recursion is bounded by that limit.
- **Counted loops are not expanded.** `(?:ab){1000}` is a counter and a mark register, not a thousand copies, so a
  pattern's program size does not depend on its repeat counts. `x*` and `x?` use a split plus a progress check, which
  gives the specification's empty-iteration rule, and every iteration clears the captures it contains.
- **Resource accounting is exact.** Every 128 instructions cost 128 fuel, and work that one instruction does over many
  units is charged for it: a backreference costs a step per four units it compares, a capture reset a step per four
  slots, and each start position a step per sixteen capture slots (found in review: before this, a pattern with a
  backreference ran about 240 times longer per unit of fuel than one without). Each run costs a step per sixteen counters of the
  pattern, which it sets to zero (588 ns for each fuel before), and the end of a lookahead one per sixteen entries it looks through, since
  lookaheads around each other meet the same ones again. What an instruction took is charged in full at the next one: with
  100,000 groups a run went on to 1.9 billion fuel under a limit of 20 million. The backtrack stack is charged to the memory
  budget in 16 KiB chunks and released when the match ends, and so are the capture slots and counters from 16 KiB on, and from 400 groups on
  what `exec` holds until its array is made (40 bytes a group); a compiled program charges `Program::mem_bytes()` (fixed
  constants, never `size_of`) to the heap and gives it back when the `RegExp` is collected. `(a+)+$` on a failing input
  therefore ends in `OutOfFuel` with the same fuel on every target, where QuickJS runs it to completion.
- **Lookbehind** is compiled backwards, so captures inside it are filled right to left and a backreference sees them in
  the order the specification gives. Case-insensitive matching uses `canon_unit` (the upper-case rule) without `u` and a
  simple case fold with `u`, plus an equivalence table for the letters a single upper/lower step cannot reach.

**The object** (`src/vm/regexp.rs`): the constructor (callable and constructable, `Symbol.species`, `IsRegExp`, copying a
regexp or a regexp-like), `exec`, `test`, `toString`, `compile`, every flag getter and `flags`, `source` with the
specification's `EscapeRegExpPattern`, and the five symbol methods (`@@match`, `@@matchAll`, `@@replace`, `@@search`,
`@@split`) written to the specification, including `lastIndex` coercion and writes, a user-defined `exec`,
`$` replacement patterns, named groups and `d` indices, and the `RegExp String Iterator`. When `exec` is the intrinsic
the symbol methods take a direct path that is observably identical. `String.prototype.match`, `matchAll` and `search`
with a non-regexp argument now build a `RegExp` and call its symbol method, as the specification says. A literal is
compiled once, when its script is compiled: the compiler keeps the program in `Code.regexps` and `Op::RegExp(site, src)`
(a cold op) points at it, so each evaluation only builds a new object and its `source` string and never parses or
compiles. The programs are counted against the memory limit when the script loads (`CODE_BASE_BYTES` went from 160 to
192 because `Code` grew by one `Vec`; the guard test checks the constant, and the fuel golden and bench baselines were
regenerated for it). Measured over 100,000 evaluations of one literal in a loop: 390 ms and 10.47M fuel before, 198 ms
and 9.67M fuel after, against 128 ms and 8.37M fuel for a hoisted `RegExp` object. The remaining gap is the object and
source string each evaluation allocates, as the specification requires.

**Checked against QuickJS** (`corpus/regexp.js`, 133 cases, 131 agree, including 14 that force collections inside user callbacks; the other two are the catastrophic pattern above and
the `\p{Lu}` that is `Unsupported`). `tools/casefold.mjs` builds, for every character that has a case mapping, the set of
characters its `/i` and `/iu` expressions match, in both engines, and compares the sets: **0 real differences**. It found
two bugs the corpus did not: the dotless `ı` was merged with `I` and `i` (its upper case is `I`, but it has no simple
fold), and about 40 Greek and ligature letters whose full upper case is several characters were missing from their
fold classes. Native and wasm32 agree on all 2,067 corpus programs; `tests/regexp.rs` (19) covers the matcher and
`tests/regexp_vm.rs` (6) the object-level limits.

**Differences from QuickJS, on purpose:**
- `source` escapes U+2028, U+2029 and a line feed (` `, `\n`), as test262 requires. QuickJS leaves them raw.
- A catastrophic pattern ends in `OutOfFuel` instead of finishing, and a `flags` override that makes `match` loop for
  ever ends in a resource limit (QuickJS: `InternalError`).
- **Unicode data is pinned** (see "Pinned Unicode tables" below): it no longer comes from the Rust toolchain, so a
  toolchain upgrade cannot change results.

Built after the first merge: the legacy statics (`RegExp.$1`, `lastMatch`; see "Annex B in test262"), the ES2025 modifiers `(?i:...)`, `(?-m:...)`, `(?s-i:...)`, duplicate named groups in different
alternatives, and `RegExp.escape` (see "Modifiers, duplicate names and `escape`" below), then every `\p{...}`
property (see "Pinned Unicode tables") and the `v` flag (see "The `v` flag"). Of the `built-ins/RegExp` tests that
fail, 1 needs a host `print`; the 19 that are `Unsupported` are not about regular expressions (BigInt, direct
`eval`, tagged templates).

**Verification.** `cargo test` (30 test binaries), clippy `-D warnings`, fmt and the spike build pass. The full
differential is 2,197 cases: 2,186 agree, 10 are `Unsupported`, 1 is stopped by a limit, **0 mismatch**. Native and wasm32
agree on 2,067 programs. The instruction count against QuickJS is unchanged at 1.82x and the 1% gate passes (the new op
is a cold one). test262: **29,779 pass (75.04% of eligible, was 70.99%)**, 1,605 gained, **0 lost**; the parse-only
ratchet shows 0 lost. The realm grew by one constructor and two prototypes, so every program costs about 285 more
fuel and about 10 KB more peak memory: the fuel golden and the bench baselines were regenerated on purpose.
`tests/promises.rs` raised its memory budget from 2.0 MB to 2.5 MB for the same reason (the collector lets the heap grow
to twice its live size, so the peak moves in steps; a real leak would need about 3.4 MB).

**Modifiers, duplicate names and `escape`.**

- **Modifiers.** The parser tracks the `i`, `m` and `s` in force and resolves a group's flags against the ones outside it
  (`Node::Modify`); the compiler carries them down, and the matcher no longer reads a pattern-wide `/i` or `/m`. Each
  instruction that depends on one now holds it (`Class`, `WordB` and `BackRef` hold `ic`; `Bol` and `Eol` hold `multi`;
  `Any` already held `dotall`), so a backtrack into or out of a modifier group needs no state to restore. `\w` under
  `/iu` follows the flag in force. A flag may not repeat, appear on both sides, or leave `(?-:` empty, as the
  specification says.
- **Duplicate names.** Two groups may share a name only when some disjunction around both puts them in different
  alternatives (`MightBothParticipate`). The parser keeps, for each named group, the open disjunctions and the
  alternative it is in. At most one of the groups takes part in a match, so `\k<name>` compiles to a run of
  back-references, one per group: the ones that did not take part match the empty string, and a loop clears the groups
  it contains on every iteration. The `groups` and `indices.groups` objects get one property per name, at the first
  group's place, holding the group that took part (or `undefined`).
- **`RegExp.escape`.** It follows `EncodeForRegExpEscape` exactly: syntax characters and `/` get a backslash, the five
  control escapes their letter, the other punctuators, white space and line terminators `\xHH` (or `\uHHHH` above
  U+FF), a lone surrogate `\uHHHH`, and a first character that is a digit or an ASCII letter `\xHH`. **QuickJS 0.18
  escapes more** (letters outside ASCII and each half of a surrogate pair); the specification and test262 do not, so
  this engine follows them. Two cases in `tests/regexp_vm.rs` pin it; the rest of `RegExp.escape` is compared with
  QuickJS in `corpus/regexp-modern.js` (75 cases, with the modifier and duplicate-name ones).
- **Numbers.** test262 **29,879 pass (75.29% of eligible)**, 100 gained, **0 lost**; the parse-only ratchet shows 0
  lost. The full differential is 2,268 cases with **0 mismatch**; native and wasm32 agree on 2,138 programs; the
  instruction count against QuickJS is unchanged at 1.82x. `RegExp.escape` adds one native function to the realm, so
  every program costs 9 more fuel and 252 more bytes of peak memory: the fuel golden and the bench baselines were
  regenerated on purpose.

## Pinned Unicode tables

The engine carries its own Unicode data instead of asking the Rust toolchain, so results depend only on this source
tree. `tools/gen-unicode.mjs` reads the UCD 17.0.0 files (UnicodeData, Scripts, ScriptExtensions, PropList,
DerivedCoreProperties, DerivedNormalizationProps, emoji-data, CaseFolding, SpecialCasing, PropertyAliases,
PropertyValueAliases), checks each file's version header, and writes `src/unicode/tables.rs` (varint-coded runs and
ranges, about 40 KB, with the version and the SHA-256 of every source recorded in the header). The output is
deterministic: running the generator twice gives identical bytes. `src/unicode/mod.rs` decodes lazily into
`OnceLock` caches (a pure function of constant data, so there is no fuel or memory to charge).

**What uses it**
- **`\p{...}` and `\P{...}` under `u`:** `General_Category` (and every value alias), `Script`, `Script_Extensions`, the
  50 binary properties ES allows, `Any`, `ASCII` and `Assigned`, with exact, case-sensitive names. An unknown name or
  value is a `SyntaxError` (it was `Unsupported`).
- **`/i` and `/iu`:** simple case folding and the reverse index for `/iu`, and `toUpperCase` for the non-`u` canonical
  form.
- **Identifiers:** the lexer's `ID_Start`, `ID_Continue` and `White_Space` (this replaces `char::is_alphabetic` and a
  hand-written list of marks, so U+2118 and the other `Other_ID_*` characters follow from the data), and the identifier
  rule for regexp group names.
- **`String.prototype.toUpperCase` / `toLowerCase`:** the unconditional `SpecialCasing` entries (`ß` → `SS`, `ŉ`,
  `ǰ`, the ligatures and so on) plus the simple mappings, and the Final_Sigma rule (a `Σ` after a cased letter and not
  before one, skipping case-ignorable characters, lower-cases to `ς`). ASCII strings keep a fast path. The
  language-sensitive `SpecialCasing` entries are not used: ES uses the locale-independent forms.

**Verified**
- **Exhaustively against test262's own generated data:** all 592 `built-ins/RegExp/property-escapes` tests pass (the 21 that use the `v` flag's string
  properties pass too, since the `v` flag is built), for every property, script, script extension
  and category. Those files build a 1.1-million-code-point string in JavaScript, which needs far more than the
  runner's default 20 million fuel, so `t262` gives tests under `property-escapes/generated/` 4 billion
  (`PROPERTY_ESCAPE_FUEL`); the baseline header records it. They still fail on a wrong answer.
- **Against QuickJS:** `tools/casefold.mjs` is now strict (the Unicode-17 allowance is gone): `/i` 2,313 characters
  and `/iu` 2,994, **0 differences**. A program that upper- and lower-cases every code point and compares the
  results agrees, and `corpus/unicode-props.js` (28 cases: categories, scripts, binary properties, emoji, `/iu`,
  astral characters, 28 invalid property names, group-name identifiers, special casing, Final_Sigma, lone surrogates)
  agrees on all 28.
- **A bug the generator had:** `SpecialCasing.txt` is not sorted by code point, and `full_upper`/`full_lower` binary
  search it. U+1F82 then returned its simple mapping and about 20 characters showed false `/i` equivalents. The
  generator now sorts both lists, and a unit test checks they stay sorted.

**Numbers.** test262 **30,467 pass (76.77% of eligible)**, 588 gained, **0 lost**; the parse-only ratchet is 34,150
(+30), 0 lost; `built-ins/RegExp` is 1,669 passing, 1 failing, 201 unsupported. The full differential is 2,314 cases
with **0 mismatch**; native and wasm32 agree on 2,184 programs; the instruction count against QuickJS is unchanged
at 1.82x (an ASCII fast path in `toUpperCase`/`toLowerCase` keeps `text-processing` where it was; without it that
workload cost 8% more). The wasm32 module grows by 56 KB (1,619,784 to 1,676,217 bytes raw, 505,634 to 527,800
gzipped), 1.27x the raw size of the QuickJS module, inside the 1.5x bar. The fuel and memory baselines did not move.

**Differences from QuickJS, on purpose:** none new. QuickJS 0.18 ships Unicode 16 and this engine Unicode 17, but the
two agree on every case mapping and fold; they differ only in properties of characters assigned in 17.

## The `v` flag

`/.../v` (`unicodeSets`) is built: nested classes, the `&&` and `--` operators, `\q{abc|d}` string alternatives, the
properties of strings (`\p{RGI_Emoji}`, `Basic_Emoji`, `Emoji_Keycap_Sequence`, `RGI_Emoji_Flag_Sequence`,
`RGI_Emoji_Modifier_Sequence`, `RGI_Emoji_Tag_Sequence`, `RGI_Emoji_ZWJ_Sequence`), and the stricter syntax (the
syntax characters `( ) [ ] { } / - \ |` and the doubled punctuators `&& !! ## $$ %% ** ++ ,, .. :: ;; << == >> ?? @@ ^^
`` ~~` must be escaped).

**Design**
- **Sets of strings.** A class is parsed to a `VSet`: a set of code points, the other strings (any length but one, the
  empty string too), and the static `MayContainStrings` bit. Union, intersection and subtraction work on both parts.
  A negated class, and `\P{...}` of a property of strings, are `SyntaxError`s when they may contain strings. As in the
  specification, `MayContainStrings` is a property of the text: `[\q{ab}&&\q{cd}]` is empty but may contain strings,
  an intersection may only if both operands may, and a subtraction if its first operand may.
- **Ignore case** (`iv`): the sets are case-folded (`MaybeSimpleCaseFolding`) when they are built and complements are taken
  among the characters folding leaves alone (`CharacterComplement`), so `\P{Lu}` and `[^\p{Lu}]` match no letter under
  `iv`, where they match under `iu`. Strings are folded code point by code point. The matcher is unchanged: it asks
  whether any case equivalent of the input is in the set.
- **Matching strings.** A class that holds strings compiles to a trie (`Node::Strings`): the strings share their prefixes
  and the characters that end a string at the same place collapse into one class. A string is tried before its prefixes
  and the single code points last, which is the specification's longest-first order (two strings that diverge cannot
  both match at one position). In a lookbehind the trie is built over the reversed strings and emitted backward, so
  each string is matched from its last character. Strings longer than 32 code points stay outside the trie, so a huge
  `\q{...}` does not recurse as deep as it is long.
- **Data.** The properties of strings come from `emoji-sequences.txt` and `emoji-zwj-sequences.txt` of Emoji 17.0 (the
  generator checks their version and records their hashes): 3,953 sequences, stored as indices into a dictionary of the
  1,451 code points they use (about 24 KB). `RGI_Emoji` is the union of the six lists.
- Nesting is bounded like groups (300 deep).

**Checked against QuickJS** (`corpus/regexp-v.js`, 45 cases; `corpus/regexp-v-random.js`, 150 generated cases; the
generator is `tools/fuzz-regexp-v.mjs`, and seeds 1, 2, 3 and 9 (1,550 cases in all) agree): every case agrees. test262:
all of `built-ins/RegExp/unicodeSets` (118 tests), the 21 string-property tests, and the `CharacterClassEscapes` tests
that run the `v` variant pass; `built-ins/RegExp` is 1,851 passing, 1 failing (a host `print`), 19 unsupported (none
about regular expressions).

**Differences from QuickJS, on purpose** (unit tests in `tests/regexp.rs` pin each one):
- A negated class whose operand text may contain strings is a `SyntaxError` even when the result is empty
  (`[^\q{ab}--\q{ab}]`, `[^\q{ab}&&\q{cd}]`); QuickJS 0.18 looks at the result and accepts them.
- A class of strings inside a lookbehind works; QuickJS 0.18 throws a `TypeError`.
- Outside a class the `v` flag changes nothing: `a-b`, `a--b` and `a&&b` are valid, as in `u` mode. QuickJS 0.18 throws
  a `SyntaxError` for them (a bug).

**Cost.** `\p{RGI_Emoji}` compiles to about 0.85 MB of program (the trie of 3,953 sequences), counted against the memory
limit. Matching it no longer tries each first character in turn: see "Runs and dispatch" below.

**Test runner.** The generated `CharacterClassEscapes` tests build the same 1.1-million-character string as the
property-escape ones and match a greedy `+` over it. `t262` gives them the property-escape fuel and 256 MB of memory (the
baseline header says so); they still fail on a wrong answer. The memory those tests needed (about 112 MB, with or without
the `v` flag) came from one backtrack entry or two per character; a run now keeps one in all (below), and the allowance is
kept so the baseline stays comparable.

**Numbers.** test262 **30,654 pass (77.24% of eligible)**, 187 gained, **0 lost**; the parse-only ratchet is unchanged at
34,150. The full differential is 2,366 cases with **0 mismatch** (plus 400 more random cases from another seed); native and
wasm32 agree on 2,236 programs; the instruction count against QuickJS is unchanged at 1.82x. The wasm32 module grows by
80 KB (1,676,217 to 1,756,367 bytes raw, 527,800 to 555,156 gzipped), 1.33x the raw size of the QuickJS module, inside
the 1.5x bar. The fuel and memory baselines did not move.

## Runs and dispatch (matcher)

Two changes to the matcher, with no change to what any pattern matches.

**Runs.** A loop whose body is one character-matching instruction (`a*`, `[a-c]+?`, `.{2,4}`, `\p{L}*`), forward only, is one
instruction pair: `Run { min, max, greedy }` followed by the character instruction it repeats. A greedy run reads as many
characters as it can (up to `max`) in a loop, remembers where the `min`-th ended, and leaves **one** backtrack entry
`Bt::Run { pc, lo, pos }` for the whole run. Failing later gives one character back at a time: the entry steps back over one
character (a surrogate pair in unicode mode, a lone half otherwise) and stays until it reaches `lo`. A lazy run takes `min`
characters and leaves `Bt::Lazy { at, pos, count }`, which on failure takes one more character, if the run may be longer and
one fits. Before, each iteration of a greedy loop kept two entries (the choice and the progress mark), so a loop over a
million characters held 2 million; now it holds 1. Reading back from the end of a run finds the same characters the run took
going forward, except where a surrogate pair straddles `lo`, so the run is never shortened past `lo`. A loop with captures,
a loop in a lookbehind, and a loop over a group take the general path as before.

*Fuel.* A run is charged one step per character it reads and one per character it gives back, and the catch-up is charged
at once, so a long run cannot pass the fuel limit. The old loop cost about five steps per character, so a program that runs
loops over long strings costs less fuel; that is the only observable change besides memory.

**Dispatch.** A class of strings whose trie node has eight children or more, going forward, compiles to
`Switch { table, fallback, ic }`: it reads the next character, looks it up in a sorted table (by the character, or by its
canonical form when ignoring case), pushes a backtrack entry to `fallback`, and jumps to the one child that starts with it. No
entry in the table goes straight to `fallback`. `fallback` holds what comes after the longer strings in the specification's
order: the class of the strings that end here, then the empty string. If two children share a key after canonicalization, the
node stays a plain alternation. Backward (lookbehind) the character to look at is the last one of the string, so those
classes keep the alternation.

**Numbers** (`corpus/regexp-v-dispatch.js`, `tools/fuzz-regexp-loops.mjs`, tests `a_loop_over_one_character_keeps_one_backtrack_entry`
and following):
- `^[a-z]+!$`, `^.*z$`, `^[a-z]*?z$`, `a+?b{2}` and `(?:a|b)+$` over a 1,040,000-character string: peak memory
  52.3 MB to 3.4 MB, fuel 32.9M to 19.1M.
- `/\p{RGI_Emoji}/gv` over 20,000 characters with 1,600 emoji: fuel 3.42M to 78 thousand.
- The differential gained 150 random loop cases and 44 dispatch cases, and 2,700 more random loop cases from other seeds
  agree with QuickJS (0 mismatch).

**A match that starts in the middle of a pair.** In unicode mode (`u` or `v`) a position between the two halves of a
surrogate pair is the pair: a search that starts there (a sticky or global `lastIndex` of 1 in `'\u{1F600}x'`) starts at the
pair, so `/./uy` at `lastIndex` 1 matches the whole pair at index 0 and `/\ude00/uy` does not match. QuickJS, V8 and
SpiderMonkey all do this. The specification's text starts the matcher at the pair but then reports `lastIndex` as the
match's start and a substring from the middle of the pair, which for an empty match would be a substring that ends before it
starts, so the engines agree on the sensible reading and so does this one. Before this change the engine started at the lone
low surrogate (`corpus/regexp-sticky-pair.js`, 295 cases, and the `uy`/`vy` flags of `tools/fuzz-regexp-loops.mjs`, agree
with QuickJS; the unit test is `a_match_that_starts_in_the_middle_of_a_pair_starts_at_the_pair`). test262 does not pin it.

## `BigInt`

**Representation.** `Value::BigInt(Handle<Big>)`: a sign and a little-endian `Vec<u32>` magnitude in its own arena
(`bigs`), collected with the rest of the heap and charged by size (40 bytes, and `16 + 4 * limbs`, at least 32, beside it). `src/bigint.rs` is the
arithmetic and has no knowledge of the VM: add, subtract, schoolbook multiply, Knuth algorithm D division (truncating),
power by squaring, shifts (floor for right shifts of negatives), the bitwise operators in two's complement, exact
comparison with a Number (no rounding of either side), `asIntN`/`asUintN`, radix 2 to 36 both ways, and correctly rounded
conversion to a double (round half to even). Zero is never negative. `MAX_BITS` is `1 << 20`.

**Where it plugs in.** The Number paths of the hot loop are unchanged; every other operand pair takes an out-of-line slow
path (`slow_add`, `slow_numeric`, `slow_relational`, `slow_loose_eq`, `numeric_neg`/`not`/`step`) that converts with
`ToNumeric`, then computes on two BigInts or throws the `TypeError` for a mix. A literal is `Op::RegExp(site, BIGINT_SITE)`
with the text in `code.strs`, parsed when it runs, so no opcode and no `Code` field were added.

**Fuel and memory.** Each operation is charged for the limb operations it does (`1 + ops / 4`, with the usual
`n * m` and `n * (n - m)` counts for multiplication and division, and a per-limb cost for text conversion), and the
result is charged by size before it is built. Anything longer than `MAX_BITS` is a `RangeError`, so a script cannot ask
for `2n ** 100000000n`; below that, `3n ** 600000n` runs out of fuel, not memory.

*Printing.* A radix that is a power of two (`toString(2)`, `16`, `32`) reads the bits and is one pass. Any other radix,
decimal included, divides the whole number once per chunk of nine digits, which is quadratic, and it is charged as such
(about 9 ns per unit of fuel, like ordinary code; an earlier count was three times too low). So the largest value, a
million bits, prints in hex for 52 thousand fuel and in decimal for 358 million, over the default budget of 200 million.

*As the result of a script.* A BigInt as the completion value of a script is a `TypeError`, as in QuickJS's rendering: the
result is reported as JSON and JSON has no BigInt. Return `String(x)` or a hex string instead.

**Differences from QuickJS** (the differential run compares ok/err classes; the corpus keeps clear of these):
- QuickJS refuses results at the very edge of its limit (`a * 1n`, `a / a` and `-1n` near `2 ** 20` bits, and
  `1n << 1048576n`) because it needs an extra limb there. This engine allows any result of up to `MAX_BITS` bits.
- QuickJS compares a BigInt with a *negative* Number wrongly: `-5n < -3.5` is `false` and `-5n < -4294967296` is `true`.
  The engine's answers are exact, and `tests/bigint.rs` pins them. `tools/fuzz-bigint.mjs` skips that comparison for a
  negative operand.
- A BigInt literal too large for the limit is a `SyntaxError` here (a compile error can only be that or `Unsupported`) and a
  `RangeError` in QuickJS.
- `BigInt.prototype.toLocaleString` exists (the specification has it; QuickJS 0.18 does not).

**A bug in the operators on `main`, fixed on the way.** The slow path of a binary operator popped the right operand and
then converted the left one, and `valueOf` on the left could start a collection that freed the right one
(`stale object handle` panic). The operands now stay on the stack (a root) while user code runs, for `+ - * / % **`, the
shifts and bitwise operators, the relational and equality operators, `in` and `instanceof`.

**Numbers.**
- `corpus/bigint.js` (95 hand-written cases) and `corpus/bigint-random.js` (250 random cases of 30 expressions each; seeds 2
  and 3 give 500 more) agree with QuickJS, 0 mismatch. The whole differential is 3,350 cases, 0 mismatch.
- test262: 30,953 passing (77.99% of eligible), 299 more than before and 0 lost; `built-ins/BigInt` is 76 of 77. The
  parse-only ratchet is unchanged.
- Native and wasm32 agree on 3,220 programs.
- Instructions against QuickJS: geometric mean 1.82x, as before. Putting the BigInt slow paths in the hot loop first cost
  1.1% to 3.4% on nine workloads; moving each out of line, and keeping strict (in)equality off the rooted path, brought it
  back to no regression.
- The realm grew, so every program costs about 77 more accounted bytes of peak memory and a few more fuel; the fuel golden
  and both bench baselines were regenerated on purpose.

**Not built yet:** the typed arrays of BigInts (see "`BigInt64Array`, `BigUint64Array` and the `DataView` BigInt
accessors").

**Next:** `BigInt64Array` and `BigUint64Array`, then `Proxy`.

## Private names and `static {}` blocks

**Private names.** `#x` fields, methods, getters and setters, instance and static, `o.#x` in every place a member
expression can be an assignment target (assignment, compound and logical assignment, `++`/`--`, destructuring and `for`
heads), calls `o.#m()` that keep `this`, and `#x in o`.
- **Representation.** A private name is a symbol atom with a `private` flag. The atom table skips it when an object lists its
  keys, so it never reaches `Object.keys`, `getOwnPropertyNames`, `getOwnPropertySymbols`, `Reflect.ownKeys`, `for-in`, spread,
  `Object.assign`, `JSON.stringify` or `freeze`; a script has no way to name one. A private member is stored as an own slot
  under that atom: a field is writable, a method is not, an accessor is an accessor pair. Reads and writes look at the object
  itself only (never the prototype chain) and throw a `TypeError` when the member is missing.
- **Names are per class evaluation.** Each `#x` a class declares is a hidden variable of the class scope (named `#x`, which
  no identifier can be) that holds a fresh private name made when the class is evaluated. Closures capture it like any other
  variable, so a nested class sees the outer names and can shadow them, and two evaluations of one class do not share names.
- **Syntax.** `o.#x` is `Index(o, PrivKey(#x))`, so every member-expression form reused the computed-access code with a
  different op; only `PrivGet`, `PrivSet`, `PrivIn`, `PrivDef` and `NewPrivate` are new, all out of line. Early errors: an
  undeclared name (checked when the class body ends, so a use before the declaration is fine, and a use inside a nested class
  falls through to the enclosing one), a duplicate (except one getter and one setter of the same staticness), `#constructor`,
  `delete o.#x` (also parenthesised), `super.#x`, a private name outside any class (also in `Function(...)` bodies), and
  `#x in` only where a relational `in` may stand (`1 + #x in o`, `#x in #y in o` and a `for` head are errors).
- **Installation order.** Private methods and accessors are installed first on each instance (or on the class, if static), then
  the fields in source order, as in the specification. Installing a name twice, or on a non-extensible object, is a
  `TypeError` (`PrivateFieldAdd`; QuickJS 0.18 agrees, and this is what the current test262 expects).
- **Names of functions.** A private method is named `#m`, a getter `get #m`, a setter `set #m`; an anonymous function or class
  stored in a private field is named after the field.

**`static { }` blocks.** Each block is parsed as an arrow function called at once in order with the static fields, so it has its
own `var` scope and `this` is the class. `new.target` is `undefined` in it (also in arrows inside it), `arguments`, `return`,
`yield` and `super()` are early errors, and `await` is reserved there (but an arrow body inside the block is parsed without
it, as the specification says; QuickJS reports a `ReferenceError` for `await` there instead).

**Numbers.**
- `corpus/classes-private.js` (143 cases) and `corpus/static-blocks.js` (31 cases) agree with QuickJS, 0 mismatch. The whole
  differential is 3,526 cases, 0 mismatch (9 unsupported: direct `eval` and two self-reading default parameters).
- test262: 35,075 passing (88.38% of eligible), 4,122 more than before and 0 lost; parse-only is 38,375, 4,225 more and 0 lost.
  The 94 `class/elements` tests that still fail are almost all indirect `eval`, `Proxy` and `__lookupGetter__`.
- Native and wasm32 agree on 3,396 programs.
- The instruction count against QuickJS is unchanged (geometric mean 1.82x) and the fuel and peak-memory baselines match: the
  realm did not grow.

**Not built:** private names in an object literal are not a feature of the language; `accessor` fields, and decorators, are not
part of this stage.

**Next:** `BigInt64Array` and `BigUint64Array`, then `Proxy` and the `Iterator` helpers.

## `Proxy`

A proxy is a `Class::Proxy { target, handler, call, ctor }` object with no properties and no prototype of its own
(`vm/proxy.rs`). `target` and `handler` become `None` when `Proxy.revocable`'s `revoke` runs; `call` and `ctor` are decided by
the target when the proxy is made and kept after revocation, so `typeof` does not change. `Proxy.revocable` returns
`{ proxy, revoke }`, where `revoke` is a bound copy of one native (`realm.proxy_revoke`, a GC root) with `this` set to the proxy.

**All thirteen internal methods go through the traps, with the specification's invariant checks:** `[[GetPrototypeOf]]`,
`[[SetPrototypeOf]]`, `[[IsExtensible]]`, `[[PreventExtensions]]`, `[[GetOwnProperty]]`, `[[DefineOwnProperty]]`, `[[HasProperty]]`,
`[[Get]]`, `[[Set]]`, `[[Delete]]`, `[[OwnPropertyKeys]]`, `[[Call]]` and `[[Construct]]`. The routing:

- `get_obj`, `set_obj` and `has_property` walk the prototype chain, and a proxy anywhere on it takes over from there with the
  receiver kept. Their loops test for a proxy only where a lookup misses and is about to step to the next prototype, never on a
  hit. `own_prop` is compiled twice (`own_prop_impl::<PROXY>`): the proxy-aware one asks the trap, the ordinary one finds
  nothing on a proxy.
- `call_at` has no arm for proxies: they are the default arm's out-of-line `call_proxy`. An arm of its own made every call
  about 3 instructions slower (callbacks from `Array` methods go through `call_at`).
- `Object.keys`, `entries`, `values`, `assign`, spread, `for-in` and `JSON` ask `ownKeys` and then each key's descriptor
  (`proxy_enumerable_keys`), and `Array.isArray` and `Object.prototype.toString` see through a proxy. A revoked proxy is a
  `TypeError`. A proxy for an array is an array for `IsArray` only.
- Every trap call roots the target, the handler, the keys and each result it still has to read (`with_proxy`, `root_own`), because
  a trap may revoke its proxy, allocate until the collector runs, or both. Two tests in `tests/proxy.rs` fail if that rooting is
  removed, which I checked by removing it.
- A chain of proxies recurses natively, so it is cut off at `MAX_PROXY_DEPTH` (400 nested operations) with a `RangeError`.
  Without the cut, 80,000 nested proxies overflowed the native stack and a long enough chain trapped the wasm module
  (`memory access out of bounds`). QuickJS gives an `InternalError` at its own limit, which is higher than 400 (3,000 nested
  proxies reach it), so a chain between the two limits differs.

**Where the engine follows the specification and QuickJS does not:**

- `for-in` over a proxy asks `ownKeys`, then each descriptor, then `getPrototypeOf`. QuickJS asks the prototype first.
- A forwarded `Object.defineProperty(p, 'x', {value: 1, writable: true})` is accepted: after the trap the target property is
  non-configurable and writable, which does not contradict the request. QuickJS throws "inconsistent defineProperty".
- `Array.prototype.sort` deletes every index from the sorted count up to the length, as the specification says, instead of only
  the ones that `HasProperty` finds. `built-ins/Array/prototype/sort/delete-holes.js` runs its `Proxy` part only when `Proxy`
  exists, so it was the one test that went from pass to fail when this stage first ran; it passes again.
- `Function.prototype.toString` of a callable proxy is the native-function text without asking the proxy for a name.

**Results.** test262: 35,484 passing (89.41% of 39,686 eligible), 409 more than before, 0 lost; the parse-only ratchet is unchanged.
`built-ins/Proxy` is 263 of 311 (one test needs `eval`, nine need `with`, 38 need a second realm), `Reflect` 153 of 153. The new
corpus `corpus/proxy.js` has 81 cases and all agree with QuickJS (3,607 cases in all, 0 mismatches); the two cases where the engine
differs on purpose (`for-in` order and the forwarded `defineProperty`) are written to avoid the difference there and are pinned in
`tests/proxy.rs` instead. Native and wasm32 agree on 3,477 programs. `tests/proxy.rs` has 13 tests: those differences, the depth
cut, memory and fuel limits, a trap that revokes its own proxy, and two collector tests that were checked by mutation.

**Cost and baselines.** The realm grows by a constructor and two natives, so every program costs about 54 more fuel and the
programs that run out of memory stop a few allocations earlier: `fuel-exact.txt` and both bench baselines were regenerated. The
instruction gate (`bench/ir-baseline.json`) was refreshed. Against `main` at the start of this stage, I measured +0.5% on
`array-pipeline` and +0.6% on `binary-trees` (the other workloads only against the old baseline, in the pull request's table). The
refresh also absorbs the drift of the stages since the baseline was last recorded, which was at the async stage: `binary-trees`
was already at +0.95% on `main`. The `binary-trees` part is not code. With the realm one object larger the collector runs at
slightly different points of the program's allocation phases and does about 63,500 more mark operations over 42 collections, and
which pieces of `Proxy` are installed moves it up and down (installing `Proxy.revocable` without the revoke native made `collect`
cheaper than not installing `Proxy` at all). Two changes recovered real cost on the way: moving the proxy test in `get_obj`,
`set_obj` and `has_property` from the top of the loop to the miss path took `array-pipeline` from +1.89% to +1.19% over the old
baseline, and dropping the proxy arm in `call_at` took it to +0.9%. Placing `Class::Proxy` last in the enum, and boxing its
payload, made no measurable difference (boxing cost 1.2M instructions on `binary-trees` through `extra_size`, so it was reverted).

**Not built:** a proxy across realms (the test262 tests for it are skipped) and `with` (nine `Proxy` tests report it as
unsupported).

## CI coverage

Until now CI ran the unit tests, determinism (wasm32, wasm64, arm64), the fuel and memory baselines and the instruction gate.
The checks that need QuickJS or test262 ran only on a developer's machine, and three reviews in a row found crashes the CI
never exercised. They are two more jobs in `.github/workflows/engine.yml`, and `tools/check.sh` still runs the same things
locally:

- **`differential`** builds QuickJS into the shipped module (`scripts/build-wasm.sh`, clang from the runner image), builds the
  engine and the wasm32 probe, then runs `tools/diff.mjs --matrix` (the corpus and the operator matrix, about 11,700 programs)
  and `tools/casefold.mjs`. On a clean clone the whole job takes about two minutes. A mismatch fails it.
- **`test262`** checks out test262 at the revision recorded in the first line of both baselines (the job reads it from there and
  fails if the two baselines disagree), caches it by revision, and runs the two ratchets: no test that passed may stop passing,
  for the run and for the parse-only layer. A test that newly passes is reported, not failed; re-baseline on purpose with `--save`.

`tools/diff.mjs` used to exit 1 on any case where the engine stops on a resource limit, so `tools/check.sh` was red on the one
case that is meant to stop (catastrophic regexp backtracking, where QuickJS runs on). A case can now declare that with
`[expect: limit]` at the end of its name. An unmarked stop still fails, and so does a marked case that finishes, so the marker
cannot go stale.

## `BigInt64Array`, `BigUint64Array` and the `DataView` BigInt accessors

Two more element kinds, 9 and 10, eight bytes each. `KINDS`, `realm.typed_protos`, `realm.typed_ctors` and the
constructor table all have `N_KINDS` (11) entries; `is_big_kind(kind)` is the content type of an array.

**One raw element type.** Reading and writing an element no longer goes through `f64`. `Raw` is a Number, a signed
64-bit integer or an unsigned one, `decode_raw`/`encode_raw` move it to and from the bytes, and `ta_read`/`ta_write`
carry it. Copying, `set`, `fill`, `with`, `reverse`, `sort`, `toSorted`, `toReversed` and the typed-array constructor work on `Raw`, so
they are the same code for both content types and a BigInt is only made when script has to see one (`raw_value`).
Storing script values is `coerce_element(kind, v)`: `ToNumber` for the numeric kinds, `ToBigInt` then the low 64 bits for the
BigInt ones (a Number, a Symbol, `undefined` and `null` are `TypeError`s, a string parses, a bad string is a `SyntaxError`).
`ta_set_element` and every caller of it, which includes `[[Set]]`, `defineProperty` and `Reflect.set`, go through it.

**Content types.** A Number into a BigInt array, a BigInt into a numeric one, a typed array of the other content type as
the source of the constructor or of `set`, `from`/`of`/`map`/`filter`/`slice`/`subarray` through a species of the other content type, all are
`TypeError`s ("Cannot mix BigInt and other types"). The species check is in `species_create`.

**Searching and sorting.** `includes`, `indexOf` and `lastIndexOf` compare a BigInt element with a BigInt by value, and a Number
never matches a BigInt array (and the other way). `sort` with no comparator orders by value (signed or unsigned, not by text);
with one, the comparator gets the two BigInts and its result is `ToNumber`ed, so a BigInt result is a `TypeError`, as in
the specification.

**`DataView`.** `getBigInt64`, `getBigUint64` (length 1) and `setBigInt64`, `setBigUint64` (length 2), in the specified
order: the index (`ToIndex`), then `ToBigInt(value)`, then `ToBoolean(littleEndian)`, then the view is read again and the
range checked, so a value that throws is seen before an out-of-range index.

**GC.** Creating a value of ordinary size never collects. The elements that
`filter` keeps are fresh BigInts and wait in a list on the heap while later callbacks run. The comparator's two
arguments are rooted by the call. `the_values_filter_keeps_survive_the_collections_its_callback_starts` fails if they are not kept. The `toLocaleString` test
guards behaviour but passes either way, because the property lookup roots its receiver.

**Differences from QuickJS 0.18, kept on purpose.**
- A species constructor of the other content type is refused for `subarray` too (the specification checks it in
  `TypedArraySpeciesCreate`); QuickJS returns an array of the wrong content type. `tests/bigint_typed.rs` pins this.

**Verification.** `corpus/bigint-typed.js` (95 cases: construction, wrapping at both ends, every method, `DataView`,
resizable and detached buffers, coercion order, species) and `corpus/bigint-typed-random.js` (400 generated programs over
both types) agree with QuickJS. `tests/bigint_typed.rs` has 15 tests: wrapping, content types, species, searches, sorting,
the `DataView` order, four collection cases and the memory limit. Native and wasm32 agree on every program in both files.

**Still failing** in the typed-array directories (test262): the `Float16` tests (32 in `DataView`, none built), the immutable
`ArrayBuffer` proposal tests (which need `transferToImmutable`) and one that needs `$262.createRealm`.

**Not built:** `Float16Array`, `SharedArrayBuffer` and `Atomics` on BigInt arrays, immutable buffers.

## Iterator helpers

`Iterator` is a global constructor (`vm/iter_helpers.rs`): abstract (`new Iterator()` and `Iterator()` are a `TypeError`),
subclassable (`class X extends Iterator`, `Reflect.construct(Iterator, [], F)` takes `F.prototype`), with `Iterator.prototype` the
existing `%IteratorPrototype%`, so every built-in iterator and every generator already inherits the helpers. `constructor` and
`@@toStringTag` on `Iterator.prototype` are the specification's accessors whose setters write an own property of the receiver
(`SetterThatIgnoresPrototypeProperties`). `Iterator.from` runs `GetIteratorFlattenable` (strings accepted), returns an iterator that
already inherits from `Iterator.prototype`, and wraps any other in a `%WrapForValidIteratorPrototype%` object.

**The methods.** `map`, `filter`, `take`, `drop` and `flatMap` return an `%IteratorHelperPrototype%` object; `reduce`, `toArray`,
`forEach`, `some`, `every` and `find` consume at once. A helper is not a new object class: it is a `Class::Iter` of kind `HELPER`
(the wrapper is kind `WRAP`) whose `target` is a hidden state array holding the underlying iterator, its `next` (read once, never
checked until called), the callback, the counters and, for `flatMap`, the inner iterator and its `next`. The collector already
follows `Class::Iter.target`, so the state costs no new edge. A generator is a suspended closure in the specification; here each
`next` runs the loop body up to the next yield, and the state is one of start, yielded, running and done, so a helper that finds
itself running (its callback or its source calls back into it) throws a `TypeError`, as a running generator does.
`iter_state` now refuses kinds above `STRING`, so `%ArrayIteratorPrototype%.next` does not accept a helper or a wrapper.

**Closing, as the current specification has it.** An argument that fails validation (a callback that is not callable, a `take` or
`drop` limit that is `NaN`, negative, or finite and above 2^53 - 1, or a `valueOf` that throws) closes the underlying iterator
*before* `next` is read. A callback that throws closes it and the callback's error wins over a throwing `return`. `take` closes
when the count is reached, `some`, `every` and `find` close on the first decision, and `return()` on a helper closes the inner
iterator of a `flatMap` first and then the outer one. `drop` reads `done` of a dropped result but never its `value`.

**Rooting.** Every value that has to outlive a call into script is on the VM stack, in the state array (which hangs off the
receiver), or in `temp_roots` (`reduce`'s accumulator, `toArray`'s array, the cached `next` of the eager consumers). The
collector only runs inside script, so a value held in a Rust local between two user calls is safe and a value held across one is
not. `tests/iterator_helpers.rs` has 17 tests; removing the accumulator root, the array root, or the `next` and receiver roots of
`reduce` and the consumers makes tests fail (checked by mutation), and the source of those tests allocates enough in its own
`next` for the collector to run there.

**Where QuickJS differs.** QuickJS 0.18 has the helpers, and all 85 cases of `corpus/iterator-helpers.js` agree with it, including
the closing order, the running-helper re-entry, the weird setters and five programs that collect inside callbacks and sources.
Where the differential cannot reach (a source whose `next` allocates and removes itself), the specification and `tests/iterator_helpers.rs`
are the oracle.

**Results.** test262: 428 more tests pass than before and none is lost; the parse-only ratchet gains 412, none lost. The runner no longer skips the `iterator-helpers` feature, which is why the eligible count rose by 412.
`built-ins/Iterator` is 435 of 685: every test of the ES2025 helpers passes (`map`, `filter`, `take`, `drop`, `flatMap`, `reduce`,
`toArray`, `forEach`, `some`, `every`, `find`, `from`, the constructor and the accessors); the 7 skipped need a second realm. The 85
cases of `corpus/iterator-helpers.js` agree with QuickJS and with native and wasm32.

**Cost and baselines.** The realm grows by a constructor, two prototypes and about twenty natives, so every program costs about
210 more fuel and the peak memory moves by a few KB either way: `fuel-exact.txt`, both bench baselines and both test262 baselines
were regenerated.

**Not built, and the 243 `built-ins/Iterator` failures that remain are all of these (none is an ES2025 helper):** `Iterator.concat`
(37), `Iterator.zip` and `Iterator.zipKeyed` (77), `Iterator.prototype.includes` (40), `chunks` and `windows` (73), `join` (16). They
are later proposals, outside the stage. `Iterator.prototype[Symbol.dispose]` came with explicit resource management (see the section of that name).

## Optional chaining and tagged templates

**Optional chaining.** `a?.b`, `a?.[k]`, `a?.(args)`, `a?.#p`, `delete a?.b`, and a chain used as a callee that keeps its `this`
(`a?.b()`, `a.b?.()`, `(a?.b)?.()`).
- **Representation.** The parser wraps a whole chain in `OptChain` and marks each `?.` with an `OptBase` around the value that
  is tested. A parenthesized chain is a chain of its own, so `(a?.b).c` does not stop at the `?.`; the parser already drops
  parentheses around a plain member, which is why `(a.b)()` and `(a?.b)()` both keep `this`.
- **Compilation.** An `OptBase` compiles to the existing `JumpIfNotNullishKeep` followed by a jump to the chain's end label.
  A chain whose callee is a member or index tests the function with the receiver still on the stack, drops both and
  jumps; the end label leaves one `undefined` (two for a callee, `true` for `delete`). No instruction was added to the
  interpreter: a `?.` link costs one nullish test and one jump.
- **Early errors.** A chain is not an assignment, compound-assignment, update, `for-in/of` or destructuring target; it cannot be
  `new`'s callee (`new a?.b()`, `new a?.()`); a template cannot follow it (``a?.b`x` ``, ``a?.`x` ``); `super?.x` is a syntax
  error. `?.` followed by a digit stays a conditional (`a?.5:1`).
- **Depth.** Each `?.` adds two levels of nesting (an `OptBase` and the member it feeds), so a chain reaches the compiler's
  nesting limit at about half the length of a plain member chain (about 400 links work, 5,000 stop with the `TooDeep` trap).

**Tagged templates.** `` tag`a${x}b` `` for any call target (name, member, index, call result, parenthesized expression, another
tagged template), `String.raw`, and an invalid escape allowed in a tagged template (the cooked string is `undefined`; an
untagged template still rejects it).
- **The template object** is a frozen array of the cooked strings with a frozen, non-enumerable, non-writable `raw` array of
  the raw ones (line breaks normalized to `\n`, escapes as written). It is made on the first evaluation of a site and kept
  with the code of its text (`Unit::templates`) under the site's number: the same object every time the site runs, a different one for
  every site, even two with identical text.
- **Compilation.** The tag is pushed like a callee (so ``o.t`x` `` and ``o['t']`x` `` keep `this`), then the template object, then
  the substitutions, then `Call`. The site's cooked and raw strings are kept in the code's string table. The object is made by
  the out-of-line arm of `Op::RegExp` (a flag in its second operand picks it), so the op enum did not grow and the
  interpreter loop did not change.
- **Cost.** A site that never runs costs only its strings. One that runs a million times allocates its template once.

**Numbers.**
- `corpus/optional-chaining.js` (86 cases) and `corpus/tagged-templates.js` (74 cases) agree with QuickJS, 0 mismatch,
  including garbage collection inside a chain's arguments and getters, `yield` and `await` inside a chain, and `CR`/`CRLF`
  line endings in a template. The early errors, the one-object-per-site rule and the memory cost are tests in
  `tests/optional_chaining.rs`, since the corpus has no `eval`.
- test262: 99 more tests pass than before and none is lost; parse-only gains 103, none lost. In the `optional-chaining` and `tagged-template` directories 100 of the 105 tests pass; the other five need `eval`.
- No instruction was added, so this stage alone leaves the instruction count against QuickJS unchanged.

**A bug found by test262 and fixed:** `(a?.b)?.()` lost `this`, because the call compiler treated the parenthesized chain under
`?.(` as a plain value. `optional-call-preserves-this.js` found it; the corpus had `(a.b)?.()` but not the chained form.

**Differences from QuickJS.** None found in the 160 differential cases of the two corpora.

**Not built:** the remaining `optional-chaining` and `tagged-template` failures are direct or indirect `eval` (`eval?.()` and the
three template-cache tests that build their sites with `eval`).

## Three stages verified together

`BigInt64Array`/`BigUint64Array`, the `Iterator` helpers, and optional chaining with tagged templates were built in parallel
and each was checked alone; this is the run of the three together on `main` plus #27.

- test262: 36,783 passing (91.73% of the 40,098 eligible), 1,299 more than before (772 + 428 + 99) and none lost; parse-only
  38,890 (96.99%), 515 more (412 + 103) and none lost.
- The differential is 12,410 cases: 12,400 agree, 9 are `Unsupported`, 1 stops at a limit as marked, **0 mismatch**. Native and
  wasm32 agree on 4,230 corpus programs. `casefold.mjs` shows 0 differences. The instruction count against QuickJS is
  unchanged at 1.82x and the 1% gate passes with no refresh.
- The realm grew (two constructors, `Iterator` and its prototypes, the `DataView` accessors), so every program costs a few more
  fuel and its peak memory moves: the fuel golden and both bench baselines were regenerated on purpose.

## `WeakRef` and `FinalizationRegistry`

**What the specification leaves to the host, and why it matters here.** When a weak reference is cleared, and when a
cleanup callback runs, are up to the host's collector. A program can see both (`deref` answers `undefined`, a callback
fires), so on an engine whose point is that native, wasm32, wasm64 and arm64 give the same answers, fuel and memory, they
have to be a function of the program and nothing else. They are, for one reason: the collector only runs where the
interpreter checks `Heap::should_collect`, and that test reads the memory counter, which counts bytes in the fixed cost
model (never `size_of`, an address or a clock). The same program collects at the same instruction on every target, finds
the same objects unreachable, and so clears the same references and queues the same callbacks. Nothing in this stage needed
a new source of nondeterminism to be avoided; it needed the existing ones to stay out. `tools/determinism.mjs` now runs 19
programs (`corpus/determinism/weakref-gc.js`) in which the timing is the result, and requires native and wasm32 to agree on
the value, the fuel, the peak memory and the number of collections.

**The design.**

- **Weak edges in the collector** (`Heap::collect`). A `Class::WeakRef { target }` and a `Class::FinReg` are met while
  marking and put on two lists; their targets and tokens are not edges. After the marking and the ephemeron pass that
  `WeakMap` already had, `clear_dead_targets` runs: a weak reference whose object target is unmarked is set to `Empty`; in a
  registry, a cell whose target is unmarked gets `Empty` as its target (it is *due*) and a token that is unmarked gets
  `Empty` (it can no longer be unregistered). The held values and the callback are strong edges for as long as the registry
  is marked, so they are alive when the callback is called. A registry that was not reached is not looked at: if nothing
  refers to it, its callback is never called, which the specification allows. Marking order is fixed, so the order in which
  due registries are found is too.
- **`KeepDuringJob` and `ClearKeptObjects`** (`vm.kept`). Making a `WeakRef` over an object, and every `deref` that finds one,
  adds the object to a list that the collector treats as a root. `Vm::run_jobs` clears the list before the first job and after
  every one, so inside one script, one promise job or one cleanup job a target that was seen cannot vanish, and `deref` answers
  the same thing twice in a row; the next job may find it gone. The list is a set, each entry charged 32 bytes and given back.
- **Cleanup as jobs.** The collector never calls back. After `Vm::collect` the machine moves the registries that had a cell
  become due onto `cleanup_queue` (each at most once, through a `queued` flag), and `run_jobs` runs the next one when no promise
  job is waiting: promise jobs go first, then cleanups in queue order, and within a registry the due cells in the order they were
  registered. A queued registry is a root, so it and its callback live until its job has run. A callback that throws ends its job
  (there is no channel to report an error, as for a promise reaction's capability); the cells it did not reach go back on the
  queue, and the cell it was called for is already gone, so a callback that always throws still makes progress. A fuel or memory
  trap ends the run, as anywhere else.
- **Cost model.** A cell costs 48 bytes while it is in a registry and is given back when it is removed (by `unregister`, at the end of
  the cleanup job that called its callback, or with the registry); the keep-alive list is 32 bytes an entry; both are fixed constants (`FIN_CELL_BYTES`,
  `KEPT_BYTES`). `unregister` is a scan, charged one fuel per cell; each cleanup job costs 8 fuel, one per cell handed to the callback and one per
  cell its cursor passes, and a pass over the list at the end.

**Spec points that are easy to get wrong, and are pinned by tests.**

- `unregister(token)` removes every cell with that token, including cells whose target is already gone but whose callback has
  not run yet, and reports `true` for them. QuickJS drops the cell the moment its target dies and reports `false`; the
  specification says the cell stays until `CleanupFinalizationRegistry` has run it. `corpus/weakref.js` keeps its targets alive so
  the two agree, and the difference is written in its header.
- A held value that refers to its target keeps it alive as long as the registry is (`holdings` are strong), so its callback
  never runs.
- `register(target, held)` throws if `SameValue(target, held)`, for symbols as well as objects; the token may be `undefined`, an
  object or a non-registered symbol; a symbol in the global registry (`Symbol.for`) can be neither a target nor a token, and
  neither can a number, a string, a boolean, a BigInt, `null` or `undefined`.
- The constructors check their argument before reading `newTarget.prototype`, as the specification orders it.

**A deterministic subset, stated plainly.** A symbol target or token is *held*, never cleared, the same as a symbol key of a
`WeakMap` (the collector has no weak edge to an atom). The specification allows it, and a program cannot tell a held symbol
from one the collector has not got to. So a `WeakRef` over a symbol always dereferences, and a registry cell for a symbol
target never fires. Everything that can be answered the same way on every platform is answered; nothing here is
`Unsupported`, except for what follows.

**Not built.** `cleanupSome` (a stage 2 proposal; QuickJS and test262 at the pinned revision do not have it), a registry or
weak reference across realms (the test262 tests are skipped), and cleanup callbacks for symbols (above).

**Where this differs from QuickJS.** QuickJS counts references, so it finds a target dead the moment its last reference goes and
drops the cell then; this engine finds it in the first collection after that. A program that registers a target, drops it
and calls `unregister` straight away gets `false` from QuickJS and `true` here. A program that waits for a callback sees it
earlier in QuickJS (as soon as a job runs) and later here (after the program has allocated enough for a collection to run).
Neither is observable by a program that does not depend on garbage collection having happened, which is all the
specification promises. A loop that makes many `WeakRef`s over fresh objects keeps every one of those objects alive until the job ends
(`KeepDuringJob`), and that counts against the memory limit here, as the specification says; QuickJS frees them as it goes.

**`WeakMap` and `WeakSet`.** Checked while here: they already had ephemeron semantics and symbol keys outside the registry,
and the 24 `built-ins/WeakMap` tests that were failing were `getOrInsert` and `getOrInsertComputed`, which `Map` had and
`WeakMap` did not. They are in (the key is checked before the callback), with six cases in `corpus/collections.js` that agree
with QuickJS. `WeakMap` is 140 of 140 and `WeakSet` 84 of 84.

**Results.** test262: 104 more tests pass than before and none is lost; the parse-only ratchet is unchanged. `built-ins/WeakRef` is 28 of 28 and `FinalizationRegistry` 46 of 46 (the skipped ones are the cross-realm tests). The
pinned test262 revision has no test that needs a host `gc`, so none of them observes a collection; that is what
`tests/weakref.rs` is for. It has 20 tests: the kept-for-the-job rules, a cleanup running after and not inside the step that
found the target dead, an unreachable registry staying silent, `unregister` before and after the target dies, a dead token, a
held value that refers to its target, symbols, a throwing callback not stopping the others, a callback that allocates until
the collector runs while it holds its argument, cells charged to the budget and given back, a chain of cleanups that ends in
the fuel limit, promise jobs ordered before cleanups, and the receiver and arguments of a callback. I checked each rule by
removing it: not clearing dead targets fails 10 of them, never queueing the registries 9, never letting `ClearKeptObjects` run 1,
`deref` and `new WeakRef` not keeping 2, and `deref` alone not keeping 1 (a stale stack slot hid that one until the test compared
the answer at once). `corpus/weakref.js` has 53 cases against QuickJS (shape, descriptors, argument checks and their order,
subclassing, `Reflect.construct`, every kind of target and token), all agreeing, and the whole differential has 0 mismatches. Native and wasm32 agree on every program,
including the 19 whose result is the timing of a collection.

**Cost and baselines.** The realm grows by two constructors and five methods, so every program costs about 120 more fuel (117 to 126 on the
benchmark programs) and its peak memory moves by a few KB, either way, as the collections fall at slightly different points: `fuel-exact.txt`, both bench baselines (their `fuel` and `memPeak` fields only; the wall times were not
re-measured) and `test262-passing.tsv` were regenerated on purpose. The instruction gate is unchanged (`ir-baseline.json` still
passes; the geometric mean is 1.81× QuickJS).

**A cost the fuel did not see, found in review and fixed.** The first version took each due cell out of the list with `position` and
`Vec::remove`, which is quadratic: 80,000 dead cells took 4.5 s and 160,000 about 18 s, while the fuel (one unit per cell) looked
the same as for a linear walk. A script could have registered a few million cells inside the memory limit and held the machine for
minutes against a small fuel budget, which is what metering exists to prevent. The walk now keeps a cursor, marks each cell it
hands to the callback as spent (its held value is `Empty`, which a registration never has) instead of removing it, and drops the
spent cells in one pass when the job ends. The cursor is charged for the cells it passes. A callback can still `register` (which
appends) and `unregister` (which removes cells, so it bumps the registry's `epoch` and the walk starts over). That keeps the
specification's order, in which cells leave the list one at a time: a cell that `unregister` removes before its turn is not called.
`cleaning_a_big_registry_takes_time_in_proportion_to_its_size` compares 25,000 cells with 100,000 and fails when the ratio is that
of quadratic work (22.5 on the old loop, about 4 now); two more tests pin the `unregister` and `register` cases.

**Next:** the same collector hook is what a host `gc()` would need, if a harness wants one; `Array.fromAsync` and indirect `eval`.

## Recursion caps

Three recursion patterns used to nest on the native stack through `run_loop` and stop at the shared native-depth cap
(`MAX_NATIVE_DEPTH`, 120). The native stack is the scarce resource: the wasm shadow stack is 1 MiB by default, and a
nested level costs 2.4 KB to 3.9 KB of it. Measured with the cap lifted, the probe traps ("memory access out of
bounds") at these depths:

| pattern | wasm32 trap | wasm64 trap (Chromium) | QuickJS 0.18 limit |
|---|---:|---:|---:|
| `super()` chain, nested (before) | 285 | | 861 |
| async call chain, nested (before) | 430 | | 467 |
| generator `yield*` chain, nested (before) | 423 | | 454 |
| generator `yield*` chain, direct resume | 444 | 389 | 454 |
| generator `for-of` chain, direct resume | 269 | 265 | 908 |
| native callbacks (`[0].map(f)`), unchanged | 433 | 377 | 277 |

The cap is a counter (`native_depth`, `frames.len()`), never a stack address, so a program fails the same way on every
target. Raising the cap alone cannot reach QuickJS's depth, so the three patterns were handled differently.

**`super(...)` and async calls now cost no native stack.** They run on the interpreter's own frame stack, which is
bounded by `MAX_FRAMES` (1000): 998 levels for a `super()` chain and for every form of async recursion (`await f()`,
`return f()`, `return await f()`), on wasm32, wasm64 and native.

- `super(a, b)` compiles to `SuperPrep`, the arguments, `SuperNt(n)`, the existing `New` (or `NewSpread`), and
  `SuperBind`. `SuperPrep` pushes the parent (the active function's `[[Prototype]]`) twice. `SuperNt` checks that it
  is a constructor, after the arguments are evaluated as the specification orders, and sets `pending_nt` to the
  running frame's `new.target`. `New` then pushes an ordinary construct frame that takes `pending_nt` for its
  `new.target`, and `new_this_for` reads it for the object's prototype. `SuperBind` binds the result as `this` (a
  second `super()` is a `ReferenceError`). A built-in parent (`Array`, `Error`, `Promise`) makes its own object, and
  `SuperBind` gives it the new target's prototype. All three ops are out of line (`rare_op`).
- An async function called from script keeps running where it is, with its frame marked `FK_ASYNC`. Its hidden
  generator state object and its promise sit on `gen_stack` (promise below state, both roots). The first `await`
  saves the body (`gen_suspend`), hands the promise to the caller and goes on in the caller's frame; a throw before
  the first `await` rejects the promise. A call from a native (an entry frame) keeps the old nested path.
- **Why `AsyncDone` is a separate op.** The first version put the async check in `Op::Return`'s macro. That cost
  1.3% to 1.9% in instructions on `matmul`, `nbody`, `quicksort` and `sieve`, which never return from an async
  function: `run_loop` is one function and any added branch there moves its register allocation, whatever the branch
  does. Three shapes of the check inside the macro (a three-way split, an extra branch on the construct side, and
  the whole construct side moved into an out-of-line call) all cost the same +1.3%, and only an unchanged `Return`
  cost 0%. So the compiler emits `AsyncDone` before every
  `Return` of a plain async function (`emit_return`, and `FinEnd`'s deferred return calls the same helper). It
  settles the promise, pops the state object and promise, and makes the frame an ordinary one, so `Op::Return`
  itself is exactly what it was. Programs that never use these paths cost what they cost before: all 14 benchmark
  programs are within +0.21% of the previous build and the geometric mean stays at 1.82x QuickJS.
- `Frame.kind` replaces `Frame.construct`. Bit 0 (`FK_NEW`) is still the one test the return path makes: every frame
  that is not a plain call sets it, and `fk_construct(kind)` tells a constructor frame from an async one.

**Generators go 119 levels.** A `yield*` to another generator, a `for-of` over one, spread and destructuring now
call `gen_resume` directly (`call_iter_method`) when the method is the intrinsic generator `next`, `return` or
`throw` (compared by native function pointer). That is what the native would have run, so results and errors are
identical, and it skips `call_value`, `call_at` and the native: one level of the native budget instead of two, and
about a third less native stack. A replaced `next`, or the intrinsic `next` on something that is not a generator,
takes the ordinary call. The cap stays 120, which leaves the `for-of` chain (the heaviest) 2.2x of headroom on both
wasm32 (269) and wasm64 (265); the old `super()` cap had 2.4x and native callbacks have 3.1x (377 on wasm64). Reaching QuickJS's
454/908 needs inline generator frames, described under "Known limit" above, and was not built: it needs hooks in the
resume path, `yield`, `return` and `unwind`, and `run_loop` leaves no room for another branch.

**Tests.** `corpus/recursion.js` (55 cases, all agree with QuickJS, in the determinism list), `tests/recursion.rs`
(15 tests: chains to the limit, a catchable `RangeError` past it, survival with the machine still working, collections
in the middle of a chain, an error at the bottom reaching every level, `return` and `throw` down a delegation chain,
a replaced `next`). Ten of the fifteen fail on the previous build.

**Differences from QuickJS, kept on purpose.** `super()` and async chains go deeper than QuickJS's own limits (it
stops at 861 and 467; the engine stops at the 1000-frame limit). Generators stop at 119 where QuickJS reaches 454
(`yield*`) and 908 (`for-of`).

**Results.** Verified on top of the `WeakRef` stage: test262 is unchanged (a depth change gains no test and loses none, for the
run and the parse-only layer); the differential (12,524 cases) and the determinism run (4,364 programs, native and wasm32)
have no mismatch; the fuel golden and both bench baselines hold exactly (only wall-clock columns move, and are not
re-recorded); the instruction gate stays at 1.81x QuickJS. `super()` through a bound class and through a proxy's `construct`
trap leaves no new target behind for an unrelated `new`, and promise-job order and unwinding through an inline async frame
agree with QuickJS (checked with a second step that reads the log after the jobs drain; a negative control confirmed that
step does report a job-time difference).

## Speed: loop counters, local compares and element access

`matmul` (2.61x QuickJS in instructions retired) and `sieve` (2.44x) were over the 2x bar. `callgrind` on both put the time
in dispatch, not in a slow path: the loops are `i++`, `i < n`, `a[i]`, `s += x` over function locals, and each of those was
three to seven separate dispatches (each one charges a fuel unit, tests `should_collect`, fetches an op and matches it).

**What changed**
- **Cheaper dispatch.** `Budget::charge_one` is a wrapping add and one compare (the per-instruction case of `charge`), and a
  dense array element read is a single lookup (`Heap::array_dense_get`) instead of the generic property path. The integer test
  for an array index (`ops::number_index`) is a cast and a compare, where the old range test called a software `trunc`.
- **Eight new fused ops** (`vm/fuse.rs`, same rules as the earlier ones: the fused op replaces the first op of the pattern, the
  interpreter arm advances `pc` past the rest, and the skipped ops stay in place so a jump into the middle runs correct unfused
  code): `StepLocal` (`i++`, `i--`, `++i`, `--i` as statements on a local), `JNotLL` (compare two locals and branch),
  `LocalBinL` (`a op b` on two locals), `GetLocal2`, `LocalElemL` (`a[i]` on two locals), `ElemL` (`<expr>[i]` with `i` a local),
  `SetElemPop` (`a[i] = v;` as a statement) and `BinSetLocal` (`x = <expr> op <expr>` stored to a local and popped).
- **Element reads and writes** go through one `elem_read`/`elem_write` pair: an inlined dense fast path and an out-of-line
  slow path with the old semantics (holes, prototype elements, accessors, frozen, sparse, typed arrays, proxies, strings).

**Fuel.** A fused op costs one fuel unit, as the earlier ones do, so a counting loop (`i < n; i++`) is now 3 fuel per iteration and
an element store loop is 8 (`tests/fused_locals.rs` pins both, and 14 for an inner-product step). That is the only fuel change in this stage; it is deterministic and identical on every target.
The dense element paths still charge the one extra unit for the visited object that `get_obj` charges, and a store charges it
**before** the write, so a store that runs out of fuel leaves the element unchanged (a test pins this). Fuel is lower for every
program that runs these loops (`sieve` 26.1 M to 14.6 M, `quicksort` 12.3 M to 7.5 M); `tests/golden/fuel-exact.txt` has six new
function-local cases and its nine earlier lines are unchanged.

**Instructions against QuickJS** (`node tools/irbench.mjs`, engine's own instructions, x86-64, before and after this stage):

| program | before (engine own) | after | change | ratio before | ratio after |
|---|---|---|---|---|---|
| `array-pipeline` | 405.8 M | 385.5 M | -5.0% | 1.52x | 1.45x |
| `binary-trees` | 1,213.7 M | 1,194.4 M | -1.6% | 1.35x | 1.33x |
| `closures` | 605.8 M | 594.0 M | -2.0% | 1.54x | 1.51x |
| `interpreter` | 1,206.2 M | 1,045.6 M | -13.3% | 1.74x | 1.51x |
| `matmul` | 366.6 M | 220.0 M | -40.0% | 2.61x | 1.57x |
| `nbody` | 1,992.4 M | 1,748.9 M | -12.2% | 1.75x | 1.54x |
| `objects-oop` | 802.9 M | 782.1 M | -2.6% | 1.57x | 1.52x |
| `quicksort` | 776.4 M | 530.0 M | -31.7% | 1.78x | 1.22x |
| `sieve` | 1,508.8 M | 947.6 M | -37.2% | 2.44x | 1.53x |
| `string-scan` | 206.0 M | 201.2 M | -2.3% | 1.71x | 1.69x |
| `string-sort` | 160.4 M | 158.5 M | -1.2% | 2.19x | 2.16x |
| `text-processing` | 345.3 M | 341.6 M | -1.1% | 2.07x | 2.04x |
| `tokenizer` | 551.5 M | 539.9 M | -2.1% | 1.67x | 1.64x |
| `word-count` | 457.7 M | 454.9 M | -0.6% | 2.02x | 2.01x |

Geometric mean over the 14 workloads: **1.82x to 1.60x**. No workload got worse. `matmul`, `sieve` and `quicksort` are the three that
the new ops are built for; `string-sort`, `text-processing` and `word-count` stay at or just over 2x because their time is in
strings, `sort` and `RegExp`, which this stage does not touch (`callgrind` on `word-count`: `malloc`/`free` about 16%, `global_get`
4.5%, string hashing 2.2%, number formatting 2.1%). `bench/ir-baseline.json` was refreshed to these numbers on purpose.
Wall-clock time (`bench/bench.mjs`, three repetitions on a shared machine) is in `bench/*.json` but is not a result of this stage:
it moves by more than the differences above from run to run.

**Checks.** The QuickJS differential is 11,774 cases, 0 mismatches (9 unsupported, 1 stopped by the budget on purpose). The new
`corpus/speed.js` has 104 cases (holes, prototype and accessor elements, frozen and sealed arrays, sparse arrays, typed arrays,
proxies, `null` bases, strings, `arguments`, a getter or `valueOf` that allocates while a fused op holds operands, jump targets
inside a fused sequence, generators, `async`, `try`, `switch`, labelled loops). Native and wasm32 agree on 3,594 programs.
test262 is unchanged: 0 newly passing and 0 lost on both ratchets. `tests/fused_locals.rs` has 6 tests: 27 programs with
QuickJS-verified results, three fuel pins, and a check that no fused op leaves a value on the operand stack (peak memory does not
grow with the iteration count). I also planted ten bugs by hand (a wrong skip, a reversed `Sub`, a fall-through, an operand
order swap, a hole read as present, a store that overwrites a hole, a missing coercion, a compare that ignores a throwing
`valueOf`, a pop that leaves a value, and fusing across a jump target) and ran the differential and the tests on each. Seven were caught by the
differential or the tests at once; two were not at first (a reversed `Sub` with a right operand that is neither a constant nor a local, and a
`SetElemPop` that leaves a value on the stack), and I added a corpus case and the peak-memory test for them. The tenth,
fusing across a jump target, changes no result (the skipped ops stay in place), so no test can tell it from the original.

**Not covered in this stage.** A loop counter declared with `let` was not fused, because its reads and writes went through the
temporal-dead-zone check, which no pattern matches: 11 fuel per iteration against 3 with `var`. The next section removes that.

**Results on the merged tree.** Measured again on top of the `WeakRef` and recursion-caps stages: the geometric mean over the 14
workloads is **1.81x to 1.61x** in instructions retired; `matmul` 1.58x, `sieve` 1.53x, `nbody` 1.54x, and `string-sort`,
`text-processing` and `word-count` are still at 2.02x to 2.17x (as they were: this stage does not touch string paths). The seven
programs in `bench/programs`, which the gate does not cover, were compared with the tree before this stage under `callgrind`: none
got worse, and `loop-sum` (-1.5%) and `prop-access` (-1.3%) got better, so the wall-clock swings in `bench/baseline.json` (a
`loop-sum` 46% slower, for one) are noise from a shared host and not a change in the code; only fuel and peak memory are exact.
Fuel falls only where a fused op applies (`matmul` -48%, `sieve` -44%, `quicksort` -39%, `interpreter` -19%); peak memory and
collection counts are identical everywhere, and `fuel-exact.txt` gains the six new programs and changes no existing line.
`bench/ir-baseline.json` is refreshed (every workload improved, so the old one would have hidden a regression of up to 1.5x the
present level). test262 neither gains nor loses a test; the differential has no mismatch (12,671 cases) and native and wasm32 agree on
4,511 programs. Two expectations in `tests/fused_locals.rs` were wrong as delivered (one lacked its inner quotes and QuickJS gives
the same string; the element-read cost test used a constant index, which has no fused form, and asserted 5 where its own comment
sums to 6); both are fixed, and `corpus/speed-interplay.js` adds 21 cases written in review: frozen, sealed, non-writable and
accessor elements through the fused read and write paths, a proxy, typed arrays, a mapped `arguments`, index edge cases, a
collection while a fused op holds its operands, and steps and compares on non-number locals.

## URI functions

`encodeURI`, `encodeURIComponent`, `decodeURI` and `decodeURIComponent` (`src/vm/uri.rs`) follow the
specification's `Encode` and `Decode` over UTF-16 units. A lone surrogate, a bad escape, an overlong
form, a surrogate or a value above U+10FFFF throws `URIError`; `decodeURI` leaves the reserved set and
`#` encoded as written. The input is charged with `copy_fuel`, the output by the heap, and nothing
calls back into script after the argument is converted, so there is nothing to root.

Checks: `corpus/uri.js` (30 cases against QuickJS, also in the native-vs-wasm32 check) and
`tests/uri.rs` (cost grows with the text, a doubling string runs out of memory, a runaway loop runs
out of fuel, a call costs the same every time). test262: 170 more tests pass, none lost. Two tests in
`built-ins/decodeURI` and `decodeURIComponent` (`S15.1.3.*_A2.5_T1.js`) still stop at the runner's
20,000,000-fuel limit, because they loop over every four-byte sequence in script.

The spike's `reg_diff` check was failing on the branch tip before this stage (five optional-chaining
programs used 1 to 10 more fuel in register mode than the stack machine). The cause was that a
register swap took three moves where the stack machine's `Swap` is one instruction; the register
lowering now emits one `Swap` for two registers trading places, and the check passes again.

## Iterator chunking: `includes`, `join`, `chunks`, `windows`

Four more `Iterator.prototype` methods, in `src/vm/iter_helpers.rs`. `includes(value, skipped)` and
`join(separator)` are eager consumers; `chunks(size)` and `windows(size, undersized)` are lazy
helpers of the existing kind, with the buffer in a heap array held by the helper's state so the
collector sees it while the underlying iterator runs script.

What the tests pin, and the differential corpus (`corpus/iterator-chunking.js`, 37 cases against
QuickJS) checks: the receiver must be an object (no closing); every argument error closes the
iterator and is raised before `next` is read (size: a finite integral Number, `TypeError` if not,
`RangeError` outside 1 to 2^32 - 1; `skipped`: a Number, `NaN` and non-integers are `TypeError`,
negative or above 2^53 - 1 is `RangeError`, `Infinity` skips everything; `undersized`: `undefined`,
`'only-full'` or `'allow-partial'`). `join` converts the separator before reading `next` and closes
the iterator when a conversion throws. A `chunks` or `windows` helper that finds its iterator
exhausted never steps it again and does not forward `return`.

Limits: the text `join` builds is held outside the heap and counts as memory while it grows, separator included
(`tests/iterator_chunking.rs`: an endless `join`, `chunks` and `includes` stop on memory or fuel; the
same check went into the URI functions). test262: 129 more tests pass, none lost.

## `Array.fromAsync`

The specification writes `Array.fromAsync` as an async closure with eight places that wait, so the
engine writes it as an async function in script (`src/vm/from_async.rs`): compiled the first time it
is called, kept in `Realm::promise_fns[24]`, and charged like any other code (the first call carries
the compile; later calls do not, and every call costs the same on every target). The script reaches
the language only through eight natives handed to it when it is built (`IsConstructor`,
`CreateDataPropertyOrThrow`, `Call`, `ToObject`, `ArrayCreate`, `LengthOfArrayLike`,
`GetIteratorFromMethod` and a `TypeError` thrower), so a program that replaces `Array`, `Promise`,
`Symbol` or `Reflect` cannot change what it does. This is the first built-in written this way; it
is worth it where the specification waits several times, and not for anything that does not.

Checks: `corpus/from-async.js` (31 cases against QuickJS, in the native-vs-wasm32 check) and
`tests/from_async.rs`. The test file also pins four places where the engine follows the
specification and QuickJS does not: an error from `next` does not close the iterator; a throwing
`return` does not replace the first error; a result that is not an object rejects; and a negative or
fractional `length`, an arrow function and a native function as `this` are converted and tested as the
specification says (QuickJS rejects the first two and treats the last two as constructors).
test262: 95 more tests pass (all of `built-ins/Array/fromAsync`), none lost.

## `Iterator.concat`, `Iterator.zip` and `Iterator.zipKeyed`

Three more helpers in `src/vm/iter_helpers.rs`, of the same kind as `map` and `chunks`: a state array
behind a `%IteratorHelperPrototype%` object.

`concat(...items)` checks every item in order up front (an object with a callable `@@iterator`) and
opens the iterators one at a time as the helper reaches them. `return` closes only the iterator
being read, and only once the helper has started.

`zip(iterables, options)` and `zipKeyed(object, options)` keep their iterators in one heap array of
`[iterator, next, padding, key]` entries, so the collector sees them while script runs. Modes are
`shortest` (the default; closes the others when one finishes), `longest` (pads, and `padding` is read
only for this mode) and `strict` (a length mismatch is a `TypeError` that closes the rest). An error
closes everything still open, last first, and the carried error wins over what a `return` throws;
`return` on a helper not yet started completes it first (so an iterator's `return` may call it
again), and on one suspended at a yield runs it as executing (so that call is a `TypeError`).
`zipKeyed` reads own keys in order, skips non-enumerable and `undefined` entries, and builds each
result as a null-prototype object.

Checks: `corpus/iterator-zip.js` (47 cases against QuickJS, in the native-vs-wasm32 check) and
`tests/iterator_zip.rs` (an endless list of iterables stops on memory, endless zips stop on fuel, a
call costs the same every time, and two places the engine follows the specification and QuickJS
does not: a helper that threw is finished, and an element with no `next` is accepted until stepped).
All of `built-ins/Iterator` passes. test262: 114 more tests pass (concat 40, zip and zipKeyed 77, less
overlap), none lost.

One test changed with this stage, in agreement with what it was for: `tests/async_limits.rs`
`memory_comes_back_when_the_calls_finish` compared the peak of 2000 pending calls with the peak of 10
against a bound of 400 bytes a call. That bound sat on where the collector's trigger falls (the real
cost is 400 to 440 bytes), and a larger realm moved it over. It now checks the property it names:
the peak of six batches in one session equals the peak of three (a leak would add about 800,000
bytes a batch), and keeps a looser per-call bound (460 bytes) on the pending cost.

## Small language gaps: `Object.fromEntries`, `new.target` in arrows, `delete super.x`, parameter TDZ

Four constructs that used to answer `Unsupported`.

- **`Object.fromEntries`** takes any iterable. It goes through the iterator protocol, closes the
  iterator when an entry is not an object or a key conversion throws, and roots the key while the value
  is read.
- **`new.target` in an arrow** reads a hidden variable `%nt`, in the same way `this` reads `%this`: a
  function that is not an arrow declares it when an arrow inside captures it, and sets it from
  `Op::NewTarget` at entry. Nested arrows, derived constructors, `Reflect.construct`, methods and getters
  work. (`new.target` outside any function is a SyntaxError, in the parser.)
- **`delete super.x` and `delete super[k]`** throw a ReferenceError after `this` is read (it may be
  unbound in a derived constructor) and, for `super[k]`, after `k` is evaluated: `Op::SuperDelete`.
- **A parameter default that reads itself or a later parameter** is a ReferenceError. A function with
  such a read (a default, or a default or computed key inside a parameter pattern) declares its
  parameters, rest parameter and the names its patterns bind as `let`-like bindings that start
  uninitialized. The argument values stay in the argument slots; each is copied into its binding as the
  list is evaluated, so a read of a later one hits the ordinary uninitialized check. Every other
  function keeps its parameters in the argument slots as before.

The scope of its own that the body needs then, and the form this check has now, came with
"Scopes: `super()` in arrows, `let` without checks, parameters".

Found by later reviews and built since:

- **`for (let ...)` copies its variables once after the declaration too**, so a function made there keeps the first
  copy. The copy (`Op::CloneEnv`) is only made if a function in the declaration uses one of them.
- **`[(a = 1)] = []` is a SyntaxError.** The parser puts a parenthesized assignment that ends an element in a sequence
  of its own, as it does with a parenthesized literal.
- **`super[key] = value`** makes the key a property key after the value is known, as `o[key] = value` does.
- **Elements past index 2^32 - 2 of an array-like** are properties with a name, up to 2^53 - 2. A loop over them makes
  a name on every turn and asks for the room, so the names do not pile up (`name_of_index`).
- **`arguments` as a function in a block of an arrow function** is a variable of the arrow function.

Left as it is: a strict assignment to a variable that its right side adds or deletes (`x = (globalThis.x = 5)`) does not
throw. QuickJS does the same for globals.

Checks: `corpus/language-gaps.js` (43 cases against QuickJS, in the native-vs-wasm32 check) and
`tests/language_gaps.rs` (an endless iterator stops on memory, an endless repeat on fuel, entries
survive a collection, a throwing default leaves no growth). test262: 92 more tests pass, none lost.
Two existing tests changed because what they pinned as `Unsupported` is built now:
`tests/classes.rs` (the `new.target` line) and `tests/destructuring.rs` (a default reading a later
pattern name is a ReferenceError).

## `super` in object literals, and assignment to super properties

`super.x` and `super[k]` work in object-literal methods, getters, setters, generators and async
methods (and in arrows inside them), and a super property can be assigned.

- **Home object.** A class method reads its home object from the hidden variables `%proto` (instance
  members) and `%ctor` (static ones). An object literal whose methods use `super` declares a third,
  `%home`, in a scope that lives only while the literal is built; it holds the literal, and a method
  starts its lookup at the literal's prototype, read when `super` is used (so `Object.setPrototypeOf`
  afterwards is seen, as in the specification). A literal with no `super` in its methods opens no scope
  and costs nothing; the compiler asks the free-name analysis whether any method reads `%home`.
- **Assignment.** `super.x = v`, `super[k] = v`, the compound and logical forms, `++` and `--`, and
  destructuring targets (`[super.x] = ...`, `for (super.x of ...)`) all go through one shape of operand,
  `proto this key`, and three ops: `SuperGetKeep` (read it, keep the three), `SuperSet` (the set, with
  `this` as the receiver, through the same `[[Set]]` that `Reflect.set` uses), and `Insert3` for the
  postfix form. A refused set is a TypeError in strict code and silent otherwise; a null prototype is a
  TypeError. The four operands stay on the stack, and so are rooted, while a setter runs.
- **Parser.** `super` property access in an object-literal method is no longer reported as
  unsupported; in a plain function property or an arrow outside a method it is still a SyntaxError.

Checks: `corpus/super-props.js` (33 cases against QuickJS, in the native-vs-wasm32 check) and four limit
tests in `tests/language_gaps.rs` (no growth over 60,000 literals, a looping setter stops on fuel, the
operands survive a collection inside a setter, the cost repeats). test262: 44 more tests pass and the
parse ratchet gains 34, none lost. All of `language/expressions/super` that does not need direct `eval`
passes.

Not built: `super()` inside an arrow function (8 tests). The arrow would have to construct the parent
with the enclosing constructor's `new.target` and bind `this` in that constructor's frame, which
the frame stack does not let an arrow reach; the constructor would have to read `this` from its cell
everywhere. Two existing tests that pinned `super` in an object literal as unsupported
(`tests/classes.rs`, `tests/syntax.rs`) now pin the built behaviour.

## Paying for text as it is read

Text that a script hands to `Function`, `RegExp`, `JSON.parse`, `BigInt`, `Number` or `Date`, and the host's own script, is charged
while it is read, in fuel and in memory, and either limit stops the work in the middle. Everything here is a fixed number, the same
on every target.

**One entry point.** `Vm::compile_source` (`src/vm/text.rs`) compiles all source text. `ParseContext` says what surrounds the text,
and the step from tree to code is a closure, so a caller can compile the same way for `Function` and for `eval`. A `Meter`
(`src/budget.rs`), opened from the budget and shared by the lexer, the parser, the compiler and the RegExp compiler, counts fuel
(`step`) and bytes (`hold`, `free`). Closing it gives back what is still held, on success and on every error. Out of fuel and out of
memory stay traps that a script cannot catch.

| work | fuel | memory |
|---|---|---|
| token, look-ahead included | 5, and 1 for each 4 characters | 128 (16 for a closing bracket, comma or semicolon) and its text |
| token the parser takes | 13, and 1 for each 2 bytes of text | list items, functions (296) and classes (1,024) on top |
| op, function | 3, 100 | the size of the code |
| RegExp term, property, case folding | 4, 512, 1,024 | instructions 20, nodes 64, ranges 8 |
| JSON value or key | 4, and 1 for each 4 characters | 16 for each waiting element |
| number, `BigInt` | 1 for each 4 characters | |
| date text | 2 for each 4 characters | |

Compiling costs 8 to 9 fuel for each character of an ordinary program; on the 14 workloads that adds 0.006% to 0.28%. Peak memory
moves in two of them (`interpreter` +50,529, `nbody` +66,665 bytes), because the tree of the script is now counted.

**Work that is linear now.** The search that decides whether a `(` starts an arrow function remembers what it found for each
parenthesis, and is skipped when the first tokens cannot start a parameter list. String constants, parameter names and the names a
mapped `arguments` shows are looked up in maps. The search also reads a regular expression as one token: `(a = /[)]/) => a` was refused.

**Names.** A name (`ast::Name`) keeps the hash of its text, and names are compared by it first, so what a lookup takes does not depend
on how long the name is. Sets and maps of names (`NameSet`, `NameMap`) are search trees with the hash next to each pointer, so a search
reads the text only of the name it finds. They are ordered, and the hash is SipHash-2-4 with a fixed key, so a script cannot make one
slow by choosing names that collide. The names a scope declares and the check that none is declared twice use them, one lookup for each
name. A block, a loop, a `switch` and a `catch` each walk everything inside for the `var`s declared there, so nested ones walk it again:
every walk pays 1 for each statement and each name it passes (`free::each_var`), and stops where the meter does. A text of 10,000
variables in 400 blocks took a minute for 7M fuel, and takes 0.2 s for 15M. On the 21 benchmark programs all of this adds 8 to 134 fuel.

**What a name means.** The compiler has one table for all the open scopes, from a name to its innermost declaration; a scope that
closes puts back what it hid (`Compiler::names`). The walk for the names a function uses has one too (`Walker::bound`). So finding a name
is one search, however many scopes are around it, and it pays no more than the instruction or the step it is for, and 1 for each 128
characters. 300 blocks with 100 names each around 100,000 uses took 4.2 s with a search in every scope, 233 ns for each fuel, and take
0.16 s, 20 ns. A scope keeps for each name the declaration it hides, so a rule that asks what a name meant further out (where the `var`
of an `eval` goes, which `super` a computed key sees) follows those (`Compiler::bindings`) and does not search again; it pays 1
for each 8 it passes. The private names that a class heritage cannot see are taken out of the table for that time
(`hide_privates`).

**Which variables go to the heap.** Every scope that declares something is walked for the functions inside that use its names, and
nested scopes walk the same functions again. Such a walk (`free::Walker` with `among`) looks for the names of its own scope only, pays 2
for each function and 2 for each name of the smaller set, the scope's or the function's, and ends when all are found. (It makes
the set of its names when it meets the first function.) It used to collect every free name of every function: a function that
uses 60,000 names, in 400 blocks, had 255 MB counted, the limit, where 28 were used, and has 41 now. What a walk returns is
counted until the scope it is for is open, and nothing with as many names as the text stays while the code inside is compiled.
160 functions with 50 names each in 80 blocks took 0.15 s for 1.8M fuel, 82 ns for each, and take 0.01 s for 0.58M, 20 ns. Of
126 shapes of names, scopes, functions, classes and parameters the worst takes 45 ns for each fuel, native and on wasm32; a
plain loop takes 7.

**Jumps through `finally`.** A `finally` has a table of what to do for each place that a `break`, `continue` or `return` goes to
(`Code::fin_tables`). All jumps to one place share an entry, the compiler stops at the first `finally` that has one, and the table is in order, so
that the end of the block finds its entry with a binary search. The tables count as code. With an entry for each jump, texts with many
`break`s took much more memory than was counted, and a loop 8,600 ns for each fuel.

**Object patterns.** `var {a, b} = x` made a string constant for each key, which only a rest element reads (`{a, ...r}` leaves the keys
out). It took a fifth of the time and was not in the price. It is made only for a rest element now. The test that compares time with
price measures a text and a plain loop in turns, so that other work on the machine meets both.

**A `/` in the search for an arrow.** Whether it divides or starts a regular expression depends, after a `}`, on what the `{` began.
`syntax/ahead.rs` follows where statements start to tell a block or a declaration from an object, a function expression or a class
expression, so `(a = () => { if (x) {} /[)]/.test(x) }) => a` is read as the specification says; QuickJS refuses it. It also follows
which functions `await` and `yield` are operators in, and tells `++` before an operand from `++` after one. What has no bracket at its
end (a condition, the head of a class, the body of an arrow function without braces, the value of a member) is on the same stack as the
brackets, so which function a token is in follows from the grammar.

Whether a new line ends a statement or a member depends on what ends before it. From an operand a `/`, a `(`, a `[` or a template goes
on. From `x++` only the `/` does. Nothing goes on from an arrow function with braces, from a variable without a value (`var x`) or from
the label of a `break`, so a `/` on the next line starts a regular expression there.

In 1,000,000 random texts with such words, lines, regular expressions and divisions in parameters, and 300,000 more with tokens changed,
the engine refuses one kind of text for being in parameters that Node accepts: `let` at the end of a line, right after `do ; while (x)`,
`case x:` or `default:`, whose declaration ends without a value before a new line that starts with a regular expression. After the head
of a statement or a label that `let` can be a name, and there the search takes it for one. What else it refuses and Node accepts, such as `f()++`, it refuses with or without the parameters around it. Node refuses
`await` as a name in the value of a static field, and the engine does not.

**Counted against real memory.** `tests/text_memory.rs` compiles 58 kinds of text under a counting allocator, accepted and refused,
and checks that what is counted for reading and compiling covers what that takes, apart from tables of fixed size. The strings the
text is built from are the heap's account.

**Compiler versions.** CI builds with the newest stable Rust. `bench/ir-baseline.json` was recorded again when 1.101 came out: it
is `main` before this stage, built with 1.101, so the gate compares two trees and not two compilers (1.101 alone costs up to
0.8%, on `sieve`). Against it this stage costs 0.67% on `array-pipeline`, which is the account of the stack around each callback (8
instructions a call), and 0.14% or less elsewhere. CI also runs `tools/stack.mjs` and `cargo test --release --test nesting`,
because a compiler that makes larger frames would not show in the debug tests, which run with a larger stack.

## One stack

The parser, the compiler, the RegExp parser, JSON, `flat`, proxies, and calls that native code makes back into a script all share one
native stack. Each level counts the bytes it takes, and all count against one limit of 840,000 (`src/stack.rs`). Text compiled at run
time starts from what is in use where it is compiled. A call of a bound function by a script counts as well. The older limits on the
number of native calls (120), proxies (400), JSON levels (512) and RegExp groups (300) still hold.

Text nested too deeply is a `RangeError` (`Maximum call stack size exceeded`) that a script can catch. In the host's own script it is
the `TooDeep` trap. QuickJS 0.18 throws an `InternalError` or, for some shapes, runs out of wasm stack itself.

Deepest nesting accepted at the top level. "Before" is where the wasm32 probe trapped or refused, and QuickJS is the reference build,
through `Function`:

| shape | before | now | QuickJS |
|---|---:|---:|---:|
| `(((1)))` | 429 | 310 | 652 |
| `[[[]]]` | 419 | 281 | 686 |
| `{a:{a:1}}` | 400 | 260 | 685 |
| `f(f(1))` | 487 | 331 | 685 |
| `a[a[1]]` | 498 | 331 | 685 |
| `` `${`${1}`}` `` | 373 | 278 | 614 |
| `!!1`, `a=a=1`, `1**1**1` | 898 | 931 | 6,929 or more |
| `1?1?1:1:1` | 898 | 674 | 6,929 or more |
| `(function(){})` | 128 | 108 | 291 |
| `function f(){}` | 740 | 560 | 1,014 |
| `()=>{}` | 267 | 260 | 676 |
| `({a(){}})` | 126 | 101 | 291 |
| `(function*(){yield 1})` | 117 | 97 | 278 |
| `class A{x=1}` | 179 | 186 | 609 |
| `x=class{[1]=1}` | 325 | 220 | 574 |
| `(class extends Object{})` | 273 | 173 | 541 |
| `{}` | 415 | 608 | 1,803 |
| `if(1)`, `while(0)` | 516, 524 | 853, 932 | 2,704 |
| `for(;0;)` | 353 | 577 | 2,703 |
| `try{}catch(e){}` | 363 | 456 | 1,803 |
| `switch(1){case 1:}` | 389 | 543 | 2,704 |
| `var [[a]]=1` | 898 | 931 | 255 |
| `[[a]]=1` | 418 | 280 | 255 |
| `(a=1)=>1` | 448 | 387 | 255 |

The length of a list or of a chain is not nesting: `[1,1,...]`, `1+1+...`, `a.b.b`, `f()()`, `a?.b?.b`, `else if` and
`1?1:1?1:1` are limited by fuel and memory only, with 100,000 links as with ten (QuickJS takes 2,704 `else if`, 6,929 or more
`?:`, and over 19,999 of the chains). The compiler and the walk for free variables go down the left operands in a loop
(`Expr::left`), `Left` drops them in one, and an `if` or a conditional is one node with a list of arms.

At the deepest native recursion (119 levels) about 37% of these depths is left: 113 parentheses or 39 functions.

Real files stay far from this. In 49 bundles and minified libraries (jQuery, axios, ajv, the TypeScript compiler and others; 21 KB
to 11 MB) functions nest at most 10 deep, arrays 11, object literals 12 and calls 60. 37 of them are scripts and were compiled here;
none took more than 11% of the stack. 31 of the 37 compile, and six use a construct the engine does not support yet.

**Margin.** `tools/stack.mjs` fills the stack of the release probe with a pattern, runs every shape at its limit, one under and one
over, from the top level and from inside other recursion, and reports the most that was used: 820,956 bytes, 78.3% of 1 MiB. It fails
above 85%. The expression in a computed key of an object or a pattern (`{[{[1]: 1}]: 1}`, 218 levels) has a price of its own: without
it that shape was accepted 256 levels deep and took 93.9%. In a pattern that declares it costs 200 more (`stack::PATTERN_KEY`): a
function whose parameter has such a key (`function({[function({[1]: a}) {}]: a}) {}`, 157 levels) took 86.7%, and takes 83.5%. A wasm engine keeps part of each frame on a stack of its own; the same programs pass in Node with that stack cut from its
default of 984 KiB to 800, with either of V8's compilers. That depends on the version of V8: with the first numbers for JSON, `flat`
and `static { }` blocks, taken on Node 22, optimized code needed 1,065 KiB on Node 20 and 1,056 on Node 24. Now the most is 748, 607
and 756 KiB on Node 20, 22 and 24, and CI runs the tool on all three. Run the tool after any change to a function that recurses. On x86-64 the
same depth needs 1.5 MiB, and on wasm64 1.3 MiB, which is more than the default there: an embedder has to set 2 MiB, as
`probe/build.rs` does.

## `Float16Array`, `getFloat16`/`setFloat16` and `Math.f16round`

Element kind 11, two bytes (`KINDS`; `N_KINDS` is 12). It is appended after the two BigInt kinds, so no existing kind changes its
number, and `is_big_kind` names 9 and 10 instead of testing for "9 and up". This replaces the "not built" notes in the two
typed-array sections above.

**Conversions** (`src/float16.rs`) are integer operations on the bit patterns, with no float16 support from the compiler or the
hardware. `from_f64` rounds once, ties to even, straight from the 53-bit significand; through `f32` it would round twice, and
one neighbour of each of the 31,744 midpoints would come out wrong. 65520 and above is Infinity, 2^-25 is a tie and gives 0, the
sign of zero is kept, and every NaN is written as `0x7e00`. `to_f64` is exact.

**Two defects in the shared typed-array code**, found by the new cases and fixed for every element type:
- `set` and the constructor, given a typed array of the same element type, copy the bytes (`ta_copy`), as the specification
  says. They used to go through a number, so a NaN in a `Float32Array` or `Float64Array` lost its bits.
- `slice` panicked when one of its arguments shrank the buffer below the start of the copy.

**Differences from QuickJS, kept on purpose** (pinned in `tests/float16.rs`, left out of the corpus):
- A NaN is stored as `0x7e00`, the quiet NaN, like the other float kinds; QuickJS stores `0x7c01`.
- `set` from an overlapping view of another element type reads the whole source first; QuickJS overwrites it as it goes.
- `filter`, `map` and `subarray` refuse a species of the other content type even when no element would be stored.
- 2^-24 prints as `5.960464477539063e-8`, the shortest text that reads back; QuickJS prints one digit more.

**Cost.** The realm has one more constructor, prototype and global name and three more functions. A program that declares no
global pays 102 fuel and 4,576 bytes of peak memory more, plus 24 bytes for each global it declares and one fuel for about every
two. The global object gets a private shape (`DICT_THRESHOLD`) at the 13th declared global instead of the 14th, which
saves one shape copy, so with 14 or more the increase is a flat 79 fuel and 3,280 bytes. Peak
memory of a program that collects also moves with the point where the collector runs. Instructions on the 14 workloads
move by -0.01% to +0.15%.

**Verification.** `tests/float16.rs` (13 tests) checks all 65,536 patterns in both directions; every midpoint between neighbours and
every value, with one f64 ulp on each side and both signs; and a million other doubles, against a reference that searches the
ordered list of values. `corpus/float16.js` (64 cases) agrees with QuickJS and between native and wasm32. test262: 36 newly
passing, none lost. Of the 58 tests that mention float16, 52 pass, 5 are skipped by feature (`SharedArrayBuffer`, `Atomics`, `ShadowRealm`) and one fails: `setFloat16/immutable-buffer.js` needs `transferToImmutable`.

**Fuel of the element loops** (every element type; `tests/typed_metering.rs`). A native loop is charged for all its work before it
runs, from the length read after the arguments were converted: what a conversion cut off the buffer is not charged, and what it
added is not visited. An element that is compared or handed to script costs 2, what `Array.prototype` pays; one that is
converted or moved costs 1 (`fill`, `reverse`, `toReversed`, `with`, `set` and the constructors between element types); a block of
bytes costs `copy_fuel` (same-type `set`, `slice`, `copyWithin`, `ArrayBuffer` `slice`, `transfer`, `resize`). `sort` without a
comparator costs one an element and `copy_fuel(n * (log2 n + 1))`, and sorts the elements as integers of their own width whose
order is the order wanted; with a comparator it costs one a comparison, as before. `join` also pays for the characters it makes.
A list kept while script runs counts as memory (see "What native code holds"). A typed array made from an array-like is allocated first and then
filled one element at a time, as the specification orders it.

**`ta[i] = v`** converts `v` and only then checks `i`, because `valueOf` may resize the buffer (`ta_set_element`; also `Reflect.set`,
`defineProperty`, `from` and `of`). QuickJS checks first for `Reflect.set` and string keys; `tests/typed_coercion.rs` pins those.
A typed array over a resizable buffer cannot be made non-extensible: `freeze`, `seal` and `preventExtensions` throw.

## Roots, and the GC stress mode

A collection runs between two instructions of `run_loop`, and where native code makes room for something large (see "A limit that
works stays enough"). Native code that calls script or makes room must therefore root what it still needs afterwards: values on `temp_roots`, property names on `temp_atoms`. `with_root`, `with_desc` and `call_setter` do it for one
value, for the values of a property descriptor, and for the value of an assignment. `iterate` drops what its callback pushed, so a
list of iterated values is kept in an array, or built with `iterator_step`.

**Names root themselves.** A freed atom's number is used again, so a name without a root could turn into another name. `to_key` and
`own_keys` therefore put every name on `temp_atoms`, and `call_at` cuts the list back when the native ends, whichever way it ends.
An index has no atom: `listed_indices` counts those that lists hold, and is cut back with the names (`key_mark`, `unroot_atoms`).
Two rules remain:
- The interpreter's operators have no native return behind them, and a long native loop would collect every name it met. They use
  `to_key_once`, for a key that goes straight to one operation on an object (which keeps it if it runs script), or they cut the
  list back themselves after `own_keys` (`unroot_atoms`).
- Code that takes an atom from the heap itself (`intern`, `atom_of_str`) and runs script before using it calls `keep_atom`.

The list counts against the memory limit as it grows (8 bytes a name, taken 4 KiB at a time).

A missing root shows only when a collection falls into that one call. `Heap::stress_gc` makes that certain: `should_collect` is
true at every instruction, and the slot of a freed atom is never used again. `collect` sets the soft limit to 0 for this, so a normal
run does not test for the mode. Nothing but fuel, memory and the number of collections may differ from a normal run.

- `jsr --stress-gc` runs one program so. `Vm::run_steps_with` runs one from Rust, then verifies the heap and that no root was left
  behind.
- `tools/stress-gc.mjs` runs the corpus both ways and compares; `t262 --stress-gc --shard I/N` does test262. Use a small
  `--fuel`, since a unit of fuel may be a collection.
- `tests/gc_roots.rs` runs a small set under `cargo test`.
- A build with debug assertions also collects wherever a string is made flat or becomes a name, though it would not need room: few
  texts of a test are ropes or large, and every caller has to be ready for one. `JSR=<debug build>` for `tools/stress-gc.mjs`.

## What memory counts

Every price is a fixed number and never `size_of`, so that x86-64, arm64, wasm32 and wasm64 count the same and a program stops at the same
place on each. The number is what the thing takes on a 64-bit target, where it takes most:

| | bytes |
|---|---|
| object, of any class | 104 |
| string, `BigInt` | 40, a text of more than 22 characters and the digits of a `BigInt` beside it |
| property, element, captured variable | 16 |
| name (atom) | 56 and its text |
| shape | 176, 8 for each key, 80 for each way on from it |
| `Map` and `Set` | 96, 48 for each entry |
| promise | 80, 64 for each reaction |
| generator | 128 and its frame |
| any block of memory beside its contents | 16 |
| compiled code | 288 for a text and 4 for each character of it; see `src/vm/units.rs` for the rest |

The constants are in `src/value.rs`, `src/atom.rs`, `src/shape.rs` and next to what they are for. A list counts for its items, and for four when it
has fewer (`list`), as that is what it starts with.

**The prices used to be about a third of this.** An object counted as 32 bytes. Many small values took 2 to 7 times what they counted for, an empty
`Map` the most. Of the 90 kinds of value in `tests/real_memory.rs`, each now takes 0.9 to 1.9 times its count; what is above 1 is mostly a list or an
arena that has just doubled. The test fails outside 0.8 to 2.1, so a type cannot outgrow its price unnoticed, and `vm::cost_tests` compares
the prices with the sizes of the types.

What changed with it, for the 21 programs of `bench/`:

- They count 1.48 times as much at their peak (geometric mean), from 0.79 to 2.8 times. The built-ins alone count 531 KB, and 332 KB before. **A limit that was
  near what a program needs has to be higher.**
- Instructions of the 14 workloads are up to 9% fewer (`text-processing` 5%, `closures` 3%) and 0.3% more at the most, as garbage waits for at least 1 MiB (256 KiB before).
- The memory of the process went down: 2.40 to 2.22 times that of QuickJS on wasm32 (`bench/memory.mjs`).

A collection marks a value when it puts it on its list of work, and not when it takes it off, so no value is on the list twice and the list is
never longer than there are objects and ropes.

## Collections near the memory limit

After a collection the next one is due when the bytes in use have doubled (compiled code is left out of what has to double), and at least 1 MiB has been taken, or when they are half way from
what is alive to the limit, if that comes first (`keep_soft_limit_below_room`). Where one arena has free slots for more than what is alive (see the next section), as many
bytes as those slots count for come before the next one, since it visits them too. An allocation that does not fit stops the run, because no collection can run inside an
instruction, so the point must lie below the limit. Bytes held outside the heap leave less room: `Heap::reserve_external` brings
the point forward.

Collections are free as long as as much is allocated between two of them as was alive. Near the limit they come sooner, and the
missing part is charged when one starts (`charge_collection`): one fuel for each slot of the arenas and for every 8 values the
objects hold (an object itself is two). Roots beyond the first 4,096 are charged at every collection, one fuel for 16. With 90%, 99% and 99.9% of the limit alive, a loop that only makes garbage runs 65 to 175 instructions for each fuel, against 116 to
125 far from the limit. A program that never has more than a third of its limit alive collects where it did and pays nothing.

Two cases still stop a run while garbage is left: one instruction (a native call included) that makes many small things, more than
what is left above the garbage, and a heap in which not one byte is free after a collection. Large ones make room first, see
below. `tests/gc_limit.rs` covers this section.

## Dropped code

A loop of `eval` or `new Function` used to grow until it met the memory limit, as compiled code stayed for good. Now it is collected with
everything else (`src/vm/units.rs`).

**Units.** All that one text compiled to is one unit: the code of the text and of its functions, the text itself, the names it uses, the
template objects and the scopes its `eval` calls see. It goes as a whole, because any function of it can make the others, show its text or
name its caller. A unit is alive while one of its functions is, or a regular expression that shares the program of one of its literals, or
a unit that was compiled by an `eval` inside it and has `eval` calls of its own (their scopes lead out through it). It is also kept from
the moment it is loaded until it has run (`Units::running`), and a module's for good (`Units::kept`), as modules stay in the host's map.
A generator that has ended keeps nothing.

**Places.** A function names its code by a place in one table. The operands of `Closure` and `ClassDef` are made places when a unit is
loaded, so making a closure costs what it did. A place is used again after the collection that freed it, the lowest first, and has no
generation: only what keeps the unit alive may keep one. In a stress run a freed place stays empty, so a stale one is noticed.

**Names.** A unit pins its names (`AtomTable::pin`), and unpins them when it goes. They used to be permanent. The compiler holds them
only by number, so nothing may collect from the start of a compilation until the unit is loaded; `with_loaded` roots them before it
makes room.

**Fuel.** The next collection is due after as many bytes as are alive, and code is left out of those but for its slot
(`Units::extra`), as visiting a unit takes no longer for a long text. So a long program that is loaded collects as often as it did. One
that makes code collects more often, up to 2.6 times in the loops tried, as the bytes of new code now bring the next collection nearer.

`tests/dropped_code.rs` runs 15 kinds of loop that drop their code, 24,000 times each: they never need more than the
megabyte that comes before a collection.
`corpus/dropped-code.js` compares with QuickJS what is left when the rest of a text's code is gone.

## Free slots of the arenas

A collection never moves a value, so one that is alive at the end of an arena holds the storage of every slot before it.

- **A sweep drops the free slots at the end** and gives storage back beyond twice what is left. A slot that is added later starts at
  a generation above those of all dropped ones (`fresh_gen`), so an old handle to its place stays stale.
- **Free slots are used again from the lowest up**, so that the end comes free. The list of them runs through the slots and is made
  anew by each sweep, so it takes no memory and names no slot that was dropped. The table of atoms does the same.
- **Storage that grows** doubles, as a `Vec` does, but not beyond what the rest of the limit has room for.
- **A collection visits free slots**, so where one arena has more of them than there are bytes alive, as many bytes as they stand for come
  before the next one (`price_of_collection`). It charges fuel for those of the other arenas (`GC_FREE_SLOTS_PER_FUEL`).

**Free slots do not count as memory.** How many there are depends on when collections come, and so on the limit. When they counted,
programs that worked at one limit failed at a higher one, and a program that had dropped a long list was refused a buffer that there was
ample room for (`tests/limits_grow.rs`). So the limit is one on what a program holds, not on the memory of the process: lists that have just doubled take
up to twice what they count for, and an arena can keep the storage of its fullest moment. That came to 3.0 times the limit in the
worst case measured on x86-64 (`tests/counted_memory.rs`), and to 3.7 times on wasm32, where a memory never shrinks and storage that
grows leaves holes. A host should allow for that, or use a limit of the platform as well, such as the maximum of a wasm memory.

A list that gets much shorter **moves to storage of its new size** (`move_to_room`). Cut off in place, it would leave a gap that is too small for
the next long one, and the memory of the process would follow what lists once were (`tests/short_lists.rs`).

What it costs: after a program has dropped a long list, more garbage waits before the next collection.
And natives that do not ask for room meet that garbage: a few programs need
up to 1.44 times the limit they needed before.

The indexes beside the arenas follow what is alive: the one of the atoms and those of the transitions are made anew by the collection that
frees one of theirs, and those of large objects when more keys are deleted than left. Until
then the deleted keys count. The cache of globals does not count: it has 24 bytes for each
place in the table of atoms up to the last global that was used, for 32,768 places (768 KB) at most.

## What native code holds

What a native keeps in Rust memory while script runs, or while it grows with its input, **counts** as memory for as long as it is
held; to check that it would fit is not enough, because the script can call the same native again from inside. Sizes are fixed
constants. The means are few:

- `with_external(bytes, f)` reserves, runs `f`, and releases on every way out: the entries of a sort, with or without a comparator.
- `new_list`/`list_push`: a list on the heap that no script sees: `new Uint8Array(iterable)`, `TypedArray.from`, the values
  `filter` keeps.
- `Text`, the builder: the text of `Iterator.prototype.join`, `replace`, `String.raw`. `JSON.stringify` has one made of pieces.
- `count_kept`, next to the names on `temp_atoms` and released with them by `unroot_atoms`: the names themselves, the key lists of
  `Object.keys`, `assign`, spread and the rest (16 bytes a key), the descriptors of `Object.defineProperties` (224), the names a
  `for-in` has seen (16).

`Vm::run_steps_with` asserts that nothing is left counted when a program ends. `tests/counted_memory.rs` measures these with a
counting allocator, nested in themselves.

**The text of the result.** The completion value and the name and message of an uncaught error are texts for the host. They cost
`copy_fuel` of their length, one unit for each value and what a number's digits cost, they count as memory while they grow and until the jobs
have run, and they end in `OutOfFuel`, `OutOfMemory` or `StringTooLong` like the output of `JSON.stringify`, whose writer they
use. A list with 1,500 references to one string of a megabyte used to become 1.5 GB of text for no fuel under any limit.

**Places with nothing in them.** `shift`, `splice`, `copyWithin` and `reverse` on `{ length: 1000000 }` delete and look for places
that are not there. An index is only looked up in the table of names (`known_atom`); it is not added for a question.

**Open `try` handlers.** The handlers of all frames are on one stack of the machine (`Vm::handlers`), and a frame knows where its own
begin. It is counted as the value stack is: 4,096 are free, then the room counts, in steps that double (40 bytes for each: 20 for the
handler and the rest for its scope in the collector's list of roots), and a collection gives back what is no longer used. A collection
pays for the walk of more than 4,096, one fuel for 16, and names a scope once for handlers in a row that share it. A list in each frame
held 25 MB under a limit of 2 MB, and its walk took up to 181 ns for each fuel; now 14. A generator that is resumed pays for the handlers it
puts back.

## A limit that works stays enough

A program that ends well under one memory limit must do so under every higher one. How much garbage waits depends on the limit, so
native code that needs much at once does not refuse before a collection has shown what is alive:

- `make_room(bytes)` collects if `bytes` do not fit now. `room_beside(v, bytes)` keeps `v` meanwhile. Both leave 12 KiB for the small
  things made next to the large one.
- `flat_in_room` makes a rope flat after that. Everything that reads the text of a string goes through it (or through
  `flatten_pair` for two): element and character reads, comparisons, collection keys, `in`, regexps, conversions, `Symbol()`,
  `eval` and `Function`, JSON, URI functions, the result of the program. `atom_in_room` does it for a string that becomes a name.
  A literal of more than 1,024 characters does so each time it is evaluated, and so does a function with a name as long.
- New buffers and typed arrays, `resize`, sorts, key arrays, `toHex`, `toBase64`, case mapping, `split`, `RegExp.escape`, the pieces of
  a JSON text and each property of `defineProperties` ask `make_room`.
- A generator asks before its values and handlers are saved, and before they are put back; so does an async function. A call asks when
  its frame makes the stack of values grow, and `bind` for the arguments it keeps. A scope of more than 64 variables that
  closures use asks as well.
- Work that only reads (compiling a regexp or a text, matching) is done again, once, if it ran out of memory and a collection freed
  something. It is paid for again.

A pending "collect, then run this instruction again" would need fewer edits and is not sound here: operands are popped before the
work, natives have called script and written by the time they run out, and the fuel would have to be given back.

- The list of a call (`apply`, spread, a rest parameter) and the names of a `for-in` ask for the whole of it. Copies of an array and
  other loops that fill one ask every 64 elements for the next 64 (`add_i`, `add_made_i`, `room_each`), and so do `freeze`, `seal`, `toArray` of an iterator, `join` and the lists of a sort, an `arguments` object every 8.
- An element that gets attributes of its own makes properties of all that follow it, which asks for the room of each one.
- A collection that is due also runs between two promise jobs, as a job may run native code only (`run_jobs`).
- A request that a collection did not satisfy, or only just, is not a reason for the next one before a quarter of the room that was
  left beside what is asked for, and at least 2 KiB, is taken (`Heap::is_short`), unless what is really needed does not fit. A frame that is
  saved really takes what was asked for, so the next collection is not due before that (`Heap::will_take_frame`); it moves down
  and up with the frame when that is given back and saved again. Without that, small calls would each collect the whole
  heap when it is nearly full. The price is that a few KB above the lowest limit that works (up to about 10 with hundreds of
  arguments) a program can still fail, and that with 12 KB or less to spare small calls collect up to five times as often. A generator whose
  frame nearly fills the room collects at every third yield at most.
- That rule cannot see that something large has died since, so on every turn a native loop also asks for what this one turn takes,
  and that is a reason to collect however little the last collection gave (`last_room`), if 512 bytes were taken since. A loop that
  makes garbage collects often for it only where a turn or two is all that fits.
- A callback that is native as well (`list.forEach(Object)`), or the `next` of a built-in iterator, never gets to the interpreter, which
  would collect. So every call that native code makes asks for the room of a turn (`room_to_call`), and so does reading an
  element that is made for it, of a string or a `BigInt64Array` (`get_i`). Script could run at both, so the caller has rooted all it needs. What
  makes more in a turn asks for that itself: a property with its shape (`PROP_BYTES`), an element of `Promise.all`, the text of a long BigInt, the
  groups of a match and their names, a value that is stored as a BigInt.
- Most of these ask before every small thing, so where there is much room it is one comparison (`Budget::is_tight`).
- What the index of a `Map` or `Set` takes when it grows is known to the byte and taken at once, so it is a reason to collect only if it
  does not fit (`room_to_take`). A collection filled again and again with nothing dying is then no reason at all. It may take the room of the
  turn that follows, so a native loop asks for that again right after such a growth (`room_after_growth`), before it makes anything else.
- A weak collection gives the places of its dead entries back in the collection that finds them dead. They used to stay until half
  were dead, so that what was in use after a collection depended on when the ones before it ran. What finding the places of the live ones
  again costs is charged as far as the dead ones did not pay for it.

A few KB above the lowest limit, single limits can still fail: a request that comes less than 512 bytes after a collection does not
collect again. JSON text that does not fit is read once more after a collection, and paid for once more. `tests/limit_gaps.rs` runs one
program for each kind of native at every 1,500 bytes up to 36 KB above its lowest limit, after something large died unseen, and
`tests/limits_grow.rs` runs about 100 programs from the lowest limit that works and at
35 above it.

**The price of digits.** `toString(radix)` takes as many digits per division as fit in 32 bits, so the smallest radix no longer
costs 155 ns for each unit of fuel (15 to 35 now). A number of 20 digits or more may need exact arithmetic on up to 1,100 bits; it is charged
`100 + |binary exponent| / 6 + digits / 2` (at most 800 digits), in a literal, `Number()`, `parseFloat` and `JSON.parse` alike. That was up to
190 ns for each unit and is 50 at most.

## Generators on the frame stack

This replaces the 119-level limit described under "Known limit" (generators) and "Recursion caps". A generator that script resumes
now runs on the interpreter's own frame stack, like a call, so a chain of them is bounded by `MAX_FRAMES` (1000) and costs no native
stack. Deepest chain that works, measured on wasm32 (native gives the same numbers, since the limits are counters):

| pattern | before | now | QuickJS |
|---|---:|---:|---:|
| `yield*` to the next generator (also closed with `return`) | 119 | 998 | 454 |
| `for-of` over the next generator (also with a `throw` through it) | 119 | 998 | 907 |
| `for-of` left with `break` at the top | 59 | 998 | 442 |
| `g.next()` called by hand | 119 | 998 | 442 |
| array pattern, rest, spread, call spread | 118 to 119 | 998 | 907 |
| a function with a `for-of` over a generator that calls it (two frames a level) | 119 | 499 | 442 |
| bound function calling itself | wasm trap past 436 | 998 | 454 |
| `yield*` with `next` replaced by a script function | 39 | 40 | 218 |
| `Array.from` over the next generator | 119 | 120 | 408 |
| async generators, `yield*` or `for await` | 59 | 59 | 389 to 398 |

**`Ex::Switch`: a change of frames without a branch in the hot loop.** `run_loop` has no room for another branch ("Recursion caps"). So an
op that needs a generator to run does not call it. It fills in `Vm::switch` and returns `Err(Ex::Switch)`. That takes the path every
error of an op takes already: the pc is saved, `unwind` is called, and the loop goes on with the frame on top. `unwind` does what
`Vm::switch` says instead of looking for a handler: push the frame of a call or of a generator, or take a generator's frame off and
deliver what it gave. Only `call_at` and out-of-line ops give a switch; only `unwind` and `call_nested` take one. `call_nested` is how
natives call: it runs the switch in a nested loop, so nothing outside the interpreter ever sees one.

**Delivery.** The generator's frame is marked `FK_GEN`. When it yields, returns or throws, `gen_deliver` looks at the op the frame below
stopped at (`pc - 1`) and finishes it: `IterNext` pushes the value or jumps, `YieldStar` passes the result on, `DStep` sets its done flag,
`ArraySpread` and `DRest` append and run again, a close ignores the result, and anything else was a call and gets
`{ value, done }`. A result that goes down a chain of `yield*` is passed on in a loop, not by recursion. An exception from a generator
goes on to the frame below through `unwind` as it does through a call, except when that frame is closing an iterator because of an
earlier exception, which wins; that also holds when the close finds no frame left.

- `BodyDone` (it was `AsyncDone`) comes before every `Return` of a plain generator too, and ends an inline body, so `Return` is
  unchanged.
- Spread is now `GetIterator` and `ArraySpread` with the iterator on the stack, and a rest pattern makes its array first
  (`NewArray`, `DRest`), so that both can stop between two values.
- A bound script function called from script gets its frame on the frame stack. Before, `call_at` ran it in a nested loop that no
  counter saw: recursion through `f.bind(...)()` was a wasm trap.

**`return` completions.** Random generator programs compared with QuickJS turned up three older bugs, all in what the compiler emits
when a `return` leaves loops and `try` blocks; the build before this stage has them too.

1. The `return` a `yield` was resumed with left the operands of its expression on the stack (`f(1, yield x)`), so inside a loop
   `IterClose` looked at the wrong slot: the iterator was not closed, and one program panicked the engine. `DropOperands` now drops them.
2. A `return` at a `yield` inside an array pattern neither closed the pattern's iterator nor left its handler. The pattern is now an
   entry of the control stack (`Ctl::Pattern`).
3. A `return` that ran a `finally` left the cells of the loops it had left under the completion record. A `continue`, `break` or
   `return` in that block then used the wrong ones (`for (k in o) try { for (j in o) return 1 } finally { continue }` returned 1).
   They are dropped now, as for `break`.

The second fix makes 25 more test262 tests pass (`dstr/array-*-rtrn-close*`).

**Metering.** Fuel moves by one op per spread, per rest pattern, and per `return` of a generator that a native resumes, plus one for each value a
generator gives to a spread or rest (the op runs again). Everything else costs what it did: saving and restoring a frame is charged as
before, and a value that crosses a chain of `d` delegations costs fuel in proportion to `d`, which a test pins at 100, 200 and 400 levels.
Peak memory grows by the 16 bytes of each added op in the bytecode.

**Instructions.** `sieve`, `quicksort` and a few others use up to 0.7% more instructions, and none of it is work: in `run_loop` the counts of
adds, compares and calls are the same to within 100, and what grew is register moves, padding `nop`s and the
direction of some branches. Marking `yield_star` as not inlined in the previous build, and nothing else, moved `sieve` by the
same 0.6%. Taking the whole `YieldStar` arm out of line got part of it back.

**Not built.** Async generators keep the nested loop and their 59 levels: their queue of requests and the awaits in `yield*` and
`for await` are driven from natives. So do generators that a native resumes (`Array.from`, `Map`, iterator helpers, a `next`
called through a script function's `apply`), one or more of the 120 native levels each. All end in a catchable `RangeError`, also
when they recurse through a `sort` comparator, a getter, a `Proxy` trap or all three in turn (12 corpus cases, run on wasm32 too).
With the caps lifted, the probe traps no earlier than before on the twelve native recursions tried (202 to 417 levels now, 156 to
399 before).

**Tests.** `corpus/generator-frames.js` (148 cases, all agree with QuickJS, in the determinism list) and
`tests/generator_frames.rs` (15 tests: exact depths on a 2 MiB native stack, the error past them, fuel and memory running out at 460
points of deep chains, collections at every suspend, resume, `return` and `throw`, and the cases below). Beyond those, a build that
collects before every op gave the same results as the normal one on 1,187 programs, and 6,000 random generator programs agree with
QuickJS. `tests/recursion.rs` used a chain of 400 as "past the limit"; it uses 4,000 now.

**Differences from QuickJS, kept on purpose.** The depths above. A `return` at a `yield` in the pattern of a `for-of` head closes the pattern's
iterator and then the loop's; QuickJS closes only the first. When `next` itself throws inside a spread or `Array.from`, the iterator is not
closed; QuickJS closes it. A `throw` queued on an async generator that has finished rejects its promise; QuickJS drops the rejection.

## Small built-ins: error `cause` and `stack`, `groupBy`, `sumPrecise`, JSON source text, base64 and hex

- **Error `cause`.** `new Error(m, {cause})` and every native error constructor keep the cause; before, only
  `AggregateError` did.
- **`Error.prototype.stack`** is an accessor, as in the proposal and in QuickJS. The text is the names of
  up to ten running calls, innermost first (`    at f`), taken when the error is made. It has **no line
  numbers**, which QuickJS gives: compiled code keeps no source positions, and adding them changes the
  compiler and the size of all code. Each error now also pays for that one string.
- **`Error.isError`, `Object.groupBy`.** As specified. Grouping keeps its groups on the result object.
- **`Math.sumPrecise`** adds into an exact fixed-point integer in units of 2^-1074 and rounds once, so it is
  integer arithmetic and the same on every platform.
- **JSON.** A reviver gets a third argument whose `source` is the text of a primitive. The records behind
  it exist only when there is a reviver, count against the memory limit while they are used, and are given
  back afterwards. Each counts 224 bytes, measured with a counting allocator (`tests/text_memory.rs`). `JSON.rawJSON` and `isRawJSON` are in, and a reviver's result is stored through
  `[[DefineOwnProperty]]`, so a proxy put in by a reviver sees its traps.
- **`Uint8Array`** `fromBase64`, `fromHex`, `setFromBase64`, `setFromHex`, `toBase64`, `toHex`.

Checks: `corpus/small-builtins.js` (39 cases against QuickJS, in the native-vs-wasm32 check), which includes
every base64 text of up to five characters over six symbols in all three modes; `tests/small_builtins.rs`
(11 tests); and a unit test of the exact sum against hardware addition on over 150,000 pairs. test262: 151
more tests pass, none lost (93.97% of eligible). The fuel golden and both benchmark baselines were recorded again
because the realm grew; `bench/ir-baseline.json` was not.

Where QuickJS differs from the specification, pinned in `tests/small_builtins.rs`: `groupBy` calls back with
`this` undefined and closes the iterator on an error (the steps are quoted in test262), and a repeated name in
JSON has the source of its last value (no test262 case covers this one).

Not built: `Error.captureStackTrace` and `Error.stackTraceLimit` (not standard; QuickJS has both), and immutable
ArrayBuffers, which two of the `Uint8Array` tests need.

## Accessor methods of Annex B, and corrections in the library

- **Added:** `__defineGetter__`, `__defineSetter__`, `__lookupGetter__`, `__lookupSetter__`, and
  `Array.prototype[Symbol.unscopables]`, which `with` will need.
- **Digits just below a power of ten.** `toPrecision` and `toExponential` gave `1.000000000000000e-21` for
  `(1e-21).toPrecision(16)`; the double is just under 10^-21, and the nearest 16 digits are
  `9.999999999999999e-22`. The digit generator now tries the lower exponent when it lands exactly on a power
  of ten.
- **Array elements with attributes of their own.** Redefining one as a plain element changed its value but
  kept the old attributes, both in `Object.defineProperty` and in the array methods that build a result.
- **`class O extends Object`** ignores the argument of `super(x)`, as specified; it used to return `x`.
- **`Array.prototype.toString`** without a callable `join` uses the intrinsic `Object.prototype.toString`.
- **`new` on a proxy** that is revoked while its `prototype` is read is a TypeError.
- **test262 runner:** a test that must end by throwing `Test262Error` was judged failed when it did, because
  that class is not an Error and is reported by its text. It is now recognised. This changes the judging
  of tests that expect that class only.

Checks: `corpus/library-fixes.js` (18 cases against QuickJS, one of them every power of ten at six
precisions) and `tests/library_fixes.rs`.

Left for later, because it changes the compiler while `eval` and scopes are being built there: closing the
iterator of an array pattern when a generator is told to return at a `yield` inside the pattern (25 tests).

## Speed: strings, sorting, number text and property keys

`string-sort`, `text-processing` and `word-count` were the three workloads still above 2x QuickJS in instructions retired. They are
now at 1.13x, 1.57x and 1.13x, and nothing else got slower. What changed:

- **Short text lives in the string value** (`src/chars.rs`). Up to 22 Latin-1 units are stored inline; longer text is shared by
  reference count. A flat string is read by value, so it stays readable while the heap changes, and case conversion of ASCII text
  works on bytes. The cost model is computed from lengths and is the same as before.
- **Search is linear.** `indexOf` and `lastIndexOf` start with a plain search and hand over to a two-way search when too many
  comparisons are wasted. Before, 200,000 units searched for 100,000 took 7.7 seconds for 49,943 fuel; now it takes under 0.01
  seconds for the same fuel.
- **Atoms and shape keys use one bounded table** (`src/index.rs`). It is open-addressed and at most half full, and it becomes an
  ordered map when keys collide, so chosen keys cannot make a lookup quadratic. The heap also remembers the last string used as a
  key; a hit charges what a lookup charges, and a collection clears it.
- **Number text is written into a stack buffer**, with a direct path for integers up to 2^53. A number exactly halfway between two
  shortest candidates now prints the even digit, as QuickJS does: `2 ** -25` was `...313e-8` and is `...312e-8`.
- **The default sort compares a packed prefix** and reads the text only on a tie.
- **`global_get` raises its own ReferenceError**, so the interpreter loop keeps its registers. No arm was added to the loop.

**Instructions against QuickJS** (`node tools/irbench.mjs`, x86-64; the ratios use the total, `malloc` included):

| program | before (engine own) | after | change | ratio before | ratio after |
|---|---|---|---|---|---|
| `array-pipeline` | 387.5 M | 374.2 M | -3.4% | 1.45x | 1.40x |
| `binary-trees` | 1,193.9 M | 1,178.6 M | -1.3% | 1.33x | 1.31x |
| `closures` | 595.3 M | 573.4 M | -3.7% | 1.52x | 1.44x |
| `interpreter` | 1,047.0 M | 1,007.5 M | -3.8% | 1.50x | 1.44x |
| `matmul` | 220.6 M | 215.0 M | -2.5% | 1.58x | 1.53x |
| `nbody` | 1,748.9 M | 1,703.2 M | -2.6% | 1.53x | 1.49x |
| `objects-oop` | 781.3 M | 728.5 M | -6.8% | 1.53x | 1.42x |
| `quicksort` | 528.1 M | 491.5 M | -6.9% | 1.22x | 1.13x |
| `sieve` | 948.4 M | 938.3 M | -1.1% | 1.54x | 1.52x |
| `string-scan` | 200.2 M | 179.0 M | -10.6% | 1.70x | 1.02x |
| `string-sort` | 158.7 M | 97.9 M | -38.3% | 2.17x | 1.13x |
| `text-processing` | 341.6 M | 314.4 M | -8.0% | 2.05x | 1.57x |
| `tokenizer` | 538.7 M | 462.5 M | -14.2% | 1.64x | 1.27x |
| `word-count` | 453.4 M | 315.9 M | -30.3% | 2.02x | 1.13x |
| `dynamic-keys` | 222.7 M | 138.0 M | -38.1% | 3.36x | 1.36x |

Geometric mean over the 14 workloads: **1.61x to 1.33x** (`dynamic-keys` is in `bench/programs` and is not counted).
Merged with the later built-ins and built with Rust 1.101 it is 1.35x, which is what `bench/ir-baseline.json` now records.

**Fuel and memory.** Fuel and peak memory are identical on the 14 workloads and the seven programs. One charge
moves on purpose: when two strings tie on the prefix, a sort charges `copy_fuel` of the shorter length, where it charged one unit
per comparison whatever the length. That is zero below 16 units.

**Rooting.** `concat`, `normalize`, `padStart`, `padEnd`, `repeat`, `replace`, `replaceAll` and the `RegExp` constructor kept a
string handle while a later argument was converted, and `filter`, `find`, `findLast` and `Array.from` kept a value while user code
ran. A collection there was a stale-handle panic or, for `concat`, a wrong result. All are rooted now, and
`corpus/strings-rooting.js` collects inside each such conversion of the string and array built-ins (13 of its cases failed before).

**Deleting from large objects.** `delete` moved every later key and rebuilt the index, for one unit of fuel: 20,000 deletions took
4.2 seconds of CPU for about 400,000 fuel. In a private shape with an index, a deleted key now leaves a mark in its place, and the
marks are taken out when there are more of them than keys, or when they fill an index that has to grow. Each compaction is paid
for by as many calls as it moves keys, so the fuel stays what it was and the work is linear. A mark costs no memory in the model,
like the spare room of a list; there are never more marks than keys. Three more loops did work in proportion to a size for a
fixed charge and are bounded now: finding the child of a shape with many children (indexed, same fuel), listing the elements of an
array, a typed array or a `String` object (`copy_fuel` of the length), and the walk of `Object.setPrototypeOf` up a long chain (one
unit for every 16 objects). `tests/delete.rs` counts the keys moved, and `corpus/delete-large.js` compares what is left with QuickJS.
QuickJS keeps some elements past the end when `length` cuts a sparse array of a few hundred elements; this engine removes them all,
as the specification says.

## Scopes: `super()` in arrows, `let` without checks, parameters

**`super()` in an arrow function.** A derived constructor whose arrows (at any depth) call `super()` or read `this` keeps three
hidden variables in its scope: `%this`, in its dead zone until `super()` returns, `%nt` and `%func`. The arrow calls the parent
with them and initializes `%this`; a second `super()` finds it initialized and throws. A constructor without such an arrow
compiles as before. `corpus/super-arrow.js` compares it with QuickJS.

**`let` and `const` without needless checks.** A read or write of a frame-slot variable skips the dead-zone check when the
compiler can see that the declaration has run: it is earlier in the same function's code, and no jump goes from before it to after
it. Only a `switch` has such jumps (a `case` can skip a declaration in an earlier one), so each `case` starts by forgetting what
is known about the switch's scope. Captured variables are always checked, because a closure can run at any time. The unchecked
ops are those of `var`, so the fused forms apply: `for (let i = 0; i < n; i++) {}` costs 3 fuel per iteration, like `var`; it
was 11. `corpus/let-tdz.js` and `tests/let_tdz.rs` cover it.

**Name lookup in constant time.** The compiler and the free-name walk searched every open scope, and lists of `var` names, for
each name, so compile time grew with the square of the text. The compiler keeps an index from each name to the open scopes that
declare it, the walk counts the scopes that bind it, and the lists are sets that keep their order. `tests/scaling.rs` checks that
four times the text takes about four times the work.

**Parameters.** A list where a default can read its own parameter or a later one makes its parameters variables with a dead zone,
set from the frame's argument slots in order. The body gets a scope inside the parameters' only when one scope would show: when a
default reads a name that only the body declares, or a closure in a default reads one that both declare. Such a `var` starts with
the parameter's value. Every other function compiles as before. QuickJS copies parameters into the body's scope, so it differs
when a default's closure looks at a parameter the body then assigns (`tests/params_scope.rs`); `corpus/params-scope.js` has the
cases where the two agree. The other `var`s of the body are set to undefined when its scope opens, since their frame slots
held the temporaries of the parameters' patterns.

**Loop heads and `catch` patterns.** The right side of a `for (let x of ...)` or `for (let x in ...)` that reads a name the loop
declares, in itself, in a closure or through a direct `eval`, is compiled in a scope of its own where the names are in their dead
zone; it closes before the first iteration. The names of a pattern in a `catch` have a dead zone too, which QuickJS does not give
them; a plain `catch (e)` cannot be read early and stays a `var`.

**Global declarations.** The compiler hands over the global names a script declares, as for eval code, and the machine checks them
all before the script runs (`check_global_decls`): a script that cannot declare one of them declares none.
`corpus/global-decls.js` and `tests/global_decls.rs` cover it.

## Functions in blocks (Annex B.3.2)

In sloppy code a function declared in a block is also a variable of the function or script around the block, which old scripts rely
on: `if (x) { function f() {} } f()`. This was silently wrong (`typeof f` gave `"undefined"`). `free.rs` (`block_functions`) finds
the functions for which a `var` in their place would not be a SyntaxError: no block between, loop head, `catch` pattern or top
level declares the name with `let`, `const`, `class` or a block function. A parameter of the name and the `arguments` object keep
their value, and async functions and generators stay in the block. The variable starts undefined, and the declaration, when it is
evaluated, copies the block's value to it. At the top level a new cold op, `DeclBlockFn`, makes the global if the global scope allows
it and says whether it did; eval code uses the same op, or the variable or `%vars` object of the calling function. Code without such
a function compiles to the same ops: of 5,049 programs 61 changed, and every one of them declares a function in a block.

`corpus/annexb-functions.js` compares it with QuickJS; `tests/annexb_functions.rs` has the cases where QuickJS differs: it makes a
new function instead of copying the block's value, sets the variable for only one branch of an `if`, and throws where the
specification skips a name that is taken when the code is an `eval`. If `eval` code deletes the variable first, setting it makes it
again in the calling function, where QuickJS and V8 make a global. Two functions of one name in one block set the variable to the last, as browsers
do. In an arrow function `arguments` is a name like any other here, as in QuickJS and V8.

test262 `annexB/language`: 189 of 819 passed before this branch and 789 now, none lost. The other 30 were not about functions in blocks and pass now (see "Annex B in test262").

**Labelled functions** (B.3.1). `l: function f() {}` was never declared, silently. A label changes nothing now: such a function is
hoisted at the top of a function, script or `eval` text, and in a block it follows the rules above. The forms the grammar
forbids are SyntaxErrors, which some were not: after a label a generator, an async function or a class, and as the body of an `if`
or a loop a labelled function, a generator or an async function.

**Completion values.** `a: try { 9; break a } finally { 10 }` gave 10. A `finally` block that ends normally now leaves the value
that was there before it, so this gives 9 (`corpus/labels.js`).

## `eval`

**Indirect** (`vm/eval.rs`, `vm/compile_eval.rs`). The global function `eval` parses, compiles and runs its text through the
entry point that `Function` uses (`compile_text`), so text, tree, code and time are charged the same way and nothing in it is
new power for a script. The text compiles like a script with three differences: `let`, `const` and `class` (and everything, when
the text is strict) go in a scope of the text's own; `var` and function names come back to the machine as a list, which it checks
as a whole against the global scope before it creates any; and they are created deletable. It runs in a nested interpreter loop and
counts as native depth, so recursion through `eval` ends in a `RangeError`.

**Direct: the design.** `eval(...)` written as a call of the plain name must see the caller's variables by name, and sloppy text
can add variables to the calling function. The cost must fall only on functions that contain such a call.

1. *What is captured.* The free-name walk (`free.rs`) reports with the names a part of the program reads (`Reads`) three flags about
   the direct calls in it (`Evals`). `any` holds in every function around the call, so each scope that can see it puts all its
   variables in the heap, where running code can reach them; those accesses are always checked, so the elision of dead-zone checks
   does not apply. A walk that looks for the names of one scope stops looking for them there, since all are taken. `this` stops at
   the first function that is not an arrow, which then keeps `this`, `new.target`, `arguments` and (in a derived constructor) itself
   in its scope, exactly as it already does for an arrow that uses them. `own` stops at the function that contains the call.
2. *Compiling the text.* At a direct call the compiler records the scopes open there: each scope's names with their slots, and
   what each function around is (strict, arrow, the role a class gave it). When the call runs, the compiler is rebuilt in that
   state and the text is compiled as an arrow function at that place. Names, `this`, `super` and private names then resolve
   with the ordinary code, to ordinary `GetEnv` ops: there is no second kind of lookup. The parser is told what the
   surroundings allow (`ParseContext`). A record is shared by all the calls in its scope, and has the variables in the heap only.
   It keeps the private names in sight as ordered sets, one for each class, so a text looks up those it uses and passes no others.
   Every text pays 1 for each name in sight before it is parsed, one with a SyntaxError too, and 6 more when it is compiled.
3. *Variables a text adds.* A sloppy function with a direct call of its own has one more hidden variable, `%vars`: an object with no
   prototype, empty at first. A `var` or function of a sloppy text goes to the variable of that name if the function declares one, and
   otherwise becomes a property of `%vars`, so `delete` can remove it. A name used inside that function that none of its own scopes
   declare is looked up in `%vars` first and then outside, which takes a few existing ops (`In`, `GetProp`); an assignment looks before
   its right side is evaluated, as the specification orders it. The compiler keeps the open `%vars` objects in a list of their own
   (`Compiler::added`), so where there is none a name costs one look at an empty list. At the top level the variables are global, as for
   the indirect call.
4. *Conflicts.* A sloppy `var` that would pass a `let`, `const`, `class`, block function or parameter scope of the same name on its
   way out is a SyntaxError before anything runs. A `catch` parameter is the exception (Annex B).
5. *Parameters.* With default values, the body gets a scope of its own inside the parameters' when it matters: when a default
   reads a name that the body declares, or contains a closure over one, or when the function has a direct call. A call inside a
   default has a `%vars` outside the parameters. Parameters that a default can read too early have a dead zone.
6. *The call.* A call compiles as before, with one op before it (`Op::DirectEval`, run out of line by `rare_op`): when the
   callee is the intrinsic `eval`, the text runs and the ordinary call is skipped.

A function that no direct call can see compiles to the code it had before.

**Limits.** The record of a scope and the code of a text last until no function can use them (see "Dropped code") and count against the
memory limit; a run pays fuel for every name in sight, and 1 more for each 128 characters of a long one, since the compiler is put back in that state each time. At
most 1,000 scopes can be around one call. A running `eval` counts on the native stack like a callback (`stack::NATIVE_CALL`; a level
takes 4,096 bytes on wasm32), and its text is compiled with what is left, so recursion and text nested too deeply end in a `RangeError` a
script can catch (`corpus/determinism/eval-depth.js` looks for the limits at several depths, on both targets). `super` in the text works
in the methods of an object literal too: a literal with a method that calls `eval` keeps itself as their home object.

**Results.** `corpus/eval.js` has 193 cases, all in agreement with QuickJS, and so did 9,600 programs made at random from nested
evals, closures, blocks, `delete`, `typeof` and conflicting declarations. test262 `eval-code`: 339 of 342 pass and none fails; the
other three are `Unsupported` (two use `with`, one a construct in the text that is not built). Of 4,910 programs compared with the
commit before the direct call, only the 73 with a direct `eval` in their text differ in result, fuel, peak memory or number of
collections. The extra op costs the workloads at most 0.15% in instructions.

**Differences from QuickJS, kept on purpose** (`tests/eval.rs`): `var w;` in a text does not reset a `w` that an earlier text
added; an assignment decides which variable it writes before its right side runs an `eval` that adds a closer one; `var e = 2` in
a `catch (e)` writes the parameter and declares the function's `e`; class heritage and computed keys are strict; a write to a
`const` in its dead zone is a ReferenceError; the body of a function with default values shares the parameters; the name of a
function expression can be redeclared by a text; `const a; function a() {}` in one text is a SyntaxError; an empty `catch` clause
gives `undefined` as the completion value, not the value of the `try` block.

**Not as specified, like QuickJS.** A strict assignment to a variable that a text added, and that its own right side deletes, makes
the variable again instead of throwing a ReferenceError.

## Modules

Built in `syntax/module.rs`, `vm/compile_module.rs`, `vm/module.rs` and `vm/import_call.rs`: `import` and `export`, `import()`,
`import.meta`, top-level `await` and JSON modules. The engine is for third-party code, so the first question was what an import
can reach.

**What a script can reach.** A machine without modules rejects every `import()` with a TypeError. Otherwise the host gives a fixed
map from keys to sources before anything runs (`Vm::set_modules`, at most 1,000 entries of 1 MiB), and nothing else can be
imported: no callback runs in the host, and no name reaches it. An entry costs a script nothing until it is imported. Fuel and
memory are the machine's own, however many modules it loads; modules isolate nothing from each other or from scripts.

**Names.** One rule in the engine: a specifier that starts with `./` or `../` is joined to the directory of the importing module's
key, and climbing above the root fails. Anything else is looked up in the host's aliases and then used as it is. There is no
percent-decoding, case folding or guessing of extensions. Errors repeat the specifier as the script wrote it and never a key.
An `import()` belongs to the module whose text it is in, also inside `Function` and `eval` text made there.

**What the host decides.** `dynamic_import: false` makes `import()` reject, so that only what the first module needs can run;
a later `set_modules` adds modules but cannot turn it on again. If it comes between two runs, an `import()` that was called
before and has not started its module is rejected as well. An
entry is JavaScript or JSON; `with { type: 'json' }` must match it both ways, so that who writes a data file cannot have it run.
Any other attribute or type fails. `import.meta` is an empty object without a prototype, with a `url` only if the host wrote one.
A module that still waits when no job is left ends as `Outcome::Pending`. When a limit, or something the engine
does not support, stops a run, every module that had begun and was not done fails for good; one that had not begun can still run. If the host goes on with the machine, the next run
first rejects each `import()` that waits for one, with a RangeError that every later import gets as well, and so the `import()` whose
own job was stopped. A job can be what was stopped: the host is then told that, and not the result of the script that queued the job.
A script or module that the host starts and a limit stops while it is compiled or linked has run nothing, and stops no module.
A module may export a function called `then`, which `import()` calls as for any promise. If a limit stops that call, the
promise stays pending, like every promise that waits for such a call.

**How it works.** Loaded modules are records in a table, addressed by number, and live as long as the machine, with their code. Every walk over the
graph (loading, linking, `ResolveExport`, evaluation, waking the modules that wait) keeps its own stack, so a chain of 1,000
modules needs no native stack; each step costs fuel. `ResolveExport` can meet every name in every module, so what it keeps counts
as memory while it runs (96 bytes for a name in a module); the others keep no more than the modules count for already. The names of a module that a function inside it, another module or an `eval`
can see are in one scope object, which the linker makes; the body is a function over it, asynchronous if it has an `await`. An
imported name is a slot with a reference to the exporter's scope and slot, read by its own op (`Op::GetImport`) that checks the
dead zone every time. A module's error, from its syntax or from running it, is kept, and every later import gets the same value.
The steps that the specification attaches to promises are one native made at the first use, so a program without modules
does not pay for them.

**Cost.** Reading an imported name takes about 95 instructions more than reading a captured variable, since its op runs out of
line: a loop that only calls an imported function with an imported argument executes 21% more instructions.

**Results.** `corpus/modules/` has 80 programs, written as steps (`vm/steps.rs`), that agree with Node 22
(`tools/diff-modules.mjs`; the QuickJS build here has no module loader); `tests/modules.rs` has what Node cannot say. In test262
every test of `module-code` that is not skipped passes. `import-text` and `import-bytes` are skipped, as only JSON can be imported.
One `import()` test fails for good: it waits for the clock to move, and the engine's clock does not.

**Differences from V8, where the specification is clear:** a namespace lists its names by code unit, integers included; an
assignment through an object that inherits from a namespace fails; the failure of a module reaches those who wait for that module
before those who wait for its importers; `import * as x` with `export { x }` is the same as `export * as x from`, also where two
`export *` meet, which is the rule since 2025. QuickJS as shipped rejects `import('x')` with a ReferenceError, not a TypeError.

## Annex B in test262

The runner reads `test/annexB` by default too, and both baselines and the CI checkout have it: of 1,086 tests 42 are skipped (35
need an object like `document.all`, 7 a second realm). Of the other 1,044, 963 passed at first and all pass now. What was missing:

- **`escape` and `unescape`**, in `vm/uri.rs`.
- **`RegExp.$1` to `$9`, `input`, `lastMatch`, `lastParen`, `leftContext`, `rightContext`** and their short names, in
  `vm/regexp_statics.rs`. QuickJS has none of them. They follow the proposal "Legacy RegExp features": accessors that work on `RegExp`
  itself and on nothing else, and that throw after a match by an object of a subclass. The machine keeps the text of the last
  match and where the match and its groups were, and a property cuts its part out when it is read, so a match pays only for noting
  the places. The text stays alive until the next match. `compile` throws on an object of a subclass, as the proposal says.
- **`f() = 1`.** Sloppy code may assign to a call, also with `+=`, `++` and in the head of `for-in` and `for-of`: the call is made, and
  then it is a ReferenceError, before the right side runs. It is still a SyntaxError in strict code, in a destructuring
  pattern and with `&&=`, `||=` and `??=`. V8 accepts it in strict code as well; QuickJS never does.
- **`$262.evalScript`**, for the runner only. A host asks for it with `eval_script` in `vm/steps.rs`; no other script can reach it.

**Half of a surrogate pair in a source text** became U+FFFD, in text for `eval` and `Function`. Two tests that make a regular
expression of each of 65,536 units found it. A source text is still a list of characters, with the halves noted beside it
(`syntax/source.rs`, 8 bytes each in the memory model); strings, templates, regular expressions and `toString` give them back. Those two
tests get the fuel of the property escapes.

Also corrected: `exec` reads the program of the regular expression after it has converted `lastIndex`, which can run a script that
calls `compile`; the text of a built-in function leaves a name out that no function can have; and a long string that a
program ends with, gives to `JSON.stringify` or uses as a name asks for all the room it takes, escapes included.

`corpus/annexb-globals.js` compares what QuickJS has with it; `tests/annexb_legacy.rs` has the rest.

## Set methods

`union`, `intersection`, `difference`, `symmetricDifference`, `isSubsetOf`, `isSupersetOf` and `isDisjointFrom` are in
`vm/set_methods.rs`. test262's 186 tests of them, which were skipped, are run now and pass.

- **The other side** can be any object with a `size`, a `has` and a `keys`. A copy of the receiver is made at once and not
  value by value. The own iterator of a `Set` or a `Map` is walked without its `next` being called, so without an object for
  each value, which nothing can observe.
- **Memory.** The interpreter collects between instructions, and a method can go through many values within one. So every loop asks
  for room on the way, for the objects that `next` and `has` make and for the entries of the new set; the index asks when it
  grows, which only a value that is not there yet can cause, and so does the ordered index that takes over from it when keys collide.
  Both do it for `add` and `set` of every collection, and a `Map` or `Set` made from a list asks like the methods. A set
  that most values were taken out of is copied once more, without their places.
- **Where the receiver is changed by `has` or `keys`**, the specification says what happens, and V8 and QuickJS do something else in a
  few cases: `union` and `symmetricDifference` copy the receiver after `keys` was called, and `difference` asks `has` about every value
  of its copy. QuickJS also rejects a size between -1 and 0.

`corpus/set-methods.js` and `corpus/set-methods-random.js` have what QuickJS agrees with, and `tests/collections.rs` the rest and the limits.

Three things in older code came up on the way:

- **Colliding keys.** A search in the index of a `Map` or `Set` costs one fuel more for every 8 places that it goes from home, and a
  place whose key has the same hash counts for 3, as the keys are compared. Hardly any ordinary key lies that far, except one that is
  deleted and added again and again, whose old places stay until the index is made anew: a cache that does it with every read
  pays about a sixth more. Chosen keys went 128 places for nothing, up to 360 ns per fuel, and now about 30.
- **Deleted entries.** A walk passes over 8 of them for one fuel, no longer 32.
- **Transitions.** A shape with many transitions remembers the one that it last found away from its home in the index. Seven new names had moved the key of an object
  literal a few places from its home in the index of the empty shape, and `binary-trees` ran 3.3% more instructions. It is back where
  it was, whatever names there are.

## Explicit resource management

`using`, `await using`, `DisposableStack`, `AsyncDisposableStack`, `SuppressedError`, `Symbol.dispose` and `Symbol.asyncDispose`, and
the methods of those names on the iterator prototypes. test262's tests of them, which were skipped, are run now: 423 pass and
the other 7 need a second realm.

- **A scope with a `using`** is compiled like the block of a `try` with a `finally` (`vm/compile_dispose.rs`), so every way out of it
  works as it does there: the end, `break`, `return`, an exception, and `return()` of a generator. What there is to dispose is
  in an object that no script sees, in a frame slot of its own. It is made with the first resource, so `using x = null` costs
  no object. A scope without a `using` is compiled as before.
- **The disposal** is a loop of ordinary instructions: `Op::Dispose` gives the next method, `Op::Call` calls it, and `await using`
  awaits what it returned. So a disposal can be suspended, traced and metered like any other code.
- **`DisposableStack.prototype.dispose`** is a native loop over the same list. `disposeAsync` has to wait between two calls, so
  it is an async function in script, compiled when it is first called, whose one `await using` takes over the list of the stack.
- **Parsing.** `using` and `await using` start a declaration when a name follows on the same line. `using` is not allowed at the top level
  of a script, directly in a clause of a `switch`, or in the head of a `for-in`, and it takes names only, no patterns.

`corpus/using.js` has what QuickJS agrees with, and `tests/using.rs` the rest. QuickJS waits one turn of the job queue more than the
specification after an `await using` of `null` alone, and its `Iterator.prototype[Symbol.dispose]` returns what `return` returned, not
`undefined`.

## Speed: the loop, calls, caches and short ways

The 14 workloads went from 1.31x QuickJS to 0.90x in instructions, and from 1.50x to 0.88x in time on wasm32
(`docs/vs-quickjs.md`). Fuel, peak memory, collections and the heap fingerprint of a program are what they were, under any limit.
That is the rule for all of this: a shorter way does the whole step only when neither the fuel limit, nor the memory limit, nor
a collection is in the way. Otherwise it does nothing, and the long way stops where it always did.

- **One comparison per op.** The charge of an op and the question whether a collection is due are one test against `Budget::stop`,
  which is 0 from the moment a closer look is needed.
- **An op may do the next ones too** (`vm/fuse.rs`), for the fuel they cost together. The operand stack that other code sees is the
  same: a getter that such an op calls has its frame at the same height, as the height counts when the stack grows.
- **Property caches** (`vm/ic.rs`) remember the last two shapes of a site, a value found on the prototype chain, a method of a string,
  number or boolean, and a write that adds a property. The objects of a cached chain are watched: a change of their keys, flags or
  prototype moves `Heap::chain_epoch`, which ends all such entries. In the last epoch nothing is cached that depends on it.
- **Globals.** The cache of globals has a copy of the value. Every write to a slot of the global object goes through the few functions
  of `heap.rs` that write the copy as well, and a new, deleted or redefined key makes all entries stale.
- **Calls and closures.** A plain call pushes its frame on a short path, and so does a callback that is a script function. A new
  function gets its shape, slots and prototype object in one step.
- **Built-ins with a short way**: `push` and `pop` of one value on a plain dense array, `charCodeAt`, and `Math.floor`, `ceil`,
  `round`, `trunc`, `abs`, `sqrt`, `max` and `min` of numbers.

One answer changed: a second read of `Infinity` or `NaN` as a named property of a typed array found a property of that name on the prototype.
It is `undefined` now, as the specification says and as the first read was.

## What a host adds

A machine by itself has the language and nothing else, and answers the same on every run. Its owner can add, each on
its own:

- `Vm::overflow_text`, the message of the `RangeError` for calls and other recursion nested too deeply.
- `Vm::set_clock`, a function to ask for the time, and `Vm::seed_random_from_clock` (see `Date` and `Math` above).
- `Vm::install_host_globals` (`src/vm/host_globals.rs`): `performance` with `now` and `timeOrigin`, `queueMicrotask`,
  `atob` and `btoa`, with the attributes and answers they have in QuickJS-NG. `performance.now()` is the time since
  the globals were made, as the clock has it, so it goes back if the clock does. A microtask is a job like those of
  promises and takes its turn with them. There is no `DOMException`: a character that `atob` or `btoa` cannot take is
  an `Error` whose own `name`, `message` and `code` are those of the DOM's `InvalidCharacterError`.

A question to the clock costs 16 units of fuel, the text of `atob` and `btoa` is paid for as it is read, and what they
hold next to the heap counts as memory. `tests/host_globals.rs` has the cases, with a collection wherever one may run.

## Stops, sessions and a module for hosts

`engine/guest` serves the `qg_*` interface of `src/lib.rs` from this engine, as a second module that is not shipped. Without a host nothing
changed: results, fuel, peak memory and collections of every program are what they were.

- **The gate** (`budget/gate.rs`). A host can be asked every 5,000 units of fuel whether to stop, in natives and in the compiler as
  well. The same place compares the count of *turns*, loops and calls, with its limit: that is the step limit of the module. The
  instruction loop pays nothing for either, as the gate is one more point where it stops to look closer.
- **After a stop** (`vm/recover.rs`) the machine goes on. A stop leaves native code at any point, so `Vm::recover` empties what only the
  running program had, rejects the promises that nobody will settle any more, drops the jobs, and collects. It needs no memory, runs no
  script and asks nobody. 32 KB of the limit are given only to a program that finds the rest full, so it can let go of something.
- **Memory that is really there** (`budget/real.rs`). The limit is about counted bytes. A host whose own memory can end before that is
  asked before anything of 32 KB or more is made, and every 32 KB as the heap grows; without memory the program ends with `OutOfMemory`.
  What is smaller comes out of a block that the allocator of the module keeps aside. A host that is asked something can use memory
  itself, so what was there before a question is asked about once more after it.
- **Sessions** (`session.rs`, `vm/host.rs`) are the interface without the pointers: programs one after another, their results, the
  promises of `hostCall`, `hostSync`, `print`. A session that runs is out of the table, so nothing can reach it. What the host does to
  it from inside a function waits in one inbox, in order, until the function returns. All sessions share one native stack, whose depth is
  told to the host before each call and where a session inside another begins to count.
- **`engine/guest`** has the numbers and pointers, and with its allocator and the probe the only `unsafe` code. It is built with a stack
  of 1 MiB. A text that does not lie in memory is refused.

How it is tested: `tests/gate.rs`, `tests/recover.rs`, `tests/stops.rs` (a small run of `examples/stopfuzz`, which stops programs anywhere
and looks at the whole machine after it), `tests/host/`, and the module's own smoke, property and contract tests in `scripts/`, which
take the path of a module. `node tools/modules.mjs A.wasm B.wasm` compares the least memory limits and the times of two modules;
`docs/substitution-case.md` has the numbers.
