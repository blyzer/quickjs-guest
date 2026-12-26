#!/usr/bin/env node
// Run a test262 checkout on QuickJS-NG (the vendored one, inside fabric-guest.wasm)
// with the same selection and judging rules as src/bin/t262.rs, so the two pass
// rates are comparable test for test.
//
//   node tools/t262-qjs.mjs <test262-root> [--save FILE] [--jobs N] [--timeout MS] [--dir D]...
//
// Rules copied from t262.rs: module tests and the permanently out-of-scope features are
// skipped; assert.js, sta.js, doneprintHandle.js (async) and `includes` are prepended; a test
// without onlyStrict/noStrict/raw runs sloppy and strict and reports the worse result; a
// negative test passes on the expected error type and phase; an async test passes when it
// reports Test262:AsyncTestComplete through `print` once the jobs have run. Differences: QuickJS has no "unsupported"
// status (a missing feature is a fail), and the per-test limit is wall time, not fuel. The module has no evalScript, so
// the tests that call it are skipped (not with --native). The default directories do not have annexB, which t262.rs runs too.
// Needs ../fabric-guest.wasm (scripts/build-wasm.sh).
//
// --native DIR runs the QuickJS or QuickJS-NG whose source is in DIR instead, built with gcc and one process per
// test (t262-native.c). That host reads modules from files, so module tests run too, and it has realms and agents.
// --no-default-skips runs the tests of every feature, as the option of t262.rs with the same name.

import { readFileSync, readdirSync, writeFileSync, existsSync, mkdtempSync } from "node:fs";
import { execFileSync, spawnSync } from "node:child_process";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { Worker, isMainThread, parentPort, workerData } from "node:worker_threads";
import os from "node:os";

const here = dirname(fileURLToPath(import.meta.url));
const wasmPath = join(dirname(dirname(here)), "fabric-guest.wasm");

const SKIP_FEATURES = new Set([
  "Atomics", "SharedArrayBuffer", "ShadowRealm", "Temporal", "IsHTMLDDA", "cross-realm", "Intl",
  "host-gc-required", "set-methods", "decorators",
  "source-phase-imports", "import-defer", "import-text", "import-bytes", "tail-call-optimization", "explicit-resource-management", "caller",
]);

