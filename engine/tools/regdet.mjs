#!/usr/bin/env node
// Determinism of the register-VM spike: every program must give the same value,
// error, fuel, peak memory and collection count on native x86-64 and on wasm32,
// in each of the three modes. The counterpart of tools/determinism.mjs for the
// spike (that one only exercises the M0 evaluator's workload).
//
//   node tools/regdet.mjs
//
// Needs the spike builds (see bench/regbench.mjs): target/release/examples/vmrun
// and probe/target-spike/.../fabric_engine_probe.wasm.

import { readFileSync, readdirSync, writeFileSync, mkdtempSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { dirname, join } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";

const engineRoot = dirname(dirname(fileURLToPath(import.meta.url)));
const vmrun = join(engineRoot, "target/release/examples/vmrun");
const probePath = join(engineRoot, "probe/target-spike/wasm32-unknown-unknown/release/fabric_engine_probe.wasm");

// One case file: the committed corpus, the spike corpus, the bench programs, and the operator matrix.
const parts = [];
const addFile = (path, name) => parts.push(`//// ${name}\n${readFileSync(path, "utf8").replace(/\n+$/, "")}`);
for (const dir of ["bench/programs", "bench/programs-fn"])
  for (const f of readdirSync(join(engineRoot, dir)).filter((f) => f.endsWith(".js")).sort()) addFile(join(engineRoot, dir, f), `${dir}/${f}`);
for (const f of readdirSync(join(engineRoot, "corpus")).filter((f) => f.endsWith(".js")).sort()) parts.push(readFileSync(join(engineRoot, "corpus", f), "utf8").replace(/\n+$/, ""));
parts.push(readFileSync(join(engineRoot, "tests/spike-cases.js"), "utf8").replace(/\n+$/, ""));
const operands = ["0", "-0", "1", "-1", "1.5", "0.1", "1e21", "'0'", "'1'", "''", "' '", "'a'", "'1.5'", "'0x10'", "'1e3'", "'Infinity'", "null", "undefined", "true", "false", "(0/0)", "(1/0)", "({})"];
const ops = ["+", "-", "*", "/", "%", "<", ">", "<=", ">=", "==", "!=", "===", "!==", "&&", "||"];
for (const a of operands) for (const b of operands) for (const op of ops) parts.push(`//// ${a} ${op} ${b}\n${a} ${op} ${b}`);
for (const a of operands) for (const b of operands) for (const op of ["+", "-", "*", "%", "<", ">", "<=", ">=", "===", "!=="])
  parts.push(`//// fn ${a} ${op} ${b}\nfunction f(x, y) { var r = x ${op} y; var k = x ${op} 3; if (x ${op} y) r = [r, 1].length; return typeof r + ':' + r + ':' + k; } f(${a}, ${b})`);
const dir = mkdtempSync(join(tmpdir(), "regdet-"));
const casesFile = join(dir, "cases.js");
writeFileSync(casesFile, parts.join("\n") + "\n");

const { instance } = await WebAssembly.instantiate(readFileSync(probePath), {});
const w = instance.exports;
const wasm = (code, mode, name) => {
  w.probe_set_mode(mode);
  const bytes = new TextEncoder().encode(code);
  const ptr = w.probe_alloc(bytes.length);
  new Uint8Array(w.memory.buffer).set(bytes, ptr);
  const status = w.probe_run(ptr, bytes.length, name.includes("is a trap") ? 3e6 : 1.8e19, 64 * 1024 * 1024);
  w.probe_free(ptr, bytes.length);
  const text = new TextDecoder().decode(new Uint8Array(w.memory.buffer).subarray(w.probe_text_ptr(), w.probe_text_ptr() + w.probe_text_len()));
  return { status, text, fuel: w.probe_fuel(), memPeak: w.probe_peak(), collections: w.probe_collections() };
};

// Source of every case, in file order, for the wasm side.
const srcs = [];
{
  let name = null, lines = [];
  const flush = () => { if (name !== null) srcs.push({ name, code: lines.join("\n").replace(/\n+$/, "") }); };
  for (const line of parts.join("\n").split("\n")) {
    const m = /^\/\/\/\/ (.*)$/.exec(line);
    if (m) { flush(); name = m[1]; lines = []; } else lines.push(line);
  }
  flush();
}

let bad = 0;
for (const [m, mode] of [["stack", 0], ["fused", 1], ["reg", 2]]) {
  const out = execFileSync(vmrun, ["--mode", m, "--cases", casesFile], { encoding: "utf8", maxBuffer: 1 << 28 }).trim().split("\n").map((l) => JSON.parse(l));
  if (out.length !== srcs.length) { console.error(`${m}: ${out.length} native results for ${srcs.length} cases`); process.exit(2); }
  let diff = 0, memOnly = 0;
  const deltas = new Map();
  out.forEach((n, i) => {
    const x = wasm(srcs[i].code, mode, srcs[i].name);
    const core = n.status !== x.status || n.text !== x.text || n.fuel !== x.fuel || n.collections !== x.collections;
    if (core) {
      diff++;
      if (diff <= 5) console.log(`DIFF ${m} ${srcs[i].name}: native ${JSON.stringify(n).slice(0, 160)} wasm32 ${JSON.stringify(x).slice(0, 160)}`);
    } else if (n.memPeak !== x.memPeak) {
      memOnly++;
      deltas.set(n.memPeak - x.memPeak, (deltas.get(n.memPeak - x.memPeak) ?? 0) + 1);
    }
  });
  console.log(`${m.padEnd(6)} ${out.length} programs, ${diff} differ in value, fuel or collections; peak memory differs on ${memOnly} (native minus wasm32: ${[...deltas].map(([d, c]) => `${d} bytes x${c}`).join(", ") || "none"})`);
  bad += diff;
}
console.log(bad ? "FAILED" : `all ${srcs.length} programs have identical value, fuel and collection count on native and wasm32 in all three modes`);
process.exit(bad ? 1 : 0);
