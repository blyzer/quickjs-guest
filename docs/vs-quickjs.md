# The engine against QuickJS

`docs/engine-plan.md` defines "better" as acceptance criteria. This page measures the ones that compare
against QuickJS-NG (the copy vendored in `fabric-guest.wasm`): conformance, speed on realistic programs,
startup and size. Determinism, exact fuel and `forbid(unsafe_code)` are properties QuickJS does not have,
so there is nothing to divide by. They are checked by `tools/check.sh`.

Numbers below come from one 2.1 GHz Xeon VM under Node 22, on the merged tree after upstream's `String` work (`308ab97`).

## Current measurements of speed (28 December 2026)

Speed, memory and size were measured again after the changes under "Speed: the loop, calls, caches and short ways" in
`docs/engine-plan.md`. Conformance is as in the next section; no test262 test moved. Same shared 2.1 GHz Xeon VM, Node 22, and
the QuickJS module as built from this tree, without a Rust front end.

**Wall time, wasm32** (six runs of best-of-5, engine over QuickJS; below 1 the engine is faster):

| set | geometric mean | sd | range | before |
|---|---|---|---|---|
| 14 programs, `bench/workloads` | 0.88x | 0.03 | 0.82 to 0.92 | 1.50x |
| 6 programs, `bench/library` | 1.16x | 0.04 | 1.10 to 1.19 | 1.29x |
| all 20 | 0.95x | 0.03 | 0.91 to 0.98 | 1.44x |
| 7 micro programs, `bench/programs` | 0.82x | 0.04 | 0.77 to 0.87 | 1.23x |

The slowest are `regexp-replace` 1.78x (sd 0.15), `dynamic-keys` 1.63x (sd 0.38), `classes` 1.36x (sd 0.22) and
`text-processing` 1.23x (sd 0.27). No program has a mean over 2x. The machine is shared, so a difference of a few percent is
not one.

**Instructions retired** (`tools/irbench.mjs`, native): 0.90x on the 14 workloads (1.31x before), 0.95x on the 6 library programs,
0.91x on all 20.

| program | engine's own, before | after | ratio before | ratio after | wall time after |
|---|---|---|---|---|---|
| `array-pipeline` | 362.6 M | 243.2 M | 1.36x | 0.92x | 1.19x |
| `binary-trees` | 1,142.5 M | 775.3 M | 1.27x | 0.89x | 1.18x |
| `closures` | 554.8 M | 395.2 M | 1.39x | 1.02x | 0.98x |
| `interpreter` | 1,020.4 M | 666.9 M | 1.47x | 0.96x | 0.86x |
| `matmul` | 212.8 M | 133.5 M | 1.52x | 0.96x | 0.56x |
| `nbody` | 1,727.5 M | 1,153.0 M | 1.51x | 1.01x | 0.78x |
| `objects-oop` | 730.4 M | 451.4 M | 1.42x | 0.89x | 1.01x |
| `quicksort` | 492.6 M | 306.1 M | 1.13x | 0.71x | 0.69x |
| `sieve` | 937.6 M | 631.8 M | 1.52x | 1.02x | 0.79x |
| `string-scan` | 163.2 M | 118.5 M | 0.93x | 0.68x | 0.59x |
| `string-sort` | 98.5 M | 70.9 M | 1.13x | 0.84x | 0.83x |
| `text-processing` | 298.7 M | 207.9 M | 1.48x | 1.04x | 1.23x |
| `tokenizer` | 464.4 M | 289.7 M | 1.27x | 0.79x | 1.02x |
| `word-count` | 317.9 M | 271.0 M | 1.14x | 0.97x | 1.00x |

**Memory** (total wasm linear memory): 2.25x on the 14 workloads (worst: `string-scan` 7.91x) and 2.56x on the library programs.
What programs are charged did not change.

**Size and startup**: 3,080,919 B against 1,099,374 B raw (2.80x), 987,783 against 391,183 gzipped (2.53x). Median startup 0.339 ms
against 0.278 ms (1.22x).

## Measurements of 27 December 2026, after PR #62

These conformance figures are the newest; speed was measured again above. The sections below record earlier states of the engine. One shared
2.1 GHz Xeon VM, Node 22. QuickJS here means the QuickJS-NG in `vendor/quickjs`. Wall time, instructions and memory
were measured before the Rust front end was removed; no program ran on it by default.

**Conformance** (test262 `e4a5a93`, `language` and `built-ins`, modules included; `t262` and
`tools/t262-qjs.mjs --native vendor/quickjs`, both with `--no-default-skips`, compared with
`tools/t262-compare.mjs --all`):

| tests passed | tests | QuickJS | engine |
|---|---|---|---|
| every feature | 47,888 | 42,609 (88.98%) | 41,925 (87.55%) |
| without the features `t262` skips | 41,809 | 41,659 (99.64%) | 41,677 (99.68%) |

