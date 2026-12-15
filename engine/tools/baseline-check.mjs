#!/usr/bin/env node
// Fuel and exact peak memory are properties of the program and the engine, not of the machine.
// Run the workloads natively and compare both with the committed baselines (written from wasm32 on
// x86-64). On arm64 or any other host a difference means the engine is not deterministic across
// architectures; on the same host it means the cost model changed and the baseline must be
// regenerated on purpose (node bench/bench.mjs --programs workloads --out workloads-baseline.json).
//
//   node tools/baseline-check.mjs
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
let bad = 0;
for (const [dir, file] of [["workloads", "workloads-baseline.json"], ["programs", "baseline.json"]]) {
  const base = JSON.parse(readFileSync(join(root, "bench", file), "utf8")).programs;
  const rows = JSON.parse(execFileSync(join(root, "target/release/ebench"), ["--json", "--reps", "1", "--programs", join(root, "bench", dir)], { encoding: "utf8", cwd: root }))
    .filter((r) => r.name.startsWith("program/"));
  for (const r of rows) {
    const b = base.find((x) => `program/${x.name}` === r.name);
    if (!b) { console.log(`no baseline for ${r.name}`); bad++; continue; }
    if (b.fuel !== r.fuel || b.memPeak !== r.memPeak) {
      console.log(`DIFFERS ${r.name}: fuel ${r.fuel} vs ${b.fuel}, memPeak ${r.memPeak} vs ${b.memPeak}`);
      bad++;
    }
  }
  console.log(`${dir}: ${rows.length} programs compared with ${file}`);
}
console.log(bad ? `${bad} differ` : "fuel and peak memory match the baselines");
process.exit(bad ? 1 : 0);
