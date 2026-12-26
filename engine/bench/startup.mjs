#!/usr/bin/env node
// Startup cost and module size, the rows bench.mjs does not cover.
//   quickjs   qg_session_new + eval "1" + qg_session_free in the shipped module
//   engine32  probe_run("1"): a new realm, one trivial script, torn down
// Also prints the wasm sizes (raw and gzip). The probe wasm has far fewer builtins than
// QuickJS, so its size is an under-estimate of a finished engine, not a like-for-like row.
//
//   node bench/startup.mjs [--n N]

import { readFileSync, existsSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const engineRoot = dirname(here), repoRoot = dirname(engineRoot);
const qPath = join(repoRoot, "fabric-guest.wasm");
const pPath = join(engineRoot, "probe/target/wasm32-unknown-unknown/release/fabric_engine_probe.wasm");
for (const p of [qPath, pPath]) if (!existsSync(p)) { console.error(`missing ${p}`); process.exit(2); }
const a = process.argv.slice(2);
const N = Number(a[a.indexOf("--n") + 1]) || 300;

const memory = new WebAssembly.Memory({ initial: 64, maximum: 4096 });
const q = (await WebAssembly.instantiate(readFileSync(qPath), { env: {
  memory, qg_host_call() {}, qg_host_sync() { return 0; }, qg_host_print() {},
  qg_should_interrupt() { return 0; }, qg_now_us() { return 0; } } })).instance.exports;
const p = (await WebAssembly.instantiate(readFileSync(pPath), {})).instance.exports;

const code = new TextEncoder().encode("1\0");
function qjs() {
  const id = q.qg_session_new(64 << 20);
  q.qg_set_step_limit?.(id, 0);
  const slot = q.qg_alloc(code.length);
  new Uint8Array(memory.buffer).set(code, slot);
  q.qg_eval_c(id, slot, code.length - 1, 0, 0);
  q.qg_dealloc(slot, code.length);
  q.qg_session_free(id);
}
const src = new TextEncoder().encode("1");
function eng() {
  const ptr = p.probe_alloc(src.length);
  new Uint8Array(p.memory.buffer).set(src, ptr);
  p.probe_run(ptr, src.length, 1e12, 64 << 20);
  p.probe_free(ptr, src.length);
}
function time(f) {
  for (let i = 0; i < 20; i++) f();
  const t = [];
  for (let i = 0; i < N; i++) { const s = performance.now(); f(); t.push(performance.now() - s); }
  t.sort((x, y) => x - y);
  return { best: t[0], median: t[N >> 1] };
}
const [tq, te] = [time(qjs), time(eng)];
const size = (path) => { const b = readFileSync(path); return { raw: b.length, gzip: gzipSync(b, { level: 9 }).length }; };
const [sq, sp] = [size(qPath), size(pPath)];
console.log(`startup (session/realm + "1" + teardown), ${N} runs`);
console.log(`  quickjs   best ${tq.best.toFixed(3)} ms   median ${tq.median.toFixed(3)} ms`);
console.log(`  engine32  best ${te.best.toFixed(3)} ms   median ${te.median.toFixed(3)} ms   (${(te.median / tq.median).toFixed(2)}x median)`);
console.log(`module size`);
console.log(`  fabric-guest.wasm (QuickJS + Rust front)  ${sq.raw} raw  ${sq.gzip} gzip`);
console.log(`  fabric_engine_probe.wasm (engine)         ${sp.raw} raw  ${sp.gzip} gzip   (${(sp.raw / sq.raw).toFixed(2)}x raw, ${(sp.gzip / sq.gzip).toFixed(2)}x gzip)`);