Of the features `t262` skips, QuickJS passes most tests of `Atomics` (270 of 384), `SharedArrayBuffer`
(221 of 221), more than one realm (171 of 174), `caller` (23 of 23) and text and bytes imports (11 of 11),
and the engine passes none of them. Explicit resource management (`using`) was added after PR #66: the engine passes 423 of its
430 tests, all but those that need a second realm, and QuickJS 427.

**Wall time, wasm32** (six runs of best-of-5, engine over QuickJS):

| set | geometric mean | sd | range |
|---|---|---|---|
| 14 programs, `bench/workloads` | 1.50x | 0.01 | 1.50 to 1.53 |
| 6 programs, `bench/library` | 1.29x | 0.04 | 1.21 to 1.34 |
| all 20 | 1.44x | 0.02 | 1.41 to 1.46 |
| 7 micro programs, `bench/programs` | 1.23x | 0.05 | 1.15 to 1.30 |

One program has a mean over 2x, `objects-oop` 2.19x (sd 0.49), and none is over 3x. QuickJS's own time
for a program has a standard deviation of a median 3% of its mean over the six runs (23% at most).

**Instructions retired** (`tools/irbench.mjs`, native): 1.32x on the 14 workloads, 1.04x on the 6 library
programs, 1.23x on all 20.

**Memory** (`node bench/memory.mjs`, total wasm linear memory): geometric mean 2.22x on the 14 workloads
(worst: `string-scan` 7.91x, `text-processing` 3.42x, `tokenizer` 3.16x) and 2.58x on the library programs.

**Size and startup** (`node bench/startup.mjs`, measured again after the Rust front end was removed from
the QuickJS module): 3,076,611 B against 1,098,629 B raw (2.80x), 978,896 against 391,168 gzipped (2.50x).
Median startup 0.341 ms against 0.315 ms (1.08x). With the front end the module was 1,326,423 B raw, and
the ratios 2.32x and 2.08x.

**Determinism** (`node tools/determinism.mjs`): 6,352 of 6,352 corpus programs give the same result, fuel,
peak memory and collections natively and on wasm32.

## Measurements of 26 December 2026, after PRs #42 and #44

One shared
2.3 GHz Xeon VM, Node 22. PR #42 (rooting and limits) and PR #44 (metering of the compiler) are included.

**Conformance** (test262 `e4a5a93`, `t262`, `tools/t262-qjs.mjs`, `tools/t262-compare.mjs`), 40,514
tests neither side skipped: engine 39,763 (98.15%), QuickJS 40,062 (98.88%). Module tests are skipped on
both sides. This was before the later engine fixes and before `t262-qjs.mjs` counted a `SyntaxError` at run time as
the error a test expects; the next section has the current figures.

**Wall time, wasm32** (six runs of best-of-5, engine over QuickJS):

| set | geometric mean | sd | range |
|---|---|---|---|
| 14 programs, `bench/workloads` | 1.53x | 0.04 | 1.50 to 1.60 |
| 6 programs, `bench/library` | 1.34x | 0.07 | 1.25 to 1.43 |
| all 20 | 1.47x | 0.03 | 1.42 to 1.49 |
| 7 micro programs, `bench/programs` | 1.29x | 0.05 | 1.20 to 1.35 |

This machine is noisy. Over these six runs, QuickJS's own time for a program has a standard deviation of a
median 6% of its mean (25% at most); from its fastest to its slowest run it spans a median 17% of the
median (72% at most). One program has a mean over 2x: `text-processing` 2.06x (sd 0.33). None is over 3x.

**Instructions retired** (`tools/irbench.mjs`, native): 1.31x on the 14 workloads, 1.03x on the 6 library
programs, 1.22x on all 20. These, the memory below and the two columns of the table are from after the prices of the memory model
changed; the wall times are from before.

| library program | wall, mean of 6 | instructions | memory |
|---|---|---|---|
| regexp-replace | 1.96x | 1.55x | 1.97x |
| classes | 1.72x | 1.61x | 2.45x |
| promise-chain | 1.45x | 0.90x | 2.82x |
| regexp-scan | 1.44x | 0.99x | 4.04x |
| async-await | 1.09x | 0.77x | 2.33x |
| json-roundtrip | 0.78x | 0.68x | 2.27x |

**Memory** (`node bench/memory.mjs`, total wasm linear memory): geometric mean 2.22x on the 14
workloads (worst: `string-scan` 8.00x, `text-processing` 3.43x, `tokenizer` 3.16x) and 2.57x on the
library programs. It was 2.40x and 2.81x before the prices of the memory model covered what values really take.

**Size and startup** (`node bench/startup.mjs`): 2,729,222 B against 1,324,534 B raw (2.06x), 867,877
against 470,892 gzipped (1.84x). Median startup 0.356 ms against 0.266 ms (1.34x).

