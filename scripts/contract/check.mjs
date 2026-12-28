#!/usr/bin/env node
// Holds a module to the contract of the qg_* interface: see README.md.
//
//   node scripts/contract/check.mjs MODULE.wasm [--only REGEXP] [--print | --record]
//
//   --only    the cases whose name matches
//   --print   write the answers of the cases that fail, in the form of the files, and compare nothing else
//   --record  write reference.txt anew from the shipped module
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { cases } from "./cases/index.mjs";
import { parse, print } from "./text.mjs";
import { engineOf, run } from "./run.mjs";

const SHIPPED = 2;
const fileOf = (name) => new URL(name, import.meta.url);
const fail = (text, code = 2) => {
  console.error(text);
  process.exit(code);
};

const args = process.argv.slice(2);
const flag = (name) => args.includes(name) && args.splice(args.indexOf(name), 1).length > 0;
const at = args.indexOf("--only");
const only = at < 0 ? undefined : new RegExp(args.splice(at, 2)[1]);
const printing = flag("--print");
const recording = flag("--record");
if (args.length !== 1 || (recording && only)) {
  fail("usage: node scripts/contract/check.mjs MODULE.wasm [--only REGEXP] [--print | --record]");
}

const module = await WebAssembly.compile(readFileSync(args[0]));
const engine = engineOf(module);
if (engine !== SHIPPED && !existsSync(fileOf(`engine-${engine}.txt`))) fail(`qg_last_engine says ${engine}, which no list is for`);

const names = new Set(cases.map((c) => c.name));
if (names.size !== cases.length) fail("two cases have the same name");
const shared = cases.filter((c) => c.engine === undefined);
const mine = cases.filter((c) => c.engine === undefined || c.engine === engine);

if (recording) {
  if (engine !== SHIPPED) fail(`the reference is recorded from the shipped module, not from engine ${engine}`);
  const answers = await run(module, shared.map((c) => c.name));
  const head = "The answers of the shipped module. Written by check.mjs --record; the notes are in cases/.";
  writeFileSync(fileOf("reference.txt"), print(head, shared.map((c) => ({ name: c.name, lines: answers.get(c.name) }))));
  console.log(`recorded ${shared.length} cases`);
  process.exit(0);
}

const read = (name) => parse(readFileSync(fileOf(name), "utf8"), name);
const reference = read("reference.txt");
const differences = engine === SHIPPED ? new Map() : read(`engine-${engine}.txt`);
const same = (a, b) => a.length === b.length && a.every((line, i) => line === b[i]);

const problems = [];
const problem = (name, what, want, got) => problems.push({ name, what, want, got });

// The files themselves, those of every engine: each case has an answer, and each answer a case.
const sharedNames = new Set(shared.map((c) => c.name));
for (const c of shared) if (!reference.has(c.name)) problem(c.name, "has no answer in reference.txt");
for (const name of reference.keys()) if (!sharedNames.has(name)) problem(name, "is in reference.txt, but is no case");
for (const file of readdirSync(fileOf(".")).filter((f) => /^engine-\d+\.txt$/.test(f))) {
  for (const [name, listed] of read(file)) {
    if (!sharedNames.has(name)) problem(name, `is in ${file}, but is no case`);
    else if (listed.because === undefined) problem(name, `is in ${file} without a reason`);
    else if (same(listed.lines, reference.get(name)?.lines ?? [])) problem(name, `is in ${file}, but is no difference`);
  }
}

const chosen = mine.filter((c) => !only || only.test(c.name));
if (chosen.length === 0) fail("no case has such a name");
const answers = await run(module, chosen.map((c) => c.name));
for (const c of chosen) {
  const got = answers.get(c.name);
  const listed = differences.get(c.name);
  const want = c.answer ?? listed?.lines ?? reference.get(c.name)?.lines;
  if (want === undefined || same(want, got)) continue;
  let what = "differs";
  if (c.answer) what = `differs from what engine ${engine} promises`;
  else if (listed && same(reference.get(c.name)?.lines ?? [], got)) what = "is a listed difference that no longer occurs";
  else if (listed) what = "differs in another way than listed";
  problem(`${c.name} (${c.note})`, what, want, got);
  if (printing) problems.at(-1).entry = { name: c.name, lines: got };
}

if (printing) {
  const entries = problems.filter((p) => p.entry).map((p) => p.entry);
  process.stdout.write(print("", entries));
} else {
  for (const p of problems) {
    console.log(`FAIL ${p.name}: ${p.what}`);
    for (let i = 0; i < Math.max(p.want?.length ?? 0, p.got?.length ?? 0); i++) {
      if (p.want[i] === p.got[i]) continue;
      if (p.want[i] !== undefined) console.log(`  want ${p.want[i]}`);
      if (p.got[i] !== undefined) console.log(`  got  ${p.got[i]}`);
    }
  }
  const own = chosen.filter((c) => c.engine !== undefined).length;
  const accepted = chosen.filter((c) => differences.has(c.name)).length;
  console.log(
    `engine ${engine}: ${chosen.length} cases, ${accepted} with a listed difference, ${own} of its own; ` +
      (problems.length === 0 ? "contract ok" : `${problems.length} failed`),
  );
}
// Not process.exit: it would lose what a pipe has not taken yet.
process.exitCode = problems.length === 0 ? 0 : 1;
