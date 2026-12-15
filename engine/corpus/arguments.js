//// header note
// The arguments object: mapped (sloppy, simple parameters) and unmapped (strict, or a default, rest or
// pattern parameter), what it holds, its exotic behaviour, and how arrows and nested functions see it.
// Every case is compared with QuickJS.
//// arguments: basics
function f(a, b) { return [arguments.length, arguments[0], arguments[1], arguments[2], typeof arguments, Object.prototype.toString.call(arguments)]; } [f(), f(1), f(1, 2, 3)]
//// arguments: not an array
function f() { return [Array.isArray(arguments), arguments instanceof Array, Object.getPrototypeOf(arguments) === Object.prototype, typeof arguments.push, typeof arguments.forEach]; } f(1)
//// arguments: own properties and their attributes
function f(a) { var d = Object.getOwnPropertyDescriptor(arguments, 'length'); var i = Object.getOwnPropertyDescriptor(arguments, '0'); var c = Object.getOwnPropertyDescriptor(arguments, 'callee'); return [Object.getOwnPropertyNames(arguments).join(), d.writable, d.enumerable, d.configurable, i.writable, i.enumerable, i.configurable, c.writable, c.enumerable, c.configurable, c.value === f, Object.getOwnPropertySymbols(arguments).length]; } f(5, 6)
//// arguments: @@iterator is Array.prototype.values
function f() { return [arguments[Symbol.iterator] === Array.prototype.values, Array.from(arguments).join(), [...arguments].length, Object.getOwnPropertyDescriptor(arguments, Symbol.iterator).enumerable]; } f(1, 2, 3)
//// arguments: Object.keys, for-in and JSON see the indices only
function f() { var out = []; for (var k in arguments) out.push(k); return [Object.keys(arguments).join(), out.join(), JSON.stringify(arguments)]; } f('a', 'b')
//// arguments: length is writable
function f() { arguments.length = 1; return [arguments.length, Array.prototype.slice.call(arguments).join(), arguments[1]]; } f(1, 2, 3)
//// arguments: extra properties and deleting
function f() { arguments.extra = 'e'; delete arguments[1]; return [arguments.extra, arguments.length, 1 in arguments, Object.keys(arguments).join()]; } f(1, 2, 3)
//// arguments: array methods on it
function f() { return [Array.prototype.map.call(arguments, function (x) { return x * 2; }).join(), Array.prototype.join.call(arguments, '-'), Array.prototype.indexOf.call(arguments, 3), Array.prototype.reduce.call(arguments, function (a, b) { return a + b; })]; } f(1, 2, 3)
//// arguments: apply and spread forward them
function sum() { var t = 0; for (var i = 0; i < arguments.length; i++) t += arguments[i]; return t; } function f() { return [sum.apply(null, arguments), sum(...arguments), Math.max.apply(null, arguments)]; } f(1, 2, 3, 4)
//// arguments: many arguments
function f() { return [arguments.length, arguments[299], arguments[300]]; } f.apply(null, Array.apply(null, Array(300)).map(function (_, i) { return i; }))
//// arguments: a function with no use of arguments is unaffected
function f(a, b) { return a + b; } [f(1, 2), f(1), f.length]
//// arguments: the same function called with different counts
function f(a, b, c) { return arguments.length + ':' + [a, b, c].join(); } [f(), f(1), f(1, 2), f(1, 2, 3), f(1, 2, 3, 4)]
//// mapped: writing a parameter changes the argument
function f(a) { a = 5; return [arguments[0], arguments.length]; } [f(1), f()]
//// mapped: writing the argument changes the parameter
function f(a, b) { arguments[0] = 'x'; arguments[1] = 'y'; return [a, b]; } [f(1, 2), f(1)]
//// mapped: only the passed arguments are mapped
function f(a, b) { b = 'late'; arguments[1] = 'arg'; return [arguments.length, arguments[1], b]; } [f(1), f(1, 2)]
//// mapped: an argument without a parameter
function f(a) { arguments[1] = 'x'; return [arguments.length, arguments[1], a]; } f(1, 2)
//// mapped: delete breaks the link
function f(a) { delete arguments[0]; a = 'param'; arguments[0] = 'arg'; return [a, arguments[0]]; } f(1)
//// mapped: defineProperty with a value keeps the link
function f(a) { Object.defineProperty(arguments, '0', {value: 'v'}); var r = [a]; a = 'w'; r.push(arguments[0]); return r; } f(1)
//// mapped: defineProperty writable false freezes the value and breaks the link
function f(a) { Object.defineProperty(arguments, '0', {writable: false}); var r = [a, arguments[0]]; a = 'w'; r.push(arguments[0], a); return r; } f(1)
//// mapped: writable false with a value
function f(a) { Object.defineProperty(arguments, '0', {value: 'v', writable: false}); a = 'w'; return [a, arguments[0]]; } f(1)
//// mapped: an accessor breaks the link
function f(a) { Object.defineProperty(arguments, '0', {get: function () { return 'g'; }, configurable: true}); a = 'w'; return [arguments[0], a]; } f(1)
//// mapped: a non-configurable property stays mapped while writable
function f(a) { Object.defineProperty(arguments, '0', {configurable: false}); a = 'w'; var r = [arguments[0]]; arguments[0] = 'z'; r.push(a); return r; } f(1)
//// mapped: assigning to a read-only unmapped index is ignored
function f(a) { Object.defineProperty(arguments, '0', {writable: false}); arguments[0] = 'no'; a = 'p'; return [arguments[0], a]; } f(1)
//// mapped: duplicate parameter names, the last one wins
function f(a, a) { arguments[0] = 'first'; arguments[1] = 'second'; return [a, arguments[0], arguments[1]]; } f(1, 2)
//// mapped: duplicate names with one argument
function f(a, a) { return [a, arguments.length]; } f(1)
//// mapped: freezing breaks every link
function f(a) { Object.freeze(arguments); a = 'w'; return [arguments[0], Object.isFrozen(arguments)]; } f(1)
//// mapped: a closure over a parameter shares the variable
function f(a) { var get = function () { return a; }; arguments[0] = 'viaArgs'; return [get(), (a = 'viaParam', arguments[0])]; } f(1)
//// mapped: an arrow reads the enclosing arguments
function f(a) { var g = () => arguments[0]; a = 'changed'; return g(); } f(1)
//// mapped: an arrow writes through the enclosing arguments
function f(a) { (() => { arguments[0] = 'fromArrow'; })(); return a; } f(1)
//// mapped: a nested arrow chain
function f() { return (() => (() => arguments.length)())(); } f(1, 2, 3)
//// mapped: a nested ordinary function has its own
function f() { function inner() { return arguments.length; } return [arguments.length, inner(1)]; } f(1, 2, 3)
//// mapped: parameter assigned in a loop
function f(a) { for (var i = 0; i < 3; i++) a += i; return [a, arguments[0]]; } f(10)
//// mapped: compound assignment and increments through arguments
function f(a) { arguments[0] += 5; arguments[0]++; return a; } f(1)
//// mapped: the arguments object outlives the call and keeps its link
function f(a) { return function () { arguments; }, arguments; } var args = f(1); args[0] = 'set'; [args[0], args.length]
//// mapped: a returned arguments object is detached from further parameter writes only through the closure
function f(a) { var o = arguments; var set = function (v) { a = v; }; return [o, set]; } var r = f(1); r[1]('later'); r[0][0]
//// mapped: in a recursive function
function f(n) { if (n === 0) return arguments.length; arguments[0] = n - 1; return f(n); } f(4)
//// mapped: with try and catch
function f(a) { try { a = 2; throw new Error('x'); } catch (e) { return [a, arguments[0], e.message]; } } f(1)
//// mapped: var with the same name as a parameter
function f(a) { var a; a = 3; return arguments[0]; } f(1)
//// mapped: var with the name arguments keeps the object
function f() { var arguments; return typeof arguments; } f(1)
//// mapped: var arguments with an initializer replaces it
function f() { var arguments = 5; return arguments; } f(1)
//// mapped: a parameter called arguments hides the object
function f(arguments) { return arguments; } [f(1), f()]
//// mapped: a function declaration called arguments hides the object
function f() { function arguments() { return 'fn'; } return typeof arguments; } f(1)
//// mapped: a let called arguments hides the object
function f() { let arguments = 'let'; return arguments; } f(1)
//// mapped: arguments in a default is not supported by the parameter's own scope, so test it unmapped
function f(a, b = arguments.length) { return [a, b]; } [f(1), f(1, undefined), f(1, 9)]
//// mapped: arguments.callee
function f() { return arguments.callee === f; } var g = function () { return arguments.callee; }; [f(), g() === g]
//// mapped: callee in a method and a recursive anonymous function
var fact = function (n) { return n <= 1 ? 1 : n * arguments.callee(n - 1); }; fact(5)
//// unmapped: strict functions are never mapped
function f(a) { 'use strict'; a = 2; arguments[0] = 3; return [a, arguments[0]]; } f(1)
//// unmapped: callee throws in strict code
function f() { 'use strict'; try { return arguments.callee; } catch (e) { return e.name; } } f()
//// unmapped: the callee property is an accessor with one thrower
function f() { 'use strict'; var d = Object.getOwnPropertyDescriptor(arguments, 'callee'); return [typeof d.get, d.get === d.set, d.enumerable, d.configurable, typeof d.value]; } f()
//// unmapped: the thrower is shared and frozen
function f() { 'use strict'; return Object.getOwnPropertyDescriptor(arguments, 'callee').get; } function g() { 'use strict'; return Object.getOwnPropertyDescriptor(arguments, 'callee').get; } var t = f(); [t === g(), Object.isFrozen(t), t.length, t.name, Object.isExtensible(t)]
//// unmapped: a default parameter makes it unmapped
function f(a, b = 1) { a = 2; return [arguments[0], arguments.length]; } f(1)
//// unmapped: a rest parameter makes it unmapped
function f(a, ...r) { a = 2; return [arguments[0], arguments.length, r.length]; } f(1, 2, 3)
//// unmapped: a destructuring parameter makes it unmapped
function f({x}, y) { y = 5; return [arguments[1], arguments.length, x]; } f({x: 1}, 2)
//// unmapped: callee is also the thrower in sloppy functions with non-simple parameters
function f(a = 1) { try { return arguments.callee === f; } catch (e) { return e.name; } } f()
//// unmapped: a strict arrow sees the outer arguments
function f() { 'use strict'; return (() => arguments.length)(); } f(1, 2)
//// unmapped: writes to elements do not reach parameters and vice versa
function f(a, b) { 'use strict'; b = 'p'; arguments[0] = 'q'; return [a, b, arguments[0], arguments[1]]; } f(1, 2)
//// unmapped: length and extra elements
function f(a) { 'use strict'; arguments[3] = 'x'; return [arguments.length, Object.keys(arguments).join()]; } f(1)
//// arguments: in a class method and constructor
class A { constructor() { this.n = arguments.length; } m() { return arguments.length; } static s() { return arguments[0]; } } [new A(1, 2).n, new A().m(1, 2, 3), A.s('st')]
//// arguments: in a getter and a setter
var o = { get g() { return arguments.length; }, set s(v) { this.n = arguments.length + ':' + arguments[0]; } }; o.s = 'v'; [o.g, o.n]
//// arguments: in an object method and with call
var o = {m: function () { return arguments.length + ':' + this.k; }, k: 'K'}; [o.m(1, 2), o.m.call({k: 'other'}, 1)]
//// arguments: bound functions pass all arguments
function f() { return arguments.length + ':' + Array.prototype.join.call(arguments); } var b = f.bind(null, 'a', 'b'); b('c')
//// arguments: new on a function that uses it
function F() { this.n = arguments.length; this.first = arguments[0]; } var o = new F('x', 'y'); [o.n, o.first]
//// arguments: a generator-free closure factory
function make() { var args = arguments; return function () { return args.length + ':' + args[0]; }; } make('q', 'r')()
//// arguments: modifying it through Array.prototype
function f(a) { Array.prototype.push.call(arguments, 'pushed'); Array.prototype.reverse.call(arguments); return [arguments.length, arguments[0], a]; } f(1, 2)
//// arguments: sort and splice through the array methods
function f() { Array.prototype.sort.call(arguments); return Array.prototype.join.call(arguments); } f(3, 1, 2)
//// arguments: used as a key and in comparisons
function f() { return [arguments === arguments, typeof arguments === 'object', arguments == null, String(arguments), arguments + '']; } f()
//// arguments: toString and valueOf are Object's
function f() { return [arguments.toString === Object.prototype.toString, arguments.hasOwnProperty('length'), 'callee' in arguments]; } f()
//// arguments: Object.assign and spread into an object
function f() { return [JSON.stringify(Object.assign({}, arguments)), JSON.stringify({...arguments})]; } f(1, 2)
//// arguments: destructuring an arguments object
function f() { var [a, b] = arguments; var {0: x, length} = arguments; return [a, b, x, length]; } f('p', 'q')
//// arguments: a long-lived arguments object and garbage collection
function f(a) { return arguments; } var keep = []; for (var i = 0; i < 300; i++) { keep.push(f(i, {i: i})); var junk = []; for (var j = 0; j < 20; j++) junk.push({j: j}); } var t = 0; keep.forEach(function (o, i) { t += o[0] + o[1].i + o.length; }); t
//// arguments: a mapped object kept after the call still reaches its scope
function f(a, b) { return arguments; } var o = f(1, 2); var junk = []; for (var j = 0; j < 400; j++) junk.push({j: j, a: [j]}); o[0] = 'x'; [o[0], o[1], o.length]
//// arguments: frame growth with many parameters
function f(a, b, c, d, e, g, h, i) { a = 1; h = 8; return [arguments.length, arguments[0], arguments[6], arguments[7], arguments[8]]; } f(0, 0, 0, 0, 0, 0, 0, 0, 'extra')
//// arguments: nested functions and hoisting
function outer() { var r = []; function a() { return arguments.length; } r.push(a(1, 2), arguments.length); return r; } outer(9)
//// arguments: at the top level is not defined
var r; try { arguments; r = 'ok'; } catch (e) { r = e.name; } r
//// arguments: at the top level in an arrow
var r; try { (() => arguments)(); r = 'ok'; } catch (e) { r = e.name; } r
//// arguments: typeof at the top level
typeof arguments