**How the library programs are run.** A program's value is taken before its queued jobs run, in both
engines, so the two promise programs store their total and read it in a second step (a line `//@@`).
`bench.mjs`, `ebench`, `runfile` and the native QuickJS runner run the steps in turn; without that both
engines print `{}` and nothing is compared. `memory.mjs` runs the file as one script, in which QuickJS still
runs the queued jobs. The six are not part of the CI gates, and the hand-dispatched CI `bench` job does not
run them.

## Four engines, natively: QuickJS, QuickJS-NG, rquickjs and this one (26 December 2026)

`bench/engines/compare.mjs` runs the 20 programs of `bench/workloads` and `bench/library` as native x86-64
programs on:

- **QuickJS**, the original by Fabrice Bellard, release 2026-06-04, built as its Makefile does (`-O2 -fwrapv`,
  C assertions on);
- **QuickJS-NG** 0.18, the copy in `vendor/quickjs`, built as its CMake release does (`-O3 -DNDEBUG`);
- **rquickjs** 0.15.0 from crates.io: Rust bindings around a bundled QuickJS-NG 0.18, so it is not another
  engine. The instructions it adds come from how its crate builds the C code (assertions on, `-fPIC`), the 0.3 MB
  of size and the 10% of memory from the Rust code of the program;
- **fabric-engine**. It and rquickjs use fabric-engine's release profile.

Every engine runs under a memory limit and an interrupt handler or a fuel limit, which no program reaches.
Every program gives the same result on all four.

| over QuickJS-NG, geometric mean of 20 | QuickJS | QuickJS-NG | rquickjs | fabric-engine |
|---|---|---|---|---|
| time, first run (median of 9 rounds, each the best of 3) | 0.80x | 1 | 1.06x | 1.74x |
| time, second run | 0.81x | 1 | 1.06x | 1.73x |
| instructions retired | 0.79x | 1 | 1.11x | 1.32x |
| most memory of the process | 0.92x | 1 | 1.10x | 1.67x |

| | QuickJS | QuickJS-NG | rquickjs | fabric-engine |
|---|---|---|---|---|
| a process that runs `1`, MiB | 3.1 | 3.4 | 3.7 | 4.9 |
| startup, ms | 0.07 | 0.11 | 0.12 | 0.33 |
| stripped program, bytes | 973,048 | 1,231,080 | 1,550,008 | 3,006,472 |
| the same, gzip | 471,550 | 604,824 | 766,566 | 1,436,105 |

The original QuickJS is the fastest on the mean and the smallest. QuickJS-NG is faster than it on `async-await` and
`promise-chain`, and fabric-engine on `async-await`. fabric-engine takes 2.18x and 2.12x the time of the original in the two runs. It is behind
QuickJS-NG on 19 of the 20 programs, the furthest on `text-processing` (2.4x), and ahead on `json-roundtrip` (0.93x
and 0.94x).

3 of the 80 medians differ by more than 5% between the two runs. A pair made 20 minutes earlier, in which 48 did, was
thrown out as noise of the shared machine; it had fabric-engine at 1.62x and 1.63x of QuickJS-NG.

- **Limits are not the reason for the gap.** The QuickJS engines count memory and poll for an interrupt whether
  or not a limit is set: setting both changes their instructions by less than 0.1%. What they do not have is a
  fuel count that is exact and the same on every run.
- The instruction ratio is higher than the 1.22x above because `irbench.mjs` builds QuickJS-NG with `-O2` and
  assertions. The wasm module does too, so the wasm time ratio above is not only another target but another build.
- The process memory includes the program itself: the line "a process that runs `1`".
- The startup line is one more runtime in a process that has made some before, freed again. The first runtime of
  a process takes longer on every engine.
- The original and rquickjs were not built for wasm32, so there are no wasm figures for them.

**Conformance.** test262 `e4a5a93`, `language` and `built-ins`, modules included. The C engines run in
`tools/t262-native.c`, one process for each test, with what their own test262 runners give a test: a module
loader, realms, agents (threads), shared memory. They get 30 s and 256 MiB for a test, fabric-engine 4 billion units
of fuel and 64 MiB (256 MiB for the tests of every code point); no test fails for lack of memory.

| tests passed | tests | QuickJS | QuickJS-NG | fabric-engine |
|---|---|---|---|---|
| **every feature** (`--no-default-skips`) | 47,888 | 41,842 (87.37%) | 42,609 (88.98%) | 41,403 (86.46%) |
| without the features `t262` skips | 41,200 | 40,655 (98.68%) | 41,053 (99.64%) | 41,054 (99.65%) |
| of these, in the directories of modules and `import()` | 1,237 | 1,228 | 1,231 | 1,236 |

rquickjs's QuickJS-NG gives the same result as `vendor/quickjs` on each of the 47,888.

