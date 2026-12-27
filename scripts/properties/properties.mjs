// Properties of the shipped module's limits and host boundary, tried on generated programs. The seed
// is fixed, so a run repeats; set FC_SEED and FC_RUNS to search further, on your own machine.
// Programs run on QuickJS, the default. Build the module first: scripts/build-wasm.sh
import { readFileSync } from "node:fs";
import * as fc from "fast-check";

const module_ = await WebAssembly.compile(readFileSync(new URL("../../fabric-guest.wasm", import.meta.url)));
const encoder = new TextEncoder();
const decoder = new TextDecoder();

// One module instance and session, with a host that records what it is asked and says stop on cue.
async function guest({ steps, stopAt = Infinity, stopOnce = 0, megabytes = 16, rustFront = false }) {
  const memory = new WebAssembly.Memory({ initial: 64, maximum: 1024 });
  const host = { checks: 0, calls: [], stopAt, stopOnce, deadline: Infinity };
  const instance = await WebAssembly.instantiate(module_, {
    env: {
      memory,
      qg_host_call(_session, promise) {
        host.calls.push(promise);
      },
      qg_host_sync: () => 0,
      qg_host_print() {},
      qg_should_interrupt() {
        host.checks += 1;
        // A safety net for this test: a program still running long after it should have ended is thrown
        // out of the module, so that the failure is reported. The instance is not used again.
        if (Date.now() > host.deadline) throw new Error("still running after 20 s");
        return host.checks >= host.stopAt || host.checks === host.stopOnce ? 1 : 0;
      },
      qg_now_us: () => Date.now() * 1000,
    },
  });
  const wasm = instance.exports;
  const session = wasm.qg_session_new(megabytes * 1024 * 1024);
  if (session === 0) throw new Error("no session");
  if (steps !== undefined) wasm.qg_set_step_limit(session, steps);
  if (rustFront) wasm.qg_set_rust_front(session, 1);

  const withText = (text, use) => {
    const bytes = encoder.encode(`${text}\0`);
    const ptr = wasm.qg_alloc(bytes.length);
    new Uint8Array(memory.buffer).set(bytes, ptr);
    const answer = use(ptr, bytes.length - 1);
    wasm.qg_dealloc(ptr, bytes.length);
    return answer;
  };
  const body = () => {
    const ptr = wasm.qg_result_ptr(session);
    return decoder.decode(new Uint8Array(memory.buffer).slice(ptr, ptr + wasm.qg_result_len(session)));
  };
  // Run a program to its end: poll a pending one, and answer its host calls.
  const run = (source, entry = "qg_eval", answers = true) => {
    host.deadline = Date.now() + 20_000;
    let status = withText(source, (ptr, len) => wasm[entry](session, ptr, len, 0, 0));
    for (let turn = 0; status === 0 && turn < 50; turn++) {
      const promise = answers ? host.calls.shift() : undefined;
      status = promise === undefined ? wasm.qg_poll(session) : wasm.qg_settle(session, promise, 0, 0, 0, 0, 0);
    }
    return { status, body: body() };
  };
  const setJson = (name, value) =>
    withText(name, (namePtr, nameLen) =>
      withText(JSON.stringify(value), (ptr, len) => wasm.qg_set_json(session, namePtr, nameLen, ptr, len)));
  return { host, run, setJson, lastEngine: () => wasm.qg_last_engine(session) };
}

// Program fragments. Each takes script steps wherever it loops, so the step limit can see it; some
// built-ins are not counted, and none of those are used.
const count = fc.integer({ min: 1, max: 2000 });
const forever = fc.constantFrom("for (;;) {}", "while (true) { Math.abs(1) }", "for (;;) { [1].map((x) => x) }");
const work = fc.oneof(
  count.map((n) => `for (var i = 0; i < ${n}; i++) {}`),
  count.map((n) => `for (var i = 0; i < ${n}; i++) { total += [i].length }`),
  forever,
);
// Places where script runs that the program does not call directly, or whose errors are kept.
const place = fc.constantFrom(
  (body) => body,
  (body) => `try { ${body} } catch (e) {} finally { total += 1 }`,
  (body) => `new Promise(function () { ${body} })`,
  (body) => `Promise.resolve().then(function () { ${body} })`,
  (body) => `(async function () { ${body} })()`,
  (body) => `(async function () { await 1; ${body} })()`,
  (body) => `(async function* () { ${body} })().next()`,
  (body) => `Promise.resolve({ get then() { ${body} } })`,
  (body) => `JSON.stringify({ toJSON() { ${body} } })`,
  (body) => `[1, 2].forEach(function () { ${body} })`,
  (body) => `Array.from({ [Symbol.iterator]() { return { next() { ${body}; return { done: true } } } } })`,
  (body) => `(async function () { await hostCall("x"); ${body} })()`,
);
const statement = fc.tuple(place, work).map(([wrap, body]) => `${wrap(body)};`);
const nested = fc.tuple(place, place, work).map(([outer, inner, body]) => `${outer(`${inner(body)};`)};`);
const result = fc.constantFrom("total", "'done'", "({ toJSON() { return total } })", "Promise.resolve(total)");
const program = fc
  .tuple(fc.array(fc.oneof(statement, nested), { minLength: 1, maxLength: 4 }), result)
  .map(([statements, last]) => `var total = 0;\n${statements.join("\n")}\n${last}`);

