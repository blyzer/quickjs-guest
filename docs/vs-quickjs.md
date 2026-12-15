# The engine against QuickJS

`docs/engine-plan.md` defines "better" as acceptance criteria. This page measures the ones that compare
against QuickJS-NG (the copy vendored in `fabric-guest.wasm`): conformance, speed on realistic programs,
startup and size. Determinism, exact fuel and `forbid(unsafe_code)` are properties QuickJS does not have,
so there is nothing to divide by. They are checked by `tools/check.sh`.

Numbers below come from one 2.1 GHz Xeon VM under Node 22, on the merged tree after upstream's `String` work (`308ab97`).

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
three `for`/`continue` scope tests); I have not checked whether those are QuickJS bugs or differences in how
the runner drives it. QuickJS passes 29,256 the engine does not.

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

`bench/workloads/` has ten programs written in the part of JavaScript the engine runs today: no `String`
methods beyond `length` and indexing, `Math`, `JSON`, `RegExp`, classes, arrows or `arguments`. Each result is checked against QuickJS.
wasm32 in the same Node, best of 7 (`node bench/bench.mjs --programs workloads --out workloads-baseline.json`).

| program | what it does | QuickJS ms | engine32 ms | ratio |
|---|---|---|---|---|
| sieve | array reads and writes, nested loops | 87.6 | 313.6 | 3.58x |
| interpreter | switch dispatch, array stack | 83.0 | 261.5 | 3.15x |
| objects-oop | constructors, prototype calls | 52.6 | 126.7 | 2.41x |
| matmul | arrays of arrays, float arithmetic | 22.3 | 51.5 | 2.31x |
| quicksort | recursion, indexing, swaps | 54.2 | 117.8 | 2.17x |
| array-pipeline | map, filter, reduce, sort with callbacks | 30.7 | 66.1 | 2.16x |
| binary-trees | allocation, recursion, garbage | 97.6 | 207.0 | 2.12x |
| word-count | object as hash map, dynamic keys | 38.5 | 75.4 | 1.96x |
| closures | closure creation and calls | 44.8 | 83.4 | 1.86x |
| string-scan | concatenation, indexing | 24.7 | 36.1 | 1.46x |
| **geometric mean** | | | | **2.25x** |

The seven micro programs in `bench/programs` give 1.77x on the same build, so the "within 2x" bar holds on
loops and fails on realistic programs: 7 of 10 are over 2x, and the two worst are array indexing (sieve) and
a dispatch loop (interpreter). I have not profiled those two. The micro result that dynamic keys and property
access were over 2x points at the same place, but that is a guess until someone profiles it.

The `hybrid` column in the same run is the shipped module with the Rust VM from `src/vm/` in front of
QuickJS. `binary-trees` is the one workload it runs itself, and it takes 4,222 ms against QuickJS's 96 ms, about
44x slower. The other nine fall through to QuickJS and match it.

## Startup and size (`node bench/startup.mjs`)

| | QuickJS module | engine | ratio |
|---|---|---|---|
| session + `1` + teardown, median of 300 | 0.34 ms | 0.29 ms | 0.85x |
| wasm size, raw | 1,324,534 B | 937,135 B | 0.71x |
| wasm size, gzip | 470,892 B | 296,522 B | 0.63x |

Not a like-for-like win. The engine still has no `Number`, `Math`, `Date`, `JSON`, `RegExp`, typed
arrays or `Promise`, so its realm is smaller to build and its module smaller to ship. Both numbers rose when `String` landed upstream while I was measuring (startup 0.11 to 0.29 ms, size 0.60x to 0.71x raw), and will keep rising. The plan's bar is "within 1.5x of QuickJS's wasm size", and the right time to judge it is
once the builtins exist. The QuickJS module also includes the Rust front end.

## What this does not cover

* Memory per program. The engine reports exact peak bytes (`memPeak` in the baselines). QuickJS's number
  would have to come from its allocator hook, which this harness does not read.
* Anything that needs a builtin the engine lacks, which is most real code. A workload that parses JSON or
  matches a regexp cannot run on the engine yet, so it cannot be compared.
* Variance. One machine, best of 7, no intervals.

## Reproduce

```sh
scripts/build-wasm.sh                                   # fabric-guest.wasm (QuickJS)
(cd engine && cargo build --release && cd probe && cargo build --release --target wasm32-unknown-unknown)
node engine/bench/bench.mjs --reps 7 --programs workloads --out workloads-baseline.json
node engine/bench/startup.mjs
./engine/target/release/t262 --save /tmp/engine.tsv <test262-root>
node engine/tools/t262-qjs.mjs <test262-root> --save /tmp/qjs.tsv
node engine/tools/t262-compare.mjs /tmp/engine.tsv /tmp/qjs.tsv
```