The first row is the one to compare engines by: the skip list was written for fabric-engine and leaves out
features that it does not have and QuickJS-NG does. The 6,688 tests it skips, each counted once, under the first
of these features that it needs:

| feature | tests | QuickJS | QuickJS-NG | fabric-engine |
|---|---|---|---|---|
| Temporal | 4,636 | 0 | 0 | 0 |
| explicit resource management (`using`) | 430 | 70 | 427 | 68 |
| Atomics | 384 | 274 | 270 | 0 |
| SharedArrayBuffer | 221 | 218 | 221 | 0 |
| Set methods (`union` and the others) | 186 | 186 | 186 | 35 |
| more than one realm | 174 | 169 | 171 | 0 |
| `caller` and `arguments` of functions | 23 | 23 | 23 | 0 |
| text and bytes imports | 11 | 0 | 11 | 0 |
| all others | 623 | 247 | 247 | 246 |

fabric-engine has the Set methods since, and passes all 186, and explicit resource management, and passes 423 of 430.
A test of a missing feature can pass when it expects an error. Among the tests of the second row,
fabric-engine's runner had no `evalScript` when this was measured (it has one now, and the 10 tests that need it pass) and has a
clock that stands still, which failed 11 that its engine might pass.
All three tables come from one command, `t262-compare.mjs --all --root`.

## Conformance: the same test262 revision, the same rules

`tools/t262-qjs.mjs` runs test262 (revision `e4a5a93`) on QuickJS with the selection and judging rules of
`src/bin/t262.rs`: module tests and the permanently out-of-scope features are skipped, harness files are
prepended, sloppy and strict variants both run, negative tests pass on the expected error and phase.
`tools/t262-compare.mjs` joins the two result files.

| | tests | pass | rate |
|---|---|---|---|
| Not skipped by either side | 39,709 | | |
| fabric-engine | | 10,080 | **25.38%** |
| QuickJS-NG | | 39,332 | **99.05%** |

Both pass 10,076. The engine passes 4 that QuickJS does not (`language/global-code/decl-lex-restricted-global`,
three `for`/`continue` scope tests). The first was a fault of the runner, since fixed: the module passes it
(the native runner of the section above also sees that QuickJS-NG throws the error too early, and fails it). The others also fail in QuickJS-NG's own runner. QuickJS passes 29,256 the engine does not.

Where the gap is (tests, engine passes, QuickJS passes):

| group | tests | engine | QuickJS |
|---|---|---|---|
| language/expressions | 10,749 | 1,969 | 10,733 |
| language/statements | 9,215 | 752 | 9,206 |
| built-ins/Object | 3,400 | 2,060 | 3,400 |
| built-ins/Array | 2,991 | 2,326 | 2,990 |
| built-ins/RegExp | 1,871 | 0 | 1,871 |
| built-ins/String | 1,220 | 820 | 1,220 |
| built-ins/Number | 339 | 8 | 339 |

The plan's criterion is "at least QuickJS's pass rate". The engine is at about a quarter of it. Most of the gap
is constructs and builtins that are not written yet (the engine reports them as `unsupported`: 62.6% of
eligible tests), not wrong answers (11.9%).

How to read QuickJS's 99.05%. The runner does not provide `$262`, so about 380 tests that need it fail on both
sides, and an async test passes when it runs to completion on both sides (neither judges `$DONE`). Those
choices make the two rates comparable with each other. They are not a statement of absolute conformance.

## Speed on realistic programs

`bench/workloads/` has fourteen programs in the part of JavaScript the engine runs today (no `JSON`,
`RegExp`, classes, arrows, destructuring or `arguments`). Each result is checked against QuickJS.
wasm32 in the same Node, six independent runs of best-of-5
(`node bench/bench.mjs --programs workloads --out workloads-baseline.json`), after the array fast
paths described below:

| program | what it does | engine ÷ QuickJS, mean of 6 | sd |
|---|---|---|---|
| nbody | objects with float fields, `Math.sqrt`, nested loops | 3.13x | 0.05 |
| objects-oop | constructors, prototype calls | 2.33x | 0.06 |
| string-sort | default `sort()` on strings | 2.26x | 0.05 |
| sieve | array reads and writes, nested loops | 2.25x | 0.08 |
| matmul | arrays of arrays, float arithmetic | 2.23x | 0.09 |
| interpreter | switch dispatch over a bytecode array, array stack | 2.17x | 0.03 |
| tokenizer | `charCodeAt` scan, `slice` | 2.10x | 0.04 |
| word-count | object as hash map, dynamic keys | 2.01x | 0.06 |
| text-processing | `split`, `map`, `join`, `indexOf`, `replace` | 2.52x | 0.27 |
| quicksort | recursion, indexing, swaps | 1.93x | 0.07 |
| binary-trees | allocation, recursion, garbage | 1.96x | 0.05 |
| closures | closure creation and calls | 1.77x | 0.08 |
| array-pipeline | `map`, `filter`, `reduce`, `sort` with callbacks | 1.76x | 0.05 |
| string-scan | concatenation, indexing | 1.47x | 0.05 |
| **geometric mean** | | **2.10x** | **0.02** |

