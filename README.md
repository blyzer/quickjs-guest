# quickjs-guest

A WASM guest engine. The module is QuickJS-NG (C) behind a Rust host. A caller loads `fabric-guest.wasm`. It does not link QuickJS into its own process.

omp-fabric is one caller. It instantiates the committed artifact in `src/runtime/fabric-guest.wasm`. The engine sources stay in this repository.

## What is Rust, what is C

Rust (`src/lib.rs`) owns the WASM instance: sessions, the host-call promise bridge, the interrupt handler, eval, and the job pump. The linear memory is imported so the caller can set a maximum for that execution.

QuickJS-NG stays the language engine, vendored at `vendor/quickjs` from commit `6ec2310` (0.18.0). `vendor/wasi-libc` supplies malloc and libm for `wasm32-unknown-unknown`. `vendor/wasm-shim` is the clock and stdio tail. The only host imports are `env.memory` and the `fg_*` functions.

This is not a Rust rewrite of the parser, bytecode compiler, or garbage collector.

## Build

Requires clang with a `wasm32` target and the `wasm32-unknown-unknown` Rust standard library.

```sh
scripts/build-wasm.sh
```

The script writes `fabric-guest.wasm` at the repository root. Copy that file to the caller. `cargo` is not part of the caller's test run.

## Host contract

Each instantiation imports:

| Import | Role |
| --- | --- |
| `env.memory` | Linear memory. Minimum 18 pages. The caller sets the maximum. |
| `env.fg_host_call` | Start an async host call. |
| `env.fg_host_sync` | Synchronous host helper. |
| `env.fg_host_print` | Guest `print`. |
| `env.fg_should_interrupt` | Deadline and cancellation. |
| `env.fg_host_now_us` | Clock, microseconds. |

Exports include `fg_session_new`, `fg_session_free`, `fg_eval`, `fg_poll`, `fg_settle_host`, `fg_install_gate`, `fg_reject_gate`, and `fg_alloc` / `fg_dealloc`.

`JS_ThrowStackOverflow` in the vendored QuickJS is patched so recursion overflow stays a catchable `InternalError` whose message contains `stack overflow`. Upstream QuickJS-NG marks `JS_ThrowInternalError` uncatchable.

## License

The Rust host is MIT. QuickJS-NG is MIT (`vendor/quickjs`). The wasi-libc slice is MIT / Apache-2.0 WITH LLVM-exception (`vendor/wasi-libc/NOTICE.md`).
