# Register bytecode spike

Question: would a register-based bytecode beat the stack interpreter in `engine/src/vm/`
enough to justify switching? Bounded spike, measured. The spike is in `engine/src/vm/reg/`
behind the cargo feature `spike`; with the feature off the engine is byte-for-byte the
stack machine. Delete the directory and the `#[cfg(feature = "spike")]` lines to remove it.

## Decision

**Keep the stack machine. Do not switch.** Against the rule:

| Condition | Result |
|---|---|
| Register at least 15% faster than the **optimized** stack machine, geometric mean, wasm32 | **No.** On the shipped benchmark set 3.1% faster (0.969). On the same programs rewritten with locals inside a function, 14.5% faster (0.855): close to the line, not over it, and that set is not the one the 2x bar is measured on. |
| Gain holds on dynamic-keys, gc-live-set, prop-access | **No.** Shipped set: 0.992, 1.041, 1.024 (the register machine is slower than the fused stack machine on two of the three). With locals: 1.028, 0.972, 0.830. |
| Differential and determinism checks pass | **Yes.** 13,577 programs agree in three modes; native and wasm32 are identical in all three. |

The result is not close on the shipped benchmarks, and close but short on locals-heavy code.
Do not read the 14.5% as a pass: it is one set of nine programs on a noisy shared machine
(one program moves by up to 10% between runs), and three of its nine show no gain.

What the cheap fixes bought, by themselves: fused stack ops are 7% faster than the
unoptimized stack machine on the shipped set and 22% faster on the locals set (wasm32).
They are worth landing whatever else happens (see "What to do next").

## What was built

| File | Lines (code) | What |
|---|--:|---|
| `src/vm/reg/ir.rs` | 139 | The register instruction set (`RI`), 16 bytes like `Op`. |
| `src/vm/reg/lower.rs` | 785 | Stack bytecode to register code. Depth analysis, a virtual stack, dead-copy elimination, compare-and-branch fusion, destination forwarding, a parallel-move for permutations. |
| `src/vm/reg/run.rs` | 541 | The register interpreter. |
| `src/vm/reg/fuse.rs` | 68 | The control: superinstructions for the stack machine. |
| `src/vm/reg/ops.rs`, `mod.rs` | 163 | Shared operator semantics, mode switch, counters, `--dump`. |
| patches to the shipped files | 245 added, 3 changed | `code.rs` (fused `Op`s), `interp.rs` (frame kinds, delivery, unwind, fused arms), `mod.rs`, `realm.rs`; all `#[cfg(feature = "spike")]`. |
| `examples/vmrun.rs`, `tests/reg_diff.rs`, `tools/regdet.mjs`, `bench/regbench.mjs`, `bench/programs-fn/`, `corpus/spike-cases.js` | | Runner, differential test, determinism check, benchmark, locals variants, 91 extra programs. |

Three modes, chosen per machine with `reg::set_mode` (`--mode stack|fused|reg` on `vmrun`, `t262`, `ebench`;
`probe_set_mode` in the wasm probe):

* `stack`: the shipped interpreter, unchanged.
* `fused`: the control. A peephole pass over the same bytecode: compare-and-jump (`Lt; JumpIfFalse`),
  constant operands (`Num(c); Add`, and `GetLocal; Num; Add`), store-and-pop (`SetGlobal; Pop`,
  `SetLocal; Pop`, `SetProp; Pop`), and `GetGlobal; GetProp`, `GetLocal; GetProp`. A fused op replaces the
  first instruction of its pattern and skips the rest, so code length and every jump target are unchanged.
* `reg`: each function is lowered from the stack bytecode (so semantics are shared) and run by `run_reg`.
  A function that cannot be lowered stays on the stack interpreter, and frames of both kinds call each
  other. Only `finally` (`EndFinally`) is refused; 3 of 18,978 functions in the corpus hit it.
  The lowering covers more than the requested subset (closures, scopes, try/catch, for-in, getters,
  constructors) because it is a mechanical map of the stack ops.

Registers live in the same value stack: register `r` of a frame is `stack[base + r]`, locals first
(the same slots), then one register per operand depth, then 4 scratch. The collector scans the whole
stack, so GC roots, `MAX_FRAMES` and the native depth counter work unchanged. Both machines do the same
`budget.charge(1)` and `should_collect()` check before every dispatch.

