//// header note
// The Function constructor and its async, generator and async generator relatives, compared with QuickJS.
//// function-ctor: basic: parameters, body, name, length, toString
var f = new Function('a', 'b', 'return a + b'); var g = Function('a, b', 'c', 'return a + b + c'); var h = Function(); [f(1, 2), g(1, 2, 3), f.name, f.length, g.length, h.length, String(f), String(h), typeof h(), Object.getPrototypeOf(f) === Function.prototype, f.hasOwnProperty('prototype')].join('|')
//// function-ctor: scope: global only, strict and this
var x = 'global'; function outer() { var x = 'local'; return Function('return x')(); } var r = [outer(), Function('return this')() === globalThis, Function('"use strict"; return this')() === undefined]; r.join('|')
//// function-ctor: arguments and rest and defaults
var f = Function('a', 'b = 2', '...r', 'return [a, b, r.length, arguments.length].join()'); [f(1), f(1, 5, 6, 7), f.length].join('|')
//// function-ctor: syntax errors in parameters or body
var r = []; [['a', 'a', 'return'], ['a,', 'return 1'], ['1', 'return 1'], ['a', 'return +'], ['...a, b', ''], ['a = super()', ''], ['', 'super.x'], ['', 'break'], ['', 'yield 1; await 1'], ['"use strict"; with (a) {}', '']].forEach(function (p) { try { Function.apply(null, p); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// function-ctor: duplicate parameters: allowed in sloppy, not in strict or with defaults
var r = []; [['a', 'a', 'return a'], ['a', 'a', '"use strict"; return a'], ['a', 'a = 1', 'return a']].forEach(function (p) { try { r.push(Function.apply(null, p)(1, 2)); } catch (e) { r.push(e.name); } }); r.join()
//// function-ctor: arguments are converted to strings, in order
var log = []; function s(n) { return { toString() { log.push(n); return n === 'body' ? 'return 1' : 'a'; } }; } Function(s('p1'), s('body')); log.join()
//// function-ctor: a throwing toString propagates
var r; try { Function({ toString() { throw new RangeError('x'); } }, ''); } catch (e) { r = e.name; } r
//// function-ctor: AsyncFunction: a function that returns a promise
var AF = Object.getPrototypeOf(async function () {}).constructor; var f = AF('a', 'return await a'); var log = []; f(3).then(function (v) { log.push(v); }); [typeof AF, AF.name, AF.length, Object.getPrototypeOf(AF) === Function, String(f), f[Symbol.toStringTag], Object.getPrototypeOf(f) === AF.prototype, f.hasOwnProperty('prototype')].join('|') + '|' + (log.length)
//// function-ctor: GeneratorFunction: a generator
var GF = Object.getPrototypeOf(function* () {}).constructor; var f = GF('a', 'yield a; yield a + 1'); var it = f(1); [GF.name, Object.getPrototypeOf(GF) === Function, it.next().value, it.next().value, it.next().done, String(f), Object.getPrototypeOf(f) === GF.prototype].join('|')
//// function-ctor: AsyncGeneratorFunction: an async generator
var AGF = Object.getPrototypeOf(async function* () {}).constructor; var f = new AGF('a', 'yield await a; return 2'); var log = []; var it = f(7); it.next().then(function (r) { log.push(r.value); return it.next(); }).then(function (r) { log.push(r.value + ':' + r.done); }); [AGF.name, Object.getPrototypeOf(AGF) === Function, String(f), Object.getPrototypeOf(f) === AGF.prototype].join('|')
//// function-ctor: await and yield rules in the dynamic parameters and body
var AF = Object.getPrototypeOf(async function () {}).constructor; var GF = Object.getPrototypeOf(function* () {}).constructor; var r = []; [[AF, 'a = await 1', ''], [GF, 'a = yield 1', ''], [AF, '', 'var await'], [GF, '', 'var yield'], [Function, '', 'var await; var yield'], [AF, 'await', ''], [AF, '', 'return await 1']].forEach(function (p) { try { p[0](p[1], p[2]); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// function-ctor: early errors: await reserved in async functions and parameters
var r = []; ['async function f() { var await; }', 'async function f(await) {}', 'async function f(a = await 1) {}', 'async function await() {}', '(async function await() {})', 'async () => await', 'async (await) => 1', 'async function f() { function g() { await 1; } }', 'async function f() { (a = await 1) => 1; }', 'async function* f() { var yield; }', 'async function* f(a = yield) {}', 'async function* f() { function await() {} }'].forEach(function (s) { try { Function(s); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// function-ctor: Function.prototype.constructor and the constructors' prototypes
var AF = Object.getPrototypeOf(async function () {}).constructor; var d1 = Object.getOwnPropertyDescriptor(AF, 'prototype'); var d2 = Object.getOwnPropertyDescriptor(AF.prototype, 'constructor'); [Function.prototype.constructor === Function, d1.writable, d1.configurable, d2.writable, d2.configurable, d2.value === AF].join('|')
