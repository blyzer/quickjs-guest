# Replacing QuickJS with the engine: what the evidence supports

For the owner of omp-fabric, who has to decide whether `engine/` should replace QuickJS-NG in
`fabric-guest.wasm`. omp-fabric does not load that module today: see "What omp-fabric runs today".
Unless a section says otherwise, every number is in `docs/vs-quickjs.md` ("Current measurements") with
the commands that produced it. Measured on 27 December 2026, after PR #62; size measured again after the module's Rust front end was removed. QuickJS here means QuickJS-NG.

## The answer today

**Not yet.** The engine has no host interface: `hostCall`, `hostSync` and the module's `qg_*` exports are
not built for it, so it cannot take QuickJS's place in the module at all. Beyond that, its wasm module is
larger than the size bar allows, it needs 2.2 to 2.6 times QuickJS's memory, it lacks features QuickJS has,
snapshots are not built, and the speed bar has not been measured on a quiet machine.

## What omp-fabric runs today

`blyzer/omp-fabric` (read at `2ed0d47`) runs its programs on `quickjs-emscripten` 0.32, which builds the
original QuickJS (2025-09-13), not QuickJS-NG and not this repository's module. So the baseline that
matters to it is that build.

Measured by replaying what six of its test files send to the sandbox: the 82 programs that complete,
each with its 55 KB setup script and the host's replies, on a new context each time. All three engines are
wasm32 in one Node 22 process, best of 7, three runs on the shared VM.

| | `quickjs-emscripten` | `fabric-guest.wasm` | `engine/` |
|---|---|---|---|
| Median time per program | 6.2 to 6.7 ms | 4.5 to 4.6 ms | 7.4 to 7.6 ms |
| Geometric mean of time against `quickjs-emscripten` | 1.00 | 0.71 to 0.72 | 1.18 to 1.19 |
| Context and setup script, no program | 6.6 to 9.6 ms | 4.2 to 5.7 ms | 6.9 to 9.3 ms |
| Empty context | 0.2 ms | 0.2 ms | 0.3 to 0.4 ms |
| Wasm size | 503 KB | 1,099 KB | 3,077 KB |

* 81 programs give the same result on all three, and the recorded one. The other measures how deep
  recursion goes, where the three differ.
* Most of a call is loading the setup script, not running the program. Doing that once (a snapshot, or
  precompiled bytecode) would likely matter more than the choice of engine. Neither has been tried.
* Against this baseline the engine is slower and 6.1 times the size.

Limits: these are test programs (median 7 lines), not sessions from use. The host is a JavaScript
stand-in inside each engine, so the cost of real host calls is left out.

To reproduce, with a built module and probe (see `docs/vs-quickjs.md`):

```sh
cp -r <omp-fabric> /tmp/omp && (cd /tmp/omp && npm install --ignore-scripts --legacy-peer-deps)
node engine/bench/omp-fabric/record.mjs /tmp/omp
(cd /tmp/omp && OMP_RECORD=/tmp/records.jsonl npx vitest run tests/quickjs-runtime.test.ts \
  tests/omp-shorthand.test.ts tests/judge-helpers.test.ts tests/guest-proxy-enumeration.test.ts \
  tests/guest-web-globals.test.ts tests/guest-globals.test.ts)
node engine/bench/omp-fabric/replay.mjs /tmp/records.jsonl /tmp/omp fabric-guest.wasm \
  engine/probe/target/wasm32-unknown-unknown/release/fabric_engine_probe.wasm
```

## The plan's own criteria, against measurement

| Criterion (`docs/engine-plan.md`) | Bar | Measured | Verdict |
|---|---|---|---|
| Conformance | at least QuickJS's test262 pass rate, same revision | without the features `t262` skips 99.68% against 99.64%; with every feature 86.80% against 88.98% | **met only without the skipped features** |
| Speed | within 2x of QuickJS on a fixed set | wall time 1.44x ± 0.02 on 20 programs, including `JSON`, `RegExp`, class and `Promise` ones, worst 2.19x; 1.23x in instructions retired | met on this machine, which is shared and cannot settle it |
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
| **No host interface** | The engine's only wasm exports are test probes. `docs/engine-plan.md` keeps the current `qg_*` exports and makes `hostCall` and `hostSync` journaled effects | Build it, run the module's own tests against it, then measure size and speed again |
| **Missing features** | `Atomics`, `SharedArrayBuffer`, more than one realm, `caller`, text and bytes imports: none pass. Explicit resource management: 68 of 430 against 427 | Build them, or decide which omp-fabric does not need |
| **Size** | 3.08 MB against 1.10 MB raw | Find what takes the space, or change the bar deliberately |
| **Memory** | 2.22x total linear memory on 14 programs and 2.58x on the 6 library programs; `string-scan` 7.9x, `text-processing` 3.4x, `tokenizer` 3.2x | Ropes for string concatenation, then measure the host footprint again |
| **Speed evidence** | QuickJS's own time for a program spans a median 7% from fastest to slowest run, 64% at most | Measure on a quiet bare-metal machine |
| **Snapshots** | not built | A thin end-to-end slice (serialize, restore, run), if the owner counts them as a reason to switch |

## Gates for deciding to switch

0. The engine serves the module's `qg_*` interface, with `hostCall` and `hostSync`, and passes the
   module's smoke and property tests.
1. test262 pass rate at or above QuickJS's on the same revision and rules, with module tests included
   and every gap listed (today 86.80% against 88.98% with every feature).
2. Geometric mean at or below 2.0x and no program above 3.0x, on a quiet machine, on `bench/workloads`
   and `bench/library` together (today 1.44x and 2.19x on a shared machine).
3. Total linear memory at or below 1.5x QuickJS (today 2.22x).
4. Wasm size at or below 1.5x QuickJS (today 2.80x raw).
5. Determinism, exact fuel and `forbid(unsafe_code)` checks stay green, and no open finding of the
   review of limits and rooting.
6. A snapshot round trip works on a booted realm, if the owner counts snapshots as a reason to switch.

## Decision for the owner

* **Switch now:** not supported by the evidence.
* **First, whatever is decided about the engine:** try loading omp-fabric's setup script once instead of on
  every call.
* **Keep QuickJS in production and finish the engine behind the gates above:** supported. The language
  work is mostly done; the host interface, size and memory are not.
* **Stop:** supported only if determinism, metering and `unsafe`-free code are not worth the remaining
  cost to the product.

## What this does not establish

One shared 2.1 GHz Xeon VM, Node 22. No quiet machine. The speed of ES modules is not measured. Snapshots are
unmeasured because they do not exist. omp-fabric's workload is its test programs, not recorded use. I did not count vulnerabilities in either engine.
