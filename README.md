# quickjs-guest

An independent QuickJS redesign. The product is a WASM module: faster and leaner than the C engines it starts from, modular so pieces can be replaced, and extensively rewritten in Rust. JavaScript is the language the module runs. The implementation is Rust, with C only where a piece has not been replaced yet.

Callers instantiate `fabric-guest.wasm`. They do not link QuickJS into their process, and they do not decide the engine’s shape.

## Scaffold

| Piece | Path | Today |
| --- | --- | --- |
| Rust edge | `src/lib.rs` | Sessions, eval, job pump, host calls, imported linear memory |
| Language core | `src/vm/`, `src/regexp.rs`, `src/unicode.rs`, `vendor/quickjs` | Rust bytecode for statements, calls, member access, and `hostCall`. QuickJS-NG 0.18.0 (`6ec2310`) still stores objects and promises, and runs syntax the parser refuses |
| Heap | `src/alloc.rs`, `src/libc.rs`, `src/fmt.c` | `malloc` and a byte cap. `memcpy` is a compiler builtin. `strtod`, libm, and `snprintf` are ours. `wasi-libc` is headers only |
| OS tail | `vendor/wasm-shim` | Clock and stdio stubs |

Statements the Rust parser accepts (`src/vm/`) compile to bytecode and run on a mark-and-sweep heap. `var` bindings are written through to the QuickJS global object, and a name the Rust machine does not own is loaded from that object at runtime. `var` bindings and `qg_set_*` values persist across evaluations. `let` and `const` stay in their block, and an undeclared name is a `ReferenceError`. `obj.name`, `obj.name(args)`, and `obj.name = value` run here. The property operation still uses the QuickJS object, including getters and `this`. Loose `==` / `!=`, object literals, and a raw newline in a string fall through to QuickJS-NG. `1--2` is a `SyntaxError` on this machine. `/pattern/.test(...)` uses the regexp subset; an unsupported escape does too. The interpreter polls `qg_should_interrupt` on one budget shared by every call. `hostSync`, `hostCall`, and `print` are global bindings, so a script binding of the same name hides them. Replacing the global function with another value stops calling the host. `hostCall` returns a promise. A host call, a property write, or a getter means the program is not started again on QuickJS. A read of an ordinary data property does not. Assignment to a read-only property fails quietly, as in non-strict code. `globalThis.name` and the global `var` of that name stay the same value. Function declarations that do not close over `let`, `const`, or an enclosing function's locals run here, keep a stable id for the session, and are published as callable values. A compile that fails at runtime before any host effect drops the functions it added. A closure still falls through. `return` followed by a newline returns undefined. `void` evaluates its operand and yields `undefined`. Host sync asks for a size with a zero-capacity call, then writes once. Hosts use the `qg_*` exports. The C engine stays linked because objects, promises, and refused syntax still need it.

## Build

Clang with a `wasm32` target, and the `wasm32-unknown-unknown` Rust standard library.

```sh
scripts/build-wasm.sh
```

That writes `fabric-guest.wasm` at the repository root.

## License

The Rust code is MIT. QuickJS-NG is MIT (`vendor/quickjs`). The wasi-libc slice is MIT / Apache-2.0 WITH LLVM-exception (`vendor/wasi-libc/NOTICE.md`).
