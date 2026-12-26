# quickjs-guest

An independent QuickJS redesign. The product is a WASM module: faster and leaner than the C engines it starts from, modular so pieces can be replaced, and extensively rewritten in Rust. JavaScript is the language the module runs. The implementation is Rust, with C only where a piece has not been replaced yet.

Callers instantiate `fabric-guest.wasm`. They do not link QuickJS into their process, and they do not decide the engine’s shape.

## Scaffold

| Piece | Path | Today |
| --- | --- | --- |
| Rust edge | `src/lib.rs` | Sessions, eval, job pump, host calls, imported linear memory |
| Language core | `src/vm/`, `src/regexp.rs`, `src/unicode.rs`, `vendor/quickjs` | QuickJS-NG 0.18.0 (`6ec2310`) runs programs. A host may ask for the Rust bytecode front end, which QuickJS then backs for objects, promises and syntax the parser refuses |
| Heap | `src/alloc.rs`, `src/libc.rs`, `src/fmt.c` | `malloc` and a byte cap. `memcpy` is a compiler builtin. `strtod`, libm, and `snprintf` are ours. `wasi-libc` is headers only (no `libc.a`) |
| OS tail | `vendor/wasm-shim` | Clock and stdio stubs |

`qg_eval` runs a program on QuickJS. A host may instead put the Rust front end (`src/vm/`) ahead of it with `qg_set_rust_front(session, 1)`, before the session's first program; the call returns -1 after that. It is off by default because it is several times slower than QuickJS on the scripts it runs that call functions or create objects. The two also differ to a script: with the front end on, a top-level `var` or function is a configurable property of the global object, and deeper recursion ends in a `RangeError` where QuickJS throws `InternalError: stack overflow`, QuickJS words other errors differently and adds stack lines to them, and `qg_set_*` on a name a script declared with `let` or `const` changes only the global property, not what scripts read. The rest of this section describes a session with it on.

Statements the Rust parser accepts (`src/vm/`) compile to bytecode and run on a mark-and-sweep heap. `var` bindings are written through to the QuickJS global object, and a name the Rust machine does not own is loaded from that object at runtime. `var` bindings and `qg_set_*` values persist across evaluations. `let` and `const` stay in their block, and an undeclared name is a `ReferenceError`. `obj.name`, `obj.name(args)`, and `obj.name = value` run here. The property operation still uses the QuickJS object, including getters and `this`. Loose `==` / `!=` follow ordinary abstract equality for the values this machine represents. A function compared with a non-function still falls through. Object literals are created here: data properties, shorthand (`{a}`), computed keys (`{[k]: 1}`), methods, and `get` / `set` accessors. A function-valued property is created only at script top level, outside any loop or function, because the function id is fixed when the program is compiled. `__proto__`, a computed method or accessor, or a script starting with `"use strict"` falls through. `this` inside a function declared here is the receiver, or the global object when there is none. Assigning to an undeclared name creates a global, as in non-strict code. A computed symbol key (`{[sym]: 1}`) is defined here. A function made on this machine keeps the source text it was written with as an own, non-enumerable `toString`, so `fn.toString()`, `String(fn)`, and `fn + ""` show it. `Function.prototype.toString.call(fn)` still shows `[native code]`, and `fn.hasOwnProperty("toString")` is `true`, where QuickJS says `false`. A raw newline inside a string is a `SyntaxError`. `1--2` is a `SyntaxError` on this machine. A top-level function may close over a script `let` or `const`. A function declared inside another function may close over that function's `let`, `const` and function names, with a fresh environment per call; one that captures a parameter still falls through. `/pattern/.test(...)` uses the regexp subset; an unsupported escape does too. The interpreter polls `qg_should_interrupt` on one budget shared by every call. `hostSync`, `hostCall`, and `print` are global bindings, so a script binding of the same name hides them. Replacing the global function with another value stops calling the host. `hostCall` returns a promise. A host call, a property write, or a getter means the program is not started again on QuickJS. A read of an ordinary data property does not. Assignment to a read-only property fails quietly, as in non-strict code. `globalThis.name` and the global `var` of that name stay the same value. Function declarations that do not close over `let`, `const`, or an enclosing function's locals run here, keep a stable id for the session, and are published as callable values. A compile that fails at runtime before any host effect drops the functions it added. `return` followed by a newline returns undefined. `void` evaluates its operand and yields `undefined`. `cond ? a : b` runs here; `??` and `?.` fall through. An operator with a BigInt or Symbol operand (`-x`, `+`, `-`, `*`, `/`, `%`, `<`, `==`, `===`, `++`, `--`) runs inside QuickJS and keeps its result and its error. The value of a program is the last value-producing statement, so a loop has the value of its last body, and an `if` or loop that produces none leaves `undefined`. Calls nest to about 900 deep, or until they have used 880 KiB of the module's 1 MiB stack, and then throw a `RangeError`, where QuickJS throws an `InternalError`. Host sync asks for a size with a zero-capacity call, then writes once. Hosts use the `qg_*` exports. Promises still live in QuickJS, including the promise `hostCall` returns. An `async function` declaration, or an `async` method in a top-level object literal, runs here: a call makes a QuickJS promise, runs to the first `await`, and returns it. `await` saves the frame and waits through QuickJS's own promise jobs, so the order of effects is QuickJS's, and a rejected `await` ends the function and rejects its promise, since there is no `try` here yet. A suspended call stays in memory until its promise settles. When an evaluation ends, the promise jobs it queued run before `qg_eval` returns, as a host does after a script, so a program that ends in a plain value does not leave continuations queued; its result is captured first. `await` is an ordinary name outside an `async` function. Top-level `await`, `for await`, async generators and async function expressions or arrows fall through. The C engine stays linked because those promises, the object values behind literals, and refused syntax still need it.

## Pending results

`qg_eval` returns 1 for a result, 2 for an error and 0 for pending, which is what a program whose value is a promise gives. Its queued jobs have not run yet. Call `qg_poll` until it returns 1 or 2, then read the result. A promise that waits on a host call stays pending until the host settles it with `qg_settle`. Evaluating again without polling gives up that result, and the queued jobs run only after the next program, so that program can read values from before them.

## The Rust engine (in progress)

`engine/` is the start of a Rust JavaScript engine meant to replace QuickJS: an arena heap with a precise collector, interned atoms, ropes, shapes, and exact deterministic fuel and memory accounting, plus a test262 runner, a differential runner against QuickJS, and benchmarks. It is a separate Cargo workspace and the module above does not use it yet. See [`engine/README.md`](engine/README.md) and [`docs/engine-plan.md`](docs/engine-plan.md).

## Build

Clang with a `wasm32` target, and the `wasm32-unknown-unknown` Rust standard library.

```sh
scripts/build-wasm.sh
```

That writes `fabric-guest.wasm` at the repository root.

## License

The Rust code is MIT. QuickJS-NG is MIT (`vendor/quickjs`). The wasi-libc slice is MIT / Apache-2.0 WITH LLVM-exception (`vendor/wasi-libc/NOTICE.md`).
