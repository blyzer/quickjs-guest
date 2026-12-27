# Register bytecode spike

Question: would a register-based bytecode beat the stack interpreter in `engine/src/vm/`
enough to justify switching? Bounded spike, measured. The spike is in `engine/src/vm/reg/`
behind the cargo feature `spike`; with the feature off the engine is byte-for-byte the
stack machine. Delete the directory and the `#[cfg(feature = "spike")]` lines to remove it.

## Decision

**Keep the stack machine. Do not switch.** Against the rule:

| Condition | Result |
|---|---|
| Register at least 15% faster than the **optimized** stack machine, geometric mean, wasm32 | **No.** On the shipped benchmark set 4.6% faster (0.954). On the same programs rewritten with locals inside a function, 13.1% faster (0.869): close to the line, not over it, and that set is not the one the 2x bar is measured on. An earlier run on the tree before the upstream merge gave 0.969 and 0.855. |
| Gain holds on dynamic-keys, gc-live-set, prop-access | **No.** Register/fused on the shipped set: 0.998, 0.971, 1.001, that is 0% to 3% faster, noise level. With locals: 1.035, 1.082, 0.841 (slower on two of the three, 16% faster on prop-access). |
| Differential and determinism checks pass | **Yes.** 13,700 programs agree in three modes; native and wasm32 give identical values, errors, fuel and collection counts in all three. Peak memory differs between native and wasm32 by a constant per function in every mode, including the shipped path; see "Found along the way". |

The result is not close on the shipped benchmarks, and close but short on locals-heavy code.
Do not read the 13.1% as a pass: it is one set of nine programs on a noisy shared machine
(one program moves by up to 10% between runs), and three of its nine show no gain.

What the cheap fixes bought, by themselves: fused stack ops are 6.5% faster than the
unoptimized stack machine on the shipped set and 21% faster on the locals set (wasm32).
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
| `examples/vmrun.rs`, `tests/reg_diff.rs`, `tools/regdet.mjs`, `bench/regbench.mjs`, `bench/programs-fn/`, `tests/spike-cases.js` | | Runner, differential test, determinism check, benchmark, locals variants, 91 extra programs. |

Three modes, chosen per machine with `reg::set_mode` (`--mode stack|fused|reg` on `vmrun`, `t262`, `ebench`;
`probe_set_mode` in the wasm probe):

* `stack`: the shipped interpreter, unchanged.
* `fused`: the control, **now also the shipped default** (`vm/fuse.rs`; the `spike` build starts in this mode). A peephole pass over the same bytecode: compare-and-jump (`Lt; JumpIfFalse`),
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
points. Over the 13,700 programs: stack 277.0M, fused 191.6M, register 166.0M units. On the shipped benchmarks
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
| branchy | 82.8 | 138.3 | 113.6 | 106.1 | 0.768 | 0.935 | 1.67x | 1.37x | 1.28x |
| dynamic-keys | 16.7 | 44.1 | 39.4 | 39.3 | 0.893 | 0.998 | 2.64x | 2.36x | 2.36x |
| gc-live-set | 65.7 | 162.0 | 161.5 | 156.8 | 0.968 | 0.971 | 2.46x | 2.46x | 2.39x |
| loop-sum | 222.7 | 382.3 | 356.1 | 305.2 | 0.798 | 0.857 | 1.72x | 1.60x | 1.37x |
| object-alloc | 93.5 | 124.8 | 120.1 | 115.3 | 0.924 | 0.960 | 1.34x | 1.28x | 1.23x |
| prop-access | 121.2 | 304.5 | 283.0 | 283.3 | 0.930 | 1.001 | 2.51x | 2.34x | 2.34x |
| string-concat | 41.1 | 46.9 | 47.9 | 46.0 | 0.981 | 0.961 | 1.14x | 1.17x | 1.12x |
| **geometric mean** | | | | | **0.891** | **0.954** | 1.84x | 1.72x | 1.64x |

### wasm32, wall ms, same programs with the variables inside a function (`bench/programs-fn`: frame slots)

These are **not** the benchmark set the 2x bar uses. They exist because the shipped programs never touch a
frame slot, which is the one thing registers speed up. `fn/calls` and `fn/fib` are extra.