### Fuel: how the cost model differs

Both machines charge one unit per instruction dispatched, before it runs, plus the same allocation
fuel. So fuel counts instructions of *that machine*: a fused op and a lowered register instruction are
one unit each. Stated relationship, checked by `tests/reg_diff.rs` on every program that does not trap:

`fuel(reg) <= fuel(stack)` and `fuel(fused) <= fuel(stack)`; the difference is exactly the instructions the
machine did not dispatch. Programs that end in a limit trap with the same trap in every mode, at different
points. Over the 13,577 programs: stack 271.7M, fused 186.4M, register 160.9M units. On the shipped benchmarks
register fuel is 0.82x stack fuel; on the locals set 0.47x.

This is a product-visible change if the engine switched: every budget a host chose against the stack
machine's fuel would buy 1.2x to 3.4x more work, and `bench/baseline.json`'s fuel column, any pinned fuel
number and the determinism fixtures would need regenerating. Determinism itself is unaffected (below).

## Measurements

Machine: shared 4-vCPU Intel Xeon 2.1 GHz, Node v22.23.5, 5 to 9 repetitions. Single numbers move by
up to 10% between runs on this machine; only geometric means over several programs are worth comparing. Results
are best of 9, with the modes and QuickJS interleaved inside every repetition so drift hits all alike.
"Instructions retired" is callgrind on the native build; there is no equivalent for wasm32 (V8 compiles it),
so wasm32 is wall time only. "Ratio" columns are `register / other`, below 1 means register is faster.

### wasm32, wall ms, shipped programs (`bench/programs`: top-level `var`s, i.e. global access)

| program | QuickJS | stack | fused | reg | reg/stack | reg/fused | stack/QJS | fused/QJS | reg/QJS |
|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| branchy | 101.1 | 149.5 | 138.4 | 121.2 | 0.811 | 0.876 | 1.48x | 1.37x | 1.20x |
| dynamic-keys | 14.2 | 39.3 | 37.3 | 37.0 | 0.940 | 0.992 | 2.77x | 2.63x | 2.61x |
| gc-live-set | 57.1 | 141.8 | 131.6 | 136.9 | 0.966 | 1.041 | 2.48x | 2.30x | 2.40x |
| loop-sum | 222.0 | 403.4 | 378.6 | 351.2 | 0.871 | 0.928 | 1.82x | 1.70x | 1.58x |
| object-alloc | 91.8 | 120.1 | 115.4 | 109.5 | 0.912 | 0.949 | 1.31x | 1.26x | 1.19x |
| prop-access | 122.7 | 308.2 | 273.1 | 279.7 | 0.907 | 1.024 | 2.51x | 2.23x | 2.28x |
| string-concat | 44.2 | 50.0 | 45.3 | 44.5 | 0.890 | 0.983 | 1.13x | 1.02x | 1.01x |
| **geometric mean** | | | | | **0.898** | **0.969** | 1.83x | 1.70x | 1.64x |

### wasm32, wall ms, same programs with the variables inside a function (`bench/programs-fn`: frame slots)

These are **not** the benchmark set the 2x bar uses. They exist because the shipped programs never touch a
frame slot, which is the one thing registers speed up. `fn/calls` and `fn/fib` are extra.

| program | QuickJS | stack | fused | reg | reg/stack | reg/fused | stack/QJS | fused/QJS | reg/QJS |
|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| fn/branchy | 60.1 | 120.8 | 60.1 | 40.2 | 0.333 | 0.669 | 2.01x | 1.00x | 0.67x |
| fn/calls | 27.3 | 66.0 | 56.7 | 44.6 | 0.676 | 0.787 | 2.42x | 2.07x | 1.63x |
| fn/dynamic-keys | 12.2 | 37.4 | 33.2 | 34.2 | 0.915 | 1.028 | 3.05x | 2.72x | 2.79x |
| fn/fib | 34.8 | 64.9 | 52.6 | 56.5 | 0.871 | 1.075 | 1.86x | 1.51x | 1.62x |
| fn/gc-live-set | 49.9 | 150.6 | 136.5 | 132.7 | 0.881 | 0.972 | 3.02x | 2.73x | 2.66x |
| fn/loop-sum | 128.9 | 272.6 | 172.4 | 110.6 | 0.406 | 0.642 | 2.11x | 1.34x | 0.86x |
| fn/object-alloc | 78.5 | 99.5 | 91.5 | 85.1 | 0.855 | 0.930 | 1.27x | 1.16x | 1.08x |
| fn/prop-access | 72.6 | 242.4 | 185.4 | 153.9 | 0.635 | 0.830 | 3.34x | 2.56x | 2.12x |
| fn/string-concat | 32.8 | 41.6 | 35.5 | 30.9 | 0.743 | 0.871 | 1.27x | 1.08x | 0.94x |
| **geometric mean** | | | | | **0.666** | **0.855** | 2.14x | 1.67x | 1.43x |

