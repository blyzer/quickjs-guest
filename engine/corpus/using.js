//// order, and the ways out of a block
var log = []; function R(n, t) { return { [Symbol.dispose]() { log.push(n); if (t) throw n; } }; }
{ using a = R('a'), b = R('b'); log.push('body'); }
(function () { using a = R('f'); return log.push('ret'); })();
out: { using a = R('br'); break out; }
for (var i = 0; i < 3; i++) { using a = R('it' + i); if (i === 1) continue; log.push(i); }
log.join()
//// the value of return is taken before anything is disposed
(function () { var v = 1; using a = { [Symbol.dispose]() { v = 2; } }; return v; })()
//// return inside try and finally around using
var log = []; function R(n) { return { [Symbol.dispose]() { log.push(n); } }; }
var r = (function () { try { using a = R('a'); try { using b = R('b'); return 'r'; } finally { log.push('f1'); } } finally { log.push('f2'); } })(); log.push(r); log.join()
//// for-of, for and nested loops
var log = []; function R(n) { return { n, [Symbol.dispose]() { log.push('-' + n); } }; }
outer: for (using x of [R('a'), R('b'), R('c')]) { for (using y of [R(x.n + 1), R(x.n + 2)]) { log.push(y.n); if (y.n === 'a2') continue outer; if (y.n === 'b1') break outer; } }
for (using i = R('i'), k = R('k'); log.length < 14;) log.push('l');
log.join()
//// break in for-of disposes, then closes the iterator
var log = []; var it = { [Symbol.iterator]() { return { next() { return { done: false, value: { [Symbol.dispose]() { log.push('d'); throw 'x'; } } }; }, return() { log.push('ret'); return {}; } }; } };
try { for (using x of it) { break; } } catch (e) { log.push(e); } log.join()
//// errors are suppressed in a chain
var out = []; function T(n) { return { [Symbol.dispose]() { throw n; } }; }
try { using a = T(1), b = T(2), c = T(3); throw 0; } catch (e) { for (; e instanceof SuppressedError; e = e.suppressed) out.push(e.error); out.push(e); }
try { using a = T(1); } catch (e) { out.push(e); }
try { using a = T(1), b = T(2); } catch (e) { out.push(e.error, e.suppressed, Object.getOwnPropertyNames(e).join('|'), e.message === ''); } out.join()
//// an error from a return is not lost
(function () { try { return (function () { using a = { [Symbol.dispose]() { throw 'd'; } }; return 1; })(); } catch (e) { return 'caught ' + e; } })()
//// null and undefined are nothing
var n = 0; { using a = null, b = undefined; n++; } n
//// what cannot be disposed
[1, 'a', true, Symbol(), 1n, {}, { [Symbol.dispose]: null }, { [Symbol.dispose]: 1 }, function () {}].map(function (v) { try { using a = v; return 'ok'; } catch (e) { return e.name; } }).join()
//// a failed declaration disposes the ones before it
var log = []; try { using a = { [Symbol.dispose]() { log.push('a'); } }, b = {}; log.push('no'); } catch (e) { log.push(e.name); } log.join()
//// the method is read once, at the declaration
var log = []; { using a = { get [Symbol.dispose]() { log.push('get'); return function () { log.push(this === a0); }; } }; var a0 = a; log.push('body'); } log.join()
//// constant, with a dead zone
var out = []; try { (function () { using a = null; a = 1; })(); } catch (e) { out.push(e.name); } try { (function () { b; using b = null; })(); } catch (e) { out.push(e.name); } out.join()
//// names of functions
(function () { Function.prototype[Symbol.dispose] = function () {}; using f = function () {}, g = () => 1, h = class {}; delete Function.prototype[Symbol.dispose]; return [f.name, g.name, h.name].join(); })()
//// captured by closures, for each turn
var fs = []; for (using x of [1, 2, 3].map(function (i) { return { i, [Symbol.dispose]() { this.i += 10; } }; })) fs.push(function () { return x.i; }); fs.map(function (f) { return f(); }).join()
//// using is still a name
var using = 5, of = [7]; var r = [using, using + 1]; using
r.push(1); for (using of of) r.push(using); for (using in { k: 1 }) r.push(using); using: { r.push('l'); break using; } r.push((using => using)(3)); r.join()
//// using before a name on the next line
var using = 1, x = 2; { using
x = 3; } [using, x].join()
//// using indexed, called and compared
(function () { var using = [4]; var x = 0; using[x]; var s = using [x]; return [s, using instanceof Array, 0 in using].join(); })()
//// of and let and await as names
(function () { using of = null, async = null, get = null; for (using of = null; ;) break; return [of, async, get].join('|'); })()
//// await as a name
(function () { using await = null; return String(await); })()
//// not at the top of a script
using a = null;
//// not at the top of an indirect eval
try { (0, eval)('using a = null; 1'); } catch (e) { e.name }
//// not in a switch clause
switch (1) { case 1: using a = null; }
//// a block in a switch clause may
var l = 0; switch (1) { case 1: { using a = { [Symbol.dispose]() { l++; } }; } } l
//// no pattern
{ using {a} = null; }
//// no array pattern
{ using [a] = null; }
//// no pattern after a name
{ using a = null, {b} = null; }
//// no initializer
{ using a; }
//// no initializer in for
for (using a;;) break;
//// not in for-in
for (using a in {}) ;
//// not as the body of an if
if (1) using a = null;
//// not under a label
{ l: using a = null; }
//// let is not a name for it
{ using let = null; }
//// declared twice
{ using a = null; let a; }
//// with an escape it is a name
{ \u0075sing a = null; }
//// in a generator: return() disposes
var log = []; function* g() { using a = { [Symbol.dispose]() { log.push('d'); } }; yield 1; log.push('no'); } var i = g(); i.next(); log.push(i.return(9).value); log.push(i.next().done); log.join()
//// in a generator: throw() disposes
var log = []; function* g() { using a = { [Symbol.dispose]() { log.push('d'); throw 'x'; } }; yield 1; } var i = g(); i.next(); try { i.throw('t'); } catch (e) { log.push(e.error, e.suppressed); } log.join()
//// in a static block, an arrow, a method, and a getter
var log = []; function R(n) { return { [Symbol.dispose]() { log.push(n); } }; }
class C { static { using a = R('s'); } m() { using a = R('m'); } get g() { using a = R('g'); return 1; } constructor() { using a = R('c'); } } var c = new C; c.m(); c.g; (() => { using a = R('w'); })(); log.join()
//// a derived constructor
var log = []; class A {} class B extends A { constructor() { using a = { [Symbol.dispose]() { log.push('d'); } }; super(); log.push(this instanceof B); } } new B; log.join()
//// completion values
[eval('{ using a = null; 5; }'), eval('1; { using a = { [Symbol.dispose]() { return 7; } }; }'), eval('for (using a of [null]) { 6; }'), eval('8; for (using a of [null]) { break; }')].join()
//// functions of the block are there before
(function () { { using a = f(); function f() { return null; } } return 'ok'; })()
//// parameters and arguments
(function (a, b = () => c) { using c2 = { [Symbol.dispose]() { arguments0 = 1; } }; return arguments.length + a; var arguments0; })(4)
//// many
var n = 0; (function () { for (var i = 0; i < 300; i++) { using a = { [Symbol.dispose]() { n++; } }, b = { [Symbol.dispose]() { n += 1000; } }; } })(); n
//// await using: turns of the queue
var log = []; async function a() { { await using x = { [Symbol.asyncDispose]() { log.push('d'); } }; log.push('b'); } log.push('after'); }
var p = a(); Promise.resolve().then(() => log.push(1)).then(() => log.push(2)).then(() => log.push(3)).then(() => log.push(4)); var R; p.then(() => log.join())
.then(v => { R = v; }, e => { R = "rejected " + e; });
//@@
R
//// a sync method under await using is not waited for
var log = []; async function a() { { await using x = { [Symbol.dispose]() { log.push('d'); return new Promise(() => {}); } }; } log.push('after'); }
a(); var R; Promise.resolve().then(() => log.push(1)).then(() => log.push(2)).then(() => log.push(3)).then(() => log.push(4)).then(() => log.join())
.then(v => { R = v; }, e => { R = "rejected " + e; });
//@@
R
//// a sync method that throws under await using
async function a() { await using x = { [Symbol.dispose]() { throw 'd'; } }; } var R; a().catch(e => 'caught ' + e)
.then(v => { R = v; }, e => { R = "rejected " + e; });
//@@
R
//// rejections are suppressed in a chain
async function a() { await using x = { async [Symbol.asyncDispose]() { throw 1; } }, y = { async [Symbol.asyncDispose]() { throw 2; } }; throw 3; } var R; a().catch(e => [e.error, e.suppressed.error, e.suppressed.suppressed].join())
.then(v => { R = v; }, e => { R = "rejected " + e; });
//@@
R
//// asyncDispose is asked for first, and dispose only without it
var log = []; var o = new Proxy({}, { get(t, k) { log.push(String(k)); return k === Symbol.dispose ? function () {} : undefined; } }); async function a() { await using x = o; } var R; a().then(() => log.join())
.then(v => { R = v; }, e => { R = "rejected " + e; });
//@@
R
//// return waits for the disposal
var log = []; async function a() { await using x = { async [Symbol.asyncDispose]() { await 0; log.push('d'); } }; return 'r'; } var R; a().then(v => { log.push(v); return log.join(); })
.then(v => { R = v; }, e => { R = "rejected " + e; });
//@@
R
//// for await and for with await using
var log = []; function R(n) { return { async [Symbol.asyncDispose]() { await 0; log.push(n); } }; }
var R; (async () => { for (await using x of [R('a'), R('b')]) log.push('i'); for await (await using x of [R('c')]) log.push('j'); for await (using y of [{ [Symbol.dispose]() { log.push('s'); } }]) log.push('k'); for (await using z = R('z'); ;) { log.push('l'); break; } return log.join(); })()
.then(v => { R = v; }, e => { R = "rejected " + e; });
//@@
R
//// await using of
var R; (async () => { var n = 0; for (await using of of [null, null]) n++; for (await using of of /x/g[Symbol.matchAll]('')) n++; return n; })()
.then(v => { R = v; }, e => { R = "rejected " + e; });
//@@
R
//// await of the name using
var R; (async () => { var using = [Promise.resolve(3)], x = 0; var a = await using[x]; await using
x = 4; return [a, x, await (using, 5)].join(); })()
.then(v => { R = v; }, e => { R = "rejected " + e; });
//@@
R
//// await using is not for a sync function
(function () { await using a = null; })
//// in an async generator
var log = []; async function* g() { await using a = { async [Symbol.asyncDispose]() { log.push('d'); } }; yield 1; yield 2; } var R; (async () => { for await (var x of g()) { log.push(x); break; } return log.join(); })()
.then(v => { R = v; }, e => { R = "rejected " + e; });
//@@
R
//// DisposableStack
var log = [], s = new DisposableStack; log.push(s.disposed, s.use({ v: 1, [Symbol.dispose]() { log.push('u', this.v); } }).v, s.adopt(5, function (v) { log.push('a', v, arguments.length); }), s.defer(function () { log.push('d', arguments.length); }), s.use(null), s.dispose(), s.disposed, s.dispose()); log.join()
//// a disposed stack
var s = new DisposableStack; s.dispose(); ['use', 'adopt', 'defer', 'move'].map(k => { try { s[k](null, () => 1); return 'ok'; } catch (e) { return e.name; } }).join()
//// a stack is not something else
[{}, 1, undefined, new AsyncDisposableStack].map(v => ['use', 'adopt', 'defer', 'move', 'dispose'].map(k => { try { DisposableStack.prototype[k].call(v, null, () => 1); return 'ok'; } catch (e) { return e.name; } }).join()).join(';')
//// move
var log = [], s = new DisposableStack; s.defer(() => log.push('x')); class S extends DisposableStack {} var t = s.move(); log.push(s.disposed, t.disposed, Object.getPrototypeOf(new S().move()) === DisposableStack.prototype); s.dispose(); t.dispose(); log.join()
//// a stack in using, errors in a chain
var s = new DisposableStack; s.defer(() => { throw 1; }); s.defer(() => { throw 2; }); try { using x = s; throw 3; } catch (e) { [e.error.error, e.error.suppressed, e.suppressed].map(String).join() }
//// dispose inside its own disposal
var log = [], s = new DisposableStack; s.defer(() => log.push('a')); s.defer(() => { log.push('b', s.disposed); s.dispose(); try { s.defer(() => 1); } catch (e) { log.push(e.name); } }); s.dispose(); log.join()
//// arguments that are no functions
var s = new DisposableStack; [() => s.defer(1), () => s.adopt(1), () => s.use(1), () => s.use({}), () => DisposableStack()].map(f => { try { f(); return 'ok'; } catch (e) { return e.name; } }).join()
//// AsyncDisposableStack
var log = [], s = new AsyncDisposableStack; s.use(null); s.use({ [Symbol.dispose]() { log.push('s'); } }); s.adopt(4, async v => { await 0; log.push(v); }); s.defer(() => { log.push('d'); throw 'x'; }); var p = s.disposeAsync(); log.push(s.disposed); var R; p.catch(e => { log.push(e); return s.disposeAsync(); }).then(v => { log.push(v); return log.join(); })
.then(v => { R = v; }, e => { R = "rejected " + e; });
//@@
R
//// disposeAsync: turns of the queue
var log = []; var e = new AsyncDisposableStack, n = new AsyncDisposableStack; n.use(null); e.disposeAsync().then(() => log.push('empty')); n.disposeAsync().then(() => log.push('null')); var R; Promise.resolve().then(() => log.push(1)).then(() => log.push(2)).then(() => log.push(3)).then(() => log.join())
.then(v => { R = v; }, e => { R = "rejected " + e; });
//@@
R
//// disposeAsync on something else rejects
var R; Promise.allSettled([{}, new DisposableStack, 1].map(v => AsyncDisposableStack.prototype.disposeAsync.call(v))).then(r => r.map(x => x.status + x.reason.name).join())
.then(v => { R = v; }, e => { R = "rejected " + e; });
//@@
R
//// SuppressedError
var e = SuppressedError(1, 2, { toString() { return 'm'; } }), f = new SuppressedError; [e.name, e.message, e.error, e.suppressed, Reflect.ownKeys(e).filter(k => k !== 'stack').join('|'), Reflect.ownKeys(f).filter(k => k !== 'stack').join('|'), Object.getPrototypeOf(SuppressedError) === Error, SuppressedError.length, String(e), e instanceof Error, Object.prototype.toString.call(e), Object.keys(e).length].join()
//// shapes
[DisposableStack, AsyncDisposableStack].map(C => [C.name, C.length, String(C.prototype), Reflect.ownKeys(C.prototype).map(String).sort().join('|')].join()).join(';')
//// same functions
[DisposableStack.prototype[Symbol.dispose] === DisposableStack.prototype.dispose, AsyncDisposableStack.prototype[Symbol.asyncDispose] === AsyncDisposableStack.prototype.disposeAsync].join()
//// iterators
var log = []; var it = { __proto__: Iterator.prototype, return() { log.push('ret', arguments.length); return 5; } }; { using x = it; } it[Symbol.dispose](); log.push(Iterator.prototype[Symbol.dispose].name); function* g() { try { yield 1; } finally { log.push('f'); } } { using y = g(); y.next(); } log.join()
//// async iterators
var log = []; async function* g() { try { yield 1; } finally { log.push('f'); } } var R; (async () => { { await using y = g(); await y.next(); } var P = Object.getPrototypeOf(Object.getPrototypeOf(g.prototype)); log.push(await P[Symbol.asyncDispose].call({}), await P[Symbol.asyncDispose].call({ return() { return Promise.reject('r'); } }).catch(e => e), await P[Symbol.asyncDispose].call({ return: 1 }).catch(e => e.name)); return log.join(); })()
.then(v => { R = v; }, e => { R = "rejected " + e; });
//@@
R
//// look-ahead past a regular expression in the head of a for
var n = 0; var f = (a = () => { for (using x of /[)]/g[Symbol.matchAll]('')) n++; { using y = /[)}]/ && null; } }) => a(); f(); n
//// look-ahead past await using of
var n = 0; var R; var f = async (a = async () => { for (await using of of /[)]/g[Symbol.matchAll]('')) n++; }) => a();
f().then(v => { R = n; }, e => { R = e.name; });
//@@
R
//// using divided
(function () { var using = 12, g = 2, x = 3; return [using /x/g, using
/x/g].join(); })()
//// look-ahead past the name async
var f = (a = () => { for (using async of /[(]/.x) ; }) => 1, g = (a = async () => { for await (using async of /['(]/.x) ; }) => 2; f() + g()
//// look-ahead past using of
var using, r = []; var f = (a = () => { for (using of /[(]/.x || [1, 2]) r.push(using); }) => a(); f(); r.join()
//// look-ahead past using of with a value
var f = (a = () => { for (using of = /[(]/ && null; ;) break; return 3; }) => a(); f()
