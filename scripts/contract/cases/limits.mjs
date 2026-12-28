import { add, programs } from "../define.mjs";

// Stops, step limits, a full stack and a full heap.

const stopAfter = (n) => ({ onCheck: (g, count) => (count > n ? 1 : 0) });
add("stop/first check", "the host is asked before a program's jobs too: always yes means every program fails", (t) => {
  const g = t.guest({ checks: true, onCheck: () => 1 });
  g.eval("1 + 1");
  g.eval("throw 'own error'");
  g.eval("Promise.resolve(1)");
  g.poll();
});
add("stop/how often asked", "once per job and once more at the end of the jobs", (t) => {
  const g = t.guest({ checks: true });
  g.eval("1");
  g.eval("Promise.resolve().then(function () { print('j1') }); Promise.resolve().then(function () { print('j2') }); 1");
  g.eval("Promise.resolve(1)");
  g.poll();
  g.poll();
});
const NO_CATCH = "a stop cannot be caught, runs no finally, and the session goes on";
const stopped = (label, src, opts = stopAfter(60), entry = "qg_eval", note = NO_CATCH) =>
  add(`stop/${label}`, note, (t) => {
    const g = t.guest(opts);
    let status = g.raw.eval(src, { entry });
    let trace = `${status}`;
    if (status === 0) trace += `>${g.raw.poll()}`;
    g.log("run", trace);
    g.opts.onCheck = undefined;
    g.eval("print('next'); typeof left");
  });
stopped("in the program", "var left = 1; for (;;) {}");
stopped("try and finally", "try { for (;;) {} } catch (e) { print('caught') } finally { print('finally') }");
stopped("in a job", "Promise.resolve().then(function () { for (;;) {} }); 'value'");
stopped("in a promise result", "(async function () { await 1; for (;;) {} })()");
stopped("in the text of the result", "({ toJSON() { for (;;) {} } })");
stopped("in the arguments of hostCall", "try { hostCall('x', { toJSON() { for (;;) {} } }) } catch (e) { print('caught') } 'value'");
const STEPS = { steps: 200000 };
stopped("step limit, in the program", "for (;;) {}", STEPS);
stopped("step limit, try and finally", "try { for (;;) {} } catch (e) { print('caught') } finally { print('finally') }", STEPS);
stopped("step limit, in hostCall", "try { hostCall('x', { toJSON() { for (;;) {} } }) } catch (e) { print('caught') } 'value'", STEPS);
stopped("step limit, jobs left behind", "Promise.resolve().then(function () { print('left job') }); for (;;) {}", STEPS);
stopped("step limit, qg_eval_c", "for (;;) {}", STEPS, "qg_eval_c");
const stopOnce = (n) => ({ onCheck: (g, count) => (count === n ? 1 : 0) });
stopped("said once, in a promise nobody waits for", "new Promise(function () { for (;;) {} }); 'value'", stopOnce(60), "qg_eval", "a stop that ended up in a rejection still fails the program");
stopped("said once, while the program waits", "var p = hostCall('x'); var r = (async function () { await p })(); new Promise(function () { for (;;) {} }); r", stopOnce(60), "qg_eval", "a stop that ended up in a rejection fails a program that waits for the host");
stopped("in an async function, with a catch", "(async function () { for (;;) {} })().catch(function () { print('caught') }); 'value'");
// The jobs of a program that threw run after its error is written down, and may be stopped.
for (const [label, opts] of [["a stop", { onPrint: (g) => { g.stop = true; }, onCheck: (g) => (g.stop ? 1 : 0) }], ["a step limit", { steps: 50000 }]]) {
  add(`stop/${label} in the jobs of a program that threw`, "its own error is kept, and the next programs run", (t) => {
    const g = t.guest(opts);
    g.eval("Promise.resolve().then(function () { print('job'); for (;;) {} }); throw 'own ' + 'x'.repeat(1000)");
    g.poll();
    g.stop = false;
    g.opts.onPrint = undefined;
    g.eval("print('next'); 1 + 1");
    g.eval("var a = []; for (var i = 0; i < 1000; i++) a.push({ i: i }); a.length");
  });
}
add("stop/any answer but 0 stops", "1, -1 and 256", (t) => {
  for (const answer of [1, -1, 256]) {
    const g = t.guest({ onCheck: () => answer });
    g.eval("1");
  }
});
add("step limit/values", "0 removes it; it holds for later programs; answer 0. A program well under it passes, one well over fails", (t) => {
  const g = t.guest();
  for (const limit of [60000, 0, 60000]) {
    t.line(`set ${limit}`, g.wasm.qg_set_step_limit(g.s, limit), "-", "", "");
    g.eval("var i = 40000; while (--i > 0) {} 'under'");
    g.eval("var i = 40000; while (--i > 0) {} 'under'");
    g.eval("var i = 90000; while (--i > 0) {} 'over'");
  }
});
add("step limit/settle starts it afresh, poll does not", "a program that waits gets the whole limit again with each answer", (t) => {
  const part = "var i = 40000; while (--i > 0) {}";
  const g = t.guest({ steps: 60000 });
  g.eval(`(async function () { ${part}; await hostCall('a'); ${part}; return 'fits' })()`);
  g.settle(0);
  g.poll();
  g.run(`(async function () { ${part}; await 1; ${part}; return 'fits' })()`);
});
add("jobs/200,000", "199,999 jobs pass, one more is reported as interrupted", (t) => {
  const chain = (n) => `var n = 0; function more() { if (++n < ${n}) Promise.resolve().then(more) } Promise.resolve().then(more); 'done'`;
  for (const n of [199_999, 200_000, 200_001]) {
    const g = t.guest({ steps: 0 });
    g.eval(chain(n), { label: `eval ${n}` });
    g.eval("n");
    g.eval("n");
  }
});
add("jobs/200,000 before a pending result", "the same cap holds for one qg_poll", (t) => {
  const g = t.guest({ steps: 0 });
  g.eval("var n = 0; (async function () { while (n < 250000) { n++; await 1 } return n })()");
  g.poll();
  g.poll();
  g.eval("n");
});
add("jobs/150,000 at once", "queued together, not in a chain", (t) => {
  const g = t.guest({ steps: 0, heap: 128 << 20, pages: 4096 });
  g.eval("var n = 0; for (var i = 0; i < 150000; i++) Promise.resolve().then(function () { n++ }); 'queued'");
  g.eval("n");
});

