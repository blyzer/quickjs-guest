#!/usr/bin/env node
// Compare two t262 result files (status<TAB>path), engine first and QuickJS second, on the
// tests neither side skipped.
//
//   ./target/release/t262 --save /tmp/engine.tsv <test262-root>
//   node tools/t262-qjs.mjs <test262-root> --save /tmp/qjs.tsv
//   node tools/t262-compare.mjs /tmp/engine.tsv /tmp/qjs.tsv [--top N]
import { readFileSync } from "node:fs";
const rd = (f) => new Map(readFileSync(f, "utf8").split("\n").filter((l) => l && l[0] !== "#").map((l) => l.split("\t")).map(([s, p]) => [p, s]));
const [ef, qf] = process.argv.slice(2);
const top = Number(process.argv[process.argv.indexOf("--top") + 1]) || 15;
const e = rd(ef), q = rd(qf);
let n = 0, both = 0, eo = 0, qo = 0, neither = 0;
const g = {}, engineOnly = [];
for (const [p, qs] of q) {
  const es = e.get(p);
  if (qs === "skip" || es === undefined || es === "skip") continue;
  n++;
  const a = es === "pass", b = qs === "pass";
  if (a && b) both++; else if (a) { eo++; engineOnly.push(p); } else if (b) qo++; else neither++;
  const k = p.split("/").slice(0, 2).join("/");
  const r = (g[k] ??= { n: 0, e: 0, q: 0 });
  r.n++; if (a) r.e++; if (b) r.q++;
}
const pct = (x, d) => (d ? (100 * x / d).toFixed(2) + "%" : "n/a");
console.log(`tests neither side skipped: ${n}`);
console.log(`engine passes ${both + eo} (${pct(both + eo, n)})   QuickJS passes ${both + qo} (${pct(both + qo, n)})`);
console.log(`both ${both}   engine only ${eo}   QuickJS only ${qo}   neither ${neither}\n`);
console.log(`${"group".padEnd(32)} ${"tests".padStart(6)} ${"engine".padStart(7)} ${"QuickJS".padStart(8)}   engine rate`);
for (const [k, r] of Object.entries(g).sort((x, y) => y[1].n - x[1].n).slice(0, top))
  console.log(`${k.padEnd(32)} ${String(r.n).padStart(6)} ${String(r.e).padStart(7)} ${String(r.q).padStart(8)}   ${pct(r.e, r.n)}`);
if (engineOnly.length) console.log(`\npassed by the engine but not QuickJS:\n  ${engineOnly.join("\n  ")}`);
