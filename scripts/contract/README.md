# The contract of the qg_* interface

What a host can rely on, as cases that run on any module with the `qg_*` exports. A module is held to
the recorded answers of the shipped one.

```sh
node scripts/contract/check.mjs fabric-guest.wasm
```

It exits with 1 when an answer differs and prints the lines that do. It needs Node and nothing else.

| File | What it holds |
| --- | --- |
| `cases/` | The cases, by subject. The note of each says what it is about |
| `reference.txt` | The answers of the shipped module |
| `engine-3.txt` | Where the Rust engine's module answers differently, with the reason and its own exact answer |
| `cases/engine-3.mjs` | Cases for the Rust engine's module alone. The expected answers are written with them |

Which module it is comes from `qg_last_engine`: 2 is QuickJS, 3 the Rust engine. Another number is an error.

A line is one observation: `operation | status | kind | text | what the host was asked, in order`. What
belongs to an engine alone is taken out: the lines of a stack, and the words after `TypeError:`,
`RangeError:`, `SyntaxError:` and `ReferenceError:` (`~` stands for them), except `stack overflow`,
which hosts look for, and `own words`, which the cases use for their own errors. Each case has a module
instance of its own and runs in a worker, so one that traps or does not return ends alone.

## When a check fails

- **A difference that is not listed.** Correct the module. If the difference is meant, put the case into
  `engine-3.txt` with a line `because: ` and the reason. `--print` writes the answers in the form of the file.
- **A listed difference that no longer occurs.** Take it out of `engine-3.txt`.
- **A case without an answer, or an answer without a case.** The files do not fit together: after adding or
  renaming a case, run `node scripts/contract/check.mjs fabric-guest.wasm --record` and read the diff of
  `reference.txt`. It should hold only what you meant to change.

`--only REGEXP` runs the cases whose names match.

## Another module

The same three commands serve any module:

```sh
node scripts/smoke.mjs MODULE.wasm
node scripts/properties/properties.mjs MODULE.wasm
node scripts/contract/check.mjs MODULE.wasm
```

`properties.mjs` needs `npm ci --prefix scripts/properties` once.
