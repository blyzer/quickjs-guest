//// super chain 300 deep
var C = class { constructor() { this.n = 1 } };
for (var i = 0; i < 300; i++) { C = (function (P) { return class extends P { constructor() { super(); this.n = this.n + 1 } } })(C) }
new C().n
//// super chain 700 deep with fields and new.target
var seen = 0;
var C = class { constructor() { if (new.target === Top) seen = seen + 1 } };
for (var i = 0; i < 700; i++) { C = (function (P) { return class extends P { f = 1; constructor() { super() } } })(C) }
var Top = C;
var o = new C(); [seen, o.f, Object.getPrototypeOf(o) === C.prototype].join()
//// super chain 500 with allocation in each constructor
var C = class { constructor() { this.a = [] } };
for (var i = 0; i < 500; i++) { C = (function (P, k) { return class extends P { constructor() { super(); this.a.push(new Array(40).fill(k)); var junk = []; for (var j = 0; j < 30; j++) junk.push({ j: j, s: 'x' + j }) } } })(C, i) }
var o = new C(); o.a.length + ':' + o.a[0][0] + ':' + o.a[499][0]
//// super chain with spread arguments
class A { constructor(...a) { this.a = a } }
class B extends A { constructor(...a) { super(...a, 3) } }
class C extends B { constructor() { super(...[1, 2]) } }
new C().a.join()
//// parent returns another object
var other = { tag: 'other' };
class A { constructor() { return other } }
class B extends A { constructor() { super(); this.x = 1 } }
var b = new B(); [b === other, b.x, b.tag].join()
//// parent throws and the derived constructor catches it
class A { constructor() { throw new Error('boom') } }
class B extends A { constructor() { try { super() } catch (e) { this.caught = e.message } } }
var r; try { new B(); r = 'no error' } catch (e) { r = e.constructor.name } r
//// parent throws, caller catches, later constructions are fine
var n = 0;
class A { constructor(f) { if (f) throw new RangeError('r'); n = n + 1 } }
class B extends A { constructor(f) { super(f) } }
class C extends B { constructor(f) { super(f) } }
var out = [];
for (var i = 0; i < 6; i++) { try { new C(i % 2 == 0); out.push('ok') } catch (e) { out.push(e.name) } }
out.join() + ':' + n + ':' + new C(false).constructor.name
//// second super call
var calls = 0;
class A { constructor() { calls = calls + 1 } }
class B extends A { constructor() { super(); try { super() } catch (e) { this.e = e.constructor.name } } }
var b = new B(); calls + ',' + b.e
//// super before this and missing super
class A {}
class B extends A { constructor() { } }
class C extends A { constructor() { this.x = 1; super() } }
var r = []; try { new B() } catch (e) { r.push(e.name) } try { new C() } catch (e) { r.push(e.name) } r.join()
//// derived constructor result checks
class A {}
class B extends A { constructor() { super(); return 1 } }
class C extends A { constructor() { super(); return undefined } }
class D extends A { constructor() { super(); return { d: 1 } } }
var r = []; try { new B() } catch (e) { r.push(e.name) } r.push(new C() instanceof C); r.push(new D().d); r.join()
//// super with a built-in parent still works
class A extends Array { constructor() { super(3) } }
class B extends Error { constructor(m) { super(m); this.k = 1 } }
class C extends B { constructor() { super('cm') } }
class M extends Map { constructor() { super([[1, 2]]) } }
var c = new C(); [new A().length, c.message, c.k, c instanceof Error, new M().get(1)].join()
//// super chain that ends in a built-in
class A extends Array {}
var C = A;
for (var i = 0; i < 150; i++) { C = (function (P) { return class extends P { constructor() { super(2) } } })(C) }
var o = new C(); [o.length, Array.isArray(o), o instanceof A].join()
//// super chain through a bound function and a proxy
function F() { this.f = 1 }
var B = F.bind(null);
class A extends B { constructor() { super() } }
var P = new Proxy(class { constructor() { this.p = 2 } }, {});
class Q extends P { constructor() { super() } }
class R extends Q { constructor() { super() } }
var a = new A(); var r = new R(); [a.f, r.p, r instanceof Q].join()
//// Reflect.construct with a new target through a chain
class A { constructor() { this.nt = new.target === Other } }
class B extends A { constructor() { super() } }
class C extends B { constructor() { super() } }
function Other() {}
Other.prototype = { marker: 7 };
var o = Reflect.construct(C, [], Other); [o.nt, o.marker, o instanceof C].join()
//// extends null and a plain function parent
function P() { this.p = 1 }
class A extends P { constructor() { super(); this.a = 2 } }
class N extends null { constructor() { return Object.create(N.prototype) } }
[new A().p + new A().a, new N() instanceof N].join()
//// getter and accessor side effects around super
var log = [];
class A { constructor() { log.push('A') } get v() { return 1 } }
class B extends A { constructor() { log.push('B1'); super(); log.push('B2 ' + this.v) } }
class C extends B { constructor() { log.push('C1'); super(); log.push('C2') } }
new C(); log.join()
//// unwinding through many super frames then new.target
class A { constructor(d) { if (d == 0) throw new Error('deep') } }
var C = A, depth = 200;
for (var i = 0; i < depth; i++) { C = (function (P) { return class extends P { constructor(d) { super(d) } } })(C) }
var r = [];
for (var k = 0; k < 3; k++) { try { new C(0) } catch (e) { r.push(e.message) } }
function NT() { return new.target === NT }
r.push(new NT() instanceof NT); r.push(new C(1) instanceof C); r.join()
//// a super frame that finishes through finally
class A { constructor() { try { return { f: 1 } } finally { this.z = 1 } } }
class B extends A { constructor() { super(); this.b = 2 } }
var b = new B(); [b.f, b.b, b.z].join()
//// generators and async functions called inside super chains
function* g() { yield 1; yield 2 }
class A { constructor() { this.s = [...g()].join() } }
class B extends A { constructor() { super(); this.t = [...g()].length } }
class C extends B { constructor() { super() } }
var c = new C(); c.s + ':' + c.t
//// async first segment throws
async function f() { throw new TypeError('t') }
f().then(function () { return 'ok' }, function (e) { return 'rejected ' + e.name })
//// async callee throws before and after the first await
function bad() { throw new RangeError('b') }
async function a() { bad() }
async function b() { await null; bad() }
Promise.all([a().catch(function (e) { return 'a:' + e.name }), b().catch(function (e) { return 'b:' + e.name })]).then(function (r) { return r.join() })
//// try catch finally around await and return
var log = [];
async function f(x) { try { log.push('t'); if (x) throw 'e'; return await 1 } catch (e) { log.push('c' + e); return 'from catch' } finally { log.push('f') } }
Promise.all([f(false), f(true)]).then(function (r) { return r.join() + ':' + log.join() })
//// return in finally overrides
async function f() { try { throw new Error('x') } finally { return 'finally wins' } }
async function g() { try { await 1; return 'try' } finally { return 'fin2' } }
Promise.all([f(), g()]).then(function (r) { return r.join() })
//// ordering of effects across nested async calls
var log = [];
async function a() { log.push('a1'); await null; log.push('a2') }
async function b() { log.push('b1'); await a(); log.push('b2') }
async function c() { log.push('c1'); await b(); log.push('c2') }
c(); log.push('sync'); Promise.resolve().then(function () { log.push('p') });
var t = Promise.resolve(); for (var i = 0; i < 12; i++) t = t.then(function () {}); t.then(function () { return log.join() })
//// async functions called from natives
Promise.all([1, 2, 3].map(async function (x) { await null; return x * 2 })).then(function (r) { return r.join() })
//// async arrow methods and this
var o = { v: 5, m: async function () { return this.v }, n() { return (async () => this.v + 1)() } };
class K { constructor() { this.k = 9 } async am() { return await this.k } static async sm() { return 's' } }
Promise.all([o.m(), o.n(), new K().am(), K.sm()]).then(function (r) { return r.join() })
//// super in an async method
class A { get g() { return 'ag' } m() { return 'am' } }
class B extends A { async m() { return super.m() + (await 1) + super.g } }
new B().m()
//// return a promise and a thenable
var th = { then: function (res) { res('thenable') } };
async function a() { return Promise.resolve('p') }
async function b() { return th }
async function c() { return await th }
Promise.all([a(), b(), c()]).then(function (r) { return r.join() })
//// rejections flow through return and return await
async function r() { throw 'x' }
async function a() { return r() }
async function b() { return await r() }
async function c() { try { return r() } catch (e) { return 'never' } }
async function d() { try { return await r() } catch (e) { return 'caught ' + e } }
Promise.all([a().catch(function (e) { return 'a' + e }), b().catch(function (e) { return 'b' + e }), c().catch(function (e) { return 'c' + e }), d()]).then(function (r) { return r.join() })
//// default parameter errors reject
async function f(a = (function () { throw new Error('dp') })()) { return a }
f().then(function () { return 'no' }, function (e) { return e.message })
//// await a promise whose constructor getter throws
var p = Promise.resolve(1);
Object.defineProperty(p, 'constructor', { get: function () { throw 'boom' } });
async function f() { try { await p } catch (e) { return 'caught ' + e } }
f()
//// async chain 300 deep with awaits
async function f(n) { if (n) { var r = await f(n - 1); return r + 1 } return 0 }
f(300)
//// async chain 300 deep with return
async function f(n) { if (n) return f(n - 1); return 'bottom' }
f(300)
//// async chain 250 deep with allocation and collections
async function f(n) { var junk = []; for (var j = 0; j < 40; j++) junk.push({ j: j, a: [j, j] }); if (n) { var r = await f(n - 1); return r + junk.length } return 0 }
f(250)
//// async chain where the bottom throws
async function f(n) { if (n) return await f(n - 1); throw new Error('bottom') }
f(200).then(function () { return 'no' }, function (e) { return e.message })
//// async chain where a middle level catches
async function f(n) { if (n == 100) { try { await f(n - 1) } catch (e) { return 'mid ' + e } } if (n) return await f(n - 1); throw 'bottom' }
f(150)
//// async calls inside a generator body
async function a(x) { return x * 2 }
function* g() { yield a(1); yield a(2); yield a(3) }
Promise.all([...g()]).then(function (r) { return r.join() })
//// generators called inside an async body
function* g(n) { for (var i = 0; i < n; i++) yield i }
async function f() { var s = 0; for (var x of g(5)) { s = s + (await x) } return s }
f()
//// async function that calls itself without awaiting
var out = [];
async function f(n) { if (n) { var p = f(n - 1); out.push(n); await p } return n }
f(50).then(function () { return out.slice(0, 4).join() + ':' + out.length })
//// many async calls pending at once
var ps = [];
async function f(i) { await null; await null; return i }
for (var i = 0; i < 200; i++) ps.push(f(i));
Promise.all(ps).then(function (r) { return r.length + ':' + r[199] })
//// async call as an argument and in an expression
async function a() { return 1 }
function g(x, y) { return [x instanceof Promise, y] }
async function b() { return g(a(), await a()).join() }
b()
//// await in a loop with continue break and labels
async function f() { var s = 0; outer: for (var i = 0; i < 5; i++) { for (var j = 0; j < 5; j++) { if (j == 3) continue outer; if (i == 3) break outer; s = s + (await (i * 10 + j)) } } return s }
f()
//// async function in a for-in and with closures
async function f(o) { var fs = []; for (var k in o) { fs.push(async function () { return k + await o[k] }) } var r = []; for (var h of fs) r.push(await h()); return r.join() }
f({ a: 1, b: 2 })
//// new on an async function is a TypeError
async function f() {}
var r; try { new f() } catch (e) { r = e.name } r
//// async function called with call apply and bind
async function f(a, b) { return this.k + a + b }
Promise.all([f.call({ k: 1 }, 2, 3), f.apply({ k: 10 }, [20, 30]), f.bind({ k: 100 }, 200)(300)]).then(function (r) { return r.join() })
//// exception in a callee of an async frame rejects once
function inner() { throw new Error('in') }
function mid() { inner() }
async function f() { mid(); return 'unreached' }
var n = 0;
f().then(function () { n = 100 }, function (e) { n = n + 1 });
Promise.resolve().then(function () {}).then(function () { return n })
//// generators: a yield* chain 100 deep
function* d(n) { if (n) yield* d(n - 1); yield n } var c = 0, s = 0; for (var x of d(100)) { c++; s += x } c + ':' + s
//// generators: a for-of chain 100 deep
function* d(n) { if (n) { for (var x of d(n - 1)) yield x } yield n } var c = 0, s = 0; for (var x of d(100)) { c++; s += x } c + ':' + s
//// generators: allocation under a deep chain
function* d(n) { var junk = []; for (var i = 0; i < 30; i++) junk.push({ a: [i], s: 's' + i }); if (n) yield* d(n - 1); yield junk.length + n } var t = 0, c = 0; for (var x of d(100)) { t += x; c++ } t + ':' + c
//// generators: a throw at the bottom of a deep chain reaches every level
var seen = 0; function* d(n) { try { if (n) yield* d(n - 1); else throw new Error('bottom') } catch (e) { seen++; throw e } } var r; try { for (var x of d(100)) {} r = 'none' } catch (e) { r = e.message } r + ':' + seen
//// generators: return and throw travel down a delegation chain
var closed = 0; function* d(n) { try { if (n) yield* d(n - 1); yield n } finally { closed++ } } var g = d(60); g.next(); var r1 = g.return(7).value; var h = d(60); h.next(); var r2; try { h.throw(new Error('t')) } catch (e) { r2 = e.message } r1 + ':' + r2 + ':' + closed
//// generators: a replaced next goes through the call
function* g() { yield 1; yield 2 } var it = g(); var calls = 0; var real = it.next; it.next = function (v) { calls++; return real.call(this, v) }; var a = []; for (var x of it) a.push(x); a.join() + ':' + calls
//// generators: the intrinsic next borrowed by something that is not a generator
function* g() { yield 1 } var fake = { next: Object.getPrototypeOf(g.prototype).next, [Symbol.iterator]() { return this } }; var r; try { for (var y of fake) {} r = 'no' } catch (e) { r = e.name } r
//// generators: yield* hands the inner result object through untouched
function* inner() { yield 1; return 9 } function* outer() { var v = yield* inner(); yield v } var g = outer(); var a = g.next(), b = g.next(), c = g.next(); [a.value, a.done, b.value, b.done, c.done].join()
//// generators: yield* over an iterator whose next is the generator's own, on another generator
function* a() { yield 'a1'; yield 'a2' } function* b() { var ia = a(); yield* { [Symbol.iterator]() { return ia }, next: ia.next.bind(ia) } } [...b()].join()