Run to run the geomean moved by 0.02 (range 2.07 to 2.13). Individual programs move by 0.03 to 0.09,
except `text-processing` (0.27, range 1.98 to 2.68). Wall time of QuickJS varied by up to 12% between
runs and the engine's by up to 5%, which is why every number here is a ratio of interleaved runs.
Before the array fast paths the same set gave 2.25x (sieve 3.58x, interpreter 3.15x).

The seven micro programs in `bench/programs` give 1.77x, so the "within 2x" bar holds on loops and
fails on realistic programs: 9 of 14 are over 2x and the geomean is 2.10x, above the bar.

`bench.mjs` used to have a `hybrid` column: the shipped module with the Rust VM from `src/vm/` in front of
QuickJS. `binary-trees` was the one workload that VM ran itself, at about 4.2 s against QuickJS's
98 ms, about 44x slower; the other thirteen fell through to QuickJS and matched it. The VM and the column
were removed on 27 December 2026.

## Where the time goes: profiles of sieve, interpreter and nbody

`callgrind` on the native build with debug info (`examples/runfile.rs`, no spike feature, so it is the
code that ships), against QuickJS-NG compiled natively from the same vendored source with `-O2`
(commands under Reproduce). Instructions retired, whole process:

| program | QuickJS | engine before | engine after the fast paths | after ÷ QuickJS |
|---|---|---|---|---|
| sieve | 0.62 G | 2.93 G | 1.99 G | 3.2x |
| interpreter | 0.70 G | 2.26 G | 1.58 G | 2.3x |
| nbody | 1.14 G | 3.98 G | 3.98 G | 3.5x |

