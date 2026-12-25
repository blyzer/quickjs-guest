//// annexB: a function in a block is visible after it
(function () { { function f() { return 1; } } return typeof f + f(); })()
//// annexB: undefined before the block, the function inside it and after it
(function () { var r = [typeof f]; { r.push(typeof f, f()); function f() { return 1; } r.push(f()); } r.push(f()); return r.join(); })()
//// annexB: set when the declaration is evaluated
(function () { var r = []; var get = () => typeof f; { r.push(get()); function f() {} r.push(get()); } r.push(get()); return r.join(); })()
//// annexB: a block that does not run
(function () { if (false) { function f() {} } return typeof f; })()
//// annexB: a break before the declaration
(function () { l: { break l; function f() {} } return typeof f; })()
//// annexB: a throw before the declaration
(function () { try { throw 1; function f() {} } catch (e) {} return typeof f; })()
//// annexB: if and else
(function (r) { for (var x of [1, 0]) { if (x) function f() { return 'then'; } else function g() { return 'else'; } r.push(typeof f, typeof g); } return r.join(); })([])
//// annexB: if without a block that does not run
(function () { if (0) function f() {} return typeof f; })()
//// annexB: if with a function, conflicts
(function () { let r = []; { let f = 1; if (1) function f() { return 2; } r.push(f); } r.push(typeof globalThis.f); return r.join(); })()
//// annexB: a var of the name keeps its value until then
(function () { var f = 1, r = [f]; { r.push(typeof f); function f() {} } r.push(typeof f); return r.join(); })()
//// annexB: a var after the block
(function () { { function f() { return 1; } } var f; return typeof f; })()
//// annexB: a function of the name at the top
(function () { var r = [f()]; { function f() { return 'in'; } } r.push(f()); function f() { return 'out'; } return r.join(); })()
//// annexB: two blocks
(function () { var r = []; { function f() { return 1; } } r.push(f()); { function f() { return 2; } } r.push(f()); return r.join(); })()
//// annexB: a let of the name at the top is in the way
(function () { let f = 1; { function f() {} } return f; })()
//// annexB: a const and a class at the top
(function () { const f = 1; class g {} { function f() {} function g() { return 1; } } return f + typeof g + /^class/.test(g); })()
//// annexB: a let in a block between
(function () { { let f = 1; { function f() {} } var r = f; } return r + typeof f; })()
//// annexB: a let in a block that is not around it
(function () { { let f = 1; } { function f() {} } { const f = 2; } return typeof f; })()
//// annexB: a let further in is not in the way
(function () { { function f() { return 1; } { let f = 2; } } return f(); })()
//// annexB: a class in a block between
(function () { { class f {} { function f() {} } } return typeof f; })()
//// annexB: nested functions of one name: only the outer one
(function () { { function f() { return 1; } { function f() { return 2; } } } return f(); })()
//// annexB: nested, the outer one after
(function () { { { function f() { return 2; } } var r = f(); function f() { return 1; } } return r + ',' + f(); })()
//// annexB: a parameter of the name
(function (f) { var r = [f]; { r.push(typeof f); function f() {} } r.push(f); return r.join(); })(1)
//// annexB: parameters with defaults, a pattern and a rest
(function (a = 1, { f }, ...g) { { function g() {} function a() {} } return [a, f, g.length].join(); })(undefined, { f: 2 }, 3, 4)
//// annexB: a default reads the name outside
var f = 'out'; (function (a = f, b = () => f) { { function f() { return 'in'; } } return [a, b(), f()].join(); })()
//// annexB: a catch parameter
(function () { try { throw 1; } catch (f) { { function f() { return 2; } } var r = f; } return r + ',' + f(); })()
//// annexB: a catch pattern is in the way
(function () { try { throw [1]; } catch ([f]) { { function f() {} } } return typeof f; })()
//// annexB: a function in a try, a catch and a finally
(function () { try { function a() { return 1; } throw 0; } catch (e) { function b() { return 2; } } finally { function c() { return 3; } } return a() + b() + c(); })()
//// annexB: the head of a for with let is in the way
(function () { for (let f = 0; f < 1; f++) { function g() { return f; } { function f() {} } } return typeof f + g(); })()
//// annexB: the head of a for in and a for of
(function () { for (let f in { a: 1 }) { { function f() {} } } for (const g of [1]) { { function g() {} } } for (var h of [1]) { function h() {} } return [typeof f, typeof g, typeof h].join(); })()
//// annexB: every round of a loop sets it
(function () { var r = []; for (let i = 0; i < 3; i++) { function f() { return i; } r.push(f); } r.push(f); return r.map(g => g()).join(); })()
//// annexB: a while and a do
(function () { var n = 0; while (n < 2) { n++; function f() { return n; } } do { function g() { return n; } } while (0); n = 7; return f() + g(); })()
//// annexB: a switch
(function (r) { for (var x of [1, 2, 3]) { switch (x) { case 1: function f() { return 'one'; } break; case 2: r.push(typeof f); function g() { return 'two'; } default: r.push(typeof h); function h() { return 'three'; } } r.push(typeof f, typeof g, typeof h); } return r.join(); })([])
//// annexB: a let in a switch between
(function () { switch (1) { case 0: let f; case 1: { function f() {} } } return typeof f; })()
//// annexB: a let of the switch and a function further out
(function () { switch (1) { case 1: function f() { return 1; } } { let f = 2; } return f(); })()
//// annexB: strict code
(function () { 'use strict'; { function f() {} } return typeof f; })()
//// annexB: strict code inside sloppy code and the other way round
(function () { { function s() { 'use strict'; { function t() {} } return typeof t; } } return s() + typeof s; })()
//// annexB: a class body is strict
(function () { class A { m() { { function f() {} } return typeof f; } static { { function g() {} } this.r = typeof g; } } return new A().m() + A.r; })()
//// annexB: async functions and generators stay in the block
(function () { { async function a() {} function* g() {} async function* h() {} } return [typeof a, typeof g, typeof h].join(); })()
//// annexB: a generator in a block between is in the way
(function () { { function* f() {} { function f() {} } } return typeof f; })()
//// annexB: inside a generator, across yields
function* g() { yield typeof f; { yield typeof f; function f() { return 1; } yield f(); } yield f(); } [...g()].join()
//// annexB: inside an async function
var log = []; (async () => { log.push(typeof f); { await 0; function f() { return 1; } } await 0; log.push(f()); })();
//@@
log.join()
//// annexB: inside an arrow and a method
var o = { m() { { function f() { return 1; } } return f(); }, get g() { if (1) { function f() { return 2; } } return f(); } }; [(() => { { function f() { return 0; } } return f(); })(), o.m(), o.g].join()
//// annexB: closures made before the block
(function () { var get = () => f; var before = get(); { function f() { return 1; } } return typeof before + get()(); })()
//// annexB: a write inside the block and outside it
(function () { var r = []; { function f() { return 1; } var outer = () => f; f = 2; r.push(f, typeof outer()); } r.push(typeof f); f = 3; r.push(f); return r.join(); })()
//// annexB: a write to the inner one by the function itself
(function () { { function f() { f = 5; return typeof f; } } var r = [f()]; r.push(typeof f); return r.join(); })()
//// annexB: delete does not remove it
(function () { { function f() {} } return delete f + typeof f; })()
//// annexB: the name of a function expression
(function f() { var r = [typeof f]; { function f() { return 'in'; } } r.push(f()); return r.join(); })()
//// annexB: arguments
(function () { var r = [typeof arguments]; { function arguments() {} } r.push(typeof arguments); return r.join(); })(1)
//// annexB: labels around the block
(function () { a: b: { function f() { return 1; } } return f(); })()
//// annexB: many levels
(function () { if (1) { for (;;) { switch (1) { default: try { l: { function f() { return 'deep'; } } } finally { } } break; } } return f(); })()
//// annexB: names of Object.prototype
(function () { { function toString() { return 1; } function __proto__() { return 2; } } return toString() + __proto__(); })()
//// annexB: global code
var r = [typeof f, 'f' in globalThis]; { r.push(f()); function f() { return 1; } } r.push(f(), globalThis.f === f); r.join()
//// annexB: global code, the property
{ function f() {} } var d = Object.getOwnPropertyDescriptor(globalThis, 'f'); [d.writable, d.enumerable, d.configurable, delete globalThis.f, typeof d.value].join()
//// annexB: global code, a block that does not run
if (0) { function f() {} } [typeof f, 'f' in globalThis, f].join()
//// annexB: global code, the order of the properties
{ function zz1() {} } var zz2; function zz3() {} Object.keys(globalThis).filter(k => /^zz/.test(k)).join()
//// annexB: global code, a let and a const of the name
let f = 1; const g = 2; { function f() {} function g() {} } [f, g, 'f' in globalThis, 'g' in globalThis].join()
//// annexB: global code, a var and a function of the name
var f = 1; var r = [f, g()]; { function f() {} function g() { return 'in'; } } function g() { return 'out'; } r.push(typeof f, g()); r.join()
//// annexB: global code, a property that is there
globalThis.f = 1; var r = []; { function f() {} } var d = Object.getOwnPropertyDescriptor(globalThis, 'f'); [typeof f, d.configurable].join()
//// annexB: global code, a built-in name
var r = [typeof parseInt('1')]; { function parseInt() { return 'mine'; } } r.push(parseInt('1')); r.join()
//// annexB: global code, a name that cannot be written
{ function NaN() {} function undefined() {} } [typeof NaN, typeof undefined].join()
//// annexB: global code, if, switch and loops
if (1) function a() { return 1; } switch (1) { case 1: function b() { return 2; } } for (let i = 0; i < 2; i++) { function c() { return i; } } [a(), b(), c()].join()
//// annexB: a direct eval in a function
(function () { var r = [typeof f]; eval('r.push(typeof f); { r.push(f()); function f() { return 1; } } r.push(f())'); r.push(f(), delete f, typeof f); return r.join(); })()
//// annexB: a direct eval, a block that does not run
(function () { eval('if (0) { function f() {} }'); var r = [typeof f]; try { f; r.push('there'); } catch (e) { r.push(e.name); } return r.join(); })()
//// annexB: a direct eval and variables of the function
(function (p) { var v = 1; eval('{ function v() {} function p() {} }'); return [typeof v, typeof p].join(); })(1)
//// annexB: a direct eval and lets around it
(function () { let a = 1; const b = 2; { let c = 3; eval('{ function d() {} }'); var r = [a, b, c, typeof d]; } r.push(typeof c); return r.join(); })()
//// annexB: a direct eval and lets in the text
(function () { eval('let a = 1; { function a() {} } { let b; { function b() {} } } { function c() {} }'); return [typeof a, typeof b, typeof c].join(); })()
//// annexB: a direct eval with a var and a function of the name
(function () { eval('var f = 1; { function f() {} } var r = typeof f; { function g() { return "in"; } } r += g(); function g() { return "out"; }'); return r; })()
//// annexB: a direct eval, strict
(function () { eval('"use strict"; { function f() {} }'); return typeof f; })() + (function () { 'use strict'; eval('{ function f() {} }'); return typeof f; })()
//// annexB: a direct eval in an eval and in a default value
(function (a = eval('{ function f() { return 1; } } f()')) { eval('eval("{ function g() { return 2; } }")'); return a + f() + g(); })()
//// annexB: a direct eval in a function with a block function
(function () { var r = [eval('typeof f')]; { function f() { return 1; } r.push(eval('f()')); eval('f = 2'); r.push(f); } r.push(eval('f()')); eval('{ function f() { return 3; } }'); r.push(f()); return r.join(); })()
//// annexB: an indirect eval
var r = [typeof f]; (0, eval)('{ function f() { return 1; } } if (0) { function g() {} }'); var d = Object.getOwnPropertyDescriptor(globalThis, 'f'); r.push(f(), typeof g, 'g' in globalThis, d.configurable, d.enumerable, delete globalThis.f, typeof f); r.join()
//// annexB: Function
var g = new Function('a', '{ function f() { return a; } } return f();'); g(4)
//// annexB: a collection between
(function () { var fs = []; for (var i = 0; i < 200; i++) { { let k = i; function f() { return k; } } fs.push(f); if (i % 50 === 0) new Array(5000).fill(0).map((_, j) => ({ j })); } return [fs[0](), fs[199](), f()].join(); })()
//// annexB: global code, a property that is not enumerable or not configurable
Object.defineProperty(globalThis, 'f', { value: 1, writable: true, enumerable: false, configurable: true }); Object.defineProperty(globalThis, 'g', { value: 1, writable: true, enumerable: true, configurable: false }); { function f() {} function g() {} } ['f', 'g'].map(k => { var d = Object.getOwnPropertyDescriptor(globalThis, k); return [typeof d.value, d.enumerable, d.configurable].join('/'); }).join()
//// labelled: at the top of a function
(function () { var r = [f()]; l: function f() { return 1; } r.push(f(), typeof l); return r.join(); })()
//// labelled: nested labels
(function () { return f() + g(); a: b: function f() { return 1; } a: b: c: function g() { return 2; } })()
//// labelled: in a block, before and after
(function () { var r = [typeof f]; { r.push(f()); l: function f() { return 1; } } r.push(f()); return r.join(); })()
//// labelled: in a block that does not run
(function () { if (0) { a: b: function f() {} } return typeof f; })()
//// labelled: in a switch, a try and a loop
(function () { switch (1) { case 1: l: function a() { return 1; } } try { m: function b() { return 2; } } finally { } for (var i = 0; i < 2; i++) { n: function c() { return i; } } return [a(), b(), c()].join(); })()
//// labelled: in a block with a let of the name around it
(function () { { let f = 1; { l: function f() {} } var r = f; } return r + typeof f; })()
//// labelled: in the way of a function further in
(function () { { l: function f() { return 1; } { function f() { return 2; } } } return f(); })()
//// labelled: captured by a closure made before
(function () { var g = () => f(); return g(); l: function f() { return h(); } m: function h() { return 3; } })()
//// labelled: named arguments
(function () { l: function arguments() {} return typeof arguments; })(1)
//// labelled: seen by typeof in a default value
var f = 1; (function (a = typeof f) { l: function f() {} return a + typeof f; })()
//// labelled: in a direct eval
(function () { eval('l: function f() { return 1; } { a: b: function g() { return 2; } }'); return f() + g() + String(delete f) + typeof f; })()
//// labelled: in an indirect eval
(0, eval)('l: function f() { return 1; } { m: function g() { return 2; } }'); [f(), g(), delete globalThis.f, delete globalThis.g].join()
//// labelled: the completion value
[eval('1; l: function f() {}'), eval('2; { l: function f() {} }')].join()
//// labelled: conflicts with a let, a const and a class
var r = []; for (var s of ['let f; l: function f() {}', '{ let f; l: function f() {} }', '{ l: function f() {} const f = 1; }', 'switch (1) { case 0: class f {} case 1: l: function f() {} }', '{ l: function f() {} var f; }', 'function g() { let f; l: function f() {} }']) try { Function(s); r.push('ok'); } catch (e) { r.push(e.name); } r.join()
//// labelled: syntax errors
var r = []; for (var s of ['"use strict"; l: function f() {}', 'l: function* f() {}', 'l: async function f() {}', 'l: async function* f() {}', 'l: class f {}', 'a: b: function* f() {}', 'if (1) l: function f() {}', 'if (1); else l: function f() {}', 'if (1) a: b: function f() {}', 'while (0) l: function f() {}', 'do l: function f() {} while (0)', 'for (;0;) l: function f() {}', 'for (x in {}) l: function f() {}', 'for (x of []) a: b: function f() {}', 'l: l: function f() {}', 'l: while (0) m: function f() {}', 'if (1) function* f() {}', 'if (1) async function f() {}', 'while (0) async function f() {}', 'while (0) function f() {}']) try { Function(s); r.push(s); } catch (e) { r.push(e.name); } r.join()
//// labelled: what is still allowed
var r = []; for (var s of ['l: { function f() {} }', 'var async; l: async\nfunction f() {}', 'if (1) { l: function f() {} }', 'l: (function f() {})', 'l: (async function f() {})', 'while (0) { a: b: function f() {} }', 'if (1) l: { }', 'l: if (1) function f() {}']) try { Function(s); r.push('ok'); } catch (e) { r.push(e.name + ' ' + s); } r.join()
//// labelled: at the top of a script
l: function f() { return 1; } var d = Object.getOwnPropertyDescriptor(globalThis, 'f'); [f(), globalThis.f === f, d.enumerable, d.writable, d.configurable].join()
//// labelled: in an arrow, a method and a generator
[(() => { l: function f() { return 1; } return f(); })(), ({ m() { { l: function f() { return 2; } } return f(); } }).m(), ...(function* () { yield f(); { yield typeof g; l: function g() {} } yield typeof g; m: function f() { return 3; } })()].join()
//// labelled: in a catch block and a for-let body
[(function () { try { throw 1; } catch (f) { { l: function f() { return 2; } } } return typeof f; })(), (function () { for (let f of [1]) { l: function f() {} } return typeof f; })()].join()
//// labelled: labels named yield, await and async
(function () { yield: function f() { return 1; } await: function g() { return 2; } async: function h() { return 3; } return f() + g() + h(); })()
