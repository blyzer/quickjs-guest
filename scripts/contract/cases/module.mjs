import { add } from "../define.mjs";

add("module/imports", "what a host must provide: six names under env, no other import", (t) =>
  t.line("list", "-", "-", WebAssembly.Module.imports(t.module).map((i) => `${i.module}.${i.name}:${i.kind}`).sort().join(" "), ""));
add("module/exports", "the qg_* names; every one is a function", (t) =>
  t.line("list", "-", "-", WebAssembly.Module.exports(t.module).filter((e) => e.name.startsWith("qg_")).map((e) => `${e.name}:${e.kind}`).sort().join(" "), ""));
add("module/arity", "number of parameters of each export", (t) => {
  const g = t.guest({ session: false });
  t.line("list", "-", "-", Object.keys(g.wasm).filter((k) => k.startsWith("qg_")).sort().map((k) => `${k}/${g.wasm[k].length}`).join(" "), "");
});
add("module/probes", "libc_probe and alloc_roundtrip give 1, heap_used 0 with no session", (t) => {
  const g = t.guest({ session: false });
  t.line("libc_probe", g.wasm.qg_libc_probe(), "-", "", g.take());
  t.line("alloc_roundtrip", g.wasm.qg_alloc_roundtrip(), "-", "", g.take());
  t.line("heap_used", g.wasm.qg_heap_used(), "-", "", g.take());
});
add("module/alloc", "qg_alloc(0) is a pointer, qg_dealloc(0) is allowed, blocks do not count in heap_used", (t) => {
  const g = t.guest({ session: false });
  const p = g.wasm.qg_alloc(0);
  g.wasm.qg_dealloc(p, 0);
  g.wasm.qg_dealloc(0, 10);
  const q = g.wasm.qg_alloc(100000);
  t.line("alloc", `${p !== 0} ${q !== 0}`, "-", `heap_used ${g.wasm.qg_heap_used()}`, "");
});
add("module/alloc too much", "a block that does not fit gives 0", (t) => {
  const g = t.guest({ session: false });
  for (const size of [1 << 30, 0x7fffffff]) t.line(`alloc ${size}`, g.wasm.qg_alloc(size), "-", "", "");
});
