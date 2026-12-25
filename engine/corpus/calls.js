//// instanceof asks the target of a bound function for its own Symbol.hasInstance
class E { static [Symbol.hasInstance](v) { return v === 1; } }
[1 instanceof E, 1 instanceof E.bind(), 2 instanceof E.bind(), 1 instanceof E.bind().bind(null, 3)].join()
//// instanceof with a bound function and the ordinary algorithm
function F() {} var B = F.bind(null, 1), C = B.bind();
[new F() instanceof B, new B() instanceof F, new C() instanceof C, ({}) instanceof C, 1 instanceof B].join()
//// the default Symbol.hasInstance of a bound function asks its target
var log = []; class E { static get [Symbol.hasInstance]() { log.push('get'); return function (v) { log.push(this === E, v); return 'yes'; }; } }
log.push(Function.prototype[Symbol.hasInstance].call(E.bind(), 5)); log.join()
//// instanceof with a bound function whose target has no callable Symbol.hasInstance
function F() {} Object.defineProperty(F, Symbol.hasInstance, { value: 1 });
var r = []; for (var f of [F, F.bind()]) { try { r.push(1 instanceof f); } catch (e) { r.push(e.name); } } r.join()
//// instanceof with a bound function that has a Symbol.hasInstance of its own
class E { static [Symbol.hasInstance]() { return true; } }
var b = E.bind(); Object.defineProperty(b, Symbol.hasInstance, { value: function () { return false; } });
[1 instanceof b, 1 instanceof b.bind()].join()
//// instanceof through a bound proxy
var log = []; var p = new Proxy(function () {}, { get(t, k, r) { log.push(String(k)); return Reflect.get(t, k, r); } });
[({}) instanceof p.bind(), log.join()].join('|')
//// an anonymous class under a computed key is named after it
var s = Symbol('desc'), n = Symbol();
var o = { ['q']: class {}, [s]: class {}, [n]: class {}, [1 + 1]: class extends Array {}, ['m']: (class {}) };
[o.q.name, o[s].name, o[n].name, o[2].name, o.m.name].join('|')
//// the name is there before the static fields and blocks run
var seen = [];
var o = { ['q']: class { static x = this.name; static { seen.push(this.name); } static y = (() => this.name)(); } };
[o.q.x, seen, o.q.y, Object.getOwnPropertyNames(o.q)].join('|')
//// a class with a name, or a static member called name, keeps it
var o = { ['q']: class A {}, ['r']: class { static name() {} }, ['s']: class { static name = 5; }, ['t']: class { static get name() { return 'g'; } } };
[o.q.name, typeof o.r.name, o.s.name, o.t.name].join('|')
//// the computed name of a class is not writable and not enumerable
var d = Object.getOwnPropertyDescriptor({ ['q']: class {} }.q, 'name'); JSON.stringify(d)
//// anonymous functions of every kind under a computed key
var k = 'k', o = [{ [k]: function () {} }, { [k]: () => 1 }, { [k]: async () => 1 }, { [k]: function* () {} }, { [k]: async function () {} }, { [k]: async function* () {} }, { [k]() {} }, { get [k]() { return 1; } }];
o.map(x => Object.getOwnPropertyDescriptor(x, k)).map(d => (d.value || d.get).name).join('|')
//// values that are no anonymous function get no name from a computed key
var f = function () {}; Object.defineProperty(f, 'name', { value: 'kept' });
var o = { ['a']: f, ['b']: (0, function () {}), ['c']: (0, class {}), ['d']: true && class {} };
[o.a.name, o.b.name, o.c.name, o.d.name].join('|')
//// fields with a computed key name anonymous functions and classes
var k = 'f'; class A { [k + 1] = function () {}; [k + 2] = class { static x = this.name; }; static [k + 3] = class {}; static [k + 4] = () => 1; [Symbol('s')] = class {}; }
var a = new A(); [a.f1.name, a.f2.name, a.f2.x, A.f3.name, A.f4.name, a[Object.getOwnPropertySymbols(a)[0]].name].join('|')
//// a class with a computed name, a heritage and private members
var o = { ['q']: class extends (class P {}) { #x = 1; static #y = this.name; x() { return this.#x; } static y() { return this.#y; } } };
[o.q.name, new o.q().x(), o.q.y(), Object.getPrototypeOf(o.q).name].join('|')
//// apply reads the length and the elements in order and calls after them
var log = []; var a = { get length() { log.push('length'); return 2; }, get 0() { log.push(0); return {}; }, get 1() { log.push(1); return 'b'; } };
(function (x, y) { log.push(typeof x, y, arguments.length); }).apply(null, a);
Reflect.apply(function (x, y) { log.push(typeof x, y, arguments.length); }, null, a);
log.push(Reflect.construct(function (x, y) { this.v = y; }, a).v); log.join()
//// apply of something that is not a function does not read the list
var log = []; var a = { get length() { log.push('length'); return 0; } };
try { Function.prototype.apply.call({}, null, a); } catch (e) { log.push(e.name); } log.join()
//// apply with a list that throws leaves the caller's stack alone
var a = { length: 3, 0: 1, get 1() { throw new RangeError('no'); } }; var r = [];
for (var i = 0; i < 3; i++) { try { r.push(1 + Math.max.apply(null, a)); } catch (e) { r.push(e.message); } }
for (var i = 0; i < 2; i++) { try { r.push(Reflect.construct(Date, a)); } catch (e) { r.push(e.message); } } r.join()
//// apply with a list that is no object, and with none
var r = []; var f = function () { return arguments.length; };
for (var l of [undefined, null, 1, 'ab', true]) { try { r.push(f.apply(null, l)); } catch (e) { r.push(e.name); } } r.push(f.apply()); r.join()
//// apply with more arguments than a call takes is a RangeError
var r = []; for (var n of [60000, 70000]) for (var f of [function (l) { return (function () { return arguments.length; }).apply(null, l); }, function (l) { return Reflect.apply(function () { return arguments.length; }, null, l); }]) { try { r.push(f({ length: n })); } catch (e) { r.push(e.name); } } r.join()
//// Reflect.construct passes its new target on
class A { constructor(...a) { this.n = a.length; this.t = new.target === B; } } class B {} var o = Reflect.construct(A, [1, 2, 3], B); [o.n, o.t, o instanceof B].join()
//// a map as a queue: the oldest entry again and again
var m = new Map(), r = []; for (var i = 0; i < 40; i++) m.set(i, i * i);
for (var i = 0; i < 300; i++) { var k = m.keys().next().value; m.delete(k); m.set(1000 + i, i); }
r.push(m.size, m.keys().next().value, [...m.keys()].length, [...m.values()].slice(0, 3)); m.clear(); m.set('a', 1); r.push([...m]); r.join('|')
//// deleting from the front and the middle while iterating
var s = new Set(); for (var i = 0; i < 100; i++) s.add(i);
var it = s.values(); it.next(); it.next(); for (var i = 0; i < 90; i++) if (i % 7) s.delete(i);
var r = [it.next().value, s.values().next().value]; s.delete(0); r.push(s.values().next().value, it.next().value, [...s]);
for (var i = 0; i < 100; i++) s.delete(i); r.push(it.next().done, s.values().next().done); s.add('new'); r.push(s.values().next().value, [...s]); r.join('|')
//// deleted entries in front come back at the end
var m = new Map([[1, 'a'], [2, 'b'], [3, 'c']]); m.delete(1); m.delete(2); var a = [...m.keys()].join(); m.set(1, 'd'); m.delete(3); [a, [...m], m.keys().next().value].join('|')
