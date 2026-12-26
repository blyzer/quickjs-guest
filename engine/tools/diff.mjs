#!/usr/bin/env node
// Differential runner: run every case on QuickJS (the oracle) and on the new
// engine (wasm32 build), and compare. QuickJS is a development-time oracle
// only; nothing here ships.
//
//   node tools/diff.mjs [--matrix] [--verbose] [file-or-dir ...]
//
// Case files hold programs separated by lines starting with "//// name". With no
// file argument every file in the committed corpus directory (corpus/) is used. --matrix adds a
// generated operator-by-operand table. A case the engine reports as unsupported
// is counted, not failed; a case where they disagree is a mismatch and the exit
// status is 1.
//
// A case where the engine stops on a resource limit (fuel or memory) is a failure too, unless its name ends in
// `[expect: limit]`: that marks a case the engine is meant to cut off where QuickJS runs on (catastrophic
// regexp backtracking). Such a case must stop; if it finishes, the marker has gone stale and that fails.

import { readFileSync, readdirSync, statSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const engineRoot = dirname(here);
const repoRoot = dirname(engineRoot);
const argv = process.argv.slice(2);
const verbose = argv.includes("--verbose");
const matrix = argv.includes("--matrix");
const targets = argv.filter((a) => !a.startsWith("--"));

const oraclePath = join(repoRoot, "fabric-guest.wasm");
const probePath = join(engineRoot, "probe/target/wasm32-unknown-unknown/release/fabric_engine_probe.wasm");
for (const p of [oraclePath, probePath]) {
  if (!existsSync(p)) {
    console.error(`missing ${p}`);
    process.exit(2);
  }
}

// --- oracle: QuickJS in the shipped module, QuickJS-only path ------------------------
const oracleModule = await WebAssembly.compile(readFileSync(oraclePath));
async function oracleSession() {
  const memory = new WebAssembly.Memory({ initial: 64, maximum: 1024 });
  const instance = await WebAssembly.instantiate(oracleModule, {
    env: {
      memory,
      qg_host_call() {},
      qg_host_sync() { return 0; },
      qg_host_print() {},
      qg_should_interrupt() { return 0; },
      qg_now_us() { return 0; },
    },
  });
  const w = instance.exports;
  const id = w.qg_session_new(64 * 1024 * 1024);
  w.qg_set_step_limit?.(id, 0);
  const evalOne = (code) => {
    const bytes = new TextEncoder().encode(code + "\0");
    const slot = w.qg_alloc(bytes.length);
    new Uint8Array(memory.buffer).set(bytes, slot);
    const status = w.qg_eval_c(id, slot, bytes.length - 1, 0, 0);
    w.qg_dealloc(slot, bytes.length);
    const n = w.qg_result_len(id);
    const body = new TextDecoder().decode(new Uint8Array(memory.buffer).subarray(w.qg_result_ptr(id), w.qg_result_ptr(id) + n));
    return { ok: status === 1, text: body };
  };
  // A line `//@@` splits a program into steps evaluated one after another in one session; the jobs
  // of each finish before the next starts. The result is that of the last step.
  return (code) => {
    let r;
    for (const step of code.split("\n//@@\n")) {
      r = evalOne(step);
      if (!r.ok) break;
    }
    return r;
  };
}

// Programs in the async corpora end in a promise (or an ordinary value) and are judged by what that
// settles with once the job queue has drained. Each becomes two steps (`//@@`, run on both sides): the
// first runs the program and records what its last expression settles with, the second reads it.
const DECLARATION = /^(var|let|const|function|class|for|while|if|try|throw|do|switch|return|async\s+function)\b/;
function lastStatementStart(code) {
  let depth = 0, boundary = 0, quote = null, i = 0;
  const n = code.length;
  const rest = (k) => code.slice(k).replace(/^(\s|\/\/[^\n]*|\/\*[\s\S]*?\*\/)*/, "");
  while (i < n) {
    const ch = code[i];
    if (quote) {
      if (ch === "\\") i++;
      else if (ch === quote) quote = null;
    } else if (ch === "'" || ch === '"' || ch === "`") quote = ch;
    else if (ch === "/" && code[i + 1] === "/") { while (i < n && code[i] !== "\n") i++; continue; }
    else if (ch === "/" && code[i + 1] === "*") { i = code.indexOf("*/", i + 2); if (i < 0) break; i++; }
    else if ("([{".includes(ch)) depth++;
    else if (")]}".includes(ch)) {
      depth--;
      if (ch === "}" && depth === 0 && !/^(else|catch|finally|while|[),.;:?])/.test(rest(i + 1))) boundary = i + 1;
    } else if (ch === ";" && depth === 0) boundary = i + 1;
    i++;
  }
  return boundary;
}
function toSteps(code) {
  if (/\n\/\/@@\n/.test(code)) return code;
  const b = lastStatementStart(code);
  const pre = code.slice(0, b), last = code.slice(b).trim().replace(/;$/, "");
  if (last === "" || DECLARATION.test(last)) return code;
  const first =
    "var __ok, __v;\n" + pre + "\n" +
    "Promise.resolve(" + last + ").then(function (v) { __ok = true; __v = v; }, function (e) { __ok = false; __v = e; });";
  const second = "if (__ok === undefined) { throw new Error('pending'); }\nif (!__ok) { throw __v; }\n__v";
  return first + "\n//@@\n" + second;
}