**Finding 1, array element paths (fixed).** In `sieve`, 33% of all instructions went into
`flags.push(true)` (400,001 calls, about 2,400 instructions each; QuickJS's whole call costs about 165).
`push` ran the generic algorithm: read `length` through a property lookup, copy the arguments into a
`Vec`, then for each element walk the prototype chain, where every step turned the index into a decimal
string, interned it and probed the atom table (`Chars::from_text`, `to_string`, malloc and free) only to
learn that no such property exists. A store `a[i] = v` did the same, while a load already had a fast path.
Changes, each guarded so the specification's answer is kept whenever something could observe the
difference:
* `own_prop` answers "absent" for an index key without building a string when no live atom spells an
  index (a counter kept by the atom table);
* `a[i] = v` on an existing element of a dense array stores directly;
* `push` and `pop` on a plain dense array (not sparse, writable `length`, extensible, prototypes inert for
  indices) append or truncate directly; anything else takes the generic path.
Result: sieve −32% and interpreter −30% instructions, wasm32 time 3.58x to 2.25x and 3.15x to 2.17x.
Fuel for these programs fell by about 6% (the fast path charges one unit per element where the generic
path charged one per prototype hop). 28 new differential cases (`corpus/array-fastpaths.js`) agree with
QuickJS, one case where QuickJS deviates from the specification is asserted in `tests/fastpaths.rs`
instead, and all gates stayed green (8,569 differential cases, test262 ratchets, native vs wasm32).

**Finding 2, the interpreter loop itself.** After Finding 1, 74% of `sieve`'s instructions are inside
`run_loop`, and only about a quarter of those are the `match` and the operations. The rest is `Vec`
push and pop with capacity and bounds checks (15%), slice indexing (7%), pointer moves (8%), and the
per-instruction fuel check and overflow arithmetic (8%). That is about 40% of the program. It is the
price of `#![forbid(unsafe_code)]` plus per-instruction metering, and QuickJS pays neither. The register
spike (`docs/reg-spike.md`) measured what removing dispatches buys (4.6% to 13%); this profile says the
cost per dispatch, not the number of dispatches, is the larger target: about 50 instructions inside
`run_loop` per fuel unit. I cannot give QuickJS's figure, because it has no dispatch counter.

**Finding 3, named property access (not fixed).** `nbody` spends about 45% of its instructions (inclusive) in
`get_value`, `put_value` and what they call (`own_prop`, `Heap::get_own`, `Shape::find`) for reads and writes like
`a.vx -= dx * b.mass * mag`, and the interpreter workload spends about 20% finding `push`, `pop`, `length` and globals. QuickJS spends 16% in `find_own_property` for the same job and has no
inline caches either. So parity does not need new machinery, it needs the five-layer path (class match,
atom, `get_own`, shape probe, `get_value`) flattened. A shape-keyed inline cache would go beyond parity.

## What CI can and cannot cover

Hosted runners are shared VMs, so wall time on them is noise: on this VM QuickJS's own time varied by up
to 12% between runs. Three things do not depend on a quiet machine, and `.github/workflows/engine.yml`
runs them:

| Job | Runs on | Checks | Why it is exact |
|---|---|---|---|
| `arm64` | `ubuntu-24.04-arm` | tests, native arm64 against wasm32 on 361 programs, and fuel and peak memory of all 21 benchmark programs against baselines written on x86-64 (`tools/baseline-check.mjs`) | fuel and accounted memory are properties of the program and the engine |
| `wasm64` | `ubuntu-latest`, Chromium | native against wasm64 | same |
| `instructions` | x86-64 and arm64 | instructions retired by the engine and by QuickJS under valgrind for all 14 workloads, engine compared with a committed baseline per architecture (`tools/irbench.mjs`) | a deterministic program retires the same instructions every run, to within a few instructions in hundreds of millions. The gate counts only instructions in the engine's own binary, because libc is not ours: the first CI run, on an image with a newer glibc, retired 2% to 6% more instructions in `malloc` and `free` for the same engine, and failed a gate that counted the total. It allows 1% |

Instruction counts are a regression gate and a profile, not the speed bar. The geometric mean is 2.16x in
instructions against 2.10x in wasm time, but individual programs differ (`matmul` 3.5x in instructions and
2.2x in time, `array-pipeline` 1.6x and 1.8x), because the wasm JIT and the host CPU change what an
instruction costs. The bar needs wall time on a quiet machine. The workflow has a `bench` job for that: it
runs only when dispatched by hand and needs a self-hosted runner labelled `bench`, a machine with nothing
else running and turbo and power saving off. Until one exists, the wall-time numbers here are from one
shared VM.

The instruction baseline for x86-64 is `bench/ir-baseline.json`. The arm64 job prints "not compared" for
instructions, because counts differ by architecture; its artifact is the file to commit as the arm64
baseline once someone has looked at it.

The gate is deliberately tight, so an engine change that makes a program cost more instructions fails it until
someone looks: the first run after upstream's iterator work showed `closures` +2.6%, `interpreter` +2.3% and
`binary-trees` +1.6% in the engine's own instructions. Regenerate the baseline on purpose with
`node tools/irbench.mjs --out bench/ir-baseline.json` when a change is meant to cost that. Local and CI own-binary
counts agreed to 0.2% (`closures` 640.5 M and 639.1 M) on different glibc versions.

First arm64 run (`workflow_dispatch`, real aarch64 hardware): tests pass; native arm64 against wasm32 agree on
all 563 corpus programs (result, fuel, peak memory, collections); fuel and peak memory of all 21 benchmark
programs equal the baselines written on x86-64; engine ÷ QuickJS in instructions is 2.11x geomean on arm64
against 2.16x on x86-64, and the per-program ratios track each other (`sieve` 3.02x and 3.17x, `nbody`
3.24x and 3.46x, `matmul` 3.33x and 3.51x).

## Startup and size (`node bench/startup.mjs`)

| | QuickJS module | engine | ratio |
|---|---|---|---|
| session + `1` + teardown, median of 300 | 0.34 ms | 0.29 ms | 0.85x |
| wasm size, raw | 1,324,534 B | 937,135 B | 0.71x |
| wasm size, gzip | 470,892 B | 296,522 B | 0.63x |

Not a like-for-like win. The engine still has no `Number`, `Math`, `Date`, `JSON`, `RegExp`, typed
arrays or `Promise`, so its realm is smaller to build and its module smaller to ship. Both numbers rose when `String` landed upstream while I was measuring (startup 0.11 to 0.29 ms, size 0.60x to 0.71x raw), and will keep rising. The plan's bar is "within 1.5x of QuickJS's wasm size", and the right time to judge it is
once the builtins exist. The QuickJS module in this table also included the Rust front end, which has since been removed.

## Memory (`node bench/memory.mjs`)

Total wasm linear memory after a fresh instance runs one program, both modules started at the smallest
memory they accept (18 and 17 pages), so what the host must provide:

| program | QuickJS KiB | engine KiB | ratio | engine exact `memPeak` KiB |
|---|---|---|---|---|
| string-scan | 1,408 | 18,176 | 12.9x | 4,076 |
| binary-trees | 6,016 | 24,256 | 4.0x | 4,240 |
| text-processing | 6,272 | 18,944 | 3.0x | 10,745 |
| tokenizer | 2,048 | 5,824 | 2.8x | 1,966 |
| objects-oop | 3,072 | 7,232 | 2.4x | 1,711 |
| string-sort | 2,688 | 6,272 | 2.3x | 828 |
| sieve | 8,256 | 18,112 | 2.2x | 6,392 |
| array-pipeline | 3,392 | 6,400 | 1.9x | 1,945 |
| word-count | 1,600 | 2,752 | 1.7x | 555 |
| closures | 1,344 | 2,112 | 1.6x | 294 |
| others (5) | | | 1.05x to 1.1x | |
| **geometric mean** | | | **2.11x** | |

The engine's exact accounting (`memPeak`, counted on every allocation) is not what the host pays: on
`sieve` the host must provide 18 MB for a 6.4 MB accounted peak, and on `string-scan` 18 MB for 4 MB,
because Rust's `Vec` growth and dead strings leave memory the allocator cannot return to wasm. The worst
case, string concatenation, is a design gap rather than tuning: each `s = s + x` builds a new flat
string, while QuickJS keeps a rope (216 KiB in use against the engine's 4 MiB accounted). The plan lists
ropes; they are not built.

## What the engine does that QuickJS cannot, measured

* **Same heap on any platform.** For the same program QuickJS's live heap differs between x86-64 and
  wasm32 (pointer and value width): `array-pipeline` 2.05 MB native against 1.02 MB wasm, `quicksort`
  661 KB against 331 KB, `objects-oop` 2.84 MB against 1.67 MB, 1.4x to 2.0x on every program with a
  live set above 100 KB (end-of-run live bytes). The engine reports the same fuel, peak memory and
  collection count on both targets for all 361 corpus programs (`tools/determinism.mjs`, run by
  `check.sh`) and for 13,585 programs in the spike's three-mode check.
* **Fuel is exact and deterministic.** One unit per instruction and per allocation, so a limit stops a
  program at the same instruction everywhere (`tests/fastpaths.rs` stops a `push` loop at a given fuel
  and memory limit). QuickJS offers a host polling hook.
* **No `unsafe` in the engine.** 0 uses in 19,674 lines of Rust under `engine/src`, `forbid(unsafe_code)`
  at the crate root. The QuickJS core is 72,613 lines of C (`quickjs.c`, `libregexp.c`, `libunicode.c`,
  `dtoa.c`). I did not count vulnerabilities in either; the claim is about the language, not a bug
  count.
* **Not built:** snapshots (M5). The plan names them as a reason to replace QuickJS, and there is no
  measurement to show because the feature does not exist.

## A second environment: an E2B sandbox

The same 14 workloads, six runs of best-of-5 each, on an E2B sandbox (x86-64 Firecracker microVM,
2 vCPU, 473 MB, Intel Xeon at 2.7 GHz, Node 20.9) and, with the same build and script, on the 2.1 GHz Xeon
VM used above (Node 22.23). Raw sandbox runs are in `bench/second-env/e2b-*.json`; the summary below is
produced by `node tools/bench-spread.mjs e2b=bench/second-env/e2b-1.json,...`. The raw runs from the
first machine were not kept.

| | first machine | E2B sandbox |
|---|---|---|
| geomean engine / QuickJS | 2.14, sd 0.029, range 2.11 to 2.19 | 2.08, sd 0.048, range 2.01 to 2.13 |
| programs over 2x | 10 of 14 | 8 of 14 |
| median QuickJS spread per program | 3.0% | 1.6% |
| worst QuickJS spread per program | 24% | 28% |
| QuickJS time, `sieve` | 92 ms | 56 ms |

* **It is not a quiet machine.** The sandbox is the same class of shared microVM. Its geomean varies more
  from run to run than the first machine's, and its worst programs (`string-sort`, `word-count`) are as noisy.
  The six geomeans straddle 2.0, so this environment cannot say whether the engine meets the bar.
* **The ratio holds across hardware, per program it does not.** Geomean is about 2.1 on both. Per program
  it moves by up to 0.4: `nbody` 3.31 against 2.90, `binary-trees` 1.77 against 2.17, `closures` 1.53 against 1.74.
* **Two confounders are not separated:** the CPU and the Node (V8) version differ. The sandbox clock also
  advanced only while a client was connected, and a guest may not report steal time, so zero steal there is
  not evidence of no neighbours.
* **What would settle it:** a dedicated machine with pinned cores, same Node version, with a geomean sd of
  about 0.02 or less over six runs and a mean clear of 2.0.

## Tried and not kept: paying fuel in chunks

The interpreter loop charges one unit of fuel and checks whether to collect before every
instruction. Paying 256 instructions at a time (a `prepaid` counter in `Budget`: one decrement per
instruction, a chunk paid only when all of it fits under the limit, a charge that would cross the
limit first takes the unrun part back, an allocation that crosses the soft limit drops the prepay)
changes nothing a caller can see: `tests/fuel_exact.rs` ran nine programs under about 740 fuel
limits each and reproduced the outcome, fuel, peak memory, collections and heap fingerprint
exactly, and two deliberate breakages of the accounting each failed it.

It was removed because it did not make the engine faster where speed is judged:

| | upstream | with chunked fuel |
|---|---|---|
| native instructions retired, 14 workloads (geomean) | 1.818x QuickJS | 1.769x (-2.9%) |
| wasm32 engine time, 14 workloads, 5 alternating runs of best-of-5 | | +0.7%, inside the run-to-run spread |
| wasm32 `sieve`, median of 6 alternating runs | 188 ms | 205 ms |

Instructions retired fell on 13 of 14 programs (`sieve` -5.8%) and wall time on wasm32 did not
follow; a build with only the loop reverted to per-instruction charging was also slower than
upstream on `sieve` (199 ms), so part of the difference is code layout, not the technique. The
spread between runs on this machine is about 10 ms on a 190 ms program, so a 6% difference on one
program is borderline. The change is `dcf6fca` in the history if a quieter machine is available to
settle it.

## Tried and not kept: ways to shorten the interpreter loop

From the work of 28 December 2026. Each was measured in instructions on the 14 workloads.

| tried | result |
|---|---|
| the short ways of built-ins written into `run_loop` itself | 2% to 9% more on nine workloads: the loop keeps fewer values in registers |
| `#[cold]` on the slow paths | 1.122x to 1.130x of QuickJS |
| pushing a frame in line in the loop | more instructions |
| going straight to the next op after a read of a global | 4% more on `sieve`, `nbody` and `matmul` |
| a shape of its own for the global object; an op that compares a global with a constant | no gain worth the code |

`run_loop` is one function, and small edits move its registers and its stack slots, so a change to it has to be measured on all
workloads.

## What this does not cover

* Snapshots, which do not exist yet, and the speed of ES modules.
* A quiet machine. Both environments measured are shared VMs (the 2.1 GHz Xeon VM and an E2B sandbox), and
  neither is quiet enough to settle the 2x bar.

## Reproduce

```sh
scripts/build-wasm.sh                                   # fabric-guest.wasm (QuickJS)
(cd engine && cargo build --release && cd probe && cargo build --release --target wasm32-unknown-unknown)
# wall time: the current figures are six runs of each of these three, best of 5
node engine/bench/bench.mjs --reps 5 --programs workloads --no-write
node engine/bench/bench.mjs --reps 5 --programs library --no-write
node engine/bench/bench.mjs --reps 5 --no-write          # the micro programs
node engine/bench/memory.mjs --programs library
node engine/tools/irbench.mjs --programs library        # needs valgrind
node engine/bench/startup.mjs
./engine/target/release/t262 --dir language --dir built-ins --save /tmp/engine.tsv <test262-root>
node engine/tools/t262-qjs.mjs <test262-root> --save /tmp/qjs.tsv
node engine/tools/t262-compare.mjs /tmp/engine.tsv /tmp/qjs.tsv
node engine/bench/memory.mjs
node engine/tools/baseline-check.mjs                    # fuel and peak memory against the baselines
node engine/tools/irbench.mjs --check engine/bench/ir-baseline.json   # instructions, needs valgrind
node engine/tools/determinism.mjs                       # native vs wasm32, also run by check.sh

# the four engines. DIR: https://bellard.org/quickjs/quickjs-2026-06-04.tar.xz unpacked (sha256 b376e839b322978313d929fd20663b11ba58b75df5a46c126dd19ea2fa70ad2a)
node engine/bench/engines/compare.mjs --original DIR --rounds 9 --reps 3     # an idle machine
node engine/bench/engines/compare.mjs --original DIR --instructions          # needs valgrind
node engine/tools/t262-qjs.mjs <test262-root> --native DIR --timeout 30000 --no-default-skips --save /tmp/quickjs.tsv   # and vendor/quickjs
./engine/target/release/t262 --dir language --dir built-ins --no-default-skips --fuel 4000000000 --save /tmp/all.tsv <test262-root>
node engine/tools/t262-compare.mjs --all --root <test262-root> QuickJS=/tmp/quickjs.tsv fabric-engine=/tmp/all.tsv

# profiles (valgrind): the engine without the spike feature, and QuickJS built natively from the same source
(cd engine && CARGO_PROFILE_RELEASE_DEBUG=true cargo build --release --example runfile --target-dir target-prof)
valgrind --tool=callgrind --callgrind-out-file=eng.out engine/target-prof/release/examples/runfile engine/bench/workloads/sieve.js
gcc -O2 -D_GNU_SOURCE -Ivendor/quickjs main.c vendor/quickjs/{quickjs,libregexp,libunicode,dtoa}.c -lm -lpthread -o qjs-native
valgrind --tool=callgrind --callgrind-out-file=qjs.out ./qjs-native engine/bench/workloads/sieve.js
callgrind_annotate --inclusive=yes eng.out
```

`main.c` for the native QuickJS is twelve lines: `JS_NewRuntime`, `JS_NewContext`, read the file,
`JS_Eval(..., JS_EVAL_TYPE_GLOBAL)`, print the result.
