#!/usr/bin/env node
// Random patterns built around loops over one character (`a*`, `[ab]+?`, `.{2,4}`, ...), the
// shape the matcher runs as one instruction, as a differential case file (see tools/diff.mjs):
// each pattern is followed by something that forces backtracking, put inside groups, lookarounds,
// alternations and backreferences, and run with several flags against inputs that include
// surrogate pairs, lone surrogates and a `lastIndex` in the middle of a pair. The committed corpus
//   node tools/fuzz-regexp-loops.mjs 1 150 > corpus/regexp-loops-random.js
// A different seed gives different cases.
//
//   node tools/fuzz-regexp-loops.mjs [seed] [count]
let seed = Number(process.argv[2] ?? 1);
const count = Number(process.argv[3] ?? 300);
const rnd = () => ((seed = (seed * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff);
const pick = (a) => a[Math.floor(rnd() * a.length)];
const atoms = ['a', 'b', 'A', '[ab]', '[^a]', '[a-c]', '.', '\\w', '\\d', '\\s', '\\S', 'k', '\\u212A', 's', '\\u{1F600}', '[\\u{1F600}-\\u{1F64F}]', '\\p{L}', '\\u00e9'];
const quants = ['*', '+', '?', '*?', '+?', '??', '{2}', '{1,3}', '{2,}', '{0,2}', '{1,3}?', '{2,}?', '{0}', '{3}'];
const follow = ['', 'b', 'a', 'c', '$', '^', '\\b', 'ab', '[bc]', '.', '(?=b)', '(?!a)', '(?<=a)', '(?<!b)', '\\1'];
function term(depth) {
  const r = rnd();
  const a = pick(atoms);
  if (r < 0.55 || depth === 0) return a + pick(quants);
  if (r < 0.7) return '(' + term(depth - 1) + ')' + pick(['', '*', '+', '?', '{1,2}']) + pick(follow);
  if (r < 0.8) return '(?:' + term(depth - 1) + '|' + term(depth - 1) + ')';
  if (r < 0.9) return term(depth - 1) + term(depth - 1);
  return '(?<=' + a + pick(quants.slice(0, 2)) + ')' + term(depth - 1);
}
const inputs = ['', 'a', 'aa', 'aaaa', 'ab', 'abab', 'aabbcc', 'abcabc', 'ba', 'bbb', 'AAaa', 'kK\u212A', 'ss\u017F', 'a1 b2', 'caab', '\u{1F600}', '\u{1F600}a\u{1F600}b', 'a\u{1F601}\u{1F602}', '\ud83d', '\ude00', '\ude00\ud83d', 'a\ude00b\ud83d', '\u00e9a\u00e9'];
// No `uy`: a sticky match at a `lastIndex` in the middle of a surrogate pair differs from QuickJS in
// the engine's matcher before and after the single-character loops (the specification starts such a
// match at the pair; the engine starts at the lone surrogate), which is not what this file tests.
const flagsets = ['', '', 'i', 's', 'u', 'u', 'iu', 'su', 'y', 'iy', 'm', 'v'];
const out = [];
for (let i = 0; i < count; i++) {
  const flags = pick(flagsets);
  let pat = term(2) + pick(follow);
  if (flags.includes('v') || flags.includes('u')) pat = pat.replace(/\(\?<=\\1\)/g, '');
  const start = Math.floor(rnd() * 3);
  out.push(`//// ${i} /${pat.replace(/\n/g, ' ')}/${flags}\n(function () { var r; try { r = new RegExp(${JSON.stringify(pat)}, ${JSON.stringify(flags)}); } catch (e) { return e.name; } var o = []; for (var s of ${JSON.stringify(inputs)}) { r.lastIndex = ${start}; var m; try { m = r.exec(s); } catch (e) { m = e.name; } o.push(m === null ? 'n' : typeof m === 'string' ? m : m.index + ':' + m.join('|') + ':' + r.lastIndex); } return o.join(';'); })()`);
}
console.log(out.join('\n'));
