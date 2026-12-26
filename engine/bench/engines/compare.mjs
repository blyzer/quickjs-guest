#!/usr/bin/env node
// The original QuickJS, QuickJS-NG, rquickjs and fabric-engine on the same programs, natively: time, memory of
// the process, size, and startup. Each engine is built the way its own release build is: the original with
// -O2 -fwrapv (its Makefile), QuickJS-NG with -O3 -DNDEBUG (CMake Release), and rquickjs from crates.io and
// fabric-engine with fabric-engine's release profile. A run makes a runtime, runs the program and frees the
// runtime. Every engine has a memory limit, and an interrupt handler or a fuel limit; no program reaches one.
//
//   node bench/engines/compare.mjs --original DIR [--rounds N] [--reps N] [--only NAME] [--out FILE]
//   node bench/engines/compare.mjs --original DIR --instructions [--only NAME] [--out FILE]
//
// --instructions counts the instructions of one run of each program under valgrind instead, four at a time: the
// one figure that what else the machine does cannot move. It is not time.
//
// DIR is the unpacked source of the original from https://bellard.org/quickjs/. Linux only. The machine must be idle.

import { execFile, execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";
import os from "node:os";
import { promisify } from "node:util";

const here = dirname(fileURLToPath(import.meta.url));
const engineRoot = join(here, "../.."), repoRoot = dirname(engineRoot);
const args = process.argv.slice(2);
const opt = (name, otherwise) => (args.includes(name) ? args[args.indexOf(name) + 1] : otherwise);
const original = opt("--original"), only = opt("--only"), out = opt("--out");
const rounds = Number(opt("--rounds", "5")), reps = Number(opt("--reps", "3"));
if (!original || !existsSync(join(original, "quickjs.c"))) {
  console.error("--original DIR: the unpacked source of https://bellard.org/quickjs/");
  process.exit(2);
}

const tmp = mkdtempSync(join(tmpdir(), "engines-"));
const target = process.env.CARGO_TARGET_DIR ?? join(engineRoot, "target/engines");
mkdirSync(target, { recursive: true });
function cc(name, dir, files, flags) {
  const bin = join(tmp, name);
  const sources = files.map((f) => join(dir, `${f}.c`));
  execFileSync("gcc", ["-w", "-D_GNU_SOURCE", ...flags, `-I${dir}`, join(here, "run.c"), ...sources, "-lm", "-lpthread", "-o", bin], { stdio: "inherit" });
  return bin;
}
const version = readFileSync(join(original, "VERSION"), "utf8").trim();
const ng = join(repoRoot, "vendor/quickjs");
execFileSync("cargo", ["build", "--release", "--locked"], { cwd: here, stdio: "inherit", env: { ...process.env, CARGO_TARGET_DIR: target } });
const engines = [
  ["QuickJS", cc("quickjs", original, ["quickjs", "libregexp", "libunicode", "cutils", "dtoa"], ["-O2", "-fwrapv", `-DCONFIG_VERSION="${version}"`])],
  ["QuickJS-NG", cc("quickjs-ng", ng, ["quickjs", "libregexp", "libunicode", "dtoa"], ["-O3", "-DNDEBUG"])],
  ["rquickjs", join(target, "release/rquickjs")],
  ["fabric-engine", join(target, "release/fabric")],
];

const programs = ["workloads", "library"].flatMap((set) => {
  const dir = join(engineRoot, "bench", set);
  return readdirSync(dir).filter((f) => f.endsWith(".js")).sort().map((f) => ({ set, name: f.slice(0, -3), file: join(dir, f) }));
}).filter((p) => !only || p.name === only);
const empty = join(tmp, "empty.js");
writeFileSync(empty, "1");

const run = (bin, file, n) => JSON.parse(execFileSync(bin, [file, String(n)], { encoding: "utf8", maxBuffer: 1 << 26 }));
const geo = (xs) => Math.exp(xs.reduce((sum, x) => sum + Math.log(x), 0) / xs.length);
const median = (xs) => {
  const sorted = [...xs].sort((a, b) => a - b), half = sorted.length >> 1;
  return sorted.length % 2 ? sorted[half] : (sorted[half - 1] + sorted[half]) / 2;
};

const names = engines.map(([n]) => n);
const line = (first, cells) => console.log(first.padEnd(18) + cells.map((c) => String(c).padStart(15)).join(""));
if (args.includes("--instructions")) {
  const count = async (bin, file) => {
    const { stdout, stderr } = await promisify(execFile)("valgrind", ["--tool=callgrind", "--callgrind-out-file=/dev/null", bin, file, "1"], { maxBuffer: 1 << 26 });
    return { ir: Number(/Collected : (\d+)/.exec(stderr)[1]), result: JSON.parse(stdout).result };
  };
  const todo = programs.flatMap((p) => engines.map(([, bin], e) => ({ p, e, bin }))), found = new Map();
  await Promise.all(Array.from({ length: 4 }, async () => {
    for (let job; (job = todo.shift()); ) found.set(`${job.p.name} ${job.e}`, await count(job.bin, job.p.file));
  }));
  console.log(`\ninstructions of one run, millions  original QuickJS ${version}`);
  line("", names);
  const rows = programs.map((p) => ({ set: p.set, name: p.name, runs: names.map((_, e) => found.get(`${p.name} ${e}`)) }));
  const agree = rows.every((r) => r.runs.every((x) => x.result === r.runs[0].result));
  for (const r of rows) line(r.name, r.runs.map((x) => (x.ir / 1e6).toFixed(1)));
  const over = {};
  console.log("\nover QuickJS-NG, geometric mean");
  for (const set of ["workloads", "library", "all"].filter((s) => s === "all" || rows.some((r) => r.set === s))) {
    const some = rows.filter((r) => set === "all" || r.set === set);
    over[set] = names.map((_, e) => geo(some.map((r) => r.runs[e].ir / r.runs[1].ir)));
    line(set, over[set].map((x) => x.toFixed(3)));
  }
  if (!agree) console.log("RESULTS DIFFER");
  if (out) writeFileSync(out, JSON.stringify({ original: version, engines: names, instructionsOverNg: over, programs: rows }, null, 1) + "\n");
  process.exit(agree ? 0 : 1);
}

// Every round goes through all programs and engines, and begins with another engine, so that what else the
// machine does meets all of them. The time of a round is the best of its repetitions.
const rows = programs.map((p) => ({ set: p.set, name: p.name, result: null, agree: true, ms: engines.map(() => []), peakKiB: engines.map(() => 0) }));
const start = engines.map(() => []), idle = engines.map(() => 0);
for (let round = 0; round < rounds; round++) {
  for (let i = 0; i < engines.length; i++) {
    const e = (i + round) % engines.length;
    start[e].push(median(run(engines[e][1], empty, 300).ms));
    idle[e] = Math.max(idle[e], run(engines[e][1], empty, 1).peakKiB);
  }
  programs.forEach((p, k) => {
    for (let i = 0; i < engines.length; i++) {
      const e = (i + round) % engines.length, row = rows[k];
      const r = run(engines[e][1], p.file, reps);
      row.result ??= r.result;
      row.agree &&= row.result === r.result;
      row.ms[e].push(Math.min(...r.ms));
      // One more process that runs the program once, as what a runtime leaves behind is not the program's.
      if (round === 0) row.peakKiB[e] = run(engines[e][1], p.file, 1).peakKiB;
    }
  });
}

const mib = (kib) => (kib / 1024).toFixed(1);
console.log(`\n${os.cpus()[0]?.model}  ${rounds} rounds of the best of ${reps}  original QuickJS ${version}\n\nmilliseconds, median of the rounds`);
line("", names);
for (const r of rows) line(r.name + (r.agree ? "" : " (RESULTS DIFFER)"), r.ms.map((ms) => median(ms).toFixed(2)));
const ratio = (set, value) => names.map((_, e) => geo(rows.filter((r) => set === "all" || r.set === set).map((r) => value(r, e) / value(r, 1))));
const time = (r, e) => median(r.ms[e]);
const summary = {};
console.log("\ntime over QuickJS-NG, geometric mean");
for (const set of ["workloads", "library", "all"].filter((s) => s === "all" || rows.some((r) => r.set === s))) {
  summary[set] = ratio(set, time);
  line(set, summary[set].map((x) => x.toFixed(3)));
}
// How far the mean of all programs moves from round to round.
const perRound = Array.from({ length: rounds }, (_, i) => ratio("all", (r, e) => r.ms[e][i]));
line("lowest round", names.map((_, e) => Math.min(...perRound.map((r) => r[e])).toFixed(3)));
line("highest round", names.map((_, e) => Math.max(...perRound.map((r) => r[e])).toFixed(3)));
console.log("\nmost memory of the process, MiB (a process that runs `1` in the last line)");
line("", names);
for (const r of rows) line(r.name, r.peakKiB.map(mib));
line("nothing", idle.map(mib));
const memory = ratio("all", (r, e) => r.peakKiB[e]);
line("over QuickJS-NG", memory.map((x) => x.toFixed(3)));
console.log("\none more runtime that runs `1`, in a process that made some before, ms, and the stripped program");
line("", names);
line("startup", start.map((s) => median(s).toFixed(3)));
const sizes = engines.map(([, bin], i) => {
  const stripped = join(tmp, `stripped-${i}`);
  execFileSync("strip", ["-o", stripped, bin]);
  return { bytes: statSync(stripped).size, gzip: gzipSync(readFileSync(stripped)).length };
});
line("bytes", sizes.map((s) => s.bytes));
line("bytes, gzip", sizes.map((s) => s.gzip));
const differ = rows.filter((r) => !r.agree).map((r) => r.name);
console.log(differ.length ? `\nresults differ: ${differ.join(", ")}` : `\nall ${rows.length} programs give the same result on every engine`);
if (out) {
  const report = { cpu: os.cpus()[0]?.model, original: version, rounds, reps, engines: names, timeOverNg: summary, timePerRound: perRound, memoryOverNg: memory, startupMs: start.map(median), idleKiB: idle, sizes, programs: rows };
  writeFileSync(out, JSON.stringify(report, null, 1) + "\n");
}
process.exit(differ.length ? 1 : 0);
