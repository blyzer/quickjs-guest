//// header note
// Reads and writes of globals go through a cache that has a copy of each value: every other way to change a global
// must be seen by it, and every case is a loop, so that the cache knows the name before the change.
//// a write through the global object is seen
var g = 1, out = []; function get() { return g; } for (var i = 0; i < 6; i++) { out.push(get()); if (i === 1) globalThis.g = 'dot'; if (i === 2) globalThis['g'] = 'elem'; if (i === 3) this.g++; if (i === 4) g = 'name'; } out.join()
//// a write to the name is seen through the global object
var g = 0, out = []; for (var i = 0; i < 4; i++) { g++; out.push(globalThis.g, this['g']); } g--; ++g; --g; out.push(globalThis.g); out.join()
//// Object.assign, defineProperty and Reflect.set write the copy
var g = 1, out = []; function get() { return g; } get(); Object.assign(globalThis, {g: 2}); out.push(get()); Object.defineProperty(globalThis, 'g', {value: 3}); out.push(get()); Reflect.set(globalThis, 'g', 4); out.push(get()); Reflect.set({}, 'g', 5, globalThis); out.push(get()); Reflect.defineProperty(globalThis, 'g', {value: 6, writable: true, enumerable: true, configurable: false}); out.push(get()); out.join()
//// a write through with, eval and a method with the global object as this
var g = 1, out = []; function get() { return g; } get(); with (globalThis) { g = 2; } out.push(get()); (0, eval)('g = 3'); out.push(get()); eval('g = 4'); out.push(get()); (function () { this.g = 5; }).call(globalThis); out.push(get()); (function () { this.g += 1; })(); out.push(get()); out.join()
//// a write through an object that inherits from the global object makes an own property
var g = 1; function get() { return g; } get(); var o = Object.create(globalThis); o.g = 2; [get(), o.g, globalThis.g, Reflect.set(globalThis, 'g', 9, o), get(), o.g].join()
//// a write through a proxy of the global object
var g = 1, log = []; function get() { return g; } get(); var p = new Proxy(globalThis, {set: function (t, k, v, r) { log.push(k); t[k] = v * 2; return true; }}); p.g = 5; log.push(get()); new Proxy(globalThis, {}).g = 7; log.push(get()); log.join()
//// a deleted global is gone, and may come back
g = 1; var out = []; function get() { try { return g; } catch (e) { return e.name + ': ' + e.message; } } out.push(get(), get()); out.push(delete globalThis.g); out.push(get(), typeof g); g = 2; out.push(get()); delete g; out.push(get()); out.join('|')
//// deleting one global leaves the values of the others in place
a1 = 1; b1 = 2; c1 = 3; var out = []; function all() { return a1 + b1 * 10 + c1 * 100; } out.push(all()); a1 = 4; delete zz1; out.push(all()); zz1 = 0; delete globalThis.zz1; b1 = 5; out.push(all(), globalThis.b1); delete a1; c1++; out.push(typeof a1, b1, c1, globalThis.c1); out.join()
//// many globals that come and go
var out = []; function f() { return kept; } kept = 0; for (var i = 0; i < 300; i++) { globalThis['t' + i] = i; kept++; if (i % 3) delete globalThis['t' + (i - 1)]; if (f() !== i + 1 || globalThis.kept !== i + 1) out.push(i); } out.push(kept, t299, typeof t298, typeof t297); out.join()
//// a data property that becomes an accessor and back
var log = []; g = 1; function get() { return g; } function set(v) { g = v; } set(get() + 1); Object.defineProperty(globalThis, 'g', {get: function () { log.push('get'); return 'got'; }, set: function (v) { log.push('set ' + v); }, configurable: true}); log.push(get()); set(5); g++; log.push(typeof g); Object.defineProperty(globalThis, 'g', {value: 8, writable: true}); log.push(get()); set(9); log.push(get(), globalThis.g); log.join()
//// a global that becomes read-only
var g = 1, out = []; function bump() { g++; } function strict() { 'use strict'; g++; } bump(); Object.defineProperty(globalThis, 'g', {writable: false}); bump(); g = 7; out.push(g); try { strict(); } catch (e) { out.push(e.name); } out.push(g, globalThis.g); out.join()
//// undefined, NaN and Infinity cannot be written
var out = []; for (var i = 0; i < 3; i++) { undefined = 1; NaN = 2; Infinity = 3; NaN++; Infinity--; out.push(undefined, NaN, Infinity); } try { (function () { 'use strict'; undefined++; })(); } catch (e) { out.push(e.name); } out.join()
//// a lexical global and one of the global object with the same name
globalThis.shadow = 'object'; var out = []; function get() { return shadow; } out.push(get(), get()); (0, eval)('var other = 1'); out.push(get()); shadow = 'written'; out.push(globalThis.shadow); out.join()
//// let and const: the temporal dead zone, then the value
var out = []; function get() { try { return x; } catch (e) { return e.name; } } function set(v) { try { x = v; return 'ok'; } catch (e) { return e.name; } } function step() { try { x++; return 'ok'; } catch (e) { return e.name; } } out.push(get(), set(1), step(), get()); let x = 5; out.push(get(), set(6), get(), step(), get()); globalThis.x = 'object'; out.push(get(), globalThis.x, set(8), globalThis.x, x); out.join()
//// const cannot be written, however often
const k = 5; var out = []; function step() { k++; } function set() { k = 1; } for (var i = 0; i < 3; i++) { out.push(k); try { step(); } catch (e) { out.push(e.name); } try { set(); } catch (e) { out.push(e.name); } try { --k; } catch (e) { out.push(e.name); } } out.push(k); out.join()
//// a class and a function as globals that are written again
var out = []; class C { m() { return 1; } } function f() { return 'f'; } function call() { return f() + new C().m(); } out.push(call()); C = class { m() { return 2; } }; f = function () { return 'g'; }; out.push(call()); globalThis.f = function () { return 'h'; }; out.push(call(), C.name); out.join()
//// a built-in that the script replaced
var out = []; function m(x) { return Math.max(x, 2); } out.push(m(1)); Math.max = function (a, b) { return 'mine ' + a + b; }; out.push(m(1)); Math = {max: function () { return this === Math; }}; out.push(m(1)); globalThis.Math = {max: function () { return arguments.length; }}; out.push(m(1)); delete globalThis.Math; try { m(1); } catch (e) { out.push(e.message); } out.join()
//// steps of a global that is no number
var out = []; function step() { v++; return v; } var v = '5'; out.push(step(), typeof v); v = 5n; out.push(step(), typeof v); v = null; out.push(step()); v = undefined; out.push(step()); v = {valueOf: function () { out.push('valueOf'); return 41; }}; out.push(step()); v = true; --v; out.push(v); v = [7]; v--; out.push(v); v = Symbol('s'); try { v++; } catch (e) { out.push(e.name, typeof v); } out.join()
//// the value of a step
var n = 5, a = []; a.push(n++, n, ++n, n, n--, n, --n, n); var b = n++ + n++; for (; n < 20; n++) ; for (; n > 10; --n) ; a.push(b, n); a.join()
//// the value of a script that ends with a step
var n = 5; n++; n++
//// the value of a script that ends with a prefix step
var n = 5; ++n
//// a step whose value is kept in a loop
var n = 0, r; while (n < 5) n++
//// a step of a name that is not there
var out = []; try { nowhere++; } catch (e) { out.push(e.message); } try { --nowhere; } catch (e) { out.push(e.message); } out.push(typeof nowhere); out.join()
//// steps past the safe integers, and of -0, NaN and Infinity
var n = 9007199254740991; n++; n++; var a = [n]; n = -0; n++; a.push(n); n = 0; n--; n++; a.push(1 / n); n = NaN; n++; a.push(n); n = -Infinity; n++; a.push(n); n = 0.1; n++; a.push(n); a.join()
//// two globals compared
var out = [], a, b; function t() { var r = ''; if (a < b) r += 'l'; if (a <= b) r += 'm'; if (a > b) r += 'g'; if (a >= b) r += 'h'; if (a === b) r += 'e'; if (a !== b) r += 'n'; return r; } var vals = [0, -0, NaN, 1, '1', 'a', null, undefined, true, 1n, [1], Infinity]; for (var i = 0; i < vals.length; i++) for (var j = 0; j < vals.length; j++) { a = vals[i]; b = vals[j]; out.push(t()); } out.join()
//// two globals compared: valueOf in order, and it changes the second
var log = []; var a = {valueOf: function () { log.push('a'); b = 10; return 5; }}, b = {valueOf: function () { log.push('b'); return 1; }}; if (a < b) log.push('less'); else log.push('not less'); if (a < b) log.push('less'); else log.push('not less'); log.join()
//// two globals: a getter of the first changes the second
var log = [], y = 1; Object.defineProperty(globalThis, 'x', {get: function () { log.push('x'); y = 100; return 50; }, configurable: true}); function f(p, q) { return p + '/' + q; } y; log.push(f(x, y)); y = 1; if (x < y) log.push('less'); y = 1; log.push([x, y].join()); log.join()
//// two globals: the first throws, or the second
var out = [], there = 1; function f(p, q) { return p + q; } function t1() { return f(missing1, there); } function t2() { return f(there, missing2); } function t3() { if (there < missing3) return 1; } [t1, t2, t3].forEach(function (t) { try { t(); } catch (e) { out.push(e.message); } }); out.join()
//// an element of a global: holes, prototypes, accessors, strings, typed arrays, proxies
var out = [], a; function at(i) { return a[i]; } a = [1, , 3]; Array.prototype[1] = 'proto'; out.push(at(0), at(1), at(3), at(-1), at(0.5), at('0'), at('length')); delete Array.prototype[1]; out.push(at(1)); a = 'xyz'; out.push(at(1), at(5)); a = new Uint8Array([7, 8]); out.push(at(1), at(2)); a = {0: 'zero', get 1() { return 'got'; }}; out.push(at(0), at(1)); a = new Proxy([5], {get: function (t, k) { return 'p' + String(k); }}); out.push(at(0)); a = Object.freeze([9]); out.push(at(0)); a = null; try { at(0); } catch (e) { out.push(e.name); } a = undefined; try { at(0); } catch (e) { out.push(e.name); } out.join()
//// an element of a global: a getter and a key that replace the global
var out = [], a = [1, 2]; function at(i) { return a[i]; } Object.defineProperty(a, 0, {get: function () { a = 'new'; return this.length; }}); out.push(at(0), at(0)); a = {k: 'v'}; out.push(at({toString: function () { a = {k: 'w'}; return 'k'; }})); out.push(a.k); out.join()
//// a method of a global: getters, primitives, null and a missing one
var out = [], o; function call(x) { return o.m(x); } o = {m: function (x) { return this === o && x; }}; out.push(call(1)); o = {get m() { out.push('get'); return function (x) { return x + 1; }; }}; out.push(call(2)); o = Object.create({m: function () { return 'inherited'; }}); out.push(call(3)); String.prototype.m = function (x) { return typeof this + x; }; o = 'text'; out.push(call(4)); Number.prototype.m = function (x) { 'use strict'; return typeof this + x; }; o = 5; out.push(call(5)); o = {}; try { call(6); } catch (e) { out.push(e.name); } o = null; try { call(7); } catch (e) { out.push(e.name); } o = new Proxy({}, {get: function (t, k) { return function () { return k + 'trap'; }; }}); out.push(call(8)); out.join()
//// a method of a global: the getter replaces the global, and this stays the old one
var o = {get m() { o = 'changed'; return function () { return this.id + String(o); }; }, id: 'old '}; function call() { return o.m(); } call()
//// a global function called with this undefined
var out = []; function s() { 'use strict'; return this; } function l() { return this === globalThis; } function go() { return [s(), l()]; } out.push(go().join(), go().join()); var arrow = () => typeof this; out.push(arrow()); out.join()
//// a global function that throws or is no function, in try and finally
var out = [], h; function go() { try { return h(); } catch (e) { return e.name; } finally { out.push('fin'); } } h = 1; out.push(go()); h = function () { throw new RangeError('x'); }; out.push(go()); h = function () { return 'ok'; }; out.push(go()); out.join()
//// jumps into the middle of a pattern
var a = 1, b = 2, c = 0, out = []; for (var i = 0; i < 4; i++) { out.push((i % 2 ? a : b) < b ? 'l' : 'n', i > 1 ? a : b, (i && a, b)); (i % 2 ? a : c) ; c = i % 2 ? a : c; c++; if (i % 2 && a < b) c--; } out.push(c); out.join()
//// a generator that is stopped between reads of globals
var g = 1, h = 2, a = [10, 20]; function* gen() { while (g < h) { yield g; yield a[yield g]; g++; } return [g, h].join(':'); } var it = gen(), out = [], r; while (!(r = it.next(1)).done) { out.push(r.value); if (out.length === 3) h = 3; if (out.length === 5) globalThis.a = [30, 40]; } out.push(r.value); out.join()
//// direct eval declares a global that the function did not see before
var out = []; function get() { return typeof late === 'undefined' ? 'none' : late; } out.push(get()); eval('var late = 1'); out.push(get()); (0, eval)('var late = 2; function lateFn() { return late; }'); out.push(get(), lateFn()); out.push(delete globalThis.late, get()); out.join()
//// a frozen and a sealed global value in a loop
var o = Object.freeze({n: 1}), out = []; for (var i = 0; i < 3; i++) { o.n++; out.push(o.n); } o = Object.seal({n: 1}); for (i = 0; i < 3; i++) { o.n++; out.push(o.n); } out.join()
//// the global object is not extensible any more
var g = 1; function get() { return g; } get(); Object.preventExtensions(globalThis); g++; fresh = 1; [get(), typeof fresh, Object.isExtensible(globalThis), delete globalThis.g, g].join()
//// the global object is frozen
var g = 1, out = []; function step() { g++; return g; } out.push(step()); Object.freeze(globalThis); out.push(step(), globalThis.g); try { (function () { 'use strict'; g = 5; })(); } catch (e) { out.push(e.name); } out.join()
//// strings and objects that only a global holds
var s = '', o = null; for (var i = 0; i < 200; i++) { s = 'n' + i + s.slice(0, 5); o = {s: s, prev: o && o.s}; globalThis.t = [o]; } [s, o.s, o.prev, t[0] === o].join()
//// writes at one site through the global object and through others
var g = 1, out = []; function w(o, v) { o.g = v; } function get() { return g; } get(); for (var i = 0; i < 6; i++) { w(i % 2 ? globalThis : {g: 0}, i); out.push(get()); } for (i = 0; i < 6; i++) { w(globalThis, 'n' + i); out.push(get(), g); } out.join()
//// an object with all properties of the global object, and a write site that knows it first
// The names here are lexical: a few more properties, and the global object would have a shape of its own.
var g = 1; { const out = [], like = {}, w = (o, v) => { o.g = v; }, get = () => g; Object.getOwnPropertyNames(globalThis).forEach(n => Object.defineProperty(like, n, Object.getOwnPropertyDescriptor(globalThis, n))); for (let i = 0; i < 4; i++) w(like, i); out.push(get(), like.g); w(globalThis, 5); out.push(get(), like.g); w(like, 6); out.push(get(), like.g); out.join(); }
//// the global object gets a property that an object like it had before
{ const out = [], like = {}, w = (o, v) => { o.later = v; }, get = () => later; Object.getOwnPropertyNames(globalThis).forEach(n => Object.defineProperty(like, n, Object.getOwnPropertyDescriptor(globalThis, n))); like.later = 0; for (let i = 0; i < 4; i++) w(like, i); later = 'new'; out.push(get(), get(), like.later); w(globalThis, 5); out.push(get(), like.later); later = 6; out.push(get(), globalThis.later); later++; out.push(get(), globalThis.later); out.join(); }
//// one write site for the global object while it has few properties
var g = 1; { const out = [], w = (o, v) => { o.g = v; }, get = () => g; for (let i = 0; i < 6; i++) { w(i % 2 ? globalThis : { g: 0 }, i); out.push(get()); } for (let i = 0; i < 6; i++) { w(globalThis, 'n' + i); out.push(get(), g, globalThis.g); } out.join(); }
