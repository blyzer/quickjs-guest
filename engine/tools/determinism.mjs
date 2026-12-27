#!/usr/bin/env node
// The engine must behave the same on every platform: same results, same fuel, same
// memory accounting, same heap layout. Two checks, both native against wasm32:
//
//   1. the self-test workloads (heap and M0 evaluator fingerprints), and
//   2. real programs on the VM: every case in the corpus files below (Math, number
//      formatting, strings, symbols, arrays, objects), compared on result text, fuel,
//      peak memory and collection count.
//
//   node tools/determinism.mjs
//   node tools/determinism.mjs --wasm64
//
// Needs: cargo build --release   (engine/target/release/jsr)
//        cargo build --release --target wasm32-unknown-unknown   (in engine/probe)
// For --wasm64 (tier-3 target, nightly with rust-src), and a Chromium new enough for 64-bit
// memories and tables (Node 22's V8 rejects the module; the playwright Chromium runs it):
//        cargo +nightly build --release --target wasm64-unknown-unknown -Zbuild-std=std,panic_abort
//        (in engine/probe)

import { readFileSync, existsSync } from "node:fs";
import { execFileSync, spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";

const here = dirname(fileURLToPath(import.meta.url));
const root = dirname(here);
const jsr = join(root, "target/release/jsr");
const is64 = process.argv.includes("--wasm64");
const triple = is64 ? "wasm64-unknown-unknown" : "wasm32-unknown-unknown";
const label = is64 ? "wasm64" : "wasm32";
const wasmPath = join(root, `probe/target/${triple}/release/fabric_engine_probe.wasm`);
for (const p of [jsr, wasmPath]) {
  if (!existsSync(p)) {
    console.error(`missing ${p}; build it first (see the header of this file)`);
    process.exit(2);
  }
}

const FUEL = 5e8;
const MEMORY = 64 * 1024 * 1024;

// Runs the self-test workloads and every program inside a wasm engine. No Node APIs in here: the
// same function runs in this process (wasm32) or inside Chromium (wasm64).
async function inWasm(bytes, codes, is64, fuel, memory) {
  const { instance } = await WebAssembly.instantiate(new Uint8Array(bytes), {});
  const w = instance.exports;
  // A wasm64 module takes and returns `usize` as a BigInt; wasm32 uses plain numbers.
  const P = is64 ? (n) => BigInt(n) : (n) => n;
  const hex = (hi, lo) => ((BigInt(hi >>> 0) << 32n) | BigInt(lo >>> 0)).toString(16).padStart(16, "0");
  const selftest = {
    heapFingerprint: hex(w.probe_heap_fingerprint_hi(), w.probe_heap_fingerprint_lo()),
    langFuel: w.probe_lang_fuel(),
    langPeak: w.probe_lang_peak(),
    langFingerprint: hex(w.probe_lang_fingerprint_hi(), w.probe_lang_fingerprint_lo()),
  };
  const results = [];
  for (const code of codes) {
    const enc = new TextEncoder().encode(code);
    const ptr = w.probe_alloc(P(enc.length));
    new Uint8Array(w.memory.buffer).set(enc, Number(ptr));
    const status = w.probe_run(ptr, P(enc.length), fuel, memory);
    w.probe_free(ptr, P(enc.length));
    const at = Number(w.probe_text_ptr());
    const text = new TextDecoder().decode(new Uint8Array(w.memory.buffer).subarray(at, at + Number(w.probe_text_len())));
    results.push({ status, text, fuel: w.probe_fuel(), peak: w.probe_peak(), collections: w.probe_collections() });
  }
  return { selftest, results };
}

function nativeRun(code) {
  const r = spawnSync(jsr, ["--json", "--fuel", String(FUEL), "--memory", String(MEMORY), "-"], {
    input: code,
    encoding: "utf8",
    maxBuffer: 1 << 26,
  });
  const o = JSON.parse(r.stdout);
  const status = { ok: 0, error: 1, unsupported: 2, trap: 3, pending: 4 }[o.status];
  const text =
    o.status === "ok"
      ? o.value
      : o.status === "error"
        ? o.name === "SyntaxError" ? `SyntaxError: ${o.message}` : `${o.name}: ${o.message}`
        : o.status === "unsupported" ? o.what : o.status === "pending" ? "" : o.trap;
  return { status, text, fuel: o.fuel, peak: o.memPeak, collections: o.collections };
}

function cases(file) {
  const out = [];
  let name = null;
  let lines = [];
  const flush = () => {
    if (name !== null) out.push({ name: `${file}: ${name}`, code: lines.join("\n").replace(/\n+$/, "") });
  };
  for (const line of readFileSync(join(root, "corpus", file), "utf8").split("\n")) {
    const m = /^\/\/\/\/ (.*)$/.exec(line);
    if (m) {
      flush();
      name = m[1];
      lines = [];
    } else if (name !== null) lines.push(line);
  }
  flush();
  return out;
}

const all = [];
for (const file of ["math.js", "numbers.js", "strings.js", "symbols.js", "arrays.js", "objects.js", "arrows.js", "templates.js", "params.js", "iterators.js", "fused.js", "ic.js", "destructuring.js", "classes.js", "generators.js", "json.js", "collections.js", "set-methods.js", "set-methods-random.js", "using.js", "reflect.js", "arguments.js", "date.js", "typed-arrays.js", "promises.js", "promises-extra.js", "async.js", "async-more.js", "async-gen.js", "async-gen-more.js", "async-for-await.js", "function-ctor.js", "await-names.js", "inline-cache.js", "array-fastpaths.js", "regexp.js", "regexp-modern.js", "unicode-props.js", "regexp-v.js", "regexp-v-random.js", "regexp-v-dispatch.js", "regexp-loops-random.js", "regexp-sticky-pair.js", "bigint.js", "bigint-random.js", "bigint-typed.js", "bigint-typed-random.js", "static-blocks.js", "classes-private.js", "proxy.js", "iterator-helpers.js", "iterator-chunking.js", "from-async.js", "iterator-zip.js", "language-gaps.js", "super-props.js", "optional-chaining.js", "tagged-templates.js", "weakref.js", "determinism/weakref-gc.js", "recursion.js", "recursion-interplay.js", "speed.js", "speed-interplay.js", "uri.js", "annexb-globals.js", "run-time-text.js", "determinism/nesting.js", "float16.js", "typed-coercion.js", "typed-bulk.js", "generator-frames.js", "small-builtins.js", "library-fixes.js", "strings-speed.js", "strings-rooting.js", "delete-large.js", "long-text.js", "labels.js", "super-arrow.js", "let-tdz.js", "params-scope.js", "annexb-functions.js", "eval.js", "global-decls.js", "determinism/eval-depth.js", "temporaries.js", "construct.js", "storage.js", "determinism/key-lists.js", "json-limits.js", "text-limits.js", "calls.js", "determinism/deep-stack.js", "declared-names.js", "with.js", "assign-literals.js", "modules/static.js", "modules/dynamic.js", "modules/await.js"]) all.push(...cases(file));

const bytes = Array.from(readFileSync(wasmPath));
let wasm;
if (is64) {
  const { chromium } = createRequire(import.meta.url)("playwright");
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    console.log(`running the wasm64 module in Chromium ${browser.version()}`);
    wasm = await page.evaluate(
      async ([src, bytes, codes, is64, fuel, memory]) => (0, eval)(`(${src})`)(bytes, codes, is64, fuel, memory),
      [inWasm.toString(), bytes, all.map((c) => c.code), true, FUEL, MEMORY],
    );
  } finally {
    await browser.close();
  }
} else {
  wasm = await inWasm(bytes, all.map((c) => c.code), false, FUEL, MEMORY);
}

const native = JSON.parse(execFileSync(jsr, ["--selftest"], { encoding: "utf8" }));
let bad = 0;
for (const k of Object.keys(native)) {
  const same = native[k] === wasm.selftest[k];
  if (!same) bad++;
  console.log(`${same ? "same" : "DIFF"}  ${k.padEnd(16)} native=${native[k]}  ${label}=${wasm.selftest[k]}`);
}

// --- real programs ------------------------------------------------------------------------
let programBad = 0;
all.forEach((c, i) => {
  const n = nativeRun(c.code);
  const x = wasm.results[i];
  // Math.random draws are deterministic too, so everything must match exactly.
  const same =
    n.status === x.status && n.text === x.text && n.fuel === x.fuel && n.peak === x.peak && n.collections === x.collections;
  if (!same) {
    programBad++;
    console.log(`DIFF  ${c.name}\n  native: ${JSON.stringify(n)}\n  ${label}: ${JSON.stringify(x)}`);
  }
});
console.log(`${all.length - programBad} of ${all.length} corpus programs agree (result, fuel, peak memory, collections)`);
bad += programBad;
console.log(bad ? `${bad} difference(s): the engine is not deterministic across targets` : `native and ${label} agree`);
process.exit(bad ? 1 : 0);
