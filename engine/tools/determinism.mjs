#!/usr/bin/env node
// The engine must behave the same on every platform: same fuel, same memory
// accounting, same heap layout. Run the self-test workloads natively (jsr) and
// as wasm32 (probe) and compare. Exit status 1 on any difference.
//
//   node tools/determinism.mjs
//
// Needs: cargo build --release   (engine/target/release/jsr)
//        cargo build --release --target wasm32-unknown-unknown   (in engine/probe)

import { readFileSync, existsSync } from "node:fs";
import { execFileSync } from "node:child_process";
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
console.log(bad ? `${bad} difference(s): the engine is not deterministic across targets` : "native and wasm32 agree");
process.exit(bad ? 1 : 0);