// Stack and memory
const DEEP = "function down(n) { return down(n + 1) + 1 }";
programs("stack overflow", "an error the script can catch, whose text has 'stack overflow'; the session goes on", [
  ["uncaught, first line", `${DEEP} try { down(0) } catch (e) { throw String(e) }`],
  ["caught", `${DEEP} try { down(0) } catch (e) { [e.message, e instanceof Error] }`],
  ["finally runs", `${DEEP} try { down(0) } catch (e) {} finally { print('finally') } 1`],
  ["builtin callback", "function f() { return [1].map(f) } try { f() } catch (e) { e.message }"],
  ["getter", "var o = { get a() { return this.a } }; try { o.a } catch (e) { e.message }"],
  ["toJSON in the result", "function T() {} T.prototype.toJSON = function () { return { a: new T } }; new T"],
  ["in a job", `${DEEP} Promise.resolve().then(function () { try { down(0) } catch (e) { print(e.message) } }); 1`],
  ["rejection", `${DEEP} (async function () { await 1; try { down(0) } catch (e) { throw e.message } })()`],
]);
add("stack overflow/session goes on", "three times in one program, then the next program", (t) => {
  const g = t.guest();
  g.eval(`${DEEP} var c = 0; for (var i = 0; i < 3; i++) try { down(0) } catch (e) { c++ } c`);
  g.eval("1 + 1");
});
const memory = (label, note, src, next = ["1 + 1"]) =>
  add(`out of memory/${label}`, note, (t) => {
    const g = t.guest({ heap: 4 << 20, steps: 0 });
    g.run(src);
    for (const n of next) g.eval(n, { label: "next" });
  });
const BIG = "new ArrayBuffer(100000000)";
const LOCAL = "(function () { var a = []; for (;;) a.push(1) })()";
const OOM = "status 2 with 'out of memory' in the text; what the program held in locals is given back and the session goes on";
memory("one large block", OOM, BIG);
memory("a growing local array", OOM, LOCAL);
memory("a long string", OOM, "'x'.repeat(10000000)");
memory("large array", OOM, "new Array(100000000).fill(0); 1");
memory("in a promise executor", OOM, `new Promise(function () { ${BIG} })`);
memory("not caught", "no catch and no finally runs", `try { ${BIG} } catch (e) { 'caught ' + e } finally { print('finally') }`);
memory("a global that holds the memory", "small programs still run; the memory comes back when the global is cleared", "var keep = []; for (;;) keep.push(1)", ["keep = 0; 'cleared'", "var o = []; for (var i = 0; i < 1000; i++) o.push({ i }); o.length"]);
add("out of memory/cap 0", "0 means no cap", (t) => {
  const g = t.guest({ heap: 0 });
  g.eval("new Array(1000000).fill(7).length");
});
add("out of memory/repeated results", "the text of a result is given back with the next program: 50 of 500 KB pass in 4 MiB", (t) => {
  const g = t.guest({ heap: 4 << 20 });
  let failed = 0;
  for (let i = 0; i < 50; i++) if (g.raw.eval("'x'.repeat(500000)") !== 1) failed += 1;
  t.line("50 programs", `failed ${failed}`, "-", "", "");
  g.eval("1 + 1");
});
add("out of memory/repeated programs", "garbage of earlier programs is collected: 200 programs that each make 1 MB pass in 8 MiB", (t) => {
  const g = t.guest({ steps: 0 });
  let failed = 0;
  for (let i = 0; i < 200; i++) if (g.raw.eval("(function () { var a = []; for (var i = 0; i < 10000; i++) { var o = { i }; o.o = o; a.push(o) } return a.length })()") !== 1) failed += 1;
  g.log("200 programs", `failed ${failed}`);
});
