//// header note
// Named property reads and writes remember the receiver's shape (and for a method, its prototype's
// shape) and skip the lookup next time. Each case warms such a site and then changes something the
// remembered answer depends on: the shape, the prototype, a flag, an accessor, the heap. The answer
// must follow the change.
//// read follows an added property
function f(o) { return o.x; } var a = {x: 1}; f(a); f(a); var b = {y: 0, x: 2}; [f(a), f(b), f({x: 3, y: 4})]
//// read after delete
function f(o) { return o.x; } var a = {x: 1, y: 2}; f(a); f(a); delete a.x; [f(a), a.y]
//// read after delete and re-add
function f(o) { return o.x; } var a = {x: 1, y: 2}; f(a); delete a.x; a.x = 7; [f(a), Object.keys(a).join()]
//// read after the property becomes an accessor
function f(o) { return o.x; } var a = {x: 1}; f(a); f(a); Object.defineProperty(a, 'x', {get: function () { return 9; }, configurable: true}); [f(a), f({x: 4})]
//// accessor receiver is not cached as data
function f(o) { return o.x; } var n = 0; var a = {get x() { return ++n; }}; [f(a), f(a), f(a)]
//// write after freeze
function w(o, v) { 'use strict'; o.x = v; } var a = {x: 1}; w(a, 2); w(a, 3); Object.freeze(a); var r; try { w(a, 4); r = 'no throw'; } catch (e) { r = e.name; } [r, a.x]
//// write after a property turns read-only
function w(o, v) { 'use strict'; o.x = v; } var a = {x: 1}; w(a, 2); Object.defineProperty(a, 'x', {writable: false}); var r; try { w(a, 5); r = 'no throw'; } catch (e) { r = e.name; } [r, a.x]
//// sloppy write to a read-only property is silent
function w(o, v) { o.x = v; } var a = {x: 1}; w(a, 2); Object.defineProperty(a, 'x', {writable: false}); w(a, 5); a.x
//// write after the property becomes a setter
function w(o, v) { o.x = v; } var log = []; var a = {x: 1}; w(a, 2); w(a, 3); Object.defineProperty(a, 'x', {set: function (v) { log.push(v); }, configurable: true}); w(a, 4); [log.join(), a.x]
//// write reaches a prototype setter on an object without the own property
function w(o, v) { o.x = v; } var log = []; var P = {}; Object.defineProperty(P, 'x', {set: function (v) { log.push(v); }, configurable: true}); var a = {x: 1}; w(a, 2); w(a, 3); var b = Object.create(P); w(b, 8); [log.join(), a.x, b.hasOwnProperty('x')]
//// write to an object whose prototype has a read-only property of that name
function w(o, v) { o.x = v; } var P = {}; Object.defineProperty(P, 'x', {value: 1, writable: false}); var a = {x: 1}; w(a, 2); var b = Object.create(P); w(b, 9); [a.x, b.x, b.hasOwnProperty('x')]
//// each object keeps its own slot
function f(o) { return o.x; } function w(o, v) { o.x = v; } var a = {x: 1, y: 0}, b = {x: 2, y: 0}; w(a, 10); w(b, 20); w(a, 11); [f(a), f(b), a.y, b.y]
//// method on the prototype, replaced
function P() {} P.prototype.m = function () { return 1; }; function c(o) { return o.m(); } var a = new P(); c(a); c(a); P.prototype.m = function () { return 2; }; [c(a), c(new P())]
//// method on the prototype, deleted
function P() {} P.prototype.m = function () { return 1; }; function c(o) { return o.m; } var a = new P(); c(a); c(a); delete P.prototype.m; [typeof c(a), typeof c(new P())]
//// method on the prototype, shadowed by an own property
function P() {} P.prototype.m = function () { return 1; }; function c(o) { return o.m(); } var a = new P(), b = new P(); c(a); c(b); a.m = function () { return 5; }; [c(a), c(b)]
//// prototype swapped
function c(o) { return o.m(); } var P = {m: function () { return 1; }}, Q = {m: function () { return 2; }}; var a = Object.create(P); c(a); c(a); Object.setPrototypeOf(a, Q); [c(a), c(Object.create(P))]
//// prototype removed
function c(o) { return o.m; } var P = {m: 1}; var a = Object.create(P); c(a); c(a); Object.setPrototypeOf(a, null); [c(a), c(Object.create(P))]
//// prototype property becomes an accessor
function c(o) { return o.m; } var P = {m: 1}; var a = Object.create(P); c(a); c(a); Object.defineProperty(P, 'm', {get: function () { return 'g'; }, configurable: true}); [c(a), c(Object.create(P))]
//// accessor on the prototype sees the receiver
function c(o) { return o.who; } var P = {get who() { return this.name; }}; var a = Object.create(P); a.name = 'a'; var b = Object.create(P); b.name = 'b'; [c(a), c(b), c(a)]
//// property two hops up
function c(o) { return o.m; } var B = {m: 'base'}; var M = Object.create(B); var a = Object.create(M); c(a); c(a); M.m = 'mid'; [c(a), (delete M.m, c(a))]
//// shape change on the prototype object itself
function c(o) { return o.m; } var P = {m: 1}; var a = Object.create(P); c(a); P.extra = 1; P.m = 2; delete P.extra; [c(a), c(a)]
//// array receiver with extra property
function f(o) { return o.tag; } var a = [1, 2]; a.tag = 'A'; var b = [3]; b.tag = 'B'; f(a); f(b); [f(a), f(b), f([]), f({tag: 'C'})]
//// array length is never cached
function f(o) { return o.length; } var a = [1, 2]; f(a); a.push(3); var s = new String('abcd'); [f(a), f(s), f({length: 7}), f('xyz'), f(a)]
//// array method found on Array.prototype, replaced
function j(o) { return o.join('-'); } var a = [1, 2]; j(a); j(a); var old = Array.prototype.join; Array.prototype.join = function () { return 'z'; }; var r = j(a); Array.prototype.join = old; [r, j(a)]
//// own method shadows an array method
function j(o) { return o.join('-'); } var a = [1, 2], b = [3, 4]; j(a); j(b); a.join = function () { return 'own'; }; [j(a), j(b)]
//// string method through the prototype
function f(s) { return s.toUpperCase(); } f('a'); f('b'); var old = String.prototype.toUpperCase; String.prototype.toUpperCase = function () { return 'x'; }; var r = f('c'); String.prototype.toUpperCase = old; [r, f('d')]
//// flags change gives a private shape
function f(o) { return o.x; } function w(o, v) { o.x = v; } var a = {x: 1, y: 2}; f(a); w(a, 2); Object.defineProperty(a, 'x', {enumerable: false}); w(a, 3); [f(a), Object.keys(a).join(), a.x]
//// object grows past the dictionary threshold
function f(o) { return o.x; } function w(o, v) { o.x = v; } var a = {x: 1}; f(a); w(a, 2); for (var i = 0; i < 80; i++) a['k' + i] = i; w(a, 5); [f(a), a.k79, Object.keys(a).length]
//// delete turns an object private, others sharing the shape are unaffected
function f(o) { return o.y; } var a = {x: 1, y: 2}, b = {x: 1, y: 3}; f(a); f(b); delete a.x; [f(a), f(b), Object.keys(a).join(), Object.keys(b).join()]
//// constructor-built objects read and write
function P(x, y) { this.x = x; this.y = y; } function sum(o) { return o.x + o.y; } var t = 0; for (var i = 0; i < 50; i++) { var p = new P(i, 1); p.x = p.x + 1; t += sum(p); } t
//// two shapes alternate at one site
function f(o) { return o.v; } var a = {v: 1}, b = {w: 0, v: 2}, t = 0; for (var i = 0; i < 40; i++) t += f(i % 2 ? a : b); t
//// more property names than cache entries
var o = {}; for (var i = 0; i < 700; i++) o['p' + i] = i; var t = 0; for (var r = 0; r < 2; r++) for (var i = 0; i < 700; i++) { t += o['p' + i]; } var q = {a: 1, b: 2, c: 3}; q.a += q.b; q.b += q.c; [t, q.a, q.b, q.c]
//// shapes are freed and their slots reused
function f(o) { return o.x; } var t = 0; for (var i = 0; i < 400; i++) { var o = {}; o['q' + (i % 7)] = i; o.x = i; t += f(o); var junk = [i, i, i, i, i, i, i, i]; } t
//// read through a shape that was freed while cached
function f(o) { return o.x; } var keep = {x: 1}; f(keep); f(keep); (function () { for (var i = 0; i < 300; i++) { var o = {a: i}; o['n' + i] = i; o.x = i; } })(); var fresh = {a: 0, x: 5}; [f(keep), f(fresh)]
//// getter and setter pair on the same atom as plain properties elsewhere
function f(o) { return o.v; } function w(o, x) { o.v = x; } var store = 0; var a = {get v() { return store; }, set v(x) { store = x * 2; }}; var b = {v: 1}; f(b); w(b, 2); w(a, 5); w(a, 6); [f(a), f(b), store]
//// update operators and compound assignment
var o = {n: 1, s: 'a'}; for (var i = 0; i < 10; i++) { o.n += i; o.n++; o.s += 'b'; } [o.n, o.s]
//// primitive base
function f(x) { return x.foo; } Number.prototype.foo = 'N'; String.prototype.foo = 'S'; [f(1), f('a'), f(2), f({foo: 'O'})]
//// null base still throws
function f(o) { return o.x; } f({x: 1}); f({x: 2}); var r; try { f(null); } catch (e) { r = e.name; } try { f(undefined); } catch (e) { r += ',' + e.name; } r
//// fuel and result agree on a hot loop
function Body(x, v) { this.x = x; this.v = v; } var bs = []; for (var i = 0; i < 5; i++) bs.push(new Body(i, i + 1)); for (var s = 0; s < 200; s++) for (var i = 0; i < bs.length; i++) { bs[i].x += bs[i].v * 0.01; } Math.round(bs[4].x * 1000)
