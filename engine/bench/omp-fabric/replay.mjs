// Replays what omp-fabric's own tests send to its sandbox, on three engines, all wasm32 in one process.
// Run it under Bun, which is what omp-fabric runs on, and under Node to compare.
// Usage: bun (or node) replay.mjs <records> <omp-fabric copy> <fabric-guest.wasm> <fabric_engine_probe.wasm> [reps]
// See record.mjs for the records. The host is a JavaScript stand-in inside each engine, so the cost
// of real host calls is left out.
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { pathToFileURL } from "node:url";
const [recPath, ompDir, modulePath, probePath, reps = "7"] = process.argv.slice(2);
const req = createRequire(ompDir + "/package.json");
const imp = async (name) => import(pathToFileURL(req.resolve(name)).href.replace(/\.js$/, ".mjs")).catch(() => import(pathToFileURL(req.resolve(name)).href));
const { newQuickJSWASMModuleFromVariant } = await imp("quickjs-emscripten-core");
const variant = (await imp("@jitl/quickjs-singlefile-mjs-release-sync")).default;
const records = readFileSync(recPath, "utf8").trim().split("\n").map(JSON.parse);

// The host, written in JavaScript so that every engine is given exactly the same thing.
function steps(r) {
  const calls = r.calls.map((c) => [c.ref, c.ok ?? null, c.error ?? null, c.exit ?? null]);
  const sync = Object.fromEntries(r.sync.map((s) => [s.key, s.reply ?? r.web]));
  const prelude = `var __C=${JSON.stringify(calls)}, __S=${JSON.stringify(sync)};
globalThis.__fabricHostCall = function (ref, args) {
  if (ref === "fabric.$timer") return Promise.resolve();
  for (var i = 0; i < __C.length; i++) { var c = __C[i]; if (c !== null && c[0] === ref) { __C[i] = null;
    if (c[2] !== null) { var e = new Error(c[2]); if (c[3] !== null) e.__fabricBashExit = c[3]; return Promise.reject(e); }
    return Promise.resolve(c[1] === null ? undefined : JSON.parse(c[1])); } }
  return Promise.reject(new Error("no recorded reply for " + ref));
};
globalThis.__fabricSync = function (op, a) { var k = op + "\\u0000" + a; return Object.prototype.hasOwnProperty.call(__S, k) ? __S[k] : ""; };
globalThis.print = function () {};
globalThis.payloads = ${JSON.stringify(r.payloads)};
globalThis.__fabricProxyNames = ${JSON.stringify(r.proxyNames)};
globalThis.__fabricTokenBudget = ${r.tokenBudget === null ? "Infinity" : r.tokenBudget};
globalThis.__fabricExecutionGate = new Promise(function () {});
0`;
  const user = `${r.code}\n;var __out = "pending"; Promise.race([__ompFabricMain(), globalThis.__fabricExecutionGate]).then(function (v) { __out = JSON.stringify({ v: v }); }, function (e) { __out = JSON.stringify({ e: String(e && e.message || e) }); }); 0`;
  return [prelude, r.setup, user, "__out"];
}

// 1. quickjs-emscripten, what omp-fabric uses.
const qe = await newQuickJSWASMModuleFromVariant(variant);
function emscripten(list) {
  const context = qe.newContext();
  context.runtime.setMemoryLimit(256 * 1024 * 1024);
  context.runtime.setMaxStackSize(256 * 1024);
  context.runtime.setInterruptHandler(() => false);
  let last;
  for (const code of list) {
    const got = context.evalCode(code);
    if (got.error) { last = "ERR " + JSON.stringify(context.dump(got.error)); got.error.dispose(); break; }
    last = context.dump(got.value); got.value.dispose();
    context.runtime.executePendingJobs();
  }
  context.dispose();
  return last;
}

// 2. The quickjs-guest module (QuickJS-NG).
const memory = new WebAssembly.Memory({ initial: 64, maximum: 16384 });
const { instance } = await WebAssembly.instantiate(readFileSync(modulePath), { env: { memory, qg_host_call() {}, qg_host_sync: () => 0, qg_host_print() {}, qg_should_interrupt: () => 0, qg_now_us: () => Date.now() * 1000 } });
const w = instance.exports;
const enc = new TextEncoder(), dec = new TextDecoder();
function guest(list) {
  const id = w.qg_session_new(256 * 1024 * 1024);
  w.qg_set_step_limit(id, 0);
  let last;
  for (const code of list) {
    const bytes = enc.encode(code + "\0"), ptr = w.qg_alloc(bytes.length);
    new Uint8Array(memory.buffer).set(bytes, ptr);
    const status = w.qg_eval(id, ptr, bytes.length - 1, 0, 0);
    w.qg_dealloc(ptr, bytes.length);
    last = dec.decode(new Uint8Array(memory.buffer).slice(w.qg_result_ptr(id), w.qg_result_ptr(id) + w.qg_result_len(id)));
    if (status !== 1) { last = `ERR ${status} ${last}`; break; }
  }
  w.qg_session_free(id);
  return last.startsWith("ERR") ? last : JSON.parse(last || "null");
}

