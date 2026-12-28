# fabric-engine

The foundation of a Rust JavaScript engine meant to replace QuickJS in this repo.
The plan, the acceptance criteria and the milestone list are in
[`../docs/engine-plan.md`](../docs/engine-plan.md). This directory is **M0**: the
substrate, and the harnesses that measure it. It is its own Cargo workspace; the
shipped `fabric-guest.wasm` does not use it yet.

`#![forbid(unsafe_code)]` on the engine. The only unsafe code is at the wasm
boundary, in `probe/` and `guest/`, and is not part of the engine.

## What is here

| Path | What |
|---|---|
| `src/arena.rs` | Generational arena: `Handle<T>` is an index plus a generation, so a stale handle is detected, never aliased. |
| `src/heap.rs` | Strings, objects and shapes in arenas; the atom table; accounting; a precise, non-moving mark and sweep collector with weak shape transitions. |
| `src/atom.rs` | Interned property names. Collected: an atom nobody names is freed, so untrusted keys cannot grow the table without bound. |
| `src/chars.rs` | Latin-1 or UTF-16 text, canonical (so equal text is equal representation); a fixed-seed hasher. |
| `src/shape.rs` | Hidden classes: transitions, an index past 8 keys, a private dictionary shape past 64. |
| `src/budget.rs` | Fuel and memory limits and counters. |
| `src/session.rs`, `src/vm/host.rs` | Programs of a host one after another, with `hostCall`, `hostSync` and `print`. |
| `src/num.rs` | `Number::toString`, `StringToNumber`, array-index test. |
| `src/vm/units.rs` | The compiled code of each text: loaded, collected and freed as a whole. |
| `src/lang/` | A small evaluator so the harnesses have something to run. **Thrown away in M1.** |
| `src/bin/jsr.rs` | Run one script: `jsr -e '1 + 2'`, `jsr --json file.js`. |
| `src/bin/t262.rs` | test262 runner with a baseline ratchet. |
| `src/bin/ebench.rs` | Substrate and program benchmarks. |
| `tools/diff.mjs` | Differential runner against QuickJS. |
| `tools/diff-modules.mjs` | The same for modules (`corpus/modules/`), against Node. |
| `tools/determinism.mjs` | Native versus wasm32 determinism check. |
| `tools/stress-gc.mjs` | The corpus with a collection at every instruction, compared with a normal run. |
| `tools/check.sh` | All of the above in one command. |
| `bench/` | Benchmark programs, `bench.mjs`, and the recorded `baseline.json`. |
| `corpus/cases.js` | Hand-written differential cases. |
| `test262-sample/` | A tiny committed test262-shaped tree the runner is tested on. |
| `baselines/test262-passing.tsv` | The tests that must keep passing on the real suite. |
| `guest/` | The engine behind the module's `qg_*` interface (`../scripts/build-engine-wasm.sh`). Not shipped. |
| `tools/modules.mjs` | Least memory limits and times of two modules with that interface, side by side. |
| `probe/` | The engine built as wasm32, for the determinism check and benchmarks. |

## Running it

```sh
cargo test                      # unit, heap, and runner tests
tools/check.sh                  # + determinism, differential corpus and operator matrix
TEST262=~/test262 tools/check.sh   # + the test262 ratchet
```

CI runs the same checks (the `differential` and `test262` jobs in `.github/workflows/engine.yml`), so a pull request fails on a
mismatch against QuickJS or a test262 regression. `tools/check.sh` is for running them before you push.

`tools/check.sh` needs `../fabric-guest.wasm` as the oracle (`scripts/build-wasm.sh`
at the repo root) and Node. The probe needs `rustup target add wasm32-unknown-unknown`.

Getting test262 (about 235 MB for the three directories used):

```sh
git clone --depth 1 --filter=blob:none --sparse https://github.com/tc39/test262
cd test262 && git sparse-checkout set harness test/language test/built-ins test/annexB
```

```sh
cargo build --release
./target/release/t262 ~/test262                       # report
./target/release/t262 --verbose ~/test262 language/literals
./target/release/t262 --baseline baselines/test262-passing.tsv ~/test262   # ratchet
./target/release/t262 --passing-only --save baselines/test262-passing.tsv ~/test262  # re-baseline
```

