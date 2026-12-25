//// header note
// The scope of a parameter list with default values: what its closures see, and its dead zone.
//// params scope: a closure in a default does not see the body's var
var x = 'out'; function f(g = () => x) { var x = 'in'; return [g(), x].join(); } f()
//// params scope: a default does not see the body's declarations
var x = 'out'; function f(a = x) { var x = 'in'; return a; } function h(a = typeof k) { function k() {} return a; } function i(a = typeof l) { let l = 1; return a; } [f(), h(), i()].join()
//// params scope: typeof in a closure, and a body let
function f(g = () => typeof x) { let x = 1; x++; return [g(), x].join(); } f()
//// params scope: a body var with a parameter's name starts with its value and is separate
function f(a, g = () => a, s = v => { a = v; }) { var a; var r = [a]; a = 2; r.push(a, g()); s(3); r.push(a, g()); return r.join(); } f(1)
//// params scope: a body function with a parameter's name
function f(a, g = () => a) { function a() {} return [typeof a, typeof g()].join(); } f(1)
//// params scope: a body var in a block and in a for
function f(a, g = () => a) { for (var a of [7, 8]); { var b = a; } return [a, b, g()].join(); } f(1)
//// params dead zone: reading itself and a later parameter
var r = []; for (var f of [function (a = a) {}, function (a = b, b) {}, function (a = () => b, b = 2) { r.push(a()); }, function (a = typeof a) {}, function (a, b = a, c = b) { r.push(c); }]) { try { f(undefined); r.push('ok'); } catch (e) { r.push(e.name); } } r.join()
//// params dead zone: an argument given does not evaluate the default
function f(a = b, b = 2) { return [a, b].join(); } var r = [f(1), f(1, 3)]; try { f(); } catch (e) { r.push(e.name); } r.join('|')
//// params dead zone: writing a later parameter
var r; function f(a = (b = 1), b) { return b; } try { f(); } catch (e) { r = e.name; } [r, f(0, 5)].join()
//// params dead zone: in patterns
var r = []; for (var f of [function ({ a = b, b }) {}, function ({ a, b = a }) { r.push(b); }, function ([a = c], c) {}, function (k, { [k]: v }) { r.push(v); }, function ([a, b = () => a], { a: c = b() } = {}) { r.push(c); }]) { try { f({ length: 1, [Symbol.iterator]: Array.prototype[Symbol.iterator], 0: undefined, a: 1 }, { undefined: 'u' }); r.push('ok'); } catch (e) { r.push(e.name); } } r.join()
//// params dead zone: a rest parameter
function f(a = () => r, ...r) { return a().join('-'); } [f(undefined, 1, 2)].join()
//// params dead zone: with a body var of the same name
function f(a = () => b, b = 1) { var b; b = 10; return [a(), b].join(); } f()
//// params dead zone: in arrows, methods, generators and constructors
var a1 = (a = () => b, b = 3) => a(); var o = { m(a = () => b, b = 4) { return a(); } }; function* g(a = () => b, b = 5) { yield a(); } class C { constructor(a = () => b, b = 6) { this.v = a(); } } [a1(), o.m(), g().next().value, new C().v].join()
//// params dead zone: in a derived constructor
class A {} class B extends A { constructor(f = () => (super(), g), g = 7) { var x = f(); this.x = x; } } [new B().x, new B() instanceof A].join()
//// params dead zone: an async function rejects
var log = []; async function f(a = b, b) { } f().catch(e => log.push(e.name));
//@@
log.join()
//// params scope: arguments in a default, and a body var or let of that name
function f(a, b = arguments) { var arguments; return [b.length, arguments === b, a].join(); } function g(a, b = () => arguments.length) { let arguments = 'x'; return [b(), arguments].join(); } function h(a, b = () => arguments.length) { var arguments = 'y'; return [b(), arguments].join(); } [f(1), g(1, undefined, 3), h(1)].join('|')
//// params scope: a function expression's own name in a default
(function f(a = typeof f, b = () => f) { return [a, b() === f].join(); })() + (function f(b = () => typeof f) { var f = 1; return [b(), f].join(); })()
//// params scope: recursion and loops keep separate scopes
var fs = []; function f(n, g = () => n) { var n = n * 2; fs.push(g, () => n); if (n < 10) f(n + 1); } f(1); fs.map(g => g()).join()
//// params scope: return through finally, and a throw
function f(a, g = () => a) { var a = 2; try { return g() + a; } finally { a = 9; } } function h(a, g = () => a) { var a = 3; try { throw g(); } catch (e) { return [e, a].join(); } } [f(1), h(1)].join()
//// params scope: a body var starts undefined after an array pattern in the parameters
(function ([x = 1] = [], g = () => c) { var c = 1, d; if (d === undefined) d = 5; return d; })()
//// params scope: several body vars after a pattern and a typeof of one of them
(function (q = typeof c, [z] = [5]) { var c, d, e, f; return [c, d, e, f, q, z].map(String).join(); })()
//// params scope: a body var after an object pattern
var r; try { r = (function ({ a = typeof c }) { var c; return c; })({ x: 7 }).x; } catch (e) { r = e.name; } [r, (function ({ a } = {}, cb = () => n) { var n = 0, t; return typeof t; })()].join()
//// params scope: a body var after an object rest and a computed key
(function ({ a, ['b' + a]: b, ...rest }, g = () => n) { var n, t, u; return [typeof n, typeof t, typeof u, b, rest.c].join(); })({ a: 1, b1: 2, c: 3 })
//// params scope: a block function's variable before its block
(function ([a] = [1], g = () => h) { var r = typeof h; { function h() {} } return r + ' ' + typeof h; })()
//// params scope: body vars after patterns in generators, arrows and methods
[...(function* ([a] = [1], g = () => n) { var n, t, u; yield typeof n; yield typeof t; yield typeof u; })(), (([a] = [1], { b } = {}, g = () => n) => { var n, t, u, v; return [n, t, u, v].map(String).join(); })(), { m([a, b] = 'xy', g = () => n) { var n, t, u, v; return [n, t, u, v].map(String).join(); } }.m()].join('|')
//// params scope: body vars after a class in a default
(function (k = class { static x = 1; #p = 2; [typeof c] = 3 }, [z] = [1]) { var c, d, e, f, g, h; return [c, d, e, f, g, h].map(String).join(); })()
//// params scope: a body var without a value keeps what a loop gave it
(function ([x] = [1], g = () => n) { for (var i = 0; i < 2; i++) { var n, m; if (i) return [n, m].join(); n = m = 4; } })()