// 3. The Rust engine.
const { instance: p } = await WebAssembly.instantiate(readFileSync(probePath), {});
const e = p.exports;
function engine(list) {
  const bytes = enc.encode(list.join("\n//@@\n")), ptr = e.probe_alloc(bytes.length);
  new Uint8Array(e.memory.buffer).set(bytes, ptr);
  const status = e.probe_run(ptr, bytes.length, 1e15, 256 * 1024 * 1024);
  e.probe_free(ptr, bytes.length);
  const text = dec.decode(new Uint8Array(e.memory.buffer).slice(e.probe_text_ptr(), e.probe_text_ptr() + e.probe_text_len()));
  return status === 0 ? text : `ERR ${status} ${text}`;
}
const unquote = (v) => { if (typeof v === "string" && v.startsWith('"')) { try { return JSON.parse(v); } catch {} } return v; };

const engines = { emscripten, guest, engine };
const gm = (x) => Math.exp(x.reduce((s, v) => s + Math.log(v), 0) / x.length);
const time = (f, list) => { let best = Infinity, out; for (let i = 0; i <= Number(reps); i++) { const t = performance.now(); out = f(list); const ms = performance.now() - t; if (i) best = Math.min(best, ms); } return [best, unquote(out)]; };
const rows = [], bad = [];
const answered = (v) => typeof v === "string" && (v.startsWith('{"v"') || v.startsWith('{"e"') || v === "{}");
records.forEach((r, i) => {
  const list = steps(r);
  // Everything up to the program itself, timed beside the whole call for the same record.
  const before = [...list.slice(0, 2), "0"];
  const got = {}, pre = {};
  for (const [name, f] of Object.entries(engines)) {
    got[name] = time(f, list);
    const [ms, out] = time(f, before);
    if (String(out) !== "0") throw new Error(`setup failed on ${name}, record ${i}: ${out}`);
    pre[name] = ms;
  }
  let value; try { value = JSON.stringify(JSON.parse(got.emscripten[1]).v) ?? null; } catch {}
  const same = answered(got.emscripten[1]) && got.emscripten[1] === got.guest[1] && got.emscripten[1] === got.engine[1];
  if (!same || value !== r.value) bad.push({ i, same, matchesRecording: value === r.value, out: Object.fromEntries(Object.entries(got).map(([k, v]) => [k, String(v[1]).slice(0, 160)])), recorded: String(r.value).slice(0, 160) });
  rows.push({ i, same, lines: r.code.split("\n").filter((l) => l.trim() && !/^("use strict";|async function __ompFabricMain\(\) \{|\}|\/\/# sourceMappingURL)/.test(l)).length, ...Object.fromEntries(Object.entries(got).map(([k, v]) => [k, v[0]])), pre });
});
const bare = Object.fromEntries(Object.entries(engines).map(([n, f]) => [n, time(f, ["0"])[0]]));
const ok = rows.filter((r) => r.same);
const middle = (list) => [...list].sort((a, b) => a - b)[list.length >> 1];
const med = (k) => middle(ok.map((r) => r[k]));
const by = (f) => ["emscripten", "guest", "engine"].map((k) => `${k} ${f(k)}`).join("  ");
console.log(`programs ${rows.length}, same answer on all three ${ok.length}, differing ${bad.length}`);
console.log(`median program lines ${middle(rows.map((r) => r.lines))}`);
console.log(`median ms per call:  ${by((k) => med(k).toFixed(2))}`);
console.log(`median ms of it before the program (context, stand-in host, setup): ${by((k) => middle(ok.map((r) => r.pre[k])).toFixed(2))}`);
console.log(`median share of a call before the program: ${by((k) => (100 * middle(ok.map((r) => r.pre[k] / r[k]))).toFixed(0) + "%")}`);
console.log(`empty context ms:    ${by((k) => bare[k].toFixed(2))}`);
console.log(`geomean over emscripten: guest ${gm(ok.map((r) => r.guest / r.emscripten)).toFixed(2)}x  engine ${gm(ok.map((r) => r.engine / r.emscripten)).toFixed(2)}x;  engine over guest ${gm(ok.map((r) => r.engine / r.guest)).toFixed(2)}x`);
console.log(JSON.stringify(bad.slice(0, 8), null, 1));
