// usage: node mainbench.mjs <wasm> <reps> <dir>...  -> JSON lines {prog,engine,result,ms}
import { readFileSync, readdirSync } from "node:fs";
const [wasmPath, reps, ...dirs] = process.argv.slice(2);
const bytes = readFileSync(wasmPath);
const memory = new WebAssembly.Memory({ initial: 64, maximum: 4096 });
let intr = 0;
const { instance } = await WebAssembly.instantiate(bytes, { env: { memory,
  qg_host_call() {}, qg_host_sync(_s,_a,_b,_c,_d,_e,cap){return cap===0?0:0}, qg_host_print() {},
  qg_should_interrupt() { return 0 }, qg_now_us() { return 0 } } });
const w = instance.exports;
// These scripts measure the Rust VM the module used to have. A module built without it would
// silently measure QuickJS instead.
if (w.qg_set_step_limit && !w.qg_set_rust_front) throw new Error("this module has no Rust VM; build the commit named in docs/reg-spike.md");
function run(src) {
  const id = w.qg_session_new(64 * 1024 * 1024); w.qg_set_rust_front?.(id, 1);
  w.qg_set_step_limit?.(id, 0);
  const text = `${src}\0`; const slot = w.qg_alloc(text.length);
  const u = new Uint8Array(memory.buffer);
  for (let i = 0; i < text.length; i++) u[slot + i] = text.charCodeAt(i);
  const t = process.hrtime.bigint();
  const st = w.qg_eval(id, slot, text.length - 1, 0, 0);
  const ms = Number(process.hrtime.bigint() - t) / 1e6;
  w.qg_dealloc(slot, text.length);
  const n = w.qg_result_len(id), p = w.qg_result_ptr(id);
  const body = new TextDecoder().decode(new Uint8Array(memory.buffer).subarray(p, p + n));
  const eng = w.qg_last_engine(id); w.qg_session_free(id);
  return { st, body, eng, ms };
}
for (const d of dirs) for (const f of readdirSync(d).filter(f => f.endsWith(".js")).sort()) {
  const src = readFileSync(`${d}/${f}`, "utf8"); let best = Infinity, r;
  for (let i = 0; i < +reps; i++) { r = run(src); best = Math.min(best, r.ms); }
  console.log(JSON.stringify({ prog: `${d.split("/").pop()}/${f}`, st: r.st, eng: r.eng, result: r.body.slice(0, 40), ms: +best.toFixed(2) }));
}