// --- engine under test --------------------------------------------------------------------
const probeModule = await WebAssembly.compile(readFileSync(probePath));
const probeInstance = await WebAssembly.instantiate(probeModule, {});
function engine(code) {
  const w = probeInstance.exports;
  const bytes = new TextEncoder().encode(code);
  const ptr = w.probe_alloc(bytes.length);
  new Uint8Array(w.memory.buffer).set(bytes, ptr);
  const status = w.probe_run(ptr, bytes.length, 5e8, 64 * 1024 * 1024);
  w.probe_free(ptr, bytes.length);
  const text = new TextDecoder().decode(new Uint8Array(w.memory.buffer).subarray(w.probe_text_ptr(), w.probe_text_ptr() + w.probe_text_len()));
  return { status, text };
}

// Errors compare by class; a thrown non-error compares by its text.
function oracleKey(r) {
  if (r.ok) return `ok:${r.text}`;
  const m = /^(\w*Error): /.exec(r.text);
  return m ? `error:${m[1]}` : `thrown:${r.text.split("\n")[0]}`;
}
function engineKey(r) {
  if (r.status === 0) return `ok:${r.text}`;
  if (r.status === 1) {
    if (r.text.startsWith("Uncaught: ")) return `thrown:${r.text.slice(10)}`;
    return `error:${r.text.split(":")[0]}`;
  }
  return null;
}

// --- cases --------------------------------------------------------------------------------------
const EXPECT_LIMIT = /\[expect: limit\]\s*$/;
function readCases(path) {
  const st = statSync(path);
  if (st.isDirectory()) {
    return readdirSync(path).filter((f) => f.endsWith(".js")).sort().flatMap((f) => readCases(join(path, f)));
  }
  const text = readFileSync(path, "utf8");
  // See `toSteps`: the async corpora are judged by what their last expression settles with.
  const awaits = /(^|\/)(async|promises-extra)[^/]*\.js$/.test(path);
  if (!/^\/\/\/\/ /m.test(text)) return [{ name: path, code: awaits ? toSteps(text) : text, stateful: true }];
  const out = [];
  let name = null;
  let lines = [];
  const flush = () => {
    if (name !== null) {
      out.push({
        name,
        code: ((c) => (awaits ? toSteps(c) : c))(lines.join("\n").replace(/\n+$/, "")),
        stateful: true,
        expectLimit: EXPECT_LIMIT.test(name),
      });
    }
  };
  for (const line of text.split("\n")) {
    const m = /^\/\/\/\/ (.*)$/.exec(line);
    if (m) {
      flush();
      name = m[1];
      lines = [];
    } else {
      lines.push(line);
    }
  }
  flush();
  return out;
}

