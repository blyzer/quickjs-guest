// Runs cases in a thread of their own, and sends each line as it comes.
import { parentPort, workerData } from "node:worker_threads";
import { cases } from "./cases/index.mjs";
import { Guest } from "./guest.mjs";

for (const name of workerData.names) {
  parentPort.postMessage({ start: name });
  const t = {
    module: workerData.module,
    last: null,
    guest(opts = {}) {
      return (this.last = new Guest(this, workerData.module, { ...opts }));
    },
    line(...parts) {
      parentPort.postMessage({ parts: parts.map(String) });
    },
  };
  try {
    cases.find((c) => c.name === name).run(t);
  } catch (e) {
    const how = e instanceof WebAssembly.RuntimeError ? "TRAP" : "THROWN";
    t.line("ended", how, "-", `${e.name}: ${e.message}`, t.last?.take() ?? "");
  }
  parentPort.postMessage({ end: name });
}
