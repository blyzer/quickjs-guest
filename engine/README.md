# fabric-engine

The foundation of a Rust JavaScript engine meant to replace QuickJS in this repo.
The plan, the acceptance criteria and the milestone list are in
[`../docs/engine-plan.md`](../docs/engine-plan.md). This directory is **M0**: the
substrate, and the harnesses that measure it. It is its own Cargo workspace; the
shipped `fabric-guest.wasm` does not use it yet.

`#![forbid(unsafe_code)]` on the engine. The only unsafe code is in `probe/`, the
wasm export shim, and is not part of the engine.

## What is here

| Path | What |
|---|---|
| `src/arena.rs` | Generational arena: `Handle<T>` is an index plus a generation, so a stale handle is detected, never aliased. |
| `src/heap.rs` | Strings, objects and shapes in arenas; the atom table; accounting; a precise, non-moving mark and sweep collector with weak shape transitions. |
| `src/atom.rs` | Interned property names. Collected: an atom nobody names is freed, so untrusted keys cannot grow the table without bound. |
| `src/chars.rs` | Latin-1 or UTF-16 text, canonical (so equal text is equal representation); a fixed-seed hasher. |
| `src/shape.rs` | Hidden classes: transitions, an index past 8 keys, a private dictionary shape past 64. |
| `src/budget.rs` | Fuel and memory limits and counters. |
| `src/num.rs` | `Number::toString`, `StringToNumber`, array-index test. |
| `src/lang/` | A small evaluator so the harnesses have something to run. **Thrown away in M1.** |
| `src/bin/jsr.rs` | Run one script: `jsr -e '1 + 2'`, `jsr --json file.js`. |
| `src/bin/t262.rs` | test262 runner with a baseline ratchet. |
| `src/bin/ebench.rs` | Substrate and program benchmarks. |
| `tools/diff.mjs` | Differential runner against QuickJS. |
| `tools/determinism.mjs` | Native versus wasm32 determinism check. |
| `tools/check.sh` | All of the above in one command. |
| `bench/` | Benchmark programs, `bench.mjs`, and the recorded `baseline.json`. |
| `corpus/cases.js` | Hand-written differential cases. |
| `test262-sample/` | A tiny committed test262-shaped tree the runner is tested on. |
| `baselines/test262-passing.tsv` | The tests that must keep passing on the real suite. |
| `probe/` | The engine built as wasm32, for the determinism check and benchmarks. |

## Running it

```sh
cargo test                      # unit, heap, and runner tests
tools/check.sh                  # + determinism, differential corpus and operator matrix
TEST262=~/test262 tools/check.sh   # + the test262 ratchet
```

`tools/check.sh` needs `../fabric-guest.wasm` as the oracle (`scripts/build-wasm.sh`
at the repo root) and Node. The probe needs `rustup target add wasm32-unknown-unknown`.

Getting test262 (about 230 MB for the two directories used):

```sh
git clone --depth 1 --filter=blob:none --sparse https://github.com/tc39/test262
cd test262 && git sparse-checkout set harness test/language test/built-ins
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
constructs by count), `skip` (module code, or a feature that is out of scope on
purpose, listed in `t262.rs`), or `crash`. Timeouts are fuel, not wall clock, so a
run is reproducible. The ratchet exits 1 if a test that passed in the baseline
does not pass now; re-baseline deliberately when tests are added.

## Determinism and the cost model

Fuel and memory are *computed*, never measured: no clock, no `size_of`, no
allocator. Native x86-64 and wasm32 produce the same fuel, peak memory and heap
fingerprint for the same program (`tools/determinism.mjs` checks it). The constants:

| What | Cost |
|---|---|
| String cell | 24 + payload (1 byte per unit Latin-1, 2 per unit UTF-16); a rope node is 24 + 16 |
| Object cell | 32 + 16 per property slot |
| Shape | 48 + 8 per key + 24 per transition + 16 per hash-index entry |
| Atom | 24 + payload |
| Fuel, allocation | 1 + bytes / 64 |
| Fuel, copying or scanning | units / 16 |
| Fuel, evaluation | 1 per node; 1 per property-chain hop |

`Heap::recount()` sums the cells and must equal `budget.mem_used()`; the tests
check this after every collection.

## Collection

`Heap::collect(roots, atom_roots)` is the only way memory is freed, and the caller
names every root. Persistent roots (`add_root`) survive it, and so do permanent
atoms and the base shape. The M0 evaluator collects only at a statement start,
where its one live temporary is the completion value. M1 collects at allocation
sites and will need a shadow stack of roots (see the plan).

## Limits of the M0 evaluator

No prototypes, functions, arrays, `new`, `try`, regular expressions, template
literals, BigInt or destructuring. Each is reported as `unsupported`, never
guessed. `use strict` affects assignment to undeclared names, read-only
properties, and the early errors for strict-only reserved words.
