#!/usr/bin/env node
// How much of the native stack the engine uses at its worst, in the wasm32 probe. Run it after any change
// to frames that recurse: the bytes in src/stack.rs are fixed numbers, so nothing else notices when a frame
// has grown past the number that stands for it.
//
//   node tools/stack.mjs              the cases above 50%, and the worst; fails above 85% or on a trap
//   node tools/stack.mjs --shapes     also bytes a level for each shape of source nesting
//
// A wasm module has two stacks. The one in linear memory (1 MiB, at address 0) is measured by filling it
// with a pattern first. The engine's own is measured by running everything again in a node with less stack.
//
// Needs: cargo build --release --target wasm32-unknown-unknown   (in engine/probe)

import { readFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const self = fileURLToPath(import.meta.url);
const root = dirname(dirname(self));
const mod = await WebAssembly.compile(
  readFileSync(join(root, "probe/target/wasm32-unknown-unknown/release/fabric_engine_probe.wasm")),
);
const STACK = 1 << 20;
const MOST = 0.85;
// Node's own default is 984 KiB. With this much less there must still be room.
const LESS = 800;

async function run(code) {
  const w = (await WebAssembly.instantiate(mod, {})).exports;
  const text = new TextEncoder().encode(code);
  const at = w.probe_alloc(text.length);
  new Uint8Array(w.memory.buffer).set(text, at);
  new Uint8Array(w.memory.buffer).fill(0xa5, 0, STACK);
  let trap = null;
  try {
    w.probe_run(at, text.length, 5e8, 1 << 28);
  } catch (e) {
    trap = e.message;
  }
  const stack = new Uint8Array(w.memory.buffer, 0, STACK);
  let low = 0;
  while (low < STACK && stack[low] === 0xa5) low++;
  const out = w.probe_text_ptr();
  const result = trap ?? new TextDecoder().decode(new Uint8Array(w.memory.buffer).slice(out, out + w.probe_text_len()));
  return { used: STACK - low, trap, result };
}

const cases = [];
for (const file of ["determinism/nesting.js", "recursion.js", "recursion-interplay.js"]) {
  const parts = readFileSync(join(root, "corpus", file), "utf8").split(/^\/\/\/\/ /m).slice(1);
  for (const p of parts) {
    const end = p.indexOf("\n");
    cases.push({ name: `${file}: ${p.slice(0, end)}`, code: p.slice(end + 1).replace(/^\/\/@@.*$/gm, "") });
  }
}

const percent = (n) => `${((100 * n) / STACK).toFixed(1)}%`;
const quiet = process.argv.includes("--quiet");
let worst = { used: 0 };
let bad = 0;
for (const c of cases) {
  const r = await run(c.code);
  if (r.used > worst.used) worst = { ...c, ...r };
  if (r.trap || r.used > MOST * STACK) {
    bad++;
    console.log(`BAD  ${c.name}: ${r.trap ?? percent(r.used)}`);
  } else if (!quiet && r.used > STACK / 2) console.log(`${percent(r.used).padStart(6)}  ${c.name}`);
}
if (!quiet) {
  console.log(`worst: ${worst.used} bytes, ${percent(worst.used)} of ${STACK}: ${worst.name}`);
  for (const tier of ["--liftoff-only", "--no-liftoff"]) {
    const r = spawnSync(process.execPath, [tier, `--stack-size=${LESS}`, self, "--quiet"], { encoding: "utf8" });
    if (r.status !== 0) bad++;
    console.log(`${r.status === 0 ? "ok " : "BAD"}  the same with ${LESS} KiB for the wasm engine's own stack, ${tier}`);
    if (r.status !== 0) console.log(r.stdout + r.stderr);
  }
}

if (process.argv.includes("--shapes")) {
  // The shapes are the corpus file's own.
  const seen = new Set();
  for (const c of cases.filter((c) => c.name.endsWith("from the top level"))) {
    const shapes = new Function(`${c.code.slice(0, c.code.indexOf("function attempt"))}; return shapes;`)();
    for (const [name, make] of Object.entries(shapes)) {
      if (seen.has(name)) continue;
      seen.add(name);
      const [a, b] = [await run(make(10)), await run(make(60))];
      console.log(`${name.padEnd(12)} ${String(Math.round((b.used - a.used) / 50)).padStart(6)} bytes a level`);
    }
  }
}
process.exit(bad ? 1 : 0);
