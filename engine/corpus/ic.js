//// header note
// Property inline caches: each case reads or writes the same site many times and then
// changes the object, its shape, its prototype or the property, so a stale cache shows up as
// a mismatch with QuickJS. Every case loops past the point where a site is cached.
//// own property read, then the property is deleted
function g(o) { return o.x; } var o = {x: 1, y: 2}; var r = []; for (var i = 0; i < 12; i++) r.push(g(o)); delete o.x; r.push(g(o)); o.x = 9; r.push(g(o)); r.join()
//// own property read, then it becomes an accessor
function g(o) { return o.x; } var o = {x: 1}; var r = []; for (var i = 0; i < 12; i++) r.push(g(o)); Object.defineProperty(o, 'x', {get: function () { return 'acc'; }, configurable: true}); r.push(g(o)); r.join()
//// own property read, then a getter shadows nothing but a new key is added
function g(o) { return o.x; } var o = {x: 1}; var r = []; for (var i = 0; i < 12; i++) r.push(g(o)); o.z = 3; o.w = 4; r.push(g(o), o.z); r.join()
//// same site, objects of two shapes
function g(o) { return o.x; } var a = {x: 1}, b = {y: 0, x: 2}; var r = []; for (var i = 0; i < 20; i++) r.push(g(i % 2 ? a : b)); r.join('')
//// same site, more than eight shapes
function g(o) { return o.k; } var objs = []; for (var i = 0; i < 12; i++) { var o = {}; o['p' + i] = i; o.k = 'k' + i; objs.push(o); } var r = []; for (var j = 0; j < 3; j++) for (var i = 0; i < objs.length; i++) r.push(g(objs[i])); r.length + ':' + r.slice(0, 14).join()
//// prototype property read, then the prototype property changes
function P() {} P.prototype.m = function () { return 1; }; var o = new P(); function c(x) { return x.m(); } var r = []; for (var i = 0; i < 12; i++) r.push(c(o)); P.prototype.m = function () { return 2; }; r.push(c(o)); r.join()
//// prototype property read, then it is shadowed by an own property
function P() {} P.prototype.v = 'proto'; var o = new P(); function g(x) { return x.v; } var r = []; for (var i = 0; i < 12; i++) r.push(g(o)); o.v = 'own'; r.push(g(o)); delete o.v; r.push(g(o)); r.join()
//// prototype property read, then the prototype is swapped
function g(x) { return x.v; } var p1 = {v: 'one'}, p2 = {v: 'two'}; var o = Object.create(p1); var r = []; for (var i = 0; i < 12; i++) r.push(g(o)); Object.setPrototypeOf(o, p2); r.push(g(o)); Object.setPrototypeOf(o, null); r.push(g(o)); r.join()
//// prototype property read, then the prototype property is deleted
function g(x) { return x.v; } var p = {v: 'here'}; var o = Object.create(p); var r = []; for (var i = 0; i < 12; i++) r.push(g(o)); delete p.v; r.push(g(o)); p.v = 'back'; r.push(g(o)); r.join()
//// prototype property read, then it becomes an accessor
function g(x) { return x.v; } var p = {v: 'data'}; var o = Object.create(p); var r = []; for (var i = 0; i < 12; i++) r.push(g(o)); Object.defineProperty(p, 'v', {get: function () { return 'getter'; }}); r.push(g(o)); r.join()
//// prototype of the prototype supplies the property
function g(x) { return x.v; } var a = {v: 'deep'}; var b = Object.create(a); var o = Object.create(b); var r = []; for (var i = 0; i < 12; i++) r.push(g(o)); b.v = 'middle'; r.push(g(o)); r.join()
//// write to an own property, then freeze
'use strict'; function s(o, v) { o.x = v; } var o = {x: 0}; for (var i = 0; i < 12; i++) s(o, i); var r = [o.x]; Object.freeze(o); try { s(o, 99); } catch (e) { r.push(e.name); } r.push(o.x); r.join()
//// write to an own property, then make it read-only
function s(o, v) { o.x = v; } var o = {x: 0}; for (var i = 0; i < 12; i++) s(o, i); Object.defineProperty(o, 'x', {writable: false}); s(o, 77); [o.x, Object.getOwnPropertyDescriptor(o, 'x').writable].join()
//// write to an own property, then it becomes a setter
var log = []; function s(o, v) { o.x = v; } var o = {x: 0}; for (var i = 0; i < 12; i++) s(o, i); Object.defineProperty(o, 'x', {set: function (v) { log.push('set' + v); }, get: function () { return 'g'; }, configurable: true}); s(o, 5); log.join() + o.x
//// write creates the property on first use and caches after
function s(o, v) { o.n = v; } var r = []; for (var i = 0; i < 12; i++) { var o = {}; s(o, i); r.push(o.n); } r.join()
//// write through a setter on the prototype
var log = []; var p = {set v(x) { log.push(x); }}; function s(o, x) { o.v = x; } var o = Object.create(p); for (var i = 0; i < 12; i++) s(o, i); log.length + ':' + Object.keys(o).length
//// write when an own property shadows a read-only prototype property
var p = {}; Object.defineProperty(p, 'v', {value: 'ro', writable: false}); var o = Object.create(p); function s(x, v) { x.v = v; } s(o, 1); [o.v, Object.keys(o).length].join()
//// own write after the prototype gained a setter
var p = {}; var o = Object.create(p); o.v = 1; function s(x, v) { x.v = v; } for (var i = 0; i < 12; i++) s(o, i); var log = []; Object.defineProperty(p, 'v', {set: function (x) { log.push(x); }}); s(o, 50); [o.v, log.length].join()
//// array length, elements and methods through cached sites
var a = [1, 2, 3]; function len(x) { return x.length; } function push(x, v) { return x.push(v); } var r = []; for (var i = 0; i < 12; i++) { r.push(len(a)); push(a, i); } r.join()
//// string wrapper length and index property through cached sites
var s = new String('abc'); function len(x) { return x.length; } var r = []; for (var i = 0; i < 12; i++) r.push(len(s)); r.join('')
//// primitive receivers at a cached site
function g(x) { return x.length; } var r = []; for (var i = 0; i < 12; i++) r.push(g('abc'), g([1, 2]), g({length: 7}), g(function (a, b) {})); r.join('')
//// function object properties
function f(a, b) {} f.extra = 5; function g(x) { return x.extra + x.length + x.name.length; } var r = []; for (var i = 0; i < 12; i++) r.push(g(f)); r.join()
//// many properties push an object into dictionary mode
function g(o) { return o.p3; } var o = {}; for (var i = 0; i < 40; i++) o['p' + i] = i; var r = []; for (var j = 0; j < 12; j++) r.push(g(o)); delete o.p1; r.push(g(o)); delete o.p3; r.push(g(o)); r.join()
//// dictionary-mode prototype
function g(x) { return x.p5; } var p = {}; for (var i = 0; i < 40; i++) p['p' + i] = i; var o = Object.create(p); var r = []; for (var j = 0; j < 12; j++) r.push(g(o)); delete p.p2; r.push(g(o)); p.p5 = 'changed'; r.push(g(o)); r.join()
//// methods on a class-like prototype chain
function A() { this.n = 1; } A.prototype.get = function () { return this.n; }; function B() { A.call(this); this.m = 2; } B.prototype = Object.create(A.prototype); B.prototype.sum = function () { return this.get() + this.m; }; var o = new B(); var r = []; for (var i = 0; i < 12; i++) r.push(o.sum()); B.prototype.get = function () { return 100; }; r.push(o.sum()); r.join()
//// objects created in a loop share a shape and a site
function mk(i) { return {a: i, b: i * 2, c: i * 3}; } var s = 0; for (var i = 0; i < 40; i++) { var o = mk(i); s += o.a + o.b + o.c; o.b = o.a; s += o.b; } s
//// shapes freed and reused while a site is cached
function g(o) { return o.v; } var r = 0; for (var i = 0; i < 300; i++) { var o = {}; o['k' + (i % 7)] = 1; o.v = i; r += g(o); var junk = []; for (var j = 0; j < 20; j++) junk.push({['q' + j + i]: j}); } r
//// a site reads the same property of different classes
function g(o) { return o.size; } var r = []; for (var i = 0; i < 12; i++) r.push(g({size: i}), g([1,2,3].map(function (x) { return x; })), g(function (a) {}), g(new String('x'))); r.length + ':' + r.slice(0, 8).join()
//// compound assignment and increment on cached sites
var o = {n: 0, m: 10}; for (var i = 0; i < 20; i++) { o.n += 2; o.m -= 1; o.n++; --o.m; } [o.n, o.m].join()
//// fuel is the same with a cache: a loop with a tight budget behaves the same either way
var o = {a: 1, b: 2}; var s = 0; for (var i = 0; i < 2000; i++) { s += o.a + o.b; o.a = s % 7; } s