### Native: wall time, instructions retired, fuel, dispatches

Shipped programs:

| program | native ms stack / fused / reg | Ir (M) stack / fused / reg | Ir reg/stack | Ir reg/fused | fuel stack / fused / reg | dispatches stack → reg | per iteration |
|---|--:|--:|--:|--:|--:|--:|--:|
| branchy | 161 / 137 / 130 | 1891 / 1461 / 1359 | 0.718 | 0.930 | 25,750,313 / 18,250,308 / 17,250,305 | 25,750,024 → 17,250,016 | 25.8 → 17.3 |
| dynamic-keys | 46 / 47 / 46 | 355 / 348 / 346 | 0.973 | 0.992 | 1,001,265 / 881,259 / 881,258 | 680,022 → 560,015 | 17.0 → 14.0 |
| gc-live-set | 154 / 148 / 150 | 1721 / 1682 / 1673 | 0.972 | 0.995 | 5,400,345 / 4,740,337 / 4,740,334 | 4,140,032 → 3,480,021 | 18.8 → 15.8 |
| loop-sum | 352 / 351 / 333 | 4225 / 3547 / 3370 | 0.798 | 0.950 | 51,000,296 / 39,000,292 / 39,000,289 | 51,000,018 → 39,000,011 | 17.0 → 13.0 |
| object-alloc | 104 / 100 / 97 | 1312 / 1258 / 1243 | 0.948 | 0.989 | 8,400,313 / 7,500,308 / 7,500,306 | 6,300,020 → 5,400,013 | 21.0 → 18.0 |
| prop-access | 262 / 243 / 250 | 3312 / 2907 / 2925 | 0.883 | 1.006 | 31,000,354 / 24,000,348 / 27,000,346 | 26,000,037 → 22,000,029 | 26.0 → 22.0 |
| string-concat | 53 / 53 / 53 | 465 / 429 / 423 | 0.909 | 0.985 | 3,400,300 / 2,800,295 / 2,800,293 | 3,000,019 → 2,400,012 | 15.0 → 12.0 |
| **geometric mean** | native reg/stack 0.943, reg/fused 0.983 | | **0.881** | **0.978** | | | |

With locals:

| program | native ms stack / fused / reg | Ir (M) stack / fused / reg | Ir reg/stack | Ir reg/fused | fuel stack / fused / reg | dispatches stack → reg | per iteration |
|---|--:|--:|--:|--:|--:|--:|--:|
| fn/branchy | 102 / 62 / 50 | 1335 / 710 / 493 | 0.369 | 0.695 | 23,750,302 / 11,750,300 / 8,250,293 | 23,750,022 → 8,250,013 | 23.8 → 8.3 |
| fn/calls | 52 / 43 / 38 | 694 / 585 / 484 | 0.697 | 0.827 | 10,000,316 / 7,600,314 / 4,800,309 | 10,000,020 → 4,800,013 | 25.0 → 12.0 |
| fn/dynamic-keys | 50 / 46 / 46 | 338 / 327 / 312 | 0.924 | 0.954 | 1,001,266 / 801,262 / 561,258 | 680,022 → 240,014 | 17.0 → 6.0 |
| fn/fib | 53 / 46 / 51 | 640 / 507 / 561 | 0.876 | 1.107 | 7,627,732 / 5,085,250 / 4,131,817 | 7,627,455 → 4,131,540 | n/a (recursion) |
| fn/gc-live-set | 143 / 138 / 137 | 1627 / 1562 / 1510 | 0.928 | 0.967 | 5,400,321 / 4,080,316 / 3,200,309 | 4,140,027 → 1,940,015 | 18.8 → 8.8 |
| fn/loop-sum | 226 / 142 / 110 | 2941 / 1753 / 1006 | 0.342 | 0.574 | 51,000,297 / 27,000,295 / 15,000,290 | 51,000,018 → 15,000,011 | 17.0 → 5.0 |
| fn/object-alloc | 89 / 81 / 74 | 1183 / 1094 / 1021 | 0.863 | 0.934 | 8,400,314 / 6,600,311 / 5,400,307 | 6,300,020 → 3,300,013 | 21.0 → 11.0 |
| fn/prop-access | 182 / 149 / 124 | 2658 / 2083 / 1730 | 0.651 | 0.831 | 31,000,343 / 20,000,340 / 15,000,335 | 26,000,035 → 10,000,027 | 26.0 → 10.0 |
| fn/string-concat | 48 / 45 / 41 | 394 / 334 / 289 | 0.734 | 0.865 | 3,400,301 / 2,200,298 / 1,400,294 | 3,000,019 → 1,000,012 | 15.0 → 5.0 |
| **geometric mean** | native reg/stack 0.745, reg/fused 0.908 | | **0.670** | **0.848** | | | |

