//// locals and params
function f(a, b, c) { var x = a + b; var y = x * c; return y - a; } f(1, 2, 3)
//// missing and extra arguments
function f(a, b) { return [a, b, typeof b]; } var r = f(1); r[0] + ':' + r[2] + ':' + f(1, 2, 3)[1]
//// local aliasing hazard: write between push and use
function f() { var a = 1; return a + (a = 5); } f()
//// local aliasing hazard in a call window
function g(x, y) { return x * 10 + y; } function f() { var a = 1; return g(a, (a = 2, a)); } f()
//// compound assignment on locals
function f() { var a = 5; a += 3; a *= 2; a -= 1; a %= 7; a **= 2; return a; } f()
//// pre and post increment
function f() { var a = 1; var b = a++; var c = ++a; var d = a--; var e = --a; return [a, b, c, d, e].length + ':' + a + b + c + d + e; } f()
//// postfix value used
function f() { var i = 0, s = 0; while (i < 5) { s = s * 10 + i++; } return s; } f()
//// for loop with continue and break
function f() { var s = 0; for (var i = 0; i < 20; i++) { if (i % 3 === 0) continue; if (i > 14) break; s += i; } return s; } f()
//// do while
function f() { var i = 0; do { i += 2; } while (i < 9); return i; } f()
//// nested loops with labels
function f() { var n = 0; outer: for (var i = 0; i < 5; i++) { for (var j = 0; j < 5; j++) { if (j === 3) continue outer; if (i === 3) break outer; n += 1; } } return n; } f()
//// logical operators keep values
function f(a, b) { return (a && b) + '|' + (a || b) + '|' + (a ?? b); } f(0, 'x') + f('', null) + f(null, 7)
//// conditional chain
function f(n) { return n < 0 ? 'neg' : n === 0 ? 'zero' : n < 10 ? 'small' : 'big'; } f(-1) + f(0) + f(5) + f(50)
//// switch
function f(x) { switch (x) { case 1: return 'a'; case 2: case 3: return 'b'; default: return 'c'; } } f(1) + f(3) + f(9)
//// switch fallthrough
function f(x) { var s = ''; switch (x) { case 1: s += 'a'; case 2: s += 'b'; break; case 3: s += 'c'; } return s; } f(1) + '/' + f(2) + '/' + f(3)
//// comparisons mixed types
function f(a, b) { return [a < b, a > b, a <= b, a >= b, a === b, a !== b, a == b, a != b].join ? 1 : (a < b) + ':' + (a > b) + ':' + (a <= b) + ':' + (a >= b) + ':' + (a === b); } f(1, '2') + f('a', 'b') + f(null, 0) + f(undefined, undefined)
//// NaN comparisons
function f() { var n = 0 / 0; return (n < 1) + ':' + (n > 1) + ':' + (n <= 1) + ':' + (n >= 1) + ':' + (n === n) + ':' + (n !== n); } f()
//// jump on NaN compare
function f() { var n = 0 / 0, c = 0; if (n < 1) c += 1; if (!(n < 1)) c += 10; if (n >= 1) c += 100; return c; } f()
//// strings in loops
function f() { var s = ''; for (var i = 0; i < 5; i++) s += i + ','; return s; } f()
//// recursion
function fact(n) { return n <= 1 ? 1 : n * fact(n - 1); } fact(10)
//// mutual recursion
function even(n) { return n === 0 ? true : odd(n - 1); } function odd(n) { return n === 0 ? false : even(n - 1); } even(10) + ':' + odd(7)
//// stack overflow
function f() { return f() + 1; } var r; try { f(); } catch (e) { r = e.name; } r
//// closures capture
function mk() { var n = 0; return function () { n = n + 1; return n; }; } var c = mk(); c(); c(); c()
//// closures in a loop
function f() { var fs = []; for (var i = 0; i < 3; i++) { fs[i] = (function (k) { return function () { return k * 2; }; })(i); } return fs[0]() + fs[1]() + fs[2](); } f()
//// let in a loop captured
function f() { var fs = []; for (let i = 0; i < 3; i++) { fs[i] = function () { return i; }; } return fs[0]() + ':' + fs[1]() + ':' + fs[2](); } f()
//// let block scope and shadowing
function f() { let x = 1; { let x = 2; x += 1; } return x; } f()
//// temporal dead zone
function f() { try { y; let y = 1; } catch (e) { return e.name; } } f()
//// const assignment
function f() { const c = 1; try { c = 2; } catch (e) { return e.name; } } f()
//// try catch value
function f() { try { throw 5; } catch (e) { return e + 1; } } f()
//// try catch across frames
function thrower(n) { if (n === 0) throw new Error('boom'); return thrower(n - 1); } function f() { try { thrower(5); } catch (e) { return e.message; } } f()
//// catch restores locals
function f() { var a = 1; try { a = 2; throw 0; } catch (e) { a += 10; } return a; } f()
//// nested try
function f() { try { try { throw 1; } catch (e) { throw e + 1; } } catch (e2) { return e2; } } f()
//// try finally return
function f() { try { return 1; } finally { var x = 2; } } f()
//// finally overrides
function f() { try { throw 1; } catch (e) { return 'c'; } finally { return 'f'; } } f()
//// finally with break
function f() { var s = ''; for (var i = 0; i < 3; i++) { try { if (i === 1) continue; s += i; } finally { s += 'f'; } } return s; } f()
//// uncaught error through frames
function a() { b(); } function b() { null.x; } a()
//// uncaught thrown value
function f() { throw 'str'; } f()
//// type error on call
function f() { var x = 1; return x(); } f()
//// call undefined method
function f() { var o = {}; return o.m(); } f()
//// reference error
function f() { return undeclaredName + 1; } f()
//// typeof undeclared
function f() { return typeof undeclaredName; } f()
//// delete
function f() { var o = {a: 1, b: 2}; delete o.a; return ('a' in o) + ':' + ('b' in o); } f()
//// in and instanceof
function C() {} function f() { var c = new C(); return (c instanceof C) + ':' + ('x' in {x: 1}) + ':' + ({} instanceof C); } f()
//// constructor with this
function P(x, y) { this.x = x; this.y = y; } function f() { var p = new P(3, 4); return p.x * 10 + p.y; } f()
//// constructor returns object
function P() { this.a = 1; return {b: 2}; } function f() { var p = new P(); return p.a + ':' + p.b; } f()
//// constructor returns primitive
function P() { this.a = 1; return 5; } function f() { return new P().a; } f()
//// prototype method and this
function A(n) { this.n = n; } A.prototype.get = function () { return this.n; }; function f() { return new A(7).get(); } f()
//// getters and setters in literals
function f() { var o = { get x() { return 3; }, set x(v) { this.y = v; } }; o.x = 9; return o.x + o.y; } f()
//// object and array literals
function f() { var a = [1, 2, 3, 4]; var o = {p: a[0], q: a[3], r: [a[1]]}; return o.p + o.q + o.r[0] + a.length; } f()
//// array holes and index writes
function f() { var a = [1, , 3]; a[5] = 6; return a.length + ':' + a[1] + ':' + a[5]; } f()
//// computed keys
function f() { var o = {}, k = 'a'; o[k + 1] = 1; o[2] = 2; o[k] = 3; return o.a1 + o[2] + o.a; } f()
//// for in
function f() { var o = {a: 1, b: 2, c: 3}, s = ''; for (var k in o) s += k + o[k]; return s; } f()
//// for in with break in nested function
function f() { var s = 0; for (var k in {x: 1, y: 2, z: 3}) { if (k === 'z') break; s += 1; } return s; } f()
//// this in methods and global this
function f() { return this === undefined; } var o = {m: function () { return this === o; }}; o.m() + ':' + (function () { 'use strict'; return this === undefined; })()
//// call and apply through natives
function g(a, b) { return this.k + a + b; } function f() { return g.call({k: 1}, 2, 3) + g.apply({k: 10}, [20, 30]); } f()
//// native calls back into script
function g() { return this.v; } function f() { return g.call({v: 4}) * 2; } f()
//// error in native callback
function g() { throw new TypeError('t'); } function f() { try { g.call(null); } catch (e) { return e instanceof TypeError; } } f()
//// arguments beyond params are dropped
function g(a) { return a; } function f() { return g(1, 2, 3, 4, 5); } f()
//// unary operators
function f() { var a = '5', b = 3; return [-a, +a, !a, ~b, typeof a, typeof b, void 0].length + ':' + (-a) + (+a) + (!a) + (~b) + typeof a; } f()
//// bit operators
function f() { var a = 5, b = 3; return (a & b) + (a | b) + (a ^ b) + (a << b) + (a >> 1) + (-a >>> 28); } f()
//// exponent and remainder
function f() { var a = -7, b = 3; return (a % b) + ':' + (b ** 3) + ':' + (a % 0) + ':' + (5.5 % 2); } f()
//// string concat numbers
function f() { var a = 1, b = '2'; return a + b + a + a; } f()
//// string compare
function f() { var a = 'abc', b = 'abd'; return (a < b) + ':' + (a > b) + ':' + (a === 'abc'); } f()
//// strict equality on objects
function f() { var a = {}, b = a, c = {}; return (a === b) + ':' + (a === c) + ':' + (a !== c); } f()
//// loose equality
function f() { return (null == undefined) + ':' + (1 == '1') + ':' + (0 == '') + ':' + (null == 0) + ':' + ({} == '[object Object]'); } f()
//// comma and void
function f() { var a = (1, 2, 3); var b = void a; return a + ':' + b; } f()
//// assignment as expression
function f() { var a, b; a = b = 4; return a + b + (a += 1) + (b -= 1); } f()
//// property compound assignment
function f() { var o = {n: 1}; o.n += 5; o.n *= 2; o['n'] -= 1; return o.n; } f()
//// property postfix
function f() { var o = {n: 1}; var a = o.n++; var b = ++o.n; return a + ':' + b + ':' + o.n; } f()
//// element postfix
function f() { var a = [5]; var x = a[0]++; return x + ':' + a[0]; } f()
//// function expression name
function f() { var g = function h(n) { return n ? h(n - 1) + 1 : 0; }; return g(5); } f()
//// hoisting
function f() { var r = g(); function g() { return v; } var v = 3; return r + ':' + v; } f()
//// shadowed param
function f(a) { var a; return a; } f(9)
//// param reassign
function f(a) { a = a + 1; a += 1; return a; } f(1)
//// deep expression stack
function f(a, b, c, d) { return a + (b * (c - (d + (a * (b + (c * d)))))); } f(1, 2, 3, 4)
//// call result discarded and used
function g(x) { return x + 1; } function f() { g(1); var a = g(2); g(g(3)); return a + g(4); } f()
//// many locals and temps
function f() { var a = 1, b = 2, c = 3, d = 4, e = 5, f = 6; return a * b + c * d + e * f + (a + b + c + d + e + f); } f()
//// global var and function mix
var G = 10; function f(n) { G = G + n; return G; } f(1) + f(2)
//// global let and const
let L = 1; const K = 2; function f() { L += K; return L; } f() + f()
//// global assignment to undeclared in sloppy mode
function f() { undeclared1 = 5; return undeclared1; } f()
//// strict assignment to undeclared
function f() { 'use strict'; undeclared2 = 5; } try { f(); } catch (e) { e.name }
//// property on primitive
function f() { var s = 'abc'; return s.length + ':' + (5).x + ':' + true.y; } f()
//// null property read
function f() { var o = null; return o.x; } f()
//// null property write
function f() { var o; o.x = 1; } f()
//// completion value of a loop
var i = 0; while (i < 3) { i++; }
//// completion value of if
var x = 1; if (x) { 'then'; } else { 'else'; }
//// completion value of try
try { 1; } finally { 2; }
//// getter on prototype chain
var p = { get v() { return this.w; } }; function f() { var o = Object.create ? 0 : 0; return p.v; } p.w = 8; f()
//// typeof function and object
function f() { return typeof f + ':' + typeof {} + ':' + typeof null + ':' + typeof undefined + ':' + typeof 1; } f()
//// long program with many statements
var a = 1; a = a + 1; a = a * 3; a = a - 1; a = a / 2; a = a % 5; a;
//// fuel exhaustion is a trap in every mode
function f() { var i = 0; while (true) { i = i + 1; } } f()
//// memory exhaustion is a trap in every mode
function f() { var s = 'xxxxxxxx'; while (true) { s = s + s; } } f()
