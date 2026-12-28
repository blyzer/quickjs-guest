// What the Rust engine's module promises beyond the reference. The answers come from its design, not
// from a recording: one string per line.
import { own } from "../define.mjs";
import { reenter } from "./reenter.mjs";

const add = (name, note, answer, run) => own(3, name, note, answer, run);
const OUT_OF_MEMORY = '"InternalError: out of memory"';
const BIG = "new ArrayBuffer(100000000)";

add("module/alloc, any size", "a block that cannot be had gives 0", ["alloc 2147483648 | 0", "alloc 4294967295 | 0"], (t) => {
  const g = t.guest({ session: false });
  for (const size of [0x80000000, 0xffffffff]) t.line(`alloc ${size}`, g.wasm.qg_alloc(size), "-", "", "");
});

// ---- Errors
add("error text/stack with the text inside", "the text is left out only when the stack starts with it",
  ['eval | 2 | text | "text\\nmy text: stack"'], (t) =>
    t.guest().eval("throw { toString() { return 'text' }, stack: 'my text: stack' }"));
add("set/bad JSON, a program waits", "the name is refused and the program goes on waiting", [
  'eval | 0 | undefined | "" | call@1#0("w", "{}")',
  'set_json | -1 | undefined | ""',
  'poll | 0 | undefined | ""',
  'settle#0 kind=1 | 0 | undefined | ""',
  'poll | 1 | json | "1"',
], (t) => {
  const g = t.guest();
  g.eval("hostCall('w')");
  g.json("v", "{oops");
  g.poll();
  g.settle(0, 1, "1");
  g.poll();
});

// ---- Sessions
add("sessions/a limit of its own", "a session's memory limit is not changed by making others", [
  "session_new(4096) | 0",
  'eval | 1 | json | "1000"',
  "session_new(1 MiB) | 2",
  'eval | 1 | json | "300000"',
], (t) => {
  const g = t.guest();
  t.line("session_new(4096)", g.wasm.qg_session_new(4096), "-", "", "");
  g.eval("var many = []; for (var i = 0; i < 1000; i++) many.push({ i: i }); many.length");
  t.line("session_new(1 MiB)", g.wasm.qg_session_new(1 << 20), "-", "", "");
  g.eval("new Array(300000).fill(1.5).length");
});

// The same program in each place: what the host saw before, during and after the call.
const seen = {
  host_call: ['print@1("before") ; call@1#1("trigger", "{}") ; ', ""],
  host_sync: ['print@1("before") ; ', ' ; sync@1("trigger", "", cap=0) -> 10'],
  host_print: ['print@1("before") ; print@1("trigger") ; ', ""],
  should_interrupt: ['print@1("before") ; ', ""],
};
const placed = (name) => seen[name.slice("inside ".length).split("/")[0]];
reenter("run the same session", "refused with 2; the program goes on as if nothing was asked", (g) => {
  const c = { entry: "qg_eval_c" };
  g.event(`[eval -> ${g.raw.eval("print('no')")}, eval_c -> ${g.raw.eval("print('no')", c)}, poll -> ${g.raw.poll()}, `
    + `result -> ${[g.wasm.qg_result_kind(g.s), g.wasm.qg_result_len(g.s), g.wasm.qg_result_ptr(g.s)]}]`);
}, {
  define(name, note, run) {
    const [before, after] = placed(name);
    const written = after && `${after} ; sync@1("trigger", "", cap=10) -> 10`;
    add(name, note, [
      `run | 1 | json | "\\"end\\"" | ${before}[eval -> 2, eval_c -> 2, poll -> 2, result -> 0,0,0]${written} ; print@1("after") ; print@1("job")`,
      'next | 1 | json | "\\"object\\""',
    ], run);
  },
});
reenter("free the session", "its program ends there, and no more of it runs; the session is gone", (g) => {
  g.wasm.qg_session_free(g.s);
  g.event("[freed]");
}, {
  next: ["1 + 1"],
  define(name, note, run) {
    const [before, after] = placed(name);
    add(name, note, [
      `run | 2 | text | "" | ${before}[freed]${after}`,
      'next | 2 | text | ""',
    ], run);
  },
});
add("inside should_interrupt/free the session, no step limit", "a loop with nothing else to end it, and a host that goes on answering 0", [
  'eval | 2 | text | ""',
  "heap_used | 0",
  "session_new | 1",
  'eval | 1 | json | "2"',
], (t) => {
  const g = t.guest({ steps: 0, onCheck: (h, count) => {
    if (count === 5) h.wasm.qg_session_free(h.s);
    if (count > 1000) throw new Error("still running after 1000 questions");
    return 0;
  } });
  g.eval("try { for (;;) {} } catch (e) { print('caught') } finally { print('finally') }");
  t.line("heap_used", g.wasm.qg_heap_used(), "-", "", "");
  t.line("session_new", g.wasm.qg_session_new(8 << 20), "-", "", "");
  g.eval("1 + 1");
});
add("inside host_print/free the session, in a job", "as in a program", [
  'eval | 0 | undefined | ""',
  'poll | 2 | text | "" | print@1("in a job") ; [freed]',
  'poll | 2 | text | ""',
  "heap_used | 0",
], (t) => {
  const g = t.guest({ onPrint: (h) => {
    h.wasm.qg_session_free(h.s);
    h.event("[freed]");
  } });
  g.eval("(async function () { try { await 1; print('in a job'); await 1; return 'result' } finally { print('finally') } })()");
  g.poll();
  g.poll();
  t.line("heap_used", g.wasm.qg_heap_used(), "-", "", "");
});

