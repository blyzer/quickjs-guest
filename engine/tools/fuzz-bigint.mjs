#!/usr/bin/env node
// Random BigInt programs for the differential runner (tools/diff.mjs): operands near limb
// boundaries and powers of two, every operator, comparisons, radix text, wraps and Number
// conversion. Fixed seed, so the corpus is reproducible.
//
//   node tools/fuzz-bigint.mjs [seed] [count] > corpus/bigint-random.js

const seed = Number(process.argv[2] ?? 1);
const count = Number(process.argv[3] ?? 200);
let s = (seed * 2654435761) >>> 0 || 1;
function rnd() {
  s ^= s << 13; s >>>= 0;
  s ^= s >>> 17;
  s ^= s << 5; s >>>= 0;
  return s;
}
const pick = (a) => a[rnd() % a.length];
const range = (lo, hi) => lo + (rnd() % (hi - lo + 1));

// QuickJS 0.18 compares a BigInt with a negative Number wrongly (-5n < -3.5 is false,
// -5n < -4294967296 is true), so that comparison is skipped for a negative `b`; the
// engine's answers there are pinned by tests/bigint.rs instead.
const pow2 = (k) => 1n << BigInt(k);
const KS = [0, 1, 2, 7, 8, 15, 16, 31, 32, 33, 52, 53, 54, 63, 64, 65, 95, 96, 97, 127, 128, 129, 255, 256, 257, 500, 1000];
function value() {
  const kind = rnd() % 8;
  let v;
  if (kind === 0) v = BigInt(range(-12, 12));
  else if (kind === 1) v = pow2(pick(KS));
  else if (kind === 2) v = pow2(pick(KS)) - 1n;
  else if (kind === 3) v = pow2(pick(KS)) + 1n;
  else if (kind === 4) v = pow2(pick(KS)) - pow2(pick(KS));
  else {
    // A random number of random limbs, with runs of zeros and ones.
    const limbs = range(1, 12);
    v = 0n;
    for (let i = 0; i < limbs; i++) {
      const r = rnd() % 5;
      const limb = r === 0 ? 0n : r === 1 ? 0xffffffffn : BigInt(rnd());
      v = (v << 32n) | limb;
    }
  }
  if (rnd() % 2) v = -v;
  return v;
}
const lit = (v) => (v < 0n ? `(-${-v}n)` : `${v}n`);

function program() {
  const a = value(), b = value(), sh = range(-70, 200);
  const bits = range(0, 130);
  const radix = pick([2, 3, 8, 10, 16, 36]);
  const exp = range(0, 12);
  const base = value() % 1000n;
  const body = [
    "a + b", "a - b", "a * b", "a / b", "a % b",
    `(a % 1000n) ** ${exp}n`, `${lit(base)} ** ${exp}n`,
    `a << ${lit(BigInt(sh))}`, `a >> ${lit(BigInt(sh))}`,
    "a & b", "a | b", "a ^ b", "~a", "-a",
    "a < b", "a <= b", "a > b", "a >= b", "a == b", "a === b",
    `a.toString(${radix})`, `BigInt.asIntN(${bits}, a)`, `BigInt.asUintN(${bits}, a)`,
    "Number(a)", "Number(b)", "(b < 0n ? 'skip' : a < Number(b))", "Number(a) == b", "BigInt(Number(a)) == a",
    "BigInt(a.toString()) === a", `BigInt('0x' + (a < 0n ? -a : a).toString(16)) === (a < 0n ? -a : a)`,
  ];
  const exprs = body.map((e) => `t(() => ${e})`).join(", ");
  return `function t(f) { try { return String(f()) } catch (e) { return e.name } }\nvar a = ${lit(a)}, b = ${lit(b)};\n[${exprs}].join('|')`;
}

for (let i = 0; i < count; i++) {
  console.log(`//// random ${seed}.${i}`);
  console.log(program());
}
