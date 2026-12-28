import { add } from "../define.mjs";
import { reenter } from "./reenter.mjs";

add("session/before a program", "kind undefined, no text, engine 0; a poll is an error", (t) => {
  const g = t.guest();
  g.log("new", g.s);
  t.line("last_engine", g.wasm.qg_last_engine(g.s), "-", "", "");
  g.poll();
  g.poll();
  g.eval("3");
  t.line("last_engine", g.wasm.qg_last_engine(g.s), "-", "", "");
});
add("session/poll again", "an ended program keeps its result; poll gives the same status", (t) => {
  const g = t.guest();
  g.eval("'r'"); g.poll(); g.poll();
  g.eval("throw 'e'"); g.poll(); g.poll();
  g.run("Promise.resolve(1)"); g.poll();
});
add("session/pending shows nothing", "kind undefined and no text while pending", (t) => {
  const g = t.guest();
  g.eval("'old'");
  g.eval("new Promise(function () {})");
  g.poll();
});
add("session/jobs of a pending program", "qg_eval runs no jobs for it, the first poll does", (t) => {
  const g = t.guest();
  g.eval("print('sync'); Promise.resolve().then(function () { print('job') })");
  g.poll();
});
add("session/eval while pending", "the first result is given up; its jobs run after the second program", (t) => {
  const g = t.guest();
  g.eval("print('one'); Promise.resolve().then(function () { print('job of one') })");
  g.eval("print('two'); Promise.resolve().then(function () { print('job of two') }); 2");
  g.poll();
});
add("session/eval while a host call waits", "the older program goes on when it is answered and the newer one is polled", (t) => {
  const g = t.guest();
  g.eval("(async function () { print('one', await hostCall('a')); return 'one' })()");
  g.eval("(async function () { print('two', await hostCall('b')); return 'two' })()");
  g.settle(0, 1, "1");
  g.poll();
  g.settle(1, 1, "2");
  g.poll();
});
add("session/failed program runs its jobs", "a throw does not drop the jobs queued before it; its own error is kept", (t) => {
  const g = t.guest();
  g.eval("Promise.resolve().then(function () { print('job') }); throw 'gone'");
  g.eval("Promise.resolve().then(function () { throw new Error('in a job') }); 'fine'");
});
add("session/bindings persist", "var, let, const, class and functions, also those a failed program made", (t) => {
  const g = t.guest();
  g.eval("var a = 1; let b = 2; const c = 3; class D {} function e() { return 5 } throw 'x'");
  g.eval("[a, b, c, typeof D, e()]");
  g.eval("let b = 9");
  g.eval("let a = 9; a");
  g.eval("c = 1");
});
add("eval_c", "as qg_eval, but a promise is not waited for: it is the JSON text {}", (t) => {
  const g = t.guest();
  const c = { entry: "qg_eval_c" };
  g.eval("Promise.resolve(1).then(print)", c);
  g.eval("hostCall('w')", c);
  g.poll();
  g.eval("throw new Error('m')", { ...c, file: "f.js" });
  t.line("last_engine", g.wasm.qg_last_engine(g.s), "-", "", "");
});
add("sessions/several", "each has its own globals, results, jobs and promise ids; the host sees which one calls", (t) => {
  const g = t.guest();
  const b = g.wasm.qg_session_new(8 << 20);
  const c = g.wasm.qg_session_new(8 << 20);
  t.line("ids", `${g.s} ${b} ${c}`, "-", "", "");
  g.eval("var x = 'a'; print(x); hostCall('a')");
  g.eval("var had = typeof x; var x = 'b'; print(had); hostCall('b')", { s: b });
  g.eval("typeof x", { s: c });
  g.settle(0, 1, '"for b"', null, b);
  g.poll(b);
  g.poll();
  g.settle(0, 1, '"for a"');
  g.poll();
  g.log("b still", "-", b);
  g.wasm.qg_session_free(b);
  g.eval("x");
  const d = g.wasm.qg_session_new(8 << 20);
  t.line("a freed id is used again", d, "-", "", "");
  g.eval("typeof x", { s: d });
  g.eval("hostCall('first'); 0", { s: d });
});
add("sessions/jobs", "a poll of one session runs no jobs of another", (t) => {
  const g = t.guest();
  const b = g.wasm.qg_session_new(8 << 20);
  g.eval("Promise.resolve().then(function () { print('job of 1') })");
  g.eval("Promise.resolve().then(function () { print('job of 2') })", { s: b });
  g.poll(b);
  g.poll();
});
add("sessions/free all", "heap_used is 0 once every session is freed, with a program and host calls still open", (t) => {
  const g = t.guest();
  const b = g.wasm.qg_session_new(8 << 20);
  g.eval("var c = {}; c.c = c; hostCall('a').then(function () { return c })");
  g.eval("new Promise(function () {})", { s: b });
  g.wasm.qg_session_free(g.s);
  g.wasm.qg_session_free(b);
  t.line("heap_used", g.wasm.qg_heap_used(), "-", "", g.take());
});
const DEAD = (t, id) => {
  const g = t.guest();
  if (id === "freed") { id = g.s; g.wasm.qg_session_free(g.s); }
  const w = g.wasm;
  g.log("result", "-", id);
  t.line("eval", g.raw.eval("print(1)", { s: id }), "-", "", g.take());
  t.line("eval_c", g.raw.eval("print(1)", { s: id, entry: "qg_eval_c" }), "-", "", g.take());
  t.line("poll", w.qg_poll(id), "-", "", g.take());
  t.line("settle", g.raw.settle(0, 1, "1", null, id), "-", "", "");
  t.line("set_json", g.raw.json("v", "1", id), "-", "", "");
  t.line("set_json bad", g.raw.json("v", "{", id), "-", "", "");
  t.line("set_f64", g.raw.f64("v", 1, id), "-", "", "");
  t.line("set_step_limit", w.qg_set_step_limit(id, 5), "-", "", "");
  t.line("last_engine", w.qg_last_engine(id), "-", "", "");
  t.line("result_ptr", w.qg_result_ptr(id), "-", "", "");
  t.line("result_len", w.qg_result_len(id), "-", "", "");
  t.line("session_free", w.qg_session_free(id) ?? "nothing", "-", "", "");
};
for (const [label, id] of [["freed", "freed"], ["0", 0], ["99", 99], ["-1", -1]]) {
  add(`no session/${label}`, "eval, eval_c and poll 2; settle, set_* -1; kind text; everything else 0", (t) => DEAD(t, id));
}

