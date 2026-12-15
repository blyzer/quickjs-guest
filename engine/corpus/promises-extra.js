//// basic then ordering
var log = []; Promise.resolve(1).then(function (v) { log.push('a' + v); }); log.push('sync'); Promise.resolve().then(function () { log.push('b'); }); function T(f) { var p = Promise.resolve(); for (var i = 0; i < 40; i++) p = p.then(function () {}); return p.then(f); } T(function () { return log.join(','); })
//// chained
function T(f) { var p = Promise.resolve(); for (var i = 0; i < 40; i++) p = p.then(function () {}); return p.then(f); } var log = []; Promise.resolve(1).then(function (v) { return v + 1; }).then(function (v) { log.push(v); throw 7; }).catch(function (e) { log.push('c' + e); }).finally(function () { log.push('f'); }); T(function () { return log.join(','); })
//// executor throw
function T(f) { var p = Promise.resolve(); for (var i = 0; i < 40; i++) p = p.then(function () {}); return p.then(f); } var r; new Promise(function () { throw new Error('x'); }).catch(function (e) { r = e.message; }); T(function () { return r; })
//// thenable adopts a tick later
function T(f) { var p = Promise.resolve(); for (var i = 0; i < 40; i++) p = p.then(function () {}); return p.then(f); } var log = []; var t = { then: function (res) { log.push('then'); res(5); } }; Promise.resolve(t).then(function (v) { log.push(v); }); log.push('s'); T(function () { return log.join(','); })
//// thenable that throws after resolving
function T(f) { var p = Promise.resolve(); for (var i = 0; i < 40; i++) p = p.then(function () {}); return p.then(f); } var out = []; Promise.resolve({ then: function (res) { res(1); throw 2; } }).then(function (v) { out.push(v); }, function (e) { out.push('e' + e); }); T(function () { return out.join(','); })
//// then getter throws
function T(f) { var p = Promise.resolve(); for (var i = 0; i < 40; i++) p = p.then(function () {}); return p.then(f); } var out; Promise.resolve({ get then() { throw 'g'; } }).then(function () {}, function (e) { out = e; }); T(function () { return out; })
//// all
function T(f) { var p = Promise.resolve(); for (var i = 0; i < 40; i++) p = p.then(function () {}); return p.then(f); } var out; Promise.all([1, Promise.resolve(2), new Promise(function (r) { r(3); })]).then(function (v) { out = v.join('-'); }); T(function () { return out; })
//// all empty
Promise.all([]).then(function (v) { return v.length; })
//// all rejects
Promise.all([1, Promise.reject('no'), 3]).then(function () { return 'ok'; }, function (e) { return 'rej:' + e; })
//// allSettled
Promise.allSettled([1, Promise.reject(2)]).then(function (v) { return v.map(function (x) { return x.status + ':' + (x.value || x.reason); }).join(','); })
//// any
Promise.any([Promise.reject(1), Promise.resolve(9)]).then(function (v) { return v; })
//// any all rejected
Promise.any([Promise.reject(1), Promise.reject(2)]).catch(function (e) { return e.name + ':' + e.errors.join('+') + ':' + (e instanceof Error); })
//// any empty
Promise.any([]).catch(function (e) { return e.constructor === AggregateError && e.errors.length; })
//// race
Promise.race([new Promise(function () {}), Promise.resolve('w')]).then(function (v) { return v; })
//// race empty stays pending, race of values
Promise.race([7, 8])
//// ordering with nested
function T(f) { var p = Promise.resolve(); for (var i = 0; i < 40; i++) p = p.then(function () {}); return p.then(f); } var log = []; Promise.resolve().then(function () { log.push(1); Promise.resolve().then(function () { log.push(3); }); }).then(function () { log.push(2); }); T(function () { return log.join(','); })
//// ordering: returning a promise costs two extra ticks
function T(f) { var p = Promise.resolve(); for (var i = 0; i < 40; i++) p = p.then(function () {}); return p.then(f); } var log = []; Promise.resolve().then(function () { log.push('a1'); return Promise.resolve(); }).then(function () { log.push('a2'); }); Promise.resolve().then(function () { log.push('b1'); }).then(function () { log.push('b2'); }).then(function () { log.push('b3'); }).then(function () { log.push('b4'); }); T(function () { return log.join(','); })
//// self resolve
var res; var p = new Promise(function (r) { res = r; }); var q = p.then(function () { return q; }); res(1); q.catch(function (e) { return e.name; })
//// withResolvers
var o = Promise.withResolvers(); o.resolve(4); o.resolve(5); o.promise
//// shape
[typeof Promise, Promise.length, Promise.name, Object.prototype.toString.call(Promise.resolve()), Promise.prototype.then.length, Promise.all.length, Promise.prototype.catch.length, Promise.prototype.finally.length].join()
//// no new
var r; try { Promise(function () {}); } catch (e) { r = e.name; } r
//// non-callable executor
var r; try { new Promise(1); } catch (e) { r = e.name; } r
//// species subclass
class P2 extends Promise {} var p = P2.resolve(1); (p instanceof P2) + ',' + (p.then(function () {}) instanceof P2) + ',' + (Promise.resolve(p) === p) + ',' + (P2.resolve(p) === p)
//// subclass constructor runs executor
var n = 0; class P3 extends Promise { constructor(ex) { n++; super(ex); } } P3.resolve(1).then(function () {}); n
//// then with non-callable handlers passes through
Promise.resolve(3).then(1, 2).then(function (v) { return v; })
//// reject passes through
Promise.reject(3).then(1, 2).catch(function (e) { return 'c' + e; })
//// finally passes value and reason
function T(f) { var p = Promise.resolve(); for (var i = 0; i < 40; i++) p = p.then(function () {}); return p.then(f); } var out = []; Promise.resolve(1).finally(function () { return 9; }).then(function (v) { out.push(v); }); Promise.reject(2).finally(function () { return 9; }).catch(function (e) { out.push('r' + e); }); T(function () { return out.join(','); })
//// finally throwing replaces
Promise.resolve(1).finally(function () { throw 'boom'; }).catch(function (e) { return e; })
//// finally non-callable
Promise.resolve(5).finally(1).then(function (v) { return v; })
//// resolve function properties
var f; new Promise(function (r, j) { f = [r, j]; }); [f[0].length, f[0].name, f[1].length, typeof f[0].prototype, Object.getOwnPropertyNames(f[0]).join()].join('|')
//// resolve twice
var res, rej; var p = new Promise(function (a, b) { res = a; rej = b; }); res(1); rej(2); res(3); p
//// resolve with a pending promise follows it
var res; var inner = new Promise(function (r) { res = r; }); var outer = Promise.resolve(inner); res('late'); outer
//// jobs run after a plain-value program
var log = []; Promise.resolve().then(function () { log.push('x'); }); log.length
//// error inside then propagates
Promise.resolve().then(function () { null.x; }).catch(function (e) { return e.name; })
//// AggregateError
var e = new AggregateError([1, 2], 'm'); [e.name, e.message, e.errors.length, e instanceof Error, Object.getPrototypeOf(AggregateError) === Error, AggregateError.length, Object.keys(e).length].join()
//// AggregateError without new
var e = AggregateError([3]); [e.errors[0], e instanceof AggregateError].join()
//// species getter
[Promise[Symbol.species] === Promise, Object.getOwnPropertyDescriptor(Promise, Symbol.species).get.name].join()
//// toStringTag
Promise.prototype[Symbol.toStringTag] + ',' + Object.getOwnPropertyDescriptor(Promise.prototype, Symbol.toStringTag).writable
//// all with non-iterable rejects
Promise.all(5).catch(function (e) { return e.name; })
//// all closes iterator when resolve throws
var closed = 0; var it = { [Symbol.iterator]() { return { next() { return { value: 1, done: false }; }, return() { closed++; return {}; } }; } }; var saved = Promise.resolve; Promise.resolve = function () { throw 'x'; }; var p = Promise.all(it); Promise.resolve = saved; p.catch(function (e) { return e + closed; })
//// all with a custom resolve called per element
var seen = []; var saved = Promise.resolve; Promise.resolve = function (x) { seen.push(x); return saved.call(this, x); }; var p = Promise.all([1, 2]); Promise.resolve = saved; p.then(function () { return seen.join(); })
//// promise result of the program is rejected
Promise.reject(new TypeError('bad'))
//// deep chain of thens
var p = Promise.resolve(0); for (var i = 0; i < 2000; i++) p = p.then(function (v) { return v + 1; }); p
//// many pending reactions on one promise
var res; var p = new Promise(function (r) { res = r; }); var n = 0; for (var i = 0; i < 500; i++) p.then(function () { n++; }); res(); p.then(function () { return n; })
//// Promise.try calls the callback at once and wraps a value
var log = []; var p = Promise.try(function (a, b) { log.push('cb ' + a + b); return a + b; }, 1, 2); log.push('after'); p.then(function (v) { log.push('v ' + v); }); log.push(typeof Promise.try); log.join()
//// Promise.try turns a throw into a rejection
var r = []; Promise.try(function () { throw new RangeError('x'); }).then(null, function (e) { r.push(e.name); }); r.push('sync'); r.join()
//// Promise.try does not give back a promise of another constructor as it is
class Sub extends Promise {} var t = Sub.resolve(1); var u = Promise.try(function () { return t; }); [u === t, u instanceof Promise, u instanceof Sub].join()
//// Promise.try on a subclass makes a subclass promise
class Sub2 extends Promise {} var w = Sub2.try(function () { return 5; }); [w instanceof Sub2, w.constructor === Sub2].join()
//// Promise.try follows a thenable
var out = []; Promise.try(function () { return { then: function (f) { f(42); } }; }).then(function (v) { out.push(v); }); out.push('sync'); out.join()
//// Promise.try with a non-callable argument rejects
var q = []; Promise.try(7).then(null, function (e) { q.push(e.name); }); q.push('sync'); q.join()
//// Promise.try on a non-object receiver throws at once
try { Promise.try.call(1, function () {}); 'no' } catch (e) { e.name }
//// Promise.try has length 1 and is not a constructor
var ok = []; ok.push(Promise.try.length); try { new Promise.try(function () {}); ok.push('ctor'); } catch (e) { ok.push(e.name); } ok.join()
