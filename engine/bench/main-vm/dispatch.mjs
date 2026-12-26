import { readFileSync, readdirSync } from "node:fs";
const [wp, ...dirs] = process.argv.slice(2);
const memory = new WebAssembly.Memory({ initial: 64, maximum: 4096 });
const w = (await WebAssembly.instantiate(readFileSync(wp), { env: { memory, qg_host_call(){}, qg_host_sync(){return 0}, qg_host_print(){}, qg_should_interrupt(){return 0}, qg_now_us(){return 0} } })).instance.exports;
for (const d of dirs) for (const f of readdirSync(d).filter(f=>f.endsWith(".js")).sort()) {
  const src = readFileSync(`${d}/${f}`, "utf8"); const id = w.qg_session_new(64<<20); w.qg_set_rust_front?.(id, 1);
  w.qg_set_step_limit?.(id, 0);
  const t = `${src}\0`, s = w.qg_alloc(t.length), u = new Uint8Array(memory.buffer);
  for (let i = 0; i < t.length; i++) u[s+i] = t.charCodeAt(i);
  const a = w.qg_dbg_dispatched(); w.qg_eval(id, s, t.length-1, 0, 0);
  console.log(JSON.stringify({prog:`${d.split("/").pop()}/${f}`, eng:w.qg_last_engine(id), disp:w.qg_dbg_dispatched()-a}));
  w.qg_dealloc(s,t.length); w.qg_session_free(id);
}
