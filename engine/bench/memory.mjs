#!/usr/bin/env node
// Memory per program, measured the same way on both engines: the total wasm linear memory
// after a fresh instance runs one program, started at the smallest memory each module accepts
// (18 pages for QuickJS, 17 for the engine). It is what a host has to provide: it includes
// allocator overhead and fragmentation, and it only ever grows, so it is a peak (to 64 KiB
// pages). Two finer numbers are printed beside it: QuickJS's bytes in use, sampled at every
// interrupt poll (a lower bound of its peak), and the engine's exact `memPeak` (cost-model
// bytes, counted on every allocation).
//
//   node bench/memory.mjs [--programs DIR]   (default workloads)

import { readFileSync, readdirSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const engineRoot = dirname(here), repoRoot = dirname(engineRoot);
const qPath = join(repoRoot, "fabric-guest.wasm");
const pPath = join(engineRoot, "probe/target/wasm32-unknown-unknown/release/fabric_engine_probe.wasm");
for (const p of [qPath, pPath]) if (!existsSync(p)) { console.error(`missing ${p}`); process.exit(2); }
const a = process.argv.slice(2);
const dir = join(here, a.includes("--programs") ? a[a.indexOf("--programs") + 1] : "workloads");
const qBytes = readFileSync(qPath), pBytes = readFileSync(pPath);

async function quickjs(src) {
  const memory = new WebAssembly.Memory({ initial: 18, maximum: 8192 });
  let used = 0, w;
  w = (await WebAssembly.instantiate(qBytes, { env: { memory, qg_host_call() {}, qg_host_sync() { return 0; },
    qg_host_print() {}, qg_should_interrupt() { used = Math.max(used, w.qg_heap_used()); return 0; }, qg_now_us() { return 0; } } })).instance.exports;
  const id = w.qg_session_new(1 << 30);
  w.qg_set_step_limit?.(id, 0);
  const base = memory.buffer.byteLength;
  const bytes = new TextEncoder().encode(src + "\0");
  const slot = w.qg_alloc(bytes.length);
  new Uint8Array(memory.buffer).set(bytes, slot);
  const st = w.qg_eval_c(id, slot, bytes.length - 1, 0, 0);
  return { ok: st === 1, base, peak: memory.buffer.byteLength, used: Math.max(used, w.qg_heap_used()) };
}
async function engine(src) {
  const w = (await WebAssembly.instantiate(pBytes, {})).instance.exports;
  const bytes = new TextEncoder().encode(src);
  const ptr = w.probe_alloc(bytes.length);
  new Uint8Array(w.memory.buffer).set(bytes, ptr);
  const base = w.memory.buffer.byteLength;
  const st = w.probe_run(ptr, bytes.length, 1e15, 1 << 30);
  return { ok: st === 1 || st === 0, base, peak: w.memory.buffer.byteLength, exact: w.probe_peak() };
}
const kib = (n) => (n / 1024).toFixed(0);
console.log(`${"program".padEnd(18)} ${"qjs total".padStart(10)} ${"engine total".padStart(13)} ${"ratio".padStart(7)} ${"qjs in use".padStart(11)} ${"engine memPeak".padStart(15)}   (KiB)`);
const ratios = [];
for (const f of readdirSync(dir).filter((f) => f.endsWith(".js")).sort()) {
  const src = readFileSync(join(dir, f), "utf8");
  const q = await quickjs(src), e = await engine(src);
  const r = e.peak / q.peak;
  ratios.push(r);
  console.log(`${f.replace(/\.js$/, "").padEnd(18)} ${kib(q.peak).padStart(10)} ${kib(e.peak).padStart(13)} ${r.toFixed(2).padStart(6)}x ${kib(q.used).padStart(11)} ${kib(e.exact).padStart(15)}`);
}
console.log(`\ngeometric mean engine / QuickJS total linear memory: ${Math.exp(ratios.reduce((s, x) => s + Math.log(x), 0) / ratios.length).toFixed(2)}x`);
