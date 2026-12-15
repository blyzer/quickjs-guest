//// header note
// Async functions, arrows and methods and `await`, compared with QuickJS. See promises.js for the `//@@` steps.
//// async: shape: functions, prototypes, descriptors
var f = async function () {}; var A = Object.getPrototypeOf(f); var r = [typeof f, f.length, f.name, f.hasOwnProperty('prototype'), Object.prototype.toString.call(f), A === Function.prototype, A[Symbol.toStringTag], Object.getPrototypeOf(A) === Function.prototype, (async () => {}).length, (async function (a, b) {}).length, Object.getPrototypeOf(async () => {}) === A, Object.getPrototypeOf(async function () {}) === A]; try { new f(); } catch (e) { r.push(e.name); } r.join()
//@@
1
//// async: order: await of a plain value takes one tick
var log = []; async function f() { log.push('a'); await 0; log.push('b'); await 0; log.push('c'); } f(); Promise.resolve().then(function () { log.push('p1'); }).then(function () { log.push('p2'); }).then(function () { log.push('p3'); }); log.push('sync');
//@@
log.join()
//// async: order: await of a native promise
var log = []; async function f() { await Promise.resolve(); log.push('f'); } f(); Promise.resolve().then(function () { log.push(1); }).then(function () { log.push(2); });
//@@
log.join()
//// async: order: await of a thenable
var log = []; var th = { then: function (r) { log.push('then'); r('v'); } }; async function f() { var v = await th; log.push(v); } f(); log.push('sync');
//@@
log.join()
//// async: order: returning a promise from an async function
var log = []; async function f() { return Promise.resolve('x'); } async function g() { return 'y'; } f().then(function (v) { log.push(v); }); g().then(function (v) { log.push(v); }); Promise.resolve().then(function () { log.push(1); }).then(function () { log.push(2); }).then(function () { log.push(3); }).then(function () { log.push(4); });
//@@
log.join()
//// async: return: value, undefined, thrown
var log = []; async function a() { return 1; } async function b() {} async function c() { throw 2; } a().then(function (v) { log.push('a' + v); }); b().then(function (v) { log.push('b' + v); }); c().catch(function (e) { log.push('c' + e); });
//@@
log.join()
//// async: await: a rejection is catchable and finally runs
var log = []; async function f() { try { await Promise.reject('no'); log.push('not here'); } catch (e) { log.push('caught ' + e); } finally { log.push('finally'); } return 'ok'; } f().then(function (v) { log.push(v); });
//@@
log.join()
//// async: await: rejection propagates to the caller's promise
var log = []; async function inner() { await null; throw new RangeError('inner'); } async function outer() { try { await inner(); } catch (e) { log.push(e.name); throw e; } } outer().catch(function (e) { log.push('outer ' + e.message); });
//@@
log.join()
//// async: await: in expressions, arguments and conditions
var log = []; async function f() { var a = (await 1) + (await 2); var b = [await 3, await 4]; var o = { k: await 5 }; var c = (await false) ? 'y' : 'n'; function id(x, y) { return x + y; } var d = id(await 6, await 7); log.push(a, b.join(), o.k, c, d); } f();
//@@
log.join()
//// async: await: in loops and with break and continue
var log = []; async function f() { for (var i = 0; i < 4; i++) { if (i === 1) continue; if (i === 3) break; await i; log.push('i' + i); } var k = 0; while (k < 2) { await k++; } log.push('k' + k); } f();
//@@
log.join()
//// async: await: in a for-of over an array and in try blocks inside loops
var log = []; async function f() { for (var x of [1, 2, 3]) { try { await x; if (x === 2) throw 'two'; log.push('v' + x); } catch (e) { log.push('c' + e); } finally { log.push('f' + x); } } } f();
//@@
log.join()
//// async: await: nested async calls
var log = []; async function a(n) { if (n === 0) return 0; return 1 + await a(n - 1); } a(10).then(function (v) { log.push(v); });
//@@
log.join()
//// async: this and arguments in async functions
var log = []; var o = { v: 7, async m() { await 0; return [this.v, arguments.length, arguments[1]]; } }; o.m(1, 2).then(function (r) { log.push(r.join()); }); async function sloppy() { return this === undefined; } sloppy().then(function (v) { log.push('s' + v); }); (async function () { 'use strict'; return this; })().then(function (v) { log.push('u' + v); });
//@@
log.join()
//// async: arrow: this, arguments and new.target come from outside
var log = []; function outer() { var f = async () => { await 0; return [this.x, arguments[0]]; }; return f(); } outer.call({ x: 'X' }, 'A').then(function (r) { log.push(r.join()); }); var g = async x => x + 1; g(1).then(function (v) { log.push(v); }); var h = async (a, b) => a + b; h(1, 2).then(function (v) { log.push(v); }); var i = async () => { throw 'e'; }; i().catch(function (e) { log.push(e); });
//@@
log.join()
//// async: arrow: await inside a nested non-async function is not allowed but a nested async one is
var log = []; async function f() { var inner = async function () { return await 5; }; var arrow = async () => await 6; log.push(await inner(), await arrow()); } f();
//@@
log.join()
//// async: parameters: defaults run inside the async call
var log = []; async function f(a = log.push('default')) { log.push('body'); } var p = f(); log.push('after call'); function bad(a = (function () { throw new Error('d'); })()) {} async function g(a = bad()) {} g().catch(function (e) { log.push('rejected ' + e.message); });
//@@
log.join()
//// async: parameters: destructuring errors reject
var log = []; async function f({ a }) { return a; } f(null).catch(function (e) { log.push(e.name); }); f({ a: 3 }).then(function (v) { log.push(v); }); async function g(...rest) { return rest.length; } g(1, 2, 3).then(function (v) { log.push(v); });
//@@
log.join()
//// async: methods: object literal, class, static, computed, getters near
var log = []; var k = 'dyn'; var o = { async a() { return 'a'; }, async [k]() { return 'd'; }, async: 1, get x() { return 1; } }; class C { async m() { return 'm'; } static async s() { return 's'; } async 'q r'() { return 'q'; } async [k + '2']() { return 'd2'; } async() { return 'plain'; } }; var c = new C(); Promise.all([o.a(), o.dyn(), c.m(), C.s(), c['q r'](), c.dyn2(), c.async()]).then(function (v) { log.push(v.join(), o.async); });
//@@
log.join()
//// async: methods: not constructors and have no prototype
var o = { async m() {} }; class C { async m() {} } var r = [o.m.hasOwnProperty('prototype'), C.prototype.m.hasOwnProperty('prototype'), o.m.name, C.prototype.m.name]; try { new o.m(); } catch (e) { r.push(e.name); } r.join()
//@@
1
//// async: methods: super in an async method
var log = []; class A { m() { return 'A.m'; } } class B extends A { async m() { await 0; return 'B>' + super.m(); } } new B().m().then(function (v) { log.push(v); });
//@@
log.join()
//// async: closures: variables captured across awaits
var log = []; async function f() { var fns = []; for (let i = 0; i < 3; i++) { await 0; fns.push(function () { return i; }); } log.push(fns.map(function (g) { return g(); }).join()); } f();
//@@
log.join()
//// async: generators and async side by side
var log = []; function* g() { yield 1; yield 2; } async function f() { var s = 0; for (var v of g()) { s += await v; } return s; } f().then(function (v) { log.push(v); });
//@@
log.join()
//// async: promise species: await uses the intrinsic Promise
var log = []; class P extends Promise {} async function f() { return await P.resolve(3); } var r = f(); log.push(r instanceof Promise, r instanceof P); r.then(function (v) { log.push(v); });
//@@
log.join()
//// async: await: a thenable whose then throws is rejected into the function
var log = []; async function f() { try { await { then: function () { throw new Error('t'); } }; } catch (e) { log.push(e.message); } } f();
//@@
log.join()
//// async: return await in try and finally ordering
var log = []; async function f() { try { return await Promise.resolve('r'); } finally { log.push('fin'); } } f().then(function (v) { log.push(v); });
//@@
log.join()
//// async: early errors: await as an identifier outside async
var await = 3; var r = [await]; function f() { var await = 4; return await; } r.push(f()); r.join()
//@@
1
//// async: syntax: async newline rules
var log = []; var async = function (x) { return 'call:' + x; }; var v = async
(1); log.push(v); async function f() {} var w = async
function () {}; log.push(typeof w);
//@@
log.join()
//// async: syntax: async as an ordinary name
var async = 1; var o = { async: 2, async() { return 3; } }; var r = [async, typeof o.async]; async = function (x) { return x; }; r.push(async(4)); r.join()
//@@
1
//// async: await precedence: unary and exponent
var log = []; async function f() { log.push(await 2 + 1, -await 3, typeof await 4, !await 0, await 2 ** 2 === undefined); } f().catch(function (e) { log.push(e.name); });
//@@
log.join()
//// async: memory: many concurrent async calls
var log = []; async function f(i) { await 0; return i; } var ps = []; for (var i = 0; i < 1000; i++) ps.push(f(i)); Promise.all(ps).then(function (v) { log.push(v.length, v[999]); });
//@@
log.join()
