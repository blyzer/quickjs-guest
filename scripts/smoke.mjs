#!/usr/bin/env node
// Instantiate the module and check the Rust heap, then one JavaScript eval.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const bytes = readFileSync(join(root, "fabric-guest.wasm"));
const memory = new WebAssembly.Memory({ initial: 64, maximum: 256 });
const { instance } = await WebAssembly.instantiate(bytes, {
  env: {
    memory,
    qg_host_call() {},
    qg_host_sync(_session, opPtr, opLen, _argPtr, _argLen, outPtr, outCap) {
      const view = new Uint8Array(memory.buffer);
      const op = new TextDecoder().decode(view.subarray(opPtr, opPtr + opLen));
      const reply = new TextEncoder().encode(`ok:${op}`);
      if (reply.length > outCap) return -reply.length;
      view.set(reply, outPtr);
      return reply.length;
    },
    qg_host_print() {},
    qg_should_interrupt() {
      return 0;
    },
    qg_now_us() {
      return Date.now() * 1000;
    },
  },
});

const wasm = instance.exports;
if (wasm.qg_libc_probe() !== 1) {
  throw new Error("libc probe failed");
}
if (wasm.qg_unicode_probe() !== 1) {
  throw new Error("unicode probe failed");
}
if (wasm.qg_re_probe() !== 1) {
  throw new Error("regexp probe failed");
}
if (wasm.qg_alloc_roundtrip() !== 1) {
  throw new Error(`alloc roundtrip failed, heap=${wasm.qg_heap_used()}`);
}
if (wasm.qg_heap_used() !== 0) {
  throw new Error(`heap leaked after roundtrip: ${wasm.qg_heap_used()}`);
}

const tiny = wasm.qg_session_new(4096);
if (tiny !== 0) {
  throw new Error(`4KiB cap still created session ${tiny}`);
}

const id = wasm.qg_session_new(8 * 1024 * 1024);
if (id === 0) {
  throw new Error("session_new failed under an 8MiB cap");
}
const exprBefore = wasm.qg_expr_evals();
const sweptBefore = wasm.qg_expr_swept();
function run(code) {
  const text = `${code}\0`;
  const slot = wasm.qg_alloc(text.length);
  const bytes = new Uint8Array(memory.buffer);
  for (let i = 0; i < text.length; i++) bytes[slot + i] = text.charCodeAt(i);
  const status = wasm.qg_eval(id, slot, text.length - 1, 0, 0);
  wasm.qg_dealloc(slot, text.length);
  const size = wasm.qg_result_len(id);
  const body = new TextDecoder().decode(new Uint8Array(memory.buffer).subarray(wasm.qg_result_ptr(id), wasm.qg_result_ptr(id) + size));
  if (status !== 1) throw new Error(`${code} -> ${status} ${body}`);
  return body;
}
if (run("1+2*3") !== "7" || run('"ab"+"c"') !== '"abc"' || run('"a\\nb"') !== '"a\\nb"') {
  throw new Error("rust expression path mismatch");
}
if (wasm.qg_expr_evals() !== exprBefore + 3) {
  throw new Error(`expr evals ${wasm.qg_expr_evals()}`);
}
if (wasm.qg_expr_swept() <= sweptBefore) {
  throw new Error("string expression did not sweep");
}
if (run('/a.c/.test("abc")') !== "true" || run('/^a+/.test("ba")') !== "false") {
  throw new Error("regexp literal mismatch");
}
if (run("if (1<2) 3; else 4") !== "3") {
  throw new Error("if mismatch");
}
if (run("var n = 0; while (n < 3) n = n + 1; n") !== "3") {
  throw new Error("while mismatch");
}
const beforeLoop = wasm.qg_expr_evals();
const source = "var n = 0; for (var i = 0; i < 1000; i++) n += i; n\0";
const ptr = wasm.qg_alloc(source.length);
const view = new Uint8Array(memory.buffer);
for (let i = 0; i < source.length; i++) view[ptr + i] = source.charCodeAt(i);
const state = wasm.qg_eval(id, ptr, source.length - 1, 0, 0);
wasm.qg_dealloc(ptr, source.length);
if (state !== 1) {
  const len = wasm.qg_result_len(id);
  const text = new TextDecoder().decode(view.subarray(wasm.qg_result_ptr(id), wasm.qg_result_ptr(id) + len));
  throw new Error(`eval state ${state}: ${text}`);
}
const len = wasm.qg_result_len(id);
const text = new TextDecoder().decode(view.subarray(wasm.qg_result_ptr(id), wasm.qg_result_ptr(id) + len));
if (text !== "499500") {
  throw new Error(`eval result ${text}`);
}
if (wasm.qg_expr_evals() !== beforeLoop + 1) {
  throw new Error("loop stayed on the C engine");
}
const afterLoop = wasm.qg_expr_evals();
const live = wasm.qg_heap_used();
if (live === 0) {
  throw new Error("heap stayed empty while a runtime was alive");
}
const sync = "hostSync('ping', 'x')\0";
const syncPtr = wasm.qg_alloc(sync.length);
for (let i = 0; i < sync.length; i++) view[syncPtr + i] = sync.charCodeAt(i);
const syncState = wasm.qg_eval(id, syncPtr, sync.length - 1, 0, 0);
wasm.qg_dealloc(syncPtr, sync.length);
const syncLen = wasm.qg_result_len(id);
const syncText = new TextDecoder().decode(new Uint8Array(memory.buffer).subarray(wasm.qg_result_ptr(id), wasm.qg_result_ptr(id) + syncLen));
if (syncState !== 1 || syncText !== '"ok:ping"') {
  throw new Error(`hostSync ${syncState} ${syncText}`);
}
if (wasm.qg_expr_evals() !== afterLoop) {
  throw new Error("hostSync was taken by the Rust core");
}
wasm.qg_session_free(id);
const after = wasm.qg_heap_used();
if (after !== 0) {
  throw new Error(`heap leaked after session free: ${after} (was ${live})`);
}
console.log("smoke ok");
