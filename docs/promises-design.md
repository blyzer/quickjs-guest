# Promises on the Rust machine: design proposal

Status: option A is approved and built (first-version scope). This note records the design.

## What exists now

- A promise is a QuickJS object. The machine holds it as `Value::Opaque(id)`.
- `hostCall(...)` makes a QuickJS promise (`start_host_call`, `JS_NewPromiseCapability`)
  and keeps its resolve and reject functions in `Session.promises`. The host settles
  it with `qg_settle`.
- After an evaluation, `drain` runs QuickJS's job queue with `JS_ExecutePendingJob`.
  `qg_poll` reads the state of the top-level result promise.
- The Rust parser refuses `async`, `await`, `new`, `try` and `throw`, so any program
  using them runs on QuickJS from the start. `p.then(f)` on a promise already works
  on the machine as a property call on an opaque value, and `f` may be a Rust closure.

So the gap is not "promises" as values. It is `async` functions and `await`.

## Options

### A. Keep QuickJS as the promise store; suspend and resume Rust frames (recommended)

An `async` function runs on the machine. `await v` suspends the frame, and QuickJS's
own job queue resumes it.

- **Call:** create a promise capability with `JS_NewPromiseCapability`, run the body
  synchronously to the first `await`, and return the promise.
- **`await v`:** do what the spec does, inside QuickJS: `PromiseResolve(v)`, then
  `then(onFulfilled, onRejected)`. `onFulfilled` and `onRejected` are
  `JS_NewCFunctionData` functions that carry a coroutine id. The frame leaves
  `machine.frames`, is saved in `machine.coroutines` with its `ip`, and `drive`
  returns `Suspended`.
- **Resume:** when QuickJS runs the job, the callback moves the frame back, pushes the
  value, and continues `drive` at the saved `ip`. A rejection becomes an error from
  that point. The machine has no `try`, so it ends the function and rejects its promise.
- **Return:** resolve the capability with the returned value, using QuickJS's resolve
  function.

Why this matches QuickJS: every tick goes through QuickJS's queue, so ordering is
QuickJS's own. That includes the extra ticks when an async function returns a promise,
and a thenable passed to `await`. We do not reimplement a microtask queue, so we cannot
get its ordering wrong.

Suspension is only ever at the async function's own `drive` level. `await` is illegal
in a nested plain function, and callees have already returned, so the native stack
unwinds cleanly. No native stack switching is needed.

Costs:

- Parser: `async function`, `async` methods, `await` as an operator inside `async`.
  `await` stays an identifier elsewhere.
- Compiler: an `async` flag on `Function`, `Op::Await`.
- Interpreter: `Suspended` result, `coroutines` table, resume entry point.
- GC: coroutine frames are roots (operand stack, bindings, boxes, env, `this`).
- `lib.rs`: the resume callback, held values for the capability, the free list for
  coroutine ids, and freeing coroutines whose promise nobody can reach.
- Awaiting is a host effect. A suspended program cannot be replayed on QuickJS, so
  `machine.budget.effects` is set at the first `await`.

Estimate: 600 to 900 lines, plus differential tests for ordering.

### B. Promises implemented in Rust

A Rust job queue and promise objects. This is much more code (thenables, `all`,
`race`, `allSettled`, `any`, unhandled-rejection tracking, `qg_settle`, `qg_poll`,
and interplay with promises QuickJS creates). It would not remove QuickJS either,
because objects, strings and builtins would still live there. Not recommended.

## Scope for a first version

In: `async function` declarations and expressions, `async` object methods, `await`
in them, `return` of a value or promise, errors becoming rejections, `await` of a
promise, a thenable, or a plain value.

Out (still falls through to QuickJS): top-level `await`, `for await`, async
generators, `try` / `catch` around `await` (there is no `try` yet).

## Tests

Differential programs against QuickJS comparing the order of `console`-free
observable effects: arrays pushed to by `then` callbacks and async functions
interleaved. Cases: `await` of a promise, a thenable, a non-promise value,
an async function returning a promise, a rejected await, two async functions
started in a row, an async function called from a `then` callback,
`hostCall` awaited with `qg_settle` between polls, and a suspended frame that
holds a heap string across a garbage collection.

## About shrinking `vendor/quickjs`

Promises are not what keeps QuickJS linked. Objects, arrays, JSON, `Date`, `Map`,
`Set`, `Symbol`, `BigInt`, `Proxy`, string and array methods, property descriptors
and the prototype chain all live in QuickJS. Removing it means writing a new object
model and a standard library. Doing option A first is still useful, because it
removes a large class of programs from the fallback path, but it does not bring the
removal close. I suggest treating the removal as out of scope until there is a
decision to write that object model.

## Decisions needed

1. Approve option A as the approach.
2. Agree the first-version scope above.
3. Agree that `vendor/quickjs` stays for now.
