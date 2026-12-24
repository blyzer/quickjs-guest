# Modules and `import()` in the engine: design proposal

Status: **superseded.** The user accepted a different design, for real modules, in the session that is
building them. This file is kept for its measurements of the shipped module and its test counts (made as
`eval-design.md` describes).

## What exists now

Measured on the shipped `fabric-guest.wasm`:

| Source | Shipped module (QuickJS) | Engine |
|---|---|---|
| `import('x')` | a promise rejected with `ReferenceError: could not load module 'x'` | `Unsupported` |
| `import x from 'y'`, `export ...`, `import.meta` | SyntaxError | `Unsupported` or SyntaxError |

**The shipped module has no module loader.** Nothing in `src/` sets one, so every `import()` fails, and
static imports are not accepted. Replacing QuickJS therefore does not require modules. It requires failing
the same way. That splits the work in two.

## Part A: the same behaviour as today (recommended now)

- Parse `import(specifier)` and `import(specifier, options)` as expressions, with their early errors.
- At run time: evaluate the arguments, convert the specifier to a string, and return a promise. A failed
  conversion rejects it; otherwise it is rejected with the same ReferenceError as today.
- `import`/`export` declarations and `import.meta` are SyntaxErrors in a script.

No ABI change and no host involvement. Worth **up to 308** tests, a large part of them syntax tests.

## Part B: real modules (a new feature; not proposed for now)

This would go beyond QuickJS as shipped, and changes the `qg_*` ABI, so the owner of omp-fabric would have
to want it. test262 has 830 module tests, which both runners skip today, so neither pass rate counts them.

The main choice is how source reaches the engine:

| | How | For | Against |
|---|---|---|---|
| 1. Registered first | The host adds (name, source) pairs to a session before evaluating | Deterministic; no call out of the engine; can be part of a snapshot | A specifier computed at run time must have been registered |
| 2. Asked for | The engine asks through the `hostCall` path and the host settles with source | Any specifier works | Loading is asynchronous, so even static imports suspend; the host's answers become inputs to record for replay |
| 3. Synchronous callback | The engine calls the host during linking | Simplest engine code | The host has to answer inside the call; re-entrancy |

I would start with 1 and add 2 only if a real program needs it. This replaces my earlier suggestion of a
resolver callback (3): 1 keeps the determinism the engine is being built for. In every case the engine
defines no default resolution: a specifier is an opaque string to it, and the host decides what it means.

The engine work is linking with live bindings, cycles, top-level `await` ordering, namespace objects and
`import.meta`. All source goes through the metering in `eval-design.md`.

## What is hard

Part A: little. The one trap is ordering: which failures throw and which reject the promise. Part B: cycles
combined with top-level `await`.

## Checks

Part A: a corpus against QuickJS, including the rejection's class and message, and the usual gates. Part B
has no QuickJS oracle in the shipped module, so it would need test262's module tests enabled in both
runners first.

## Decisions needed

1. Build part A? **Recommended: yes.**
2. Does omp-fabric need real modules? **Recommended: ask the owner before designing part B further.**
