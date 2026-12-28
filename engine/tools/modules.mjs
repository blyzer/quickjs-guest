#!/usr/bin/env node
// Two modules with the qg_* interface side by side, on the programs of bench/workloads and bench/library: the least memory
// limit of a session at which each program still ends with its result, and how long it takes with plenty.
//
//   node tools/modules.mjs A.wasm B.wasm [--limits] [--times] [--rounds N]
//
// Without --limits and --times it does both. A limit is found by halving, to 1 KiB: it works, and 1 KiB less does not.
// Times are the median of N rounds (default 9), the two modules taking turns, each time in a new instance: loading the
// module is not in them, making the session is.

import { readFileSync, readdirSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const args = process.argv.slice(2);
const flags = args.filter((a) => a.startsWith("--"));
const roundsAt = args.indexOf("--rounds");
const rounds = roundsAt < 0 ? 9 : Number(args[roundsAt + 1]);
const paths = args.filter((a, i) => !a.startsWith("--") && (roundsAt < 0 || i !== roundsAt + 1));
if (paths.length !== 2) {
  console.error("usage: node tools/modules.mjs A.wasm B.wasm [--limits] [--times] [--rounds N]");
  process.exit(2);
}
const wants = (flag) => flags.includes(flag) || !(flags.includes("--limits") || flags.includes("--times"));
const modules = await Promise.all(paths.map((p) => WebAssembly.compile(readFileSync(p))));
const names = paths.map((p) => basename(p, ".wasm"));

const bench = join(dirname(dirname(fileURLToPath(import.meta.url))), "bench");
const programs = ["workloads", "library"].flatMap((dir) =>
  readdirSync(join(bench, dir))
    .filter((f) => f.endsWith(".js"))
    .sort()
    .map((f) => ({ name: f.slice(0, -3), source: readFileSync(join(bench, dir, f)) })),
);

/** Run a program in a session with `limit` bytes: how it ended, what it gave, and the time in milliseconds. */
function run(module, source, limit) {
  const memory = new WebAssembly.Memory({ initial: 256 });
  const env = {
    memory,
    qg_host_call() {},
    qg_host_sync: () => 0,
    qg_host_print() {},
    qg_should_interrupt: () => 0,
    qg_now_us: () => 0,
  };
  const w = new WebAssembly.Instance(module, { env }).exports;
  const at = w.qg_alloc(source.length + 1);
  new Uint8Array(memory.buffer).set([...source, 0], at);
  const start = performance.now();
  const id = w.qg_session_new(limit);
  if (id === 0) return { text: "no session", ok: false };
  w.qg_set_step_limit(id, 0);
  let state = w.qg_eval(id, at, source.length, 0, 0);
  for (let i = 0; state === 0 && i < 100; i++) state = w.qg_poll(id);
  const ms = performance.now() - start;
  const from = w.qg_result_ptr(id);
  const text = new TextDecoder().decode(new Uint8Array(memory.buffer).slice(from, from + w.qg_result_len(id)));
  return { ok: state === 1, text, ms };
}

const plenty = 1 << 30;
let failed = false;
for (const p of programs) {
  const [a, b] = modules.map((m) => run(m, p.source, plenty));
  p.text = a.text;
  if (!a.ok || !b.ok || a.text !== b.text) {
    failed = true;
    console.error(`${p.name}: ${a.text.slice(0, 80)} | ${b.text.slice(0, 80)}`);
  }
}
if (failed) process.exit(1);

function leastLimit(module, p) {
  const works = (kib) => {
    const r = run(module, p.source, kib * 1024);
    return r.ok && r.text === p.text;
  };
  let [low, high] = [0, 1 << 20];
  while (high - low > 1) {
    const mid = (low + high) >> 1;
    if (works(mid)) high = mid;
    else low = mid;
  }
  return high;
}

const pad = (c, i) => (i === 0 ? String(c).padEnd(18) : String(c).padStart(22));
const line = (cells) => console.log(cells.map(pad).join(""));
const mean = (l) => Math.exp(l.reduce((sum, x) => sum + Math.log(x), 0) / l.length);
const table = (unit, digits, measure) => {
  line([`${unit}`, ...names, "B / A"]);
  const ratios = programs.map((p) => {
    const [a, b] = measure(p);
    line([p.name, a.toFixed(digits), b.toFixed(digits), (b / a).toFixed(2)]);
    return b / a;
  });
  line(["geometric mean", "", "", mean(ratios).toFixed(2)]);
};

if (wants("--limits")) table("least limit, KiB", 0, (p) => modules.map((m) => leastLimit(m, p)));
if (wants("--times")) {
  table("time, ms", 1, (p) => {
    const times = [[], []];
    for (let i = 0; i < rounds; i++) {
      for (const k of i % 2 ? [1, 0] : [0, 1]) times[k].push(run(modules[k], p.source, plenty).ms);
    }
    return times.map((t) => t.sort((x, y) => x - y)[t.length >> 1]);
  });
}
