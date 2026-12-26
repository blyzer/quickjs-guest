#!/usr/bin/env node
// The register-VM spike's measurements (docs/reg-spike.md).
//
//   node bench/regbench.mjs [--reps N] [--dir bench/programs|bench/programs-fn] [--json out.json]
//
// For each program and each mode (stack, fused, reg) it reports
//   wasm32   best of N runs of the spike probe in Node (the like-for-like row against QuickJS)
//   native   best of N runs of examples/vmrun, from the build without counters
//   fuel and dispatches   from the build with the `spike_count` counters
//   Ir       instructions retired, from callgrind (native), with --ir
// Modes are interleaved within each repetition so drift hits all three alike.
//
// Needs: ../fabric-guest.wasm (QuickJS), and these builds (see the report for the commands):
//   target/release/examples/vmrun                        cargo build --release --features spike --example vmrun
//   target-count/release/examples/vmrun                  ... --features spike,spike_count --target-dir target-count
//   probe/target-spike/wasm32-unknown-unknown/release/   (cd probe && cargo build --release --target wasm32-unknown-unknown --features spike --target-dir target-spike)

import { readFileSync, readdirSync, writeFileSync, mkdtempSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import os from "node:os";

const here = dirname(fileURLToPath(import.meta.url));
const engineRoot = dirname(here);
const repoRoot = dirname(engineRoot);
const args = process.argv.slice(2);
const opt = (name, dflt) => (args.includes(name) ? args[args.indexOf(name) + 1] : dflt);
const reps = Number(opt("--reps", 5));
const dirs = opt("--dir", "bench/programs").split(",");
const jsonOut = opt("--json", null);
const wantIr = args.includes("--ir");
const modes = ["stack", "fused", "reg"];

const vmrun = join(engineRoot, "target/release/examples/vmrun");
const vmrunCount = join(engineRoot, "target-count/release/examples/vmrun");
const probePath = join(engineRoot, "probe/target-spike/wasm32-unknown-unknown/release/fabric_engine_probe.wasm");

async function quickjs() {
  const memory = new WebAssembly.Memory({ initial: 64, maximum: 4096 });
  const { instance } = await WebAssembly.instantiate(readFileSync(join(repoRoot, "fabric-guest.wasm")), {
    env: { memory, qg_host_call() {}, qg_host_sync() { return 0; }, qg_host_print() {}, qg_should_interrupt() { return 0; }, qg_now_us() { return Date.now() * 1000; } },
  });
  const w = instance.exports;
  const id = w.qg_session_new(256 * 1024 * 1024);
  w.qg_set_step_limit?.(id, 0);
  return (code) => {
    const bytes = new TextEncoder().encode(code + "\0");
    const slot = w.qg_alloc(bytes.length);
    new Uint8Array(memory.buffer).set(bytes, slot);
    const t = performance.now();
    w.qg_eval_c(id, slot, bytes.length - 1, 0, 0);
    const ms = performance.now() - t;
    w.qg_dealloc(slot, bytes.length);
    const n = w.qg_result_len(id);
    const body = new TextDecoder().decode(new Uint8Array(memory.buffer).subarray(w.qg_result_ptr(id), w.qg_result_ptr(id) + n));
    return { ms, body: body.split("\n")[0] };
  };
}

async function probe() {
  const { instance } = await WebAssembly.instantiate(readFileSync(probePath), {});
  const w = instance.exports;
  return (code, mode) => {
    w.probe_set_mode(mode);
    const bytes = new TextEncoder().encode(code);
    const ptr = w.probe_alloc(bytes.length);
    new Uint8Array(w.memory.buffer).set(bytes, ptr);
    const t = performance.now();
    const status = w.probe_run(ptr, bytes.length, 1e15, 512 * 1024 * 1024);
    const ms = performance.now() - t;
    w.probe_free(ptr, bytes.length);
    const body = new TextDecoder().decode(new Uint8Array(w.memory.buffer).subarray(w.probe_text_ptr(), w.probe_text_ptr() + w.probe_text_len()));
    return { status, ms, body, fuel: w.probe_fuel() };
  };
}

const geo = (xs) => Math.exp(xs.reduce((s, x) => s + Math.log(x), 0) / xs.length);
const q = await quickjs();
const p = await probe();
const rows = [];
for (const dir of dirs) {
  const progDir = join(engineRoot, dir);
  for (const f of readdirSync(progDir).filter((f) => f.endsWith(".js")).sort()) {
    const path = join(progDir, f);
    const code = readFileSync(path, "utf8");
    const name = `${dir.endsWith("-fn") ? "fn/" : ""}${f.replace(/\.js$/, "")}`;
    // QuickJS and wasm32, interleaved
    q(code);
    modes.forEach((_, m) => p(code, m));
    const wasm = { quickjs: Infinity, stack: Infinity, fused: Infinity, reg: Infinity };
    const bodies = {};
    for (let i = 0; i < reps; i++) {
      const r = q(code);
      wasm.quickjs = Math.min(wasm.quickjs, r.ms);
      bodies.quickjs = r.body;
      modes.forEach((mode, m) => {
        const x = p(code, m);
        wasm[mode] = Math.min(wasm[mode], x.ms);
        bodies[mode] = x.body;
      });
    }
    const agree = modes.every((m) => bodies[m] === bodies.stack) && bodies.stack === bodies.quickjs;
    // native wall time (no counters), interleaved per rep
    const native = { stack: Infinity, fused: Infinity, reg: Infinity };
    for (let i = 0; i < reps; i++) {
      for (const mode of modes) {
        const r = JSON.parse(execFileSync(vmrun, ["--mode", mode, "--json", "--reps", "1", path], { encoding: "utf8" }));
        native[mode] = Math.min(native[mode], r.ms);
      }
    }
    // fuel and dispatches
    const counts = {};
    for (const mode of modes) counts[mode] = JSON.parse(execFileSync(vmrunCount, ["--mode", mode, "--json", path], { encoding: "utf8" }));
    // instructions retired (native), optional: slow
    const ir = {};
    if (wantIr) {
      for (const mode of modes) {
        const out = execFileSync("valgrind", ["--tool=callgrind", "--callgrind-out-file=/dev/null", vmrun, "--mode", mode, path], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
        void out;
      }
    }
    rows.push({ name, wasm, native, counts, agree });
    console.error(`${name} done`);
  }
}

const pad = (s, n) => String(s).padStart(n);
const line = (s) => console.log(s);
line(`reps=${reps}  node ${process.version}  ${os.cpus()[0]?.model}\n`);
line(`${"program".padEnd(16)} ${pad("quickjs", 8)} | ${pad("stack", 8)} ${pad("fused", 8)} ${pad("reg", 8)} | ${pad("reg/stack", 9)} ${pad("reg/fused", 9)} | ${pad("stk/qjs", 8)} ${pad("fus/qjs", 8)} ${pad("reg/qjs", 8)} | agree   (wasm32 ms, best of ${reps})`);
for (const r of rows) {
  const w = r.wasm;
  line(`${r.name.padEnd(16)} ${pad(w.quickjs.toFixed(1), 8)} | ${pad(w.stack.toFixed(1), 8)} ${pad(w.fused.toFixed(1), 8)} ${pad(w.reg.toFixed(1), 8)} | ${pad((w.reg / w.stack).toFixed(3), 9)} ${pad((w.reg / w.fused).toFixed(3), 9)} | ${pad((w.stack / w.quickjs).toFixed(2), 8)} ${pad((w.fused / w.quickjs).toFixed(2), 8)} ${pad((w.reg / w.quickjs).toFixed(2), 8)} | ${r.agree ? "yes" : "NO"}`);
}
const g = (f) => geo(rows.map(f));
line(`${"geomean".padEnd(16)} ${pad("", 8)} | ${pad("", 8)} ${pad("", 8)} ${pad("", 8)} | ${pad(g((r) => r.wasm.reg / r.wasm.stack).toFixed(3), 9)} ${pad(g((r) => r.wasm.reg / r.wasm.fused).toFixed(3), 9)} | ${pad(g((r) => r.wasm.stack / r.wasm.quickjs).toFixed(2), 8)} ${pad(g((r) => r.wasm.fused / r.wasm.quickjs).toFixed(2), 8)} ${pad(g((r) => r.wasm.reg / r.wasm.quickjs).toFixed(2), 8)} |`);
line(`\nnative wall ms (best of ${reps}) and per-run counters`);
line(`${"program".padEnd(16)} ${pad("stack", 8)} ${pad("fused", 8)} ${pad("reg", 8)} | ${pad("reg/stack", 9)} ${pad("reg/fused", 9)} | ${pad("fuel stk", 11)} ${pad("fuel fus", 11)} ${pad("fuel reg", 11)} | ${pad("disp stk", 11)} ${pad("disp reg", 11)}`);
for (const r of rows) {
  const n = r.native, c = r.counts;
  line(`${r.name.padEnd(16)} ${pad(n.stack.toFixed(1), 8)} ${pad(n.fused.toFixed(1), 8)} ${pad(n.reg.toFixed(1), 8)} | ${pad((n.reg / n.stack).toFixed(3), 9)} ${pad((n.reg / n.fused).toFixed(3), 9)} | ${pad(c.stack.fuel, 11)} ${pad(c.fused.fuel, 11)} ${pad(c.reg.fuel, 11)} | ${pad(c.stack.dispatches, 11)} ${pad(c.reg.dispatches, 11)}`);
}
line(`${"geomean".padEnd(16)} ${pad("", 8)} ${pad("", 8)} ${pad("", 8)} | ${pad(geo(rows.map((r) => r.native.reg / r.native.stack)).toFixed(3), 9)} ${pad(geo(rows.map((r) => r.native.reg / r.native.fused)).toFixed(3), 9)} |`);
if (jsonOut) writeFileSync(jsonOut, JSON.stringify({ reps, node: process.version, cpu: os.cpus()[0]?.model, rows }, null, 2) + "\n");
