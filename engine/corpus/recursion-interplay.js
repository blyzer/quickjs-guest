//// super through a bound parent, then an unrelated new inside
function Other() { this.k = 1 } Other.prototype.tag = 'other';
class A { constructor() { this.o = new Other(); } }
var B0 = A.bind(null);
class B extends B0 { constructor() { super(); } }
var b = new B(); [Object.getPrototypeOf(b) === B.prototype, Object.getPrototypeOf(b.o) === Other.prototype, b.o.tag].join()
//// super through a proxy parent with a construct trap that does an unrelated new
function Other() { this.k = 1 } Other.prototype.tag = 'other';
class A { constructor() { this.v = 1; } }
var P = new Proxy(A, { construct(t, args, nt) { var o = new Other(); var r = Reflect.construct(t, args, nt); r.o = o; return r; } });
class B extends P { constructor() { super(); } }
var b = new B(); [Object.getPrototypeOf(b) === B.prototype, Object.getPrototypeOf(b.o) === Other.prototype, b.v].join()
//// proxy construct trap that never uses new.target, built-in parent
class B extends Array { constructor() { super(3); } }
var b = new B(); [b.length, b instanceof B, Array.isArray(b)].join()
//// super in a class extending a proxy of a native with get trap on prototype
var P = new Proxy(Array, { get(t, k, r) { return Reflect.get(t, k, r); } });
class B extends P { constructor() { super(2); } }
var b = new B(); [b.length, b instanceof B].join()
//// parent prototype getter that runs a new
function Other() {} Other.prototype.id = 'o';
var nt = new Proxy(function () {}, { get(t, k) { if (k === 'prototype') { return Other.prototype; } return t[k]; } });
class A { constructor() { this.x = new Other(); } }
class B extends A { constructor() { super(); } }
var b = Reflect.construct(B, [], nt); [Object.getPrototypeOf(b) === Other.prototype, Object.getPrototypeOf(b.x) === Other.prototype, b.x.id].join()
//// a thrown error in the parent resets the new target for later constructions
class A { constructor() { throw new Error('x'); } }
class B extends A { constructor() { super(); } }
function Q() {} Q.prototype.tag = 'q';
var r = ''; try { new B() } catch (e) { r = e.message } var q = new Q(); r + '/' + q.tag + '/' + (Object.getPrototypeOf(q) === Q.prototype)
//// super with arguments that construct, and spread
function Z(n) { this.n = n } 
class A { constructor(a, b, c) { this.s = [a.n, b.n, c.n].join(); } }
class B extends A { constructor() { super(new Z(1), new Z(2), ...[new Z(3)]); } }
new B().s
//// super() twice, second after a throw in the argument
class A { constructor() { this.a = 1 } }
class B extends A { constructor() { super(); try { super(1, (function () { throw 7 })()) } catch (e) { this.e = e } } }
var r; try { r = new B().e } catch (e) { r = e.name } r
//// derived constructor returning an object and super never called
class A {}
class B extends A { constructor() { return { z: 1 } } }
new B().z
//// ordering: sync part, then jobs, across nested async calls
var log = [];
async function inner(n) { log.push('i' + n + 'a'); await null; log.push('i' + n + 'b'); return n; }
async function outer() { log.push('o0'); var a = await inner(1); log.push('o1:' + a); var b = await inner(2); log.push('o2:' + b); return a + b; }
outer().then(function (v) { log.push('done' + v) }); Promise.resolve().then(function () { log.push('p1') }).then(function () { log.push('p2') });
log.push('sync');
//@@
log.join('|')
//// the resolution values: return a promise, a thenable, a plain value
var log = [];
async function a() { return 1 } async function b() { return Promise.resolve(2) } async function c() { return { then(r) { r(3) } } }
a().then(function (v) { log.push('a' + v) }); b().then(function (v) { log.push('b' + v) }); c().then(function (v) { log.push('c' + v) });
Promise.resolve().then(function () { log.push('t1') }).then(function () { log.push('t2') }).then(function () { log.push('t3') }).then(function () { log.push('t4') });
//@@
log.join('|')
//// throw before the first await is a rejection, after is a rejection too
var log = [];
async function t1() { throw new Error('early') } async function t2() { await null; throw new Error('late') }
t1().catch(function (e) { log.push(e.message) }); t2().catch(function (e) { log.push(e.message) }); log.push('sync');
//@@
log.join('|')
//// try/finally around an await and an early return
var log = [];
async function f() { try { log.push('t'); await null; log.push('t2'); return 'r' } finally { log.push('fin') } }
f().then(function (v) { log.push(v) }); log.push('sync');
//@@
log.join('|')
//// finally that overrides, before the first await
var log = [];
async function f() { try { return 1 } finally { log.push('fin') } }
async function g() { try { throw new Error('x') } finally { return 'swallowed' } }
f().then(function (v) { log.push('f' + v) }); g().then(function (v) { log.push('g' + v) }); log.push('s');
//@@
log.join('|')
//// catch inside the async body of an exception from a callee, before any await
var log = [];
function bad() { throw new Error('bad') }
async function f() { try { bad() } catch (e) { log.push('caught ' + e.message) } await null; return 'ok' }
f().then(function (v) { log.push(v) }); log.push('s');
//@@
log.join('|')
//// exception crosses an async frame and a plain frame on the way to a catch in the outer plain frame
var log = [];
async function a() { throw new Error('a') }
function wrap() { return a() }
try { wrap().catch(function (e) { log.push('c:' + e.message) }); log.push('no throw') } catch (e) { log.push('threw') } log.push('s');
//@@
log.join('|')
//// async function called by Array.prototype.map and by then callbacks (native boundary)
var log = [];
async function f(x) { await null; return x * 2 }
Promise.all([1, 2, 3].map(f)).then(function (v) { log.push(v.join()) });
Promise.resolve(5).then(f).then(function (v) { log.push('then:' + v) });
//@@
log.join('|')
//// an async arrow, an async method, an async function expression, this and arguments
var o = { v: 10, async m(x) { await null; return this.v + x }, f: async function () { return arguments.length }, g: async (a, b = 2) => a + b };
var log = [];
o.m(1).then(function (v) { log.push(v) }); o.f(1, 2, 3).then(function (v) { log.push('n' + v) }); o.g(1).then(function (v) { log.push('g' + v) });
//@@
log.join('|')
//// new.target and super inside an async method of a derived class
class A { async m() { return 'A' } }
class B extends A { async m() { var s = await super.m(); return s + 'B' } }
var log = []; new B().m().then(function (v) { log.push(v) });
//@@
log.join('|')
//// async function called with new is a TypeError
async function f() {} var r; try { new f() } catch (e) { r = e.name } r
//// deep recursion through await, error at bottom, resolution all the way up
var log = [];
async function d(n) { if (n === 0) { await null; throw new Error('bottom') } try { return await d(n - 1) } finally { if (n === 1 || n === 50) log.push('f' + n) } }
d(60).catch(function (e) { log.push(e.message) });
//@@
log.join('|')
//// recursion depth well past the old cap: 300 deep, resolves
async function d(n) { if (n === 0) { return 0 } return 1 + await d(n - 1) }
var log = []; d(300).then(function (v) { log.push(v) });
//@@
log.join('|')
//// recursion without await in the middle
async function d(n) { if (n === 0) { await null; return 0 } return d(n - 1) }
var log = []; d(200).then(function (v) { log.push(v) });
//@@
log.join('|')
//// allocation pressure inside deep async chains (collections while frames are live)
var log = [];
async function d(n) { var junk = []; for (var i = 0; i < 40; i++) { junk.push({ i: i, s: 'x' + i }) } if (n === 0) { await null; return junk.length } var r = await d(n - 1); return r + junk.length + junk[39].i }
d(80).then(function (v) { log.push(v) });
//@@
log.join('|')
//// async generator and for await still work beside inline async
var log = [];
async function* g() { yield 1; await null; yield 2 }
async function main() { for await (var v of g()) { log.push(v) } return 'end' }
main().then(function (v) { log.push(v) });
//@@
log.join('|')
//// generator inside async, async inside generator body
function* gen() { var r = yield (async function () { return 5 })(); return r }
var it = gen(); var p = it.next().value; var log = []; p.then(function (v) { log.push(v) });
//@@
log.join('|')
//// for-of break calls return and finally blocks run in order
var log = [];
function* g() { try { yield 1; yield 2; yield 3 } finally { log.push('fin') } }
for (var v of g()) { log.push(v); if (v === 2) break }
log.join()
//// destructuring partial consumption closes the generator
var log = [];
function* g() { try { yield 1; yield 2; yield 3 } finally { log.push('closed') } }
var [a, b] = g(); log.push(a + ':' + b); log.join()
//// destructuring all of it does not call return
var log = [];
function* g() { try { yield 1 } finally { log.push('fin') } }
var [a, b] = g(); log.push(String(a) + ':' + String(b)); log.join()
//// spread, array from, and a throw in the middle of the generator
var log = [];
function* g() { yield 1; yield 2; throw new Error('mid') }
var r; try { r = [...g()] } catch (e) { r = e.message } r
//// yield* forwards next values, return and throw, and the return value
var log = [];
function* inner() { var x = yield 'a'; log.push('got ' + x); try { yield 'b' } catch (e) { log.push('caught ' + e); } return 'ret' }
function* outer() { var r = yield* inner(); log.push('inner returned ' + r); yield 'c' }
var it = outer(); log.push(it.next().value); log.push(it.next('X').value); log.push(it.throw('T').value); log.push(it.next().done); log.join('|')
//// yield* return() reaches the inner generator
var log = [];
function* inner() { try { yield 1; yield 2 } finally { log.push('inner fin') } }
function* outer() { try { yield* inner() } finally { log.push('outer fin') } }
var it = outer(); it.next(); var r = it.return('R'); log.push(r.value + ':' + r.done); log.join('|')
//// a replaced next on a generator object is still used by for-of
var log = [];
function* g() { yield 1; yield 2 }
var it = g(); var real = it.next; var calls = 0;
it.next = function () { calls++; return real.call(this) };
it[Symbol.iterator] = function () { return this };
var s = 0; for (var v of it) { s += v } s + ':' + calls
//// a borrowed next called on a non-generator is a TypeError
function* g() { yield 1 }
var real = g().next; var r; try { real.call({}) } catch (e) { r = e.constructor.name } r
//// the intrinsic next on a different generator in for-of position
function* a() { yield 'a1'; yield 'a2' } function* b() { yield 'b1' }
var ia = a(); ia.next = b().next; ia[Symbol.iterator] = function () { return this };
var r = []; try { for (var v of ia) { r.push(v); if (r.length > 3) break } } catch (e) { r.push(e.constructor.name) } r.join()
//// generator that resumes itself while running throws TypeError
var it; function* g() { try { it.next() } catch (e) { yield e.constructor.name } }
it = g(); it.next().value
//// yield* over a string, an array, and a custom iterator
function* g() { yield* 'ab'; yield* [1, 2]; yield* { [Symbol.iterator]() { var i = 0; return { next() { return i < 2 ? { value: 'c' + i++, done: false } : { value: 9, done: true } } } } } }
[...g()].join()
//// deep yield* chain 100 deep, values and return
function* d(n) { if (n === 0) { yield 'leaf'; return 'rv' } var r = yield* d(n - 1); return r + n % 10 }
var it = d(100); var v = it.next().value; var last = it.next(); v + ':' + last.value.length + ':' + last.done
//// the same chain driven by for-of and by spread
function* d(n) { if (n === 0) { yield 'x'; return } yield* d(n - 1); yield n }
[...d(90)].length + ':' + (function () { var c = 0; for (var v of d(90)) { c++ } return c })()
//// allocation inside a deep generator chain while collections run
function* d(n) { var junk = []; for (var i = 0; i < 30; i++) junk.push({ i: i }); if (n === 0) { yield junk.length; return 0 } var r = yield* d(n - 1); yield junk[29].i + r; return r + 1 }
var out = []; for (var v of d(80)) out.push(v); out.length + ':' + out[0] + ':' + out[out.length - 1]
//// await inside for-of over a generator inside an async function with a throw to the outside
async function f() { function* g() { yield 1; throw new Error('boom') } var s = 0; try { for (var v of g()) { await null; s += v } } catch (e) { return s + e.message } }
var out; f().then(function (v) { out = v }); 0
//@@
out
//// async generator driven through for await, with return from the loop
var log = [];
async function* g() { try { yield 1; yield 2; yield 3 } finally { log.push('fin') } }
async function main() { for await (var v of g()) { log.push(v); if (v === 2) { break } } return 'end' }
main().then(function (r) { log.push(r) }); 0
//@@
log.join()
//// generator as an object method, in a class, with this
var o = { k: 5, *g() { yield this.k; yield* [this.k + 1] } };
class C { static *s() { yield 'S' } *i() { yield this instanceof C } }
[...o.g(), ...C.s(), ...new C().i()].join()
