//// write to a frozen array through the fused path, sloppy
function f(a, i, v) { a[i] = v; } var a = Object.freeze([1, 2, 3]); f(a, 0, 9); f(a, 1, 9); a.join()
//// write to a frozen array, strict throws
function f(a, i, v) { 'use strict'; a[i] = v; } var a = Object.freeze([1, 2, 3]); var r; try { f(a, 0, 9); r = 'no' } catch (e) { r = e.constructor.name } r + ':' + a.join()
//// a non-writable element
function f(a, i, v) { a[i] = v; } var a = [1, 2, 3]; Object.defineProperty(a, 1, { writable: false }); f(a, 1, 9); f(a, 0, 8); a.join()
//// a non-writable element, strict
function f(a, i, v) { 'use strict'; a[i] = v; } var a = [1, 2, 3]; Object.defineProperty(a, 1, { writable: false }); var r; try { f(a, 1, 9); r = 'no' } catch (e) { r = e.constructor.name } r + ':' + a.join()
//// a sealed array still allows writes
function f(a, i, v) { a[i] = v; } var a = Object.seal([1, 2, 3]); f(a, 0, 9); a.join()
//// a non-extensible array: present writes ok, holes not
function f(a, i, v) { a[i] = v; } var a = Object.preventExtensions([1, , 3]); f(a, 0, 9); f(a, 1, 8); a.join()
//// setter and getter elements
function f(a, i, v) { a[i] = v; return a[i]; } var log = []; var a = [1, 2, 3]; Object.defineProperty(a, 1, { get: function () { return 'g' }, set: function (v) { log.push(v) } }); [f(a, 1, 7), f(a, 0, 5), log.join()].join()
//// element read of a frozen array and of a typed array, a string, an arguments object
function r(a, i) { return a[i]; } var args = (function () { return arguments })(5, 6, 7); [r(Object.freeze([4, 5]), 1), r(new Uint8Array([9, 8]), 1), r('xyz', 2), r(args, 1)].join()
//// arguments object mapped to a parameter, write through the fused path
function f(a) { var o = arguments; function w(x, i, v) { x[i] = v } w(o, 0, 'new'); return a + ':' + o[0] } f('old')
//// write to an array-like through the fused path: typed array with out-of-range and conversion
function w(a, i, v) { a[i] = v } var t = new Uint8Array(3); w(t, 0, 300); w(t, 5, 1); w(t, 1, '7'); [t[0], t[1], t[5], t.length].join()
//// array subclass with a setter on the prototype for an index it has not got
function w(a, i, v) { a[i] = v } var log = []; Object.defineProperty(Array.prototype, 4, { set: function (v) { log.push('proto ' + v) }, configurable: true }); var a = [1, 2]; w(a, 4, 'x'); w(a, 0, 'y'); delete Array.prototype[4]; log.join() + ':' + a.length + ':' + a[0]
//// hole with a prototype element is read through the chain
Array.prototype[1] = 'P'; function r(a, i) { return a[i] } var out = [r([1, , 3], 1), r([1, 2, 3], 1)].join(); delete Array.prototype[1]; out
//// index edge cases: negative, fractional, NaN, -0, 2**32-1, string index
function r(a, i) { return a[i] } var a = [10, 20, 30]; a[-1] = 'neg'; a[1.5] = 'frac'; a['2'] = 'str'; a[4294967295] = 'max'; [r(a, -1), r(a, 1.5), r(a, NaN), r(a, -0), r(a, 4294967295), r(a, '2'), r(a, 4294967294), a.length].join()
//// writes that grow the array use the slow path and keep length right
function w(a, i, v) { a[i] = v } var a = []; for (var k = 0; k < 6; k++) w(a, k, k * 2); w(a, 10, 'z'); [a.length, a[3], a[7], a[10]].join()
//// length shrink then write past the new length
function w(a, i, v) { a[i] = v } var a = [1, 2, 3, 4]; a.length = 2; w(a, 3, 'q'); [a.length, a[2], a[3]].join()
//// a proxy and a class instance with index keys
function r(a, i) { return a[i] } function w(a, i, v) { a[i] = v } var log = []; var p = new Proxy([1, 2], { get(t, k, rc) { log.push('get ' + String(k)); return Reflect.get(t, k, rc) }, set(t, k, v, rc) { log.push('set ' + String(k)); return Reflect.set(t, k, v, rc) } }); r(p, 1); w(p, 0, 9); log.join()
//// collection while a fused element op holds its operands
function f() { var a = [{x: 1}, {x: 2}]; var k = {valueOf: function () { var j = []; for (var i = 0; i < 4000; i++) j.push({i: i}); return 1 }}; var s = 0; for (var n = 0; n < 5; n++) { s += a[k].x } return s } f()
//// a compare-and-branch with mixed types in a loop
function f(n) { var c = 0; var lim = '3'; for (var i = 0; i < lim; i++) c += i; for (var j = 0; j < {valueOf: function () { return 2 }}; j++) c += 10; return c } f()
//// step on a non-number local: string, BigInt, undefined, object with valueOf
function f() { var s = '5'; s++; var b = 7n; b--; var u; u++; var o = { valueOf: function () { return 3 } }; o++; return [s, b, u, typeof o, o].join() } f()
//// steps on a captured variable and a let in a loop with closures
function f() { var fs = []; for (let i = 0; i < 3; i++) { fs.push(function () { return i }) } var c = 0; function inc() { c++ } inc(); inc(); return fs.map(function (g) { return g() }).join() + ':' + c } f()
//// a loop counter modified in the body and a compare against a getter
var calls = 0; var lim = { get n() { calls++; return 3 } };
function f() { var t = 0; for (var i = 0; i < lim.n; i++) { t += i; if (i === 1) { i++ } } return t + ':' + calls } f()
