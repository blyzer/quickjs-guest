#!/usr/bin/env node
// Run corpus cases twice on the native engine, once as usual and once collecting wherever a collection may
// run (`jsr --stress-gc`), and compare the results. A value that native code holds without a root is gone
// the next time script runs in the second run: the engine then panics, or answers something else.
// Fuel, memory and the number of collections differ; nothing else may. (test262: `t262 --stress-gc`.)
//
//   node tools/stress-gc.mjs [--jobs N] [--shard I/N] [--timeout SECONDS] [file ...]
//
// Case files are those of tools/diff.mjs; with no argument, every file in corpus/ and corpus/modules/. A case over the timeout is
// listed, not failed: a collection at every instruction is thousands of times slower than none.

import { readFileSync, readdirSync } from "node:fs";
import { spawn } from "node:child_process";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const jsr = process.env.JSR ?? join(root, "target/release/jsr");
const argv = process.argv.slice(2);
const option = (name, dflt) => {
  const i = argv.indexOf(name);
  return i < 0 ? dflt : argv.splice(i, 2)[1];
};
const jobs = Number(option("--jobs", 2));
const timeout = Number(option("--timeout", 60)) * 1000;
const [shard, shards] = option("--shard", "0/1").split("/").map(Number);
const files = argv.length ? argv : ["corpus", "corpus/modules"].flatMap((d) =>
  readdirSync(join(root, d)).filter((f) => f.endsWith(".js")).sort().map((f) => join(root, d, f)));

const cases = [];
for (const f of files) {
  const parts = readFileSync(f, "utf8").split(/^\/\/\/\/ (.*)$/m);
  if (parts.length === 1) cases.push({ name: basename(f), code: parts[0] });
  for (let i = 1; i < parts.length; i += 2) cases.push({ name: `${basename(f)}: ${parts[i]}`, code: parts[i + 1].trim() });
}

// The jobs a case queued run between the steps, so a second step makes the jobs part of the case.
const run = (code, extra) =>
  new Promise((done) => {
    const p = spawn(jsr, ["--json", ...extra, "-"], { stdio: ["pipe", "pipe", "pipe"] });
    let out = "", err = "", late = false;
    const timer = setTimeout(() => { late = true; p.kill("SIGKILL"); }, timeout);
    p.stdout.on("data", (d) => (out += d));
    p.stderr.on("data", (d) => (err += d));
    p.stdin.on("error", () => {});
    p.on("close", (code) => {
      clearTimeout(timer);
      if (late) return done({ late });
      if (!out) return done({ key: `crash (${code}): ${err.split("\n").filter((l) => !l.startsWith("note:")).join(" ").trim().slice(0, 300)}` });
      const { fuel, memPeak, collections, ...rest } = JSON.parse(out);
      done({ key: JSON.stringify(rest) });
    });
    p.stdin.end(code);
  });

const mine = cases.filter((_, i) => i % shards === shard);
let next = 0, same = 0;
const late = [], bad = [];
await Promise.all(Array.from({ length: jobs }, async () => {
  while (next < mine.length) {
    const c = mine[next++];
    // Reading a global in a last step waits for the jobs of the case and collects once more after them.
    const code = c.code.includes("\n//@@\n") ? c.code : `${c.code}\n//@@\ntypeof globalThis`;
    const fuel = ["--fuel", "4000000000"], stress = [...fuel, "--stress-gc"];
    const a = [await run(c.code, fuel), await run(code, fuel)];
    const b = [await run(c.code, stress)];
    b.push(b[0].late || code === c.code ? b[0] : await run(code, stress));
    if ([...a, ...b].some((r) => r.late)) late.push(c.name);
    else if (a[0].key === b[0].key && a[1].key === b[1].key) same++;
    else bad.push(`${c.name}\n  usual : ${a[0].key.slice(0, 300)}\n  stress: ${(a[0].key === b[0].key ? b[1] : b[0]).key.slice(0, 400)}`);
  }
}));
for (const n of late) console.log(`TIMEOUT   ${n}`);
for (const n of bad) console.log(`DIFFERENT ${n}`);
console.log(`\n${mine.length} cases: ${same} the same, ${bad.length} different, ${late.length} over the time limit`);
process.exit(bad.length ? 1 : 0);
