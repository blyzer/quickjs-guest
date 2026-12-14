# A Rust JavaScript engine to replace QuickJS: plan

Status: proposal. Nothing here is built. The decision it needs is at the end.

## The requirement

- Run **third-party JavaScript**, so the engine must accept ordinary modern code,
  not a private subset. A refused construct cannot be an answer.
- **Like QuickJS, but better.** QuickJS is the bar for size, startup and
  conformance. "Better" has to be measurable, so it is defined below.
- Lives **in this repo**, behind the existing `qg_*` ABI.

## What the hybrid taught us

The Rust machine in `src/vm/` runs a subset and falls through to QuickJS for the
rest. Most bugs found in review (PRs #6 to #11) were seams between the two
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
  JavaScript's exponent thresholds). `src/unicode.rs` and `src/regexp.rs` start
  as seeds, with tables generated from the Unicode data.
- **Host boundary:** the current `qg_*` exports stay. `hostCall` and `hostSync`
  become journaled effects, which is what makes replay and determinism cheap.
- **Oracles:** test262 for conformance, and differential runs against QuickJS,
  which stays in the repo as a dev-only dependency and is not linked into the
  shipped module until the last milestone removes it.

## Milestones

Each one ships behind the current fall-through, so nothing regresses while it
grows. Progress is the test262 pass rate and the fall-through rate.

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

## Decision needed

Approve M0 and its gate. M0 is small enough to judge: if the harness and the
benchmark baseline look right, M1 begins. If not, the cost so far is one crate.
