# Replacing QuickJS with the engine: what the evidence supports

For the owner of omp-fabric, who has to decide whether `engine/` should replace QuickJS-NG in
`fabric-guest.wasm`. omp-fabric does not load that module today: see "What omp-fabric runs today".
Unless a section says otherwise, every number is in `docs/vs-quickjs.md` (the two newest sections) with
the commands that produced it. Measured on 27 December 2026, after PR #62; size measured again after the module's Rust front end was removed, and speed on 28 December. The module of the engine (gate 0) was built and measured on 28 December as well. QuickJS here means QuickJS-NG.

## The answer today

**Not yet.** The engine now serves the module's `qg_*` interface, as a second module that is not shipped
(`scripts/build-engine-wasm.sh`), and passes the module's smoke, property and contract tests: see "The module on the
engine". But its wasm module is larger than the size bar allows, it needs 2.2 to 2.6 times QuickJS's memory, it lacks
features QuickJS has, snapshots are not built, and the speed bar has not been measured on a quiet machine.

## What omp-fabric runs today

`blyzer/omp-fabric` (read at `2ed0d47`) runs its programs on `quickjs-emscripten` 0.32, which builds the
original QuickJS (2025-09-13), not QuickJS-NG and not this repository's module. So the baseline that
matters to it is that build.

omp-fabric is an OMP extension and runs on **Bun** (OMP requires it, and omp-fabric's own tests run under
`bun --bun`). Measured by replaying what six of its test files send to the sandbox: the 82 runs that
complete (failures, timeouts and limit cases are not recorded), each with its 55 KB setup script and the
host's replies, on a new context each time. All three engines are wasm32 in one process, best of 7, three
runs each on the shared VM.

| | `quickjs-emscripten` | `fabric-guest.wasm` | `engine/` |
|---|---|---|---|
| **Bun 1.4.4**: median time per program | 4.8 to 4.9 ms | 4.2 ms | 6.9 to 7.0 ms |
| **Bun**: geometric mean of time against `quickjs-emscripten` | 1.00 | 0.86 to 0.87 | 1.42 |
| Node 22: median time per program | 5.7 ms | 4.2 ms | 6.9 to 7.0 ms |
| Node: geometric mean of time against `quickjs-emscripten` | 1.00 | 0.71 to 0.72 | 1.18 to 1.19 |
| Wasm size | 503 KB | 1,099 KB | 3,077 KB |

* 81 programs give the same result on all three, and the recorded one. The other measures how deep
  recursion goes, where the three differ.
* **Nearly all the sandbox time is spent before the program runs**: context, stand-in host and setup script
  take a median 95% to 97% of each replayed program, under both runtimes. These programs are very short
  (median 3 lines). omp-fabric also type-checks each program before the sandbox sees it, and runs real
  tools; neither is measured here, so this is not 95% of a real call.
* Against this baseline the engine is slower, and 6.1 times the size as built. The builds are not alike
  (the probe is built for speed, the module for size, and the probe keeps its symbol names); without
  custom sections it is 5.7 times.

Limits: these are test programs, not sessions from use. The host is a JavaScript stand-in inside each
engine, so the cost of real host calls is left out.

To reproduce, with a built module and probe (see `docs/vs-quickjs.md`):

```sh
rm -rf /tmp/omp /tmp/records.jsonl
cp -r <omp-fabric> /tmp/omp && (cd /tmp/omp && npm install --ignore-scripts --legacy-peer-deps)
node engine/bench/omp-fabric/record.mjs /tmp/omp
(cd /tmp/omp && OMP_RECORD=/tmp/records.jsonl npx vitest run tests/quickjs-runtime.test.ts \
  tests/omp-shorthand.test.ts tests/judge-helpers.test.ts tests/guest-proxy-enumeration.test.ts \
  tests/guest-web-globals.test.ts tests/guest-globals.test.ts)
bun engine/bench/omp-fabric/replay.mjs /tmp/records.jsonl /tmp/omp fabric-guest.wasm \
  engine/probe/target/wasm32-unknown-unknown/release/fabric_engine_probe.wasm
```

## The plan's own criteria, against measurement