| program | QuickJS | stack | fused | reg | reg/stack | reg/fused | stack/QJS | fused/QJS | reg/QJS |
|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| fn/branchy | 62.2 | 117.8 | 60.5 | 42.2 | 0.358 | 0.698 | 1.90x | 0.97x | 0.68x |
| fn/calls | 29.7 | 76.1 | 63.9 | 52.2 | 0.685 | 0.817 | 2.56x | 2.15x | 1.75x |
| fn/dynamic-keys | 12.3 | 37.5 | 36.5 | 37.8 | 1.009 | 1.035 | 3.04x | 2.96x | 3.07x |
| fn/fib | 51.7 | 101.6 | 80.3 | 88.3 | 0.870 | 1.100 | 1.96x | 1.55x | 1.71x |
| fn/gc-live-set | 54.7 | 150.5 | 127.7 | 138.2 | 0.918 | 1.082 | 2.75x | 2.33x | 2.52x |
| fn/loop-sum | 121.0 | 269.8 | 169.1 | 102.7 | 0.381 | 0.607 | 2.23x | 1.40x | 0.85x |
| fn/object-alloc | 81.9 | 93.5 | 91.5 | 79.6 | 0.851 | 0.870 | 1.14x | 1.12x | 0.97x |
| fn/prop-access | 56.5 | 232.8 | 189.4 | 159.2 | 0.684 | 0.841 | 4.12x | 3.35x | 2.82x |
| fn/string-concat | 29.4 | 37.6 | 32.2 | 29.2 | 0.778 | 0.908 | 1.28x | 1.09x | 0.99x |
| **geometric mean** | | | | | **0.687** | **0.869** | 2.17x | 1.72x | 1.49x |

### Native: wall time, instructions retired, fuel, dispatches

Shipped programs:

| program | native ms stack / fused / reg | Ir (M) stack / fused / reg | Ir reg/stack | Ir reg/fused | fuel stack / fused / reg | dispatches stack → reg | per iteration |
|---|--:|--:|--:|--:|--:|--:|--:|
| branchy | 154 / 131 / 107 | 1888 / 1463 / 1363 | 0.722 | 0.932 | 25,750,666 / 18,250,661 / 17,250,658 | 25,750,024 → 17,250,016 | 25.8 → 17.3 |
| dynamic-keys | 48 / 46 / 48 | 354 / 348 / 346 | 0.975 | 0.995 | 1,001,618 / 881,612 / 881,611 | 680,022 → 560,015 | 17.0 → 14.0 |
| gc-live-set | 153 / 137 / 153 | 1716 / 1678 / 1669 | 0.973 | 0.995 | 5,400,698 / 4,740,690 / 4,740,687 | 4,140,032 → 3,480,021 | 18.8 → 15.8 |
| loop-sum | 361 / 342 / 293 | 4204 / 3532 / 3382 | 0.804 | 0.958 | 51,000,649 / 39,000,645 / 39,000,642 | 51,000,018 → 39,000,011 | 17.0 → 13.0 |
| object-alloc | 111 / 110 / 102 | 1321 / 1268 / 1254 | 0.950 | 0.989 | 8,400,666 / 7,500,661 / 7,500,659 | 6,300,020 → 5,400,013 | 21.0 → 18.0 |
| prop-access | 251 / 240 / 228 | 3287 / 2887 / 2929 | 0.891 | 1.015 | 31,000,707 / 24,000,701 / 27,000,699 | 26,000,037 → 22,000,029 | 26.0 → 22.0 |
| string-concat | 52 / 52 / 48 | 466 / 431 / 425 | 0.912 | 0.987 | 3,400,653 / 2,800,648 / 2,800,646 | 3,000,019 → 2,400,012 | 15.0 → 12.0 |
| **geometric mean** | native reg/stack 0.886, reg/fused 0.945 | | **0.885** | **0.981** | | | |

With locals:

