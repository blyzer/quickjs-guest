# Replacing QuickJS with the engine: what the evidence supports

For the owner of omp-fabric, who has to decide whether `engine/` should replace QuickJS-NG in
`fabric-guest.wasm`. Every number is in `docs/vs-quickjs.md` with the commands that produced it.

## The answer today

**Not yet, and the evidence says why.** The engine meets the properties that QuickJS cannot offer
(deterministic fuel and heap, no `unsafe`), but it does not meet the two bars the plan sets for a
replacement: it runs about a quarter of test262 where QuickJS runs 99%, and on realistic programs it is
2.10x QuickJS's time where the bar is 2x. It also uses about twice QuickJS's memory, a criterion the plan
never set and should. The case for continuing is real, but it has to be made on those properties, and the
gates below say when the evidence would be enough to switch.

## The plan's own criteria, against measurement

| Criterion (`docs/engine-plan.md`) | Bar | Measured | Verdict |
|---|---|---|---|
| Conformance | at least QuickJS's test262 pass rate, same revision | 25.38% against 99.05% (39,709 tests neither side skipped) | far from met |
| Speed | within 2x of QuickJS on a fixed set | 1.77x on 7 micro programs; **2.10x ± 0.02** on 14 realistic ones, 9 of 14 over 2x, worst 3.1x (`nbody`) | met on loops, narrowly missed on realistic code |
| Size | within 1.5x of QuickJS's wasm | 0.71x raw, 0.63x gzip | not meaningful: no `Number`, `Date`, `JSON`, `RegExp`, typed arrays or `Promise` yet |
| Determinism | same result, fuel and heap on any platform | 361 of 361 corpus programs identical native vs wasm32 (result, fuel, peak memory, collections); QuickJS's own heap differs 1.4x to 2.0x between the same two targets | met |
| Exact resource control | fuel per instruction and allocation, depth as a counter | stops a runaway `push` loop at a given fuel and memory limit, repeatably | met |
| Safety | core is `forbid(unsafe_code)` | 0 `unsafe` in 19,674 lines; QuickJS core is 72,613 lines of C | met |
| Snapshots | whole heap, booted realm, serializes and restores | not built (M5) | not met, nothing to measure |
| Memory (not in the plan) | none set | 2.11x QuickJS's linear memory; 12.9x on string concatenation | needs a bar |

## Why the owner might still accept it

1. **Determinism is a product feature QuickJS does not have.** Same fuel, same peak memory and same
   collection count on x86-64 and wasm32 is checked in CI on every change. QuickJS cannot say how much
   memory a program used independent of the target.
2. **Metering is built in**, not a host polling hook, so limits are exact and reproducible.
3. **The engine core has no `unsafe`**, in a module that runs untrusted guest code.
4. **The gap in speed is explained and mostly mechanical.** One profile-driven change took `sieve`
   from 3.6x to 2.25x and `interpreter` from 3.2x to 2.2x, with all gates green. What remains is
   attributed to specific costs (below), not to the design.

None of these is an argument for speed or conformance. If the owner needs either soon, QuickJS stays.

## What blocks the switch, in order of size

| Blocker | Evidence | What it takes |
|---|---|---|
| **Language and library coverage** | 62.7% of eligible tests are `unsupported`. By construct: classes 8,088, `arguments` 2,783, generators 1,987, async functions 2,424, regexp 1,189, arrows 1,096, computed names 1,060, destructuring 847, template literals 794, BigInt 535. By missing global: typed arrays 1,081 and `ArrayBuffer` 349, `Date` 440, `Proxy` 333, `Promise` 282, `RegExp` 255, `JSON` 136, `Map` 96 | Build them. test262 counts are the progress meter. Without them conformance cannot reach the bar and most real programs cannot run |
| **Property access** | `nbody` 3.1x; about 45% of its instructions are in the `get_value`/`put_value` path, against 16% in QuickJS's `find_own_property` for the same work | Flatten the five-layer lookup to parity; a shape-keyed inline cache goes past parity. Verify on `nbody`, `objects-oop`, `word-count` |
| **Cost per dispatch** | After the array fix, 74% of `sieve` is inside `run_loop`, and 40% of the program is `Vec` bounds and capacity checks, slice indexing and per-instruction fuel arithmetic (about 50 instructions per fuel unit) | Presize the operand stack, fuse the common instruction pairs, charge fuel and collection checks per basic block. The spike measured 6.5% to 21% from fused ops and 14% to 18% from block-level bookkeeping. A register machine is not on this list: it measured 4.6% to 13% over fused ops and costs a redesign of `finally`, generators and async |
| **Strings and memory** | `string-scan` needs 18 MB of wasm memory where QuickJS needs 1.4 MB (a rope against a new flat string per `+`); `binary-trees` 4.0x; geomean 2.11x. The engine's accounted peak is not what the host pays: `sieve` is 6.4 MB accounted, 18 MB provided | Ropes (the plan lists them). Then measure real footprint, not only accounted bytes, and set a memory criterion |
| **Snapshots** | not built | The one plan feature QuickJS cannot match and the owner may value most. A thin end-to-end slice (serialize, restore, run) would show feasibility earlier than finishing the language |

Order is by evidence, not cost. Coverage is first because it decides whether any other number
matters: a fast engine that runs 25% of the language cannot replace anything.

## Gates for deciding to switch

Each is a command in `docs/vs-quickjs.md` and a number, so the decision does not rest on adjectives.

1. test262 pass rate on the same revision and rules at or above QuickJS's, with every gap listed
   (today 25.38% against 99.05%).
2. Geometric mean on the realistic set at or below 2.0x, no program above 3.0x, interleaved runs with a
   spread reported (today 2.10x ± 0.02, worst 3.13x). The set must grow to include `JSON` and `RegExp`
   workloads once those exist, because today's set cannot test them.
3. Total linear memory on that set at or below 1.5x QuickJS (today 2.11x).
4. Determinism, exact fuel and `forbid(unsafe_code)` checks stay green (they are).
5. A snapshot round trip works on a booted realm, if the owner counts snapshots as a reason to switch.
6. The wall-time bar measured on a quiet machine (the `bench` job, on a self-hosted runner), and the
   arm64 and wasm64 determinism jobs green in CI. Instruction counts per architecture are tracked in CI
   as a regression gate, but they do not replace item 2.

## Decision for the owner

* **Switch now:** not supported by the evidence.
* **Keep QuickJS in production and keep building the engine behind the gates above:** supported. Cost:
  continued engineering on coverage first.
* **Stop:** supported only if determinism, exact metering and `unsafe`-free code are not worth that cost
  to the product. Then the speed and conformance numbers settle it in QuickJS's favour permanently.

## What this does not establish

One shared 2.1 GHz Xeon VM, Node 22 wasm, no second machine. No JSON, regexp, Promise or class
workloads, because the engine cannot run them. Snapshots are unmeasured because they do not exist. The
profiles are native instruction counts, which predict the wasm ordering but are not wasm timings. I did
not count vulnerabilities in either engine.
