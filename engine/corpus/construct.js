//// header note
// What a constructor call makes: the prototype a built-in gives its result, read from new.target once and at
// the right moment, objects that already existed, bound functions, and the names of accessors. Every case is
// compared with QuickJS.
//// construct: Object gives its argument back as it was
class A {} var a = new A; var r = Reflect.construct(Object, [a]); [r === a, a instanceof A, Object.getPrototypeOf(a) === Object.prototype]
//// construct: Object through a bound function
class A {} var a = new A; var r = Reflect.construct(Object.bind(null, a), []); var B = Object.bind(null, a); [r === a, a instanceof A, new B === a, a instanceof A]
//// construct: Object through super
class A extends Object {} class B {} var b = new B; var r = Reflect.construct(A, [b], Object); [r === b, b instanceof B]
//// construct: a subclass of Object ignores the argument
class A extends Object {} var o = {x: 1}; var a = new A(o); [a === o, a instanceof A, a.x, Object.getPrototypeOf(o) === Object.prototype]
//// construct: a frozen object without a prototype
var a = Object.freeze(Object.create(null)); Reflect.construct(Object, [a]); class A extends Object {} Reflect.construct(A, [a], Object); String(Object.getPrototypeOf(a))
//// construct: Object.prototype keeps its own
Reflect.construct(Object, [Object.prototype]); class A extends Object {} Reflect.construct(A, [Object.prototype], Object); [Object.getPrototypeOf(Object.prototype), Map.prototype.isPrototypeOf({}), Object.getPrototypeOf(Object.setPrototypeOf({}, {})) === Object.prototype].join()
//// construct: the prototype of Object.prototype cannot be set
var r = []; r.push(Object.setPrototypeOf(Object.prototype, null) === Object.prototype, Reflect.setPrototypeOf(Object.prototype, null), Reflect.setPrototypeOf(Object.prototype, {})); try { Object.setPrototypeOf(Object.prototype, Array.prototype); r.push('ok'); } catch (e) { r.push(e.name); } try { 'use strict'; Object.prototype.__proto__ = {}; r.push('ok'); } catch (e) { r.push(e.name); } r.push(Object.getPrototypeOf(Object.prototype)); r.join()
//// construct: an escaped Map cannot become its own prototype
var esc, n = 0, set = Map.prototype.set; Map.prototype.set = function (k, v) { esc = this; return set.call(this, k, v); }; var nt = function () {}.bind(); Object.defineProperty(nt, 'prototype', {get() { return n++ ? Object.create(esc) : Map.prototype; }}); var m = Reflect.construct(Map, [[[1, 2]]], nt); Map.prototype.set = set; [n, Object.getPrototypeOf(m) === Map.prototype, m.get(1)]
//// construct: the prototype the script sets meanwhile stays
var set = Map.prototype.set; Map.prototype.set = function (k, v) { Object.setPrototypeOf(this, null); return set.call(this, k, v); }; class A extends Map {} var a = Reflect.construct(Map, [[[1, 2]]]), b = new A([[1, 2]]); Map.prototype.set = set; [String(Object.getPrototypeOf(a)), String(Object.getPrototypeOf(b)), set.call(b, 3, 4) === b]
//// construct: new.target.prototype is read once
var fn = {Function: Function, AsyncFunction: (async () => {}).constructor, GeneratorFunction: (function* () {}).constructor, AsyncGeneratorFunction: (async function* () {}).constructor}; var args = {Promise: [() => 1], FinalizationRegistry: [() => 1], WeakRef: [{}], AggregateError: [[]], DataView: [new ArrayBuffer(8)], Proxy: [{}, {}]}; ['Function', 'AsyncFunction', 'GeneratorFunction', 'AsyncGeneratorFunction', 'Error', 'TypeError', 'AggregateError', 'Map', 'Set', 'WeakMap', 'WeakSet', 'WeakRef', 'FinalizationRegistry', 'Array', 'Date', 'RegExp', 'String', 'Number', 'Boolean', 'Object', 'Promise', 'Uint8Array', 'BigInt64Array', 'ArrayBuffer', 'DataView'].map(function (name) { var C = fn[name] || globalThis[name], log = [], P = {}; var nt = new Proxy(function () {}, {get(t, k) { log.push(String(k)); return P; }}); var o = Reflect.construct(C, args[name] || [], nt); return name + ':' + log.join('+') + ':' + (Object.getPrototypeOf(o) === P); }).join()
//// construct: a prototype that is no object leaves the default
var fn = [Function, (async () => {}).constructor, (function* () {}).constructor, (async function* () {}).constructor, Error, RangeError, Map, WeakSet, Array, Date, RegExp, String, Number, Boolean, Object, Uint8Array, ArrayBuffer]; fn.map(function (C) { var nt = new Proxy(function () {}, {get() { return 1; }}); return Object.getPrototypeOf(Reflect.construct(C, [], nt)) === C.prototype; }).join()
//// construct: a subclass through a proxy reads the prototype once
class A extends Map {} class B extends Array {} class C extends Function {} class D extends Error {} [A, B, C, D].map(function (K) { var n = 0; var nt = new Proxy(K, {get(t, k, r) { if (k === 'prototype') n++; return Reflect.get(t, k, r); }}); var o = new nt; return n + ':' + (o instanceof K); }).join()
//// construct: subclasses of the function constructors
class F extends Function {} class G extends (function* () {}).constructor {} class H extends (async () => {}).constructor {} class I extends (async function* () {}).constructor {} var f = new F('a', 'return a + 1'), g = new G('yield 1; yield 2'); [f(1), f instanceof F, Object.getPrototypeOf(f) === F.prototype, [...g()].join('+'), g instanceof G, Object.getPrototypeOf(g) === G.prototype, Object.getPrototypeOf(new H) === H.prototype, Object.getPrototypeOf(new I) === I.prototype, Object.getPrototypeOf(g.prototype) === Object.getPrototypeOf(function* () {}.prototype)]
//// construct: Function called without new
var f = Function('return 1'), g = (function* () {}).constructor('yield 1'); [f(), Object.getPrototypeOf(f) === Function.prototype, Object.getPrototypeOf(g) === Object.getPrototypeOf(function* () {}), g().next().value]
//// construct: a failed new does not leave its new target behind
class F extends Function {} var r = []; try { new F('}'); } catch (e) { r.push(e.name); } try { Reflect.construct(Proxy, [1, 1], F); } catch (e) { r.push(e.name); } try { Reflect.construct(BigInt, [1], F); } catch (e) { r.push(e.name); } try { Reflect.construct(Symbol, [1], F); } catch (e) { r.push(e.name); } try { Reflect.construct(WeakRef, [1], F); } catch (e) { r.push(e.name); } r.push(Object.getPrototypeOf(Function('')) === Function.prototype, Object.getPrototypeOf(new Date) === Date.prototype); r.join()
//// construct: constructors that read no prototype
var n = 0; var nt = new Proxy(function () {}, {get(t, k, r) { n++; return Reflect.get(t, k, r); }}); var r = [Proxy, BigInt, Symbol, Object.getPrototypeOf(Uint8Array)].map(function (C) { try { Reflect.construct(C, [{}, {}], nt); return 'ok'; } catch (e) { return e.name; } }); r.push(n); r.join()
//// construct: arguments are converted before the prototype is read
var log = []; var nt = new Proxy(function () {}, {get(t, k) { log.push(String(k)); return t[k]; }}); var x = function (s, v) { return {valueOf() { log.push(s); return v; }, toString() { log.push(s); return String(v); }}; }; Reflect.construct(Number, [x('number', 1)], nt); Reflect.construct(String, [x('string', 1)], nt); Reflect.construct(Date, [x('date', 1)], nt); Reflect.construct(Date, [x('year', 1), x('month', 1)], nt); Reflect.construct(ArrayBuffer, [x('buffer', 1)], nt); Reflect.construct(Uint8Array, [x('typed', 1)], nt); log.join()
//// construct: the prototype is read before the arguments are used
var log = []; var nt = new Proxy(function () {}, {get(t, k) { log.push(String(k)); return t[k]; }}); var it = {get [Symbol.iterator]() { log.push('iterator'); return function* () {}; }}; Reflect.construct(Map, [it], nt); Reflect.construct(Set, [it], nt); Reflect.construct(Error, [{toString() { log.push('message'); return ''; }}], nt); log.join()
//// construct: arguments a constructor refuses are found before the prototype is read
var log = []; var nt = new Proxy(function () {}, {get(t, k) { log.push(String(k)); return t[k]; }}); [WeakRef, FinalizationRegistry, Promise, DataView].forEach(function (C) { try { Reflect.construct(C, [1], nt); log.push('ok'); } catch (e) { log.push(e.name); } }); log.join()
//// construct: a prototype getter that throws
var log = []; var nt = new Proxy(function () {}, {get() { throw 'thrown'; }}); [Function, Map, Date, String, Number, RegExp, Promise, Object, Array, Error].forEach(function (C) { try { Reflect.construct(C, C === Promise ? [() => 1] : [], nt); log.push('ok'); } catch (e) { log.push(e); } }); log.join()
//// construct: a wrapper keeps its value while the prototype getter runs
var nt = new Proxy(function () {}, {get(t, k) { for (var i = 0, a = []; i < 5000; i++) a.push('x' + i); return String.prototype; }}); var s = Reflect.construct(String, [{toString() { return 'a' + 'b'.repeat(40); }}], nt); s.length + s.valueOf()
//// construct: a function keeps its code while the prototype getter runs
var nt = new Proxy(function () {}, {get(t, k) { for (var i = 0, a = []; i < 5000; i++) a.push({i}); return {call: a.length}; }}); var f = Reflect.construct(Function, ['return ' + 6 * 7], nt); [f(), f.call]
//// construct: a bound function as its own new target
function F() { this.nt = new.target; } F.prototype.tag = 'F'; var B = F.bind().bind(); var o = Reflect.construct(B, []), p = Reflect.construct(B, [], B), q = Reflect.construct(new Proxy(B, {}), [], B); [o.nt === F, o.tag, p.nt === F, p.tag, q.nt === F, q.tag]
//// construct: a bound function under a class
function F() { this.nt = new.target; } F.prototype.tag = 'F'; var B = F.bind(); function make() { class A {} Object.setPrototypeOf(A, B); class C extends A {} Object.setPrototypeOf(C, B); return C; } var C = make(); var o = new C, p = Reflect.construct(C, [], B); [o.nt === C, o instanceof C, p.nt === F, p.tag]
//// construct: bound arguments in order
function F() { this.a = [].join.call(arguments); } var B = F.bind(null, 1, 2).bind(null, 3); [new B(4).a, Reflect.construct(B, [4, 5]).a, Reflect.construct(B, [], Object).a, B.length]
//// construct: which bound functions are constructors
var ok = function (f) { try { Reflect.construct(Object, [], f); return true; } catch (e) { return false; } }; class A {} var o = {m() {}, get g() { return 1; }}; [function () {}, A, Map, new Proxy(A, {}), () => 1, o.m, Math.max, async function () {}, function* () {}, new Proxy(() => 1, {}), Object.getOwnPropertyDescriptor(o, 'g').get].map(function (f) { return [ok(f), ok(f.bind()), ok(f.bind().bind())].join('+'); }).join()
//// construct: a bound function whose proxy was revoked still is a constructor
var p = Proxy.revocable(function () {}, {}); var B = p.proxy.bind(); p.revoke(); var r = []; try { new B; r.push('ok'); } catch (e) { r.push(e.name); } try { class A extends B {} r.push('ok'); } catch (e) { r.push(e.name); } r.join()
//// construct: instanceof a chain of bound functions
function F() {} var B = F; for (var i = 0; i < 50; i++) B = B.bind(); [new F instanceof B, new B instanceof F, {} instanceof B]
//// accessor names in an object literal
var o = {get a() { return 1; }, set b(v) {}, get 'x y'() { return 1; }, get ['c']() { return 1; }, get 1() { return 1; }, set 0x10(v) {}, get 1e21() { return 1; }, get if() { return 1; }, set ''(v) {}, get __proto__() { return 1; }}; Object.getOwnPropertyNames(o).map(function (k) { var d = Object.getOwnPropertyDescriptor(o, k); return (d.get || d.set).name; }).join('|')
//// accessor names: a pair, length and attributes
var d = Object.getOwnPropertyDescriptor({get a() { return 1; }, set a(v) {}}, 'a'); var n = Object.getOwnPropertyDescriptor(d.get, 'name'); [d.get.name, d.set.name, d.get.length, d.set.length, n.writable, n.enumerable, n.configurable, d.get.hasOwnProperty('prototype')]
//// accessor names: a key that is no text
var o = {get '\ud800x'() { return 1; }, set '\u{1f600}'(v) {}}; var a = Object.getOwnPropertyDescriptor(o, '\ud800x').get.name, b = Object.getOwnPropertyDescriptor(o, '\u{1f600}').set.name; [a.length, a.charCodeAt(4), a.charCodeAt(5), b.length, b.codePointAt(4)]
//// accessor names: the name is not a binding
var a = 'outer'; var o = {get a() { return typeof a + a; }}; o.a
//// super() in an arrow function and a built-in or bound parent
var bound = (P, ...a) => { var b = P.bind(null, ...a); b.prototype = P.prototype; return b; }; var r = []; for (var P of [Array, Map, Error, bound(Array, 3), (class { constructor() { this.nt = new.target; } }), bound(function () { this.nt = new.target; }, 1), bound(bound(Set))]) { class C extends P { constructor() { var f = () => super(); f(); } m() { return 1; } } var c = new C(); r.push(c instanceof C, Object.getPrototypeOf(c) === C.prototype, c.m(), c.nt === C || c.nt === undefined); } r.join()
//// super() through eval and a built-in or bound parent
var bound = (P, ...a) => { var b = P.bind(null, ...a); b.prototype = P.prototype; return b; }; var r = []; for (var P of [Array, WeakSet, Uint8Array, bound(Array, 3), bound(function () { this.nt = new.target; }, 1)]) { class C extends P { constructor(n) { eval('super(n)'); this.x = n; } } var c = new C(P === WeakSet ? undefined : 2); r.push(c instanceof C, c.x, c.length, c.nt === C); } r.join()
//// super() in an arrow function takes its prototype from new.target once
var n = 0; class C extends Array { constructor() { (() => super())(); } } var nt = new Proxy(C, { get(t, k) { if (k === 'prototype') n++; return t[k]; } }); var c = Reflect.construct(C, [], nt); [n, c instanceof C, Array.isArray(c)].join()
//// a buffer or a view without the tag of its prototype is an [object Object]
class Other {} var o = [Reflect.construct(ArrayBuffer, [8], Other), Reflect.construct(DataView, [new ArrayBuffer(8)], Other), new ArrayBuffer(1), new DataView(new ArrayBuffer(1))]; o.map(x => Object.prototype.toString.call(x)).join()
