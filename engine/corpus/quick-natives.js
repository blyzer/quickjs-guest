//// header note
// push, pop, charCodeAt, a few Math functions and a store right after the last element of an array have a short way for
// the plain case. Every case here is next to that case, or has it change under a call site that took it before.
//// one call site for push, over arrays of every kind
class Sub extends Array {} var log = [];
function kind(f) { var a = f(), r; try { r = a.push(7); } catch (e) { r = e.name; } log.push(r + ':' + a.length + ':' + Object.keys(a).join('.')); }
var ro = function () { var a = [1, 2]; Object.defineProperty(a, 'length', {writable: false}); return a; };
[() => [1], () => [], () => [1, , 3], () => new Array(3), () => new Array(9000), () => Object.freeze([1]), () => Object.seal([1]),
  () => Object.preventExtensions([1]), ro, () => { var a = [1]; a[5000000] = 2; return a; }, () => Sub.from([1, 2]), () => new Proxy([1], {}),
  () => ({length: 2, push: [].push}), () => Object.setPrototypeOf([1], {push: [].push}), () => { var a = [1]; a.push = function (v) { return 'own' + v; }; return a; },
  () => [1]].forEach(kind); log.join(' ')
//// one call site for pop, over arrays of every kind
class Sub extends Array {} var log = [];
function kind(f) { var a = f(), r; try { r = a.pop(); } catch (e) { r = e.name; } log.push(r + ':' + a.length + ':' + Object.keys(a).join('.')); }
var ro = function () { var a = [1, 2]; Object.defineProperty(a, 'length', {writable: false}); return a; };
[() => [1], () => [], () => [1, , 3], () => [1, , ], () => new Array(3), () => new Array(9000), () => Object.freeze([1]), () => Object.seal([1]),
  () => Object.preventExtensions([1]), ro, () => { var a = [1]; a[5000000] = 2; return a; }, () => Sub.from([1, 2]), () => new Proxy([1], {}),
  () => ({length: 2, 1: 'x', pop: [].pop}), () => [undefined], () => [1]].forEach(kind); log.join(' ')
//// a store after the last element, over arrays of every kind
class Sub extends Array {} var log = [];
function put(a, i, v) { 'use strict'; a[i] = v; }
function kind(f) { var a = f(), r = 'ok'; try { put(a, a.length, 7); } catch (e) { r = e.name; } log.push(r + ':' + a.length + ':' + Object.keys(a).join('.')); }
var ro = function () { var a = [1, 2]; Object.defineProperty(a, 'length', {writable: false}); return a; };
[() => [1], () => [], () => [1, , 3], () => new Array(3), () => new Array(9000), () => Object.freeze([1]), () => Object.seal([1]),
  () => Object.preventExtensions([1]), ro, () => { var a = [1]; a[5000000] = 2; return a; }, () => Sub.from([1, 2]), () => new Proxy([1], {}),
  () => ({length: 2}), () => new Uint8Array(2), () => (function () { return arguments; })(1, 2), () => [1]].forEach(kind); log.join(' ')