// A result that runs an endless loop while it is turned into text, and keeps quiet about it.
const sly = fc.constantFrom(
  "({ toJSON() { new Promise(function () { for (;;) {} }); return 1 } })",
  "(async function () { await 1; return { toJSON() { new Promise(function () { for (;;) {} }); return 1 } } })()",
);
// A program in which an endless loop does run, somewhere. Places that wait for the host are left out:
// a program that answers at once is never settled, and what follows the call does not run.
const runs = place.filter((wrap) => !wrap("").includes("hostCall"));
const ran = fc.tuple(runs, work).map(([wrap, body]) => `${wrap(body)};`);
const endless = fc.oneof(
  fc
    .tuple(fc.array(ran, { maxLength: 2 }), runs, fc.option(runs), forever, result)
    .map(([before, outer, inner, body, last]) =>
      `var total = 0;\n${before.join("\n")}\n${outer(inner ? `${inner(body)};` : body)};\n${last}`),
  sly.map((last) => `var total = 0;\n${last}`),
  // A job that queues itself again before it starts its loop.
  fc.constant("var total = 0;\nPromise.resolve().then(function more() { Promise.resolve().then(more); for (;;) {} });\n1"),
  // Keeps catching the stop into a rejection and starting again.
  fc.constantFrom(
    "for (;;) new Promise(function () { for (;;) {} })",
    "for (;;) (async function () { for (;;) {} })()",
    "for (;;) Promise.resolve({ get then() { for (;;) {} } })",
  ),
);
const limit = fc.integer({ min: 1, max: 40 }).map((n) => n * 10_000);
const entry = fc.constantFrom("qg_eval", "qg_eval_c");

// One turn of this loop is one step.
const turns = (n) => `var i = ${n}; while (--i > 0) {}`;
// Limits large enough that a margin of a few polls is small beside them.
const wide = fc.integer({ min: 6, max: 40 }).map((n) => n * 10_000);
const margin = fc.integer({ min: 0, max: 20_000 });

function usable(g, after, source = "1 + 1", entry = "qg_eval", want = "2") {
  const next = g.run(source, entry);
  if (next.status !== 1 || next.body !== want) throw new Error(`${after}, the next program gave ${next.status} ${next.body}`);
}