// ---- Stops
const NEXT = 'eval | 1 | json | "\\"next\\""';
const stopped = (label, note, src, { entry, once = false } = {}) =>
  add(`stop/${label}`, note, ['run | 2 | text | "interrupted"', NEXT], (t) => {
    const g = t.guest({ onCheck: (_g, count) => (once ? count === 60 : count > 60) ? 1 : 0 });
    let status = g.raw.eval(src, { entry });
    let trace = `${status}`;
    if (status === 0) trace += `>${g.raw.poll()}`;
    g.log("run", trace);
    g.opts.onCheck = undefined;
    g.eval("'next'");
  });
const NOT_CALLED = "the host function is not called once the program is stopped";
stopped("in the arguments of print", NOT_CALLED, "print({ toJSON() { for (;;) {} } })");
stopped("in the arguments of hostSync", NOT_CALLED, "hostSync({ toString() { for (;;) {} } })");
stopped("in the reference of hostCall", NOT_CALLED, "hostCall({ toString() { for (;;) {} } })");
stopped("in the text of a thrown value", "reported as a stop", "throw { toString() { for (;;) {} } }");
stopped("said once", "one stop is enough, and reads the same", "for (;;) {}", { once: true });
stopped("said once, qg_eval_c", "as above", "for (;;) {}", { once: true, entry: "qg_eval_c" });
stopped("jobs left behind", "are dropped, as at a step limit", "Promise.resolve().then(function () { print('left job') }); for (;;) {}");

const LATE = "var log = []; hostCall('w').then(function () { log.push('went on') });";
const late = (label, opts, src, text) =>
  add(`settle/${label}`, "a promise of a stopped program is gone: 0, and nothing happens in any later program", [
    `eval | 2 | text | ${text} | call@1#0("w", "{}")`,
    `settle#0 kind=1 | 0 | text | ${text}`,
    'eval | 1 | json | "2"',
    'eval | 1 | json | "[]"',
    'eval | 1 | json | "[]"',
  ], (t) => {
    const g = t.guest(opts);
    g.eval(src);
    g.settle(0, 1, "1");
    g.opts.onCheck = undefined;
    g.eval("1 + 1");
    g.eval("log");
    g.eval("log");
  });
