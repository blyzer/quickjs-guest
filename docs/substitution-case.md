# Replacing QuickJS with the engine: what the evidence supports

For the owner of omp-fabric, who has to decide whether `engine/` should replace QuickJS-NG in
`fabric-guest.wasm`. Every number is in `docs/vs-quickjs.md` ("Current measurements") with the commands
that produced it. Measured on 25 December 2026.

## The answer today

**Not yet, but the reasons have changed.** The engine now runs almost as much of test262 as QuickJS
(98.14% against 98.88%) and its speed is within the bar on the machine measured. What still stands in the
way: it has no ES modules, its wasm module is larger than the size bar allows, it needs 2.45 times
QuickJS's memory, snapshots are not built, and the speed bar has not been measured on a quiet machine or
on `JSON` and `RegExp` programs.

## The plan's own criteria, against measurement

| Criterion (`docs/engine-plan.md`) | Bar | Measured | Verdict |
|---|---|---|---|
| Conformance | at least QuickJS's test262 pass rate, same revision | 98.14% against 98.88% (40,514 tests neither side skipped) | 0.74 points short |
| Speed | within 2x of QuickJS on a fixed set | wall time 1.60x ± 0.05 on 14 realistic programs, worst 2.33x; 1.24x to 1.35x on 7 micro programs; 1.35x in instructions retired | met on this machine, which is too noisy to settle it |
| Size | within 1.5x of QuickJS's wasm | 1.92x raw, 1.67x gzip | **not met** |
| Determinism | same result, fuel and heap on any platform | 5,825 of 5,825 corpus programs identical native vs wasm32 (result, fuel, peak memory, collections); arm64 and wasm64 jobs green in CI | met |
| Exact resource control | fuel per instruction and allocation, depth as a counter | limits stop runaway programs repeatably in the tests; no completed independent review of limit enforcement | met for the cases tested |
| Safety | core is `forbid(unsafe_code)` | the engine crate forbids it, in 51,735 lines; the wasm boundary (`probe/`) has 3 `unsafe` blocks. QuickJS's core is 72,613 lines of C | met |
| Snapshots | whole heap, booted realm, serializes and restores | not built (M5) | not met, nothing to measure |
| Memory (not in the plan) | none set | 2.45x QuickJS's linear memory; 14.5x on string concatenation | needs a bar |

## Why the owner might accept it

1. **Determinism is a product feature QuickJS does not have.** Same fuel, same peak memory and same
   collection count on x86-64, arm64 and wasm is checked in CI on every change.
2. **Metering is built in**, not a host polling hook, so limits are reproducible.
3. **The engine core has no `unsafe`**, in a module that runs untrusted guest code.
4. **Coverage and speed have both moved a long way**: from 25% of test262 and 2.10x to 98% and 1.6x.
   (The two speed figures come from different shared machines, so only their direction is comparable.)

## What blocks the switch

| Blocker | Evidence | What it takes |
|---|---|---|
| **ES modules** | `import()` is most of the 631 tests the engine reports as `unsupported`. Static module tests are skipped on both sides, so this comparison does not measure them at all | Build modules (in progress), then stop skipping module tests for both engines |
| **Size** | 2.55 MB against 1.32 MB raw | Find what takes the space, or change the bar deliberately |
| **Memory** | 2.45x total linear memory; `string-scan` 14.5x, `binary-trees` 4.1x, `text-processing` 3.5x | Ropes for string concatenation, then measure the host footprint again |
| **Review of limits and rooting** | A review is in progress | Finish it and merge its fixes before any production use |
| **Speed evidence** | QuickJS's own timings vary by about 20% between runs here; the workload set has no `JSON`, `RegExp`, class or `Promise` programs, although the engine can now run them | Add those workloads, and measure on a quiet bare-metal machine |
| **Snapshots** | not built | A thin end-to-end slice (serialize, restore, run), if the owner counts them as a reason to switch |

## Gates for deciding to switch

1. test262 pass rate at or above QuickJS's on the same revision and rules, with module tests included
   and every gap listed (today 98.14% against 98.88%, module tests excluded).
2. Geometric mean at or below 2.0x and no program above 3.0x, on a quiet machine, on a set that includes
   `JSON`, `RegExp`, class and `Promise` programs.
3. Total linear memory at or below 1.5x QuickJS (today 2.45x).
4. Wasm size at or below 1.5x QuickJS (today 1.92x raw).
5. Determinism, exact fuel and `forbid(unsafe_code)` checks stay green, and the review of limits and
   rooting is complete.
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
