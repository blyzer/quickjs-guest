#!/usr/bin/env node
// Instantiate a module and check its heap, then what programs, limits and host functions do.
//
//   node scripts/smoke.mjs [MODULE.wasm]
//
// Without an argument it is the shipped module, fabric-guest.wasm at the root.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const path = process.argv[2] ?? join(root, "fabric-guest.wasm");
const bytes = readFileSync(path);

// The few places where the right answer depends on the engine, by the number qg_last_engine gives.
// Each engine has one answer.
const ENGINES = {
  // QuickJS. A stop inside something a program does not wait for is told by the next poll.
  2: { stoppedWhileWaiting: 0 },
  // The Rust engine. It is told at once.
  3: { stoppedWhileWaiting: 2 },
};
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
const encoder = new TextEncoder();
const decoder = new TextDecoder();
function evaluate(session, code, fn = wasm.qg_eval) {
  const text = encoder.encode(`${code}\0`);
  const slot = wasm.qg_alloc(text.length);
  new Uint8Array(memory.buffer).set(text, slot);
  const status = fn(session, slot, text.length - 1, 0, 0);
  wasm.qg_dealloc(slot, text.length);
  return { status, body: resultOf(session) };
}
function resultOf(session) {
  const size = wasm.qg_result_len(session);
  return decoder.decode(new Uint8Array(memory.buffer).subarray(wasm.qg_result_ptr(session), wasm.qg_result_ptr(session) + size));
}
function expect(code, body, status = 1, fn = wasm.qg_eval) {
  const got = evaluate(id, code, fn);
  if (got.status !== status || !(status === 1 ? got.body === body : got.body.includes(body))) {
    throw new Error(`${code}: ${got.status} ${got.body}, want ${status} ${body}`);
  }
}
// Results come back as JSON text, from both entry points.
for (const fn of [wasm.qg_eval, wasm.qg_eval_c]) {
  expect("1+2*3", "7", 1, fn);
  expect('"a\\nb"', '"a\\nb"', 1, fn);
  expect("1/0", "null", 1, fn);
  expect("void 0", "", 1, fn);
  expect("({__proto__: {a: 1}}).a", "1", 1, fn);
  expect("noSuch", "ReferenceError", 2, fn);
  expect("1--2", "SyntaxError", 2, fn);
}
const engine = wasm.qg_last_engine(id);
const answers = ENGINES[engine];
if (answers === undefined || (process.argv[2] === undefined && engine !== 2)) throw new Error(`last engine ${engine}`);
const live = wasm.qg_heap_used();
if (live === 0) {
  throw new Error("heap stayed empty while a runtime was alive");
}
// Bindings persist from one program to the next.
expect("var persisted = 40", "");
expect("persisted + 2", "42");
expect("let lexical = 1; const fixed = 2; function add(a, b) { return a + b }", "");
expect("lexical = add(lexical, fixed); lexical", "3");
expect("lexical", "3", 1, wasm.qg_eval_c);
expect("var lexical = 2", "SyntaxError", 2);
expect("function down(n) { return down(n + 1) } down(0)", "stack overflow", 2);
expect("persisted", "40");
// The host's functions, and a script's own of the same name.
expect("hostSync('ping', 'x')", '"ok:ping"');
if (syncEffects !== 1) {
  throw new Error(`host sync ran ${syncEffects} times`);
}
expect("print('a', 1)", "");
if (printEffects !== 1) throw new Error(`print ran ${printEffects} times`);
const pending = evaluate(id, "hostCall('ping')");
if (pending.status !== 0 || hostCalls !== 1) throw new Error(`hostCall ${pending.status} ${pending.body} calls ${hostCalls}`);
expect("function hostSync(a, b) { return a + b } hostSync(1, 2)", "3");
expect("function print(x) { return x + 1 } print(4)", "5");
expect("function hostCall() { return 4 } hostCall()", "4");
if (syncEffects !== 1 || printEffects !== 1 || hostCalls !== 1) throw new Error("a shadowed host function called the host");
// Values the host sets are visible to scripts.
function withText(text, use) {
  const bytes = encoder.encode(text);
  const slot = wasm.qg_alloc(bytes.length);
  new Uint8Array(memory.buffer).set(bytes, slot);
  use(slot, bytes.length);
  wasm.qg_dealloc(slot, bytes.length);
}
withText("hostNum", (name, length) => {
  if (wasm.qg_set_f64(id, name, length, 10) !== 0) throw new Error("qg_set_f64 failed");
});
withText("hostBox", (name, length) => withText('{"n":[1,2]}', (json, size) => {
  if (wasm.qg_set_json(id, name, length, json, size) !== 0) throw new Error("qg_set_json failed");
}));
expect("hostNum + hostBox.n[1]", "12");
// A promise result is polled for.
let state = evaluate(id, "Promise.resolve(42)").status;
for (let i = 0; i < 50 && state === 0; i++) state = wasm.qg_poll(id);
if (state !== 1 || resultOf(id) !== "42") throw new Error(`promise result ${state} ${resultOf(id)}`);
// The host's stop ends a loop, and the session carries on.
interruptChecks = 0;
interruptAfter = 40;
const stoppedLoop = evaluate(id, "while (true) 1");
interruptAfter = 1e15;
if (stoppedLoop.status !== 2) throw new Error(`interrupt: ${stoppedLoop.status} ${stoppedLoop.body}`);
expect("persisted == 40", "true");
// Jobs a program queued run when it ends, with no pending promise to poll.
expect("var alog = [];", "");
for (const [code, want] of [
  ["async function af() { alog.push('f1'); await 0; alog.push('f2'); await 0; alog.push('f3'); } af(); alog.push('sync'); 7", "f1,sync,f2,f3"],
  ["function ajob() { alog.push('job'); } Promise.resolve().then(ajob); alog.push('sync'); 7", "sync,job"],
  ["Promise.resolve().then(ajob); alog.push('sync'); amissing", "sync,job"],
]) {
  expect("alog = []; 0", "0");
  if (evaluate(id, code).status === 0) throw new Error(`jobs after eval left pending: ${code}`);
  expect("alog.join(',')", `"${want}"`);
}
wasm.qg_session_free(id);
const after = wasm.qg_heap_used();
if (after !== 0) {
  throw new Error(`heap leaked after session free: ${after} (was ${live})`);
}
// A job the host interrupts fails the program that queued it.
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
  // A job the host interrupts fails the program that queued it, though the async function
  // only rejects its own promise.
  const before = interruptAfter;
  interruptAfter = interruptChecks + 200;
  const stopped = ev("async function spin() { await 1; while (true) {} } spin(); 1");
  interruptAfter = before;
  if (stopped !== `2 interrupted ${engine}`) throw new Error(`interrupted job: ${stopped}`);
  if (ev("1 + 1") !== `1 2 ${engine}`) throw new Error("the session did not recover from an interrupted job");
}
wasm.qg_session_free(plain);
// A program has a step limit of its own, so they end even if the host never says stop.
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
  if (started !== answers.stoppedWhileWaiting) {
    throw new Error(`a stop while waiting: ${u.result(started)}, want status ${answers.stoppedWhileWaiting}`);
  }
  if (started === 2 && u.result(started) !== "2 interrupted") throw new Error(`a stop while waiting: ${u.result(started)}`);
  const heard = u.result(wasm.qg_poll(u.session));
  if (heard !== "2 interrupted") throw new Error(`a waiting program kept quiet: ${heard}`);
  wasm.qg_session_free(u.session);
  // A stopped qg_eval_c program leaves no jobs for the next one.
  const c2 = limitedSession(200000);
  c2.call("Promise.resolve().then(function f() { Promise.resolve().then(f) }); for (;;) {}", wasm.qg_eval_c);
  const next = c2.result(c2.call("1 + 1"));
  if (next !== "1 2") throw new Error(`qg_eval_c left jobs behind: ${next}`);
  wasm.qg_session_free(c2.session);
}
console.log("smoke ok");
