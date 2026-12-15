//// header note
// Reflect: each method on ordinary objects, arrays, functions and classes, the argument checks,
// receivers, and new.target. Every case is compared with QuickJS.
//// reflect: the namespace
[typeof Reflect, Object.prototype.toString.call(Reflect), Object.keys(Reflect).length, Object.getOwnPropertyNames(Reflect).sort().join(), Object.getPrototypeOf(Reflect) === Object.prototype, Reflect[Symbol.toStringTag]]
//// reflect: lengths and names
['apply', 'construct', 'defineProperty', 'deleteProperty', 'get', 'getOwnPropertyDescriptor', 'getPrototypeOf', 'has', 'isExtensible', 'ownKeys', 'preventExtensions', 'set', 'setPrototypeOf'].map(function (n) { return n + ':' + Reflect[n].length + ':' + Reflect[n].name; }).join()
//// reflect: not callable and not constructible
var r = []; try { Reflect(); } catch (e) { r.push(e.name); } try { new Reflect(); } catch (e) { r.push(e.name); } r.join()
//// reflect.apply
[Reflect.apply(Math.max, undefined, [1, 5, 3]), Reflect.apply(function (a, b) { return this.x + a + b; }, {x: 1}, [2, 3]), Reflect.apply(String.prototype.slice, 'abcdef', [1, 3])]
//// reflect.apply: array-likes and errors
var r = [Reflect.apply(function () { return 3; }, null, {length: 3})]; [1, undefined, null, 'ab'].forEach(function (x) { try { Reflect.apply(function () {}, null, x); r.push('ok'); } catch (e) { r.push(e.name); } }); [undefined, {}, 1, null].forEach(function (f) { try { Reflect.apply(f, null, []); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// reflect.apply: missing argument list
var r; try { Reflect.apply(function () {}); } catch (e) { r = e.name; } r
//// reflect.construct
function P(a, b) { this.s = a + b; } var o = Reflect.construct(P, [1, 2]); [o.s, o instanceof P, Object.getPrototypeOf(o) === P.prototype]
//// reflect.construct: new.target decides the prototype
function A() { this.nt = new.target; } function B() {} B.prototype = {tag: 'B'}; var o = Reflect.construct(A, [], B); [o.nt === B, Object.getPrototypeOf(o) === B.prototype, o.tag, o instanceof A]
//// reflect.construct: built-ins take the new target's prototype
function F() {} F.prototype = Object.create(Array.prototype); var a = Reflect.construct(Array, [3], F); [a.length, Array.isArray(a), Object.getPrototypeOf(a) === F.prototype]
//// reflect.construct: Map and Error
function F() {} F.prototype = Object.create(Map.prototype); var m = Reflect.construct(Map, [[[1, 2]]], F); var e = Reflect.construct(Error, ['msg'], F); [m.get(1), Object.getPrototypeOf(m) === F.prototype, e.message]
//// reflect.construct: classes and derived classes
class A { constructor() { this.nt = new.target.name; } } class B extends A {} class C { } var o = Reflect.construct(B, []); var p = Reflect.construct(A, [], C); [o.nt, p.nt, o instanceof B, p instanceof C, Object.getPrototypeOf(p) === C.prototype]
//// reflect.construct: errors
var r = []; [[undefined], [{}], [function () {}.bind(), 1], [() => 1], [Math.max]].forEach(function (a) { try { Reflect.construct(a[0], [], a[1]); r.push('ok'); } catch (e) { r.push(e.name); } }); try { Reflect.construct(function () {}, [], () => 1); r.push('ok'); } catch (e) { r.push(e.name); } try { Reflect.construct(function () {}); r.push('ok'); } catch (e) { r.push(e.name); } try { Reflect.construct(function () {}, 1); r.push('ok'); } catch (e) { r.push(e.name); } r.join()
//// reflect.construct: a constructor that returns an object
function R() { return {custom: 1}; } var o = Reflect.construct(R, []); [o.custom, o instanceof R]
//// reflect.construct: bound constructors
function P(a, b) { this.s = a + b; } var B = P.bind(null, 10); var o = Reflect.construct(B, [5]); [o.s, o instanceof P]
//// reflect.defineProperty
var o = {}; var r = [Reflect.defineProperty(o, 'a', {value: 1}), Object.getOwnPropertyDescriptor(o, 'a').writable, Reflect.defineProperty(o, 'a', {value: 2}), o.a, Reflect.defineProperty(o, 'a', {value: 1}), Reflect.defineProperty(Object.freeze({}), 'x', {value: 1})]; r
//// reflect.defineProperty: accessors, arrays and errors
var o = {}; var r = [Reflect.defineProperty(o, 'g', {get: function () { return 7; }, configurable: true}), o.g, Reflect.defineProperty([], 'length', {value: 3})]; ['', 1, null].forEach(function (t) { try { Reflect.defineProperty(t, 'x', {}); r.push('ok'); } catch (e) { r.push(e.name); } }); try { Reflect.defineProperty({}, 'x', 1); } catch (e) { r.push(e.name); } r.join()
//// reflect.deleteProperty
var o = {a: 1}; Object.defineProperty(o, 'b', {value: 2}); [Reflect.deleteProperty(o, 'a'), 'a' in o, Reflect.deleteProperty(o, 'b'), Reflect.deleteProperty(o, 'zz'), Reflect.deleteProperty([1, 2], 0), Reflect.deleteProperty([], 'length')]
//// reflect.deleteProperty: non-objects
var r = []; [1, 'a', undefined, null].forEach(function (t) { try { Reflect.deleteProperty(t, 'x'); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// reflect.get
var o = {a: 1, get g() { return this.a; }}; var p = {a: 'p'}; [Reflect.get(o, 'a'), Reflect.get(o, 'g'), Reflect.get(o, 'g', p), Reflect.get(o, 'missing'), Reflect.get([5, 6], 1), Reflect.get('abc'.constructor, 'name'), Reflect.get(o, 'a', undefined)]
//// reflect.get: inherited and symbols
var s = Symbol('s'), proto = {inherited: 1}; proto[s] = 'sym'; var o = Object.create(proto); [Reflect.get(o, 'inherited'), Reflect.get(o, s)]
//// reflect.get: non-objects
var r = []; [1, 'a', undefined, null, true].forEach(function (t) { try { Reflect.get(t, 'x'); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// reflect.set
var o = {}; [Reflect.set(o, 'a', 1), o.a, Reflect.set(o, 'a', 2), o.a, Reflect.set(Object.freeze({x: 1}), 'x', 2), Reflect.set(Object.freeze({}), 'y', 2), Reflect.set([], 'length', 3)]
//// reflect.set: setters and the receiver
var log = []; var o = {set v(x) { log.push(this === rcv, x); }}; var rcv = {}; [Reflect.set(o, 'v', 5, rcv), Reflect.set(o, 'v', 6), log.join()]
//// reflect.set: a data property is written on the receiver
var target = {x: 1}, rcv = {}; var r = [Reflect.set(target, 'x', 9, rcv), target.x, rcv.x]; var rcv2 = {x: 'old'}; r.push(Reflect.set(target, 'x', 10, rcv2), rcv2.x, target.x); r
//// reflect.set: the receiver can refuse
var target = {x: 1}; var frozen = Object.freeze({x: 0}); var ro = {}; Object.defineProperty(ro, 'x', {value: 0, writable: false, configurable: true}); var acc = {get x() { return 1; }}; [Reflect.set(target, 'x', 2, frozen), Reflect.set(target, 'x', 2, ro), Reflect.set(target, 'x', 2, acc), Reflect.set(target, 'x', 2, 5), Reflect.set(target, 'x', 2, undefined), Reflect.set(target, 'x', 2, Object.preventExtensions({}))]
//// reflect.set: a read-only property on the chain
var proto = Object.defineProperty({}, 'x', {value: 1, writable: false}); var o = Object.create(proto); [Reflect.set(o, 'x', 2), Reflect.set(o, 'x', 2, {}), o.x]
//// reflect.set: a setterless accessor
var o = {get x() { return 1; }}; [Reflect.set(o, 'x', 2), Reflect.set(o, 'x', 2, {})]
//// reflect.set: arrays through a receiver
var a = [], r = {}; [Reflect.set(a, 0, 'v', r), a.length, r[0]]
//// reflect.set: non-objects
var r = []; [1, 'a', undefined, null].forEach(function (t) { try { Reflect.set(t, 'x', 1); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// reflect.has
var proto = {p: 1}, o = Object.create(proto); o.own = 1; [Reflect.has(o, 'own'), Reflect.has(o, 'p'), Reflect.has(o, 'q'), Reflect.has([1], 0), Reflect.has([1], 'length'), Reflect.has(o, Symbol.iterator)]
//// reflect.has: non-objects
var r = []; [1, 'a', undefined, null].forEach(function (t) { try { Reflect.has(t, 'x'); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// reflect.getOwnPropertyDescriptor
var o = {a: 1}; var d = Reflect.getOwnPropertyDescriptor(o, 'a'); [d.value, d.writable, d.enumerable, d.configurable, Reflect.getOwnPropertyDescriptor(o, 'z'), Reflect.getOwnPropertyDescriptor([1], 'length').writable]
//// reflect.getOwnPropertyDescriptor: non-objects throw, not coerce
var r = []; ['abc', 1, undefined, null].forEach(function (t) { try { Reflect.getOwnPropertyDescriptor(t, 'length'); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// reflect.getPrototypeOf and setPrototypeOf
var p = {}, o = {}; var r = [Reflect.getPrototypeOf(o) === Object.prototype, Reflect.setPrototypeOf(o, p), Reflect.getPrototypeOf(o) === p, Reflect.setPrototypeOf(o, null), Reflect.getPrototypeOf(o), Reflect.setPrototypeOf(Object.preventExtensions({}), {}), Reflect.setPrototypeOf(Object.prototype, {})]; r
//// reflect.setPrototypeOf: cycles and bad arguments
var a = {}, b = Object.create(a); var r = [Reflect.setPrototypeOf(a, b)]; [[{}, undefined], [{}, 1], [{}, 'x'], [1, {}], [undefined, null]].forEach(function (x) { try { Reflect.setPrototypeOf(x[0], x[1]); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// reflect.getPrototypeOf: non-objects
var r = []; [1, 'a', undefined, null].forEach(function (t) { try { Reflect.getPrototypeOf(t); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// reflect.isExtensible and preventExtensions
var o = {}; [Reflect.isExtensible(o), Reflect.preventExtensions(o), Reflect.isExtensible(o), Reflect.preventExtensions(o), Reflect.isExtensible(Object.freeze({}))]
//// reflect.isExtensible: non-objects
var r = []; [1, undefined, null, 'a'].forEach(function (t) { try { Reflect.isExtensible(t); r.push('ok'); } catch (e) { r.push(e.name); } try { Reflect.preventExtensions(t); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// reflect.ownKeys
var s = Symbol('s'); var o = {b: 1, 2: 'x', a: 2, 1: 'y'}; o[s] = 3; Object.defineProperty(o, 'hidden', {value: 1, enumerable: false}); Reflect.ownKeys(o).map(String).join()
//// reflect.ownKeys: arrays, functions, strings objects
[Reflect.ownKeys([1, 2]).join(), Reflect.ownKeys(function f(a) {}).sort().join(), Reflect.ownKeys(new String('ab')).join(), Reflect.ownKeys(class { static m() {} }).sort().join()]
//// reflect.ownKeys: non-objects
var r = []; [1, 'a', undefined, null].forEach(function (t) { try { Reflect.ownKeys(t); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// reflect: key conversion order
var log = []; var k = {toString: function () { log.push('key'); return 'k'; }}; var o = {}; Reflect.get(o, k); Reflect.set(o, k, 1); Reflect.has(o, k); Reflect.defineProperty(o, k, {get value() { log.push('desc'); return 1; }}); Reflect.deleteProperty(o, k); log.join()
//// reflect: a target that is a function or an array keeps its class
var f = function () {}; [Reflect.set(f, 'x', 1), f.x, Reflect.get(f, 'length'), Reflect.has(f, 'call'), Reflect.getPrototypeOf(f) === Function.prototype]
//// reflect: usage with a class hierarchy
class A { constructor(x) { this.x = x; } get double() { return this.x * 2; } } class B extends A {} var b = Reflect.construct(B, [4]); [Reflect.get(A.prototype, 'double', b), Reflect.getPrototypeOf(b) === B.prototype, Reflect.ownKeys(b).join()]
