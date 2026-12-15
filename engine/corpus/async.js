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
