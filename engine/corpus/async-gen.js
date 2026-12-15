//// header note
// Async generators and `for await`, compared with QuickJS. See promises.js for the `//@@` steps.
//// async-gen: basic: next walks the body, awaits inside
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
async function* g(n) { for (var i = 0; i < n; i++) { var x = await i; yield x * 2; } return 'end'; } var it = g(3); rec(it.next()); rec(it.next()); rec(it.next()); rec(it.next()); rec(it.next());
//@@
log.join('|')
//// async-gen: shape: prototypes, tags, constructor, descriptors
var log = []; async function* g() {} var AGF = Object.getPrototypeOf(g); var AGP = AGF.prototype; var it = g(); log.push(typeof g, g.length, g.name, Object.getPrototypeOf(it) === g.prototype, Object.getPrototypeOf(g.prototype) === AGP, AGF[Symbol.toStringTag], AGP[Symbol.toStringTag], AGP.constructor === AGF, Object.prototype.toString.call(it), g.hasOwnProperty('prototype'), g.prototype.hasOwnProperty('constructor'), typeof it[Symbol.asyncIterator], it[Symbol.asyncIterator]() === it, Object.getPrototypeOf(AGP) === Object.getPrototypeOf(Object.getPrototypeOf(async function* () {}.prototype)), typeof AGP.next, AGP.next.length, AGP.return.length, AGP.throw.length); try { new g(); } catch (e) { log.push(e.name); }
//@@
log.join('|')
//// async-gen: queue: several calls before the first settles keep their order
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
async function* g() { log.push('start'); var a = yield 1; log.push('got ' + a); var b = yield 2; log.push('got ' + b); return 3; } var it = g(); rec(it.next('x')); rec(it.next('a')); rec(it.next('b')); rec(it.next('c')); log.push('sync');
//@@
log.join('|')
//// async-gen: throw at the start finishes the generator
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
var ran = false; async function* g() { ran = true; yield 1; } var it = g(); rec(it.throw(new RangeError('t'))); rec(it.next()); log.push(ran);
//@@
log.join('|')
//// async-gen: return at the start finishes the generator and awaits the value
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
var ran = false; async function* g() { ran = true; yield 1; } var it = g(); rec(it.return(Promise.resolve('v'))); log.push(ran);
//@@
log.join('|')
//// async-gen: return of a rejected promise on a finished generator rejects
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
async function* g() {} var it = g(); it.next().then(function () { rec(it.return(Promise.reject(new TypeError('x')))); });
//@@
log.join('|')
//// async-gen: throw while suspended at a yield is catchable
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
async function* g() { try { yield 1; } catch (e) { log.push('caught ' + e); yield 'after'; } } var it = g(); rec(it.next()); rec(it.throw('boom')); rec(it.next());
//@@
log.join('|')
//// async-gen: return while suspended runs finally and awaits its value
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
async function* g() { try { yield 1; } finally { log.push('fin'); await null; log.push('fin2'); } } var it = g(); rec(it.next()); rec(it.return('r')); rec(it.next());
//@@
log.join('|')
//// async-gen: return in finally overrides
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
async function* g() { try { yield 1; } finally { return 'over'; } } var it = g(); rec(it.next()); rec(it.return('r'));
//@@
log.join('|')
//// async-gen: yield awaits its operand
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
async function* g() { var a = yield Promise.resolve(5); var b = yield new Promise(function (r) { r('late'); }); } var it = g(); rec(it.next()); rec(it.next()); rec(it.next());
//@@
log.join('|')
//// async-gen: yield of a rejected promise throws into the body
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
async function* g() { try { yield Promise.reject('no'); } catch (e) { log.push('c:' + e); yield 'recovered'; } } var it = g(); rec(it.next()); rec(it.next());
//@@
log.join('|')
//// async-gen: return awaits its operand
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
async function* g() { return Promise.resolve('x'); } async function* h() { return Promise.reject('bad'); } rec(g().next()); rec(h().next());
//@@
log.join('|')
//// async-gen: a thrown error rejects the call and finishes
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
async function* g() { yield 1; throw new RangeError('x'); } var it = g(); rec(it.next()); rec(it.next()); rec(it.next());
//@@
log.join('|')
//// async-gen: parameters: a throwing default throws at the call
var log = []; var r; function bad() { throw new RangeError('d'); } async function* g(a = bad()) {} try { g(); r = 'no throw'; } catch (e) { r = e.name; } log.push(r);
//@@
log.join('|')
//// async-gen: this and arguments
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
var o = { v: 4, async *m() { yield this.v; yield arguments.length; } }; var it = o.m(1, 2, 3); rec(it.next()); rec(it.next());
//@@
log.join('|')
//// async-gen: methods: object, class, static, computed
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
var k = 'dyn'; var o = { async *a() { yield 'a'; }, async *[k]() { yield 'd'; } }; class C { async *m() { yield 'm'; } static async *s() { yield 's'; } async *'q r'() { yield 'q'; } } var c = new C(); rec(o.a().next()); rec(o.dyn().next()); rec(c.m().next()); rec(C.s().next()); rec(c['q r']().next()); log.push(o.a.hasOwnProperty('prototype'), C.prototype.m.hasOwnProperty('prototype'));
//@@
log.join('|')
//// async-gen: methods: super in an async generator method
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
class A { m() { return 'A.m'; } } class B extends A { async *g() { yield super.m(); } } rec(new B().g().next());
//@@
log.join('|')
//// async-gen: next on a non-generator rejects with TypeError
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
var AGP = Object.getPrototypeOf(async function* () {}.prototype); rec(AGP.next.call({})); rec(AGP.return.call(1)); rec(AGP.throw.call(undefined)); function* sg() {} rec(AGP.next.call(sg())); var r = AGP.next.call({}); log.push(r instanceof Promise);
//@@
log.join('|')
//// async-gen: a re-entrant next inside the body queues
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
var it; async function* g() { var p = it.next(); log.push('inner called'); yield 1; yield 2; } it = g(); rec(it.next()); rec(it.next());
//@@
log.join('|')
//// async-gen: await order against then-ticks
var log = []; async function* g() { log.push('a'); await 0; log.push('b'); yield 1; log.push('c'); } var it = g(); it.next().then(function () { log.push('n1'); }); Promise.resolve().then(function () { log.push('p1'); }).then(function () { log.push('p2'); }).then(function () { log.push('p3'); });
//@@
log.join('|')
//// async-gen: for await: over an async generator
var log = []; async function* g() { yield 1; yield 2; yield 3; } async function f() { for await (var x of g()) { log.push(x); } log.push('done'); } f();
//@@
log.join('|')
//// async-gen: for await: over a sync array, awaiting promises
var log = []; async function f() { for await (var x of [1, Promise.resolve(2), 3]) { log.push(x); } log.push('done'); } f();
//@@
log.join('|')
//// async-gen: for await: over a sync generator and a string
var log = []; function* sg() { yield 'a'; yield Promise.resolve('b'); } async function f() { for await (var x of sg()) log.push(x); for await (var y of 'xy') log.push(y); } f();
//@@
log.join('|')
//// async-gen: for await: break closes the async iterator and awaits return
var log = []; var it = { i: 0, [Symbol.asyncIterator]() { return this; }, next() { log.push('next'); return Promise.resolve({ value: this.i++, done: false }); }, return() { log.push('return'); return Promise.resolve({}); } }; async function f() { for await (var x of it) { log.push('v' + x); if (x === 1) break; } log.push('after'); } f();
//@@
log.join('|')
//// async-gen: for await: a throw in the body closes and rethrows
var log = []; var it = { [Symbol.asyncIterator]() { return this; }, next() { return Promise.resolve({ value: 1, done: false }); }, return() { log.push('return'); return Promise.reject('ignored'); } }; async function f() { try { for await (var x of it) { throw 'body'; } } catch (e) { log.push('caught ' + e); } } f();
//@@
log.join('|')
//// async-gen: for await: return in the body closes
var log = []; var it = { [Symbol.asyncIterator]() { return this; }, next() { return { value: 1, done: false }; }, return() { log.push('return'); return {}; } }; async function f() { for await (var x of it) { return 'r'; } } f().then(function (v) { log.push(v); });
//@@
log.join('|')
//// async-gen: for await: continue and labels
var log = []; async function* g() { yield 1; yield 2; yield 3; } async function f() { outer: for (var i = 0; i < 2; i++) { for await (var x of g()) { if (x === 2) continue; if (x === 3) continue outer; log.push(i + ':' + x); } } } f();
//@@
log.join('|')
//// async-gen: for await: destructuring and let bindings with closures
var log = []; async function* g() { yield [1, 2]; yield [3, 4]; } async function f() { var fns = []; for await (let [a, b] of g()) { fns.push(function () { return a + b; }); } log.push(fns.map(function (h) { return h(); }).join()); } f();
//@@
log.join('|')
//// async-gen: for await: a non-object result is a TypeError
var log = []; var it = { [Symbol.asyncIterator]() { return this; }, next() { return Promise.resolve(1); } }; async function f() { try { for await (var x of it) {} } catch (e) { log.push(e.name); } } f();
//@@
log.join('|')
//// async-gen: for await: return() giving a non-object is a TypeError on break
var log = []; var it = { [Symbol.asyncIterator]() { return this; }, next() { return { value: 1, done: false }; }, return() { return 1; } }; async function f() { try { for await (var x of it) { break; } } catch (e) { log.push(e.name); } } f();
//@@
log.join('|')
//// async-gen: for await: not iterable is a TypeError
var log = []; async function f() { try { for await (var x of 5) {} } catch (e) { log.push(e.name); } try { for await (var y of undefined) {} } catch (e) { log.push(e.name); } } f();
//@@
log.join('|')
//// async-gen: for await: sync iterator with a rejecting value is closed
var log = []; var sync = { [Symbol.iterator]() { return this; }, next() { return { value: Promise.reject('rv'), done: false }; }, return() { log.push('sync return'); return {}; } }; async function f() { try { for await (var x of sync) {} } catch (e) { log.push('caught ' + e); } } f();
//@@
log.join('|')
//// async-gen: for await: break over a sync iterator calls its return
var log = []; var sync = { [Symbol.iterator]() { return this; }, next() { return { value: 1, done: false }; }, return() { log.push('sync return'); return {}; } }; async function f() { for await (var x of sync) { break; } log.push('out'); } f();
//@@
log.join('|')
//// async-gen: for await is not allowed outside async functions
var r = []; ['function f() { for await (var x of y) ; }', 'async function f() { for await (var x in y) ; }', 'async function f() { for await (;;) ; }', 'async function f() { for await (x of y, z) ; }'].forEach(function (s) { try { new Function(s); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//@@
1
//// async-gen: for await in an async arrow and async method
var log = []; var f = async () => { for await (var x of [1, 2]) log.push(x); }; var o = { async m() { for await (var x of [3]) log.push(x); } }; f().then(function () { return o.m(); });
//@@
log.join('|')
//// async-gen: async generator calling an async generator with for await
var log = []; async function* inner() { yield 1; yield 2; } async function* outer() { for await (var x of inner()) { yield x * 10; } } async function f() { for await (var y of outer()) log.push(y); } f();
//@@
log.join('|')
//// async-gen: yield and await in the same expressions
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
async function* g() { var a = (await 1) + (yield 2); log.push('a=' + a); var b = [await 3, yield 4]; log.push(b.join()); } var it = g(); rec(it.next()); rec(it.next(10)); rec(it.next(20)); rec(it.next());
//@@
log.join('|')
//// async-gen: memory: many generators and requests
var log = []; async function* g(i) { yield i; } var ps = []; for (var i = 0; i < 500; i++) ps.push(g(i).next()); Promise.all(ps).then(function (v) { log.push(v.length, v[499].value); });
//@@
log.join('|')
//// async-gen: yield*: over an async generator, with its return value
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
async function* inner() { var a = yield 1; log.push('inner got ' + a); yield 2; return 'ret'; } async function* outer() { var r = yield* inner(); log.push('r=' + r); yield 3; } var it = outer(); rec(it.next('x')); rec(it.next('a')); rec(it.next('b')); rec(it.next('c')); rec(it.next('d'));
//@@
log.join('|')
//// async-gen: yield*: over a sync array and a sync generator
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
function* sg() { yield 'a'; yield Promise.resolve('b'); return 'sr'; } async function* outer() { yield* [1, Promise.resolve(2)]; var r = yield* sg(); log.push('r=' + r); } var it = outer(); for (var i = 0; i < 6; i++) rec(it.next());
//@@
log.join('|')
//// async-gen: yield*: over a string
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
async function* outer() { yield* 'ab'; } var it = outer(); rec(it.next()); rec(it.next()); rec(it.next());
//@@
log.join('|')
//// async-gen: yield*: throw is forwarded to the delegate
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
var inner = { [Symbol.asyncIterator]() { return this; }, next() { return { value: 'n', done: false }; }, throw(e) { log.push('inner throw ' + e); return { value: 'after-throw', done: false }; } }; async function* outer() { yield* inner; } var it = outer(); rec(it.next()); rec(it.throw('boom')); rec(it.next());
//@@
log.join('|')
//// async-gen: yield*: a delegate that finishes on throw ends the delegation
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
var inner = { [Symbol.asyncIterator]() { return this; }, next() { return { value: 'n', done: false }; }, throw(e) { return { value: 'fin:' + e, done: true }; } }; async function* outer() { var r = yield* inner; log.push('r=' + r); yield 'next'; } var it = outer(); rec(it.next()); rec(it.throw('t')); rec(it.next());
//@@
log.join('|')
//// async-gen: yield*: throw without a throw method closes the delegate and throws TypeError
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
var inner = { [Symbol.asyncIterator]() { return this; }, next() { return { value: 1, done: false }; }, return() { log.push('closed'); return {}; } }; async function* outer() { try { yield* inner; } catch (e) { log.push(e.name); } } var it = outer(); rec(it.next()); rec(it.throw('t')); rec(it.next());
//@@
log.join('|')
//// async-gen: yield*: return is forwarded and a done delegate returns
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
var inner = { [Symbol.asyncIterator]() { return this; }, next() { return { value: 1, done: false }; }, return(v) { log.push('inner return ' + v); return { value: 'rv', done: true }; } }; async function* outer() { try { yield* inner; } finally { log.push('outer finally'); } } var it = outer(); rec(it.next()); rec(it.return('x')); rec(it.next());
//@@
log.join('|')
//// async-gen: yield*: a delegate that stays not done on return keeps yielding
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
var inner = { [Symbol.asyncIterator]() { return this; }, next() { return { value: 1, done: false }; }, return(v) { return { value: 'still', done: false }; } }; async function* outer() { yield* inner; } var it = outer(); rec(it.next()); rec(it.return('x')); rec(it.next());
//@@
log.join('|')
//// async-gen: yield*: return without a return method awaits the value
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
var inner = { [Symbol.asyncIterator]() { return this; }, next() { return { value: 1, done: false }; } }; async function* outer() { try { yield* inner; } finally { log.push('fin'); } } var it = outer(); rec(it.next()); rec(it.return(Promise.resolve('pv')));
//@@
log.join('|')
//// async-gen: yield*: a non-object result is a TypeError
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
var inner = { [Symbol.asyncIterator]() { return this; }, next() { return 1; } }; async function* outer() { yield* inner; } rec(outer().next());
//@@
log.join('|')
//// async-gen: yield*: not iterable is a TypeError
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
async function* outer() { yield* 5; } rec(outer().next());
//@@
log.join('|')
//// async-gen: yield*: nested delegation
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
async function* a() { yield 'a1'; yield 'a2'; } async function* b() { yield* a(); yield 'b1'; } async function* c() { yield* b(); yield 'c1'; } async function f() { for await (var x of c()) log.push(x); } f();
//@@
log.join('|')
//// async-gen: yield*: values from the delegate are not awaited again
var log = []; function J(r) { return JSON.stringify(r); }
function rec(p) { return p.then(function (r) { log.push(J(r)); }, function (e) { log.push('rej:' + (e && e.name || e)); }); }
var thenable = { then(r) { log.push('then called'); r('resolved'); } }; var inner = { [Symbol.asyncIterator]() { return this; }, next() { return { value: thenable, done: false }; } }; async function* outer() { yield* inner; } outer().next().then(function (r) { log.push(typeof r.value + ':' + (r.value === thenable)); });
//@@
log.join('|')
//// async-gen: yield*: await order against then-ticks
var log = []; async function* inner() { yield 1; } async function* outer() { yield* inner(); } outer().next().then(function () { log.push('n'); }); Promise.resolve().then(function () { log.push('p1'); }).then(function () { log.push('p2'); }).then(function () { log.push('p3'); }).then(function () { log.push('p4'); }).then(function () { log.push('p5'); });
//@@
log.join('|')
