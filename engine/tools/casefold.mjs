// Case folding, checked against QuickJS for every character that has a case mapping.
//
// For each such character this builds the set of characters a case-insensitive regular expression
// of it matches, in QuickJS (the oracle) and in the engine, and compares the two sets. It runs for
// `/i` (BMP, upper-case canonicalisation) and `/iu` (simple case folding).
//
// The engine takes its case mappings from the Rust toolchain's Unicode tables, which can be newer
// than the QuickJS data. The characters added in Unicode 17 (listed in NEWER) are therefore
// allowed to differ, and only they. Any other difference fails the run.
//
//   node tools/casefold.mjs
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
const engineRoot = join(dirname(fileURLToPath(import.meta.url)), "..");
const root = dirname(engineRoot);
const oracleModule = await WebAssembly.compile(readFileSync(root + "/fabric-guest.wasm"));
async function oracle(code) {
  const memory = new WebAssembly.Memory({ initial: 64, maximum: 4096 });
  const inst = await WebAssembly.instantiate(oracleModule, { env: { memory, qg_host_call() {}, qg_host_sync() { return 0; }, qg_host_print() {}, qg_should_interrupt() { return 0; }, qg_now_us() { return 0; } } });
  const w = inst.exports; const id = w.qg_session_new(512 * 1024 * 1024);
  const bytes = new TextEncoder().encode(code + "\0"); const slot = w.qg_alloc(bytes.length);
  new Uint8Array(memory.buffer).set(bytes, slot);
  const status = w.qg_eval_c(id, slot, bytes.length - 1, 0, 0);
  const n = w.qg_result_len(id);
  return { ok: status === 1, text: new TextDecoder().decode(new Uint8Array(memory.buffer).subarray(w.qg_result_ptr(id), w.qg_result_ptr(id) + n)) };
}
const probe = await WebAssembly.instantiate(await WebAssembly.compile(readFileSync(engineRoot + "/probe/target/wasm32-unknown-unknown/release/fabric_engine_probe.wasm")), {});
function engine(code) {
  const w = probe.exports; const bytes = new TextEncoder().encode(code); const ptr = w.probe_alloc(bytes.length);
  new Uint8Array(w.memory.buffer).set(bytes, ptr);
  const status = w.probe_run(ptr, bytes.length, 4e9, 512 * 1024 * 1024); w.probe_free(ptr, bytes.length);
  return { ok: status === 0, text: new TextDecoder().decode(new Uint8Array(w.memory.buffer).subarray(w.probe_text_ptr(), w.probe_text_ptr() + w.probe_text_len())) };
}
async function check(flags) {
const prog = `
var pool = []; for (var c = 0; c < (${flags.includes('u') ? 0x20000 : 0x10000}); c++) { if (c >= 0xD800 && c <= 0xDFFF) continue; var s = String.fromCodePoint(c); if (s.toLowerCase() !== s || s.toUpperCase() !== s) pool.push(s); }
var S = pool.join(''); var out = [];
for (var i = 0; i < pool.length; i++) { var c = pool[i]; var re = new RegExp(${flags.includes('u') ? "'\\\\u{' + c.codePointAt(0).toString(16) + '}'" : "'\\\\u' + ('0000' + c.codePointAt(0).toString(16)).slice(-4)"}, '${flags}g'); var m = S.match(re) || [];
  if (m.length !== 1 || m[0] !== c) out.push(c.codePointAt(0).toString(16) + ':' + m.map(function (x) { return x.codePointAt(0).toString(16) }).join(',')); }
out.join(';')`;
const a = await oracle(prog), b = engine(prog);
if (!a.ok || !b.ok) { console.log(a.ok ? "" : a.text.slice(0, 200), b.ok ? "" : b.text.slice(0, 200)); return 1; }
const A = new Map(a.text.split(";").filter(Boolean).map(x => x.split(":"))), B = new Map(b.text.split(";").filter(Boolean).map(x => x.split(":")));
let bad = 0, newer = 0;
for (const k of new Set([...A.keys(), ...B.keys()])) {
  const x = A.get(k), y = B.get(k);
  if (x === y) continue;
  if (x === undefined && NEWER(parseInt(k, 16))) { newer++; continue; }
  bad++;
  if (bad <= 20) console.log(`  U+${k.toUpperCase()}  quickjs=[${x ?? "-"}]  engine=[${y ?? "-"}]`);
}
console.log(`/${flags}: ${A.size} characters with equivalents in QuickJS, ${B.size} in the engine; ${newer} differ only because Unicode 17 added them; ${bad} real differences`);
return bad;
}
// Letters Unicode 17 added case pairs for, which QuickJS 0.18 does not know.
const NEWER = (c) => [0x277, 0x27c, 0xa7dd, 0xa7e2, 0xab4b, 0xab4c, 0xab6c, 0xab6d].includes(c) || (c >= 0x1df00 && c <= 0x1dfff);
const bad = (await check("i")) + (await check("iu"));
process.exit(bad === 0 ? 0 : 1);
