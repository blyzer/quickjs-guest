//// header note
// WeakRef and FinalizationRegistry: everything that does not depend on when a collection runs.
// QuickJS counts references and finds a dead target at once, this engine finds it in the first
// collection after it became unreachable, so a case here never lets a target die (and `unregister`
// of a token whose target is gone answers true here until the callback ran, as the specification says,
// and false in QuickJS, which drops the cell when the target dies).
// What does depend on it is in corpus/determinism/weakref-gc.js and is checked native against wasm.
//// weakref: the constructor and its shape
[typeof WeakRef, WeakRef.length, WeakRef.name, Object.getPrototypeOf(WeakRef) === Function.prototype, Object.getOwnPropertyNames(WeakRef).sort().join(), WeakRef.prototype.constructor === WeakRef]
//// weakref: the prototype and its descriptors
var d = Object.getOwnPropertyDescriptor(WeakRef, 'prototype'); var m = Object.getOwnPropertyDescriptor(WeakRef.prototype, 'deref'); var t = Object.getOwnPropertyDescriptor(WeakRef.prototype, Symbol.toStringTag); [d.writable, d.enumerable, d.configurable, m.writable, m.enumerable, m.configurable, typeof m.value, WeakRef.prototype.deref.length, WeakRef.prototype.deref.name, t.value, t.writable, t.enumerable, t.configurable, Object.getOwnPropertyNames(WeakRef.prototype).sort().join(), Object.getPrototypeOf(WeakRef.prototype) === Object.prototype]
//// weakref: deref gives the target back
var o = {a: 1}; var w = new WeakRef(o); [w.deref() === o, w.deref() === w.deref(), w.deref().a, typeof w, w instanceof WeakRef, Object.prototype.toString.call(w), String(w)]
//// weakref: a function, an array and a class are targets
function f() {} var a = [1]; class C {} var w1 = new WeakRef(f), w2 = new WeakRef(a), w3 = new WeakRef(C); [w1.deref() === f, w2.deref() === a, w3.deref() === C]
//// weakref: a symbol is a target
var s = Symbol('k'); var w = new WeakRef(s); [w.deref() === s, typeof w.deref(), w.deref().description]
//// weakref: values that cannot be targets
var out = []; for (var v of [undefined, null, 1, 'x', true, 1n, Symbol.for('r'), Symbol.iterator === undefined]) { try { new WeakRef(v); out.push('ok'); } catch (e) { out.push(e.constructor.name); } } out.join()
//// weakref: no argument
try { new WeakRef(); 'ok' } catch (e) { e.constructor.name }
//// weakref: called without new
try { WeakRef({}); 'ok' } catch (e) { e.constructor.name }
//// weakref: well-known symbols are targets and registered ones are not
var r = []; try { new WeakRef(Symbol.iterator); r.push('ok'); } catch (e) { r.push(e.constructor.name); } try { new WeakRef(Symbol.for('x')); r.push('ok'); } catch (e) { r.push(e.constructor.name); } r.join()
//// weakref: deref on the wrong receiver
var out = []; for (var v of [undefined, null, 1, {}, [], new WeakMap(), new WeakSet(), Object.create(WeakRef.prototype), function () {}]) { try { WeakRef.prototype.deref.call(v); out.push('ok'); } catch (e) { out.push(e.constructor.name); } } out.join()
//// weakref: deref is not a constructor
try { new WeakRef.prototype.deref(); 'ok' } catch (e) { e.constructor.name }
//// weakref: a subclass
class W extends WeakRef { constructor(t) { super(t); this.extra = 1; } get both() { return this.deref(); } } var o = {z: 3}; var w = new W(o); [w instanceof W, w instanceof WeakRef, w.both === o, w.extra, Object.getPrototypeOf(w) === W.prototype]
//// weakref: new target and its prototype
function F() {} F.prototype = Array.prototype; var w = Reflect.construct(WeakRef, [{}], F); [Object.getPrototypeOf(w) === Array.prototype, w instanceof WeakRef]
//// weakref: new target with a non-object prototype falls back
function F() {} F.prototype = 3; var w = Reflect.construct(WeakRef, [{}], F); Object.getPrototypeOf(w) === WeakRef.prototype
//// weakref: the target is checked before the prototype is read
var log = []; function F() {} Object.defineProperty(F, 'prototype', {get: function () { log.push('proto'); return {}; }}); try { Reflect.construct(WeakRef, [1], F); } catch (e) { log.push(e.constructor.name); } log.join()
//// weakref: two references to one target
var o = {}; var a = new WeakRef(o), b = new WeakRef(o); [a === b, a.deref() === b.deref()]
//// weakref: a weak reference to a weak reference
var o = {}; var a = new WeakRef(o); var b = new WeakRef(a); [b.deref() === a, b.deref().deref() === o]
//// weakref: a proxy and a bound function are targets
var p = new Proxy({}, {}); var b = function () {}.bind(null); [new WeakRef(p).deref() === p, new WeakRef(b).deref() === b]
//// weakref: own properties of an instance
var w = new WeakRef({}); [Object.getOwnPropertyNames(w).length, Object.keys(w).length, JSON.stringify(w), w.hasOwnProperty('deref')]
//// weakref: usable as a key and a member of other collections
var o = {}; var w = new WeakRef(o); var m = new Map([[w, 1]]); var s = new Set([w]); var wm = new WeakMap([[w, 2]]); [m.get(w), s.has(w), wm.get(w)]
//// registry: the constructor and its shape
[typeof FinalizationRegistry, FinalizationRegistry.length, FinalizationRegistry.name, Object.getPrototypeOf(FinalizationRegistry) === Function.prototype, Object.getOwnPropertyNames(FinalizationRegistry).sort().join(), FinalizationRegistry.prototype.constructor === FinalizationRegistry]
//// registry: the prototype and its descriptors
var P = FinalizationRegistry.prototype; var r = Object.getOwnPropertyDescriptor(P, 'register'), u = Object.getOwnPropertyDescriptor(P, 'unregister'), t = Object.getOwnPropertyDescriptor(P, Symbol.toStringTag); [r.writable, r.enumerable, r.configurable, u.writable, u.enumerable, u.configurable, P.register.length, P.unregister.length, P.register.name, P.unregister.name, t.value, t.writable, t.enumerable, t.configurable, Object.getOwnPropertyNames(P).sort().join()]
//// registry: the constructor needs a callable
var out = []; for (var v of [undefined, null, 1, 'x', {}, [], Symbol('s'), true]) { try { new FinalizationRegistry(v); out.push('ok'); } catch (e) { out.push(e.constructor.name); } } out.join()
//// registry: a function, a class and a bound function are callables
var out = []; for (var v of [function () {}, () => {}, async function () {}, function* () {}, Math.max, function () {}.bind(null), new Proxy(function () {}, {})]) { try { new FinalizationRegistry(v); out.push('ok'); } catch (e) { out.push(e.constructor.name); } } out.join()
//// registry: a class constructor is a callable value too
class C {} var r = new FinalizationRegistry(C); typeof r
//// registry: called without new
try { FinalizationRegistry(function () {}); 'ok' } catch (e) { e.constructor.name }
//// registry: toString and the prototype chain
var r = new FinalizationRegistry(function () {}); [Object.prototype.toString.call(r), String(r), r instanceof FinalizationRegistry, Object.getPrototypeOf(r) === FinalizationRegistry.prototype, Object.getOwnPropertyNames(r).length]
//// registry: register returns undefined
var r = new FinalizationRegistry(function () {}); var o = {}; [r.register(o, 1), r.register(o, 1, o), r.register({}, 'x', {}), r.register(Symbol('s'), 2)]
//// registry: a held value of any type
var r = new FinalizationRegistry(function () {}); var out = []; for (var v of [undefined, null, 0, -0, NaN, 'x', true, 1n, Symbol('h'), {}, [], function () {}]) { try { r.register({}, v); out.push('ok'); } catch (e) { out.push(e.constructor.name); } } out.join()
//// registry: the held value may not be the target
var r = new FinalizationRegistry(function () {}); var o = {}; var s = Symbol('t'); var out = []; try { r.register(o, o); out.push('ok'); } catch (e) { out.push(e.constructor.name); } try { r.register(s, s); out.push('ok'); } catch (e) { out.push(e.constructor.name); } try { r.register(o, {}); out.push('ok'); } catch (e) { out.push(e.constructor.name); } out.join()
//// registry: the held value is compared with SameValue
var r = new FinalizationRegistry(function () {}); var out = []; for (var t of [{}, Symbol('s')]) { try { r.register(t, t); out.push('ok'); } catch (e) { out.push(e.constructor.name); } } out.join()
//// registry: values that cannot be targets
var r = new FinalizationRegistry(function () {}); var out = []; for (var v of [undefined, null, 1, 'x', true, 1n, Symbol.for('r')]) { try { r.register(v, 'h'); out.push('ok'); } catch (e) { out.push(e.constructor.name); } } out.join()
//// registry: the token may be undefined, an object or a symbol, and nothing else
var r = new FinalizationRegistry(function () {}); var out = []; for (var v of [undefined, {}, Symbol('t'), null, 1, 'x', true, 1n, Symbol.for('r')]) { try { r.register({}, 'h', v); out.push('ok'); } catch (e) { out.push(e.constructor.name); } } out.join()
//// registry: the checks come in the order of the specification
var r = new FinalizationRegistry(function () {}); var out = []; try { r.register(1, 1, 1); } catch (e) { out.push(e.constructor.name); } try { r.register(1, 1); } catch (e) { out.push(e.constructor.name); } var o = {}; try { r.register(o, o, 1); } catch (e) { out.push(e.constructor.name); } out.join()
//// registry: unregister returns whether it removed something
var keep = []; var r = new FinalizationRegistry(function () {}); var t = {}, u = {}; keep.push({}, {}, {}); r.register(keep[0], 1, t); r.register(keep[1], 2, t); r.register(keep[2], 3, u); [r.unregister(t), r.unregister(t), r.unregister(u), r.unregister(u), r.unregister({})]
//// registry: a token that nothing used
var r = new FinalizationRegistry(function () {}); [r.unregister({}), r.unregister(Symbol('x'))]
//// registry: a symbol token
var keep = {}; var r = new FinalizationRegistry(function () {}); var s = Symbol('t'); r.register(keep, 1, s); [r.unregister(s), r.unregister(s)]
//// registry: an object that is both target and token
var r = new FinalizationRegistry(function () {}); var o = {}; r.register(o, 1, o); [r.unregister(o), r.unregister(o)]
//// registry: unregister rejects what cannot be a token
var r = new FinalizationRegistry(function () {}); var out = []; for (var v of [undefined, null, 1, 'x', true, 1n, Symbol.for('r')]) { try { r.unregister(v); out.push('ok'); } catch (e) { out.push(e.constructor.name); } } out.join()
//// registry: register and unregister on the wrong receiver
var out = []; for (var v of [undefined, null, 1, {}, [], new WeakRef({}), new WeakMap(), Object.create(FinalizationRegistry.prototype)]) { try { FinalizationRegistry.prototype.register.call(v, {}, 1); out.push('ok'); } catch (e) { out.push(e.constructor.name); } try { FinalizationRegistry.prototype.unregister.call(v, {}); out.push('ok'); } catch (e) { out.push(e.constructor.name); } } out.join()
//// registry: neither method is a constructor
var r = new FinalizationRegistry(function () {}); var out = []; try { new r.register({}, 1); out.push('ok'); } catch (e) { out.push(e.constructor.name); } try { new r.unregister({}); out.push('ok'); } catch (e) { out.push(e.constructor.name); } out.join()
//// registry: a subclass
class R extends FinalizationRegistry { constructor(cb) { super(cb); this.n = 0; } add(t) { this.n++; return this.register(t, 'h'); } } var r = new R(function () {}); [r.add({}), r.n, r instanceof R, r instanceof FinalizationRegistry, r.unregister({})]
//// registry: new target and its prototype
function F() {} F.prototype = Array.prototype; var r = Reflect.construct(FinalizationRegistry, [function () {}], F); [Object.getPrototypeOf(r) === Array.prototype, r instanceof FinalizationRegistry]
//// registry: the callback is checked before the prototype is read
var log = []; function F() {} Object.defineProperty(F, 'prototype', {get: function () { log.push('proto'); return {}; }}); try { Reflect.construct(FinalizationRegistry, [1], F); } catch (e) { log.push(e.constructor.name); } log.join()
//// registry: the same target and different tokens
var r = new FinalizationRegistry(function () {}); var o = {}, t1 = {}, t2 = {}; r.register(o, 'a', t1); r.register(o, 'b', t2); [r.unregister(t1), r.unregister(t2), r.unregister(t1)]
//// registry: register a lot and unregister them all
var keep = []; var r = new FinalizationRegistry(function () {}); var tokens = []; for (var i = 0; i < 300; i++) { var t = {}; tokens.push(t); var g = {}; keep.push(g); r.register(g, i, t); } var n = 0; for (var t of tokens) { if (r.unregister(t)) n++; } [n, r.unregister(tokens[0])]
//// registry: register a lot under one token
var keep = []; var r = new FinalizationRegistry(function () {}); var t = {}; for (var i = 0; i < 300; i++) { var g = {}; keep.push(g); r.register(g, i, t); } [r.unregister(t), r.unregister(t)]
//// registry: cleanupSome is not provided
var r = new FinalizationRegistry(function () {}); [typeof r.cleanupSome, 'cleanupSome' in FinalizationRegistry.prototype]
//// both: weak collections and the new types do not share methods
[typeof WeakRef.prototype.set, typeof WeakMap.prototype.deref, typeof FinalizationRegistry.prototype.deref, typeof WeakSet.prototype.register]
//// both: globalThis properties
var d1 = Object.getOwnPropertyDescriptor(globalThis, 'WeakRef'), d2 = Object.getOwnPropertyDescriptor(globalThis, 'FinalizationRegistry'); [d1.writable, d1.enumerable, d1.configurable, d2.writable, d2.enumerable, d2.configurable, Object.keys(globalThis).indexOf('WeakRef')]
//// both: a weak reference to a registry and the other way round
var r = new FinalizationRegistry(function () {}); var w = new WeakRef(r); var w2 = new WeakRef(w); r.register(w2, 'x', w); [w.deref() === r, w2.deref() === w, r.unregister(w), r.unregister(w)]
//// both: a callback that is never called here
var called = 0; var r = new FinalizationRegistry(function () { called++; }); for (var i = 0; i < 10; i++) { r.register({}, i); } called