| program | native ms stack / fused / reg | Ir (M) stack / fused / reg | Ir reg/stack | Ir reg/fused | fuel stack / fused / reg | dispatches stack → reg | per iteration |
|---|--:|--:|--:|--:|--:|--:|--:|
| fn/branchy | 100 / 58 / 49 | 1332 / 718 / 499 | 0.375 | 0.696 | 23,750,655 / 11,750,653 / 8,250,646 | 23,750,022 → 8,250,013 | 23.8 → 8.3 |
| fn/calls | 44 / 39 / 36 | 691 / 584 / 487 | 0.705 | 0.834 | 10,000,669 / 7,600,667 / 4,800,662 | 10,000,020 → 4,800,013 | 25.0 → 12.0 |
| fn/dynamic-keys | 50 / 42 / 44 | 337 / 327 / 314 | 0.931 | 0.960 | 1,001,619 / 801,615 / 561,611 | 680,022 → 240,014 | 17.0 → 6.0 |
| fn/fib | 49 / 46 / 41 | 639 / 506 / 565 | 0.886 | 1.118 | 7,628,085 / 5,085,603 / 4,132,170 | 7,627,455 → 4,131,540 | n/a (recursion) |
| fn/gc-live-set | 118 / 127 / 122 | 1623 / 1558 / 1507 | 0.929 | 0.967 | 5,400,674 / 4,080,669 / 3,200,662 | 4,140,027 → 1,940,015 | 18.8 → 8.8 |
| fn/loop-sum | 199 / 108 / 97 | 2920 / 1756 / 1024 | 0.351 | 0.583 | 51,000,650 / 27,000,648 / 15,000,643 | 51,000,018 → 15,000,011 | 17.0 → 5.0 |
| fn/object-alloc | 94 / 85 / 81 | 1192 / 1105 / 1032 | 0.866 | 0.934 | 8,400,667 / 6,600,664 / 5,400,660 | 6,300,020 → 3,300,013 | 21.0 → 11.0 |
| fn/prop-access | 142 / 121 / 123 | 2633 / 2075 / 1736 | 0.659 | 0.837 | 31,000,696 / 20,000,693 / 15,000,688 | 26,000,035 → 10,000,027 | 26.0 → 10.0 |
| fn/string-concat | 44 / 43 / 41 | 395 / 337 / 292 | 0.740 | 0.867 | 3,400,654 / 2,200,651 / 1,400,647 | 3,000,019 → 1,000,012 | 15.0 → 5.0 |
| **geometric mean** | native reg/stack 0.777, reg/fused 0.943 | | **0.677** | **0.853** | | | |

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
  machine (loop-sum with locals: 57.3 for stack, 65.0 fused, 68.3 register), because a three-operand
  instruction does three bounds-checked register accesses (`self.stack[base + r]`) where a stack op does
  one push or pop. Registers win by dispatching less, not by dispatching cheaper. Under
  `#![forbid(unsafe_code)]` an unchecked access is not available to either machine.
* **Nothing** on the three programs that miss the bar: profile below.

### Profile before and after (callgrind, native, inclusive of callees)

`prop-access` (shipped), stack `3,287M` Ir, register `2,929M` Ir:

| function | stack | register |
|---|--:|--:|
| `run_loop` / `run_reg` | 1,527M (46%) | 1,261M (43%) |
| `global_get` | 441M | 441M |
| `own_prop` | 304M | 304M |
| `Heap::get_own` | 220M | 220M |
| `get_obj` | 147M | 147M |
| `Shape::find` | 125M | 125M |
| `global_set` | 114M | 114M |
| `put_value` | 101M | 101M |

The register machine removes about 270M instructions from the loop itself and none from the 1,450M
spent in global and property lookup. That is the bar-missing cost.

`dynamic-keys` (stack 354M Ir): `malloc`/`free` 31%, formatting the number into the key string 12%
(`number_to_string`, `flt2dec`, `fmt`), the interpreter loop 11%, hashing a key 4%. `gc-live-set`
(stack 1,716M): `malloc`/`free` 32%, loop 14%, number formatting 13%, `collect` 7%. In both, dispatch
is a small part, so no bytecode format moves them.

`fn/loop-sum` is the opposite: 95% of the stack machine's instructions are `run_loop` itself.

Measured upper bound on another lever, by deleting the per-instruction `budget.charge(1)` and
`should_collect()` in a throwaway build (not kept, it breaks fuel; measured before merging the upstream
commits, which do not touch the loops): `fn/loop-sum` 2,941M to 2,422M Ir on the stack machine (-18%)
and 1,006M to 862M on the register machine (-14%). Per-instruction bookkeeping costs about as much as the
whole difference between the machines on the shipped set.

## Cost side: what each machine needs

Lines: the spike adds about 1,700 lines of code in `reg/` and 245 in patches, to an engine whose
`compile.rs` is 1,606 lines and `interp.rs` 1,265. This is a *lowering*; a real switch would delete the
stack interpreter and make `compile.rs` emit registers directly, which means writing register allocation
there instead of lowering after the fact. The lowering sidesteps that by giving every operand depth a
fixed register, so the spike says nothing about the cost of a real allocator (more registers shared,
fewer moves), only what a fixed mapping costs and gains.

What was hard, in the order I hit it:

1. **Copy elimination needs an invalidation rule.** Treating `GetLocal` as an alias instead of a copy is
   where the gain is, and it is wrong if the local is written before the alias is read (`a + (a = 5)`,
   `g(a, (a = 2, a))`). Every write to a local, and every move of a depth register (`Swap`, `Insert1/2`)
   has to materialize live aliases first. Two cases in `tests/spike-cases.js` pin this.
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
   13,700 programs, by under 0.1%; collection counts identical), but there is no liveness analysis, and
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

