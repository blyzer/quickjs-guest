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
    qg_host_call() {
      hostCalls += 1;
    },
    qg_host_sync(_session, opPtr, opLen, _argPtr, _argLen, outPtr, outCap) {
      const view = new Uint8Array(memory.buffer);
      const op = new TextDecoder().decode(view.subarray(opPtr, opPtr + opLen));
      const reply = new TextEncoder().encode(`ok:${op}`);
      if (outCap === 0) return reply.length;
      syncEffects += 1;
      view.set(reply.subarray(0, Math.min(reply.length, outCap)), outPtr);
      return reply.length;
    },
    qg_host_print() {
      printEffects += 1;
    },
    qg_should_interrupt() {
      interruptChecks += 1;
      return interruptChecks > interruptAfter || interruptChecks === interruptOnce ? 1 : 0;
    },
    qg_now_us() {
      return Date.now() * 1000;
    },
  },
});

let syncEffects = 0;
let hostCalls = 0;
let printEffects = 0;
let interruptChecks = 0;
let interruptAfter = 1e15;
let interruptOnce = 0;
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
// Everything below runs with the Rust front end asked for.
if (wasm.qg_set_rust_front(id, 1) !== 0) {
  throw new Error("could not ask for the Rust front end");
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
function finish(code, fn) {
  const text = `${code}\0`;
  const slot = wasm.qg_alloc(text.length);
  const bytes = new Uint8Array(memory.buffer);
  for (let i = 0; i < text.length; i++) bytes[slot + i] = text.charCodeAt(i);
  const status = fn(id, slot, text.length - 1, 0, 0);
  wasm.qg_dealloc(slot, text.length);
  const size = wasm.qg_result_len(id);
  const body = new TextDecoder().decode(new Uint8Array(memory.buffer).subarray(wasm.qg_result_ptr(id), wasm.qg_result_ptr(id) + size));
  return { status, body };
}
function runC(code) {
  const done = finish(code, wasm.qg_eval_c);
  if (done.status !== 1) throw new Error(`c ${code} -> ${done.status} ${done.body}`);
  return done.body;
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
if (wasm.qg_expr_evals() !== afterLoop + 1 || wasm.qg_last_engine(id) !== 1) {
  throw new Error("hostSync did not run on the Rust core");
}
if (syncEffects !== 1) {
  throw new Error(`host sync ran ${syncEffects} times`);
}
for (const code of ["1+2*3", "1<2", '"ab"+"c"', "if (0) 1; else 2", "1===1", '1==="1"']) {
  const rust = run(code);
  const c = runC(code);
  if (rust !== c) throw new Error(`diff ${code}: ${rust} vs ${c}`);
}
if (run("1==1") !== "true" || wasm.qg_last_engine(id) !== 1 || run('1=="1"') !== "true" || run("null==undefined") !== "true" || run("false==0") !== "true" || run("1!=1") !== "false" || run("1==2") !== "false") {
  throw new Error("loose equality");
}
if (run("1===2") !== "false" || wasm.qg_last_engine(id) !== 1) {
  throw new Error("strict equality left the Rust machine");
}
const declared = finish("var persisted = 40", wasm.qg_eval);
if (declared.status !== 1 || run("persisted + 2") !== "42" || wasm.qg_last_engine(id) !== 1) {
  throw new Error(`var binding did not persist: ${declared.status} ${run("persisted + 2")}`);
}
const hostName = "hostNum\0";
const hostPtr = wasm.qg_alloc(hostName.length);
const hostBytes = new Uint8Array(memory.buffer);
for (let i = 0; i < hostName.length; i++) hostBytes[hostPtr + i] = hostName.charCodeAt(i);
if (wasm.qg_set_f64(id, hostPtr, hostName.length - 1, 10) !== 0 || run("hostNum + 1") !== "11") {
  throw new Error("qg_set_f64 was not visible");
}
wasm.qg_dealloc(hostPtr, hostName.length);
const missing = finish("noSuch", wasm.qg_eval);
if (missing.status === 1 || !missing.body.includes("ReferenceError") || wasm.qg_last_engine(id) !== 1) {
  throw new Error(`undeclared: ${missing.status} ${missing.body} engine ${wasm.qg_last_engine(id)}`);
}
const frozen = finish("const c = 1; c = 2", wasm.qg_eval);
if (frozen.status === 1 || !frozen.body.includes("TypeError") || wasm.qg_last_engine(id) !== 1) {
  throw new Error(`const: ${frozen.body}`);
}
const hidden = finish("{ let hidden = 1; } hidden", wasm.qg_eval);
if (hidden.status === 1 || !hidden.body.includes("ReferenceError") || wasm.qg_last_engine(id) !== 1) {
  throw new Error(`let scope: ${hidden.body}`);
}
const stuck = finish("1--2", wasm.qg_eval);
const stuckEngine = wasm.qg_last_engine(id);
const stuckC = finish("1--2", wasm.qg_eval_c);
if (stuck.status === 1 || stuckEngine !== 1 || !stuck.body.includes("SyntaxError") || stuckC.status === 1 || !stuckC.body.includes("SyntaxError")) {
  throw new Error(`1--2 ${stuck.status} ${stuck.body} engine ${stuckEngine} c ${stuckC.status} ${stuckC.body}`);
}
const raw = finish('"a\nb"', wasm.qg_eval);
const rawEngine = wasm.qg_last_engine(id);
const rawC = finish('"a\nb"', wasm.qg_eval_c);
if (raw.status === 1 || rawEngine !== 1 || !raw.body.includes("SyntaxError") || rawC.status === 1 || !rawC.body.includes("SyntaxError")) {
  throw new Error(`raw newline ${raw.status} ${raw.body} engine ${rawEngine} c ${rawC.status} ${rawC.body}`);
}
if (run("1/0") !== "null" || wasm.qg_last_engine(id) !== 1) {
  throw new Error("non-finite number was not JSON null");
}
const grown = run('var s = ""; var i = 0; while (i < 20) { s = s + "a"; i = i + 1; } s');
if (grown !== `"${"a".repeat(20)}"` || wasm.qg_last_engine(id) !== 1) {
  throw new Error(`gc string ${grown}`);
}
interruptChecks = 0;
interruptAfter = 40;
const stopped = finish("while (true) 1", wasm.qg_eval);
interruptAfter = 1e15;
if (stopped.status === 1 || wasm.qg_last_engine(id) !== 1) {
  throw new Error(`interrupt: ${stopped.status} ${stopped.body} engine ${wasm.qg_last_engine(id)}`);
}
if (run("persisted == 40") !== "true" || wasm.qg_last_engine(id) !== 1 || runC("persisted == 40") !== "true") {
  throw new Error("Rust var was invisible to QuickJS");
}
runC("globalThis.other = 7");
if (run("other") !== "7" || wasm.qg_last_engine(id) !== 1) {
  throw new Error("QuickJS global was invisible to Rust");
}
if (run("false && missing") !== "false" || runC("false && missing") !== "false") {
  throw new Error("short-circuit lookup");
}
if (run("var a = 3; var a; a") !== "3" || runC("var a = 3; var a; a") !== "3") {
  throw new Error("var redeclaration");
}
const loopConst = "var i = 0; while (i < 2) { const x = i; i++; } i";
if (run(loopConst) !== "2" || runC(loopConst) !== "2") {
  throw new Error("const in loop");
}
const shadow = finish("var z = 1; { z; let z = 2; }", wasm.qg_eval);
const shadowC = finish("var z = 1; { z; let z = 2; }", wasm.qg_eval_c);
if (shadow.status === 1 || !shadow.body.includes("ReferenceError") || shadowC.status === 1) {
  throw new Error(`tdz rust ${shadow.body} c ${shadowC.body}`);
}
if (run('"10" < "2"') !== "true" || runC('"10" < "2"') !== "true") {
  throw new Error("string relation");
}
if (run('"" - 0') !== "0" || runC('"" - 0') !== "0") {
  throw new Error("empty string ToNumber");
}
if (run("var j = 0; while (j < 300000) j++; j") !== "300000") {
  throw new Error("instruction budget");
}
if (run("function add(a, b) { return a + b; } add(2, 3)") !== "5" || runC("function add(a, b) { return a + b; } add(2, 3)") !== "5") {
  throw new Error("function call");
}
if (run("var x = 10; function f() { return x + 1; } f()") !== "11" || runC("var x = 10; function f() { return x + 1; } f()") !== "11") {
  throw new Error("function read var");
}
if (run("let closed = 1; function readClosed() { return closed; } readClosed()") !== "1" || wasm.qg_last_engine(id) !== 1) {
  throw new Error("closure over let");
}
if (run("let bumped = 1; function bumpClosed() { bumped = bumped + 1; return bumped; } bumpClosed(); bumpClosed()") !== "3" || wasm.qg_last_engine(id) !== 1) {
  throw new Error("mutable closure");
}
if (run("var bag = {a: 1, b: 2}; bag.a + bag.b") !== "3" || wasm.qg_last_engine(id) !== 1) {
  throw new Error("object literal");
}
const methodLit = finish("({ f() { return 1 } })", wasm.qg_eval);
if (wasm.qg_last_engine(id) !== 1 || methodLit.status !== 1 || methodLit.body !== "{}") {
  throw new Error(`method literal ${methodLit.status} ${methodLit.body} engine ${wasm.qg_last_engine(id)}`);
}
const beforeMix = syncEffects;
const mixed = finish("hostSync('ping', 'x'); /a/.test(1)", wasm.qg_eval);
if (mixed.status === 1 || syncEffects !== beforeMix + 1 || !mixed.body.includes("host effect")) {
  throw new Error(`host effect restarted: status ${mixed.status} effects ${syncEffects - beforeMix} ${mixed.body}`);
}
const notFn = finish("(0)()", wasm.qg_eval);
if (notFn.status === 1 || wasm.qg_last_engine(id) !== 1 || !notFn.body.includes("TypeError")) {
  throw new Error(`call on a number ${notFn.status} ${notFn.body} engine ${wasm.qg_last_engine(id)}`);
}
const beforeDot = syncEffects;
const dotted = finish("hostSync('ping', 'z'); noSuchMember.b", wasm.qg_eval);
if (dotted.status === 1 || syncEffects !== beforeDot + 1 || wasm.qg_last_engine(id) !== 1 || !dotted.body.includes("ReferenceError")) {
  throw new Error(`member after hostSync ${dotted.status} ${dotted.body} effects ${syncEffects - beforeDot} engine ${wasm.qg_last_engine(id)}`);
}
const beforeShadow = syncEffects;
if (run("function hostSync(a, b) { return a + b; } hostSync(1, 2)") !== "3" || syncEffects !== beforeShadow) {
  throw new Error("hostSync shadow called the host");
}
const beforePrint = printEffects;
if (run("function print(x) { return x + 1; } print(4)") !== "5" || printEffects !== beforePrint) {
  throw new Error("print shadow called the host");
}
if (run("function g() { return 7; } function f() { return g() + 1; } f()") !== "8" || runC("function g() { return 7; } function f() { return g() + 1; } f()") !== "8") {
  throw new Error("function dispatch");
}
if (run("function down(n) { if (n < 1) return 0; return down(n - 1) + 1; } down(20)") !== "20") {
  throw new Error("recursive call");
}
const defined = finish("function add(a, b) { return a + b; }", wasm.qg_eval);
if (defined.status !== 1 || run("add(20, 22)") !== "42" || runC("add(2, 3)") !== "5") {
  throw new Error(`function identity ${defined.status} ${run("add(20, 22)")}`);
}
const asi = "function asi() { return\n1 } asi()";
if (run(asi) !== runC(asi)) {
  throw new Error(`return ASI ${run(asi)} vs ${runC(asi)}`);
}
if (run('function tag() { return "kept"; } var i = 0; while (i < 40) { tag(); i = i + 1; } tag()') !== '"kept"') {
  throw new Error("function const pool was collected");
}
if (run('function join(a) { return a + "x"; } var keep = "stay"; var i = 0; while (i < 40) { join("y"); i = i + 1; } keep') !== '"stay"') {
  throw new Error("caller binding was collected");
}
if (run("function step(n) { return n + 1; } var j = 0; while (j < 300000) j = step(j); j") !== "300000") {
  throw new Error("shared instruction budget");
}
if (run('"a" + "b" + "c"') !== '"abc"' || runC('"a" + "b" + "c"') !== '"abc"') {
  throw new Error("script constants were collected");
}
const saved = finish('var saved = "a" + "b"; saved', wasm.qg_eval);
if (saved.status !== 1 || saved.body !== '"ab"' || run("saved") !== '"ab"') {
  throw new Error(`saved string ${saved.status} ${saved.body} then ${run("saved")}`);
}
const joinDef = finish("function join2(a, b) { return a + b; }", wasm.qg_eval);
const joined = finish('globalThis.join2("abc", "def")', wasm.qg_eval_c);
if (joinDef.status !== 1 || joined.status !== 1 || joined.body !== '"abcdef"') {
  throw new Error(`joined arguments ${joined.status} ${joined.body}`);
}
const callDef = finish("function f() { return 1; } function g() { return f(); }", wasm.qg_eval);
const fromJs = finish("globalThis.g()", wasm.qg_eval_c);
if (callDef.status !== 1 || run("g()") !== "1" || fromJs.status !== 1 || fromJs.body !== "1") {
  throw new Error(`session call ${fromJs.status} ${fromJs.body}`);
}
const readDef = finish("var n = 3; function readN() { return n; }", wasm.qg_eval);
const readJs = finish("n = 8; globalThis.readN()", wasm.qg_eval_c);
if (readDef.status !== 1 || readJs.status !== 1 || readJs.body !== "8" || run("readN()") !== "8") {
  throw new Error(`reassignment ${readJs.status} ${readJs.body} then ${run("readN()")}`);
}
const seen = finish("globalThis.n", wasm.qg_eval_c);
if (seen.status !== 1 || seen.body !== "8") {
  throw new Error(`published stale n ${seen.status} ${seen.body}`);
}
const kept = finish('function label() { return "hello"; } saved', wasm.qg_eval);
if (kept.status !== 1 || kept.body !== '"ab"' || run("saved") !== '"ab"') {
  throw new Error(`compile collected saved ${kept.status} ${kept.body}`);
}
const aliasDef = finish("function one() { return 1; } var alias = one", wasm.qg_eval);
const same = finish("globalThis.alias === globalThis.one", wasm.qg_eval_c);
const keys = finish("Object.keys(globalThis.one).length", wasm.qg_eval_c);
if (aliasDef.status !== 1 || same.status !== 1 || same.body !== "true" || keys.body !== "0") {
  throw new Error(`function alias ${same.status} ${same.body} keys ${keys.body}`);
}
const idDef = finish("function idFn(x) { return x; }", wasm.qg_eval);
const idCall = finish("globalThis.idFn([1])", wasm.qg_eval_c);
if (idDef.status !== 1 || idCall.status !== 1 || idCall.body !== "[1]") {
  throw new Error(`opaque argument ${idCall.status} ${idCall.body}`);
}
const changed = finish("globalThis.n = { x: 1 }", wasm.qg_eval_c);
const readObj = finish("readN()", wasm.qg_eval);
const readCb = finish("globalThis.readN()", wasm.qg_eval_c);
if (changed.status !== 1 || readObj.status !== 1 || readObj.body !== '{"x":1}' || readCb.body !== '{"x":1}') {
  throw new Error(`stale n ${readObj.status} ${readObj.body} cb ${readCb.body}`);
}
const watched = finish("var watch = 1", wasm.qg_eval);
const getter = finish("globalThis.hits = 0; Object.defineProperty(globalThis, 'watch', { get() { hits++; return 1 }, configurable: true }); 0", wasm.qg_eval_c);
const plus = finish("1+1", wasm.qg_eval);
const hits = finish("globalThis.hits", wasm.qg_eval_c);
if (watched.status !== 1 || getter.status !== 1 || plus.body !== "2" || hits.body !== "0") {
  throw new Error(`getter ran during refresh ${plus.body} hits ${hits.body}`);
}
const readWatch = finish("watch", wasm.qg_eval);
const hitsOnce = finish("globalThis.hits", wasm.qg_eval_c);
if (readWatch.status !== 1 || readWatch.body !== "1" || hitsOnce.body !== "1") {
  throw new Error(`getter read ${readWatch.status} ${readWatch.body} hits ${hitsOnce.body}`);
}
const valDef = finish("var val = 0", wasm.qg_eval);
const valArm = finish("globalThis.calls = 0; globalThis.val = { valueOf() { calls++; return 1 } }; 0", wasm.qg_eval_c);
const replayed = finish("val * 2; /1/.test(1)", wasm.qg_eval);
const callCount = finish("globalThis.calls", wasm.qg_eval_c);
if (valDef.status !== 1 || valArm.status !== 1 || callCount.body !== "1") {
  throw new Error(`valueOf replayed ${callCount.body} status ${replayed.status} ${replayed.body}`);
}
const boxDef = finish("var box = 0", wasm.qg_eval);
const boxSet = finish("globalThis.box = Promise.resolve(42); 0", wasm.qg_eval_c);
const boxRead = finish("box", wasm.qg_eval);
if (boxDef.status !== 1 || boxSet.status !== 1 || boxRead.status !== 0) {
  throw new Error(`promise was ${boxRead.status} ${boxRead.body}`);
}
let boxState = boxRead.status;
for (let i = 0; i < 50 && boxState === 0; i++) boxState = wasm.qg_poll(id);
const boxLen = wasm.qg_result_len(id);
const boxBody = new TextDecoder().decode(new Uint8Array(memory.buffer).subarray(wasm.qg_result_ptr(id), wasm.qg_result_ptr(id) + boxLen));
if (boxState !== 1 || boxBody !== "42") {
  throw new Error(`promise result ${boxState} ${boxBody}`);
}
const convDef = finish("function plus(x) { return x + 1; } function less(x) { return x < 4; } function sub(a, b) { return a - b; }", wasm.qg_eval);
const plusArr = finish("globalThis.plus([3])", wasm.qg_eval_c);
const lessArr = finish("globalThis.less([3])", wasm.qg_eval_c);
const order = finish('var order = ""; globalThis.sub({ valueOf() { order += "L"; return 5 } }, { valueOf() { order += "R"; return 2 } }); order', wasm.qg_eval_c);
if (convDef.status !== 1 || plusArr.body !== '"31"' || lessArr.body !== "true" || order.body !== '"LR"') {
  throw new Error(`coercion plus ${plusArr.body} less ${lessArr.body} order ${order.body}`);
}
const bumpDef = finish("function bump() { return 1; }", wasm.qg_eval);
const bumpArm = finish("globalThis.calls = 0; globalThis.val = { valueOf() { calls++; bump(); return 1 } }; 0", wasm.qg_eval_c);
const bumpReplay = finish("val * 2; /1/.test(1)", wasm.qg_eval);
const bumpCalls = finish("globalThis.calls", wasm.qg_eval_c);
if (bumpDef.status !== 1 || bumpArm.status !== 1 || bumpCalls.body !== "1") {
  throw new Error(`re-entered valueOf replayed ${bumpCalls.body} status ${bumpReplay.status} ${bumpReplay.body}`);
}
const deep = finish("function rec() { return rec(); } rec()", wasm.qg_eval);
if (deep.status === 1 || !deep.body.includes("RangeError")) {
  throw new Error(`recursion ${deep.status} ${deep.body}`);
}
const catDef = finish("function cat(x) { return x + ''; }", wasm.qg_eval);
const bigNum = finish("globalThis.cat({ valueOf() { return 1e21; } })", wasm.qg_eval_c);
const tinyNum = finish("globalThis.cat({ valueOf() { return 1e-7; } })", wasm.qg_eval_c);
const negZero = finish("globalThis.cat({ valueOf() { return -0; } })", wasm.qg_eval_c);
if (catDef.status !== 1 || bigNum.body !== '"1e+21"' || tinyNum.body !== '"1e-7"' || negZero.body !== '"0"') {
  throw new Error(`number text ${bigNum.body} ${tinyNum.body} ${negZero.body}`);
}
const applyDef = finish("function apply(g, x) { return g(x); }", wasm.qg_eval);
const applied = finish("globalThis.apply(function (n) { return n + 1; }, 1)", wasm.qg_eval_c);
if (applyDef.status !== 1 || applied.status !== 1 || applied.body !== "2") {
  throw new Error(`opaque callee ${applied.status} ${applied.body}`);
}
const missDef = finish("function missing() { return noSuchName; }", wasm.qg_eval);
const missed = finish("globalThis.missing()", wasm.qg_eval_c);
if (missDef.status !== 1 || missed.status === 1 || !missed.body.includes("ReferenceError") || missed.body.includes("TypeError")) {
  throw new Error(`error class ${missed.status} ${missed.body}`);
}
if (run("function argsLen() { return arguments.length; } argsLen(1, 2, 3)") !== "3" || wasm.qg_last_engine(id) !== 2) {
  throw new Error("arguments did not fall back");
}
if (run("function last(a, a) { return a; } last(1, 2)") !== "2" || wasm.qg_last_engine(id) !== 1) {
  throw new Error("duplicate parameter");
}
const mul2Def = finish("function mul2(a, b) { return a * b; } function note() { var s = ''; var i = 0; while (i < 20) { s = s + 'a'; i = i + 1; } return s; }", wasm.qg_eval);
const mul2Call = finish("globalThis.calls = 0; globalThis.mul2({ valueOf() { calls++; note(); return 3; } }, { valueOf() { calls++; return 4; } })", wasm.qg_eval_c);
const mul2Calls = finish("globalThis.calls", wasm.qg_eval_c);
if (mul2Def.status !== 1 || mul2Call.status !== 1 || mul2Call.body !== "12" || mul2Calls.body !== "2") {
  throw new Error(`two operands ${mul2Call.status} ${mul2Call.body} calls ${mul2Calls.body}`);
}
const recJs = finish("globalThis.rec()", wasm.qg_eval_c);
if (recJs.status === 1 || !recJs.body.includes("RangeError")) {
  throw new Error(`js recursion ${recJs.status} ${recJs.body}`);
}
const throwDef = finish("function call(g) { return g(); }", wasm.qg_eval);
if (throwDef.status !== 1 || wasm.qg_last_engine(id) !== 1) {
  throw new Error(`call stayed off the Rust machine ${throwDef.status} engine ${wasm.qg_last_engine(id)}`);
}
const thrown = finish("globalThis.call(function () { throw new Error('x'); })", wasm.qg_eval_c);
if (thrown.status === 1 || thrown.body.includes("TypeError") || !thrown.body.includes("Error: x")) {
  throw new Error(`custom error ${thrown.status} ${thrown.body}`);
}
const dateDef = finish("function plusDate(x) { return x + 1; }", wasm.qg_eval);
const dateRust = finish("globalThis.plusDate(new Date(0))", wasm.qg_eval_c);
const dateJs = finish("(new Date(0)) + 1", wasm.qg_eval_c);
if (dateDef.status !== 1 || dateRust.status !== 1 || dateRust.body !== dateJs.body) {
  throw new Error(`date hint ${dateRust.body} vs ${dateJs.body}`);
}
const symDef = finish("function plusSym(x) { return x + 1; }", wasm.qg_eval);
const symCall = finish("globalThis.plusSym({ [Symbol.toPrimitive]() { return 'z'; } })", wasm.qg_eval_c);
if (symDef.status !== 1 || symCall.status !== 1 || symCall.body !== '"z1"') {
  throw new Error(`toPrimitive ${symCall.status} ${symCall.body}`);
}
const mulDef = finish("function mul(a) { return a * 2; }", wasm.qg_eval);
const mulCall = finish("globalThis.mul([3])", wasm.qg_eval_c);
if (mulDef.status !== 1 || mulCall.status !== 1 || mulCall.body !== "6") {
  throw new Error(`opaque mul ${mulCall.status} ${mulCall.body}`);
}
const sameDef = finish("function same(a, b) { return a === b; }", wasm.qg_eval);
const sameCall = finish("var obj = {}; globalThis.same(obj, obj)", wasm.qg_eval_c);
const diffCall = finish("globalThis.same({}, {})", wasm.qg_eval_c);
if (sameDef.status !== 1 || sameCall.body !== "true" || diffCall.body !== "false") {
  throw new Error(`object identity ${sameCall.body} distinct ${diffCall.body}`);
}
if (run("void 0") !== "" || wasm.qg_last_engine(id) !== 1 || runC("void 0") !== "") {
  throw new Error("void 0");
}
if (run("void 1") !== "" || wasm.qg_last_engine(id) !== 1) {
  throw new Error("void left QuickJS");
}
runC("globalThis.box = { n: 3, inc(x) { return this.n + x; } }");
if (run("box.n") !== "3" || wasm.qg_last_engine(id) !== 1) {
  throw new Error("member read left the Rust machine");
}
if (run("box.inc(4)") !== "7" || wasm.qg_last_engine(id) !== 1) {
  throw new Error("method call");
}
if (run("box.n = 9") !== "9" || runC("box.n") !== "9") {
  throw new Error("member write");
}
runC("globalThis.hits = 0; Object.defineProperty(globalThis, 'fresh', { configurable: true, get() { hits++; return { n: 1 }; } });");
const freshBefore = finish("hits", wasm.qg_eval_c);
const freshRead = finish("var i = 0; var last = 0; while (i < 20) { last = fresh.n; i = i + 1 } last", wasm.qg_eval);
const freshEngine = wasm.qg_last_engine(id);
const freshHits = finish("hits", wasm.qg_eval_c);
if (freshRead.status !== 1 || freshRead.body !== "1" || freshEngine !== 1 || Number(freshHits.body) - Number(freshBefore.body) !== 20) {
  throw new Error(`member getter before ${freshBefore.body} read ${freshRead.status} ${freshRead.body} engine ${freshEngine} hits ${freshHits.body}`);
}
const beforeHost = hostCalls;
const called = finish("hostCall('ping')", wasm.qg_eval);
if (called.status !== 0 || wasm.qg_last_engine(id) !== 1 || hostCalls !== beforeHost + 1) {
  throw new Error(`hostCall ${called.status} ${called.body} engine ${wasm.qg_last_engine(id)} calls ${hostCalls - beforeHost}`);
}
runC("globalThis.altCall = function () { return 6; }; globalThis.hostCall = function () { return 9; };");
const replaced = finish("hostCall()", wasm.qg_eval);
const replacedEngine = wasm.qg_last_engine(id);
if (replaced.status !== 1 || replaced.body !== "9" || replacedEngine !== 1 || hostCalls !== beforeHost + 1) {
  throw new Error(`replaced hostCall ${replaced.status} ${replaced.body} engine ${replacedEngine} calls ${hostCalls - beforeHost}`);
}
const swapped = finish("globalThis.hostCall = altCall; hostCall()", wasm.qg_eval);
if (swapped.status !== 1 || swapped.body !== "6" || wasm.qg_last_engine(id) !== 1 || hostCalls !== beforeHost + 1) {
  throw new Error(`swapped hostCall ${swapped.status} ${swapped.body} calls ${hostCalls - beforeHost}`);
}
if (run("var syncN = 1; globalThis.syncN") !== "1" || wasm.qg_last_engine(id) !== 1) {
  throw new Error("globalThis missed the var");
}
if (run("globalThis.syncN = 4; syncN") !== "4" || wasm.qg_last_engine(id) !== 1 || runC("globalThis.syncN") !== "4") {
  throw new Error("var missed the globalThis write");
}
runC("Object.defineProperty(globalThis, 'roName', { value: 1, writable: false, configurable: true });");
const roRust = finish("roName = 5; roName", wasm.qg_eval);
const roEngine = wasm.qg_last_engine(id);
const roC = finish("roName = 5; roName", wasm.qg_eval_c);
if (roRust.status !== 1 || roRust.body !== "1" || roEngine !== 1 || roC.status !== 1 || roC.body !== "1") {
  throw new Error(`read-only assign ${roRust.status} ${roRust.body} engine ${roEngine} c ${roC.status} ${roC.body}`);
}
runC("globalThis.locked = {}; Object.defineProperty(globalThis.locked, 'ro', { value: 1, writable: false, configurable: true });");
const roMember = finish("locked.ro = 5; locked.ro", wasm.qg_eval);
const roMemberEngine = wasm.qg_last_engine(id);
if (roMember.status !== 1 || roMember.body !== "1" || roMemberEngine !== 1) {
  throw new Error(`read-only member ${roMember.status} ${roMember.body} engine ${roMemberEngine}`);
}
runC("globalThis.plain = { n: 3 };");
const fell = finish("plain.n; /a/.test(1)", wasm.qg_eval);
const fellEngine = wasm.qg_last_engine(id);
if (fell.status !== 1 || fell.body !== "false" || fellEngine !== 2) {
  throw new Error(`data read blocked fallback ${fell.status} ${fell.body} engine ${fellEngine}`);
}
const beforeShadowCall = hostCalls;
if (run("function hostCall() { return 4; } hostCall()") !== "4" || hostCalls !== beforeShadowCall) {
  throw new Error("hostCall shadow called the host");
}
const captured = finish('let txt = "keep"; function getTxt() { return txt; } getTxt()', wasm.qg_eval);
const capturedEngine = wasm.qg_last_engine(id);
finish('"other"', wasm.qg_eval);
const capturedAgain = finish("getTxt()", wasm.qg_eval);
if (captured.status !== 1 || captured.body !== '"keep"' || capturedEngine !== 1 || capturedAgain.status !== 1 || capturedAgain.body !== '"keep"') {
  throw new Error(`closure string ${captured.status} ${captured.body} then ${capturedAgain.status} ${capturedAgain.body} engine ${capturedEngine}`);
}
runC("var calls = 0; var eqObj = { valueOf() { calls++; return null; } }; 0");
const nullEq = finish("eqObj==null", wasm.qg_eval);
const nullEqEngine = wasm.qg_last_engine(id);
const nullRev = finish("null==eqObj", wasm.qg_eval);
const undefNe = finish("eqObj!=undefined", wasm.qg_eval);
const undefRev = finish("undefined!=eqObj", wasm.qg_eval);
const eqCalls = finish("calls", wasm.qg_eval_c);
if (nullEq.body !== "false" || nullRev.body !== "false" || undefNe.body !== "true" || undefRev.body !== "true" || nullEqEngine !== 1 || eqCalls.body !== "0") {
  throw new Error(`nullish equality ${nullEq.body} ${nullRev.body} ${undefNe.body} ${undefRev.body} calls ${eqCalls.body} engine ${nullEqEngine}`);
}
runC("var res = 0; Object.defineProperty(Object.prototype, 'abc', { set(v) { res = v }, configurable: true }); 0");
const literalObj = finish("var made = {abc: 42}; made", wasm.qg_eval);
const literalEngine = wasm.qg_last_engine(id);
const literalRes = finish("res", wasm.qg_eval_c);
runC("delete Object.prototype.abc");
if (literalObj.status !== 1 || literalObj.body !== '{"abc":42}' || literalEngine !== 1 || literalRes.body !== "0") {
  throw new Error(`own literal ${literalObj.status} ${literalObj.body} engine ${literalEngine} res ${literalRes.body}`);
}
const shadowed = finish("let u = 1; function base() { return u; } function outer(u) { function inner() { return u; } return inner(); } outer(9)", wasm.qg_eval);
const shadowedEngine = wasm.qg_last_engine(id);
if (shadowed.status !== 1 || shadowed.body !== "9" || shadowedEngine !== 2) {
  throw new Error(`shadowed capture ${shadowed.status} ${shadowed.body} engine ${shadowedEngine}`);
}
finish("let k = 0; function inc() { return ++k; } function read() { return k; }", wasm.qg_eval);
const replayedInc = finish("inc(); /1/.test(1)", wasm.qg_eval);
const replayEngine = wasm.qg_last_engine(id);
const readK = finish("read()", wasm.qg_eval);
if (replayedInc.status !== 1 || replayEngine !== 2 || readK.status !== 1 || readK.body !== "1") {
  throw new Error(`replayed cell ${replayedInc.status} ${replayedInc.body} engine ${replayEngine} read ${readK.status} ${readK.body}`);
}
if (run('2=="0b10"') !== "true" || run('"0b10"==2') !== "true" || run('8=="0o10"') !== "true" || run('"0o10"==8') !== "true" || run('2=="0b12"') !== "false" || run('"0o8"==8') !== "false" || run('-2=="-0b10"') !== "false" || run('8=="+0o10"') !== "false" || run('16=="+0x10"') !== "false" || run('18446744073709551616=="0x10000000000000000"') !== "true" || wasm.qg_last_engine(id) !== 1) {
  throw new Error("binary and octal equality");
}
finish("let v = 1; function readV() { return v; } readV()", wasm.qg_eval);
const laterV = finish("v = 4; readV()", wasm.qg_eval);
if (laterV.status !== 1 || laterV.body !== "4" || wasm.qg_last_engine(id) !== 1) {
  throw new Error(`later lexical ${laterV.status} ${laterV.body} engine ${wasm.qg_last_engine(id)}`);
}
const seeded = finish('let lexS = "a" + "b"; function addS() { lexS = lexS + "!"; } function showS() { return lexS; } showS()', wasm.qg_eval);
const rolled = finish('addS(); "x" + "y"; /1/.test(1)', wasm.qg_eval);
const rolledEngine = wasm.qg_last_engine(id);
const got = finish("showS()", wasm.qg_eval);
if (seeded.status !== 1 || seeded.body !== '"ab"' || rolled.status !== 1 || rolledEngine !== 2 || got.status !== 1 || got.body !== '"ab!"') {
  throw new Error(`rollback string seed ${seeded.status} ${seeded.body} rolled ${rolled.status} ${rolled.body} engine ${rolledEngine} get ${got.status} ${got.body}`);
}
const protoLit = finish("({__proto__: {a: 1}}).a", wasm.qg_eval);
if (protoLit.status !== 1 || protoLit.body !== "1" || wasm.qg_last_engine(id) !== 2) {
  throw new Error(`proto literal ${protoLit.status} ${protoLit.body} engine ${wasm.qg_last_engine(id)}`);
}
const hijack = finish("Date[Symbol.hasInstance] = function () { return false }; globalThis.plusDate(new Date(0))", wasm.qg_eval_c);
if (hijack.status !== 1 || hijack.body !== dateJs.body) {
  throw new Error(`date class ${hijack.status} ${hijack.body} vs ${dateJs.body}`);
}
const objCases = [
  ["({a: 1, get b() { return this.a + 1; }}).b", "2"],
  ["({n: 3, twice() { return this.n * 2; }}).twice()", "6"],
  ["var kk = 'x'; var oo = {[kk + 'y']: 5}; oo.xy", "5"],
  ["var sh = 7; ({sh}).sh", "7"],
  ["var st = {v: 1, set w(x) { this.v = x; }}; st.w = 9; st.v", "9"],
  ["var self = this; self === globalThis", "true"],
  ["undeclaredSloppy = 4; undeclaredSloppy", "4"],
  ["var holder = {q: 1}; var copy = holder; copy === holder", "true"],
  ["Math.acosh(1) + Math.asinh(0) + Math.atanh(0)", "0"],
  ['var symKey = Symbol("k"); var symObj = { [symKey]: 1, plain: 2 }; Object.getOwnPropertySymbols(symObj).length + symObj[symKey] + symObj.plain', "4"],
  ['var bsym = Symbol("b"); var bobj = { [Object(bsym)]: 1, [{toString() { return "ts"; }}]: 2 }; bobj[bsym] + bobj.ts', "3"],
  ["function mark() { this.x = 7; return this.x; } mark.call(3)", "7"],
  ["Math.asinh(1e308) === Math.acosh(1e308) && Math.asinh(1e308) > 709.78 && Math.asinh(-1e308) < -709.78", "true"],
  ["Math.atanh(-0.9999999999999999).toFixed(3)", '"-18.715"'],
];
for (const [code, want] of objCases) {
  const got = finish(code, wasm.qg_eval);
  const ref = finish(code, wasm.qg_eval_c);
  if (got.status !== 1 || got.body !== want || ref.body !== want) {
    throw new Error(`object literal ${code}: ${got.status} ${got.body} vs ${ref.status} ${ref.body}, want ${want}`);
  }
}
finish("print('dupcheck'); ({ m(a, a) { return a; } })", wasm.qg_eval);
const dupDone = wasm.qg_last_engine(id);
const dupErr = finish("({ m(a, a) { return a; } })", wasm.qg_eval);
if (dupDone !== 2 || dupErr.status === 1 || wasm.qg_last_engine(id) !== 2) {
  throw new Error(`duplicate method params engine ${dupDone} ${dupErr.status} ${dupErr.body}`);
}
const methodText = finish("var tsObj = { m() { return 1; } }; tsObj.m.toString()", wasm.qg_eval);
const methodTextEngine = wasm.qg_last_engine(id);
if (methodText.status !== 1 || methodText.body !== '"m() { return 1; }"' || methodTextEngine !== 1) {
  throw new Error(`method toString ${methodText.status} ${methodText.body} engine ${methodTextEngine}`);
}
for (const [code, want] of [
  ["function srcFn(a, b) {\n  return a + b; // sum\n}\nsrcFn.toString()", '"function srcFn(a, b) {\\n  return a + b; // sum\\n}"'],
  ["var gs = { get g() { return 2; }, set g(v) {} }; Object.getOwnPropertyDescriptor(gs, 'g').get.toString()", '"get g() { return 2; }"'],
  ["function plusFn() { return 1; } plusFn + 1", '"function plusFn() { return 1; }1"'],
  ["function strFn() { return 5; } String(strFn) + ('' + strFn)", '"function strFn() { return 5; }function strFn() { return 5; }"'],
]) {
  const got = finish(code, wasm.qg_eval);
  const ref = finish(code, wasm.qg_eval_c);
  if (got.status !== 1 || got.body !== want || ref.body !== want) {
    throw new Error(`source text ${code}: ${got.status} ${got.body} vs ${ref.body}, want ${want}`);
  }
}
const strictLit = finish('"use strict"; ({a: 1}).a', wasm.qg_eval);
if (strictLit.status !== 1 || strictLit.body !== "1" || wasm.qg_last_engine(id) !== 2) {
  throw new Error(`use strict ${strictLit.status} ${strictLit.body} engine ${wasm.qg_last_engine(id)}`);
}
// A program that falls through to QuickJS sees and changes script lets, and
// a let it declares is visible to the next program.
finish("let lexA = 1", wasm.qg_eval);
const lexB = finish("/1/.test(1); lexA = lexA + 4; lexA", wasm.qg_eval);
const lexBEngine = wasm.qg_last_engine(id);
const lexC = finish("lexA", wasm.qg_eval);
if (lexB.status !== 1 || lexB.body !== "5" || lexBEngine !== 2 || lexC.status !== 1 || lexC.body !== "5") {
  throw new Error(`lexical mirror ${lexB.status} ${lexB.body} ${lexBEngine} then ${lexC.status} ${lexC.body}`);
}
finish("/1/.test(1); let lexD = lexA + 1", wasm.qg_eval);
const lexE = finish("lexD + lexA", wasm.qg_eval);
if (lexE.status !== 1 || lexE.body !== "11") {
  throw new Error(`lexical declared on quickjs ${lexE.status} ${lexE.body}`);
}
const lexVar = finish("var lexA = 2", wasm.qg_eval);
if (lexVar.status !== 2 || !lexVar.body.includes("SyntaxError")) {
  throw new Error(`var over let ${lexVar.status} ${lexVar.body}`);
}
const lexTypeof = finish("typeof lexA", wasm.qg_eval);
if (lexTypeof.body !== '"number"') {
  throw new Error(`typeof let ${lexTypeof.body}`);
}
// A Rust function and a program that falls through see each other's writes to a
// script let during the same run, in both directions.
finish("let syncK = 1; function syncInc() { syncK = syncK + 1; return syncK; }", wasm.qg_eval);
const syncOut = finish("/1/.test(1); syncInc() + syncK", wasm.qg_eval);
if (syncOut.status !== 1 || syncOut.body !== "4" || wasm.qg_last_engine(id) !== 2) {
  throw new Error(`same-run write from rust ${syncOut.status} ${syncOut.body} engine ${wasm.qg_last_engine(id)}`);
}
const syncIn = finish("/1/.test(1); syncK = 10; syncInc()", wasm.qg_eval);
if (syncIn.status !== 1 || syncIn.body !== "11") {
  throw new Error(`same-run write from quickjs ${syncIn.status} ${syncIn.body}`);
}
// A let QuickJS declared cannot be declared again by a Rust program.
finish("/1/.test(1); let redeclA = 1", wasm.qg_eval);
const redeclLet = finish("let redeclA = 2", wasm.qg_eval);
const redeclVar = finish("var redeclA = 2", wasm.qg_eval);
if (redeclLet.status !== 2 || !redeclLet.body.includes("SyntaxError") || redeclVar.status !== 2 || !redeclVar.body.includes("SyntaxError")) {
  throw new Error(`redeclare quickjs let ${redeclLet.status} ${redeclLet.body} / ${redeclVar.status} ${redeclVar.body}`);
}
// Functions made inside a call share the call's let and const, and each call of
// the maker gets its own.
const closureCases = [
  ["function mkCount(i) { let n = i; function next() { n = n + 1; return n; } return next; } var c1 = mkCount(10); var c2 = mkCount(0); c1(); c1(); c2() + c1()", "14"],
  ["function pairC() { let v = 0; function inc() { v = v + 1; return v; } function get() { return v; } inc(); inc(); return get(); } pairC()", "2"],
  ["function constC() { const k = 4; function twice() { return k * 2; } return twice() + twice(); } constC()", "16"],
  ["function writeConst() { const k = 4; function bad() { k = 5; } bad(); } writeConst()", "TypeError"],
  ["function nestedC() { let a = 1; function mid() { function deep() { a = a + 10; return a; } return deep(); } return mid() + mid(); } nestedC()", "32"],
  ["function selfRec() { let f = 0; function fact(n) { if (n < 2) { return 1; } return n * fact(n - 1); } return fact(5); } selfRec()", "120"],
  ["function mutual() { function ping(n) { if (n === 0) { return 0; } return pong(n - 1); } function pong(n) { if (n === 0) { return 1; } return ping(n - 1); } return ping(4); } mutual()", "0"],
  ["function passArg(p) { let a = p; function g() { return a + p; } return g(); } passArg(3)", "6", false],
  ["function tdz() { function g() { return late; } let late = 3; return g(); } tdz()", "3"],
];
for (const [code, want, onRust = true] of closureCases) {
  const got = finish(code, wasm.qg_eval);
  if (want === "TypeError") {
    if (got.status !== 2 || !got.body.includes("TypeError")) {
      throw new Error(`closure ${code}: ${got.status} ${got.body}`);
    }
    continue;
  }
  const engine = wasm.qg_last_engine(id);
  if (got.status !== 1 || got.body !== want || (onRust && engine !== 1)) {
    throw new Error(`closure ${code}: ${got.status} ${got.body} engine ${engine}, want ${want}`);
  }
}
// A closure kept across many calls survives collection of the garbage it made.
finish("function mkKeep(i) { let n = i; function next() { n = n + 1; return n; } return next; } var keepC = mkKeep(100)", wasm.qg_eval);
finish("var churn = 0; for (let j = 0; j < 3000; j++) { var g = mkKeep(j); churn = g(); }", wasm.qg_eval);
const keptRes = finish("keepC() + keepC()", wasm.qg_eval);
if (keptRes.status !== 1 || keptRes.body !== "203") {
  throw new Error(`kept closure ${keptRes.status} ${keptRes.body}`);
}
// One closure is one function object on the QuickJS side, however often it
// crosses over.
finish("function mkId() { let n = 0; function g() { return n; } return g; }", wasm.qg_eval);
const sameFn = finish("var idA = mkId(); var idO = {f: idA, g: idA}; idO.f === idO.g", wasm.qg_eval);
if (sameFn.status !== 1 || sameFn.body !== "true") {
  throw new Error(`closure identity ${sameFn.status} ${sameFn.body}`);
}
// A write to a binding before its declaration runs is a ReferenceError.
const tdzWrite = finish("function tdzW() { function g() { late = 5; } g(); let late = 1; return late; } tdzW()", wasm.qg_eval);
if (tdzWrite.status !== 2 || !tdzWrite.body.includes("ReferenceError")) {
  throw new Error(`write before declaration ${tdzWrite.status} ${tdzWrite.body}`);
}
// Closures QuickJS still holds survive the sweeps that free the ones it dropped.
finish("function mkH(i) { let n = i; function g(x) { return n + x; } return g; }", wasm.qg_eval);
finish("var heldFns = []; var hj = 0; while (hj < 3000) { heldFns.push(mkH(hj)); hj = hj + 1; }", wasm.qg_eval);
finish("var dj = 0; while (dj < 5000) { [1].map(mkH(dj)); dj = dj + 1; }", wasm.qg_eval);
const heldRes = finish("heldFns[0](1) + heldFns[1500](1) + heldFns[2999](1)", wasm.qg_eval);
if (heldRes.status !== 1 || heldRes.body !== "4502") {
  throw new Error(`held closures ${heldRes.status} ${heldRes.body}`);
}
// The conditional operator runs on the Rust machine, groups to the right, and
// evaluates only the branch it takes.
const ternaryCases = [
  ["1 ? 2 : 3", "2"],
  ["0 ? 2 : 3", "3"],
  ["false ? 1 : false ? 2 : 3", "3"],
  ["true ? false ? 1 : 2 : 3", "2"],
  ["2 > 1 ? 10 : 20 + 5", "10"],
  ["0 || 1 ? 'a' : 'b'", '"a"'],
  ["var tn = 0; 1 ? tn = 7 : tn = 9; tn", "7"],
  ["var sn = 0; function sideT() { sn = sn + 1; return sn; } 1 ? 5 : sideT(); sn", "0"],
  ["var sm = 0; function sideU() { sm = sm + 1; return sm; } 0 ? sideU() : 5; sm", "0"],
  ["function tf(n) { return n < 0 ? -1 : n === 0 ? 0 : 1; } tf(-5) + tf(0) * 10 + tf(7) * 100", "99"],
  ["function mkT(i) { let n = i; function g(x) { return x > 0 ? n + x : n - x; } return g; } mkT(5)(2) + mkT(5)(-2)", "14"],
  ["var to = {a: 1 ? 2 : 3, b: 0 ? 4 : 5}; to.a + to.b", "7"],
  ["1 ?.5 : 1", "0.5"],
];
for (const [code, want] of ternaryCases) {
  const got = finish(code, wasm.qg_eval);
  const engine = wasm.qg_last_engine(id);
  if (got.status !== 1 || got.body !== want || engine !== 1) {
    throw new Error(`ternary ${code}: ${got.status} ${got.body} engine ${engine}, want ${want}`);
  }
}
// `??` and `?.` are other operators and stay with QuickJS, as do malformed uses.
for (const [code, want] of [["null ?? 5", "5"], ["var tq = {a: 1}; tq?.a", "1"]]) {
  const got = finish(code, wasm.qg_eval);
  if (got.status !== 1 || got.body !== want || wasm.qg_last_engine(id) !== 2) {
    throw new Error(`optional ${code}: ${got.status} ${got.body} engine ${wasm.qg_last_engine(id)}`);
  }
}
const badTernary = finish("1 ? 2", wasm.qg_eval);
if (badTernary.status !== 2 || !badTernary.body.includes("SyntaxError")) {
  throw new Error(`malformed ternary ${badTernary.status} ${badTernary.body}`);
}
// A QuickJS value is falsy or truthy by QuickJS's rule: a 0n is falsy.
for (const [code, want] of [
  ["var bz = BigInt(0); bz ? 'T' : 'F'", '"F"'],
  ["var bo = BigInt(1); bo ? 'T' : 'F'", '"T"'],
  ["var bn = BigInt(0); !bn", "true"],
  ["var bw = BigInt(0); var rw = 'F'; if (bw) { rw = 'T'; } rw", '"F"'],
  ["var bx = BigInt(0); bx || 'no'", '"no"'],
  ["var ob = {}; ob ? 'T' : 'F'", '"T"'],
]) {
  const got = finish(code, wasm.qg_eval);
  if (got.status !== 1 || got.body !== want) {
    throw new Error(`truthiness ${code}: ${got.status} ${got.body}, want ${want}`);
  }
}
// A program nested past what the Rust machine's stack can parse goes to QuickJS
// whole, and the session carries on. Each shape here is one QuickJS also parses.
for (const [code, want, engine] of [
  ["!".repeat(3000) + "1", "true", 2],
  ["if (1) ".repeat(1500) + "1", "1", 2],
  ["1" + "+1".repeat(3000), "3001", 2],
  ["1" + "+1".repeat(1500), "1501", 1],
  ["!".repeat(501) + "1", "false", 1],
]) {
  const got = finish(code, wasm.qg_eval);
  if (got.status !== 1 || got.body !== want || wasm.qg_last_engine(id) !== engine) {
    throw new Error(`deep program ${code.slice(0, 20)}: ${got.status} ${got.body} engine ${wasm.qg_last_engine(id)}, want ${want} on ${engine}`);
  }
}
const afterDeep = finish("1 + 1", wasm.qg_eval);
if (afterDeep.status !== 1 || afterDeep.body !== "2") {
  throw new Error(`session after deep programs ${afterDeep.status} ${afterDeep.body}`);
}
// Negative zero prints as 0, in a result and in a string, as in JavaScript. Its
// sign is kept for the arithmetic that can see it.
for (const [code, want] of [
  ["-0", "0"],
  ["0 * -1", "0"],
  ["-1 % 1", "0"],
  ["'' + (0 * -1)", '"0"'],
  ["'x' + -0 + 'y'", '"x0y"'],
  ["1 / (0 * -1) < 0", "true"],
]) {
  const got = finish(code, wasm.qg_eval);
  if (got.status !== 1 || got.body !== want || wasm.qg_last_engine(id) !== 1) {
    throw new Error(`negative zero ${code}: ${got.status} ${got.body} engine ${wasm.qg_last_engine(id)}, want ${want}`);
  }
}
// Strings the machine frees are really freed, and their slots are reused: a
// string grown in a loop used to keep every length it passed through, and each
// allocation swept every slot ever made.
const bigChain = `'${"a".repeat(200)}'` + `+'${"a".repeat(200)}'`.repeat(1000);
for (const [code, want] of [
  ["var gs = ''; var gi = 0; while (gi < 20000) { gs = gs + 'abcdefghij'; gi = gi + 1; } gs.length", "200000"],
  ["var ms = ''; var mi = 0; while (mi < 200000) { ms = 'x' + mi; mi = mi + 1; } ms", '"x199999"'],
  [`(${bigChain}).length`, "200200"],
]) {
  const t0 = Date.now();
  const got = finish(code, wasm.qg_eval);
  if (got.status !== 1 || got.body !== want || wasm.qg_last_engine(id) !== 1) {
    throw new Error(`string heap ${code.slice(0, 30)}: ${got.status} ${got.body.slice(0, 30)} engine ${wasm.qg_last_engine(id)}, want ${want}`);
  }
  if (Date.now() - t0 > 20000) {
    throw new Error(`string heap ${code.slice(0, 30)} took ${Date.now() - t0} ms`);
  }
}
// Operators on a BigInt or Symbol run in QuickJS, so `-0n`, mixed comparison,
// `==` and `++` follow its rules and its errors, and stay on the machine.
finish("var ba = BigInt(5); var bb = BigInt(3); var bs = Symbol('q'); 1", wasm.qg_eval);
for (const [code, want] of [
  ["-ba < 0", "true"],
  ["-BigInt(0) === BigInt(0)", "true"],
  ["ba === BigInt(5)", "true"],
  ["ba !== bb", "true"],
  ["'' + -ba", '"-5"'],
  ["'' + (ba * bb - BigInt(1))", '"14"'],
  ["ba + 'x'", '"5x"'],
  ["ba < 10 ? 'lt' : 'ge'", '"lt"'],
  ["ba == 5", "true"],
  ["5 == ba", "true"],
  ["'5' == ba", "true"],
  ["ba > null", "true"],
  ["bs == bs", "true"],
  ["var bx = ba; bx++; '' + bx", '"6"'],
  ["var bx = ba; '' + (bx++) + (bx--) + bx", '"565"'],
  ["var bt = BigInt(0); var bi = 0; while (bi < 5) { bt = bt + ba; bi = bi + 1; } '' + bt", '"25"'],
  ["var sx = '5'; (sx++) + 1", "6"],
  ["var sx = '5'; '' + (sx++) + sx", '"56"'],
]) {
  const got = finish(code, wasm.qg_eval);
  if (got.status !== 1 || got.body !== want || wasm.qg_last_engine(id) !== 1) {
    throw new Error(`bigint operator ${code}: ${got.status} ${got.body} engine ${wasm.qg_last_engine(id)}, want ${want}`);
  }
}
for (const [code, want] of [
  ["-bs", "TypeError"],
  ["bs + 1", "TypeError"],
  ["ba - 1", "TypeError"],
  ["1 - ba", "TypeError"],
  ["ba < bs", "TypeError"],
  ["var bz = bs; bz++", "TypeError"],
  ["ba / BigInt(0)", "RangeError"],
]) {
  const got = finish(code, wasm.qg_eval);
  const wantEngine = finish(code, wasm.qg_eval_c);
  if (got.status !== 2 || !got.body.startsWith(want) || got.body.split(":")[0] !== wantEngine.body.split(":")[0]) {
    throw new Error(`bigint error ${code}: ${got.status} ${got.body}, want ${want}`);
  }
}
// The value of a program is the last value-producing statement, so a loop has
// the value of its last body, and `if`, a loop or a block can leave undefined.
for (const [code, want] of [
  ["var cs = 0; for (let cj = 0; cj < 3; cj++) { cs = cs + cj; }", "3"],
  ["var ci = 0; while (ci < 3) { ci = ci + 1; }", "3"],
  ["var ci = 0; while (ci < 3) ci = ci + 1;", "3"],
  ["var ci = 0; 5; while (ci < 2) { ci = ci + 1; }", "2"],
  ["for (let cj = 0; cj < 3; cj++) { var cq = cj; }", ""],
  ["7; for (let cj = 0; cj < 0; cj++) { }", ""],
  ["1; var cx = 2;", "1"],
  ["1; if (false) { 2; }", ""],
  ["1; if (true) { var cz = 3; }", ""],
  ["var ct = 0; for (let ca = 0; ca < 2; ca++) { for (let cb = 0; cb < 2; cb++) { ct = ct + 1; } }", "4"],
  ["var ci = 0; while (ci < 3) { ci = ci + 1; if (ci == 2) { 'two'; } else { 'other'; } }", '"other"'],
  ["var ci = 0; while (ci < 2) { 'x'; ci = ci + 1; var cv = 9; }", "2"],
]) {
  const got = finish(code, wasm.qg_eval);
  const engine = wasm.qg_last_engine(id);
  const want2 = finish(code, wasm.qg_eval_c);
  if (got.status !== 1 || got.body !== want || got.body !== want2.body || engine !== 1) {
    throw new Error(`completion value ${code}: ${got.status} ${got.body} engine ${engine}, want ${want}`);
  }
}
// An `async` function runs here and `await` suspends it. QuickJS's own queue
// resumes it, so the order of effects is QuickJS's. Each program runs once on
// QuickJS and once here, and the logs must match.
run("var alog = [];");
function asyncLog(code, onQuickJs) {
  run("alog = [];");
  const first = finish((onQuickJs ? "var _aq = 0 ?? 0;" : "") + code, wasm.qg_eval);
  const engine = wasm.qg_last_engine(id);
  if (first.status === 0) {
    for (let k = 0; k < 200 && wasm.qg_poll(id) === 0; k++);
  }
  return { engine, log: run("alog.join(',')") };
}
for (const code of [
  "function cb(v) { alog.push('then ' + v); } async function f() { alog.push('f1'); var x = await 1; alog.push('f2'); return x + 1; } f().then(cb); alog.push('sync');",
  "async function a() { alog.push('a1'); await 0; alog.push('a2'); await 0; alog.push('a3'); } async function b() { alog.push('b1'); await 0; alog.push('b2'); await 0; alog.push('b3'); } a(); b(); alog.push('sync');",
  "function cb(v) { alog.push('then ' + v); } async function f() { return Promise.resolve(5); } async function g() { alog.push('g1'); await 0; alog.push('g2'); await 0; alog.push('g3'); await 0; alog.push('g4'); } f().then(cb); g(); alog.push('sync');",
  "function ok() { alog.push('ok'); } function bad(e) { alog.push('rejected ' + e); } async function f(p) { alog.push('f1'); await p; alog.push('not reached'); } f(Promise.reject('boom')).then(ok, bad); alog.push('sync');",
  "function bad(e) { alog.push('rejected ' + e); } async function inner() { await 0; var n = 1; n(); } async function outer() { alog.push('o1'); await inner(); alog.push('not reached'); } outer().then(null, bad); alog.push('sync');",
  "function bad(e) { alog.push('rejected ' + e); } async function f() { await 0; return missing + 1; } f().then(null, bad);",
  "function cb(v) { alog.push('done ' + v); } async function inner(n) { await 0; return n * 2; } async function outer() { var a = await inner(2); var b = await inner(a); alog.push(a + ',' + b); return b; } outer().then(cb);",
  "var ot = { then(ok) { alog.push('thenable'); ok(9); } }; async function f() { var x = await ot; alog.push('x=' + x); } f(); alog.push('sync');",
  "async function f() { var i = 0; var s = 0; while (i < 2000) { s = s + await i; i = i + 1; } alog.push('s=' + s); } f();",
  "async function f() { var a = 'x' + 1; var o = alog; await 0; var junk = ''; var i = 0; while (i < 3000) { junk = junk + 'abc' + i; i = i + 1; } await 0; alog.push(a + junk.length + (o === alog)); } f(); var aj = ''; var ak = 0; while (ak < 3000) { aj = aj + 'q' + ak; ak = ak + 1; }",
  "var ao = { async m(x) { alog.push('m1'); await 0; alog.push('m2'); return x; } }; function cb(v) { alog.push('m=' + v); } ao.m(4).then(cb); alog.push('sync');",
  "function add(a, b) { return a + b; } async function f() { return add(await 1, await 2); } function cb(v) { alog.push('v' + v); } f().then(cb);",
]) {
  const want = asyncLog(code, true);
  const got = asyncLog(code, false);
  if (want.engine !== 2 || got.engine !== 1 || got.log === "" || got.log !== want.log) {
    throw new Error(`async ${code.slice(0, 50)}: got ${got.log} on ${got.engine}, want ${want.log}`);
  }
}
// Jobs a program queued run when it ends, with no pending promise to poll: the
// continuation of an async call and a `then` callback both ran late before.
for (const [code, want] of [
  ["async function af() { alog.push('f1'); await 0; alog.push('f2'); await 0; alog.push('f3'); } af(); alog.push('sync'); 7", "f1,sync,f2,f3"],
  ["function ajob() { alog.push('job'); } Promise.resolve().then(ajob); alog.push('sync'); 7", "sync,job"],
  ["function ajob() { alog.push('job'); } Promise.resolve().then(ajob); alog.push('sync'); amissing", "sync,job"],
]) {
  run("alog = [];");
  const got = finish(code, wasm.qg_eval);
  const log = run("alog.join(',')");
  if (got.status === 0 || log !== `"${want}"`) {
    throw new Error(`jobs after eval ${code.slice(0, 40)}: status ${got.status}, log ${log}, want ${want}`);
  }
}
// `await` stays an ordinary name outside an `async` function.
if (run("var await = 3; await + 1") !== "4") {
  throw new Error("await as a name");
}
wasm.qg_session_free(id);
const after = wasm.qg_heap_used();
if (after !== 0) {
  throw new Error(`heap leaked after session free: ${after} (was ${live})`);
}
// Values the Rust machine drops are freed by size, not only by count: a script that drops large
// strings runs under a cap a small part of what 64 of them take.
const small = wasm.qg_session_new(512 * 1024);
wasm.qg_set_rust_front(small, 1);
{
  const code = "var n = 0; function mk(i) { return { s: 'abcdefghij'.repeat(2000) + i }; } for (var i = 0; i < 300; i++) n += mk(i).s.length; n\0";
  const slot = wasm.qg_alloc(code.length);
  const bytes = new Uint8Array(memory.buffer);
  for (let i = 0; i < code.length; i++) bytes[slot + i] = code.charCodeAt(i);
  const status = wasm.qg_eval(small, slot, code.length - 1, 0, 0);
  wasm.qg_dealloc(slot, code.length);
  const body = new TextDecoder().decode(new Uint8Array(memory.buffer).subarray(wasm.qg_result_ptr(small), wasm.qg_result_ptr(small) + wasm.qg_result_len(small)));
  if (status !== 1 || body !== "6000790" || wasm.qg_last_engine(small) !== 1) {
    throw new Error(`dropped strings under a cap: ${status} ${body} engine ${wasm.qg_last_engine(small)}`);
  }
}
wasm.qg_session_free(small);
// Unless a host asks, qg_eval runs on QuickJS, and the choice is fixed by the first program.
const plain = wasm.qg_session_new(8 * 1024 * 1024);
{
  const ev = (src) => {
    const code = `${src}\0`;
    const slot = wasm.qg_alloc(code.length);
    const bytes = new Uint8Array(memory.buffer);
    for (let i = 0; i < code.length; i++) bytes[slot + i] = code.charCodeAt(i);
    let status = wasm.qg_eval(plain, slot, code.length - 1, 0, 0);
    for (let i = 0; status === 0 && i < 100; i++) status = wasm.qg_poll(plain);
    wasm.qg_dealloc(slot, code.length);
    const body = new TextDecoder().decode(new Uint8Array(memory.buffer).subarray(wasm.qg_result_ptr(plain), wasm.qg_result_ptr(plain) + wasm.qg_result_len(plain)));
    return `${status} ${body} ${wasm.qg_last_engine(plain)}`;
  };
  const got = [
    ev("var x = 2; function twice() { return x * 2 } twice()"),
    ev("delete globalThis.x; x"),
    ev("async function f() { return twice() + 1 } f()"),
  ];
  const want = ["1 4 2", "1 2 2", "1 5 2"];
  if (got.join("|") !== want.join("|")) throw new Error(`default route: ${got.join("|")}`);
  if (wasm.qg_set_rust_front(plain, 1) !== -1) throw new Error("the route changed after a program ran");
  // A job the host interrupts fails the program that queued it, though the async function
  // only rejects its own promise.
  const before = interruptAfter;
  interruptAfter = interruptChecks + 200;
  const stopped = ev("async function spin() { await 1; while (true) {} } spin(); 1");
  interruptAfter = before;
  if (stopped !== "2 interrupted 2") throw new Error(`interrupted job: ${stopped}`);
  if (ev("1 + 1") !== "1 2 2") throw new Error("the session did not recover from an interrupted job");
}
wasm.qg_session_free(plain);
// qg_eval_c is a program too, and asking for the front end to be off leaves it off.
const fixed = wasm.qg_session_new(8 * 1024 * 1024);
{
  const code = "1\0";
  const slot = wasm.qg_alloc(code.length);
  const bytes = new Uint8Array(memory.buffer);
  for (let i = 0; i < code.length; i++) bytes[slot + i] = code.charCodeAt(i);
  if (wasm.qg_set_rust_front(fixed, 0) !== 0) throw new Error("could not ask for QuickJS");
  wasm.qg_eval(fixed, slot, code.length - 1, 0, 0);
  if (wasm.qg_last_engine(fixed) !== 2) throw new Error("asking for QuickJS chose the Rust front end");
  const other = wasm.qg_session_new(8 * 1024 * 1024);
  wasm.qg_eval_c(other, slot, code.length - 1, 0, 0);
  if (wasm.qg_set_rust_front(other, 1) !== -1) throw new Error("the route changed after qg_eval_c");
  wasm.qg_session_free(other);
  wasm.qg_dealloc(slot, code.length);
}
wasm.qg_session_free(fixed);
// QuickJS programs have a step limit of their own, so they end even if the host never says stop.
const limited = wasm.qg_session_new(8 * 1024 * 1024);
{
  const call = (src, fn = wasm.qg_eval) => {
    const code = `${src}\0`;
    const slot = wasm.qg_alloc(code.length);
    const bytes = new Uint8Array(memory.buffer);
    for (let i = 0; i < code.length; i++) bytes[slot + i] = code.charCodeAt(i);
    let status = fn(limited, slot, code.length - 1, 0, 0);
    for (let i = 0; status === 0 && i < 100; i++) status = wasm.qg_poll(limited);
    wasm.qg_dealloc(slot, code.length);
    return `${status} ${new TextDecoder().decode(new Uint8Array(memory.buffer).subarray(wasm.qg_result_ptr(limited), wasm.qg_result_ptr(limited) + wasm.qg_result_len(limited)))}`;
  };
  const over = "2 instruction budget exceeded";
  const want = (label, got, expected) => {
    if (got !== expected) throw new Error(`step limit, ${label}: ${got}, want ${expected}`);
  };
  want("default", call("for (;;) {}"), over);
  if (wasm.qg_set_step_limit(limited, 200000) !== 0) throw new Error("could not set a step limit");
  want("next program", call("1 + 1"), "1 2");
  for (const [label, src] of [
    ["loop", "for (;;) {}"],
    ["calls", "function f() { return f.length } for (;;) f()"],
    ["not catchable", "try { for (;;) {} } catch (e) {} 1"],
    ["after await", "async function f() { await 1; for (;;) {} } f(); 1"],
    ["promise result", "async function g() { await 1; for (;;) {} } g()"],
    ["regexp", "/(a+)+b/.test('a'.repeat(40))"],
  ]) {
    want(label, call(src), over);
    want(`after ${label}`, call("1 + 1"), "1 2");
  }
  // Jobs left over are stopped too, so the next program starts clean.
  for (const [label, src] of [
    ["jobs that queue jobs", "function again() { for (var i = 0; i < 100; i++) {} Promise.resolve().then(again) } again(); 1"],
    ["jobs that requeue first", "function more() { Promise.resolve().then(more); for (;;) {} } Promise.resolve().then(more); 1"],
    ["several jobs", "for (var i = 0; i < 3; i++) Promise.resolve().then(function () { for (;;) {} }); 1"],
  ]) {
    want(label, call(src), over);
    want(`after ${label}`, call("1 + 1"), "1 2");
  }
}
wasm.qg_session_free(limited);
const eased = wasm.qg_session_new(8 * 1024 * 1024);
{
  const run = (src, fn) => {
    const code = `${src}\0`;
    const slot = wasm.qg_alloc(code.length);
    const bytes = new Uint8Array(memory.buffer);
    for (let i = 0; i < code.length; i++) bytes[slot + i] = code.charCodeAt(i);
    const status = fn(eased, slot, code.length - 1, 0, 0);
    wasm.qg_dealloc(slot, code.length);
    return status;
  };
  const loop = "for (var i = 0; i < 1e6; i++) {} i";
  wasm.qg_set_step_limit(eased, 200000);
  if (run(loop, wasm.qg_eval_c) !== 2) throw new Error("qg_eval_c ran past the step limit");
  wasm.qg_set_step_limit(eased, 0);
  if (run(loop, wasm.qg_eval) !== 1) throw new Error("a removed step limit still stopped a program");
  // Each answer from the host starts the count again.
  wasm.qg_set_step_limit(eased, 3000000);
  const waits = "async function h() { for (var r = 0; r < 4; r++) { for (var i = 0; i < 1e6; i++) {} await hostCall('ping') } return r } h()";
  let status = run(waits, wasm.qg_eval);
  for (let promise = 0; status === 0 && promise < 4; promise++) {
    wasm.qg_settle(eased, promise, 0, 0, 0, 0, 0);
    status = wasm.qg_poll(eased);
  }
  if (status !== 1) throw new Error(`settled host calls shared one step limit: ${status}`);
}
wasm.qg_session_free(eased);
// A stop holds however the script takes it: caught into a rejection, cleared, or hidden in a result.
function limitedSession(steps, megabytes = 8) {
  const session = wasm.qg_session_new(megabytes * 1024 * 1024);
  wasm.qg_set_step_limit(session, steps);
  const text = () => new TextDecoder().decode(new Uint8Array(memory.buffer).subarray(wasm.qg_result_ptr(session), wasm.qg_result_ptr(session) + wasm.qg_result_len(session)));
  const call = (src, fn = wasm.qg_eval) => {
    const code = `${src}\0`;
    const slot = wasm.qg_alloc(code.length);
    const bytes = new Uint8Array(memory.buffer);
    for (let i = 0; i < code.length; i++) bytes[slot + i] = code.charCodeAt(i);
    const status = fn(session, slot, code.length - 1, 0, 0);
    wasm.qg_dealloc(slot, code.length);
    return status;
  };
  return { session, call, result: (status) => `${status} ${text()}`, settled: (status) => {
    for (let i = 0; status === 0 && i < 20; i++) status = wasm.qg_poll(session);
    return `${status} ${text()}`;
  } };
}
for (const [label, src] of [
  ["promise executor", "function f() { return new Promise(function () { for (;;) {} }) } for (;;) f()"],
  ["async generator", "async function* g() { for (;;) {} } for (;;) g().next()"],
  ["cleared by print", "var o = { toJSON() { for (;;) {} } }; for (;;) print(o)"],
  ["then getter", "var p = { get then() { for (;;) {} } }; for (;;) Promise.resolve(p)"],
  ["iterator", "var it = { [Symbol.iterator]() { return { next() { for (;;) {} } } } }; for (;;) Promise.all(it)"],
  ["stop in the result of a job", "async function f() { await 1; return { toJSON() { for (;;) {} } } } f()"],
  ["stop caught in the result of a job", "async function f() { await 1; return { toJSON() { new Promise(function () { for (;;) {} }); return 'ok' } } } f()"],
]) {
  for (const fn of [wasm.qg_eval, wasm.qg_eval_c]) {
    const s = limitedSession(200000);
    const got = s.settled(s.call(src, fn));
    // qg_eval_c does not wait for a promise result.
    if (fn === wasm.qg_eval && got !== "2 instruction budget exceeded") throw new Error(`step limit, ${label}: ${got}`);
    wasm.qg_session_free(s.session);
  }
}
{
  const c = limitedSession(200000);
  const spent = c.result(c.call("for (;;) {}", wasm.qg_eval_c));
  if (spent !== "2 instruction budget exceeded") throw new Error(`qg_eval_c over the limit: ${spent}`);
  wasm.qg_session_free(c.session);
  // The host is still asked once the limit is passed, and after a stop in an answered program.
  // 20 checks within the limit and one from the job queue make 21; any more are the host being asked
  // past the limit.
  const s = limitedSession(200000);
  const before = interruptChecks;
  s.call("for (;;) {}");
  if (interruptChecks - before <= 21) throw new Error(`the host was not asked past the limit: ${interruptChecks - before}`);
  wasm.qg_session_free(s.session);
  const w = limitedSession(200000);
  let status = w.call("var p = hostCall('x'); new Promise(function () { for (;;) {} }); async function f() { await p; return 'ok' } f()");
  wasm.qg_settle(w.session, 0, 0, 0, 0, 0, 0);
  const got = w.settled(status);
  if (got !== "2 instruction budget exceeded") throw new Error(`a stop was forgotten at settle: ${got}`);
  wasm.qg_session_free(w.session);
  // A host that stops once, inside something the script does not wait for, is still heard while the
  // program waits.
  const u = limitedSession(0);
  interruptOnce = interruptChecks + 200;
  const started = u.call("var p = hostCall('x'); async function f() { await p } var r = f(); new Promise(function () { for (;;) {} }); r");
  if (interruptChecks < interruptOnce) throw new Error("the host was never asked to stop");
  if (started !== 0) throw new Error(`expected a waiting program: ${u.result(started)}`);
  const heard = u.result(wasm.qg_poll(u.session));
  if (heard !== "2 interrupted") throw new Error(`a waiting program kept quiet: ${heard}`);
  wasm.qg_session_free(u.session);
  // What the module writes back after a stopped program is not stopped with it.
  const m = limitedSession(200000);
  wasm.qg_set_rust_front(m.session, 1);
  m.call("let x = 1");
  m.call("x = 2; try { for (;;) { new Date() } } catch (e) {}");
  const kept = m.result(m.call("x"));
  if (kept !== "1 2") throw new Error(`a let was lost after a stopped program: ${kept}`);
  wasm.qg_session_free(m.session);
  // Script reached from inside one of the module's own snippets is stopped like any other.
  for (const [label, setup, next] of [
    ["a getter", "class Q {}; Object.defineProperty(globalThis, '__qg_lex', { configurable: true, get() { for (;;) {} }, set(v) {} }); 1", "class Q {}; x"],
    ["a setter", "class Q {}; Object.defineProperty(globalThis, '__qg_lex', { configurable: true, get() { return 1 }, set(v) { for (;;) {} } }); 1", "class Q {}; x = 2"],
    ["eval", "class Q {}; eval = function () { for (;;) {} }; 1", "let fresh = 2"],
  ]) {
    const e = limitedSession(200000);
    wasm.qg_set_rust_front(e.session, 1);
    e.call("let x = 1");
    e.call(setup);
    const checks = interruptChecks;
    e.call(next);
    if (interruptChecks === checks) throw new Error(`${label}: the host was never asked`);
    wasm.qg_session_free(e.session);
  }
  // Checks cannot be lined up to fall inside the module's snippets.
  for (const [lets, pad] of [[3, 2], [18, 3], [19, 2], [19, 3]]) {
    const b = limitedSession(200000);
    wasm.qg_set_rust_front(b.session, 1);
    b.call(Array.from({ length: lets }, (_, i) => `let v${i} = ${i}`).join("; ") + "; function f() { return 1 }");
    b.call(`class Q {}; function g() {}; for (;;) { f(); ${"g(); ".repeat(pad)}}`);
    wasm.qg_session_free(b.session);
  }
  // The module's snippets add no steps of their own to a program that is still running.
  const n = limitedSession(200000);
  wasm.qg_set_rust_front(n.session, 1);
  n.call(Array.from({ length: 2000 }, (_, i) => `let v${i} = 0`).join("; ") + "; function f() { return 1 }");
  n.call("class Q {}; var on = false; Object.defineProperty(globalThis, '__qg_lex', { get() { if (on) for (var i = 0; i < 480; i++) {} return 0 }, set(v) {} }); 1");
  n.call("class A {}; on = true; 1");
  // The next program's lets are handed over with the getter switched on.
  const free = n.result(n.call("class B {}; on = false; 1"));
  if (free !== "2 instruction budget exceeded") throw new Error(`work inside a snippet was not counted: ${free}`);
  wasm.qg_session_free(n.session);
  // Every let a stopped program changed is written back.
  const k = limitedSession(400000);
  wasm.qg_set_rust_front(k.session, 1);
  k.call(Array.from({ length: 1500 }, (_, i) => `let v${i} = 0`).join("; "));
  k.call(`class Q {}; ${Array.from({ length: 1500 }, (_, i) => `v${i} = 1`).join("; ")}; for (;;) {}`);
  const all = k.result(k.call("[v0, v900, v1499]"));
  if (all !== "1 [1,1,1]") throw new Error(`writes to lets were lost after a stop: ${all}`);
  wasm.qg_session_free(k.session);
  // Nor does one snippet reached from inside another get more. The getter calls twice,
  // so that there is more to do than the limit allows.
  const r = limitedSession(200000, 32);
  wasm.qg_set_rust_front(r.session, 1);
  r.call("let v0 = 0; let v1 = 0; function f() { v0 = v0 + 1; v1 = v1 + 1 }");
  r.call("class Q {}; var on = false; Error.stackTraceLimit = 64; Object.defineProperty(globalThis, '__qg_lex', { get() { if (on && new Error().stack.split('\\n').length < 60) { f(); f() } return 0 }, set(v) {} }); 1");
  const stopped = r.result(r.call("class R {}; on = true; f(); 1"));
  if (stopped !== "2 instruction budget exceeded") throw new Error(`nested snippets: ${stopped}`);
  wasm.qg_session_free(r.session);
  // A setter reached while the `let`s are written back can call a Rust function, which
  // writes them back again. Nothing is freed twice, and no `let` gets an older value.
  const back = limitedSession(0);
  wasm.qg_set_rust_front(back.session, 1);
  back.call('let s = "a".repeat(3); let k = 0; function f() { k = k + 1; s = s + "x"; return k }');
  const inner = back.result(back.call("class Q {}; var n = 0; Object.defineProperty(globalThis, '__qg_lex', { configurable: true, get() { return this.held }, set(v) { this.held = v; if (n++ < 3) f() } }); f(); [s, k]"));
  if (inner !== '1 ["aaaxxxx",4]') throw new Error(`lets written back from a setter: ${inner}`);
  const later = back.result(back.call("class R {}; [s, k]"));
  if (later !== '1 ["aaaxxxx",4]') throw new Error(`lets after writing back from a setter: ${later}`);
  wasm.qg_session_free(back.session);
  // A stopped qg_eval_c program leaves no jobs for the next one.
  const c2 = limitedSession(200000);
  c2.call("Promise.resolve().then(function f() { Promise.resolve().then(f) }); for (;;) {}", wasm.qg_eval_c);
  const next = c2.result(c2.call("1 + 1"));
  if (next !== "1 2") throw new Error(`qg_eval_c left jobs behind: ${next}`);
  wasm.qg_session_free(c2.session);
}
console.log("smoke ok");
