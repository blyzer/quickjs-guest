//// header note
// Object.fromEntries over any iterable, new.target in arrow functions, delete of a super property, and
// parameter defaults that read themselves or a later parameter, compared with QuickJS.
//// fromEntries: a Map and a Set of pairs
JSON.stringify([Object.fromEntries(new Map([['a', 1], ['b', 2]])), Object.fromEntries(new Set([['x', 1], ['y', 2]])), Object.fromEntries([])])
//// fromEntries: a generator and an iterator
function* g() { yield ['a', 1]; yield ['b', 2]; } JSON.stringify([Object.fromEntries(g()), Object.fromEntries([['k', 'v']].values()), Object.fromEntries(new Map([[1, 'one']]))])
//// fromEntries: keys are converted once, symbols and later wins
var s = Symbol('s'); var o = Object.fromEntries([[s, 1], ['a', 1], ['a', 2], [1, 'n'], [{toString() { return 'obj'; }}, 3]]); [Object.getOwnPropertyNames(o).join(), o.a, o[s], o.obj].join()
//// fromEntries: argument checks
var r = []; [undefined, null, 1, true, {}, 'ab', Symbol()].forEach(function (a) { try { r.push(JSON.stringify(Object.fromEntries(a))); } catch (e) { r.push(e.name); } }); r.join()
//// fromEntries: an entry that is not an object closes the iterator
var l = []; var it = {[Symbol.iterator]() { return {next() { return {done: false, value: 5}; }, return() { l.push('closed'); return {}; }}; }}; try { Object.fromEntries(it); } catch (e) { l.push(e.name); } l.join()
//// fromEntries: a throwing key conversion closes the iterator
var l = []; var it = {[Symbol.iterator]() { return {next() { return {done: false, value: [{toString() { throw new Error('key'); }}, 1]}; }, return() { l.push('closed'); return {}; }}; }}; try { Object.fromEntries(it); } catch (e) { l.push(e.message); } l.join()
//// fromEntries: entries are read in order, key before value
var l = []; var e = {get 0() { l.push('k'); return 'a'; }, get 1() { l.push('v'); return 1; }}; Object.fromEntries([e, e]); l.join()
//// fromEntries: an entry that is a string is not an object
var r = []; try { Object.fromEntries(['ab']); } catch (e) { r.push(e.name); } r.join()
//// fromEntries: the result is an ordinary object
var o = Object.fromEntries([['__proto__', 5], ['a', 1]]); [Object.getPrototypeOf(o) === Object.prototype, Object.getOwnPropertyDescriptor(o, '__proto__').value, Object.getOwnPropertyDescriptor(o, 'a').writable].join()
//// new.target: arrows
function F() { return (() => new.target)(); } function G() { return (() => () => new.target)()(); } [new F() === F, F() === undefined, new G() === G, Reflect.construct(F, [], Object) === Object].join()
//// new.target: classes
class A { constructor() { this.t = (() => new.target)(); } } class B extends A { constructor() { super(); this.u = (() => new.target)(); } } var c = new B(); [c.t === B, c.u === B, new A().t === A].join()
//// new.target: in an arrow before super
class A { constructor() {} } class B extends A { constructor() { var f = () => new.target; var t = f(); super(); this.t = t; } } new B().t === B
//// new.target: methods and getters
var o = {m() { return (() => new.target)(); }, get g() { return (() => new.target)(); }}; [o.m(), o.g].join()
//// new.target: a function that returns the arrow
function F() { return () => new.target; } var f = new F(); var h = F(); [typeof f, f === F, h() === undefined].join()
//// new.target: async and generator
async function af() { return (() => new.target)(); } function* gf() { yield (() => new.target)(); } var r = []; af().then(function (v) { r.push(String(v)); }); r.push(String(gf().next().value)); r.join()
//// delete super: the error, and when this is read
class A { m() { var r = []; try { delete super.x; r.push('no'); } catch (e) { r.push(e.name); } try { delete super[(r.push('key'), 'y')]; } catch (e) { r.push(e.name); } return r.join(); } } new A().m()
//// delete super: this unbound in a derived constructor
var r = []; class A {} class B extends A { constructor() { try { delete super.x; } catch (e) { r.push(e.name); } super(); } } new B(); r.join()
//// delete super: static and object-literal-free
var r = []; class A { static m() { try { delete super.x; } catch (e) { r.push(e.name); } } } A.m(); r.join()
//// params: a default reading a later parameter
var r = []; function t(f) { try { r.push(String(f())); } catch (e) { r.push(e.name); } } t(function () { return (function (a = b, b) { return a; })(); }); t(function () { return (function (a = b, b) { return a; })(1); }); t(function () { return (function (a = b, b = 2) { return a; })(); }); r.join()
//// params: a default reading itself
var r = []; function t(f) { try { r.push(String(f())); } catch (e) { r.push(e.name); } } t(function () { return (function (a = a) { return a; })(); }); t(function () { return (function (a = a) { return a; })(4); }); t(function () { return (function (a, b = b) { return b; })(1); }); r.join()
//// params: earlier parameters stay readable
var r = []; function t(f) { try { r.push(String(f())); } catch (e) { r.push(e.name); } } t(function () { return (function (a, b = a, c = a + b) { return c; })(5); }); t(function () { return (function (a = 1, b = a + 1, c = b + 1) { return c; })(); }); r.join()
//// params: a closure reads a later parameter after it is set
var r = []; function t(f) { try { r.push(String(f())); } catch (e) { r.push(e.name); } } t(function () { return (function (a = () => b, b = 2) { return a(); })(); }); t(function () { return (function (a = (() => b)(), b = 2) { return a; })(); }); r.join()
//// params: patterns
var r = []; function t(f) { try { r.push(String(f())); } catch (e) { r.push(e.name); } } t(function () { return (function ([x = y, y] = []) { return x; })(); }); t(function () { return (function ([x = 1, y = x] = []) { return y; })(); }); t(function () { return (function ({a = b, b} = {}) { return a; })(); }); t(function () { return (function (a = b, {b} = {b: 7}) { return a; })(); }); t(function () { return (function (a, {b = a} = {}) { return b; })(3); }); r.join()
//// params: rest parameters
var r = []; function t(f) { try { r.push(String(f())); } catch (e) { r.push(e.name); } } t(function () { return (function (a = rest, ...rest) { return a; })(); }); t(function () { return (function (a = 1, ...rest) { return rest.length + a; })(undefined, 1, 2); }); t(function () { return (function (a, ...[x = a]) { return x; })(8); }); r.join()
//// params: arrows and methods
var r = []; function t(f) { try { r.push(String(f())); } catch (e) { r.push(e.name); } } t(function () { return ((a = b, b = 1) => a)(); }); t(function () { return ((a, b = a) => b)(6); }); t(function () { return ({m(a = b, b) { return a; }}).m(); }); t(function () { return (class { static m(a = b, b) { return a; } }).m(); }); r.join()
//// params: the body sees the parameters, var redeclares them
var r = []; function t(f) { try { r.push(String(f())); } catch (e) { r.push(e.name); } } t(function () { return (function (a = b, b) { var b; return b; })(1, 2); }); t(function () { return (function (a = 1, b = a) { var a; return a + ':' + b; })(); }); t(function () { return (function (a = 1, b = a + 1) { function a() {} return typeof a; })(); }); r.join()
//// params: arguments and length
var r = []; function t(f) { try { r.push(String(f())); } catch (e) { r.push(e.name); } } t(function () { return (function (a = arguments.length, b) { return a; })(undefined, 1); }); t(function () { return (function (a = b, b) {}).length; }); r.join()
//// params: generators and async
var r = []; function t(f) { try { r.push(String(f())); } catch (e) { r.push(e.name); } } t(function () { return (function* (a = b, b) { yield a; })().next().value; }); t(function () { return (function* (a, b = a) { yield b; })(4).next().value; }); async function af(a = b, b) { return a; } af().catch(function (e) { r.push('async:' + e.name); }); r.join()
//// params: a call in the default sees the earlier parameter
var r = []; function t(f) { try { r.push(String(f())); } catch (e) { r.push(e.name); } } function id(x) { return x; } t(function () { return (function (a = 1, b = id(a), c = id(d), d = 4) { return b; })(); }); t(function () { return (function (a, b = id(c), c = 3) { return b; })(); }); r.join()
//// names: a parenthesized name does not name a function or class assigned to it
var f, r = []; (f) = function () {}; r.push(f.name); (f) = class {}; r.push(f.name); ((f)) = () => 1; r.push(f.name); (f) &&= function () {}; r.push(f.name); f = null; (f) ??= function () {}; r.push(f.name); f = 0; (f) ||= () => 1; r.push(f.name); (f) = (function () {}); r.push(f.name); (f) = function g() {}; r.push(f.name); (f) = class { static name = 'q' }; r.push(f.name); f = (function () {}); r.push(f.name); r.join()
//// names: the same where an eval could add the name
(function () { var r = []; eval(''); (nn) = function () {}; r.push(nn.name); nn = null; (nn) ??= class {}; r.push(nn.name); nn = () => 1; r.push(nn.name); return r.join(); })()
//// yield before a template or a private name
class A { #x = 1; *g() { yield `a`; yield`b${1}`; yield #x in this; } } [...new A().g()].join()
//// functions of one name in a block
var r = []; for (var t of ['"use strict"; { function a() {} function a() {} } 1', '{ async function a() {} function a() {} } 1', '{ function* a() {} function* a() {} } 1', 'switch (1) { case 1: function a() {} case 2: async function a() {} } 1', '{ function a() { return 1; } function a() { return 2; } a(); }', 'function a() {} async function a() {} 1', '"use strict"; function a() {} function a() { return 3; } a()']) try { r.push((0, eval)(t)); } catch (e) { r.push(e.name); } r.join()
//// yield before a variable named of
var of = 3; [(function* () { yield of; })().next().value, (function* () { yield `${yield of}`; })().next().value, (function* () { for (var x of yield of); })().next().value].join()
//// a name declared twice in the head of a loop
var r = []; for (var t of ['for (let a = 1, b, a = 2; ;) break', 'for (const a = 1, a = 2; ;) break', 'for (let [a] = [1], { a } = {}; ;) break', 'for (var a = 1, a = 2; ;) break', 'for (let a = 1, b = 2; ;) break', '() => { for (let a, a; ;); }']) try { (0, eval)(t); r.push('ok'); } catch (e) { r.push(e.name); } r.join()
