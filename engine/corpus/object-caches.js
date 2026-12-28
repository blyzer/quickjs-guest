//// header note
// A read that finds its property on the prototype chain, a write that adds a property, an object literal and a
// new function remember what they did. Each case warms such a place and then changes something the answer depends on.
//// method on a grandparent, then on the parent
function A() {} A.prototype.m = function () { return 'a'; }; function B() {} B.prototype = Object.create(A.prototype); function f(o) { return o.m(); } var b = new B(), r = []; for (var i = 0; i < 6; i++) { if (i === 3) B.prototype.m = function () { return 'b'; }; r.push(f(b)); } r.join()
//// inherited method deleted, then found further up
var P = {m: 1}, Q = Object.create(P, {m: {value: 2, configurable: true, writable: true, enumerable: true}}), o = Object.create(Q); function f() { return o.m; } var r = []; for (var i = 0; i < 6; i++) { if (i === 3) delete Q.m; r.push(f()); } delete P.m; r.push(f()); r
//// inherited value written on the prototype
var P = {n: 1}, o = Object.create(P), r = []; function f() { return o.n; } for (var i = 0; i < 5; i++) { r.push(f()); P.n = i * 10; } r
//// inherited value becomes an accessor
var P = {n: 1}, o = Object.create(P), r = []; function f() { return o.n; } for (var i = 0; i < 6; i++) { if (i === 3) Object.defineProperty(P, 'n', {get: function () { return this === o; }}); r.push(f()); } r
//// inherited accessor becomes a value
var P = {get n() { return 'get'; }}, o = Object.create(P), r = []; function f() { return o.n; } for (var i = 0; i < 6; i++) { if (i === 3) Object.defineProperty(P, 'n', {value: 5}); r.push(f()); } r
//// prototype of the receiver swapped
var P = {n: 1}, Q = {n: 2}, o = Object.create(P), r = []; function f() { return o.n; } for (var i = 0; i < 6; i++) { if (i === 3) Object.setPrototypeOf(o, Q); if (i === 5) Object.setPrototypeOf(o, null); r.push(f()); } r
//// prototype of a prototype swapped
var P = {n: 1}, Q = {n: 2}, M = Object.create(P), o = Object.create(M), r = []; function f() { return o.n; } for (var i = 0; i < 6; i++) { if (i === 3) Object.setPrototypeOf(M, Q); if (i === 5) M.__proto__ = null; r.push(f()); } r
//// same shape, other prototype
function f(o) { return o.n; } var P = {n: 1}, Q = {n: 2}, N = {}, r = []; for (var i = 0; i < 12; i++) r.push(f(Object.create([P, Q, N, null][i % 4]))); r.join()
//// own property shadows a cached inherited one
var P = {n: 1}, a = Object.create(P), b = Object.create(P), r = []; function f(o) { return o.n; } for (var i = 0; i < 6; i++) { if (i === 3) a.n = 9; r.push(f(a), f(b)); } r.join()
//// missing property is asked for again
var o = {}, r = []; function f() { return o.zork; } for (var i = 0; i < 6; i++) { if (i === 3) Object.prototype.zork = 7; r.push(typeof f()); } delete Object.prototype.zork; r.push(typeof f()); r.join()
//// a proxy as the prototype
var n = 0, X = new Proxy({m: 5}, {get: function (t, k, rc) { n++; return rc === o ? t[k] + n : 'other'; }}), o = Object.create(X), r = []; function f() { return o.m; } for (var i = 0; i < 5; i++) r.push(f()); r
//// a prototype chain that gets a proxy
var P = {m: 1}, M = Object.create(P), o = Object.create(M), r = []; function f() { return o.m; } for (var i = 0; i < 6; i++) { if (i === 3) Object.setPrototypeOf(M, new Proxy(P, {get: function () { return 'trap'; }})); r.push(f()); } r
//// a proxy and an object take turns at one place
function f(o) { return o.m; } var P = {m: 1}, a = Object.create(P), p = new Proxy(a, {get: function () { return 'trap'; }}), r = []; for (var i = 0; i < 6; i++) r.push(f(i % 2 ? p : a)); r.join()
//// typed array and a name that is a number
Uint8Array.prototype.Infinity = 1; Uint8Array.prototype.Name = 2; function f(t) { return t.Infinity; } function g(t) { return t.Name; } var t = new Uint8Array(1), o = Object.create(Uint8Array.prototype), r = []; for (var i = 0; i < 4; i++) r.push(typeof f(t), typeof f(o), g(t), g(o)); r.join()
//// dictionary prototype keeps its answers right
var P = {}; for (var i = 0; i < 100; i++) P['k' + i] = i; var o = Object.create(P), r = []; function f() { return o.k50; } for (var i = 0; i < 8; i++) { if (i === 3) delete P.k10; if (i === 5) { delete P.k50; } if (i === 6) P.k50 = 'again'; r.push(f()); } r
//// many keys deleted from a cached prototype
var P = {}; for (var i = 0; i < 80; i++) P['k' + i] = i; var o = Object.create(P), r = []; function f() { return o.k79; } for (var i = 0; i < 70; i++) { delete P['k' + i]; if (f() !== 79) r.push(i); } r.push(f()); r
//// constructor adds its properties, then a setter is on the prototype
function C(a) { this.a = a; this.b = 1; } var log = [], r = []; for (var i = 0; i < 6; i++) { if (i === 3) Object.defineProperty(C.prototype, 'a', {set: function (v) { log.push(v); }, configurable: true}); if (i === 5) delete C.prototype.a; r.push(Object.keys(new C(i)).join('')); } [r.join(), log.join()]
//// constructor adds its properties, then Object.prototype has a read-only one
function C(a) { this.a = a; } var r = []; for (var i = 0; i < 6; i++) { if (i === 3) Object.defineProperty(Object.prototype, 'a', {value: 'ro', configurable: true}); r.push(new C(i).a); } delete Object.prototype.a; r.push(new C(8).a); r
//// strict write that a prototype forbids later
function C(a) { 'use strict'; this.a = a; } var r = []; for (var i = 0; i < 5; i++) { if (i === 3) { C.prototype.a = 1; Object.freeze(C.prototype); } try { r.push(new C(i).a); } catch (e) { r.push(e.name); } } r
//// adding to an object that is not extensible
function w(o) { 'use strict'; o.z = 1; return 'z' in o; } var r = []; for (var i = 0; i < 6; i++) { var o = {q: i}; if (i > 3) Object.preventExtensions(o); try { r.push(w(o)); } catch (e) { r.push(e.name); } } r
//// adding where the prototype differs
function w(o) { o.z = 1; return Object.keys(o).length; } var S = {set z(v) {}}, r = []; for (var i = 0; i < 8; i++) r.push(w(Object.create(i % 2 ? S : {}))); r.join()
//// adding to other kinds of object at one place
function w(o) { o.z = 1; return Object.keys(o).join(); } var r = []; for (var i = 0; i < 3; i++) r.push(w({}), w([]), w(function () {}), w(new Date(0)), w(/x/), w(new Map()), w(new Proxy({}, {})), w(Object('s'))); r.join('|')
//// adding to a proxy with a trap at a warm place
function w(o) { o.z = 1; } var log = [], P = {}; for (var i = 0; i < 4; i++) w({}); w(new Proxy({}, {set: function (t, k, v) { log.push(k, v); return true; }})); w(Object.create(new Proxy({}, {set: function (t, k, v) { log.push('up', k); return true; }}))); log.join()
//// one place adds, overwrites and adds again
function w(o, v) { o.z = v; } var o = {}, r = []; for (var i = 0; i < 6; i++) { w(o, i); r.push(o.z); if (i % 2) delete o.z; } [r.join(), JSON.stringify(o)]
//// shapes with the same keys in another order
function w(o) { o.x = 1; o.y = 2; return o; } function v(o) { o.y = 2; o.x = 1; return o; } var r = []; for (var i = 0; i < 4; i++) r.push(Object.keys(w({})).join(''), Object.keys(v({})).join(''), Object.keys(w({y: 0})).join('')); r.join()
//// constructor whose instances get more than 64 properties
function C() { for (var i = 0; i < 70; i++) this['p' + i] = i; this.last = 1; } var a = new C(), b = new C(), c = new C(); [Object.keys(c).length, c.last, c.p69, Object.keys(a).join() === Object.keys(c).join()]
//// literals with getters, repeated names, computed and index names
var r = []; for (var i = 0; i < 4; i++) { var o = {a: i, 1: 'x', get b() { return this.a; }, ['c' + i % 2]: 2, a: i + 1, '0': 'y', __proto__: {up: 3}, last: 4}; r.push(JSON.stringify(o), o.up); } r.join(' ')
//// a literal property over an accessor of the same name
var r = []; for (var i = 0; i < 4; i++) { var o = {get a() { return 1; }, a: 2}, p = {a: 1, get a() { return 3; }}; r.push(o.a, p.a, Object.keys(o).join()); } r.join()
//// literals do not call setters of Object.prototype
var log = []; function f(i) { return {hit: i}; } f(0); f(1); Object.defineProperty(Object.prototype, 'hit', {set: function (v) { log.push(v); }, configurable: true}); var r = [f(2).hit, f(3).hit, log.length]; delete Object.prototype.hit; r
//// methods of strings, numbers and booleans, replaced and shadowed
function f(v) { return v.toString(); } var r = [], s = String.prototype.toString; for (var i = 0; i < 9; i++) { if (i === 3) String.prototype.toString = function () { return typeof this; }; if (i === 6) String.prototype.toString = s; r.push(f('s'), f(i), f(true), f(new String('w'))); } r.join()
//// inherited by strings from Object.prototype
function f(v) { return v.extra; } var r = []; for (var i = 0; i < 6; i++) { if (i === 2) Object.prototype.extra = 1; if (i === 4) String.prototype.extra = 2; r.push(f('s'), f(4), f({})); } delete Object.prototype.extra; delete String.prototype.extra; r.push(f('s'), f(4), f({})); r.join()
//// getter on String.prototype sees the primitive
Object.defineProperty(String.prototype, 'kind', {get: function () { 'use strict'; return typeof this; }, configurable: true}); function f(v) { return v.kind; } var r = [f('a'), f('b'), f(Object('c')), f('d')]; delete String.prototype.kind; r.push(f('e')); r
//// length of strings and what is like them
function f(v) { return v.length; } var r = []; for (var i = 0; i < 3; i++) r.push(f('abc'), f([1, 2]), f(function (a) {}), f(Object('four')), f({length: 9}), f(5), f({}), f(new Uint8Array(3))); r.join()
//// null and undefined at a warm place
function f(v) { return v.m; } var r = []; [{m: 1}, 's', null, undefined, {m: 2}, null].forEach(function (v) { try { r.push(f(v)); } catch (e) { r.push(e.name); } }); r.join()
//// symbols and bigints at a warm place
function f(v) { return typeof v.toString(); } var r = []; for (var i = 0; i < 3; i++) r.push(f(Symbol('q')), f(10n), f(1), f('x')); r.join()
//// functions keep their own properties
function make(i) { return function named(a, b) { return i; }; } var r = []; for (var i = 0; i < 4; i++) { var f = make(i); if (i === 1) f.extra = 1; if (i === 2) delete f.name; r.push(Object.getOwnPropertyNames(f).join('+'), f.length, f.name, f(), f.prototype.constructor === f, Object.keys(f.prototype).length); } r.join()
//// functions made after their properties were redefined
function make() { return function () {}; } var a = make(), b = make(); Object.defineProperty(a, 'name', {value: 'renamed'}); a.prototype = 5; var c = make(); [a.name, a.prototype, b.name, typeof b.prototype, c.name, c.length, Object.getPrototypeOf(c) === Function.prototype, JSON.stringify(Object.getOwnPropertyDescriptor(c, 'length')), JSON.stringify(Object.getOwnPropertyDescriptor(c, 'prototype')), JSON.stringify(Object.getOwnPropertyDescriptor(c.prototype, 'constructor').enumerable)]
//// methods, arrows, getters and classes made again and again
var r = []; for (var i = 0; i < 4; i++) { var o = {m(a) { return i; }, get g() { return 1; }}, h = (x, y) => x, C = class K { k() { return 2; } static s() { return 3; } }; r.push('prototype' in o.m, o.m.name, 'prototype' in h, h.name, h.length, C.name, new C().k(), C.s(), Object.getOwnPropertyDescriptor(o, 'g').get.name); try { new o.m(); } catch (e) { r.push(e.name); } } r.join()
//// generator and async functions between plain ones
var r = []; for (var i = 0; i < 3; i++) { var a = function () {}, g = function* () { yield 1; }, s = async function () {}; r.push('constructor' in a.prototype, g.prototype.hasOwnProperty('constructor'), 'prototype' in s, Object.getPrototypeOf(g) === Object.getPrototypeOf(a)); } r.join()
//// long and empty function names
var o = {['x'.repeat(300)]: function () {}, ['']: function () {}}, r = []; for (var i = 0; i < 3; i++) { var p = {['y'.repeat(200 + i)]: () => 1}; r.push(p[Object.keys(p)[0]].name.length); } r.push(o['x'.repeat(300)].name.length, o[''].name === ''); r
//// answers after garbage was collected
function P() { this.a = 1; this.b = {c: 2}; } P.prototype.m = function () { return this.a + this.b.c; }; function f(o) { return o.m(); } var s = 0, keep = []; for (var i = 0; i < 30000; i++) { var o = new P(); s += f(o); var g = function () { return i; }; if (i % 5000 === 0) { keep.push(o, g); } } keep = keep.map(function (k) { return typeof k === 'function' ? k.name + k.length : f(k); }); [s, keep.join()]
//// prototypes that come and go
function f(o) { return o.v; } var s = 0; for (var i = 0; i < 5000; i++) { var P = {v: i % 7}, o = Object.create(P); s += f(o); s += f(o); } s
//// classes at one place
class A { v() { return 1; } } class B extends A { v() { return super.v() + 1; } } class C extends B {} class D { v() { return 7; } } function f(o) { return o.v(); } var os = [new A(), new B(), new C(), new D(), Object.create(new C())], r = []; for (var i = 0; i < 15; i++) { if (i === 10) C.prototype.v = function () { return 'c'; }; r.push(f(os[i % 5])); } r.join()
//// this of plain calls
function s() { return this === globalThis; } function t() { 'use strict'; return this; } var r = []; for (var i = 0; i < 2; i++) r.push(s(), t() === undefined, s.call(null), t.call(null) === null, typeof (function () { return this; }).call(5), typeof t.call(5), s.call(globalThis)); r.join()
//// more and fewer arguments than parameters
function f(a, b, c) { var d; return [a, b, c, d, arguments.length].join('/'); } function g(a, b) { var x; var y; return [a, b, x, y].join('/'); } function h() { var z; return z; } [f(), f(1), f(1, 2, 3), f(1, 2, 3, 4, 5), g(), g(1), g(1, 2), g(1, 2, 3, 4), h(), h(1, 2, 3), [3, 1, 2].map(g).join()]
//// a call that throws leaves the caller as it was
function bad(a) { var x = a; try { throw x; } finally { x = 0; } } function f(n) { var k = n, r = 0; for (var i = 0; i < 3; i++) { try { bad(i, 1, 2); } catch (e) { r += e + k; } } return r; } [f(1), f(2)]
//// return from inside try and loops
function f(o) { for (var k in o) { try { for (var v of [1, 2]) { if (v === 2) return k + v; } } finally { o.done = 1; } } } var o = {a: 1}; [f(o), o.done, f(o), 'end'].join()
//// with, eval and a warm place
function f(o) { with (o) { return m; } } function g(o, s) { return eval(s); } var P = {m: 1}, o = Object.create(P), r = []; for (var i = 0; i < 4; i++) { if (i === 2) o.m = 5; r.push(f(o), g(o, 'o.m')); } r.join()
//// global object as the receiver
var self = this; function w(v) { self.fresh = v; } function f() { return self.fresh; } var r = []; for (var i = 0; i < 4; i++) { w(i); r.push(f(), typeof fresh); delete self.fresh; r.push(typeof fresh); } r.join()
