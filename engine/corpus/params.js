//// a default is used for undefined
function f(a, b = 5) { return a + b; } f(1)
//// an explicit argument wins
function f(a, b = 5) { return a + b; } f(1, 2)
//// null does not trigger the default
function f(a = 5) { return a; } String(f(null))
//// undefined passed explicitly triggers it
function f(a = 5) { return a; } f(undefined)
//// falsy values do not trigger it
function f(a = 5) { return a; } [f(0), f(''), f(false), String(f(NaN))].join()
//// a default reads an earlier parameter
function f(a, b = a * 2) { return b; } f(4)
//// a chain of defaults
function f(a = 1, b = a + 1, c = b + 1) { return [a, b, c].join(); } f()
//// a default reads an outer variable
var k = 10; function f(a = k) { return a; } f()
//// a default is evaluated on every call
var n = 0; function f(a = ++n) { return a; } [f(), f(), f(7), f()].join()
//// a default is not evaluated when the argument is given
var n = 0; function f(a = ++n) { return a; } f(9); n
//// evaluation order of defaults
var log = []; function t(x) { log.push(x); return x; } function f(a = t(1), b = t(2), c = t(3)) { return log.join(); } f(undefined, 9)
//// a default calls a function
function d() { return 'dflt'; } function f(a = d()) { return a; } f()
//// a default is an object literal
function f(o = { x: 1 }) { return o.x; } f()
//// a default is an array literal
function f(a = [1, 2, 3]) { return a.length; } f()
//// a fresh default object each call
function f(o = {}) { return o; } f() !== f()
//// a default uses this
var o = { v: 3, m: function (a = this.v) { return a; } }; o.m()
//// a default in a call with call
function f(a = this.k) { return a; } f.call({ k: 8 })
//// function length stops at the first default
[function (a, b = 1, c) {}.length, function (a = 1) {}.length, function (a, b) {}.length].join()
//// length with only defaults
(function (a = 1, b = 2) {}).length
//// a default arrow function is named after the parameter
function f(cb = () => 1) { return cb.name; } f()
//// a default function expression is named after the parameter
function f(cb = function () {}) { return cb.name; } f()
//// a default closure over an earlier parameter that is also captured by the body
function f(a, g = () => a) { return [g(), (() => a)()].join(); } f(4)
//// a captured parameter with a default
function f(a = 3) { return () => a; } f()()
//// a captured parameter with a default, argument given
function f(a = 3) { return () => a; } f(8)()
//// a captured parameter whose default reads an earlier one
function f(a, b = a + 1) { return () => [a, b].join(); } f(1)()
//// defaults and a local variable
function f(a = 1) { var b = a + 1; return b; } f()
//// defaults and a function declaration in the body
function f(a = 1) { function g() { return a; } return g(); } f()
//// a body var with the parameter's name
function f(a = 1) { var a; return a; } f()
//// a body assignment to a parameter
function f(a = 1) { a = 5; return a; } f()
//// defaults on a method
var o = { m(a = 2) { return a * 2; } }; o.m()
//// a default on a setter
var v; var o = { set s(x = 4) { v = x; } }; o.s = undefined; v
//// a default on a constructor
function P(x = 7) { this.x = x; } new P().x
//// defaults on an arrow
var f = (a, b = 2) => a + b; f(1)
//// an arrow with a single default
var f = (a = 4) => a; f()
//// an arrow default reading this
function mk() { return (a = this.v) => a; } mk.call({ v: 6 })()
//// an arrow default that is another arrow
var f = (g = () => 3) => g(); f()
//// an arrow length with a default
((a, b = 1) => 1).length
//// a default that throws
function f(a = (function () { throw new Error('d'); })()) { return a; } try { f() } catch (e) { e.message }
//// a default is not evaluated until needed, so a throwing default is skipped
function f(a = (function () { throw new Error('d'); })()) { return 'ok'; } f(1)
//// the default sees an updated outer variable
var k = 1; function f(a = k) { return a; } k = 2; f()
//// rest collects the extra arguments
function f(a, ...r) { return r.join(); } f(1, 2, 3, 4)
//// rest is empty when there are none
function f(a, ...r) { return r.length; } f(1)
//// rest alone
function f(...r) { return r.length; } [f(), f(1), f(1, 2, 3)].join()
//// rest is a real array
function f(...r) { return Array.isArray(r); } f(1)
//// rest has the Array prototype
function f(...r) { return Object.getPrototypeOf(r) === Array.prototype; } f()
//// rest elements keep their values and order
function f(...r) { return r.map(function (x) { return typeof x; }).join(); } f(1, 'a', null, undefined, {}, true)
//// rest is a fresh array each call
function f(...r) { return r; } f(1) !== f(1)
//// rest after defaults
function f(a = 1, ...r) { return a + ':' + r.join(); } [f(), f(2, 3, 4)].join()
//// function length excludes rest
[function (...r) {}.length, function (a, ...r) {}.length, function (a, b, ...r) {}.length].join()
//// rest in an arrow
var f = (a, ...r) => r.length; f(1, 2, 3)
//// rest alone in an arrow
var f = (...r) => r.join('-'); f(1, 2, 3)
//// arrow length with rest
((a, ...r) => 1).length
//// rest captured by a closure
function f(...r) { return () => r.length; } f(1, 2, 3)()
//// rest captured and modified
function f(...r) { r.push(9); return () => r.join(); } f(1)()
//// rest on a method
var o = { m(...r) { return r.length; } }; o.m(1, 2)
//// rest through call and apply
function f(a, ...r) { return r.join(); } [f.call(null, 1, 2, 3), f.apply(null, [1, 2, 3])].join('|')
//// rest through bind
function f(a, ...r) { return a + ':' + r.join(); } f.bind(null, 'x')(1, 2)
//// rest with new
function P(...r) { this.n = r.length; } new P(1, 2, 3).n
//// rest with many arguments
function f(...r) { return r.length; } f(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20)
//// rest forwarding to an array method
function f(...r) { return r.slice(1).concat([0]).join(); } f(1, 2, 3)
//// rest recursion
function sum(first, ...rest) { return rest.length ? first + sum.apply(null, rest) : first; } sum(1, 2, 3, 4)
//// rest name shadows an outer variable
var r = 'outer'; function f(...r) { return r.length; } [f(1, 2), r].join()
//// rest and a body var
function f(...r) { var n = r.length; return n; } f(1, 2)
//// rest and a body function declaration
function f(...r) { function g() { return r.length; } return g(); } f(1, 2, 3)
//// rest and defaults together in an arrow
var f = (a = 1, ...r) => a + r.length; f(undefined, 1, 2)
//// a default that reads a later parameter is not built yet
function f(a = b, b) { return a; } f()
//// a default that reads itself is not built yet
function f(a = a) { return a; } f()
//// duplicate parameters with a default are a SyntaxError
function f(a, a, b = 1) {}
//// duplicate parameters with a rest are a SyntaxError
function f(a, ...a) {}
//// a rest parameter must be last
function f(...a, b) {}
//// a rest parameter cannot have an initializer
function f(...a = []) {}
//// a rest parameter cannot be followed by a comma
function f(...a,) {}
//// use strict with a default is a SyntaxError
function f(a = 1) { 'use strict'; }
//// use strict with a rest is a SyntaxError
function f(...a) { 'use strict'; }
//// use strict with simple parameters is fine
function f(a) { 'use strict'; return this === undefined; } f()
//// a strict outer function with defaults is fine
'use strict'; function f(a = 1) { return a; } f()
//// eval as a parameter with a default in strict code
'use strict'; function f(eval = 1) {}
//// duplicate parameters in sloppy simple lists are fine
function f(a, a) { return a; } f(1, 2)
//// an arrow with a duplicate rest is a SyntaxError
var f = (a, ...a) => 1
//// a getter with a parameter is a SyntaxError
var o = { get g(a = 1) {} }