//// a store into a hole, over arrays of every kind
function put(a, i, v) { 'use strict'; a[i] = v; } var log = [];
function kind(f) { var a = f(), r = 'ok'; try { put(a, 1, 7); } catch (e) { r = e.name; } log.push(r + ':' + a.length + ':' + Object.keys(a).join('.')); }
var ro = function () { var a = [1, , 2]; Object.defineProperty(a, 'length', {writable: false}); return a; };
[() => [1, , 3], () => new Array(3), () => new Array(9000), () => Object.freeze([1, , 3]), () => Object.seal([1, , 3]), () => Object.preventExtensions([1, , 3]), ro].forEach(kind); log.join(' ')
//// a setter on Array.prototype comes and goes under one push site
var seen = ''; function add(a, v) { return a.push(v); } var r = [];
for (var i = 0; i < 6; i++) {
  if (i === 2) Object.defineProperty(Array.prototype, 1, {set: function (v) { seen += v; }, configurable: true});
  if (i === 4) delete Array.prototype[1];
  var a = [0]; r.push(add(a, i) + '/' + a.length + '/' + (1 in a));
}
r.join() + ' ' + seen
//// a read-only element of Array.prototype stops a store and a push
function add(a, v) { 'use strict'; a[a.length] = v; return a.length; } function push(a, v) { return a.push(v); } var r = [];
for (var f of [add, push]) for (var i = 0; i < 3; i++) {
  if (i === 1) Object.defineProperty(Array.prototype, '1', {value: 0, writable: false, configurable: true});
  if (i === 2) delete Array.prototype[1];
  var a = [0], x; try { x = f(a, i); } catch (e) { x = e.name; } r[r.length] = x + '/' + a.length;
}
r.join()
//// a plain element of Array.prototype is hidden by a push and a store
Array.prototype[1] = 'p'; var a = [0]; a.push(1); var b = [0]; b[1] = 2; var c = [0]; c[c.length] = 3; var d = [0, , 5]; d[1] = 4; var r = [a, b, c, d].join('|'); delete Array.prototype[1]; Array.prototype.length = 0; r
//// Array.prototype is itself the array
var p = Array.prototype, r = [p.push(4), p.length, p.pop(), p.length]; p[p.length] = 5; r.push(p.length, [][0]); p.length = 0; r.join()
//// push and pop are replaced while a loop runs
var a = [], push = a.push, pop = a.pop, r = ''; for (var i = 0; i < 6; i++) { if (i === 3) { Array.prototype.push = function (v) { r += 'p' + v; return push.call(this, v); }; Array.prototype.pop = function () { r += 'q'; return pop.call(this); }; } a.push(i); a.push(i); a.pop(); }
Array.prototype.push = push; Array.prototype.pop = pop; r + a.join()
//// push with no, one, two and many arguments
var a = []; var r = [a.push(), a.push(1), a.push(2, 3), a.push(...[4, 5, 6]), a.push(...[7]), a.push(...[])]; r.join() + ' ' + a.join()
//// pop with arguments
var a = [1, 2, 3]; [a.pop(5), a.pop(5, 6), a.length].join()
//// push and pop called in other ways
var a = [1]; [[].push.call(a, 2), [].push.apply(a, [3]), Reflect.apply([].push, a, [4]), [].push.bind(a, 5)(), (0, a.push).call(a, 6), [].pop.call(a), a.join()].join('|')
//// push and pop without an object
var push = [].push, pop = [].pop, r = []; for (var v of [undefined, null, 5, 'ab', true]) for (var f of [push, pop]) { try { r.push(f.call(v, 1)); } catch (e) { r.push(e.name); } } r.join()
//// push and pop are no constructors
var a = [1], r = []; for (var f of [a.push, a.pop, 'a'.charCodeAt, Math.floor, Math.max]) { try { new f(1); r.push('made'); } catch (e) { r.push(e.name); } } r.join()
//// push of the array itself and of a value nothing else holds
var a = []; a.push(a); for (var i = 0; i < 300; i++) a.push({n: i, s: 'x' + i}); var s = 0; for (var i = 1; i < a.length; i++) s += a[i].n + a[i].s.length; [a[0] === a, s].join()
//// pop gives a value nothing else holds
var a = [], s = 0; for (var i = 0; i < 300; i++) a[a.length] = {n: [i]}; while (a.length) { var o = a.pop(), junk = {o: [i]}; s += o.n[0]; } s
//// push next to the largest length
var o = {length: 4294967295, push: [].push}; var r = [o.push(1), o.length, o[4294967295]]; var a = []; a.length = 4294967295; try { a.push(1); } catch (e) { r.push(e.name, a.length); } r.join()
//// a store at the largest index
var a = []; a[4294967294] = 1; a[4294967295] = 2; a[-1] = 3; a[-0] = 4; a[0.5] = 5; [a.length, Object.keys(a).join()].join(' ')
//// a store far past the end leaves holes
var a = [1]; a[3] = 2; a[a.length] = 3; a[1] = 4; [a.length, 2 in a, a.join()].join(' ')
//// a store with a key that changes the array
var a = [1, 2], k = {toString: function () { a.length = 0; return '2'; }}; a[k] = 9; var b = [1]; b[b.length] = b.pop(); [a.length, a.join('-'), b.length, b.join('-')].join(' ')
//// the array of a rest parameter and of a literal grow
function f(...r) { r.push(1); r[r.length] = 2; return r; } var l = [1, 2, ...[3, 4], , 5]; l.push(6); l[l.length] = 7; f(8, 9).join() + ' ' + l.join() + ' ' + l.length
//// length made read-only between two pushes
var a = [1], r = []; for (var i = 0; i < 3; i++) { try { r.push(a.push(i)); } catch (e) { r.push(e.name); } if (i === 1) Object.defineProperty(a, 'length', {writable: false}); } r.join() + ' ' + a.length
//// an accessor on an index makes the array another kind
var a = [1, 2], log = []; Object.defineProperty(a, '2', {get: function () { return 'g'; }, set: function (v) { log.push(v); }, configurable: true}); a.push(3); a[2] = 4; a[3] = 5; [a.length, a.pop(), a.pop(), a.length, log.join()].join()
//// a read-only last element stays
var a = [1, 2]; Object.defineProperty(a, '1', {configurable: false}); var r; try { r = a.pop(); } catch (e) { r = e.name; } [r, a.length].join()
//// map and filter over sources that change, with a species
class S extends Array {} var s = S.from([1, 2, 3]); var m = s.map(x => x * 2), f = s.filter(x => x > 1); class P { static get [Symbol.species]() { return function (n) { return new Proxy([], {defineProperty: function (t, k, d) { log += k; return Reflect.defineProperty(t, k, d); }}); }; } }
var log = ''; var a = [1, 2, 3]; a.constructor = P; var q = a.filter(x => x !== 2); [m instanceof S, m.join(), f.length, q.length, log].join(' ')
//// a species whose elements cannot be defined
var a = [1, 2, 3], r = []; for (var make of [() => Object.freeze([]), () => Object.preventExtensions([0]), () => { var x = [9]; Object.defineProperty(x, 'length', {writable: false}); return x; }, () => { var x = [9]; Object.defineProperty(x, '0', {value: 1, writable: false}); return x; }]) { a.constructor = {[Symbol.species]: make}; a.constructor[Symbol.species] = function () { return make(); }; try { r.push(a.filter(x => x < 3).join('-')); } catch (e) { r.push(e.name); } } r.join()
//// charCodeAt inside, outside and with other arguments
var s = 'a\u00e9\ud83d\ude00'; [0, 1, 2, 3, 4, -1, 0.5, 1.9, -0.5, NaN, Infinity, -Infinity, 4294967296, 4294967297, undefined, null, '1', true, {valueOf: () => 1}].map(i => s.charCodeAt(i)).join() + ' ' + s.charCodeAt() + ' ' + s.charCodeAt(1, 2)
//// charCodeAt of ropes and slices
var s = ''; for (var i = 0; i < 40; i++) s += 'abc' + i; var t = s.slice(5, 60) + s, n = 0; for (var i = 0; i < t.length; i++) n += t.charCodeAt(i) * (i % 7); n
//// charCodeAt of what is no string
var f = ''.charCodeAt, r = [new String('xyz').charCodeAt(1), f.call(1234, 1), f.call({toString: () => 'q'}, 0), f.call(true, 0)]; try { f.call(null, 0); } catch (e) { r.push(e.name); } try { 'a'.charCodeAt(1n); } catch (e) { r.push(e.name); } try { 'a'.charCodeAt(Symbol()); } catch (e) { r.push(e.name); } r.join()
//// charCodeAt replaced on the prototype
var old = String.prototype.charCodeAt, r = []; for (var i = 0; i < 4; i++) { if (i === 2) String.prototype.charCodeAt = () => 'mine'; r.push('abcd'.charCodeAt(i)); } String.prototype.charCodeAt = old; r.join()
//// Math functions of numbers at the edges
function show(x) { return Object.is(x, -0) ? '-0' : String(x); } var v = [0, -0, 0.5, -0.5, 1.5, -1.5, 2.5, 0.49999999999999994, 4503599627370495.5, 1e300, -1e300, 5e-324, NaN, Infinity, -Infinity];
v.map(x => [Math.floor(x), Math.ceil(x), Math.round(x), Math.trunc(x), Math.abs(x), Math.sqrt(x)].map(show).join()).join(' ')
//// Math.max and Math.min of two numbers
function show(x) { return Object.is(x, -0) ? '-0' : String(x); } var v = [0, -0, 1, -1, NaN, Infinity, -Infinity]; var r = []; for (var a of v) for (var b of v) r.push(show(Math.max(a, b)), show(Math.min(a, b))); r.join()
//// Math functions with other arguments
var log = '', o = n => ({valueOf: () => { log += n; return n; }}); [Math.max(), Math.min(), Math.max(3), Math.max('4', 2), Math.max(1, 2, 3), Math.max(NaN, o(1)), Math.max(o(5), o(6)), Math.min(o(7), 1), Math.floor(), Math.floor('1.5'), Math.floor(1.5, o(8)), Math.floor(o(2.5)), Math.abs(null), Math.sqrt(true), Math.round([2.5]), log].join()
//// Math functions that throw
var r = []; for (var f of [Math.floor, Math.max, Math.sqrt]) for (var v of [1n, Symbol()]) { try { f(v, 1); r.push('ok'); } catch (e) { r.push(e.name); } } r.join()
//// a call site that sees built-ins, scripts, bound functions and proxies
var fs = [Math.floor, x => x + 0.25, Math.floor.bind(null, 7.5), new Proxy(Math.floor, {}), Math.max, {}, undefined, Math.floor], r = []; for (var i = 0; i < 16; i++) { var f = fs[i % 8]; try { r.push(f(i + 0.5)); } catch (e) { r.push(e.name + e.message.length); } } r.map(x => String(x).slice(0, 9)).join()
//// in a generator, an async function, with and direct eval
var a = [1]; function* g() { a.push(yield a.pop()); a[a.length] = yield a.length; } var it = g(); var r = [it.next().value, it.next('x').value, it.next('y').done]; with (a) { push('w'); r.push(pop()); } eval('a.push(3); a[a.length] = 4'); r.join() + ' ' + a.join()