| Criterion (`docs/engine-plan.md`) | Bar | Measured | Verdict |
|---|---|---|---|
| Conformance | at least QuickJS's test262 pass rate, same revision | without the features `t262` skips 99.68% against 99.64%; with every feature 87.55% against 88.98% | **met only without the skipped features** |
| Speed | within 2x of QuickJS on a fixed set | wall time 0.95x ± 0.03 on 20 programs, including `JSON`, `RegExp`, class and `Promise` ones, worst 1.78x; 0.91x in instructions retired (28 December 2026) | met on this machine, which is shared and cannot settle it |
| Size | within 1.5x of QuickJS's wasm | 2.80x raw, 2.50x gzip | **not met** |
| Determinism | same result, fuel and heap on any platform | 6,352 of 6,352 corpus programs identical native vs wasm32 (result, fuel, peak memory, collections); arm64 and wasm64 jobs green in CI | met |
| Exact resource control | fuel per instruction and allocation, depth as a counter | reviews of fuel, memory and rooting are complete and their findings fixed (#42 and the metering of the compiler, #44; internal reviews, not an outside audit). The known limits are in `docs/engine-plan.md`, among them that just above the lowest memory limit that works a program can still fail at a higher one, so the peak memory a program reported is not a limit it is sure to fit in (up to about 1 MB more was needed in one case) | met, with those limits |
| Safety | core is `forbid(unsafe_code)` | the engine crate forbids it, in 62,466 lines; the wasm boundary (`probe/`) has 3 `unsafe` blocks. QuickJS's core is 72,613 lines of C | met |
| Snapshots | whole heap, booted realm, serializes and restores | not built (M5) | not met, nothing to measure |
| Memory (not in the plan) | none set | 2.22x QuickJS's linear memory on 14 programs, 2.58x on 6 library programs; 7.9x on the worst, `string-scan` | needs a bar |

## Why the owner might accept it

1. **Determinism is a product feature QuickJS does not have.** Same fuel, same peak memory and same
   collection count on x86-64, arm64 and wasm is checked in CI on every change to the engine.
2. **Metering is exact**: a unit of fuel for each instruction and allocation. The module now has a step
   limit for QuickJS scripts, but it counts in blocks of 10,000 and does not bound time spent inside
   built-in functions.
3. **The engine core has no `unsafe`**, in a module that runs untrusted guest code.
4. **Coverage and speed have both moved a long way**: from 25% of test262 and 2.10x to 87% with every feature (99.7% without the skipped ones) and 1.4x.
   (The speed figures, then and now, come from different shared machines and program sets, so only their direction is comparable.)

## What blocks the switch

| Blocker | Evidence | What it takes |
|---|---|---|
| **A host's session limits** | A program needs 1.4 to 3.8 times the session limit it needs today, one of them 17 times, and nobody has run the second module in a real host yet | Try it with a host and its own limits; errors have no file or line yet |
| **Missing features** | `Atomics`, `SharedArrayBuffer`, more than one realm, `caller`, text and bytes imports: none pass | Build them, or decide which omp-fabric does not need |
| **Size** | 3.08 MB against 1.10 MB raw | Find what takes the space, or change the bar deliberately |
| **Memory** | 2.22x total linear memory on 14 programs and 2.58x on the 6 library programs; `string-scan` 7.9x, `text-processing` 3.4x, `tokenizer` 3.2x | Ropes for string concatenation, then measure the host footprint again |
| **Speed evidence** | QuickJS's own time for a program spans a median 7% from fastest to slowest run, 64% at most | Measure on a quiet bare-metal machine |
| **Snapshots** | not built | A thin end-to-end slice (serialize, restore, run), if the owner counts them as a reason to switch |

## Gates for deciding to switch

0. The engine serves the module's `qg_*` interface, with `hostCall` and `hostSync`, and passes the
   module's smoke and property tests. **Met** on 28 December 2026: see the next section.
1. test262 pass rate at or above QuickJS's on the same revision and rules, with module tests included
   and every gap listed (today 87.55% against 88.98% with every feature).
2. Geometric mean at or below 2.0x and no program above 3.0x, on a quiet machine, on `bench/workloads`
   and `bench/library` together (today 0.95x and 1.78x on a shared machine; as modules 1.02x and 1.99x).
3. Total linear memory at or below 1.5x QuickJS (today 2.22x).
4. Wasm size at or below 1.5x QuickJS (today 2.80x raw).
5. Determinism, exact fuel and `forbid(unsafe_code)` checks stay green, and no open finding of the
   review of limits and rooting.
6. A snapshot round trip works on a booted realm, if the owner counts snapshots as a reason to switch.

## The module on the engine (gate 0)

`engine/guest` builds `fabric-engine-guest.wasm`, with the exports and imports of `fabric-guest.wasm`. Node 22:

* `scripts/smoke.mjs` passes, and so do the nine properties of `scripts/properties`, with 100 and with 1,000 runs each.
* `scripts/contract` has 350 cases whose answers were recorded from the shipped module. 338 are the same. The other 12 are listed
  with a reason in `scripts/contract/engine-3.txt`, and 33 more cases say what only this module promises. CI runs all of it.
* Random hostile programs, with a host that settles, sets values, runs and frees sessions from inside every import, at session limits of
  8, 16 and 64 MB and memories of 14 to 64 MB: about 780,000 programs, 830,000 more inside of them, and no instance trapped.
* The file has 3,096,951 bytes with Rust 1.101, 984,707 with gzip: 2.82 times the shipped one.

The least memory limit of a session at which each benchmark program still gives its result, in KiB, and the time with plenty of memory, in
milliseconds (medians of 9 runs, and of three such measurements, taking turns on the shared machine; `node engine/tools/modules.mjs fabric-guest.wasm
fabric-engine-guest.wasm`):

| Program | shipped, KiB | engine, KiB | ratio | shipped, ms | engine, ms | ratio |
|---|---|---|---|---|---|---|
| array-pipeline | 1,556 | 3,046 | 1.96 | 28.2 | 30.6 | 1.15 |
| binary-trees | 4,801 | 12,321 | 2.57 | 93.8 | 100.5 | 1.07 |
| closures | 166 | 570 | 3.43 | 40.8 | 41.6 | 1.06 |
| interpreter | 169 | 618 | 3.66 | 69.9 | 60.2 | 0.86 |
| matmul | 261 | 743 | 2.85 | 19.2 | 11.2 | 0.58 |
| nbody | 165 | 628 | 3.81 | 115.2 | 95.4 | 0.83 |
| objects-oop | 1,788 | 4,456 | 2.49 | 44.0 | 47.0 | 1.05 |
| quicksort | 478 | 1,015 | 2.12 | 46.0 | 32.8 | 0.70 |
| sieve | 3,803 | 6,794 | 1.79 | 78.0 | 69.3 | 0.87 |
| string-scan | 221 | 3,717 | 16.82 | 21.1 | 17.7 | 0.84 |
| string-sort | 1,125 | 1,762 | 1.57 | 11.3 | 11.5 | 1.02 |
| text-processing | 4,759 | 8,896 | 1.87 | 23.2 | 33.6 | 1.48 |
| tokenizer | 535 | 1,777 | 3.32 | 33.5 | 32.3 | 0.97 |
| word-count | 344 | 869 | 2.53 | 31.8 | 31.9 | 1.01 |
| async-await | 166 | 580 | 3.49 | 87.8 | 94.4 | 1.02 |
| classes | 216 | 679 | 3.14 | 25.2 | 35.7 | 1.42 |
| json-roundtrip | 415 | 916 | 2.21 | 66.2 | 47.3 | 0.72 |
| promise-chain | 1,095 | 1,530 | 1.40 | 152.4 | 191.8 | 1.25 |
| regexp-replace | 788 | 1,464 | 1.86 | 54.8 | 109.0 | 1.99 |
| regexp-scan | 431 | 1,594 | 3.70 | 83.7 | 107.5 | 1.30 |
| geometric mean | | | 2.75 | | | 1.02 |

An empty session is most of the least limit of the small programs: the engine counts about 570 KiB for one. `string-scan` reads
a string that it has put together piece by piece, and the engine keeps the pieces until then.

## Decision for the owner

* **Switch now:** not supported by the evidence.
* **Worth looking into, whatever is decided about the engine:** the cost of the setup script. It cannot
  simply be loaded once into a context that is reused: omp-fabric promises a new context for each execution,
  and the script keeps state for the call it serves. It would take a snapshot or precompiled bytecode (I
  know of no interface for either in `quickjs-emscripten`), or a context prepared before the call arrives.
  The most there is to gain is a few milliseconds a call. None of this has been tried.
* **Keep QuickJS in production and finish the engine behind the gates above:** supported. The language
  work is mostly done and the host interface is built; size and memory are not where they have to be.
* **Stop:** supported only if determinism, metering and `unsafe`-free code are not worth the remaining
  cost to the product.

## What this does not establish

One shared 2.1 GHz Xeon VM, Node 22 (and Bun 1.4.4 for the omp-fabric replay only). No quiet machine. The speed of ES modules is not measured. Snapshots are
unmeasured because they do not exist. omp-fabric's workload is its test programs, not recorded use. I did not count vulnerabilities in either engine.