1. **Land the fused stack ops** (`fuse.rs`, about 70 lines plus nine small interpreter arms): 6.5% on the
   shipped set, 21% with locals, wasm32. Cheapest result in this report. Fuel numbers change; regenerate
   `baseline.json`.
2. **Property and global access** (the plan's inline caches): 1,450M of prop-access's 3,287M Ir is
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
there the register machine is a real 1.45x over the unoptimized stack machine and about 1.15x over the fused one.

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
* **test262 with the register machine**: run with `t262 --mode reg|fused|stack`; the 5,030 passing tests
  are the same set in all three modes, but tests that fail or are unsupported were not compared.
* Statistical significance: five to nine repetitions, best-of; no confidence intervals.

## Checks

All run on the merged tree (this branch plus the two upstream commits for `Object` statics and
`Function.prototype`, which landed while the spike was being written).

* `TEST262=<path> bash engine/tools/check.sh` with the feature off: all green (unit tests, native vs wasm32,
  8,303/8,303 against QuickJS, test262 ratchet 0 regressions, parse ratchet 0 regressions).
* `cargo test --release --features spike --test reg_diff`: 13,700 programs (7 shipped, 9 locals variants,
  8,303 corpus, 91 spike cases, 5,290 generated function-scoped operator cases): identical value or error in
  all three modes; `fuel(reg) <= fuel(stack)` and `fuel(fused) <= fuel(stack)`; register mode repeatable;
  functions lowered 19,138, not lowered 3 (`finally`).
* `node engine/tools/regdet.mjs`: 13,585 programs, native vs wasm32, three modes: identical value or error,
  fuel and collection count. Peak memory is not identical; see below.
* `t262 --mode reg|fused|stack --baseline baselines/test262-passing.tsv`: 0 regressions in each; 5,030 tests
  pass in each mode and the passing sets are identical.

## Found along the way

**Peak memory differs between native and wasm32, in every mode, on the shipped path.** `regdet.mjs`
compares `mem_peak` as well as value, fuel and collections: the difference is a multiple of 40 bytes
(40 on 8,152 programs, 80 on 5,397, 120 on 20, and a few other multiples), so it is per function, not
per allocation. The charge for a module's code in `Vm::exec_module` uses `size_of::<Op>()`, `size_of::<Code>()`
and `size_of::<char>()` (`reserve_external`, from the `Object` statics commit), and `size_of::<Code>()` is not the
same on a 64-bit and a 32-bit target. The plan says the heap must be the same on any platform, and
`tools/determinism.mjs` does not see this because it runs the M0 evaluator's workload, not the VM.
I did not change it. I did not check a clean checkout of that commit, but the stack mode here is the shipped
path with the spike's `cfg` lines inactive, and the register mode charges the same bytes (its code is not
counted), so the spike cannot be the cause. A fixed per-function constant in place of `size_of::<Code>()`
would close it; `regdet.mjs` would then report zero.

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

## Main's own VM (`src/vm/`), with and without the fused ops

The spike above measured `engine/`. When this was written, main shipped a different, much simpler stack VM at `src/vm/` (about 5,100
lines) in front of QuickJS. This section applies the same control, fused ops, to that VM and measures it.
Nothing under `src/` on this branch changed: the patch lives at `engine/bench/main-vm/fused-ops.patch` and was
built in a scratch worktree of `origin/main` (`4f1f4c3`).

**Method.** wasm32 in node, one fresh session per run, `qg_eval` timed. Best of 6 (3 rounds of 2), base and
fused builds interleaved. Raw rows: `engine/bench/main-vm/results.jsonl`. Programs are
`engine/bench/programs-main*`, the bench programs with one declarator per `var`.

**What I got wrong first.** Main's Rust machine refuses `var a = 0, b = 0;` and several other forms, and the
whole program then runs on QuickJS (`qg_last_engine` = 2). The bench programs as written all do that, so my
first fused-vs-base comparison measured QuickJS twice and showed no change. A dispatch counter
(`qg_dbg_dispatched`) is what exposed it: 0 dispatches on those runs. After splitting the declarators, all
programs but `dynamic-keys` run on the Rust machine (`o['key' + i] = i` still falls through, so it is excluded
below). `loop-sum` is scaled to 1M iterations because the program must fit main's 50M-step budget (3M iterations
hit it), and `string-concat` to 20k appends.

