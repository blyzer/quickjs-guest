# `eval` in the engine: design proposal

Status: **proposal, nothing built.** One of three; see also `with-design.md` (shares a mechanism with
this one, and comes first) and `modules-design.md`. Counts are test262 `e4a5a93`, tests QuickJS passes
and the engine does not, classified by scanning the sources: upper bounds, not promises.

## What exists now

- `eval(...)` compiles to `Unsupported`, and there is no `eval` global (`(0, eval)('1')` is a
  ReferenceError). The shipped QuickJS module runs both.
- `Function(...)` already compiles text at run time (`vm/function.rs`), so guests can already run
  generated code. `eval` adds access to the caller's variables, not a new capability.
- Worth: **844** tests for direct `eval`, **178** for the missing global (indirect `eval`), 20 that need
  `with` too.

## Prerequisite: run-time compilation is not metered (a defect today, through `Function`)

**Fixed since this was written:** all source text is charged in fuel and memory while it is read; see "Paying for text as it is read"
in `engine-plan.md`. Compiled code counts against the memory limit, and is freed when nothing can use it; see "Dropped code" there.

Measured natively on the current branch:

| Program | Fuel charged for compiling | Time |
|---|---|---|
| `new Function(s)`, `s` = 400,000 characters | 22 | 157 ms |
| the same 40,000-character syntax error, 200 times | about 7,000 | 2.2 s |
| 20,000 small `new Function('return 1')()` | 34 each | peak memory grows to 14 MB, never returned |

Ordinary code costs 60,000 to 160,000 fuel per millisecond. So a guest can burn host time almost free
of charge, which breaks the plan's "exact resource control". `eval` would make it easier to reach. Two
fixes, before any `eval`:

1. **Charge for source.** Fuel per character before parsing (so a syntax error pays too), and memory
   for the syntax tree while it exists. The measurements suggest 25 to 60 fuel per character; the constant
   gets set by measuring real code, not this token-dense sample.
2. **Free code nobody can reach.** Code, source text and inline-cache sites live as long as the machine
   (`exec_module`). The collector should mark code reached from functions, frames and suspended generators
   and release a compiled unit when none of it is. Collections are deterministic, so this stays so.

## Indirect `eval`

Add the global. Text is parsed as a script and run at global scope: `var` and functions become deletable
global properties, `let`, `const` and `class` stay private to the text, the completion value is the
result, and a non-string argument is returned as it is.

## Direct `eval`

**When it is direct.** The callee is written as `eval` *and* its value at run time is the realm's own
`eval`. Otherwise it is an ordinary call. A new op does that test.

**How the text sees the caller's variables.** Names are resolved to a frame slot or to (hops, index) in
heap scopes at compile time, and then dropped. For a function that contains a direct `eval`, and every
function around it:

- every variable lives in a heap scope (as captured variables do now), including the hidden ones:
  `this`, `new.target`, the home object, private names, `arguments`;
- the compiler keeps a table of names, kinds and positions for the scopes visible at each `eval`.

The text is then compiled with that table as its outer scopes, so the existing `resolve` gives the same
(hops, index) answers. Code without `eval` compiles exactly as today.

**`var` inside sloppy `eval` text** adds a variable to the calling function at run time, which no fixed
scope can hold. A sloppy function containing `eval` gets one extra scope backed by a dictionary, and
names that cross it use the dynamic lookup from `with-design.md`. Strict text has its own scope and needs
none of this.

**Running it.** The text runs as a frame on the explicit frame stack, not by native recursion, so
recursion through `eval` is bounded by the call-depth counter.

**Early errors** depend on the call site: `new.target`, `super`, undeclared `#x`, `arguments` in a field
initializer, and a `var` that collides with an enclosing `let`. The site table carries the flags.

**Included, because `eval` in a parameter default needs it:** a separate variable scope for the body of a
function with parameter expressions (21 failing tests today, unrelated to `eval`).

## What is hard

- The collision and hoisting rules for `var` and functions in sloppy text; most of the 844 tests are these.
- `eval` inside parameter defaults, where three scopes meet.
- Releasing code while something still holds its index: functions, generators, saved frames, and the
  inline-cache table all do. A miss is a wrong function call, so the index needs a generation check.

## Cost to programs that do not use it

None in code generation. Metering changes the fuel of every program that compiles text; if the main
script is charged too (recommended, one rule for all source) every fuel baseline moves once.

## Checks

The usual gates; a corpus against QuickJS; the inline-cache and determinism corpora unchanged; a fuel
test that compile time and fuel stay in proportion; a memory test that a loop of `eval` levels off.

## Decisions needed

1. Charge the main script's source as well as run-time text? **Recommended: yes.** It is one rule, and
   parsing the main script is real work a host pays for.
2. A host switch to turn `eval` and `Function` off? **Recommended: not now.** The shipped module has none,
   and it protects nothing while metering holds.
