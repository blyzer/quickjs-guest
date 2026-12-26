#!/usr/bin/env node
// Time each program in bench/programs on
//   quickjs   QuickJS-NG in the shipped wasm module (the oracle and the target to beat)
//   hybrid    the shipped module with the Rust-first VM in front of QuickJS
//   engine    fabric-engine native (ebench)
//   engine32  fabric-engine as wasm32 in the same Node, the like-for-like row
// and write bench/baseline.json. Wall times are machine-dependent; the fuel and
// memPeak columns are not.
//
//   node bench/bench.mjs [--reps N] [--no-write] [--programs DIR] [--out FILE]
//
// Needs: ../fabric-guest.wasm (scripts/build-wasm.sh), engine/target/release/ebench,
//        engine/probe/target/wasm32-unknown-unknown/release/fabric_engine_probe.wasm

import { readFileSync, readdirSync, writeFileSync, existsSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import os from "node:os";

const here = dirname(fileURLToPath(import.meta.url));
const engineRoot = dirname(here);
const repoRoot = dirname(engineRoot);
const args = process.argv.slice(2);
const reps = Number(args[args.indexOf("--reps") + 1]) || 5;
const write = !args.includes("--no-write");
// --programs DIR (under bench/, default "programs"); --out FILE (default baseline.json)
const opt = (n, d) => (args.includes(n) ? args[args.indexOf(n) + 1] : d);
const programsName = opt("--programs", "programs");
const outName = opt("--out", "baseline.json");

const paths = {
  quickjs: join(repoRoot, "fabric-guest.wasm"),
  ebench: join(engineRoot, "target/release/ebench"),
  probe: join(engineRoot, "probe/target/wasm32-unknown-unknown/release/fabric_engine_probe.wasm"),
};
for (const [k, p] of Object.entries(paths)) {
  if (!existsSync(p)) {
    console.error(`missing ${k}: ${p}`);
    process.exit(2);
  }
}

// --- QuickJS (shipped module) -------------------------------------------------
async function quickjs() {
  const memory = new WebAssembly.Memory({ initial: 64, maximum: 4096 });
  const { instance } = await WebAssembly.instantiate(readFileSync(paths.quickjs), {
    env: {
      memory,
      qg_host_call() {},
      qg_host_sync() { return 0; },
      qg_host_print() {},
      qg_should_interrupt() { return 0; },
      qg_now_us() { return Date.now() * 1000; },
    },
  });
  const w = instance.exports;
  const id = w.qg_session_new(256 * 1024 * 1024);
  w.qg_set_step_limit?.(id, 0);
  // The `hybrid` column is the module with the Rust front end asked for.
  w.qg_set_rust_front(id, 1);
  const text = (s) => new TextEncoder().encode(s + "\0");
  const step = (code, forceQuickJS) => {
    const bytes = text(code);
    const slot = w.qg_alloc(bytes.length);
    new Uint8Array(memory.buffer).set(bytes, slot);
    const t = performance.now();
    let status = (forceQuickJS ? w.qg_eval_c : w.qg_eval)(id, slot, bytes.length - 1, 0, 0);
    // 0 is pending: qg_eval leaves the jobs of a promise result to the host's polls.
    for (let i = 0; status === 0 && i < 100; i++) status = w.qg_poll(id);
    const ms = performance.now() - t;
    w.qg_dealloc(slot, bytes.length);
    const n = w.qg_result_len(id);
    const body = new TextDecoder().decode(new Uint8Array(memory.buffer).subarray(w.qg_result_ptr(id), w.qg_result_ptr(id) + n));
    return { status, ms, body: body.split("\n")[0], engine: w.qg_last_engine(id) };
  };
  // A line `//@@` splits a program into steps, each with its jobs run before the next. The result
  // and the engine are the last step's; the time is all of them.
  return (code, forceQuickJS) => {
    const rs = code.split("\n//@@\n").map((s) => step(s, forceQuickJS));
    return { ...rs[rs.length - 1], ms: rs.reduce((t, r) => t + r.ms, 0) };
  };
}

// --- fabric-engine as wasm32 -----------------------------------------------------
async function probe() {
  const { instance } = await WebAssembly.instantiate(readFileSync(paths.probe), {});
  const w = instance.exports;
  return (code) => {
    const bytes = new TextEncoder().encode(code);
    const ptr = w.probe_alloc(bytes.length);
    new Uint8Array(w.memory.buffer).set(bytes, ptr);
    const t = performance.now();
    const status = w.probe_run(ptr, bytes.length, 1e15, 512 * 1024 * 1024);
    const ms = performance.now() - t;
    w.probe_free(ptr, bytes.length);
    const body = new TextDecoder().decode(new Uint8Array(w.memory.buffer).subarray(w.probe_text_ptr(), w.probe_text_ptr() + w.probe_text_len()));
    return { status, ms, body, fuel: w.probe_fuel(), peak: w.probe_peak() };
  };
}

const best = (f) => {
  f(); // warm up
  let ms = Infinity;
  let last;
  for (let i = 0; i < reps; i++) {
    last = f();
    ms = Math.min(ms, last.ms);
  }
  return { ...last, ms };
};

const progDir = join(here, programsName);
const names = readdirSync(progDir).filter((f) => f.endsWith(".js")).sort();
const q = await quickjs();
const p = await probe();
const native = Object.fromEntries(
  JSON.parse(execFileSync(paths.ebench, ["--json", "--reps", String(reps), "--programs", progDir], { encoding: "utf8", cwd: engineRoot }))
    .filter((r) => r.name.startsWith("program/"))
    .map((r) => [r.name.slice(8), r]),
);

const rows = [];
for (const f of names) {
  const name = f.replace(/\.js$/, "");
  const code = readFileSync(join(progDir, f), "utf8");
  const qj = best(() => q(code, true));
  const hy = best(() => q(code, false));
  const e32 = best(() => p(code));
  const nat = native[name];
  const agree = qj.body === e32.body && qj.body === (nat?.note ?? "").replace(/^result /, "");
  rows.push({
    name,
    quickjsMs: +qj.ms.toFixed(2),
    hybridMs: +hy.ms.toFixed(2),
    hybridEngine: hy.engine === 1 ? "rust-vm" : "quickjs",
    engineNativeMs: nat?.ms ?? null,
    engine32Ms: +e32.ms.toFixed(2),
    engineVsQuickjs: +(e32.ms / qj.ms).toFixed(2),
    fuel: e32.fuel,
    memPeak: e32.peak,
    result: qj.body,
    resultsAgree: agree,
  });
}

const pad = (s, n) => String(s).padStart(n);
console.log(`reps=${reps}  node ${process.version}  ${os.cpus()[0]?.model ?? "cpu"}\n`);
console.log(`${"program".padEnd(16)} ${pad("quickjs", 9)} ${pad("hybrid", 9)} ${pad("engine", 9)} ${pad("engine32", 9)} ${pad("e32/qjs", 8)} ${pad("fuel", 12)} ${pad("memPeak", 10)}  agree`);
for (const r of rows) {
  console.log(
    `${r.name.padEnd(16)} ${pad(r.quickjsMs.toFixed(1), 9)} ${pad(r.hybridMs.toFixed(1), 9)} ${pad((r.engineNativeMs ?? NaN).toFixed(1), 9)} ${pad(r.engine32Ms.toFixed(1), 9)} ${pad(r.engineVsQuickjs.toFixed(2) + "x", 8)} ${pad(r.fuel, 12)} ${pad(r.memPeak, 10)}  ${r.resultsAgree ? "yes" : "NO"}`,
  );
}
const geo = Math.exp(rows.reduce((s, r) => s + Math.log(r.engineVsQuickjs), 0) / rows.length);
console.log(`\ngeometric mean engine32 / quickjs: ${geo.toFixed(2)}x  (the M1 interpreter is held to <= 2x)`);
const bad = rows.filter((r) => !r.resultsAgree);
if (bad.length) console.log(`results differ for: ${bad.map((r) => r.name).join(", ")}`);
if (write) {
  const out = {
    note: "Wall times depend on the machine; fuel and memPeak do not. Regenerate with: node bench/bench.mjs",
    node: process.version,
    cpu: os.cpus()[0]?.model ?? "unknown",
    platform: `${process.platform}-${process.arch}`,
    reps,
    geometricMeanEngine32OverQuickjs: +geo.toFixed(3),
    programs: rows,
  };
  writeFileSync(join(here, outName), JSON.stringify(out, null, 2) + "\n");
  console.log(`wrote bench/${outName}`);
}
process.exit(bad.length ? 1 : 0);
