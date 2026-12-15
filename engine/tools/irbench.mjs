#!/usr/bin/env node
// Instructions retired, engine against QuickJS, per workload, under callgrind.
//
// Wall time on a shared CI runner moves by 10% or more between runs. Instructions retired do not
// move at all for a deterministic program, so this is the speed measurement a hosted runner can
// make. It is not the speed bar: an instruction ratio and a wasm time ratio differ (the engine
// runs more instructions per second than its ratio suggests on some programs and fewer on
// others), so it is a regression gate and a profile, not a replacement for timing on quiet hardware.
//
//   node tools/irbench.mjs [--programs DIR] [--out FILE] [--check FILE] [--tolerance PCT]
//
// --out writes {arch, programs:[{name, engineIr, quickjsIr, ratio}]}; --check compares the engine's
// own-binary instruction counts (libc excluded, see ownIr) with such a file written on the same
// architecture and exits 1 if any program uses more than PCT percent (default 1) more, or any result differs.
//
// Needs valgrind, gcc, and
//   (cd engine && CARGO_PROFILE_RELEASE_DEBUG=false cargo build --release --example runfile)
// The QuickJS binary is built here from the vendored source into a temp directory.

import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync, writeFileSync, mkdtempSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
import os from "node:os";

const here = dirname(fileURLToPath(import.meta.url));
const engineRoot = dirname(here), repoRoot = dirname(engineRoot);
const a = process.argv.slice(2);
const opt = (n, d) => (a.includes(n) ? a[a.indexOf(n) + 1] : d);
const dir = opt("--programs", "").startsWith("/") ? opt("--programs", "") : join(engineRoot, "bench", opt("--programs", "workloads"));
const out = opt("--out", null), check = opt("--check", null), tol = Number(opt("--tolerance", "1"));
const runfile = join(engineRoot, "target/release/examples/runfile");
if (!existsSync(runfile)) { console.error(`missing ${runfile}: cargo build --release --example runfile`); process.exit(2); }

const tmp = mkdtempSync(join(tmpdir(), "irbench-"));
const q = join(repoRoot, "vendor/quickjs");
const qjs = join(tmp, "qjs-main");
execFileSync("gcc", ["-O2", "-D_GNU_SOURCE", `-I${q}`, join(engineRoot, "bench/native/qjs-main.c"),
  ...["quickjs", "libregexp", "libunicode", "dtoa"].map((f) => join(q, `${f}.c`)), "-lm", "-lpthread", "-o", qjs], { stdio: "inherit" });

// Instructions retired inside the program's own binary, from the callgrind file: cost lines under
// the `ob=` of that binary, skipping the inclusive line that follows each `calls=`. The rest is
// libc and the loader, whose instruction counts change with the C library of the machine (a CI
// image with a newer glibc retired 2% to 6% more instructions in `malloc` and `free` for the same
// engine), so the regression gate uses the binary's own count and the total is only reported.
function ownIr(text, binName) {
  const names = new Map();
  let cur = null, skip = false, sum = 0;
  for (const line of text.split("\n")) {
    if (line.startsWith("ob=") || line.startsWith("cob=")) {
      // A name is given once, on whichever of `ob=` and `cob=` mentions the object first.
      const m = /^c?ob=\((\d+)\)(?: (.*))?/.exec(line);
      if (m[2] !== undefined) names.set(m[1], m[2]);
      if (line.startsWith("ob=")) cur = names.get(m[1]) ?? "";
    } else if (line.startsWith("calls=")) skip = true;
    else if (/^[+\-*]?\d+ \d+/.test(line) || /^\* \d+/.test(line)) {
      if (skip) { skip = false; continue; }
      if (cur && cur.endsWith(binName)) sum += Number(line.split(" ")[1]);
    }
  }
  return sum;
}
function ir(bin, file, tag) {
  const o = join(tmp, `${tag}.out`);
  const res = execFileSync("valgrind", ["--tool=callgrind", `--callgrind-out-file=${o}`, bin, file], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
  const text = readFileSync(o, "utf8");
  const m = /^summary: (\d+)/m.exec(text);
  return { ir: Number(m[1]), own: ownIr(text, bin.split("/").pop()), result: res.split("\n")[0] };
}
const rows = [];
for (const f of readdirSync(dir).filter((f) => f.endsWith(".js")).sort()) {
  const file = join(dir, f), name = f.replace(/\.js$/, "");
  const e = ir(runfile, file, `e-${name}`), k = ir(qjs, file, `q-${name}`);
  // runfile prints `result "text"`; QuickJS prints `result text`.
  const same = e.result.replace(/^result "?|"$/g, "") === k.result.replace(/^result /, "");
  rows.push({ name, engineIr: e.ir, engineOwnIr: e.own, quickjsIr: k.ir, ratio: +(e.ir / k.ir).toFixed(3), resultsAgree: same });
}
const g = Math.exp(rows.reduce((s, r) => s + Math.log(r.ratio), 0) / rows.length);
console.log(`${os.arch()}  valgrind callgrind, native, instructions retired\n`);
console.log(`${"program".padEnd(18)} ${"engine".padStart(14)} ${"engine own".padStart(14)} ${"QuickJS".padStart(14)} ${"ratio".padStart(7)}  agree`);
for (const r of rows) console.log(`${r.name.padEnd(18)} ${String(r.engineIr).padStart(14)} ${String(r.engineOwnIr).padStart(14)} ${String(r.quickjsIr).padStart(14)} ${r.ratio.toFixed(2).padStart(6)}x  ${r.resultsAgree ? "yes" : "NO"}`);
console.log(`\ngeometric mean engine / QuickJS instructions: ${g.toFixed(2)}x`);
let bad = rows.filter((r) => !r.resultsAgree).length;
if (out) writeFileSync(out, JSON.stringify({ arch: os.arch(), geometricMean: +g.toFixed(3), programs: rows }, null, 2) + "\n");
if (check) {
  const base = JSON.parse(readFileSync(check, "utf8"));
  if (base.arch !== os.arch()) console.log(`\nbaseline is for ${base.arch}, this is ${os.arch()}: instruction counts differ by architecture, not compared`);
  else for (const r of rows) {
    const b = base.programs.find((x) => x.name === r.name);
    if (!b) continue;
    const pct = (100 * (r.engineOwnIr - b.engineOwnIr)) / b.engineOwnIr;
    if (pct > tol) { console.log(`REGRESSION ${r.name}: engine's own ${r.engineOwnIr} against baseline ${b.engineOwnIr} (+${pct.toFixed(2)}%)`); bad++; }
  }
}
process.exit(bad ? 1 : 0);
