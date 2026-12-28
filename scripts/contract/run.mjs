// Runs cases on a module. Each case has an instance of its own, in a worker: one that traps, or does
// not come back, ends alone.
import { Worker } from "node:worker_threads";

const PATIENCE_MS = 60_000;

// What is each engine's own is left out: the lines of a stack, and the words after the name of an error,
// unless they are the script's or part of the contract.
const loosen = (text) =>
  text
    .replace(/(?:\\+n)? {4}at (?:(?!\\+n|")(?:\\.|.))*/g, "")
    .replace(/(?:\\+n)+(?=\\*")/g, "")
    .replace(/((?:Type|Range|Syntax|Reference)Error): (?!stack overflow|own words)(?:(?!\\+n|\\*")(?:\\.|.))*/g, "$1: ~");

// One observation: operation | status | kind | text | what the host was asked. Empty ends are left out.
const lineOf = (parts) => {
  const kept = parts.map(loosen);
  while (kept.at(-1) === "" || kept.at(-1) === "-") kept.pop();
  return kept.join(" | ");
};

// name -> lines, for each of the names.
export async function run(module, names) {
  const answers = new Map(names.map((name) => [name, []]));
  let left = names;
  while (left.length > 0) {
    left = await new Promise((done) => {
      const worker = new Worker(new URL("./worker.mjs", import.meta.url), { workerData: { module, names: left } });
      let current = left[0];
      let timer;
      const giveUp = (how, text) => {
        clearTimeout(timer);
        answers.get(current).push(lineOf(["ended", how, "-", text]));
        worker.terminate();
        done(left.slice(left.indexOf(current) + 1));
      };
      const wait = () => {
        clearTimeout(timer);
        timer = setTimeout(() => giveUp("HANG", `no answer in ${PATIENCE_MS / 1000} s`), PATIENCE_MS);
      };
      wait();
      worker.on("message", (m) => {
        wait();
        if (m.start) current = m.start;
        else if (m.parts) answers.get(current).push(lineOf(m.parts));
        else if (m.end === left.at(-1)) {
          clearTimeout(timer);
          done([]);
        }
      });
      worker.on("error", (e) => giveUp("DIED", e.message));
    });
  }
  return answers;
}

// The number of the engine in a module: what qg_last_engine says after a program.
export function engineOf(module) {
  const memory = new WebAssembly.Memory({ initial: 64, maximum: 256 });
  const none = () => 0;
  const { exports: wasm } = new WebAssembly.Instance(module, {
    env: { memory, qg_host_call: none, qg_host_sync: none, qg_host_print: none, qg_should_interrupt: none, qg_now_us: none },
  });
  const session = wasm.qg_session_new(4 << 20);
  wasm.qg_eval(session, 0, 0, 0, 0);
  return wasm.qg_last_engine(session);
}
