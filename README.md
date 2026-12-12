# quickjs-guest

An independent QuickJS redesign. The product is a WASM module: faster and leaner than the C engines it starts from, modular so pieces can be replaced, and extensively rewritten in Rust. JavaScript is the language the module runs. The implementation is Rust, with C only where a piece has not been replaced yet.

[Pull request 1](https://github.com/blyzer/quickjs-guest/pull/1) is the scaffold. Callers instantiate `fabric-guest.wasm`. They do not link QuickJS into their process, and they do not decide the engine’s shape.

## Scaffold

| Piece | Path | Today |
| --- | --- | --- |
| Rust edge | `src/lib.rs` | Sessions, eval, job pump, host calls, imported linear memory |
| Language core | `vendor/quickjs` | QuickJS-NG 0.18.0 (`6ec2310`), still C |
| Heap | `src/alloc.rs`, `src/libc.rs`, `src/fmt.c` | `malloc` and a byte cap. `memcpy` is a compiler builtin. `strtod`, libm, and `snprintf` are ours. `wasi-libc` is headers only |
| OS tail | `vendor/wasm-shim` | Clock and stdio stubs |

A single arithmetic or string expression is parsed, evaluated, and collected in Rust (`src/expr.rs`). Every other program still goes through QuickJS-NG's parser, interpreter, and collector. Hosts use the `qg_*` exports: a session, eval, a job pump, an interrupt import, and `hostCall` / `hostSync`.

## Build

Clang with a `wasm32` target, and the `wasm32-unknown-unknown` Rust standard library.

```sh
scripts/build-wasm.sh
```

That writes `fabric-guest.wasm` at the repository root.

## License

The Rust code is MIT. QuickJS-NG is MIT (`vendor/quickjs`). The wasi-libc slice is MIT / Apache-2.0 WITH LLVM-exception (`vendor/wasi-libc/NOTICE.md`).
