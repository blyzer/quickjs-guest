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
//
// Needs: cargo build --release   (engine/target/release/jsr)
//        cargo build --release --target wasm32-unknown-unknown   (in engine/probe)

import { readFileSync, existsSync } from "node:fs";
import { execFileSync, spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = dirname(here);
const jsr = join(root, "target/release/jsr");
const wasmPath = join(root, "probe/target/wasm32-unknown-unknown/release/fabric_engine_probe.wasm");
for (const p of [jsr, wasmPath]) {
  if (!existsSync(p)) {
    console.error(`missing ${p}; build it first (see the header of this file)`);
    process.exit(2);
  }
}

const native = JSON.parse(execFileSync(jsr, ["--selftest"], { encoding: "utf8" }));
const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {});
const w = instance.exports;
const hex = (hi, lo) => (BigInt(hi >>> 0) << 32n | BigInt(lo >>> 0)).toString(16).padStart(16, "0");
const wasm = {
  heapFingerprint: hex(w.probe_heap_fingerprint_hi(), w.probe_heap_fingerprint_lo()),
  langFuel: w.probe_lang_fuel(),
  langPeak: w.probe_lang_peak(),
  langFingerprint: hex(w.probe_lang_fingerprint_hi(), w.probe_lang_fingerprint_lo()),
};

let bad = 0;
for (const k of Object.keys(native)) {
  const same = native[k] === wasm[k];
  if (!same) bad++;
  console.log(`${same ? "same" : "DIFF"}  ${k.padEnd(16)} native=${native[k]}  wasm32=${wasm[k]}`);
}

// --- real programs ------------------------------------------------------------------------
const FUEL = 5e8;
const MEMORY = 64 * 1024 * 1024;

function wasmRun(code) {
  const bytes = new TextEncoder().encode(code);
  const ptr = w.probe_alloc(bytes.length);
  new Uint8Array(w.memory.buffer).set(bytes, ptr);
  const status = w.probe_run(ptr, bytes.length, FUEL, MEMORY);
  w.probe_free(ptr, bytes.length);
  const text = new TextDecoder().decode(
    new Uint8Array(w.memory.buffer).subarray(w.probe_text_ptr(), w.probe_text_ptr() + w.probe_text_len()),
  );
  return { status, text, fuel: w.probe_fuel(), peak: w.probe_peak(), collections: w.probe_collections() };
}

function nativeRun(code) {
  const r = spawnSync(jsr, ["--json", "--fuel", String(FUEL), "--memory", String(MEMORY), "-"], {
    input: code,
    encoding: "utf8",
    maxBuffer: 1 << 26,
  });
  const o = JSON.parse(r.stdout);
  const status = { ok: 0, error: 1, unsupported: 2, trap: 3 }[o.status];
  const text =
    o.status === "ok"
      ? o.value
      : o.status === "error"
        ? o.name === "SyntaxError" ? `SyntaxError: ${o.message}` : `${o.name}: ${o.message}`
        : o.status === "unsupported" ? o.what : o.trap;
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

let programs = 0;
let programBad = 0;
for (const file of ["math.js", "numbers.js", "strings.js", "symbols.js", "arrays.js", "objects.js"]) {
  for (const c of cases(file)) {
    programs++;
    const n = nativeRun(c.code);
    const x = wasmRun(c.code);
    // Math.random draws are deterministic too, so everything must match exactly.
    const same =
      n.status === x.status && n.text === x.text && n.fuel === x.fuel && n.peak === x.peak && n.collections === x.collections;
    if (!same) {
      programBad++;
      console.log(`DIFF  ${c.name}\n  native: ${JSON.stringify(n)}\n  wasm32: ${JSON.stringify(x)}`);
    }
  }
}
console.log(`${programs - programBad} of ${programs} corpus programs agree (result, fuel, peak memory, collections)`);
bad += programBad;
console.log(bad ? `${bad} difference(s): the engine is not deterministic across targets` : "native and wasm32 agree");
process.exit(bad ? 1 : 0);
