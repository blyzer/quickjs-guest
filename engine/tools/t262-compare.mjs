#!/usr/bin/env node
// Compare two t262 result files (status<TAB>path), engine first and QuickJS second, on the
// tests neither side skipped.
//
//   ./target/release/t262 --save /tmp/engine.tsv <test262-root>
//   node tools/t262-qjs.mjs <test262-root> --save /tmp/qjs.tsv
//   node tools/t262-compare.mjs /tmp/engine.tsv /tmp/qjs.tsv [--top N]
//   node tools/t262-compare.mjs --all NAME=FILE NAME=FILE ...
//
// --all compares any number of them, on the tests that none of them skipped. With `--root DIR` (the test262
// checkout) it also sets apart the tests of the features that t262.rs skips by default, and counts them by feature.
import { readFileSync } from "node:fs";
const rd = (f) => new Map(readFileSync(f, "utf8").split("\n").filter((l) => l && l[0] !== "#").map((l) => l.split("\t")).map(([s, p]) => [p, s]));
if (process.argv[2] === "--all") {
  const rest = process.argv.slice(3), at = rest.indexOf("--root");
  const root = at < 0 ? null : rest.splice(at, 2)[1];
  const sides = rest.map((a) => [a.slice(0, a.indexOf("=")), rd(a.slice(a.indexOf("=") + 1))]);
  const shared = [...sides[0][1].keys()].filter((p) => sides.every(([, r]) => r.has(p) && r.get(p) !== "skip"));
  const part = (p) => (/\/module-code\/|\/dynamic-import\/|\/import\.meta\/|\/statements\/(im|ex)port\//.test(p) ? "modules" : p.split("/")[0]);
  const row = (first, cells) => console.log(first.padEnd(30) + cells.map((c) => String(c).padStart(18)).join(""));
  const table = (tests, group) => {
    row("", ["tests", ...sides.map(([n]) => n)]);
    const count = (k, some) => row(k, [some.length, ...sides.map(([, r]) => {
      const pass = some.filter((p) => r.get(p) === "pass").length;
      return `${pass} ${((100 * pass) / some.length).toFixed(2)}%`;
    })]);
    const groups = Object.groupBy(tests, group);
    for (const k of Object.keys(groups).sort()) count(k, groups[k]);
    count("all", tests);
  };
  console.log(`tests that no side skipped: ${shared.length}\n`);
  table(shared, part);
  if (root) {
    const list = /DEFAULT_SKIP_FEATURES[^=]*= &\[(.*?)\];/s.exec(readFileSync(new URL("../src/bin/t262.rs", import.meta.url), "utf8"))[1];
    // A test that needs several of them counts under the first in this order.
    const first = ["Temporal", "explicit-resource-management", "Atomics", "SharedArrayBuffer", "cross-realm"];
    const names = [...list.matchAll(/^\s*"([^"]+)"/gm)].map((m) => m[1]);
    const skipped = [...new Set([...first.filter((f) => names.includes(f)), ...names])];
    const needs = new Map(shared.map((p) => {
      const meta = /\/\*---(.*?)---\*\//s.exec(readFileSync(`${root}/test/${p}`, "utf8"))?.[1] ?? "";
      const m = /^features:[ \t]*(?:\[(.*?)\]|((?:[\r\n]+[ \t]+-.*)+))/ms.exec(meta), names = (m?.[1] ?? m?.[2] ?? "").match(/[\w.-]*\w/g) ?? [];
      return [p, skipped.find((f) => names.includes(f))];
    }));
    console.log("\nwithout the features that t262 skips");
    table(shared.filter((p) => !needs.get(p)), part);
    console.log("\nthe tests of those features");
    table(shared.filter((p) => needs.get(p)), (p) => needs.get(p));
    console.log("");
  }
  row("only this", ["", ...sides.map(([n, r]) => shared.filter((p) => r.get(p) === "pass" && sides.every(([m, s]) => m === n || s.get(p) !== "pass")).length)]);
  row("only not this", ["", ...sides.map(([n, r]) => shared.filter((p) => r.get(p) !== "pass" && sides.every(([m, s]) => m === n || s.get(p) === "pass")).length)]);
  process.exit(0);
}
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