A test is `pass`, `fail` (ran and was wrong, or hit a limit), `unsupported` (uses
something not implemented: this is the fall-through rate, and the report lists the
constructs by count), `skip` (a feature that is out of scope on
purpose, listed in `t262.rs`), or `crash`. Timeouts are fuel, not wall clock, so a
run is reproducible. The ratchet exits 1 if a test that passed in the baseline
does not pass now; re-baseline deliberately when tests are added.

## Determinism and the cost model

Fuel and memory are *computed*, never measured: no clock, no `size_of`, no
allocator. Native x86-64 and wasm32 produce the same fuel, peak memory and heap
fingerprint for the same program (`tools/determinism.mjs` checks it). The constants:

| What | Cost |
|---|---|
| Memory | fixed prices, listed under "What memory counts" in `docs/engine-plan.md` |
| Fuel, allocation | 1 + bytes / 64 |
| Fuel, copying or scanning | units / 16 |
| Fuel, evaluation | 1 per node; 1 per property-chain hop |

`Heap::recount()` sums the cells and must equal `budget.mem_used()`; the tests
check this after every collection.

## Collection

`Heap::collect(roots, atom_roots)` is the only way memory is freed, and the caller
names every root. Persistent roots (`add_root`) survive it, and so do permanent
atoms, the base shape, code that runs and the code of modules. The bytecode interpreter's value stack is the root set:
it collects at an instruction boundary, never inside a native, and a native that
calls back into script keeps its live values on the stack or in `temp_roots`.

That stack counts as memory once it holds more than 16,384 values: 32 bytes for each place, in steps that double
(`stack_room` in `src/vm/interp.rs`), until a collection finds it shallow again.

## The interpreter and its limits

`src/vm/` compiles the AST to stack bytecode and runs it: locals are frame slots,
captured variables live in heap scopes, `finally` uses completion records, and JS
calls never recurse natively (call depth is a counter). Built: arrows, template literals, default and
rest parameters, destructuring, spread, iterators and `for-of`, generators (`function*`, `yield`, `yield*`,
generator methods), `Promise` with a job queue, `async` functions and `await`, async generators and `for await`,
BigInt, regular expressions (including the `v` flag and `\p{...}`), and classes (constructors, methods, accessors,
static members, `extends` and `super`, public and private instance and static fields, private methods and accessors,
`#x in o`, `static { }` blocks, `new.target`), and `Proxy` (all thirteen traps with their invariants, and
`Proxy.revocable`), optional chaining and tagged templates, the `Iterator` global with its helpers, and `WeakRef` and
`FinalizationRegistry` (deterministic: a target dies in the first collection after it became unreachable, and a callback runs
as a job after that; `docs/engine-plan.md`).
Also built: `using` and `await using` with `DisposableStack`, `AsyncDisposableStack` and `SuppressedError`, `eval`, direct and
indirect, `with`, and modules: `import` and `export`, `import()`, `import.meta`, top-level
`await` and JSON modules, all from a fixed map that the host gives (`docs/engine-plan.md`).
Not built yet, and reported as `unsupported` instead of guessed: part of the standard library (`Object`, `Function`, `Array`, `Symbol`, `String`, `Number`, `Boolean`, `Math`, `Date`,
`JSON`, `Reflect`, `Proxy`, `Map`, `Set`, `WeakMap`, `WeakSet`, `WeakRef`, `FinalizationRegistry`, `Promise`, `RegExp`, `BigInt`, typed arrays including `BigInt64Array`, `BigUint64Array` and `Float16Array`,
the `arguments` object, the `Iterator` helpers and the `Error` family exist; the rest do not). The outcome of a script is its
last value, taken before the queued jobs run: a promise is not awaited. The M0 evaluator in
`src/lang/` is kept only for its `Limits`, `Outcome` and `Report` types and will be
retired. `use strict` affects assignment to undeclared names, read-only
properties, and the early errors for strict-only reserved words.
