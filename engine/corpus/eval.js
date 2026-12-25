//// header note
// eval, compared with QuickJS: called as an ordinary function (indirect), then as `eval(...)` (direct).
//// indirect: the function itself
var d = Object.getOwnPropertyDescriptor(globalThis, 'eval'); [typeof eval, eval.name, eval.length, d.writable, d.enumerable, d.configurable, 'prototype' in eval].join()
//// indirect: anything but a string is returned as it is
var e = eval; var o = {}, s = new String('1 + 1'); [e() === undefined, e(5), e(null) === null, e(o) === o, e(s) === s, e([1]) + '', e(10n) === 10n].join()
//// indirect: it is not a constructor
var r; try { new eval('1'); } catch (e) { r = e.name; } r
//// indirect: completion values
var e = eval; [e('1; 2; 3'), e('var x = 1'), e('1; var y = 2'), e('{ 5 }'), e('if (true) { 6 } else { 7 }'), e(''), e(';'), e('({ a: 1 }).a'), e('{ a: 1 }'), e('do { 8; } while (false)'), e('try { 9 } finally { 10 }'), e('function f() {}'), e('"a" + "b"')].map(String).join()
//// indirect: completion of loops, switches and labels
var e = eval; [e('for (var i = 0; i < 3; i++) i'), e('1; for (var i = 0; i < 0; i++) i'), e('switch (1) { case 1: 4; break; }'), e('a: { 3; break a; }'), e('for (var k of [1, 2]) { k * 2; }'), e('var n = 0; while (n < 2) { n++; }')].map(String).join()
//// indirect: runs in the global scope whatever calls it
var x = 'global'; function f() { var x = 'local'; return [(0, eval)('x'), (0, eval)('this') === globalThis, (0, eval)('typeof arguments')].join(); } f.call({})
//// indirect: the ways to call it that are not direct
var x = 'global'; function f() { var x = 'local', e = eval; return [(1, eval)('x'), e('x'), eval?.('x'), globalThis.eval('x'), eval.call(null, 'x'), eval.apply(null, ['x']), ['x'].map(eval)[0], Reflect.apply(eval, null, ['x']), (() => eval)()('x')].join(); } f()
//// indirect: var and function become deletable properties of the global object
(0, eval)('var a1 = 1; function a2() {}'); var d = Object.getOwnPropertyDescriptor(globalThis, 'a1'), g = Object.getOwnPropertyDescriptor(globalThis, 'a2'); [d.value, d.writable, d.enumerable, d.configurable, typeof g.value, g.writable, g.enumerable, g.configurable, delete globalThis.a1, delete globalThis.a2, typeof a1, typeof a2].join()
//// indirect: a var that exists keeps its value and its attributes
var a = 5; (0, eval)('var a; a++'); var d = Object.getOwnPropertyDescriptor(globalThis, 'a'); [a, d.configurable].join()
//// indirect: functions are set before the code runs, and the last one wins
(0, eval)('var r = f(); function f() { return 1; } var f; function f() { return 2; }'); [r, typeof f].join()
//// indirect: vars are hoisted out of blocks and loops
(0, eval)('var before = typeof h1; { var h1 = 1; } for (var h2 = 0; h2 < 2; h2++) { var h3 = h2; } if (false) { var h4 = 1; } try { throw 7; } catch (e) { var h5 = e; }'); [before, h1, h2, h3, 'h4' in globalThis, h4, h5].join()
//// indirect: let, const and class stay inside
(0, eval)('let l1 = 1; const l2 = 2; class L3 {} var out = l1 + l2 + typeof L3; var get = () => l1++;'); [out, get(), get(), typeof l1, typeof l2, typeof L3].join()
//// indirect: the dead zone of a let
var r = []; for (var s of ['q1; let q1 = 1', 'let q2 = q2', 'f(); let q3 = 1; function f() { return q3; }', 'typeof q4; let q4']) { try { (0, eval)(s); r.push('ok'); } catch (e) { r.push(e.name); } } r.join()
//// indirect: a let of the script and a var of the code
let l = 1; var r; try { (0, eval)('var before1 = 1; var l = 2;'); } catch (e) { r = e.name; } [r, l, typeof before1].join()
//// indirect: a let of the script and a function of the code
const l = 1; var r; try { (0, eval)('function l() {}'); } catch (e) { r = e.name; } [r, l].join()
//// indirect: a let of the code hides one of the script
let l = 1; [(0, eval)('let l = 2; l'), l, (0, eval)('l')].join()
//// indirect: a name declared twice in the code
var r = []; for (var s of ['let a; let a', 'let a; var a', 'var a; let a', '{ let b; var b }', 'const c']) { try { (0, eval)(s); r.push('ok'); } catch (e) { r.push(e.name); } } r.join()
//// indirect: strict code keeps its declarations
var e = eval; [e('"use strict"; var s1 = 1; function s2() { return s1; } s2()'), typeof s1, typeof s2].join()
//// indirect: strict code is strict, and a strict caller does not make it so
function f() { 'use strict'; return (0, eval)('undeclared1 = 1; typeof undeclared1'); } var r; try { (0, eval)('"use strict"; undeclared2 = 1'); } catch (e) { r = e.name; } [f(), r].join()
//// indirect: this in a function of strict code
[(0, eval)('"use strict"; (function () { return this; })()'), (0, eval)('(function () { return this === globalThis; })()'), (0, eval)('"use strict"; this === globalThis')].join()
//// indirect: syntax errors are thrown and can be caught
var r = []; for (var s of ['1 +', 'var', '}', 'return 1', 'break', 'continue', 'super()', 'super.x', 'new.target', 'await 1', '"use strict"; with (a) {}', 'let let = 1', '#x in 1', '/(/', '1 = 2', 'for (;;', '`${', "'"]) { try { (0, eval)(s); r.push('ok'); } catch (e) { r.push(e instanceof SyntaxError); } } r.join()
//// indirect: a syntax error happens before anything runs
var n = 0; try { (0, eval)('n = 1; var ('); } catch (e) {} n
//// indirect: errors in the code reach the caller
var r = []; for (var s of ['throw 1', 'null.x', 'nope()', 'throw new RangeError("m")']) { try { (0, eval)(s); } catch (e) { r.push(e && e.name || e); } } r.join()
//// indirect: finally around it
function f() { try { return (0, eval)('throw 1'); } catch (e) { return 'c' + e; } finally { log = 'f'; } } var log; [f(), log].join()
//// indirect: a function made by eval keeps its source text
var f = (0, eval)('  (function  add(a, b) { return a + b; })'); [f(1, 2), String(f)].join('|')
//// indirect: closures over the code's own scope
var fs = (0, eval)('let n = 0; [() => ++n, () => n]'); fs[0](); fs[0](); [fs[1](), typeof n].join()
//// indirect: nested
(0, eval)('var e1 = (0, eval)("var e2 = 5; e2 + 1")'); [e1, e2].join()
//// indirect: recursion ends in a RangeError
var g = eval, depth = 0; function r() { depth++; g('r()'); } var name; try { r(); } catch (e) { name = e.name; } [name !== undefined, depth > 20, g('1 + 1')].join()
//// indirect: names that are special
(0, eval)('var __proto__a = 1; var undefined; var NaN; var eval2 = eval;'); [__proto__a, eval2 === eval, undefined === void 0].join()
//// indirect: a function that replaces a built-in
var keep = parseInt; (0, eval)('function parseInt() { return "mine"; }'); var r = parseInt('5'); var d = Object.getOwnPropertyDescriptor(globalThis, 'parseInt'); globalThis.parseInt = keep; [r, d.enumerable, d.configurable].join()
//// indirect: a function cannot replace a constant
var r = []; for (var s of ['function NaN() {}', 'function undefined() {}', 'var i1 = 1; function Infinity() {}']) { try { (0, eval)(s); r.push('ok'); } catch (e) { r.push(e.name); } } [r, typeof i1].join()
//// indirect: a function over an accessor and over a read-only property
Object.defineProperty(globalThis, 'p1', { get() { return 1; }, configurable: true }); Object.defineProperty(globalThis, 'p2', { value: 1, writable: true, enumerable: false, configurable: false }); (0, eval)('function p1() {}'); var r; try { (0, eval)('function p2() {}'); r = 'ok'; } catch (e) { r = e.name; } [typeof p1, r].join()
//// indirect: a global object that takes no more properties
Object.preventExtensions(globalThis); var r = []; for (var s of ['var n1', 'function n2() {}', 'var r', 'let n3 = 1; n3', '"use strict"; var n4 = 4; n4']) { try { r.push((0, eval)(s)); } catch (e) { r.push(e.name); } } r.map(String).join()
//// indirect: unicode and line terminators in the text
[(0, eval)('"\u2028" + "é😀"').length, (0, eval)('1\n+\n1'), (0, eval)('// c\n5'), (0, eval)('\ufeff 6'), (0, eval)('"\\u{1F600}"').length].join()
//// indirect: generators and async functions made by eval
var g = (0, eval)('(function* () { yield 1; yield 2; })'); var log = [...g()]; (0, eval)('(async () => { await 0; log.push(3); })()');
//@@
log.join()
//// indirect: from a callback, with a collection in between
var keep = []; for (var i = 0; i < 200; i++) keep = [keep.length, (0, eval)('({ v: ' + i + ', f() { return this.v; } })')]; keep[1].f()
//// indirect: completion of try, catch and finally
var e = eval; [e('try { 1 } finally { 2 }'), e('try { throw 1 } catch (x) { x + 5 } finally { 2 }'), e('9; try { } finally { 2 }'), e('do { 9; try { 1 } finally { 2; break; } } while (false)'), e('do { 9; try { 1 } finally { break; } } while (false)'), e('try { try { 1 } finally { 2 } } finally { 3 }'), e('a: try { 1; } finally { 4; break a; }')].map(String).join()
//// direct: reads and writes the caller's variables
function f(a) { var b = 2; let c = 3; const d = 4; eval('a++; b *= 10; c += b'); return [a, b, c, eval('d'), eval('a + b + c + d')].join(); } f(1)
//// direct: every kind of scope is visible
var g = 'g'; function f(p, { q }, ...r) { var out = []; for (let i = 0; i < 2; i++) { const k = i * 10; { class C {} function h() { return 'h'; } try { throw 't' + i; } catch (e) { switch (1) { case 1: let s = 's'; out.push(eval('[g, p, q, r.length, i, k, typeof C, h(), e, s, typeof f].join("/")')); } } } } return out.join(' '); } f('p', { q: 'q' }, 1, 2)
//// direct: variables of the functions around, through closures and arrows
function a(x) { return function b(y) { return (z => eval('x + y + z'))('z'); }; } a('x')('y')
//// direct: this, arguments and new.target
function F() { return [eval('this') === this, eval('arguments.length'), eval('new.target === F'), (() => eval('this'))() === this, (() => eval('arguments[1]'))(), (() => eval('new.target') === F)()].join(); } function G() { this.r = F.call(this, 7, 8); this.t = eval('new.target') === G; } var o = new G(); [o.r, o.t, F(1, 2)].join('|')
//// direct: at the top level
var x = 1; let y = 2; [eval('x + y'), eval('this === globalThis'), eval('var z = 5; z'), z, delete globalThis.z, eval('typeof arguments')].join()
//// direct: new.target and super at the top level are errors
var r = []; for (var s of ['new.target', 'super.x', 'super()', '(() => new.target)()', 'return 1', 'await 1', 'yield 1']) try { eval(s); r.push('ok'); } catch (e) { r.push(e.name); } r.join()
//// direct: a var is added to the function
function f() { var before = typeof x; eval('var x = 1'); x++; var g = () => x; return [before, x, g(), typeof x, typeof globalThis.x].join(); } f()
//// direct: an added var is seen by closures made before the eval
var x = 'global'; function f() { var g = () => x, h = function () { return typeof x; }, s = v => { x = v; }; var r = [g()]; eval('var x = 1'); r.push(g(), h()); s(2); r.push(x, g(), globalThis.x); return r.join(); } f()
//// direct: an added function, called with this undefined
function f() { eval('function add(a, b) { return a + b; } function who() { "use strict"; return this; } function whose() { return this === globalThis; }'); return [add(1, 2), who(), whose(), typeof add].map(String).join(); } f()
//// direct: a var that the function declares is the same variable
function f(p) { var v = 1; function g() { return 'old'; } eval('var v = 2; var p = 3; function g() { return "new"; }'); return [v, p, g()].join(); } f(0)
//// direct: a var without a value leaves the variable alone
function f(p) { var v = 1; eval('var v; var p; var w;'); eval('var w = 5'); return [v, p, w].join(); } f(9)
//// direct: delete works on added variables only
function f(p) { var v = 1; eval('var x = 1; function y() {}'); var r = [delete x, typeof x, delete y, typeof y, delete v, v, delete p, p, delete nothing]; return r.join(); } f(2)
//// direct: delete uncovers the variable outside
var x = 'out'; function f() { eval('var x = "in"'); var r = [x, delete x, x]; x = 'changed'; r.push(globalThis.x); return r.join(); } f()
//// direct: typeof, compound assignment, update and logical assignment on added variables
function f() { eval('var n = 1, u, s = "a"'); n += 2; n++; ++n; var p = n--; u ??= 7; u &&= 8; u ||= 9; s += n; var q = [n, p, u, s, typeof n, typeof u, typeof missing]; n **= 2; q.push(n); return q.join(); } f()
//// direct: destructuring assignments and declarations with added names
function f() { eval('var a = 1, b = 2, o = {}'); [a, b] = [b, a]; ({ x: a, y: o.z = 5, ...b } = { x: 'x', w: 'w' }); return [a, JSON.stringify(b), o.z].join(); } f()
//// direct: for loops over added names
function f() { eval('var k, v'); var r = []; for (k in { a: 1, b: 2 }) r.push(k); for (v of [1, 2]) r.push(v); for ([k, v] of [[3, 4]]); return r.concat(k, v).join(); } f()
//// direct: Object.prototype does not show through
var toString = 'mine', constructor = 'c', __proto__x = 1; function f() { eval('var a = 1'); return [toString, constructor, typeof hasOwnProperty, typeof valueOf === typeof globalThis.valueOf].join(); } f()
//// direct: variables with the names of Object.prototype
function f() { eval('var __proto__ = 5, hasOwnProperty = 6, toString = 7, constructor = 8'); var r = [__proto__, hasOwnProperty, toString, constructor]; delete __proto__; r.push(typeof __proto__); return r.join(); } f()
//// direct: a sloppy var and a let on the way
var r = []; function t(f) { try { r.push(f()); } catch (e) { r.push(e.name); } } t(function () { let x; eval('var x'); return 'ok'; }); t(function () { let x; { eval('var x'); } return 'ok'; }); t(function () { { let x; eval('var x'); } return 'ok'; }); t(function () { { let x; { eval('{ var x; }'); } } return 'ok'; }); t(function () { const x = 1; eval('function x() {}'); return 'ok'; }); t(function () { for (let x of [1]) eval('var x'); return 'ok'; }); t(function () { for (let x = 0; x < 1; x++) eval('for (var x of []);'); return 'ok'; }); t(function () { switch (1) { case 1: let x; default: eval('var x'); } return 'ok'; }); t(function () { class x {} eval('var x'); return 'ok'; }); t(function () { let x = 1; { eval('let x = 2'); } return x; }); t(function () { let x; (function () { eval('var x = 1'); return x; })(); return 'ok'; }); r.join()
//// direct: a conflict is found before anything runs or is declared
function f() { let x = 1; var n = 0; try { eval('n = 1; var y = 2; var x = 3;'); } catch (e) { return [e.name, n, typeof y, x].join(); } } f()
//// direct: a let of the text does not conflict and does not leave it
function f() { var x = 1; var r = eval('let x = 2; const y = 3; class Z {} x + y'); return [r, x, typeof y, typeof Z].join(); } f()
//// direct: a catch parameter
function f() { var r = []; try { throw 1; } catch (e) { eval('e = 2'); r.push(e); } r.push(typeof e); try { throw 1; } catch (h) { eval('var h2 = h + 1;'); r.push(h); } r.push(typeof h, h2); return r.join(); } f()
//// direct: nested evals add to the same function
function f() { eval('eval("var deep = 1; let no = 2"); deep++'); eval('var n = 5; eval("n++"); (() => { eval("var inner = 1"); return typeof inner; })()'); return [deep, typeof no, n, typeof inner].join(); } f()
//// direct: nested evals and the lets between them
var r = []; function t(s) { try { r.push(String(eval(s))); } catch (e) { r.push(e.name); } } t('let a = 1; eval("var a")'); t('let a = 1; eval("a + 1")'); t('let a = 1; eval("let a = 3; a") + a'); t('{ let b = 1; eval("var c = b; { var b2; }"); } c'); t('"use strict"; eval("var s = 1; s") + typeof s'); r.join()
//// direct: strict callers keep the variables in the text
function f() { 'use strict'; var r = [eval('var x = 1; function g() { return x; } g()')]; r.push(typeof x, typeof g); try { eval('undeclared = 1'); } catch (e) { r.push(e.name); } try { eval('var public'); } catch (e) { r.push(e.name); } return r.join(); } f()
//// direct: strict text in a sloppy caller
function f() { eval('"use strict"; var x = 1; function g() {}'); return [typeof x, typeof g, eval('"use strict"; (function () { return this; })()')].map(String).join(); } f()
//// direct: the methods of a class are strict
function f() { class A extends (eval('var h = 1'), Object) { [eval('var k = 1; "m"')]() { eval('var z = 1'); return typeof z; } } return new A().m(); } f()
//// direct: the dead zone
var r = []; function t(f) { try { r.push(f()); } catch (e) { r.push(e.name); } } t(() => { var v = eval('x'); let x = 1; return v; }); t(() => { eval('x = 1'); let x; }); t(() => { let x = eval('typeof x'); }); t(() => { let x = 1; eval('x++'); return x; }); t(() => { const c = 1; eval('c = 2'); }); t(() => { switch (1) { case 0: let s = 1; case 1: return eval('s'); } }); t(() => { let f = () => x; eval('f()'); let x = 1; }); r.join()
//// direct: per-iteration bindings
var fs = []; (function () { for (let i = 0; i < 3; i++) { fs.push(eval('() => i++')); eval('i'); } for (const k of ['a', 'b']) fs.push(eval('(function () { return k; })')); let n = 0; while (n < 2) { let m = n; fs.push(eval('() => m')); n++; } })(); [fs[0](), fs[0](), fs.slice(1).map(f => f())].join()
//// direct: a loop variable changed by the text
(function () { var r = []; for (let i = 0; i < 10; i++) { r.push(i); eval('i += 2'); } return r.join(); })()
//// direct: a parameter, a local and a global named eval
var r = []; (function (eval) { r.push(eval('1 + 1')); })(function (s) { return 'mine ' + s; }); (function () { var eval = s => s.length; r.push(eval('abc')); })(); (function () { var eval = globalThis.eval, x = 'local'; r.push(eval('x')); })(); (function () { var x = 1; let eval = (0, globalThis.eval); r.push(eval('typeof x')); })(); r.join('|')
//// direct: the global eval replaced, and put back
var keep = eval, r = []; function f() { var x = 'local'; return eval('x'); } r.push(f()); globalThis.eval = function (s) { return [s, arguments.length, this === globalThis].join('-'); }; r.push(f(), eval('a', 2)); globalThis.eval = keep; r.push(f()); r.join()
//// direct: the callee is read before the arguments and compared after them
var keep = eval, x = 'global'; function f() { var x = 'local'; var r = [eval((globalThis.eval = () => 'other', 'x'))]; r.push(eval('x')); globalThis.eval = keep; return r.join(); } f()
//// direct: arguments: none, not a string, more than one, spread
function f() { var x = 'local', log = []; var o = {}; return [eval(), eval(5), eval(o) === o, eval(new String('x')) instanceof String, eval('x', log.push(1)), log.length, eval(...['x', log.push(2)]), eval(...[]), eval(...[], 'x'), eval(...'x'), eval(...[7, 8])].map(String).join(); } f()
//// direct: calls that are not direct
var x = 'global'; function f() { var x = 'local'; return [eval?.('x'), (0, eval)('x'), [eval][0]('x'), (eval)('x'), (true && eval)('x'), eval`x`[0], eval('x')?.length, new Function('return x')()].join(); } f()
//// direct: generators, before and after a yield
function* g(a) { eval('var x = 1'); var got = yield x; eval('x += got; a++'); yield [x, a].join(); eval('var y = a'); return y; } var it = g(5); [it.next().value, it.next(10).value, it.next().value].join('|')
//// direct: yield in the text
function* g() { var r = []; try { eval('yield 1'); } catch (e) { r.push(e.name); } r.push(eval('var yield = 5; yield')); return r.join(); } g().next().value
//// direct: async functions, before and after an await
var log = []; async function f(a) { eval('var x = a'); await 0; eval('x++; log.push(x)'); try { eval('await 1'); } catch (e) { log.push(e.name); } log.push(eval('var await = 7; await')); return eval('x * 2'); } f(1).then(v => log.push(v));
//@@
log.join()
//// direct: async generators and arrows
var log = []; async function* g() { let n = 1; yield eval('n++'); await null; yield eval('n'); } (async () => { for await (var v of g()) log.push(v); await (async x => { eval('log.push(x, typeof arguments)'); })(5); })();
//@@
log.join()
//// direct: private names
class A { #x = 1; #m() { return 'm' + this.#x; } static #s = 's'; get(o) { return eval('o.#x'); } set() { eval('this.#x++'); return this.#x; } call() { return eval('this.#m()'); } has(o) { return eval('#x in o'); } static st() { return eval('A.#s'); } inner() { return new class { #y = 2; f(o) { return eval('this.#y + o.#x'); } }().f(this); } bad() { try { eval('this.#nope'); } catch (e) { return e.name; } } } var a = new A(); [a.get(a), a.set(), a.call(), a.has(a), a.has({}), A.st(), a.inner(), a.bad()].join()
//// direct: super properties
class P { m() { return 'P.m ' + this.n; } get v() { return 'v' + this.n; } static s() { return 'P.s'; } } class C extends P { constructor() { super(); this.n = 1; } m() { return eval('super.m()') + (() => eval('super.v'))() + eval('super["m"]()'); } static s() { return eval('super.s()'); } } [new C().m(), C.s()].join('|')
//// direct: super() in a constructor and in an arrow in it
class A { constructor(v) { this.v = v; this.nt = new.target.name; } } class B extends A { f = this.v * 2; constructor(how) { if (how === 1) eval('super(5)'); else if (how === 2) (() => eval('super(6)'))(); else eval('(() => super(7))()'); eval('this.w = this.f + 1'); } } [1, 2, 3].map(h => { var b = new B(h); return [b.v, b.f, b.w, b.nt, b instanceof B].join('/'); }).join(' ')
//// direct: this before super(), and super() twice
class A { } var r = []; class B extends A { constructor() { try { eval('this'); } catch (e) { r.push(e.name); } super(); try { eval('super()'); } catch (e) { r.push(e.name); } r.push(eval('this') === this); } } new B(); class C extends A { constructor() { eval('1'); } } try { new C(); } catch (e) { r.push(e.name); } r.join()
//// direct: super() where it is not allowed
var r = []; class A { constructor() { try { eval('super()'); } catch (e) { r.push(e.name); } } m() { try { eval('super()'); } catch (e) { r.push(e.name); } } } class B extends A { m() { try { eval('super()'); } catch (e) { r.push(e.name); } try { (function () { eval('super.x'); })(); } catch (e) { r.push(e.name); } } } new A().m(); new B().m(); r.join()
//// direct: class fields and static blocks
var log = []; class A { a = eval('this.b'); b = eval('var q = 2; q + 1'); c = eval('new.target'); d = (() => eval('this.b'))(); static s = eval('this.name'); static { eval('var t = 1; log.push(typeof t, this === A)'); log.push(typeof t); } } var o = new A(); [o.a, o.b, o.c, o.d, A.s, log].map(String).join()
//// direct: arguments in a class field
var r = []; for (var f of [() => new class { a = eval('arguments'); }, () => new class { a = eval('() => arguments'); }, () => new class { a = (() => eval('arguments'))(); }, () => new class { a = eval('(function () { return arguments.length; })(1, 2)'); }]) try { r.push(f().a); } catch (e) { r.push(e.name); } r.join()
//// direct: in the parameters
var x = 'out'; function f(a = eval('var x = 1; x + 1'), b = x, c = () => x) { var r = [a, b, c()]; r.push(x); eval('var x = 9'); r.push(x, c()); return r.join(); } [f(), x].join()
//// direct: in the parameters, conflicts
var r = []; for (var f of [function (a = eval('var a = 1')) {}, function (a = eval('var b = 1'), b) {}, function (b, a = eval('var b = 1')) {}, function (a = eval('var arguments = 1')) {}, (a = eval('var arguments = 1; 5')) => arguments, function (a = eval('var c = 1; c')) { var c; return [a, typeof c]; }, function (a = eval('var c = 1; c')) { let c = 2; return [a, c]; }, (a = eval('var c = 1; c')) => { return [a, c]; }]) try { r.push(String(f())); } catch (e) { r.push(e.name); } r.join('|')
//// direct: in the parameters, the other parameters
var r = []; for (var f of [(a, b = eval('a + 1')) => b, (a = eval('b'), b = 1) => a, (a = eval('typeof c')) => { var c = 1; return a; }, function (a, b = () => eval('a'), c = eval('a')) { return [a, b(), c]; }, ({ q = eval('p'), p }) => q, ({ p, q = eval('p') }) => q]) try { r.push(String(f(...(r.length < 1 || r.length === 3 ? [1] : r.length > 3 ? [{ p: 3 }] : [])))); } catch (e) { r.push(e.name); } r.join('|')
//// direct: a body eval in a function with default values
function f(a, g = () => a) { eval('var a = 2'); return [a, g()].join(); } f(1)
//// direct: a function expression's own name
var r = []; (function me() { r.push(eval('typeof me')); })(); (function me() { eval('me = 1'); r.push(typeof me); })(); (function me() { 'use strict'; try { eval('me = 1'); } catch (e) { r.push(e.name); } })(); r.join()
//// direct: mapped arguments
function f(a) { eval('arguments[0] = 5'); var r = [a]; eval('a = 6'); r.push(arguments[0]); eval('var a = 7'); r.push(arguments[0]); return r.join(); } f(1)
//// direct: closures made by the text share the caller's variables
function counter() { var n = 0; return eval('({ inc: () => ++n, get: function () { return n; } })'); } var c = counter(), d = counter(); c.inc(); c.inc(); d.inc(); [c.get(), d.get()].join()
//// direct: recursion through the text
function fact(n) { return eval('n <= 1 ? 1 : n * fact(n - 1)'); } fact(20)
//// direct: errors in the text and in finally
function f() { var log = []; try { eval('log.push(1); throw new TypeError("x")'); } catch (e) { log.push(e.name); } finally { eval('log.push("f")'); } for (var i = 0; i < 2; i++) { try { if (eval('i') === 1) return log.join(); continue; } finally { eval('log.push(i)'); } } } f()
//// direct: syntax errors
function f() { var r = []; for (var s of ['(', 'let x; let x', 'break', 'this = 1', '#p', 'let [a, a] = []']) try { eval(s); r.push('ok'); } catch (e) { r.push(e instanceof SyntaxError); } return r.join(); } f()
//// direct: the text's own functions have eval too
function f() { var x = 'f'; return eval('(function () { var y = "g"; return eval("(() => { var z = \\"h\\"; return eval(\'x + y + z\'); })()"); })()'); } f()
//// direct: names in object literal shorthand, templates and tagged calls
function f() { eval('var a = 1, t = (s, ...v) => s.raw.join("|") + v'); return [JSON.stringify({ a }), `${a}`, t`x${a}y`, a in { 1: 1 }, [...[a]]].join(); } f()
//// direct: undefined, NaN and Infinity can be variables
function f() { eval('var undefined = 1, NaN = 2'); return [undefined, NaN, void 0 === undefined].join(); } f()
//// direct: many evals in one function
function f() { var s = 0; for (var i = 0; i < 100; i++) { eval('var v' + (i % 5) + ' = i; s += v' + (i % 5)); } return [s, v0, v4].join(); } f()
//// direct: with collections in between
function f() { var keep = []; for (var i = 0; i < 300; i++) { eval('var o' + i % 7 + ' = { i: i }; keep.push(() => o' + i % 7 + '.i)'); if (i % 50 === 0) new Array(5000).fill(0).map((_, j) => ({ j })); } return [o0.i, o3.i, keep[0](), keep[299](), keep.length].join(); } f()
//// direct: the completion value
function f(x) { return [eval('x'), eval('var y = 1'), eval('if (x) { "yes" }'), eval('for (var i = 0; i < 3; i++) i'), eval('x; var z = 2;'), eval('')].map(String).join(); } f(1)
//// direct: called with new, call and apply around it
function f() { var x = 1; return new (eval('(function () { this.v = x; })'))().v + eval('(function () { return this.k + x; })').call({ k: 5 }); } f()
//// direct: in a getter, a setter and a computed key
var o = { get g() { return eval('this.k'); }, set g(v) { eval('this.k = v * 2'); }, k: 1, [eval('"c" + 1')]: 3 }; o.g = 4; [o.g, o.c1].join()
//// direct: in blocks at the top level
var r = []; { let b = 1; r.push(eval('b++; b'), b); try { eval('var b'); } catch (e) { r.push(e.name); } eval('var q1 = 3'); } r.push(q1, delete globalThis.q1); for (let i = 0; i < 2; i++) r.push(eval('i')); r.join()
//// direct: a let of the script and a var of the text
let l = 1; var r; try { eval('var l'); } catch (e) { r = e.name; } [r, eval('let l = 5; l'), l].join()
//// direct, review: eval param not intrinsic
(function(eval){ var x=1; return eval("x") })(function(s){ return s+"!" })
//// direct, review: callee replaced by its argument
var e=eval, r; (function(){ var x=5; r = eval((globalThis.eval=function(s){return "fake"}, "x")); globalThis.eval=e })(); r
//// direct, review: spread args
(function(){ var x=7; return eval(...["x","y"]) })()
//// direct, review: optional call is indirect
var x="g"; (function(){ var x="l"; return eval?.("x")+eval("x")+(0,eval)("x") })()
//// direct, review: parenthesised is direct
var y="g"; (function(){ var y="l"; return (eval)("y") })()
//// direct, review: non string
(function(){ var o={}; return eval(o)===o && eval()===undefined })()
//// direct, review: var hoists past let is an error
(function(){ let a=1; { try { eval("var a=2"); return "no" } catch(e){ return e.name } } })()
//// direct, review: var past inner block let
(function(){ { let b=1; try { eval("var b=2"); return "no" } catch(e){ return e.name } } })()
//// direct, review: catch param allowed
(function(){ try { throw 1 } catch(e){ eval("var e=2"); return e } })()
//// direct, review: catch param outer var undefined
(function(){ try { throw 1 } catch(e){ eval("var e=2") } return typeof e })()
//// direct, review: delete eval var but not local
(function(){ var l=1; eval("var v=2"); return [delete v, typeof v, delete l, l].join() })()
//// direct, review: closure before eval sees var
var q="global"; (function(){ var f=function(){ return q }; var a=f(); eval("var q='local'"); return a+f() })()
//// direct, review: call this undefined
(function(){ eval("var f=function(){'use strict'; return this}"); return f()===undefined })()
//// direct, review: object prototype does not leak
(function(){ eval("var a"); try { return typeof hasOwnProperty + (typeof constructor) } catch(e){ return e.name } })()
//// direct, review: __proto__ var
(function(){ eval("var __proto__=5"); return __proto__ })()
//// direct, review: tdz through eval
(function(){ try { eval("z"); return "no" } catch(e){ var n=e.name } let z=1; return n+eval("z") })()
//// direct, review: tdz in loop eval first iteration
(function(){ var o=[]; for (var i=0;i<2;i++){ try { o.push(eval("w")) } catch(e){ o.push(e.name) } let w=i; o.push(eval("w")) } return o.join() })()
//// direct, review: per iteration closures from eval
(function(){ var fs=[]; for (let i=0;i<3;i++) fs.push(eval("()=>i++")); return fs.map(f=>f()).join()+fs.map(f=>f()).join() })()
//// direct, review: eval let is local
(function(){ eval("let k=1; const m=2; function g(){return k+m}; var h=g()"); return h+typeof k+typeof m+typeof g })()
//// direct, review: strict eval own scope
(function(){ "use strict"; eval("var s=1; function t(){}"); return typeof s+typeof t })()
//// direct, review: use strict inside text
(function(){ eval("'use strict'; var s=1"); return typeof s })()
//// direct, review: arguments and aliasing
(function(a){ eval("a=9; arguments[1]=8"); return arguments[0]+","+arguments[1]+","+arguments.length })(1,2)
//// direct, review: new.target
function NT(){ this.v = eval("new.target===NT") } new NT().v
//// direct, review: new.target at top is error
try { eval("new.target"); "no" } catch(e){ e.name }
//// direct, review: arrow new.target this
function AT(){ return (()=>eval("[new.target===AT, this instanceof AT].join()"))() } var rr; function W2(){ rr=AT.call(this) } new AT(); (function(){ var t; function B(){ t=(()=>eval("new.target===B"))() } new B(); return t })()
//// direct, review: super property
class SA{ m(){return "A"} } class SB extends SA{ m(){ return eval("super.m()")+"B" } } new SB().m()
//// direct, review: super call from eval
class CA{ constructor(v){this.v=v} } class CB extends CA{ constructor(){ eval("super(4)"); this.w=eval("this.v") } } var cb=new CB(); cb.v+cb.w
//// direct, review: super call from eval in arrow twice
class DA{} class DB extends DA{ constructor(){ var f=()=>eval("super()"); f(); try { f() } catch(e){ this.n=e.name } } } new DB().n
//// direct, review: super() eval in method is error
class EA{ m(){ try { eval("super()"); return "no" } catch(e){ return e.name } } } new EA().m()
//// direct, review: private names
class P{ #x=3; g(){ return eval("this.#x") } s(){ eval("this.#x=5"); return this.#x } b(){ try { eval("this.#nope") } catch(e){ return e.name } } } var p=new P(); p.g()+p.s()+p.b()
//// direct, review: private in closure from eval
class P2{ #y=1; f(){ return eval("()=>#y in this && ++this.#y") } } var p2=new P2(), ff=p2.f(); ff(); ff()
//// direct, review: class field eval arguments
class FA{ x=(()=>{ try { return eval("arguments") } catch(e){ return e.name } })() } new FA().x
//// direct, review: class field eval this
class FB{ a=2; b=eval("this.a+1") } new FB().b
//// direct, review: generator eval across yield
function* g1(){ eval("var gv=1"); yield gv; eval("gv++"); yield eval("gv"); } [...g1()].join()
//// direct, review: yield in eval text
function* g2(){ try { eval("yield 1") } catch(e){ return e.name } } g2().next().value
//// direct, review: async eval
var log=[]; (async function(){ eval("var av=1"); await 0; log.push(eval("av+1")); try { eval("await 0") } catch(e){ log.push(e.name) } })(); 0
//@@
log.join()
//// direct, review: default parameter eval scope
(function(a=eval("var pv=1; 2"), b=()=>pv){ var pv="body"; return a+","+b()+","+pv })()
//// direct, review: param eval conflicts
(function(){ try { (function(p, d=eval("var p=1")){})(); return "no" } catch(e){ return e.name } })()
//// direct, review: nested evals
(function(){ var n=1; return eval("var m=2; eval('n+m+eval(\"n+m\")')") })()
//// direct, review: eval in function made by eval
(function(){ var n=10; return eval("(function(){ var z=1; return eval('n+z') })()") })()
//// direct, review: completion values
[eval("1;;;"), eval("{2}"), eval("if(0)1"), eval("var a=3"), eval("4;var b"), eval("do{5;break}while(0)"), eval("6;function f(){}")].join()
//// direct, review: function hoist global deletable
eval("function gf(){return 1} var gv2=1"); [delete gf, delete gv2, typeof gf].join()
//// direct, review: function in block in eval
(function(){ eval("{ function ib(){return 1} }"); return typeof ib })()
//// direct, review: function redeclare overrides local var
(function(){ var fx=1; eval("function fx(){return 2}"); return typeof fx })()
//// direct, review: const assign via eval
(function(){ const c=1; try { eval("c=2") } catch(e){ return e.name+c } })()
//// direct, review: switch scope
(function(){ switch(1){ case 0: let s1; case 1: try { return eval("s1") } catch(e){ return e.name } } })()
//// direct, review: typeof in eval of tdz
(function(){ try { return eval("typeof td") } catch(e){ return e.name } let td })()
//// direct, review: destructuring vars
(function(){ eval("var {a,b:[c]}={a:1,b:[2]}"); return a+c })()
//// direct, review: for var leak
(function(){ eval("for (var fi=0;fi<3;fi++);"); return fi })()
//// direct, review: getter eval on object literal method super unaffected
var o={ get v(){ return eval("this.w") }, w:3 }; o.v
//// direct, review: shadowing order inner block
(function(){ var a="f"; { let a="b"; eval("a='x'"); var r=a } return r+a })()
//// direct, review: inner function own eval var does not leak out
(function(){ function i(){ eval("var iv=1"); return iv } i(); return typeof iv })()
//// direct, review: inner write to eval var
(function(){ eval("var c=0"); function inc(){ c++ } inc(); inc(); return c })()
//// direct, review: global leak when undeclared
(function(){ eval("undecl=4"); })(); undecl
//// direct, review: syntax error catch
(function(){ try { eval("var 1x") } catch(e){ return e instanceof SyntaxError } })()
//// direct, review: return in eval
(function(){ try { eval("return 1") } catch(e){ return e.name } })()
//// direct, review: break in eval
(function(){ for(;;){ try { eval("break") } catch(e){ return e.name } } })()
//// direct, review: gc inside eval
(function(){ var keep="k"+1; eval("var j=[]; for (var i=0;i<30000;i++) j.push({i}); var u='u'+2"); for (var i=0,z=[];i<30000;i++) z.push({i}); return keep+u })()
//// super in eval inside object literal methods
var p = { x: 1, f() { return 'pf' + this.y; }, get g() { return this.y; } }; var o = { __proto__: p, y: 7, m() { return eval('super.x') + eval('super.f()') + eval('super["g"]'); }, n() { return (() => eval('() => super.f()'))()(); }, get q() { return eval('super.g'); }, s() { eval('super.z = 5'); return this.z + ',' + Object.hasOwn(p, 'z'); }, i: function () { try { return eval('super.x'); } catch (e) { return e.name; } } }; [o.m(), o.n(), o.q, o.s(), o.i()].join()
//// super in eval in nested literals and class members
class A { h() { return 'Ah'; } static s() { return 'As'; } } class B extends A { h() { return { __proto__: { h() { return 'inner'; } }, h() { return eval('super.h()'); } }.h() + eval('super.h()'); } static s() { return eval('super.s()') + eval('(() => super.s())()'); } f = eval('super.h()'); static { this.k = eval('super.s()'); } } [new B().h(), B.s(), new B().f, B.k].join()
//// eval at the start of a chain
var a = 1; (function (z) { var a = 2; return [eval('a').toString().length, eval('[a, z]')[1], eval('({ q: a })')?.q, eval('(x) => x + a')(3), eval('a') + eval('z') * eval('a'), eval('a') ? eval('z') : 0, eval('() => () => a')()(), typeof eval('a'), eval?.('a'), (0, eval)('a'), (eval)('a'), eval?.('typeof z')].join(); })(5)
//// eval with spread, extra and no arguments
(function () { var a = 3; return [eval(...['a', 'b']), eval(...[]), eval('a', eval('a = 4')), eval(), eval(5), eval(a), typeof eval({ toString() { return 'a'; } }), eval(new String('a')) instanceof String].join(); })()
//// eval as a tag is not direct
var x = 'g'; (function () { var x = 'l'; var r = eval`x`; return Array.isArray(r) + eval('x'); })()
//// eval in generators and async functions
function* g(a) { var b = 2; eval('var c = a + b'); yield c; for (let i of eval('[1, 2]')) yield eval('i * c'); try { yield eval('a'); } finally { eval('c = 9'); yield c; } } var it = g(1); var r = [it.next().value, it.next().value, it.next().value, it.next().value, it.return(5).value, it.next().value]; r.join()
//// eval in an inlined generator called from an inlined generator
function* a(n) { eval('var q = n'); if (n) yield* a(n - 1); yield eval('q + n'); } [...a(4)].join()
//// eval cannot yield or await
var r = []; for (var f of [function* () { try { eval('yield 1'); } catch (e) { r.push(e.name); } yield 2; }]) r.push(f().next().value); r.join()
//// eval in async functions
var out = []; async function f(a) { eval('var v = a * 2'); await 0; out.push(v, eval('a')); try { eval('await 1'); } catch (e) { out.push(e.name); } return eval('v + a'); } f(3).then(x => out.push(x)); out
//// eval with labels, else-if chains and conditionals
(function (n) { var r = []; a: b: for (;;) { if (eval('n') == 0) break a; else if (eval('n--') == 2) { r.push('two'); continue b; } else if (n) r.push(eval('let t = n; t')); else r.push(n ? 1 : eval('n') ? 2 : eval('"z" + n')); } return r.join() + eval('l1: l2: { 5; break l1; }'); })(4)
//// eval in parameter defaults with TDZ
var r = []; function f(a = eval('b'), b = 1) { return a; } try { f(); } catch (e) { r.push(e.name); } r.push(f(2)); function g(a, b = eval('a + 1'), c = eval('var d = 5; b + d')) { return [a, b, c, typeof d].join('/'); } r.push(g(1)); function h(a = eval('var a = 1')) { } try { h(); } catch (e) { r.push(e.name); } var k = (a = eval('var z = 3; 1'), b = z) => a + b; r.push(k()); r.join()
//// eval sees private names, new.target and home objects of arrows
class C { #p = 4; m() { return eval('this.#p') + eval('(() => this.#p)()') + eval('#p in this'); } static n(o) { return eval('o?.#p'); } constructor() { this.t = eval('new.target === C'); } } var c = new C; var r = []; try { eval('c.#p'); } catch (e) { r.push(e.name); } try { eval('new.target'); } catch (e) { r.push(e.name); } [c.m(), C.n(c), C.n(null), c.t].concat(r).join()
//// super() through eval
class A { constructor(x) { this.x = x; } } class B extends A { f = this.x + 1; constructor(d) { if (d) eval('super(d)'); else (() => eval('super(8)'))(); this.g = eval('this.f'); } } class D extends A { constructor() { eval('super(1)'); try { eval('super(2)'); } catch (e) { this.e = e.name; } } } var r = []; try { (function () { eval('super()'); })(); } catch (e) { r.push(e.name); } [new B(3).g, new B(0).g, new D().e, new D().x].concat(r).join()
//// variables that eval adds shadow and are deleted
var v = 'G'; function f(s, t) { var r = [typeof v]; eval(s); r.push(v); (() => { r.push(v); eval(t); r.push(v); })(); r.push(delete v, v); return r.join('/'); } [f('var v = 1', 'v = 2'), f('', 'var v = 3'), f('"use strict"; var v = 1', 'let v = 4'), v].join()
//// calls of a function that eval added
var o = []; function f() { eval('function h() { "use strict"; return this === undefined; } var ob = { m() { return this === ob; } }'); return [h(), ob.m(), (0, ob.m)(), h?.(), ob?.m?.()].join(); } f()
//// eval in heads of loops and closures over them
(function () { var fs = []; for (let i = eval('0'); eval('i < 3'); eval('i++')) fs.push(eval('() => i')); for (const k in eval('({ a: 1, b: 2 })')) fs.push(() => eval('k')); for (var [q = eval('7')] of [[], [1]]) fs.push(eval('(q => () => q)')(q)); return fs.map(f => f()).join(); })()
//// eval of a long concatenated text
var s = ''; for (var i = 0; i < 500; i++) s += 'x' + ' += ' + i + ';'; (function () { var x = 0; return eval(s) + eval('"' + 'ab'.repeat(3000) + '"').length + eval('x' + ' + ' + '1'); })()
//// eval replaced, renamed and passed on
var e2 = eval, w = 1; (function () { var w = 2; var r = [e2('w'), [eval][0]('w'), eval.call(null, 'w'), ['w'].map(eval)[0], Reflect.apply(eval, null, ['w']), (function () { var eval = x => x + '!'; return eval('w'); })(), new Proxy(eval, {})('w')]; try { new eval('1'); } catch (e) { r.push(e.name); } return r.join() + eval.length + eval.name; })()
//// functions in blocks within eval
(function () { var r = []; eval('{ function q() { return 1; } } r.push(typeof q)'); eval('if (1) function z() { return 2; } r.push(z())'); r.push(typeof q, typeof z); eval('"use strict"; { function y() {} }'); r.push(typeof y); eval('switch (1) { case 1: function sw() {} }'); r.push(typeof sw); return r.join(); })()
//// eval errors do not leave anything behind
var r = []; (function () { let a = 1; for (var s of ['var a', 'var b = 1; let b', 'function a() {}', '{ var a }', 'let c = c', 'a = ', 'break', 'return 1', 'continue', 'const k', 'arguments = 1; arguments']) { try { r.push(eval(s)); } catch (e) { r.push(e.name); } } r.push(typeof b, typeof c); })(); r.join()
//// eval in field initializers
class A { a = 1; b = eval('this.a + 1'); c = eval('() => this.b')(); d = (() => { try { return eval('arguments'); } catch (e) { return e.name; } })(); [eval('"k" + 1')] = eval('2'); static s = eval('this.name'); } var a = new A; [a.b, a.c, a.d, a.k1, A.s].join()
//// arguments object and eval
function f(a, b) { eval('a = 9; arguments[1] = 8'); return [arguments[0], b, eval('arguments.length'), (() => eval('arguments[0]'))()].join(); } function g(a) { 'use strict'; eval('a = 9'); return arguments[0] + eval('arguments.length'); } [f(1, 2), g(3)].join()
//// iterator helpers, typed arrays and regular expressions inside eval
(function () { var k = 3; return [eval('[1, 2, 3].values().map(x => x * k).toArray()'), eval('new Float16Array([k, 1.5]).join()'), eval('/a{2}/.exec("caab").index + k'), eval('`${k}${eval("k + 1")}`'), eval('String.raw`\\n${k}`')].join('|'); })()
//// eval: errors in a function whose name a later one takes
var r = []; for (var t of ['function b() { let x; var x } function b() {}', 'function b(a) { let a } function b() {}', '"use strict"; function b() { let x; var x } function b() {}', 'function b() { return 1 } function b() { return 2 } b()']) { try { r.push((0, eval)(t)); } catch (e) { r.push(e.name); } try { r.push(eval(t)); } catch (e) { r.push(e.name); } try { r.push((function () { return eval(t); })()); } catch (e) { r.push(e.name); } } r.join()
//// eval: the last of three functions with one name, and what the scope keeps
(function () { eval('function p() { return 1 } function q() { return p() } function p() { return 2 } var p; function p() { return 3 }'); return [p(), q(), delete p, typeof p].join(); })()
//// eval: new.target in a text inside a text, inside blocks, arrows and functions
var r = []; function t(f) { try { r.push(String(f())); } catch (e) { r.push(e.name); } } { let q = 1; t(() => eval("eval('new.target')")); t(() => { let x = 1; return eval("typeof eval('typeof new.target')"); }); t(() => eval("(() => { let z = 2; return eval('eval(\"new.target\")') })()")); t(function () { let x = 1; return eval("eval('new.target')"); }); t(function () { return new (function () { let x = 1; this.r = eval("{ let k = 1; (() => eval('typeof new.target'))() }"); })().r; }); class A { f = eval("eval('new.target')"); } t(() => new A().f); t(() => eval("function g() { return eval('new.target') }; g()")); } r.join()
//// eval: a function expression named arguments
[(function arguments() { return eval('typeof arguments'); })(), (function arguments() { return typeof arguments + arguments.length; })(1), (function* arguments() { yield eval('typeof arguments'); })().next().value, (function arguments() { return (() => eval('typeof arguments'))(); })(), (function arguments() { return (() => typeof arguments)(); })(), (function arguments() { let arguments = 3; return arguments; })(), typeof (function arguments() { return this; })].join()
//// eval: private names in a class heritage are those outside
class O { #p = 'o'; m() { var t = this; class C extends (this.r = (function () { return eval('t.#p'); })() + t.#p, Object) { #p = 'i'; q(x) { return x.#p + eval('x.#p'); } } return this.r + new C().q(new C()); } } new O().m()
//// eval: a private name of the class itself in its heritage
var r = []; for (var t of ['class C extends (function () { return eval("#p in {}") }(), Object) { #p }', 'class C extends (x => x.#p, Object) { #p }']) try { r.push(typeof (0, eval)(t)); } catch (e) { r.push(e.name); } r.join()
//// eval: computed names of fields, functions and classes
var k = 'key'; var c = eval("new (class { [k] = function () {}; [k + 1] = class {}; [k + 2] = class { static name = 'own'; }; [k + 3] = () => eval('this.' + k + '.name'); static [k] = class { static n = this.name; }; })()"); [c.key.name, c.key1.name, c.key2.name, c.key3(), c.constructor.key.n].join()
//// eval: fields with evals and computed names
class A { ['a' + 1] = eval('() => {}'); ['b'] = eval('(class {})'); ['c' + 1] = (eval('1'), function () {}); } var a = new A(); [a.a1.name, a.b.name, a.c1.name].join('|')