**Fused ops added** (same three as the control above): `Lt/Gt/Le/Ge` + `JumpIfFalse`, `Load` + `Const` + binary
operator, `Store` + `Pop`; plus a presized frame stack. Each fast path applies only to plain numbers and
initialised, non-live bindings. Anything else runs the original ops. Fuel is one step per dispatch, so fused
programs spend fewer steps, as in the spike.

| program | base ms | fused ms | fused/base | dispatches base | fused | base / QuickJS |
|---|---|---|---|---|---|---|
| top-level branchy | 2117 | 1525 | 0.72 | 25.8M | 17.8M | 18.1x |
| top-level gc-live-set | 793 | 708 | 0.89 | 4.6M | 3.7M | 10.8x |
| top-level loop-sum | 1461 | 1085 | 0.74 | 17.0M | 11.0M | 17.6x |
| top-level object-alloc | 1228 | 1094 | 0.89 | 7.5M | 6.3M | 11.4x |
| top-level prop-access | 4308 | 3956 | 0.92 | 26.0M | 22.0M | 29.7x |
| top-level string-concat | 127 | 124 | 0.97 | 0.30M | 0.22M | 25.8x |
| **top-level geomean** | | | **0.851** | ratio 0.757 | | |
| function branchy | 1338 | 644 | 0.48 | 23.8M | 13.8M | 18.6x |
| function gc-live-set | 698 | 535 | 0.77 | 4.6M | 3.3M | 10.3x |
| function loop-sum | 937 | 430 | 0.46 | 17.0M | 9.0M | 18.4x |
| function object-alloc | 1065 | 861 | 0.81 | 7.5M | 5.7M | 11.5x |
| function prop-access | 3540 | 2917 | 0.82 | 26.0M | 20.0M | 43.3x |
| function string-concat | 116 | 110 | 0.94 | 0.30M | 0.18M | 31.8x |
| **function geomean** | | | **0.689** | ratio 0.652 | | |

`calls` (642 to 487 ms) and `fib` (1456 to 947 ms) also run on the Rust machine and improve 24% and 35%. They are
not in the geomeans because there is no QuickJS reference for them here.

QuickJS reference: the same programs forced onto QuickJS inside the same module (comma declarators), same
sizes. The ratio is for base only. Main's Rust machine is 10x to 43x slower than the C engine it sits in front
of on these programs, so it is nowhere near a 2x bar.

**Where the time goes.** A throwaway build (`sweep64`, fused plus `sweep_held` every 64 steps instead of every
step) shows that the per-instruction `sweep_held` call, which allocates a vector and walks the live opaque ids on
every dispatch, costs about as much as everything fusing removes:

| geomean over the six programs | fused/base | fused+sweep64/fused | fused+sweep64/base |
|---|---|---|---|
| top-level | 0.851 | 0.622 | 0.529 |
| function | 0.689 | 0.519 | 0.357 |

Function `loop-sum` goes 937 ms, 430 ms, 194 ms. The sweep experiment changes when held QuickJS values are
released, so it is an attribution result, not a proposed change. Two more costs sit in the same code: `Store`
clones the binding name `String` on every execution, and at top level it calls `global_assign_kind` across the
C boundary each time. The `StorePop` fast path skips both for function-scoped bindings, which is why the function
rows gain more than their dispatch ratio.

**Reading it.** The fused ops are worth landing in main's VM: 15% faster on top-level programs and 31% on
function-scoped ones, with identical results on every program. They are not the main cost. The per-step
`sweep_held` is the larger one, then per-store name clones and boundary calls. A register machine there would
remove the same dispatches the fused ops do and none of those. Caveats: one machine, best of 6, no interval
estimates; fused-op equivalence was checked only by the identical results of these 14 programs plus `calls` and
`fib`, not by main's own smoke tests (`scripts/smoke.mjs` was not run on the fused build). The `-c` builds also
carry one relaxed atomic add per dispatch for the counter, in base and fused alike.

Reproduce: `git worktree add /tmp/main-wt 4f1f4c3`, `git -C /tmp/main-wt apply
engine/bench/main-vm/fused-ops.patch`, then `cargo build --target wasm32-unknown-unknown --release` (base) and
with `--features fused` (fused) or `--features fused,sweep64`. Copy the wasm files out between builds. Then
`node engine/bench/main-vm/bench.mjs <wasm> 2 engine/bench/programs-main engine/bench/programs-main-fn`, and
`engine/bench/main-vm/dispatch.mjs` for dispatch counts.