let cases = [];
for (const t of targets.length ? targets : [join(engineRoot, "corpus")]) cases.push(...readCases(t));

if (matrix) {
  const operands = ["0", "-0", "1", "-1", "1.5", "0.1", "1e21", "'0'", "'1'", "''", "' '", "'a'", "'1.5'", "'0x10'", "'1e3'", "'Infinity'", "null", "undefined", "true", "false", "(0/0)", "(1/0)", "({})"];
  const ops = ["+", "-", "*", "/", "%", "<", ">", "<=", ">=", "==", "!=", "===", "!==", "&&", "||"];
  for (const a of operands) for (const b of operands) for (const op of ops) cases.push({ name: `${a} ${op} ${b}`, code: `${a} ${op} ${b}`, stateful: false });
  for (const a of operands) for (const op of ["!", "-", "+", "typeof "]) cases.push({ name: `${op}${a}`, code: `${op}${a}`, stateful: false });
  for (const a of operands) cases.push({ name: `String key ${a}`, code: `var o = {}; o[${a}] = 1; o`, stateful: true });
}

let agree = 0, unsupported = 0, mismatch = 0, trapped = 0, expectedStops = 0;
const reasons = new Map();
let shared = await oracleSession();
for (const c of cases) {
  const session = c.stateful ? await oracleSession() : shared;
  const oracle = session(c.code);
  const mine = engine(c.code);
  if (mine.status === 2 && c.expectLimit) {
    // Declared to be cut off, and now not run at all: the marker no longer says what the case does.
    mismatch++;
    console.log(`MISMATCH  ${c.name}\n  marked [expect: limit] but the engine reports it unsupported: ${mine.text}`);
    continue;
  }
  if (mine.status === 2) {
    unsupported++;
    reasons.set(mine.text, (reasons.get(mine.text) ?? 0) + 1);
    if (verbose) console.log(`unsupported  ${c.name}: ${mine.text}`);
    continue;
  }
  if (mine.status === 3) {
    if (c.expectLimit) {
      expectedStops++;
      if (verbose) console.log(`expected stop ${c.name}: ${mine.text}`);
    } else {
      trapped++;
      console.log(`TRAP  ${c.name}: engine stopped (${mine.text}); oracle: ${oracleKey(oracle).slice(0, 60)}`);
    }
    continue;
  }
  if (c.expectLimit) {
    mismatch++;
    console.log(`MISMATCH  ${c.name}\n  marked [expect: limit] but the engine finished: ${engineKey(mine)}`);
    continue;
  }
  const a = oracleKey(oracle);
  const b = engineKey(mine);
  if (a === b) {
    agree++;
    if (verbose) console.log(`agree        ${c.name}`);
  } else {
    mismatch++;
    console.log(`MISMATCH  ${c.name}\n  program: ${JSON.stringify(c.code).slice(0, 200)}\n  quickjs: ${a.slice(0, Number(process.env.DIFF_WIDTH || 160))}\n  engine : ${b.slice(0, Number(process.env.DIFF_WIDTH || 160))}`);
  }
}
console.log(
  `\n${cases.length} cases: ${agree} agree, ${unsupported} unsupported, ${expectedStops} stopped at a limit as marked, ` +
    `${trapped} stopped by a limit unexpectedly, ${mismatch} mismatch`,
);
if (reasons.size) {
  console.log("unsupported by construct: " + [...reasons].sort((x, y) => y[1] - x[1]).slice(0, 8).map(([k, v]) => `${k} (${v})`).join(", "));
}
process.exit(mismatch || trapped ? 1 : 0);
