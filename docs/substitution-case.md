# Replacing QuickJS with the engine: what the evidence supports

For the owner of omp-fabric, who has to decide whether `engine/` should replace QuickJS-NG in
`fabric-guest.wasm`. Every number is in `docs/vs-quickjs.md` ("Current measurements") with the commands
that produced it. Measured on 25 and 26 December 2026, with PR #42 (rooting and limits) and PR #44 (metering
of the compiler) merged.

## The answer today

**Not yet, but the reasons have changed.** The engine now runs almost as much of test262 as QuickJS
(98.15% against 98.88%) and its speed is within the bar on the machine measured. What still stands in the
way: its ES modules, built since, are not compared with QuickJS's yet, its wasm module is larger than the size bar allows, it needs 2.4 to 2.8 times
QuickJS's memory, snapshots are not built, and the speed bar has not been measured on a quiet machine.

## The plan's own criteria, against measurement

| Criterion (`docs/engine-plan.md`) | Bar | Measured | Verdict |
|---|---|---|---|
| Conformance | at least QuickJS's test262 pass rate, same revision | 98.15% against 98.88% (40,514 tests neither side skipped) | 0.73 points short |
| Speed | within 2x of QuickJS on a fixed set | wall time 1.47x ± 0.03 on 20 programs, including `JSON`, `RegExp`, class and `Promise` ones, worst 2.06x; 1.24x in instructions retired | met on this machine, which is too noisy to settle it |
| Size | within 1.5x of QuickJS's wasm | 2.06x raw, 1.84x gzip | **not met** |
| Determinism | same result, fuel and heap on any platform | 6,102 of 6,102 corpus programs identical native vs wasm32 (result, fuel, peak memory, collections); arm64 and wasm64 jobs green in CI | met |
| Exact resource control | fuel per instruction and allocation, depth as a counter | reviews of fuel, memory and rooting are complete and their findings fixed (#42 and the metering of the compiler, #44; internal reviews, not an outside audit). The known limits are in `docs/engine-plan.md`, among them that just above the lowest memory limit that works a program can still fail at a higher one | met, with those limits |
| Safety | core is `forbid(unsafe_code)` | the engine crate forbids it, in 55,662 lines; the wasm boundary (`probe/`) has 3 `unsafe` blocks. QuickJS's core is 72,613 lines of C | met |
| Snapshots | whole heap, booted realm, serializes and restores | not built (M5) | not met, nothing to measure |
| Memory (not in the plan) | none set | 2.40x QuickJS's linear memory on 14 programs, 2.81x on 6 library programs; 14.6x on string concatenation | needs a bar |

## Why the owner might accept it

1. **Determinism is a product feature QuickJS does not have.** Same fuel, same peak memory and same
   collection count on x86-64, arm64 and wasm is checked in CI on every change.
2. **Metering is built in**, not a host polling hook, so limits are reproducible.
3. **The engine core has no `unsafe`**, in a module that runs untrusted guest code.
4. **Coverage and speed have both moved a long way**: from 25% of test262 and 2.10x to 98% and 1.5x.
   (The speed figures, then and now, come from different shared machines and program sets, so only their direction is comparable.)

## What blocks the switch

| Blocker | Evidence | What it takes |
|---|---|---|
| **ES modules** | Built since this comparison was made (`docs/engine-plan.md`, "Modules"). The figures here still count `import()` among the 631 tests reported as `unsupported`, and skip static module tests on both sides | Compare again, with module tests for both engines |
| **Size** | 2.73 MB against 1.32 MB raw | Find what takes the space, or change the bar deliberately |
| **Memory** | 2.40x total linear memory on 14 programs and 2.81x on the 6 library programs; `string-scan` 14.6x, `binary-trees` 4.1x, `text-processing` 3.4x | Ropes for string concatenation, then measure the host footprint again |
| **Speed evidence** | QuickJS's own time for a program spans a median 17% from fastest to slowest run, 72% at most | Measure on a quiet bare-metal machine |
| **Snapshots** | not built | A thin end-to-end slice (serialize, restore, run), if the owner counts them as a reason to switch |

## Gates for deciding to switch

1. test262 pass rate at or above QuickJS's on the same revision and rules, with module tests included
   and every gap listed (today 98.15% against 98.88%, module tests excluded).
2. Geometric mean at or below 2.0x and no program above 3.0x, on a quiet machine, on `bench/workloads`
   and `bench/library` together (today 1.47x and 2.06x on a shared machine).
3. Total linear memory at or below 1.5x QuickJS (today 2.40x).
4. Wasm size at or below 1.5x QuickJS (today 2.06x raw).
5. Determinism, exact fuel and `forbid(unsafe_code)` checks stay green, and no open finding of the
   review of limits and rooting.
6. A snapshot round trip works on a booted realm, if the owner counts snapshots as a reason to switch.

## Decision for the owner

* **Switch now:** not supported by the evidence.
* **Keep QuickJS in production and finish the engine behind the gates above:** supported, and the
  remaining work is much smaller than it was.
* **Stop:** supported only if determinism, metering and `unsafe`-free code are not worth the remaining
  cost to the product.

## What this does not establish

One shared 2.3 GHz Xeon VM, Node 22. No quiet machine. ES modules are not compared. Snapshots are
unmeasured because they do not exist. I did not count vulnerabilities in either engine.
