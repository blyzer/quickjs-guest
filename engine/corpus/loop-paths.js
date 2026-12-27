//// header note
// The short paths of the interpreter loop: a property a cache names, an element of a dense array, two numbers, and ops
// that do the work of the next ones too (`fuse::pair`). Each case is one where a short path must not be taken, must
// stop half way, or must give the same as the general algorithm.
//// step and jump: a counter that is no number, or becomes one
function f() { var r = []; for (var s = '3'; s < 6; s++) r.push(typeof s, s); for (var b = 1n; b < 4n; b++) r.push(typeof b); return r.join(); } f()
//// step and jump: valueOf of the counter throws inside the loop
function f() { var n = 0, o = {valueOf: function () { if (++n > 2) throw new Error('stop' + n); return 1; }}; try { for (;;) { var c = o; c++; } } catch (e) { return e.message; } } f()
//// step and jump: continue, break and labels
function f() { var s = 0; a: for (var i = 0; i < 9; i++) { for (var j = 9; j > 0; j--) { if (j === i) continue a; if (i * j === 42) break a; s += j; } } return [s, i, j].join(); } f()
//// step: past the exact integers and -0
function f() { var a = -1; a++; var b = -0; b--; var c = 9007199254740991; c++; c++; return [1 / a, b, c].join(); } f()
//// pop and jump: a statement at the end of a loop body
function f(g) { var i = 0; while (i < 4) { if (i > 1) { g(i++); } else { i++; g(-i); } } return i; } var r = []; f(function (x) { r.push(x); return x; }); r.join()
//// method: found on the object, on its prototype, further up, and missing
function A() {} A.prototype.m = function () { return 'A' + this.n; }; function B() { this.n = 1; } B.prototype = Object.create(A.prototype); function f(o) { return o.m(); } var b = new B(), a = new A(); a.n = 2; var c = {n: 3, m: function () { return 'own' + this.n; }}; var r = []; for (var i = 0; i < 3; i++) r.push(f(b), f(a), f(c)); try { f({}); } catch (e) { r.push(e.name); } r.join()
//// method: replaced, deleted and put back between two calls of one site
function P() {} P.prototype.m = function () { return 1; }; function f(o) { return o.m(); } var p = new P(), r = [f(p), f(p)]; P.prototype.m = function () { return 2; }; r.push(f(p)); p.m = function () { return 3; }; r.push(f(p)); delete p.m; r.push(f(p)); delete P.prototype.m; try { f(p); } catch (e) { r.push(e.name); } Object.prototype.m = function () { return 4; }; r.push(f(p)); delete Object.prototype.m; P.prototype.m = function () { return 5; }; r.push(f(p)); r.join()
//// method: another prototype under a warm cache
function P() {} P.prototype.m = function () { return 'p'; }; function f(o) { return o.m(); } var p = new P(); f(p); f(p); Object.setPrototypeOf(p, {m: function () { return 'q'; }}); var r = [f(p)]; Object.setPrototypeOf(p, null); try { f(p); } catch (e) { r.push(e.name); } r.join()
//// method: an accessor takes the place of the method
function P() {} P.prototype.m = function () { return 1; }; function f(o) { return o.m(); } var p = new P(); var r = [f(p), f(p)]; Object.defineProperty(P.prototype, 'm', {get: function () { r.push(this === p); return function () { return 2; }; }}); r.push(f(p)); r.join()
//// method: of a string, a number, a symbol, a BigInt, null and undefined
function f(o) { return o.toString(); } var r = []; [{}, 'a', 1.5, Symbol('s'), 10n, true, null, undefined, [1, 2]].forEach(function (v) { try { r.push(f(v)); } catch (e) { r.push(e.name + e.message.length % 1); } }); r.join('|')
//// method: of a proxy, with the traps in order
var log = []; var p = new Proxy({m: function () { return this === p; }}, {get: function (t, k, r) { log.push(String(k), r === p); return t[k]; }}); function f(o) { return o.m(); } f({m: function () {}}); f({m: function () {}}); [f(p), f(p), log].join()
//// method: evaluated before the arguments, which change it
function f(o) { return o.m(o.m = function () { return 'new'; }, 1); } var o = {m: function (g) { return typeof g; }}; [f(o), f(o)].join()
//// compound assignment: getter and setter once each, in order
var log = []; var o = {get x() { log.push('get'); return 4; }, set x(v) { log.push('set' + v); }}; function f(o, d) { o.x -= d; o.x *= d; } f({x: 1}, 1); f({x: 1}, 1); f(o, 3); log.join()
//// compound assignment: of a read-only, a frozen and an inherited property
function f(o) { o.x += 1; return o.x; } function g(o) { 'use strict'; o.x += 1; return o.x; } var r = [f({x: 1}), f({x: 5})], z = Object.freeze({x: 1}); r.push(f(z)); try { g(z); } catch (e) { r.push(e.name); } var c = Object.create({x: 10}); r.push(f(c), Object.keys(c).length); r.push(f({}), f('s')); r.join()
//// compound assignment: the right side deletes and redefines the property
function f(o, g) { o.x += g(o); return JSON.stringify(o); } var id = function () { return 1; }; f({x: 1, y: 2}, id); f({x: 1, y: 2}, id); [f({x: 1, y: 2}, function (o) { delete o.x; return 5; }), f({x: 1, y: 2}, function (o) { Object.defineProperty(o, 'x', {value: 9, writable: false}); return 5; })].join()
//// property: length of arrays, strings, functions and plain objects at one site
function f(o) { return o.length; } var r = []; [[1, 2], 'abc', function (a, b, c, d) {}, {length: 'own'}, {}, new Array(7), [1, 2]].forEach(function (v) { r.push(f(v)); }); r.join()
//// property: a site that sees many shapes
function f(o) { return o.k; } var s = ''; for (var i = 0; i < 40; i++) { var o = {}; o['p' + i % 13] = 1; o.k = i; s += f(o); } s
//// property: a variable in its dead zone read as an object
function f() { try { return x.a; } catch (e) { return e.name; } let x = {a: 1}; } f()
//// arithmetic with a local: strings, objects, BigInt, mixed
function f(a, b) { var c = b; var r = []; r.push((a + 0, a) + c); try { r.push(a * 1 * c); } catch (e) { r.push(e.name); } try { r.push(-a - c); } catch (e) { r.push(e.name); } return r.join(); } [f(1, 2), f('1', 2), f(1, '2'), f({}, 1), f(2n, 3n), f(2n, 3), f(null, undefined), f([3], 4)].join('|')
//// arithmetic with a local: valueOf changes the local
function f() { var c = 1; var o = {valueOf: function () { c = 10; return 5; }}; return [(o * 1) + c, o - c, c].join(); } f()
//// arithmetic with a local: both sides have a valueOf, left first
function f() { var log = ''; function v(n, x) { return {valueOf: function () { log += n; return x; }}; } var b = v('b', 3), a = {q: v('a', 7)}; var r = a.q - b; r += a.q % b; return r + log; } f()
//// arithmetic with a local: remainder signs and zero
function f(a, b) { var c = b; return (a * 1) % c; } [1 / f(-4, 2), f(5, -3), f(-5, 3), f(1, 0), f(5.5, 2), f(-2147483648, -1), f(1e300, 7)].join()
//// compare with a local and branch: NaN, strings, undefined, objects
function f(a, b) { var c = b, r = ''; if (a.v < c) r += '<'; if (a.v >= c) r += '>='; if (a.v === c) r += '==='; if (a.v !== c) r += '!=='; return r; } var o = {valueOf: function () { return 2; }}; [f({v: 1}, 2), f({v: NaN}, 1), f({v: 'b'}, 'a'), f({v: '10'}, 9), f({v: undefined}, 1), f({v: o}, 2), f({v: 3n}, 2), f({v: 0}, -0)].join()
//// binary op into a local: strings, the same local on both sides, an error
function f(a, b) { a += b; a = a + a; b = a - b; var k = 1; try { k = a * Symbol(); } catch (e) { k = k + 'kept' + e.name; } return [a, b, k].join(); } [f(1, 2), f('x', 'y'), f(1, 'y'), f([], {})].join('|')
//// binary op into a local: valueOf throws and the local keeps its value
function f() { var a = 1, o = {valueOf: function () { throw new Error('no'); }}; try { a = a + o; } catch (e) { return a + e.message; } } f()
//// two elements: a hole, past the end, no array inside
function f(a, i, j) { var x = a[i][j]; return x; } function g(a, i, j) { return (0, a)[i][j]; } var a = [[1, , 3], 'str', {1: 'o'}, , null, [[5]], new Uint8Array([7, 8])], r = []; for (var h of [f, g]) for (var i = 0; i < 8; i++) { try { r.push(h(a, i, 1)); } catch (e) { r.push(e.name); } } r.join()
//// two elements: a getter in the first array runs once
var n = 0; var a = [[1, 2], 0]; Object.defineProperty(a, 1, {get: function () { n++; return [3, 4]; }, configurable: true}); function f(a, i, j) { return a[i][j]; } [f(a, 0, 1), f(a, 1, 1), n].join()
//// two elements: a getter in the second array runs once
var n = 0; var a = [[1, 2]]; Object.defineProperty(a[0], 1, {get: function () { n++; return n; }}); function f(a, i, j) { return a[i][j]; } [f(a, 0, 1), f(a, 0, 1), f(a, 0, 0), n].join()
//// two elements: the second index has a toString
function f(a, i, j) { return a[i][j]; } var n = 0; var k = {toString: function () { n++; return '1'; }}; [f([[1, 2]], 0, k), f([[1, 2]], '0', '1'), f([[1, 2]], -0, -0), n].join()
//// element index: fractions, negative, -0, NaN, large
function f(a, i) { return a[i]; } function s(a, i, v) { a[i] = v; return a.length; } var a = [10, 20, 30]; a[1.5] = 'f'; a[-1] = 'm'; a[NaN] = 'n'; a[4294967295] = 'b'; a[4503599627370496] = 'c'; a[Infinity] = 'i'; [f(a, 1.5), f(a, -1), f(a, -0), f(a, NaN), f(a, 4294967295), f(a, 4503599627370496), f(a, 4503599627370497), f(a, 9007199254740992), f(a, Infinity), f(a, 0.1), f(a, 2.0000000000000004), f(a, 5e-324), s(a, 0.5, 1), s(a, -0, 7), a[0], s(a, 2, 1), s(a, 3, 1)].join()
//// element store: frozen, sealed, read-only length, a hole with a setter above, a typed array
function s(a, i, v) { a[i] = v; return a[i]; } function t(a, i, v) { 'use strict'; try { a[i] = v; } catch (e) { return e.name; } return a[i]; } var l = [1, 2]; Object.defineProperty(l, 'length', {writable: false}); var r = [s(Object.freeze([1]), 0, 5), t(Object.freeze([1]), 0, 5), s(Object.seal([1]), 0, 5), s(l, 1, 6), t(l, 2, 6), s(new Uint8Array(2), 1, 300), s(new Uint8Array(2), 2, 1)]; Object.defineProperty(Array.prototype, 1, {set: function (v) { r.push('set' + v); }, configurable: true}); s([1, , 3], 1, 4); delete Array.prototype[1]; r.join()
//// element store: the value of the expression, and an object stored in itself
function f(a, i) { var x = (a[i] = 5); var y = (a[i] = a) === a; return [x, y, a[i][i][i] === a].join(); } f([1, 2], 1)
//// strict equal and jump: a switch over numbers, strings, NaN, objects and null
function f(x) { switch (x) { case 1: return 'one'; case 'a': return 'a'; case NaN: return 'nan'; case null: return 'null'; case -0: return 'zero'; case undefined: return 'u'; case o: return 'o'; case 5n: return 'big'; default: return 'd'; } } var o = {}; [1, '1', 'a', NaN, null, 0, undefined, o, {}, 5n, 5, true].map(f).join()
//// strict equal and jump: cases are looked at in order and stop at the first
var log = []; function c(v) { log.push(v); return v; } function f(x) { switch (x) { case c(1): case c(2): log.push('two'); case c(3): log.push('three'); break; case c(4): log.push('four'); } } f(2); f(4); f('4'); log.join()
//// postfix step whose value is used: numbers, strings, BigInt, a symbol
var g = 1, h = '7', b = 5n, o = {n: '3', m: NaN}; var r = [g++, g, h--, h, b++, b, o.n++, o.n, o.m--, o.m]; var s = Symbol(); try { s++; } catch (e) { r.push(e.name, typeof s); } r.join()
//// postfix step: ToNumeric once, before the store
var log = []; var v = {valueOf: function () { log.push('v'); return 3; }}; var o = {get p() { log.push('g'); return v; }, set p(x) { log.push('s' + x); }}; var r = o.p++; r + log.join('')
//// a direct eval and a with statement around the same ops
function f(o) { var i = 0, a = [[1, 2], [3, 4]], r = ''; eval('for (i = 0; i < 2; i++) { r += a[i][1]; o.m(i); }'); with (o) { for (var j = 0; j < 2; j++) { n += j; m(j); r += a[j][0]; } } return r + o.n; } f({n: 0, m: function (i) { this.n += i * 10; }})
//// a generator that stops between the ops
function* g(o) { var s = 0; for (var i = 0; i < 4; i++) { s += o.k * (yield s); o.k -= i; s -= o.m(yield i); } return s; } var it = g({k: 2, m: function (x) { return x + this.k; }}); var r = [], v = it.next(); while (!v.done) { r.push(v.value); v = it.next(r.length); } r.push(v.value); r.join()
//// an object that dies and a new one in its place at a warm site
function P(i) { this.i = i; } P.prototype.m = function () { return this.i; }; function f(o) { return o.m(); } var s = 0; for (var i = 0; i < 3000; i++) { var q = new P(i); q['x' + i % 50] = [i]; s += f(q); if (i % 1000 === 0) P.prototype = {m: function () { return -this.i; }}; } s
