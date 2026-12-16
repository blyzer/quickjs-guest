#!/usr/bin/env node
// Random `v`-flag classes as a differential case file (see tools/diff.mjs): nested classes, ranges,
// class escapes, `\\q{...}` strings, `&&` and `--`, with and without `i`, each tested against 28
// inputs both whole (`test`) and inside a longer string (`exec`). The committed corpus file is
//   node tools/fuzz-regexp-v.mjs 1 150 > corpus/regexp-v-random.js
// A different seed gives different cases; every one so far agrees with QuickJS.
//
//   node tools/fuzz-regexp-v.mjs [seed] [count]
let seed = Number(process.argv[2] ?? 1);
const count = Number(process.argv[3] ?? 400);
const rnd = () => ((seed = (seed * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff);
const pick = (a) => a[Math.floor(rnd() * a.length)];
const chars = ['a', 'b', 'c', 'd', 'A', 'B', 'k', 'K', '1', '2', '_', '\\u212A', '\\u017F', 's', 'S', '\\-', '\\&', 'é', 'É'];
const strs = ['ab', 'abc', 'bc', 'cd', 'ABC', 'ss', 'ß', 'k', '', 'a', 'é'];
function operand(depth, strings) {
  const r = rnd();
  if (r < 0.3) return pick(chars);
  if (r < 0.4) { const a = pick(['a', 'b', 'A', '1']), b = pick(['c', 'd', 'k', 'z', '9', 'Z']); return a <= b ? a + '-' + b : b + '-' + a; }
  if (r < 0.55) return pick(['\\d', '\\w', '\\s', '\\D', '\\W', '\\S', '\\p{L}', '\\p{Lu}', '\\p{Ll}', '\\P{Lu}', '\\P{L}', '\\p{ASCII}', '\\p{Nd}']);
  if (r < 0.7 && strings) return '\\q{' + Array.from({ length: 1 + Math.floor(rnd() * 3) }, () => pick(strs)).join('|') + '}';
  if (depth > 0) return cls(depth - 1, strings);
  return pick(chars);
}
function cls(depth, strings) {
  const kind = rnd();
  const neg = rnd() < 0.2 && !strings;
  const op = kind < 0.45 ? '' : kind < 0.75 ? '&&' : '--';
  const n = 1 + Math.floor(rnd() * 3);
  let items = [];
  for (let i = 0; i < n; i++) {
    let o = operand(depth, strings);
    if (op) { while (/^[^\\\[]-/.test(o) || o.length > 3 && /-/.test(o) && !o.startsWith('\\') && !o.startsWith('[')) o = pick(chars); if (/^.-./.test(o) && !o.startsWith('\\')) o = pick(chars); }
    items.push(o);
  }
  return '[' + (neg ? '^' : '') + items.join(op) + ']';
}
const inputs = ['a', 'b', 'c', 'd', 'A', 'B', 'k', 'K', 'K', 's', 'S', 'ſ', '1', '_', '-', '&', 'é', 'É', ' ', 'ab', 'abc', 'bc', 'cd', 'ABC', 'ss', 'ß', '', '\u{1F600}'];
const out = [];
for (let i = 0; i < count; i++) {
  const strings = rnd() < 0.5;
  const flags = pick(['v', 'v', 'iv', 'iv']);
  const pat = cls(2, strings);
  out.push(`//// ${i} ${flags}\n(function () { var r; try { r = new RegExp(${JSON.stringify('^' + pat + '$')}, ${JSON.stringify(flags)}); } catch (e) { return e.name; } var o = ''; for (var s of ${JSON.stringify(inputs)}) o += r.test(s) ? 1 : 0; var m = ${JSON.stringify(inputs)}.map(function (s) { var x = new RegExp(${JSON.stringify(pat)}, ${JSON.stringify(flags)}).exec('x' + s + 'y'); return x ? x[0].length : -1; }).join(); return o + ':' + m; })()`);
}
console.log(out.join('\n'));
