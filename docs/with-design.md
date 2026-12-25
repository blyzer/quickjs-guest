# The `with` statement in the engine: design proposal

Status: **built** (`vm/with.rs`, and the lookup in `vm/compile_eval.rs`), after direct `eval`, whose run-time
lookup it shares: a `with` scope is one more kind of object a name can be found in. The text below is the
proposal as written. `corpus/with.js` agrees with QuickJS; `tests/with.rs` has the two places where the
engine follows the specification and QuickJS does not. See `eval-design.md` for how counts were made.

## What existed before

The parser accepts `with` in sloppy code and rejects it in strict code; the compiler answers
`Unsupported`. The shipped QuickJS module runs it. Worth: **276** tests, and 20 more that also use
`eval`.

Few modern programs use `with`. The reason to build it is parity, and that its one mechanism, a scope
whose names are not known until run time, is what sloppy `eval` needs. Building it here first means testing
it on the simpler case.

## Design

**A dynamic scope.** `with (o)` converts `o` to an object and pushes a heap scope that holds the object
in place of variables. It counts as one hop, so names resolved past it keep correct positions.

**Lookup.** When `resolve` crosses a dynamic scope on its way to a name, it returns the scopes crossed
together with the static answer. The compiler emits, for each scope crossed, innermost first:

1. does the object have the name (`HasProperty`) and, for `with`, does `Symbol.unscopables` not hide it?
2. if so, use the object; otherwise fall through to the next, and finally to the ordinary static code.

**The object is chosen once.** The specification picks the object before the right-hand side of an
assignment runs, so `x = (delete o.x, 1)` still writes to `o`. The test therefore leaves the chosen
object on the stack, and the read or write that follows uses it. The same shape serves compound and
logical assignment, `++`, `typeof`, `delete`, destructuring and loop targets.

**Calls.** `f()` where `f` came from the object is called with the object as `this`.

**Functions made inside the body** resolve names through the same scope chain, so they get the dynamic
form as well.

**`var x = 1` inside the body** writes to the object if it has `x`; the declaration still belongs to the
function.

## Cost to programs that do not use it

None. Dynamic ops are emitted only for names that cross such a scope. The global and property inline
caches and the fused ops are not touched, and dynamic ops are never fused or cached. Inside a `with`, every
free name pays a property check per scope; that is inherent.

## What is hard

- The exact order and number of property checks, which a `Proxy` can observe and test262 counts.
- Many places write to a name: about ten compile paths each need the dynamic form. A missed one would be a
  silent wrong answer, so any path not converted has to answer `Unsupported`.
- `break`, `return` and exceptions out of the body must drop the scope; the existing scope unwinding does
  this, and needs tests for this kind too.

## Checks

The usual gates; a corpus against QuickJS that logs `Proxy` traps to compare order; fuel and memory limit
tests; and the fuel golden **unchanged**, which proves programs without `with` were not affected.

## Decision needed

Build `with` even though few programs use it? **Recommended: yes, before direct `eval`,** because `eval`
needs the mechanism anyway.