late("after a stop", { onCheck: (_g, count) => (count > 20 ? 1 : 0) }, `${LATE} for (;;) {}`, '"interrupted"');
late("after a stop said once", { onCheck: (_g, count) => (count === 20 ? 1 : 0) }, `${LATE} for (;;) {}`, '"interrupted"');
late("after out of memory", { heap: 4 << 20 }, `${LATE} (function () { var a = []; for (;;) a.push(1) })()`, OUT_OF_MEMORY);
add("settle/after a step limit and a next program", "still 0 and nothing; the numbers of later host calls go on", [
  'eval | 2 | text | "instruction budget exceeded" | call@1#0("w", "{}")',
  'eval | 1 | json | "2"',
  'settle#0 kind=1 | 0 | json | "2"',
  'eval | 1 | json | "[]"',
  'eval | 1 | json | "[]" | call@1#1("w", "{}")',
], (t) => {
  const g = t.guest({ steps: 50000 });
  g.eval(`${LATE} for (;;) {}`);
  g.eval("1 + 1");
  g.settle(0, 1, "1");
  g.eval("log");
  g.eval("hostCall('w'); log");
});
// The steps start again at an answer from outside, not at one the host gives while it is asked.
for (const [label, src] of [
  ["in a loop", "for (;;) hostCall('x')"],
  ["in jobs", "(async function () { for (;;) await hostCall('x') })()"],
]) {
  add(`step limit/answers from inside a host function, ${label}`, "do not start the count again", [
    'run | 2 | text | "instruction budget exceeded"',
    'next | 1 | json | "2"',
  ], (t) => {
    let calls = 0;
    const g = t.guest({ steps: 20000, onCall: (h, id) => {
      if ((calls += 1) > 100000) throw new Error("still running after 100000 calls");
      h.raw.settle(id);
    } });
    let status = g.raw.eval(src);
    if (status === 0) status = g.raw.poll();
    g.take();
    g.log("run", status);
    g.opts.onCall = undefined;
    g.eval("1 + 1", { label: "next" });
  });
}

// ---- Memory
const memory = (label, note, src, answer, next = ["1 + 1"]) =>
  add(`out of memory/${label}`, note, answer, (t) => {
    const g = t.guest({ heap: 4 << 20, steps: 0 });
    g.run(src);
    for (const n of next) g.eval(n, { label: "next" });
  });
const AT_POLL = [`run | 0>2 | text | ${OUT_OF_MEMORY}`, 'next | 1 | json | "2"'];
memory("in a job", "fails the program that queued the job", `Promise.resolve().then(function () { ${BIG} }); 'fine'`,
  [`run | 2 | text | ${OUT_OF_MEMORY}`, 'next | 1 | json | "2"']);
memory("after an await", "is reported by the poll", `(async function () { await 1; ${BIG} })()`, AT_POLL);
memory("after an await, with a handler", "which does not run", `(async function () { await 1; ${BIG} })().then(null, function () { return 'caught' })`, AT_POLL);
const FULL = [`run | 2 | text | ${OUT_OF_MEMORY}`, 'next | 1 | json | "1"', 'next | 1 | json | "0"', 'next | 1 | json | "1000"'];
const EMPTY = ["1", "a = 0", "a = []; for (var i = 0; i < 1000; i++) a.push({}); a.length"];
memory("a global full of objects", "a small program still runs, and can give the memory back", "var a = []; try { for (;;) a.push({}) } catch (e) { 'caught' }", FULL, EMPTY);
memory("a global full of nested arrays", "as above", "var a = []; for (;;) a = [a, 1, 2, 3]", FULL, EMPTY);
add("out of memory/host calls without an answer", "their promises go with the program that made them", [
  `run | 2 | text | ${OUT_OF_MEMORY}`,
  'next | 1 | json | "2"',
  "heap_used | 0",
], (t) => {
  const g = t.guest({ steps: 0 });
  const status = g.raw.eval("for (;;) hostCall('x')");
  g.take();
  g.log("run", status);
  g.eval("1 + 1", { label: "next" });
  g.wasm.qg_session_free(g.s);
  t.line("heap_used", g.wasm.qg_heap_used(), "-", "", "");
});
