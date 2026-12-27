# quickjs-guest

An independent QuickJS redesign. The product is a WASM module that runs third-party JavaScript under limits its host sets, modular so pieces can be replaced, and extensively rewritten in Rust. JavaScript is the language the module runs. The implementation is Rust, with C only where a piece has not been replaced yet.

Callers instantiate `fabric-guest.wasm`. They do not link QuickJS into their process, and they do not decide the engine’s shape.

## Scaffold

| Piece | Path | Today |
| --- | --- | --- |
| Rust edge | `src/lib.rs` | Sessions, eval, job pump, host calls, imported linear memory |
| Language core | `vendor/quickjs` | QuickJS-NG 0.18.0 (`6ec2310`, with one function added, `JS_PollNext`) runs every program |
| Heap | `src/alloc.rs`, `src/libc.rs`, `src/fmt.c` | `malloc` and a byte cap. `memcpy` is a compiler builtin. `strtod`, libm, and `snprintf` are ours. `wasi-libc` is headers only (no `libc.a`) |
| OS tail | `vendor/wasm-shim` | Clock and stdio stubs |

`qg_eval` and `qg_eval_c` run a program on QuickJS. `var` bindings, `let`, `const` and `qg_set_*` values persist across evaluations. `hostSync`, `hostCall` and `print` are global bindings, so a script binding of the same name hides them, and `hostCall` returns a promise. Host sync asks for a size with a zero-capacity call, then writes once. When an evaluation ends, the promise jobs it queued run before `qg_eval` returns, as a host does after a script; the result is captured first. Hosts use the `qg_*` exports.

Earlier builds could also run some programs on a second, partial machine written in Rust, chosen with `qg_set_rust_front`. It has been removed, with that export. `qg_last_engine` remains and returns 2 once a program has run.

## Step limit

A program that QuickJS runs may take about 100 million steps and then fails with `instruction budget exceeded`. A step is a jump, a branch or a call, so one turn of a simple loop is about two. `qg_set_step_limit(session, steps)` changes the limit, and `0` removes it. The count is kept 10,000 steps at a time, starts again at each `qg_eval`, `qg_eval_c` and `qg_settle`, and carries on across `qg_poll`. It bounds how often a script loops and calls, not how long it runs, so a host should still stop long programs through `qg_should_interrupt`. Jobs that a program over the limit left queued are each stopped at their first step, up to 200,000 of them; any beyond that stay queued.

## Pending results

`qg_eval` returns 1 for a result, 2 for an error and 0 for pending, which is what a program whose value is a promise gives. Its queued jobs have not run yet. Call `qg_poll` until it returns 1 or 2, then read the result. A promise that waits on a host call stays pending until the host settles it with `qg_settle`. Evaluating again without polling gives up that result, and the queued jobs run only after the next program, so that program can read values from before them.

## The Rust engine (in progress)

`engine/` is the start of a Rust JavaScript engine meant to replace QuickJS: an arena heap with a precise collector, interned atoms, ropes, shapes, and exact deterministic fuel and memory accounting, plus a test262 runner, a differential runner against QuickJS, and benchmarks. It is a separate Cargo workspace and the module above does not use it yet. It is slower and larger than QuickJS-NG today, and uses more memory: [`docs/vs-quickjs.md`](docs/vs-quickjs.md) has the measurements. What it has instead is the same result, fuel and memory use on the platforms CI checks (x86-64, arm64, wasm32 and wasm64), an exact fuel limit, and no `unsafe` code of its own. See [`engine/README.md`](engine/README.md) and [`docs/engine-plan.md`](docs/engine-plan.md).

## Build

Clang with a `wasm32` target, and the `wasm32-unknown-unknown` Rust standard library.

```sh
scripts/build-wasm.sh
```

That writes `fabric-guest.wasm` at the repository root.

## License

The Rust code is MIT. QuickJS-NG is MIT (`vendor/quickjs`). The wasi-libc slice is MIT / Apache-2.0 WITH LLVM-exception (`vendor/wasi-libc/NOTICE.md`).
