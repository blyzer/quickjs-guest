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
//// for: a function in the declaration keeps the first copy of the variables
var f = [], r = []; for (let i = 0, g = () => i++; i < 3; i++) { r.push(g()); f.push(g, () => i); } r.join() + ';' + f.map(h => h()).join()
//// for: the same with eval, a pattern and const
var f, r = []; for (let i = 0, s = eval('f = () => i'); i < 3; i++); r.push(f()); for (let { a, b = f = () => a } = { a: 1 }; a < 4; a++); r.push(f()); for (const a = 7, g = f = () => a; ;) break; r.push(f()); r.join()
//// for: a function in the declaration, left by continue and break
var r = [], f; o: for (let a = 0; a < 2; a++) for (let i = 0, g = f = () => i; i < 5; i++) { if (i == 1) continue; if (i == 3) continue o; r.push(g(), i); } r.join() + f()
//// a parenthesized assignment is no pattern element
var a, b, r = []; for (var t of ['[(a = 1)] = []', '({ x: (a = 1) } = {})', '[([a] = 1)] = [1]', '[[(a = 1)]] = [[]]', 'for ([(a = 1)] of []);', '[(a = 1), b] = []', '({ x: (a = 1), } = {})', '[...(a = 1)] = []', '[((a = 1))] = []', '([(a = 1)]) => 1', '[(a) = 1] = []; a', '[a = (1)] = []; a', '[(a) = (2)] = []; a', '[b = (a = 3)] = []; a + b', '({ x: (a) = (b = 4) } = {}); a + b', '[(a = 5), 2].join()', '({ x: (a = 6) }).x', '((a = 7), 1) + a', 'String([(a = 8)])']) try { r.push((0, eval)(t)); } catch (e) { r.push(e.name); } r.join()
//// super[key] = value: the key is converted after the value is known
var log = []; class A { set x(v) { log.push(v); } get x() { return 1; } } class B extends A { m() { var k = { toString() { log.push('key'); return 'x'; } }; super[k] = (log.push('value'), 5); [super[k]] = [(log.push('list'), 7)]; for (super[k] of [8]); super[k] += (log.push('add'), 1); super[k]++; super[k] ??= 4; } } new B().m(); log.join()
//// a function named arguments in a block of an arrow function
function f() { return [(() => { var t = typeof arguments; { function arguments() {} } return t + typeof arguments; })(), (() => { var g = () => typeof arguments, t = g(); { function arguments() {} } return t + g(); })(), (() => { { function arguments() {} } return typeof eval('arguments'); })(), ((arguments) => { { function arguments() {} } return typeof arguments; })(1), typeof arguments].join(); } f()
//// array-likes: elements past the last index
var o = { length: 2 ** 53 - 1, 9007199254740990: 'z', 9007199254740988: 'p' }, r = []; r.push([].lastIndexOf.call(o, 'z'), [].at.call(o, -1), [].includes.call(o, 'z', -2), [].indexOf.call(o, 'p', -4), [].slice.call(o, -3).join(), [].findLastIndex.call(o, x => x == 'p')); [].copyWithin.call(o, -4, -3, -1); r.push(o[9007199254740987]); [].fill.call(o, 7, -1); r.push(o[9007199254740990], [].pop.call(o), o.length); r.join()
//// array-likes: push, unshift and splice around the limits
var r = []; var o = { length: 2 ** 32 - 1 }; r.push([].push.call(o, 1, 2, 3), Object.keys(o)); var a = []; a.length = 2 ** 32 - 1; try { a.push(1, 2); } catch (e) { r.push(e.name, a.length, a[4294967295], a[4294967296]); } for (var m of ['push', 'unshift']) try { [][m].call({ length: 2 ** 53 - 1 }, 1); } catch (e) { r.push(e.name); } o = { length: 2 ** 53 - 1, 9007199254740989: 'x' }; r.push([].splice.call(o, 2 ** 53 - 3, 2), Object.keys(o)); r.join()
//// super[key] = value without a prototype: the key is not asked for its text
var r = [], K = { toString() { r.push('key'); return 'x'; } }; var o = { __proto__: null, a() { super[K] = 1; }, b() { [super[K]] = [1]; }, c() { for (super[K] of [1]); }, d() { super.y = 1; }, e() { super[1n] = 1; } }; for (var m of ['a', 'b', 'c', 'd', 'e']) try { o[m](); } catch (e) { r.push(e.name); } r.join()
//// sealing a proxy does not ask for descriptors, freezing it does
var log = [], h = {}; for (let t of ['getOwnPropertyDescriptor', 'defineProperty', 'ownKeys', 'preventExtensions']) h[t] = (...a) => { log.push(t[0] + (a[1] === undefined ? '' : String(a[1]))); return Reflect[t](...a); }; var s = Symbol('s'); Object.seal(new Proxy([1], h)); log.push('|'); Object.freeze(new Proxy({ a: 1, get b() { return 2; }, [s]: 3 }, h)); log.push('|'); var o = Object.seal({ a: 1, get b() { return 2; } }); [log.join(), Object.isSealed(o), Object.isFrozen(o), Object.getOwnPropertyDescriptor(o, 'a').writable].join()
//// array methods on objects that hold, inherit or compute their elements
var r = [], P = { 1: 'p', get 3() { return 'g' + this.n; } }; var o = { __proto__: P, length: 6, n: 7, 0: 'a', get 2() { return 'c' + this.n; }, 5: undefined }; r.push([].map.call(o, (x, i) => i + String(x)).join(), [].indexOf.call(o, 'g7'), [].filter.call(o, () => true).length, [].reduce.call(o, (a, x) => a + x)); var q = { length: 4, 0: 1, 1: 2, 2: 3, 3: 4 }; [].forEach.call(q, (x, i) => { delete q[i + 1]; r.push(x); }); r.push([].concat.call('ab', Object.assign([], { 2: 'z' })).length, [].map.call('xy', c => c + c).join()); r.join('|')
