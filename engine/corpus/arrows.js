//// expression body
var f = x => x + 1; f(2)
//// parenthesized params
var f = (a, b) => a * b; f(6, 7)
//// no params
var f = () => 42; f()
//// block body
var f = (a) => { var t = a * 2; return t + 1; }; f(5)
//// block body without return
var f = () => { 1 + 1; }; f()
//// returns an object literal
var f = () => ({ a: 1, b: 2 }); var o = f(); o.a + o.b
//// trailing comma in parameters
var f = (a, b,) => a + b; f(1, 2)
//// immediately invoked
(() => 7)()
//// immediately invoked with an argument
((x) => x * x)(9)
//// closure over a local
function mk(n) { return (x) => x + n; } mk(10)(5)
//// closure over a counter
function counter() { var n = 0; return () => { n = n + 1; return n; }; } var c = counter(); c(); c(); c()
//// arrow returns an arrow
var add = a => b => a + b; add(3)(4)
//// this inside a method
var o = { v: 5, m: function () { return (() => this.v)(); } }; o.m()
//// this of a method call through call
function f() { return (() => this.k)(); } f.call({ k: 9 })
//// arrow ignores call and apply this
var o = { v: 1 }; function f() { return () => this.v; } var g = f.call(o); [g.call({ v: 2 }), g.apply({ v: 3 }), g()]
//// bind does not change an arrow this
var o = { v: 1 }; function f() { return () => this.v; } var g = f.call(o); g.bind({ v: 4 })()
//// nested arrows share this
function f() { return () => () => this.q; } f.call({ q: 8 })()()
//// this in a plain function inside an arrow is its own
function f() { return () => function () { return this === undefined ? 'u' : typeof this; }; } f()()()
//// arrow at the top level sees the global this
var g = () => this === globalThis; g()
//// top-level arrow this is the global object
var g = () => typeof this; g()
//// arrow in a method of an object literal
var o = { n: 3, get: function () { return [1, 2].map(x => x * this.n); } }; o.get().join()
//// arrow passed to Array methods
[1, 2, 3].map(x => x * 2).filter(x => x > 2).reduce((a, b) => a + b, 0)
//// arrow with sort
[3, 1, 2].sort((a, b) => a - b).join()
//// function name from the variable
var inc = x => x + 1; inc.name
//// function name from a property
var o = { f: () => 1 }; o.f.name
//// anonymous arrow name
(() => 1).name
//// length counts parameters
((a, b, c) => 1).length
//// arrows have no prototype
var f = () => 1; [f.hasOwnProperty('prototype'), typeof f.prototype]
//// new on an arrow is a TypeError
var f = () => 1; try { new f() } catch (e) { e.name }
//// typeof an arrow
typeof (x => x)
//// instanceof Function
(x => x) instanceof Function
//// toString is the source
var f = (a, b) => a + b; f.toString()
//// toString of an expression-bodied arrow with no spaces
var f = x=>x*2; f.toString()
//// arrow as an argument default position later; used as a callback
function run(cb) { return cb(2, 3); } run((a, b) => a * 10 + b)
//// arrow in a conditional
var f = true ? x => x + 1 : x => x - 1; f(1)
//// arrow in a conditional else branch
var f = false ? x => x + 1 : x => x - 1; f(1)
//// arrow in a logical expression
var f = null || (x => x * 3); f(2)
//// arrow in an array literal
[x => 1, y => 2].map(f => f()).join()
//// arrow in an object literal value
var o = { a: x => x, b: (x, y) => x + y }; o.a(1) + o.b(2, 3)
//// arrow body with a nested function declaration
var f = () => { function g() { return 6; } return g(); }; f()
//// arrow body with let and const
var f = () => { let a = 1; const b = 2; return a + b; }; f()
//// arrow with a loop
var f = (n) => { var s = 0; for (var i = 0; i < n; i++) s += i; return s; }; f(5)
//// arrow with try and catch
var f = () => { try { throw 1; } catch (e) { return e + 1; } }; f()
//// arrow in a loop captures the loop variable
var fs = []; for (let i = 0; i < 3; i++) fs.push(() => i); fs.map(f => f()).join()
//// arrow recursion through a variable
var fact = n => n <= 1 ? 1 : n * fact(n - 1); fact(6)
//// an arrow can shadow the outer name with a parameter
var x = 1; var f = x => x + 1; f(10) + x
//// arguments is the outer function's, so this is left to a later stage
function f() { return (() => 1)(); } f()
//// strict arrow body
var f = () => { 'use strict'; return this; }; typeof f()
//// duplicate parameters are an error
(a, a) => 1
//// newline before the arrow is an error
var f = (a)
=> 1
//// a member expression is not an arrow parameter
a.b => 1
//// a number is not an arrow parameter
1 => 1
//// a missing arrow body
var f = x =>
//// a reserved word is not a parameter
var f = (if) => 1
//// eval as a strict-mode parameter
"use strict"; var f = (eval) => 1
//// yield and await as parameter names in sloppy code
var f = (yield) => yield; f(5)
//// an arrow as the operand of a binary operator is an error
1 + x => x
//// body followed by an operator
var f = x => {} + 1
//// comma after an arrow
var f = x => x, g = 3; [typeof f, g].join()
//// arrow in a template-free string concat
var f = x => 'a' + x; f('b') + f('c')
//// arrow returning undefined
var f = () => void 0; f()
//// arrow with in operator in an expression body
var f = () => 'a' in { a: 1 }; f()
//// calling an arrow stored on an object keeps its own this
var o = { v: 1, f: () => typeof this }; o.f()
//// arrows and getters
var o = { get x() { return (() => this.y)(); }, y: 4 }; o.x
//// call stack: mutual recursion between arrows
var even = n => n === 0 ? true : odd(n - 1); var odd = n => n === 0 ? false : even(n - 1); even(10)