const properties = {
  "every program ends, and the session still works": fc.asyncProperty(program, limit, entry, async (source, steps, fn) => {
    const g = await guest({ steps });
    const { status, body } = g.run(source, fn);
    // qg_eval_c answers at once, and leaves a promise as it is.
    if (status !== 1 && status !== 2) throw new Error(`status ${status} ${body}`);
    g.host.calls.length = 0;
    usable(g, "after it");
  }),
  // The limit is met near where it is set: not before it, and not far past it.
  "a program fits under the limit, and not far over it": fc.asyncProperty(wide, margin, entry, async (steps, by, fn) => {
    const under = (await guest({ steps })).run(`${turns(steps - by)}; 1`, fn);
    if (under.status !== 1) throw new Error(`${steps - by} turns: ${under.status} ${under.body}`);
    const over = (await guest({ steps })).run(`${turns(steps + 20_000 + by)}; 1`, fn);
    if (over.status !== 2) throw new Error(`${steps + 20_000 + by} turns: ${over.status} ${over.body}`);
  }),
  "each settled host call starts the steps afresh": fc.asyncProperty(wide, fc.integer({ min: 1, max: 4 }), async (steps, calls) => {
    const part = turns(Math.floor(steps * 0.7));
    const g = await guest({ steps });
    const got = g.run(`(async function () { ${`${part}; await hostCall("x"); `.repeat(calls)}${part}; return 1 })()`);
    if (got.status !== 1) throw new Error(`${got.status} ${got.body}`);
  }),
  // A chain of jobs longer than the module runs for one program is reported, not passed off as finished.
  // Every size is tried each time, so this needs one run.
  "too many jobs are reported": fc.asyncProperty(fc.constant([1, 1000, 199_999, 200_000, 250_000]), async (sizes) => {
    for (const jobs of sizes) {
      const g = await guest({ steps: 0 });
      const got = g.run(`var n = 0; function more() { if (++n < ${jobs}) Promise.resolve().then(more) } Promise.resolve().then(more); 1`);
      const want = jobs < 200_000 ? "1 1" : "2 interrupted";
      if (`${got.status} ${got.body}` !== want) throw new Error(`${jobs} jobs: ${got.status} ${got.body}`);
    }
  }),
  "an endless loop anywhere is reported": fc.asyncProperty(endless, limit, entry, entry, async (source, steps, fn, then) => {
    // qg_eval_c leaves a promise as it is, so a result that loops only once it settles never runs there.
    fc.pre(fn === "qg_eval" || !source.includes("await 1; return { toJSON"));
    const g = await guest({ steps });
    const { status, body } = g.run(source, fn);
    if (status !== 2 || body !== "instruction budget exceeded") throw new Error(`${status} ${body}`);
    // The host is asked once for every 10,000 steps, once more past the limit and once for the jobs.
    if (g.host.checks < steps / 10_000 + 2) throw new Error(`asked only ${g.host.checks} times`);
    // The next program starts with its steps afresh: it needs half of them.
    usable(g, "after it", `${turns(steps / 2)}; 1 + 1`, then);
  }),
  "a success under a limit is the answer without one": fc.asyncProperty(program, limit, async (source, steps) => {
    const bound = (await guest({ steps })).run(source);
    if (bound.status !== 1) return;
    const free = (await guest({ steps: 0, stopAt: 2000 })).run(source);
    if (free.status !== 1 || free.body !== bound.body) {
      throw new Error(`under the limit ${bound.body}, without it ${free.status} ${free.body}`);
    }
  }),
  // With the Rust front end, what a stopped program wrote to its `let`s is handed back to them.
  "a stopped program's writes are kept": fc.asyncProperty(fc.integer({ min: 1, max: 1500 }), async (count) => {
    const g = await guest({ steps: 400_000, rustFront: true });
    const names = Array.from({ length: count }, (_, i) => `v${i}`);
    g.run(names.map((v) => `let ${v} = 0`).join("; "));
    // Without the front end there is nothing to hand back, and the check below would prove nothing.
    if (g.lastEngine() !== 1) throw new Error("the Rust front end did not run");
    // The class sends this program to QuickJS.
    const stopped = g.run(`class Q {}; ${names.map((v) => `${v} = 1`).join("; ")}; for (;;) {}`);
    if (stopped.body !== "instruction budget exceeded") throw new Error(`${stopped.status} ${stopped.body}`);
    usable(g, `after a stop with ${count} lets`, `[${names[0]}, ${names[count >> 1]}, ${names[count - 1]}]`, "qg_eval", "[1,1,1]");
  }),
  "a host that says stop is obeyed": fc.asyncProperty(program, fc.integer({ min: 1, max: 30 }), async (source, stopAt) => {
    const g = await guest({ steps: 0, stopAt });
    const { status, body } = g.run(source);
    // Asked often enough to have said stop, the program must not report a result.
    if (g.host.checks >= stopAt && status === 1) throw new Error(`stopped at check ${stopAt}, yet it gave ${body}`);
  }),
  "a stop is reported while the program waits": fc.asyncProperty(fc.integer({ min: 2, max: 40 }), forever, async (at, body) => {
    // The host says stop once, inside something nothing waits for; the program then waits on the host.
    const g = await guest({ steps: 0, stopOnce: at });
    const source = `var p = hostCall("x"); var r = (async function () { await p })(); new Promise(function () { ${body} }); r`;
    const got = g.run(source, "qg_eval", false);
    if (got.status !== 2 || got.body !== "interrupted") throw new Error(`${got.status} ${got.body}`);
  }),
  // Any string, not only printable ASCII.
  "a value set by the host reads back the same": fc.asyncProperty(fc.jsonValue({ stringUnit: "binary" }), async (value) => {
    const g = await guest({});
    if (g.setJson("given", value) !== 0) throw new Error("qg_set_json refused it");
    const { status, body } = g.run("JSON.stringify(given)");
    if (status !== 1) throw new Error(`${status} ${body}`);
    // The result is the text of the string JSON.stringify made.
    const back = JSON.parse(JSON.parse(body));
    const want = JSON.parse(JSON.stringify(value));
    if (JSON.stringify(back) !== JSON.stringify(want)) throw new Error(`got ${JSON.stringify(back)}`);
  }),
};

const seed = Number(process.env.FC_SEED ?? 0x71);
const numRuns = Number(process.env.FC_RUNS ?? 100);
// A property that draws from a few slow cases needs no more runs than this.
const atMost = { "too many jobs are reported": 1 };
let failed = 0;
for (const [name, property] of Object.entries(properties)) {
  const started = Date.now();
  const runs = Math.min(numRuns, atMost[name] ?? Infinity);
  try {
    await fc.assert(property, { seed, numRuns: runs });
    console.log(`ok   ${name} (${runs} runs, ${Date.now() - started} ms)`);
  } catch (error) {
    failed += 1;
    console.log(`FAIL ${name}\n${error.message}\n${error.cause?.message ?? ""}`);
  }
}
process.exit(failed ? 1 : 0);