## Where the gain comes from

Dispatch counts per instruction kind (`vmrun --hist`, `spike_count` build) for the two loop programs:

| `loop-sum` | stack dispatches | register dispatches |
|---|---|---|
| shipped (globals) | GetGlobal 12.0M, Num 9.0M, SetGlobal 6.0M, InitLocal 6.0M, Add 6.0M, Lt 3.0M, JumpIfFalse 3.0M, Rem 3.0M, Jump 3.0M = 51.0M | GetGlobal 12.0M, SetGlobal 6.0M, Mov 6.0M, BinK 6.0M, JNotK 3.0M, Bin 3.0M, Jmp 3.0M = 39.0M |
| function (locals) | GetLocal 12.0M, Num 9.0M, Pop 6.0M, SetLocal 6.0M, Add 6.0M, Lt 3.0M, JumpIfFalse 3.0M, Rem 3.0M, Jump 3.0M = 51.0M | BinK 6.0M, JNotK 3.0M, Jmp 3.0M, Bin 3.0M = 15.0M |

* **Fewer dispatches** is the whole gain, and it is large only where the stack code is made of operand
  traffic: `GetLocal`, `Num`, `Pop`, `SetLocal`. With locals, loop-sum goes from 17 to 5 dispatches per
  iteration and 2,941M to 1,006M instructions retired. With globals the traffic that goes away is `Num`,
  `JumpIfFalse` (fused into the compare) and half of the `InitLocal`/`Pop`, 17 to 13 per iteration, and the
  rest is `GetGlobal` and `SetGlobal`, which are real work in both machines.
* **Fused compare-and-branch** is the second largest single piece, and the fused stack machine already
  gets it, which is why register/fused is so much closer than register/stack.
* **Fewer push/pop bounds checks**: not visible. Instructions retired per dispatch go *up* in the register
  machine (loop-sum with locals: 57.7 for stack, 64.9 fused, 67.0 register), because a three-operand
  instruction does three bounds-checked register accesses (`self.stack[base + r]`) where a stack op does
  one push or pop. Registers win by dispatching less, not by dispatching cheaper. Under
  `#![forbid(unsafe_code)]` an unchecked access is not available to either machine.
* **Nothing** on the three programs that miss the bar: profile below.

### Profile before and after (callgrind, native, inclusive of callees)

`prop-access` (shipped), stack `3,312M` Ir, register `2,925M` Ir:

| function | stack | register |
|---|--:|--:|
| `run_loop` / `run_reg` | 1,531M (46%) | 1,240M (42%) |
| `global_get` | 448M | 448M |
| `own_prop` | 308M | 308M |
| `Heap::get_own` | 224M | 224M |
| `get_obj` | 147M | 147M |
| `Shape::find` | 125M | 125M |
| `global_set` | 116M | 116M |
| `put_value` | 99M | 99M |

The register machine removes about 290M instructions from the loop itself and none from the 1,470M
spent in global and property lookup. That is the bar-missing cost.

`dynamic-keys` (stack 355M Ir): `malloc`/`free` 28%, the interpreter loop 11%, hashing a key 4%,
`number_to_string` 3%. `gc-live-set` (stack 1,721M): loop 14%, `malloc`/`free` 27%, `collect` 7%,
`number_to_string` 4%. In both, dispatch is a small part, so no bytecode format moves them.

