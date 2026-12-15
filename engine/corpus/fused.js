//// header note
// The fused ops and the operator fast paths: each case runs the same on the stack machine
// with and without them, so a wrong fusion or fast path shows as a mismatch with QuickJS.
//// compare and branch on numbers and not numbers
var out = []; var vals = [0, 1, -1, 2.5, NaN, '1', '', 'a', null, undefined, true, {}, [2]];
for (var i = 0; i < vals.length; i++) { var v = vals[i]; out.push((v < 2 ? 'a' : 'b') + (v >= 1 ? 'c' : 'd') + (v > 1 ? 'e' : 'f') + (v <= 1 ? 'g' : 'h') + (v === 1 ? 'i' : 'j') + (v !== 1 ? 'k' : 'l')); }
out.join()
//// constant operands with every type
var r = []; var vals = [3, '3', true, null, undefined, [4], {valueOf: function () { return 5; }}];
for (var i = 0; i < vals.length; i++) { var v = vals[i]; r.push([v + 1, v - 1, v * 2, v / 2, v % 2].join('|')); }
r.join(';')
//// local op constant
function f(a) { var s = a + 1; var t = a - 1; var u = a * 3; return [s, t, u]; } [f(1).join(), f('2').join(), f(null).join(), f([7]).join()]
//// store and pop forms
var g1 = 1; g1 = 2; g1 += 3; var o = {a: 1}; o.a = 9; o.a += 1; var l; (function () { var x = 1; x = 2; x = x + 3; l = x; })(); [g1, o.a, l]
//// loops with continue and break into fused patterns
var s = 0; for (var i = 0; i < 20; i++) { if (i % 3 === 0) continue; if (i > 15) break; s += i; } s
//// nested loop conditions
var c = 0; for (var i = 0; i < 5; i++) { var j = 0; while (j < i) { j++; if (j === 3) break; c += j; } } c
//// getglobal and getlocal then property
var G = {p: 4, q: {r: 5}}; function h(o) { return o.p + G.p + G.q.r; } [h({p: 1}), h({p: 'x'})]
//// property of undefined through a fused read
var e1, e2; try { (function (o) { return o.p; })(undefined); } catch (e) { e1 = e.name; } try { undefinedGlobal.p } catch (e) { e2 = e.name; } [e1, e2]
//// dense array reads: holes, prototype elements and accessors
var a = [1, , 3]; Array.prototype[1] = 'proto'; var r1 = [a[0], a[1], a[2], a[3]]; delete Array.prototype[1]; r1.push(a[1]); r1.join()
//// dense array reads: accessor element and getter result
var a = [1, 2, 3]; Object.defineProperty(a, 1, {get: function () { return 'g'; }}); [a[0], a[1], a[2]].join()
//// dense array reads: index forms
var a = ['a', 'b', 'c']; [a[0], a[2], a[3], a[-1], a[1.5], a['1'], a[1e0], a[0.0], a[NaN], a[Infinity], a[4294967295]].join()
//// dense array reads: frozen and sparse
var a = [1, 2, 3]; Object.freeze(a); var b = []; b[5] = 'x'; [a[1], b[5], b[4], b.length].join()
//// array element read charges fuel like any property read
var a = [1, 2, 3], s = 0; for (var i = 0; i < 3; i++) s += a[i]; s
//// string indexing is unchanged
var s = 'abc'; [s[0], s[2], s[3], 'xyz'[1]].join()
//// operators write over the left operand
var a = 5; var b = a + a * a - a / a; var c = -a; var d = +'7'; var e = ~a; var f = a++ + ++a; [b, c, d, e, f, a].join()
//// equality fast paths
[0 == -0, NaN == NaN, NaN === NaN, 1 == '1', 1 === '1', null == undefined, null === undefined, 0 != 0, 1 !== 1, 'a' == 'a'].join()
//// bit operators and unary on mixed types
['3' | 0, '3' & 1, null ^ 5, 1 << 31, -1 >>> 0, 8 >> 1, ~'2', -'4', +true, -null].join()
//// addition of strings, numbers and objects
[1 + 2, '1' + 2, 1 + '2', [1] + 1, ({}) + 1, null + 1, undefined + 1, true + true, 'a' + 'b', 1.5 + 2.5].join()
//// valueOf during a binary op sees a rooted left operand
var log = []; var a = {valueOf: function () { log.push('a'); return 1; }}; var b = {valueOf: function () { log.push('b'); return 2; }}; var r = a + b; var s = a < b; var t = a - b; [r, s, t, log.join('')].join()
//// getter during a fused property read
var o = {get p() { return 7; }}; function f(x) { return x.p + 1; } [f(o), f({p: 1})].join()
//// exceptions out of the middle of a fused sequence
function t(o) { try { return o.p.q; } catch (e) { return e.name; } } [t({p: {q: 1}}), t({}), t(null)].join()
//// switch and ternary use compare and branch
function k(x) { switch (x) { case 1: return 'one'; case 2: return 'two'; default: return x > 5 ? 'big' : 'small'; } } [k(1), k(2), k(9), k(3), k('1')].join()
//// closures capture the loop variable across fused stores
var fs = []; for (var i = 0; i < 3; i++) { (function (n) { fs.push(function () { return n * 2; }); })(i); } fs.map(function (f) { return f(); }).join()
//// shifts: counts at and past the width
[1 << 0, 1 << 31, 1 << 32, 1 << 33, 1 << 63, 1 << -1, 1 << 1e10, -1 << 31, 5 >> 33, -5 >> 1, -5 >> 40, -5 >>> 1, -5 >>> 33, 1 >>> 32].join()
//// shifts: operands that need conversion
['8' >> '1', 8.9 >> 1.9, -8.9 >> 1, null << 3, undefined >> 1, true << 4, [4] >> 1, NaN << 2, Infinity << 2, -Infinity >>> 0, 4294967296 >> 0, 4294967297 >> 0, 2147483648 >> 0, -2147483649 >> 0].join()
//// shifts and bit operators with large values
[0xffffffff & 0xff, 0xffffffff | 0, 0xffffffff ^ 1, 2147483647 + 1 | 0, 1e21 | 0, -1e21 | 0, 4294967295 >>> 0, ~0, ~-1, ~4294967295, ~NaN, ~1.9, ~-1.9].join()
//// shifts in a loop with a fused compare and store
var h = 0; for (var i = 0; i < 40; i++) { h = ((h << 5) - h + i) | 0; h ^= h >>> 3; } h
