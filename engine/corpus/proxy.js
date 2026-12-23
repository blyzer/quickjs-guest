//// get trap sees key and receiver
var seen = []; var p = new Proxy({a: 1}, { get: function (t, k, r) { seen.push(k + (r === p)); return t[k]; } }); p.a; p.zz; seen.join()
//// no traps forward every operation
var t = {a: 1}; var p = new Proxy(t, {}); p.b = 2; delete p.a; Object.keys(t).join() + ',' + ('b' in p) + ',' + Object.keys(p).join()
//// set returns false is a TypeError in strict mode only
var p = new Proxy({}, { set: function () { return false; } }); var r = []; try { (function () { 'use strict'; p.x = 1; })(); r.push('no'); } catch (e) { r.push(e.name); } (function () { p.x = 1; r.push('sloppy ok'); })(); r.join()
//// has trap and the in operator, with and without invariants
var p = new Proxy({}, { has: function (t, k) { return k === 'yes'; } }); ('yes' in p) + ',' + ('no' in p)
//// has invariant: a non-configurable property cannot be hidden
var t = {}; Object.defineProperty(t, 'x', {value: 1}); var p = new Proxy(t, { has: function () { return false; } }); try { 'x' in p; 'no' } catch (e) { e.name }
//// has invariant: a non-extensible target keeps its properties visible
var t = {x: 1}; Object.preventExtensions(t); var p = new Proxy(t, { has: function () { return false; } }); try { 'x' in p; 'no' } catch (e) { e.name }
//// deleteProperty trap and invariants
var t = {}; Object.defineProperty(t, 'x', {value: 1}); var p = new Proxy(t, { deleteProperty: function () { return true; } }); try { delete p.x; 'no' } catch (e) { e.name }
//// ownKeys order and filtering by Object.keys
var p = new Proxy({a: 1, b: 2, c: 3}, { ownKeys: function () { return ['c', 'a', 'b']; } }); Object.keys(p).join() + '|' + Object.getOwnPropertyNames(p).join()
//// ownKeys must list non-configurable keys
var t = {}; Object.defineProperty(t, 'x', {value: 1}); var p = new Proxy(t, { ownKeys: function () { return []; } }); try { Object.keys(p); 'no' } catch (e) { e.name }
//// ownKeys on a non-extensible target must be exact
var t = {a: 1}; Object.preventExtensions(t); var p = new Proxy(t, { ownKeys: function () { return ['a', 'b']; } }); try { Object.keys(p); 'no' } catch (e) { e.name }
//// ownKeys with a duplicate or a non-key
var d = new Proxy({}, { ownKeys: function () { return ['a', 'a']; } }); var n = new Proxy({}, { ownKeys: function () { return [1]; } }); var r = []; try { Object.keys(d); } catch (e) { r.push(e.name); } try { Object.keys(n); } catch (e) { r.push(e.name); } r.join()
//// ownKeys with symbols
var s = Symbol('s'); var p = new Proxy({}, { ownKeys: function () { return ['a', s]; }, getOwnPropertyDescriptor: function (t, k) { return {value: 1, enumerable: true, configurable: true}; } }); Object.keys(p).join() + ',' + Object.getOwnPropertySymbols(p).length + ',' + Reflect.ownKeys(p).length
//// getOwnPropertyDescriptor trap result is validated
var t = {}; var p = new Proxy(t, { getOwnPropertyDescriptor: function () { return {value: 1, configurable: false}; } }); try { Object.getOwnPropertyDescriptor(p, 'x'); 'no' } catch (e) { e.name }
//// getOwnPropertyDescriptor returns undefined for a missing property
var p = new Proxy({a: 1}, { getOwnPropertyDescriptor: function () { return undefined; } }); String(Object.getOwnPropertyDescriptor(p, 'a')) + ',' + Object.keys(p).length
//// getOwnPropertyDescriptor completes the descriptor
var p = new Proxy({}, { getOwnPropertyDescriptor: function () { return {value: 5, configurable: true}; } }); var d = Object.getOwnPropertyDescriptor(p, 'k'); [d.value, d.writable, d.enumerable, d.configurable].join()
//// defineProperty trap argument is a descriptor object
var got; var p = new Proxy({}, { defineProperty: function (t, k, d) { got = Object.keys(d).join(); return Reflect.defineProperty(t, k, d); } }); Object.defineProperty(p, 'x', {value: 1, writable: true, enumerable: true, configurable: true}); got
//// defineProperty returning false is a TypeError from Object.defineProperty and false from Reflect
var p = new Proxy({}, { defineProperty: function () { return false; } }); var r = []; try { Object.defineProperty(p, 'x', {value: 1}); } catch (e) { r.push(e.name); } r.push(Reflect.defineProperty(p, 'x', {value: 1})); r.join()
//// defineProperty invariant: a non-configurable definition needs a non-configurable target property
var p = new Proxy({}, { defineProperty: function () { return true; } }); try { Object.defineProperty(p, 'x', {value: 1, configurable: false}); 'no' } catch (e) { e.name }
//// getPrototypeOf trap and instanceof
var p = new Proxy({}, { getPrototypeOf: function () { return Array.prototype; } }); (p instanceof Array) + ',' + (Object.getPrototypeOf(p) === Array.prototype) + ',' + Array.prototype.isPrototypeOf(p)
//// getPrototypeOf result must be an object or null
var p = new Proxy({}, { getPrototypeOf: function () { return 1; } }); try { Object.getPrototypeOf(p); 'no' } catch (e) { e.name }
//// getPrototypeOf on a non-extensible target must match the target
var t = Object.preventExtensions({}); var p = new Proxy(t, { getPrototypeOf: function () { return Array.prototype; } }); try { Object.getPrototypeOf(p); 'no' } catch (e) { e.name }
//// setPrototypeOf trap
var log = []; var p = new Proxy({}, { setPrototypeOf: function (t, v) { log.push(v === Array.prototype); return Reflect.setPrototypeOf(t, v); } }); Object.setPrototypeOf(p, Array.prototype); log.join() + ',' + (Object.getPrototypeOf(p) === Array.prototype)
//// setPrototypeOf returning false
var p = new Proxy({}, { setPrototypeOf: function () { return false; } }); var r = [Reflect.setPrototypeOf(p, null)]; try { Object.setPrototypeOf(p, null); } catch (e) { r.push(e.name); } r.join()
//// __proto__ setter and getter go through the traps
var log = []; var p = new Proxy({}, { getPrototypeOf: function (t) { log.push('get'); return Object.prototype; }, setPrototypeOf: function (t, v) { log.push('set'); return true; } }); p.__proto__; p.__proto__ = null; log.join()
//// isExtensible and preventExtensions traps
var log = []; var p = new Proxy({}, { isExtensible: function (t) { log.push('ie'); return Reflect.isExtensible(t); }, preventExtensions: function (t) { log.push('pe'); return Reflect.preventExtensions(t); } }); Object.isExtensible(p); Object.preventExtensions(p); Object.isExtensible(p); log.join()
//// isExtensible result must match the target
var p = new Proxy({}, { isExtensible: function () { return false; } }); try { Object.isExtensible(p); 'no' } catch (e) { e.name }
//// preventExtensions returning true on an extensible target
var p = new Proxy({}, { preventExtensions: function () { return true; } }); try { Object.preventExtensions(p); 'no' } catch (e) { e.name }
//// preventExtensions returning false
var p = new Proxy({}, { preventExtensions: function () { return false; } }); var r = [Reflect.preventExtensions(p)]; try { Object.preventExtensions(p); } catch (e) { r.push(e.name); } r.join()
//// freeze and isFrozen through a proxy
var log = []; var p = new Proxy({a: 1}, { defineProperty: function (t, k, d) { log.push(k); return Reflect.defineProperty(t, k, d); } }); Object.freeze(p); log.join() + ',' + Object.isFrozen(p)
//// apply trap
var f = new Proxy(function (a, b) { return a + b; }, { apply: function (t, th, args) { return t(args[0], args[1]) * 10 + args.length; } }); f(1, 2) + ',' + f.call(null, 3, 4) + ',' + f.apply(null, [5, 6])
//// apply trap receives this
var o = {f: new Proxy(function () { return 1; }, { apply: function (t, th) { return th === o; } })}; o.f()
//// calling a proxy for a non-function
var p = new Proxy({}, {}); try { p(); 'no' } catch (e) { e.name }
//// construct trap and new.target
var nt; var C = new Proxy(function () {}, { construct: function (t, args, n) { nt = n; return {k: args.join('-')}; } }); var o = new C(1, 2); o.k + ',' + (nt === C)
//// construct trap must return an object
var C = new Proxy(function () {}, { construct: function () { return 1; } }); try { new C(); 'no' } catch (e) { e.name }
//// construct without a trap builds from the target
var C = new Proxy(function F(x) { this.x = x; }, {}); var o = new C(7); o.x + ',' + (o instanceof C)
//// a class through a proxy
class A { constructor(v) { this.v = v; } } var P = new Proxy(A, {}); new P(5).v + ',' + (new P(1) instanceof A)
//// extending a proxy of a class
class A { constructor() { this.a = 1; } } var P = new Proxy(A, {}); class B extends P { constructor() { super(); this.b = 2; } } var b = new B(); b.a + b.b + ',' + (b instanceof A)
//// an arrow is callable but not constructible through a proxy
var P = new Proxy(() => 1, {}); var r = [P()]; try { new P(); } catch (e) { r.push(e.name); } r.join()
//// typeof
[typeof new Proxy({}, {}), typeof new Proxy(function () {}, {}), typeof new Proxy(class {}, {}), typeof new Proxy([], {})].join()
//// Proxy has no prototype and needs new
[Proxy.hasOwnProperty('prototype'), Proxy.length, Proxy.name, (function () { try { Proxy({}, {}); } catch (e) { return e.name; } })()].join()
//// create with non-objects
var r = []; [[1, {}], [{}, 1], [null, {}], [{}, null], [undefined, {}]].forEach(function (a) { try { new Proxy(a[0], a[1]); r.push('no'); } catch (e) { r.push(e.name); } }); r.join()
//// revocable and revoke
var r = Proxy.revocable({}, {}); var out = [typeof r.revoke, r.revoke.length, Object.keys(r).join()]; r.revoke(); r.revoke(); try { r.proxy.x; } catch (e) { out.push(e.name); } try { Object.keys(r.proxy); } catch (e) { out.push(e.name); } try { 'x' in r.proxy; } catch (e) { out.push(e.name); } out.join()
//// revoking inside a trap
var r = Proxy.revocable({a: 1}, { get: function (t, k) { r.revoke(); return t[k]; } }); var v = r.proxy.a; var out = [v]; try { r.proxy.a; } catch (e) { out.push(e.name); } out.join()
//// a revoked proxy as a target or handler is allowed, and typeof sticks
var r = Proxy.revocable(function () {}, {}); r.revoke(); var q = new Proxy(r.proxy, {}); typeof r.proxy + ',' + typeof q
//// a trap that is not a function
var p = new Proxy({}, { get: 1 }); try { p.x; 'no' } catch (e) { e.name }
//// a null or undefined trap falls through
var p = new Proxy({a: 3}, { get: null, has: undefined }); p.a + ',' + ('a' in p)
//// the handler may be a proxy
var log = []; var h = new Proxy({}, { get: function (t, k) { log.push(k); return undefined; } }); var p = new Proxy({a: 1}, h); p.a; ('a' in p); Object.keys(p); log.join()
//// a proxy as the target of a proxy
var log = []; var inner = new Proxy({a: 1}, { get: function (t, k) { log.push('inner ' + String(k)); return t[k]; } }); var outer = new Proxy(inner, { get: function (t, k, r) { log.push('outer ' + String(k)); return Reflect.get(t, k, r); } }); outer.a; log.join()
//// a proxy on a prototype chain: get, set and has
var log = []; var p = new Proxy({}, { get: function (t, k, r) { log.push('get ' + k); return 1; }, set: function (t, k, v, r) { log.push('set ' + k); return true; }, has: function (t, k) { log.push('has ' + k); return false; } }); var o = Object.create(p); o.a; o.b = 2; ('c' in o); Object.keys(o).length + ',' + log.join()
//// set through a prototype proxy sees the original receiver
var rcv; var p = new Proxy({}, { set: function (t, k, v, r) { rcv = r; return true; } }); var o = Object.create(p); o.x = 1; rcv === o
//// Reflect.set with a receiver reaches the proxy set trap
var log = []; var p = new Proxy({}, { set: function (t, k, v, r) { log.push(r === o); return true; } }); var o = {}; Reflect.set(p, 'x', 1, o); log.join()
//// Reflect.get with a receiver
var p = new Proxy({}, { get: function (t, k, r) { return r; } }); var o = {}; Reflect.get(p, 'x', o) === o
//// for-in over a proxy uses ownKeys, descriptors and the prototype trap
var log = []; var p = new Proxy({a: 1, b: 2}, { ownKeys: function (t) { log.push('ownKeys'); return Reflect.ownKeys(t); }, getOwnPropertyDescriptor: function (t, k) { log.push('gopd ' + k); return Reflect.getOwnPropertyDescriptor(t, k); }, getPrototypeOf: function (t) { log.push('getProto'); return null; } }); var ks = []; for (var k in p) ks.push(k); ks.join() + '|' + log.slice().sort().join()
//// Object.keys, values, entries and assign trap order
var log = []; var p = new Proxy({a: 1, b: 2}, { ownKeys: function (t) { log.push('ownKeys'); return Reflect.ownKeys(t); }, getOwnPropertyDescriptor: function (t, k) { log.push('gopd ' + k); return Reflect.getOwnPropertyDescriptor(t, k); }, get: function (t, k, r) { log.push('get ' + String(k)); return t[k]; } }); Object.values(p); log.join(';')
//// Object.assign and spread read a proxy
var log = []; var p = new Proxy({a: 1}, { ownKeys: function (t) { log.push('ownKeys'); return Reflect.ownKeys(t); }, getOwnPropertyDescriptor: function (t, k) { log.push('gopd ' + k); return Reflect.getOwnPropertyDescriptor(t, k); }, get: function (t, k) { log.push('get ' + k); return t[k]; } }); var a = Object.assign({}, p); var b = {...p}; a.a + b.a + ',' + log.join(';')
//// hasOwnProperty and propertyIsEnumerable use the descriptor trap
var log = []; var p = new Proxy({a: 1}, { getOwnPropertyDescriptor: function (t, k) { log.push(k); return Reflect.getOwnPropertyDescriptor(t, k); } }); p.hasOwnProperty('a') + ',' + Object.prototype.propertyIsEnumerable.call(p, 'a') + ',' + Object.hasOwn(p, 'z') + ',' + log.join()
//// JSON.stringify of proxies, arrays included
JSON.stringify(new Proxy({a: 1, b: new Proxy([1, 2, 3], {})}, {})) + ',' + JSON.stringify(new Proxy([1, new Proxy({c: 2}, {})], {}))
//// JSON.stringify calls toJSON through a get trap
var p = new Proxy({}, { get: function (t, k) { return k === 'toJSON' ? function () { return 'custom'; } : undefined; } }); JSON.stringify(p)
//// Array.isArray, concat spreading and Object.prototype.toString
var a = new Proxy([1, 2], {}); var o = new Proxy({}, {}); var f = new Proxy(function () {}, {}); [Array.isArray(a), Array.isArray(o), [0].concat(a).length, Object.prototype.toString.call(a), Object.prototype.toString.call(o), Object.prototype.toString.call(f)].join()
//// Array.isArray of a revoked proxy
var r = Proxy.revocable([], {}); r.revoke(); try { Array.isArray(r.proxy); 'no' } catch (e) { e.name }
//// array methods on a proxy of an array
var p = new Proxy([3, 1, 2], {}); p.push(0); p.sort(); p.join() + ',' + p.length + ',' + p.map(function (x) { return x * 2; }).join()
//// array length set through a proxy trap
var log = []; var p = new Proxy([], { set: function (t, k, v, r) { log.push(k + '=' + v); return Reflect.set(t, k, v, r); } }); p.push(1, 2); log.join()
//// Function.prototype.toString of a callable proxy, and bind
var f = new Proxy(function foo() {}, {}); var s = Function.prototype.toString.call(f); var b = f.bind(null); [s.indexOf('native code') > 0, typeof b, (function () { try { Function.prototype.toString.call(new Proxy({}, {})); } catch (e) { return e.name; } })()].join()
//// instanceof with a proxy as the constructor
function F() {} var P = new Proxy(F, {}); (new F() instanceof P) + ',' + ({} instanceof P)
//// Symbol.hasInstance is read from a proxy
var P = new Proxy({}, { get: function (t, k) { return k === Symbol.hasInstance ? function () { return true; } : undefined; } }); 1 instanceof P
//// private fields on a proxy belong to the proxy, not its target
class Base { constructor(o) { return o; } } class Tag extends Base { #x = 1; static has(o) { return #x in o; } } var t = {}; var p = new Proxy(t, {}); new Tag(p); [Tag.has(p), Tag.has(t)].join()
//// getter and setter on the target see the receiver
var t = { get g() { return this === p; }, set s(v) { this.seen = v; } }; var p = new Proxy(t, {}); p.s = 3; [p.g, t.seen, p.seen].join()
//// getter through a get trap with Reflect.get
var t = { get g() { return this === p; } }; var p = new Proxy(t, { get: function (t, k, r) { return Reflect.get(t, k, r); } }); p.g
//// Reflect.apply and construct with proxies
var f = new Proxy(function (a) { return a * 2; }, {}); var C = new Proxy(function () { this.k = 1; }, {}); Reflect.apply(f, null, [4]) + ',' + Reflect.construct(C, []).k + ',' + Reflect.construct(function () {}, [], C).constructor.name
//// symbols as keys reach the traps as symbols
var s = Symbol('k'); var seen; var p = new Proxy({}, { get: function (t, k) { seen = k; return 1; } }); p[s]; seen === s
//// numeric keys reach the traps as strings
var seen = []; var p = new Proxy({}, { get: function (t, k) { seen.push(typeof k + k); return 1; } }); p[0]; p['1']; p[2.5]; seen.join()
//// enumerating a proxy of an array
var p = new Proxy([1, 2], {}); var ks = []; for (var k in p) ks.push(k); ks.join() + ',' + Object.keys(p).join() + ',' + Object.getOwnPropertyNames(p).join()
//// the descriptor of a non-configurable property may not be misreported
var t = {}; Object.defineProperty(t, 'x', {value: 1, writable: true, configurable: false}); var p = new Proxy(t, { getOwnPropertyDescriptor: function () { return {value: 1, writable: false, configurable: false}; } }); try { Object.getOwnPropertyDescriptor(p, 'x'); 'no' } catch (e) { e.name }
//// the set trap may not succeed for a read-only property with another value
var t = {}; Object.defineProperty(t, 'x', {value: 1}); var p = new Proxy(t, { set: function () { return true; } }); try { p.x = 2; 'no' } catch (e) { e.name }
//// the set trap may report the same value for a read-only property
var t = {}; Object.defineProperty(t, 'x', {value: 1}); var p = new Proxy(t, { set: function () { return true; } }); p.x = 1; 'ok'
//// the get trap may not misreport an accessor without a getter
var t = {}; Object.defineProperty(t, 'x', {set: function () {}}); var p = new Proxy(t, { get: function () { return 1; } }); try { p.x; 'no' } catch (e) { e.name }
//// a trap that throws propagates
var p = new Proxy({}, { get: function () { throw new RangeError('boom'); } }); try { p.x; 'no' } catch (e) { e.name + e.message }
//// a deeply nested chain of proxies
var p = {a: 1}; for (var i = 0; i < 200; i++) p = new Proxy(p, {}); p.a
//// collection under pressure: traps allocate while the proxy is the only reference
var keep = []; var p = new Proxy({}, { get: function (t, k) { var junk = []; for (var i = 0; i < 200; i++) junk.push({i: i, s: 's' + i}); return junk.length; } }); var n = 0; for (var i = 0; i < 300; i++) n += p['k' + i]; n
//// revoked proxy as a prototype of an object that is read
var r = Proxy.revocable({}, {}); var o = Object.create(r.proxy); r.revoke(); try { o.x; 'no' } catch (e) { e.name }
//// Proxy.revocable's functions have no prototype and are not constructors
var r = Proxy.revocable({}, {}); [r.revoke.hasOwnProperty('prototype'), (function () { try { new r.revoke(); } catch (e) { return e.name; } })()].join()
//// getPrototypeOf result survives a target that is a proxy with an allocating isExtensible trap
var junk = function () { var a = []; for (var i = 0; i < 400; i++) a.push({i: i, s: 'v' + i}); return a.length; };
var inner = new Proxy({}, { isExtensible: function (t) { junk(); junk(); return true; } });
var outer = new Proxy(inner, { getPrototypeOf: function () { var p = Object.create(null); p.mark = 7; return p; } });
var out = []; for (var i = 0; i < 40; i++) { var p = Object.getPrototypeOf(outer); out.push(p.mark); } out.join()
//// get result survives a target that is a proxy with an allocating getOwnPropertyDescriptor trap
var junk = function () { var a = []; for (var i = 0; i < 400; i++) a.push({i: i, s: 'v' + i}); return a.length; };
var inner = new Proxy({}, { getOwnPropertyDescriptor: function (t, k) { junk(); junk(); return undefined; } });
var outer = new Proxy(inner, { get: function () { return {mark: 9}; } });
var out = []; for (var i = 0; i < 40; i++) { out.push(outer.x.mark); } out.join()
//// has with a false result and an allocating inner trap
var junk = function () { var a = []; for (var i = 0; i < 400; i++) a.push({i: i, s: 'v' + i}); return a.length; };
var inner = new Proxy({a: 1}, { getOwnPropertyDescriptor: function (t, k) { junk(); junk(); return Reflect.getOwnPropertyDescriptor(t, k); }, isExtensible: function (t) { junk(); return true; } });
var outer = new Proxy(inner, { has: function () { return false; } });
var out = []; for (var i = 0; i < 40; i++) out.push('a' in outer); out.join()
//// ownKeys result survives a target that is a proxy with allocating traps
var junk = function () { var a = []; for (var i = 0; i < 400; i++) a.push({i: i, s: 'v' + i}); return a.length; };
var inner = new Proxy({}, { ownKeys: function (t) { junk(); junk(); return []; }, isExtensible: function (t) { junk(); return true; }, getOwnPropertyDescriptor: function () { junk(); return undefined; } });
var outer = new Proxy(inner, { ownKeys: function () { return ['k' + 1, 'k' + 2, Symbol.iterator]; } });
var out = []; for (var i = 0; i < 40; i++) out.push(Reflect.ownKeys(outer).length); out.join()
//// defineProperty with a descriptor whose values only the descriptor holds
var junk = function () { var a = []; for (var i = 0; i < 400; i++) a.push({i: i, s: 'v' + i}); return a.length; };
var inner = new Proxy({}, { getOwnPropertyDescriptor: function () { junk(); junk(); return undefined; }, isExtensible: function () { junk(); return true; }, defineProperty: function (t, k, d) { junk(); return Reflect.defineProperty(t, k, d); } });
var outer = new Proxy(inner, {});
var out = []; for (var i = 0; i < 30; i++) { Object.defineProperty(outer, 'p' + i, {value: {n: i}, configurable: true}); } for (var i = 0; i < 30; i++) out.push(outer['p' + i].n); out.join()
//// set value survives the target invariant check
var junk = function () { var a = []; for (var i = 0; i < 400; i++) a.push({i: i, s: 'v' + i}); return a.length; };
var inner = new Proxy({}, { getOwnPropertyDescriptor: function () { junk(); junk(); return undefined; }, set: function (t, k, v) { t[k] = v; return true; } });
var outer = new Proxy(inner, { set: function (t, k, v, r) { return Reflect.set(t, k, {made: v}, t); } });
var out = []; for (var i = 0; i < 30; i++) { outer['q' + i] = i; } for (var i = 0; i < 30; i++) out.push(inner['q' + i] && inner['q' + i].made); out.join()
//// deleteProperty and isExtensible after allocating traps
var junk = function () { var a = []; for (var i = 0; i < 400; i++) a.push({i: i, s: 'v' + i}); return a.length; };
var inner = new Proxy({a: 1}, { isExtensible: function () { junk(); junk(); return true; }, getOwnPropertyDescriptor: function (t, k) { junk(); return Reflect.getOwnPropertyDescriptor(t, k); } });
var outer = new Proxy(inner, { deleteProperty: function () { return true; } });
var out = []; for (var i = 0; i < 30; i++) out.push(delete outer.a); out.join()
//// apply and construct results survive
var junk = function () { var a = []; for (var i = 0; i < 400; i++) a.push({i: i, s: 'v' + i}); return a.length; };
var f = new Proxy(function () {}, { apply: function () { junk(); return {r: 1}; }, construct: function () { junk(); return {c: 2}; } });
var out = []; for (var i = 0; i < 30; i++) { out.push(f().r + new f().c); } out.join()
//// Object.keys over many fresh key strings while memory is tight
var n = 3000; var names = []; for (var i = 0; i < n; i++) names.push('key_' + i + '_' + (i * 7919 % 1013));
var p = new Proxy({}, { ownKeys: function () { var a = []; for (var i = 0; i < n; i++) a.push('key_' + i + '_' + (i * 7919 % 1013)); return a; }, getOwnPropertyDescriptor: function (t, k) { return {value: 1, enumerable: true, configurable: true}; } });
var ks = Object.keys(p); var bad = 0; for (var i = 0; i < n; i++) if (ks[i] !== names[i]) bad++; bad + ',' + ks.length
//// Object.entries and for-in over the same
var n = 3000; var p = new Proxy({}, { ownKeys: function () { var a = []; for (var i = 0; i < n; i++) a.push('e_' + i); return a; }, getOwnPropertyDescriptor: function (t, k) { return {value: 1, enumerable: true, configurable: true}; }, get: function (t, k) { return k + '!'; } });
var es = Object.entries(p); var bad = 0; for (var i = 0; i < n; i++) if (es[i][0] !== 'e_' + i || es[i][1] !== 'e_' + i + '!') bad++; var c = 0; for (var k in p) { if (k !== 'e_' + c) bad++; c++; } bad + ',' + es.length + ',' + c
//// Object.assign and spread over the same
var n = 3000; var p = new Proxy({}, { ownKeys: function () { var a = []; for (var i = 0; i < n; i++) a.push('s_' + i); return a; }, getOwnPropertyDescriptor: function (t, k) { return {value: 1, enumerable: true, configurable: true}; }, get: function (t, k) { return 'v' + k; } });
var o = Object.assign({}, p); var q = {...p}; var bad = 0; for (var i = 0; i < n; i++) { if (o['s_' + i] !== 'vs_' + i || q['s_' + i] !== 'vs_' + i) bad++; } bad + ',' + Object.keys(o).length
//// for-in over a proxy whose keys come only from ownKeys
var p = new Proxy({}, { ownKeys: function () { return ['x', 'y']; }, getOwnPropertyDescriptor: function () { return {value: 1, enumerable: true, configurable: true}; } }); var c = []; for (var k in p) c.push(k); c.join()
//// for-in over a proxy skips nothing when a key is deleted mid-loop
var p = new Proxy({a: 1, b: 2}, {}); var c = []; for (var k in p) { c.push(k); delete p.b; } c.join()