`fn/loop-sum` is the opposite: 95% of the stack machine's 2,941M Ir is `run_loop` itself.

Measured upper bound on another lever, by deleting the per-instruction `budget.charge(1)` and
`should_collect()` in a throwaway build (not kept, it breaks fuel): `fn/loop-sum` 2,941M to 2,422M Ir on
the stack machine (-18%) and 1,006M to 862M on the register machine (-14%). Per-instruction bookkeeping
costs about as much as the whole difference between the machines on the shipped set.

## Cost side: what each machine needs

Lines: the spike adds about 1,700 lines of code in `reg/` and 245 in patches, to an engine whose
`compile.rs` is 1,605 lines and `interp.rs` 1,239. This is a *lowering*; a real switch would delete the
stack interpreter and make `compile.rs` emit registers directly, which means writing register allocation
there instead of lowering after the fact. The lowering sidesteps that by giving every operand depth a
fixed register, so the spike says nothing about the cost of a real allocator (more registers shared,
fewer moves), only what a fixed mapping costs and gains.

What was hard, in the order I hit it:

1. **Copy elimination needs an invalidation rule.** Treating `GetLocal` as an alias instead of a copy is
   where the gain is, and it is wrong if the local is written before the alias is read (`a + (a = 5)`,
   `g(a, (a = 2, a))`). Every write to a local, and every move of a depth register (`Swap`, `Insert1/2`)
   has to materialize live aliases first. Two cases in `corpus/spike-cases.js` pin this.
2. **Call windows.** `fn this arg...` must be contiguous registers, so arguments are copied into the
   window (`Mov` per argument). The stack machine gets this for free because the operands are already
   adjacent. Method calls (`Dup; GetProp; Swap`) took a special case to avoid five moves.
   `fn/fib` is slower on registers than fused on wasm32 for this reason (1.075).
3. **Control-flow merges and `&&`/`||`.** Values live across a jump must be in canonical registers, so the
   lowering needs a depth analysis (every join must agree, else `Unsupported`) and flushes at every jump.
4. **Exceptions.** A handler needs a register that receives the thrown value and a depth known at
   `TryEnter`; unwinding into a register frame must re-extend the stack, since callee frames truncated it.
   Done. `try/finally` is **not**: `EndFinally` pops a completion record whose depth differs per exit
   (`FinAction.drop`, `keep`), so the successor depth is not static. A real switch must redesign
   `finally`, not port it.
5. **GC roots and live ranges.** Registers above the live depth hold dead values and are still scanned,
   so garbage stays reachable until overwritten. Measured: no effect here (peak memory differs on 2 of
   13,577 programs, by under 0.1%; collection counts identical), but there is no liveness analysis, and
   the heap-accounting determinism the plan promises depends on it staying that way. Precise roots would
   need a per-safepoint live map.
6. **Two frame kinds.** Mixed mode needs `deliver`, a register-aware `unwind` and `push_frame`. That code
   exists only because both interpreters coexist; a switch deletes it.
7. **Generators and async (not built).** A suspended frame is a slice of the value stack: copy
   `nregs` values, `pc`, `env` and handlers out, and back in. The register window is larger than the stack
   machine's (locals + max depth + 4) and includes dead temporaries, so a snapshot copies and retains more.
   Not harder than for the stack machine, but not free, and it was not tried.
8. **Closures capturing registers.** Not an issue today: captured variables live in heap scopes
   (`GetEnv`/`SetEnv`), which the lowering maps one to one. Moving them into registers with open upvalues
   would add close-on-exit to `return`, `throw`, `break` and generator suspension. Not recommended.

## What to do next instead

In order of measured value for the bar (`dynamic-keys`, `gc-live-set`, `prop-access`):

1. **Land the fused stack ops** (`fuse.rs`, about 70 lines plus nine small interpreter arms): 7% on the
   shipped set, 22% with locals, wasm32. Cheapest result in this report. Fuel numbers change; regenerate
   `baseline.json`.
