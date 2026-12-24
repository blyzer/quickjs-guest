// Differential runner for module programs: the engine's wasm32 build against Node's own modules, since
// the QuickJS build here takes no modules. Cases are in the text form of `vm::steps` (`//@@ ...`).
//
//   node --experimental-vm-modules tools/diff-modules.mjs [file.js ...]     default: corpus/modules
//
// The result of a case is that of its last step, or of the first that fails: errors compare by class.
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const probePath = join(root, "probe/target/wasm32-unknown-unknown/release/fabric_engine_probe.wasm");
process.on("unhandledRejection", () => {});

// --- the text form ------------------------------------------------------------------------------
function parse(text) {
  const modules = new Map(), aliases = new Map(), steps = [];
  let head = "", lines = [], first = true;
  const flush = (more) => {
    const body = lines.join("\n"), [kind, a, b] = head.trim().split(/\s+/);
    lines = [];
    if (kind === "module") modules.set(a, body);
    else if (kind === "alias") aliases.set(a, b);
    else if (kind === "run") steps.push({ run: a });
    else if (!(first && body === "" && more)) steps.push({ script: body });
    first = false;
  };
  for (const line of text.split("\n")) {
    if (/^\/\/@@( |$)/.test(line)) {
      flush(true);
      head = line.slice(4);
    } else lines.push(line);
  }
  flush(false);
  return { modules, aliases, steps };
}

// --- Node ---------------------------------------------------------------------------------------
function resolve(from, spec) {
  if (!/^\.\.?\//.test(spec)) return spec;
  const parts = from.split("/").slice(0, -1);
  for (const p of spec.split("/")) {
    if (p === ".") continue;
    if (p !== "..") parts.push(p);
    else if (["", ".", "..", undefined].includes(parts.pop())) return null;
  }
  return parts.join("/");
}
const settle = async () => {
  for (let i = 0; i < 20; i++) await new Promise(setImmediate);
};
async function node(text) {
  const { modules, aliases, steps } = parse(text);
  const context = vm.createContext({});
  const own = vm.runInContext("({ TypeError, SyntaxError })", context);
  const loaded = new Map();
  const load = (from, spec, attributes = {}) => {
    const keys = Object.keys(attributes);
    if (keys.some((k) => k !== "type")) throw new own.SyntaxError("attribute");
    if (keys.length && attributes.type !== "json") throw new own.TypeError("type");
    let key = resolve(from, spec);
    if (key === spec) key = aliases.get(key) ?? key;
    if (key === null || !modules.has(key)) throw new own.TypeError("Cannot find module");
    if (key.endsWith(".json") !== (keys.length === 1)) throw new own.TypeError("type");
    if (loaded.has(key)) {
      const { module, failed } = loaded.get(key);
      if (failed) throw failed.error;
      return module;
    }
    let m;
    try {
      if (keys.length) {
        const value = vm.runInContext("JSON.parse", context)(modules.get(key));
        m = new vm.SyntheticModule(["default"], () => m.setExport("default", value), { context, identifier: key });
      } else {
        m = new vm.SourceTextModule(modules.get(key), {
          context,
          identifier: key,
          importModuleDynamically: (s, _, a) => dynamic(key, s, a),
        });
      }
    } catch (error) {
      loaded.set(key, { failed: { error } });
      throw error;
    }
    loaded.set(key, { module: m });
    return m;
  };
  const link = (m) => (m.status === "unlinked" ? m.link((s, from, e) => load(from.identifier, s, e.attributes)) : 0);
  // One graph is linked at a time: Node's linking takes jobs, and two that share a module would meet. So
  // cases must not count jobs around an import().
  let linking = Promise.resolve();
  const dynamic = async (from, spec, attributes) => {
    const m = load(from, spec, attributes);
    linking = linking.then(() => link(m)).then(() => ({ done: m.evaluate() }), (error) => ({ error }));
    const r = await linking;
    if (r.error) throw r.error;
    await r.done;
    return m;
  };
  let value;
  for (const s of steps) {
    try {
      value = "";
      if (s.run === undefined) {
        const script = new vm.Script(s.script, { importModuleDynamically: (x, _, a) => dynamic("", x, a) });
        value = script.runInContext(context);
        value = typeof value === "string" ? JSON.stringify(value) : String(value);
      } else {
        const m = load("", s.run);
        await link(m);
        let done = "pending";
        m.evaluate().then(() => (done = null), (error) => (done = { error }));
        await settle();
        if (done === "pending") return "pending";
        if (done) throw done.error;
      }
      await settle();
    } catch (e) {
      const isError = Object.prototype.toString.call(e) === "[object Error]";
      return isError ? `error:${e.name}` : `thrown:${String(e)}`;
    }
  }
  return `ok:${value}`;
}

// --- the engine ---------------------------------------------------------------------------------
const instance = await WebAssembly.instantiate(await WebAssembly.compile(readFileSync(probePath)), {});
function engine(code) {
  const w = instance.exports, bytes = new TextEncoder().encode(code);
  const ptr = w.probe_alloc(bytes.length);
  new Uint8Array(w.memory.buffer).set(bytes, ptr);
  const status = w.probe_run(ptr, bytes.length, 5e8, 64 * 1024 * 1024);
  w.probe_free(ptr, bytes.length);
  const at = w.probe_text_ptr();
  const text = new TextDecoder().decode(new Uint8Array(w.memory.buffer).subarray(at, at + w.probe_text_len()));
  if (status === 0) return `ok:${text}`;
  if (status === 1) return text.startsWith("Uncaught: ") ? `thrown:${text.slice(10)}` : `error:${text.split(":")[0]}`;
  if (status === 4) return "pending";
  return `${status === 2 ? "unsupported" : "trap"}: ${text}`;
}

// --- cases --------------------------------------------------------------------------------------
const dir = join(root, "corpus/modules");
const files = process.argv.slice(2);
if (!files.length) files.push(...readdirSync(dir).filter((f) => f.endsWith(".js")).sort().map((f) => join(dir, f)));
let agree = 0, unsupported = 0, mismatch = 0;
for (const f of files) {
  for (const part of readFileSync(f, "utf8").split(/^\/\/\/\/ /m).slice(1)) {
    const name = part.slice(0, part.indexOf("\n")), code = part.slice(name.length + 1).replace(/\n+$/, "");
    const mine = engine(code), theirs = await node(code);
    if (mine === theirs) agree++;
    else if (mine.startsWith("unsupported")) {
      unsupported++;
      console.log(`unsupported  ${name}: ${mine}`);
    } else {
      mismatch++;
      console.log(`MISMATCH  ${name}\n  node:   ${theirs}\n  engine: ${mine}`);
    }
  }
}
console.log(`\n${agree + unsupported + mismatch} cases: ${agree} agree, ${unsupported} unsupported, ${mismatch} mismatch`);
process.exit(mismatch || !agree ? 1 : 0);