// Calls into the module from inside a host function
reenter("settle an open promise", "allowed; the continuation runs later as a job", (g) => g.event(`[settle -> ${g.raw.settle(0, 1, '"yes"')}]`));
reenter("settle with an error", "allowed", (g) => g.event(`[settle -> ${g.raw.settle(0, 3, "no", "1")}]`));
reenter("settle an unknown id", "0, nothing happens", (g) => g.event(`[settle -> ${g.raw.settle(77, 1, "1")}]`));
add("inside host_call/settle the same promise", "an answer at once: the promise is settled when hostCall returns", (t) => {
  const g = t.guest({ onCall: (h, id) => h.event(`[settle -> ${h.raw.settle(id, 1, "5")}]`) });
  g.eval("(async function () { print('got', await hostCall('a')); return hostCall('b') })()");
  g.poll();
});
add("inside host_call/refuse the same promise", "a refusal at once", (t) => {
  const g = t.guest({ onCall: (h, id) => h.event(`[settle -> ${h.raw.settle(id, 2, "no")}]`) });
  g.eval("hostCall('a').catch(function (e) { return e.message })");
  g.poll();
});
reenter("set values", "allowed; the running program sees them", (g) => g.event(`[set_json -> ${g.raw.json("given", "[1]")}, set_f64 -> ${g.raw.f64("num", 2)}]`), { after: "[given, num]" });
reenter("refused values", "bad JSON and a bad name give -1 at once, and the program does not notice", (g) =>
  g.event(`[set_json -> ${g.raw.json("v", "{oops")}, set_f64 -> ${g.raw.f64("a\0b", 1)}]`));
add("inside host_call/values and answers in order", "what the host sets and settles in one call takes effect in that order, before the call returns", (t) => {
  const g = t.guest({ onCall: (h, id) => {
    h.raw.json("v", "1");
    h.raw.settle(id, 1, '"answer"');
    h.raw.f64("v", 2);
  } });
  g.eval("var v = 0; hostCall('a').then(function (a) { print(a, v) }); print(v); v");
  g.eval("v");
});
reenter("read the result", "nothing yet: kind undefined, no text", (g) => g.inside("result", "-"));
reenter("another session", "a second session may be made, run and freed", (g) => {
  const b = g.wasm.qg_session_new(8 << 20);
  const status = g.raw.eval("'in b'", { s: b });
  g.event(`[session ${b}, eval -> ${status} ${g.text(b)}]`);
  g.wasm.qg_session_free(b);
});
// Both programs recurse to the end of the stack, the inner one from far down in the outer one.
const deep = (from, opts) =>
  add(`inside ${from}/another session, from deep in a program`, "it has a stack of its own to fill, and the outer program goes on", (t) => {
    let armed = false;
    const nest = (g) => {
      if (!armed) return;
      armed = false;
      const b = g.wasm.qg_session_new(8 << 20);
      const status = g.raw.eval("function f() { return [1].map(f) } var n = 0; for (var i = 0; i < 3; i++) try { f() } catch (e) { n++ } n", { s: b });
      g.event(`[inner -> ${status} ${g.text(b)}]`);
      g.wasm.qg_session_free(b);
    };
    const g = t.guest(opts(nest));
    g.eval("var max = 0; function m(n) { max = n; JSON.stringify({ toJSON() { m(n + 1) } }) } try { m(0) } catch (e) {} max > 10");
    armed = true;
    g.eval("function d(n) { if (n > max * 0.9) { print('deep'); for (var i = 0; i < 100000; i++) {} return 1 } return +JSON.stringify({ toJSON() { return d(n + 1) } }) } d(0)");
    g.eval("1 + 1");
  });
deep("host_print", (nest) => ({ onPrint: nest }));
deep("should_interrupt", (nest) => {
  let down = false;
  return { onPrint: () => { down = true; }, onCheck: (g) => { if (down) nest(g); return 0; } };
});