2. **Property and global access** (the plan's inline caches): 1,470M of prop-access's 3,312M Ir is
   `global_get`/`own_prop`/`get_own`/`Shape::find`/`put_value`, identical in every mode. A cache keyed on
   (shape, atom) at the access site, and a global slot cached in the instruction, address the one program
   family where both machines lose 2.3x to 2.6x to QuickJS.
3. **Allocation and key cost** for `dynamic-keys` and `gc-live-set`: over a quarter of instructions are
   `malloc`/`free`, plus `number_to_string` and key hashing. Interning numeric keys and a freelist for
   small cells attack these.
4. **Per-instruction bookkeeping**: fuel and the collect check on every dispatch cost 14% to 18% of
   instructions in tight loops. Charging fuel per basic block (still deterministic) and checking
   `should_collect()` only at allocating instructions and back-edges would recover most of it, in either machine.
   It changes the fuel numbers, so it should happen once, with item 1.

Revisit registers only after those, and only if the target is code that is mostly locals and arithmetic:
there the register machine is a real 1.5x over the unoptimized stack machine and about 1.17x over the fused one.

## What was not tested

* **Different machine.** One shared 4-vCPU Xeon. Wasm32 under another engine (Wasmtime, a different V8)
  may weigh bounds checks differently.
* **Real programs.** The corpus and the bench programs are loops, literals and operators. No program
  with a realistic call graph, closures in hot paths, or library calls (the library does not exist yet:
  no `Array`, `String`, `Math`).
* **A register allocator.** Only the fixed depth-to-register mapping. A real allocator could remove more
  moves (calls, arguments) and could not remove any of the lookup cost above.
* **Generators, async, `finally`, classes, destructuring, spread**: not built in the engine or the spike.
* **"Presized stack" control.** Removing `Vec::push` capacity checks needs unchecked writes, which
  `forbid(unsafe_code)` rules out; an index-based stack with a separate `sp` would be a rewrite of
  the interpreter and is what the register machine already is. Not done, so the control is the fused ops
  only. Likewise `GetLocal; GetLocal` pair fusion and specialising each operator per instruction (both
  machines dispatch arithmetic through one `match` on an operator tag).
* **Wasm instruction counts.** Not available; wall time only.
* **test262 with the register machine**: run with `t262 --mode reg|fused|stack`; the 3,530 passing tests
  are the same set in all three modes, but tests that fail or are unsupported were not compared.
* Statistical significance: five to nine repetitions, best-of; no confidence intervals.

## Checks

* `TEST262=<path> bash engine/tools/check.sh` with the feature off: all green (unit tests, native vs wasm32,
  8,180/8,180 against QuickJS, test262 ratchet 0 regressions, parse ratchet 0 regressions).
* `cargo test --release --features spike --test reg_diff`: 13,577 programs (7 shipped, 9 locals variants,
  8,180 corpus, 91 spike cases, 5,290 generated function-scoped operator cases): identical value or error in
  all three modes; `fuel(reg) <= fuel(stack)` and `fuel(fused) <= fuel(stack)`; register mode repeatable;
  functions lowered 18,975, not lowered 3 (`finally`).
* `node engine/tools/regdet.mjs`: 13,462 programs, native vs wasm32, three modes: identical value, fuel,
  peak memory and collection count.
* `t262 --mode reg|fused|stack --baseline baselines/test262-passing.tsv`: 0 regressions in each; the
  passing set is identical across modes.

## Reproduce

```sh
cd engine
# oracle for the benchmark
( cd .. && sh scripts/build-wasm.sh )
# the three builds the harness uses
cargo build --release --features spike --example vmrun --bins
cargo build --release --features spike,spike_count --example vmrun --target-dir target-count
( cd probe && cargo build --release --target wasm32-unknown-unknown --features spike --target-dir target-spike )
# correctness
cargo test --release --features spike --test reg_diff -- --nocapture
node tools/regdet.mjs
for m in stack fused reg; do ./target/release/t262 --mode $m --baseline baselines/test262-passing.tsv $TEST262; done
# the shipped gates, feature off
TEST262=$TEST262 bash tools/check.sh
# measurements
node bench/regbench.mjs --reps 9 --dir bench/programs,bench/programs-fn --json /tmp/rb.json
valgrind --tool=callgrind --callgrind-out-file=/tmp/cg.out ./target/release/examples/vmrun --mode reg bench/programs-fn/loop-sum.js
./target-count/release/examples/vmrun --mode reg --hist bench/programs-fn/loop-sum.js
./target/release/examples/vmrun --dump bench/programs-fn/loop-sum.js     # stack and register code side by side
```
