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
    fg_host_call() {},
    fg_host_sync() {
      return 0;
    },
    fg_host_print() {},
    fg_should_interrupt() {
      return 0;
    },
    fg_host_now_us() {
      return Date.now() * 1000;
    },
  },
});

const wasm = instance.exports;
if (wasm.qg_libc_probe() !== 1) {
  throw new Error("libc probe failed");
}
if (wasm.qg_alloc_roundtrip() !== 1) {
  throw new Error(`alloc roundtrip failed, heap=${wasm.qg_heap_used()}`);
}
if (wasm.qg_heap_used() !== 0) {
  throw new Error(`heap leaked after roundtrip: ${wasm.qg_heap_used()}`);
}

const tiny = wasm.fg_session_new(4096);
if (tiny !== 0) {
  throw new Error(`4KiB cap still created session ${tiny}`);
}

const id = wasm.fg_session_new(8 * 1024 * 1024);
if (id === 0) {
  throw new Error("session_new failed under an 8MiB cap");
}
const source = "var n = 0; for (var i = 0; i < 1000; i++) n += i; n\0";
const ptr = wasm.fg_alloc(source.length);
const view = new Uint8Array(memory.buffer);
for (let i = 0; i < source.length; i++) view[ptr + i] = source.charCodeAt(i);
const state = wasm.fg_eval(id, ptr, source.length - 1, 0, 0);
wasm.fg_dealloc(ptr, source.length);
if (state !== 1) {
  const len = wasm.fg_result_len(id);
  const text = new TextDecoder().decode(view.subarray(wasm.fg_result_ptr(id), wasm.fg_result_ptr(id) + len));
  throw new Error(`eval state ${state}: ${text}`);
}
const len = wasm.fg_result_len(id);
const text = new TextDecoder().decode(view.subarray(wasm.fg_result_ptr(id), wasm.fg_result_ptr(id) + len));
if (text !== "499500") {
  throw new Error(`eval result ${text}`);
}
const live = wasm.qg_heap_used();
if (live === 0) {
  throw new Error("heap stayed empty while a runtime was alive");
}
wasm.fg_session_free(id);
const after = wasm.qg_heap_used();
if (after !== 0) {
  throw new Error(`heap leaked after session free: ${after} (was ${live})`);
}
console.log("smoke ok");
