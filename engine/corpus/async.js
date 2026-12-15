//// await a value
async function f() { return (await 1) + (await 2); } f()
//// await a promise
async function f() { var x = await Promise.resolve(40); return x + 2; } f()
//// await rejection caught
async function f() { try { await Promise.reject('boom'); } catch (e) { return 'caught ' + e; } } f()
//// throw becomes rejection
async function f() { throw new TypeError('t'); } f().catch(function (e) { return e.name; })
//// returns promise adopts state
async function f() { return Promise.resolve(7); } f()
//// runs synchronously until the first await
var log = []; async function f() { log.push('a'); await null; log.push('c'); } f(); log.push('b'); function T(g) { var p = Promise.resolve(); for (var i = 0; i < 20; i++) p = p.then(function () {}); return p.then(g); } T(function () { return log.join(','); })
//// ordering of awaits and thens
var log = []; async function a() { log.push('a1'); await null; log.push('a2'); await null; log.push('a3'); } async function b() { log.push('b1'); await null; log.push('b2'); } a(); b(); Promise.resolve().then(function () { log.push('t1'); }).then(function () { log.push('t2'); }); function T(g) { var p = Promise.resolve(); for (var i = 0; i < 20; i++) p = p.then(function () {}); return p.then(g); } T(function () { return log.join(','); })
//// await a thenable
var t = { then: function (r) { r('th'); } }; async function f() { return await t; } f()
//// await a promise subclass (constructor lookup)
class P2 extends Promise {} async function f() { return await P2.resolve(3); } f()
//// await in a loop
async function f() { var s = 0; for (var i = 0; i < 100; i++) s += await i; return s; } f()
//// await in try finally
var log = []; async function f() { try { log.push('t'); await 1; return 'r'; } finally { log.push('f'); await 2; log.push('f2'); } } f().then(function (v) { log.push(v); }); function T(g) { var p = Promise.resolve(); for (var i = 0; i < 20; i++) p = p.then(function () {}); return p.then(g); } T(function () { return log.join(','); })
//// await inside call arguments and expressions
async function f() { return [await 1, await Promise.resolve(2), (await 3) * (await 4)].join(); } f()
//// async arrow
var g = async (x) => (await x) + 1; g(1)
//// async arrow single param
var g = async x => x * 2; g(21)
//// async arrow captures this
var o = { v: 5, m() { return (async () => (await 0) + this.v)(); } }; o.m()
//// async method in an object
var o = { async m(x) { return (await x) + 1; } }; o.m(1)
//// async method in a class
class C { async m(x) { return (await x) + this.k; } constructor() { this.k = 10; } static async s() { return await 'st'; } } new C().m(1).then(function (v) { return C.s().then(function (s) { return v + s; }); })
//// async function expression
var f = async function g() { return typeof g; }; f()
//// async function declaration is hoisted
r(); async function r() { return 'hoisted'; }
//// not a constructor
async function f() {} var r; try { new f(); } catch (e) { r = e.name; } r
//// no prototype
async function f() {} [f.hasOwnProperty('prototype'), Object.prototype.toString.call(f), f.length, f.name].join()
//// proto chain
async function f() {} var AF = Object.getPrototypeOf(f); [AF === Function.prototype, Object.getPrototypeOf(AF) === Function.prototype, AF[Symbol.toStringTag]].join()
//// parameter error rejects
async function f(a = (function () { throw 'pe'; })()) {} f().catch(function (e) { return e; })
//// parameter destructuring error rejects
async function f({ a }) {} f(null).catch(function (e) { return e.name; })
//// default param uses earlier param
async function f(a, b = a + 1) { return b; } f(4)
//// arguments object
async function f() { await 0; return arguments.length + ':' + arguments[1]; } f(1, 2, 3)
//// rest params
async function f(...r) { await 0; return r.join(); } f(1, 2, 3)
//// recursion
async function fact(n) { return n <= 1 ? 1 : n * await fact(n - 1); } fact(10)
//// await in a conditional and logical operators
async function f(x) { return x ? await 'y' : await 'n'; } Promise.all([f(1), f(0)])
//// sequential awaits keep order
var log = []; async function w(n, v) { await null; log.push(n); return v; } async function main() { var a = await w('a', 1); var b = await w('b', 2); return a + b + log.join(''); } main()
//// parallel
async function w(v) { await null; return v; } Promise.all([w(1), w(2), w(3)])
//// await as identifier outside async
var await = 5; await + 1
//// await in a nested non-async function is an identifier
async function f() { function g() { var await = 2; return await; } return g(); } f()
//// await in a generator-free arrow inside async is a syntax error
var r; try { eval('async function f() { return () => await 1; }'); } catch (e) { r = e.name; } r
//// await in parameters is a syntax error
var r; try { eval('async function f(a = await 1) {}'); } catch (e) { r = e.name; } r
//// await as a binding in async is a syntax error
var r; try { eval('async function f() { var await; }'); } catch (e) { r = e.name; } r
//// async newline: async\nfunction is not an async function
var async = 1; var r = async
function g() {} r
//// an async arrow cannot have a line break before the arrow
var r; try { eval('var f = async (x)\n=> 1;'); } catch (e) { r = e.name; } r
//// async as an identifier and property name
var o = { async: 1, get async2() { return 2; } }; var async = 3; o.async + o.async2 + async
//// async call to a function named async
function async(x) { return x + 1; } async(1)
//// class async static
class A { static async f() { return 1; } } A.f()
//// for loops with await
async function f() { var r = []; for (let i = 0; i < 3; i++) { r.push(await i); } for (var k in { a: 1, b: 2 }) { r.push(await k); } for (var v of [7, 8]) { r.push(await v); } return r.join(); } f()
//// await in switch and while
async function f() { var i = 0, s = ''; while (i < 3) { switch (i) { case 1: s += await 'one'; break; default: s += await i; } i++; } return s; } f()
//// await a rejected promise with finally cleanup
var log = []; async function f() { try { await Promise.reject(1); } finally { log.push('cleanup'); } } f().catch(function (e) { log.push('e' + e); }); function T(g) { var p = Promise.resolve(); for (var i = 0; i < 20; i++) p = p.then(function () {}); return p.then(g); } T(function () { return log.join(','); })
//// async function result is a native promise
async function f() {} var r = f(); [r instanceof Promise, r.constructor === Promise, Object.getPrototypeOf(r) === Promise.prototype].join()
//// await non-promise object with then property that is not callable
async function f() { return await { then: 1 }; } f().then(function (v) { return typeof v + typeof v.then; })
//// async toString
async function f(a) { await a; } String(f)
//// many awaits
async function f() { var s = 0; for (var i = 0; i < 3000; i++) s += await 1; return s; } f()
//// deep async recursion
async function d(n) { return n ? 1 + await d(n - 1) : 0; } d(50)
//// stack of pending awaits
var rs = []; async function f(i) { await new Promise(function (r) { rs.push(r); }); return i; } var ps = []; for (var i = 0; i < 50; i++) ps.push(f(i)); rs.forEach(function (r) { r(); }); Promise.all(ps).then(function (v) { return v.length + ':' + v[49]; })
//// uncaught throw in async surfaces as rejection of the program
async function f() { throw new RangeError('x'); } f()
//// await undefined and null
async function f() { return [await undefined, await null].join('|'); } f()
//// eval-free await result
async function f() { var o = { a: await 1, [await 'k']: await 2 }; return JSON.stringify(o); } f()
//// await in template and spread
async function f() { var a = [1, 2]; return `${await 'x'}-${[...a, await 3].join('')}`; } f()
//// this and arguments in async methods and arrows
var o = { v: 3, async m(a, b) { await 0; return [this.v, arguments.length, a + b]; }, n() { return (async () => { await 0; return [this.v, arguments.length]; })(); } };
Promise.all([o.m(1, 2), o.n(7, 8, 9)]).then(function (r) { return JSON.stringify(r); })
//// await inside finally and return override
async function f() { try { return 'a'; } finally { await 0; } } async function g() { try { throw 1; } finally { return await 'b'; } } Promise.all([f(), g()]).then(function (r) { return r.join(); })
//// await in loop with break, continue and labels
async function f() { var s = ''; outer: for (var i = 0; i < 4; i++) { for (var j = 0; j < 4; j++) { if (j == 2) continue outer; if (i == 3) break outer; s += i + '' + j + ','; await 0; } } return s; } f()
//// for-of over array with await in body and destructuring
async function f() { var out = []; for (var [k, v] of [[1, 'a'], [2, 'b']]) { out.push(await v + k); } return out.join(); } f()
//// async class methods static and super
class A { async m() { return 'A'; } static async s() { return 'sA'; } } class B extends A { async m() { return 'B' + await super.m(); } } Promise.all([new B().m(), B.s()]).then(function (r) { return r.join(); })
//// new on async function and async arrow
var r = []; async function f() {} try { new f(); } catch (e) { r.push(e.name); } var a = async () => 1; try { new a(); } catch (e) { r.push(e.name); } r.push(typeof f.prototype, typeof a.prototype, Object.getPrototypeOf(f) === Object.getPrototypeOf(a)); r.join()
//// async toString, name, length and toStringTag
async function foo(a, b = 1, ...c) { await a; } [foo.toString(), foo.name, foo.length, Object.prototype.toString.call(foo), Object.getPrototypeOf(foo)[Symbol.toStringTag]].join('|')
//// default parameter errors reject instead of throwing
async function f(a = (function () { throw new Error('d'); })()) {} var r = f(); r.then(function () { return 'no'; }, function (e) { return 'rejected ' + e.message; })
//// await thenable with getter then called once
var n = 0; var t = { get then() { n++; return function (res) { res('ok' + n); }; } }; (async function () { return await t; })()
//// await of a throwing then getter is caught in the body
var t = { get then() { throw new RangeError('x'); } }; (async function () { try { await t; } catch (e) { return e.name; } })()
//// return of a promise adds ticks versus a plain value
var log = []; async function a() { return Promise.resolve(1); } async function b() { return 2; } a().then(function () { log.push('a'); }); b().then(function () { log.push('b'); }); Promise.resolve().then(function () { log.push(1); }).then(function () { log.push(2); }).then(function () { log.push(3); }).then(function () { log.push(4); log.push('end'); }); new Promise(function (r) { setTimeoutLike(r); function setTimeoutLike(f) { var k = 0; (function s() { Promise.resolve().then(function () { if (++k < 8) s(); else f(); }); })(); } }).then(function () { return log.join(); })
//// interleaved ordering of three async functions
var log = []; async function f(n) { log.push('s' + n); await 0; log.push('m' + n); await 0; log.push('e' + n); } f(1); f(2); f(3); log.push('sync'); Promise.resolve().then(function () {}).then(function () {}).then(function () {}).then(function () { return log.join(); })
//// await in conditional, template, call args, spread and object literal
async function f() { var o = { a: await 1, ['k' + await 2]: await 3 }; return `${await 4}-${(await 0) ? 'y' : 'n'}-${[...(await [5, 6])].join('')}-${Math.max(await 7, await 8)}-${JSON.stringify(o)}`; } f()
//// await with destructuring parameters and defaults referring to earlier ones
async function f({ a, b = a + 1 }, [c, d = b + 1] = [a]) { await 0; return [a, b, c, d].join(); } Promise.all([f({ a: 1 }), f({ a: 1, b: 5 }, [9])]).then(function (r) { return r.join('|'); })
//// recursion depth in async
async function r(n) { if (n === 0) return 0; return 1 + await r(n - 1); } r(60)
//// recursion deeper than the cap gives an error not a crash
async function r(n) { if (n === 0) return 0; return 1 + await r(n - 1); } r(5000).then(function (v) { return 'ok ' + v; }, function (e) { return 'err'; })
//// many suspended async calls then resolve
var ps = []; for (var i = 0; i < 2000; i++) ps.push((async function (k) { await 0; await 0; return k; })(i)); Promise.all(ps).then(function (a) { return a.reduce(function (x, y) { return x + y; }, 0); })
//// generator inside async and async inside generator
function* g() { yield 1; yield 2; } async function f() { var s = 0; for (var x of g()) s += await x; return s; } f()
//// async arrow in a class field-like closure keeps this
class C { constructor() { this.x = 5; this.f = async () => { await 0; return this.x; }; } } new C().f()
//// await as an identifier in sloppy non-async code
var await = 4; function f() { return await + 1; } f()
//// rejected promise passes through await to catch with finally order
var log = []; async function f() { try { await Promise.reject(new Error('r')); } catch (e) { log.push('c' + e.message); } finally { log.push('f'); } return log.join(); } f()
//// await in a closure inside a loop captures per-iteration binding
async function f() { var fs = []; for (let i = 0; i < 3; i++) { await 0; fs.push(function () { return i; }); } return fs.map(function (g) { return g(); }).join(); } f()
//// async function expressions named and recursive
var f = async function fact(n) { return n <= 1 ? 1 : n * await fact(n - 1); }; f(10)
//// string and array held across a gc-heavy suspension
async function f() { var s = 'x'.repeat(1000); var a = [1, 2, 3]; var i = 0; while (i < 3000) { var junk = { k: [i, i + 1], s: 'j' + i }; await 0; i++; } return s.length + a.length; } f()