function listItems(v) {
  return v.trim().replace(/^\[/, "").replace(/\]$/, "").split(",")
    .map((s) => s.trim().replace(/^["']|["']$/g, "")).filter(Boolean);
}
function parseMeta(src) {
  const m = { includes: [], flags: [], features: [], negative: null };
  const start = src.indexOf("/*---");
  if (start < 0) return m;
  const len = src.indexOf("---*/", start);
  if (len < 0) return m;
  const body = src.slice(start + 5, len);
  let key = "", phase = "", ty = "";
  for (const line of body.split(/[\n\r]/)) {
    if (!line.trim()) continue;
    const indented = /^[ \t]/.test(line);
    const t = line.trim();
    if (!indented) {
      const i = t.indexOf(":");
      const [k, v] = i < 0 ? [t, ""] : [t.slice(0, i), t.slice(i + 1)];
      key = k.trim();
      const list = { includes: m.includes, flags: m.flags, features: m.features }[key];
      if (list && v.trim().startsWith("[")) list.push(...listItems(v));
    } else if (t.startsWith("- ")) {
      const item = t.slice(2).trim().replace(/^["']|["']$/g, "");
      const list = { includes: m.includes, flags: m.flags, features: m.features }[key];
      if (list) list.push(item);
    } else if (key === "negative") {
      const i = t.indexOf(":");
      if (i >= 0) {
        const k = t.slice(0, i).trim(), v = t.slice(i + 1).trim();
        if (k === "phase") phase = v;
        if (k === "type") ty = v;
      }
    }
  }
  if (key === "negative" || phase || ty) m.negative = [phase, ty];
  return m;
}

// The part of $262 the engine's runner offers (src/bin/t262.rs) without its evalScript. The native host has its own.
const HOST_262 = "var $262 = { global: globalThis, detachArrayBuffer: function (b) { if (!b.detached) b.transfer(); } };";
const RANK = { pass: 0, skip: 1, fail: 3 };
const worse = (a, b) => (RANK[b] > RANK[a] ? b : a);

function collect(dir, out) {
  let entries;
  try { entries = readdirSync(dir, { withFileTypes: true }); } catch { return; }
  entries.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
  for (const e of entries) {
    const p = join(dir, e.name);
    if (e.isDirectory()) collect(p, out);
    else if (e.name.endsWith(".js") && !e.name.endsWith("_FIXTURE.js")) out.push(p);
  }
}

// ---- worker side ---------------------------------------------------------------------
async function worker() {
  const { root, files, counter, timeoutMs, native, all } = workerData;
  const te = new TextEncoder(), td = new TextDecoder();
  let memory, w, deadline = Infinity;
  async function boot() {
    memory = new WebAssembly.Memory({ initial: 64, maximum: 4096 });
    w = (await WebAssembly.instantiate(readFileSync(wasmPath), { env: {
      memory, qg_host_call() {}, qg_host_sync() { return 0; }, qg_host_print() {},
      qg_should_interrupt() { return Date.now() > deadline ? 1 : 0; },
      qg_now_us() { return Date.now() * 1000; },
    } })).instance.exports;
  }
  if (!native) await boot();
  const harness = new Map();
  const read = (n) => {
    if (!harness.has(n)) { try { harness.set(n, readFileSync(join(root, "harness", n), "utf8")); } catch { harness.set(n, ""); } }
    return harness.get(n);
  };
  function evalIn(id, source) {
    const bytes = te.encode(source);
    const slot = w.qg_alloc(bytes.length + 1);
    const u = new Uint8Array(memory.buffer);
    u.set(bytes, slot); u[slot + bytes.length] = 0;
    const status = w.qg_eval_c(id, slot, bytes.length, 0, 0);
    const n = w.qg_result_len(id), p = w.qg_result_ptr(id);
    const body = td.decode(new Uint8Array(memory.buffer).subarray(p, p + n));
    w.qg_dealloc(slot, bytes.length + 1);
    return { status, body };
  }
  const named = (body) => {
    const m = /^([A-Za-z0-9_$]*Error)\b(?:: ?([^\n]*))?/.exec(body);
    return { ok: false, name: m ? m[1] : "", message: m ? (m[2] ?? "") : body.split("\n")[0] };
  };
  function evaluateNative(path, harness, source, flags) {
    const input = Buffer.from(harness + source);
    const mode = harness ? "module" : "script";
    const r = spawnSync(native, [path, mode, String(Buffer.byteLength(harness)), ...(flags.includes("CanBlockIsFalse") ? ["no-wait"] : [])], { input, timeout: timeoutMs, maxBuffer: 1 << 28, encoding: "utf8" });
    if (r.error) return { ok: false, name: "", message: r.error.code === "ETIMEDOUT" ? "time limit" : String(r.error.code) };
    if (r.status !== 0) return { ok: false, name: "", message: `the process ended with ${r.signal ?? r.status}` };
    const cut = r.stdout.indexOf("\n"), body = r.stdout.slice(cut + 1);
    const kind = r.stdout.slice(0, cut);
    return kind === "ok" ? { ok: true, out: body } : { ...named(body), early: harness ? undefined : kind === "early" };
  }
  // `readOut`: an async test reports through `print`; its output is read after the jobs ran.
  function evaluate(source, readOut) {
    deadline = Date.now() + timeoutMs;
    const id = w.qg_session_new(64 << 20);
    w.qg_set_step_limit?.(id, 0);
    if (!id) return { ok: false, name: "InternalError", message: "no session" };
    const { status, body } = evalIn(id, source);
    const tail = status === 1 && readOut ? evalIn(id, "__out") : null;
    w.qg_session_free(id);
    if (status === 1) return { ok: true, out: tail ? tail.body : "" };
    return named(body);
  }
  function judge(path, src, meta, strict, hs) {
    const source = (strict ? '"use strict";\n' : "") + (hs ? hs + "\n" : "") + src;
    const isAsync = meta.flags.includes("async");
    const isModule = meta.flags.includes("module");
    const o = isModule ? evaluateNative(path, hs || "\n", src, meta.flags) : native ? evaluateNative(path, "", source, meta.flags) : evaluate(source, isAsync);
    const neg = meta.negative;
    const early = neg && ["parse", "early", "resolution"].includes(neg[0]) && neg[1] === "SyntaxError";
    if (!neg && o.ok && isAsync) {
      if (o.out.includes("Test262:AsyncTestFailure")) return ["fail", o.out.slice(0, 120)];
      return o.out.includes("Test262:AsyncTestComplete") ? ["pass", ""] : ["fail", "the test never reported (no $DONE call)"];
    }
    if (!neg) return o.ok ? ["pass", ""] : ["fail", `threw ${o.name}: ${o.message}`];
    if (o.ok) return ["fail", `expected ${neg[1]} at ${neg[0]}, but it ran to completion`];
    // `o.early`: whether a script failed to compile. Not known for modules and for the wasm module.
    if (early) return o.name === "SyntaxError" && o.early !== false ? ["pass", ""] : ["fail", `expected SyntaxError, got ${o.name}: ${o.message}`];
    return neg[0] === "runtime" && neg[1] === o.name && !o.early ? ["pass", ""] : ["fail", `expected ${neg[1]} at ${neg[0]}, got ${o.name}: ${o.message}`];
  }
  const out = [];
  for (;;) {
    const i = Atomics.add(counter, 0, 1);
    if (i >= files.length) break;
    const path = files[i];
    let res;
    try {
      const src = readFileSync(path, "utf8");
      const meta = parseMeta(src);
      const raw = meta.flags.includes("raw");
      if (meta.flags.includes("module") && !native) res = ["skip", "module code"];
      else if (!native && src.includes("$262.evalScript")) res = ["skip", "host has no evalScript"];
      else {
        const f = !all && meta.features.find((x) => SKIP_FEATURES.has(x));
        if (f) res = ["skip", `feature ${f}`];
        else {
          let hs = "";
          if (!raw) {
            hs = read("assert.js") + "\n" + read("sta.js") + "\n" + (native ? "" : HOST_262 + "\n");
            if (meta.flags.includes("async")) hs += 'var __out = ""; function print(m) { __out += String(m) + "\\n"; }\n' + read("doneprintHandle.js") + "\n";
            else hs += "function print() {}\n";
            for (const inc of meta.includes) hs += read(inc) + "\n";
          }
          const only = meta.flags.includes("onlyStrict");
          const no = meta.flags.includes("noStrict") || raw;
          const variants = only ? [true] : no || meta.flags.includes("module") ? [false] : [false, true];
          let r = null;
          for (const s of variants) {
            const v = judge(path, src, meta, s, hs);
            if (!r || (RANK[v[0]] > RANK[r[0]])) r = v;
          }
          res = r;
        }
      }
    } catch (e) {
      // A wasm trap leaves the instance unusable: report the test and start a new one.
      res = ["fail", `engine trapped: ${String(e.message).slice(0, 80)}`];
      await boot();
    }
    out.push([i, res[0], res[1]]);
  }
  parentPort.postMessage(out);
}

// ---- main side -------------------------------------------------------------------------
async function main() {
  const a = process.argv.slice(2);
  const opt = (name, dflt) => { const i = a.indexOf(name); return i >= 0 ? a[i + 1] : dflt; };
  const root = a.find((x, i) => !x.startsWith("--") && !["--save", "--jobs", "--timeout", "--dir", "--native"].includes(a[i - 1]));
  const source = opt("--native", null);
  if (!root || !(source || existsSync(wasmPath))) { console.error(`usage: t262-qjs.mjs <test262-root> (needs ${wasmPath})`); process.exit(64); }
  const dirs = a.flatMap((x, i) => (x === "--dir" ? [a[i + 1]] : []));
  const jobs = Number(opt("--jobs", Math.max(1, os.availableParallelism?.() ?? 4)));
  const timeoutMs = Number(opt("--timeout", 3000));
  const save = opt("--save", null);
  let native = null;
  if (source) {
    native = join(mkdtempSync(join(os.tmpdir(), "t262-")), "t262-native");
    const parts = ["quickjs", "libregexp", "libunicode", "cutils", "dtoa"].map((f) => join(source, `${f}.c`)).filter((f) => existsSync(f));
    execFileSync("gcc", ["-w", "-O2", "-fwrapv", "-D_GNU_SOURCE", '-DCONFIG_VERSION="t262"', `-I${source}`, join(here, "t262-native.c"), ...parts, "-lm", "-lpthread", "-o", native], { stdio: "inherit" });
  }
  const files = [];
  for (const d of dirs.length ? dirs : ["language", "built-ins"]) collect(join(root, "test", d), files);
  const counter = new Int32Array(new SharedArrayBuffer(4));
  const parts = await Promise.all(Array.from({ length: jobs }, () => new Promise((res, rej) => {
    const wk = new Worker(fileURLToPath(import.meta.url), { workerData: { root, files, counter, timeoutMs, native, all: a.includes("--no-default-skips") } });
    wk.once("message", res); wk.once("error", rej);
  })));
  const results = parts.flat().sort((x, y) => x[0] - y[0]);
  const rel = (p) => relative(join(root, "test"), p).replaceAll("\\", "/");
  const groups = {}, reasons = {}, tot = { pass: 0, fail: 0, skip: 0 };
  for (const [i, st, why] of results) {
    const g = rel(files[i]).split("/").slice(0, 2).join("/");
    (groups[g] ??= { pass: 0, fail: 0, skip: 0 })[st]++;
    tot[st]++;
    if (st === "fail") { const k = why.slice(0, 90); reasons[k] = (reasons[k] ?? 0) + 1; }
  }
  const elig = results.length - tot.skip;
  console.log(`test262 on ${source ?? "QuickJS-NG (fabric-guest.wasm)"}: ${results.length} tests under ${root}`);
  console.log(`\n${"group".padEnd(28)} ${"pass".padStart(7)} ${"fail".padStart(7)} ${"skip".padStart(7)}`);
  for (const g of Object.keys(groups).sort()) console.log(`${g.padEnd(28)} ${String(groups[g].pass).padStart(7)} ${String(groups[g].fail).padStart(7)} ${String(groups[g].skip).padStart(7)}`);
  console.log(`${"TOTAL".padEnd(28)} ${String(tot.pass).padStart(7)} ${String(tot.fail).padStart(7)} ${String(tot.skip).padStart(7)}`);
  console.log(`\neligible (not skipped): ${elig}\npass rate:              ${(100 * tot.pass / elig).toFixed(2)}% of eligible`);
  console.log("\nmost common failures:");
  for (const [r, n] of Object.entries(reasons).sort((x, y) => y[1] - x[1]).slice(0, 12)) console.log(`  ${String(n).padStart(7)}  ${r}`);
  if (save) {
    writeFileSync(save, `# t262-qjs results; ${source ?? "fabric-guest.wasm (QuickJS-NG)"}; dirs ${dirs.length ? dirs.join(",") : "language,built-ins"}\n` +
      results.map(([i, st]) => `${st}\t${rel(files[i])}`).join("\n") + "\n");
  }
}
if (isMainThread) await main(); else await worker();
