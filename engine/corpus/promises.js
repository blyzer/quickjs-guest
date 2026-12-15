//// header note
// Promises and the job queue, compared with QuickJS. QuickJS renders a script's value before its jobs
// run, so a case that needs them to have run is split at a line `//@@`: the steps run one after another
// in one session, the jobs of each finishing before the next starts, and the last step's value is compared.
//// promises: shape: constructor and prototype
var d = Object.getOwnPropertyDescriptor; var r = [typeof Promise, Promise.length, Promise.name, Promise.prototype.then.length, Promise.prototype.catch.length, Promise.prototype.finally.length, Promise.all.length, Promise.resolve.length, Promise.withResolvers.length, Object.prototype.toString.call(Promise.resolve(1)), Promise.prototype[Symbol.toStringTag], d(Promise, 'prototype').writable, d(Promise, Symbol.species).get.name, Promise[Symbol.species] === Promise, Object.getPrototypeOf(Promise.prototype) === Object.prototype, Promise.prototype.constructor === Promise]; r.join()
//@@
1
//// promises: constructor: errors
var r = []; try { Promise(function () {}); } catch (e) { r.push(e.name); } try { new Promise(); } catch (e) { r.push(e.name); } try { new Promise(1); } catch (e) { r.push(e.name); } var p = new Promise(function () { throw new RangeError('x'); }); var q; p.catch(function (e) { r.push(e.name); }); r.join()
//@@
1
//// promises: constructor: the executor runs at once, resolving twice is ignored
var log = []; var p = new Promise(function (res, rej) { log.push('a'); res(1); res(2); rej(3); log.push('b'); }); p.then(function (v) { log.push('v' + v); }); log.push('c');
//@@
log.join()
//// promises: resolving functions: length, name, not constructors
var log = []; var res, rej; new Promise(function (a, b) { res = a; rej = b; }); log.push(res.length, res.name === '', rej.length, Object.prototype.hasOwnProperty.call(res, 'prototype')); try { new res(); } catch (e) { log.push(e.name); }
//@@
log.join()
//// promises: then: order of reactions on one promise
var log = []; var p = Promise.resolve(); p.then(function () { log.push(1); }); p.then(function () { log.push(2); }); p.then(function () { log.push(3); }); log.push(0);
//@@
log.join()
//// promises: then: non-callable arguments pass the value through
var log = []; Promise.resolve(4).then(1, 2).then(function (v) { log.push('v' + v); }); Promise.reject(5).then(1, 2).catch(function (e) { log.push('e' + e); });
//@@
log.join()
//// promises: then: a returned promise takes two extra ticks
var log = []; Promise.resolve().then(function () { log.push('a1'); return Promise.resolve(); }).then(function () { log.push('a2'); }); Promise.resolve().then(function () { log.push('b1'); }).then(function () { log.push('b2'); }).then(function () { log.push('b3'); }).then(function () { log.push('b4'); });
//@@
log.join()
//// promises: then: a thrown error rejects the derived promise
var log = []; Promise.resolve().then(function () { throw new TypeError('t'); }).then(function () { log.push('no'); }, function (e) { log.push(e.name); });
//@@
log.join()
//// promises: resolve: a thenable is adopted in a later job
var log = []; var th = { then: function (r) { log.push('then called'); r('done'); } }; Promise.resolve(th).then(function (v) { log.push(v); }); log.push('sync');
//@@
log.join()
//// promises: resolve: a throwing then getter rejects
var log = []; var th = { get then() { throw new Error('g'); } }; Promise.resolve(th).catch(function (e) { log.push(e.message); });
//@@
log.join()
//// promises: resolve: self resolution is a TypeError
var log = []; var res; var p = new Promise(function (r) { res = r; }); res(p); p.catch(function (e) { log.push(e.name); });
//@@
log.join()
//// promises: resolve: a promise of the same constructor is returned as it is
var p = Promise.resolve(1); var r = [Promise.resolve(p) === p]; class P extends Promise {} r.push(P.resolve(p) === p, P.resolve(1) instanceof P, Promise.resolve(1) instanceof P); log = []; log.join.call(r)
//@@
1
//// promises: reject: does not unwrap
var log = []; var p = Promise.resolve(1); Promise.reject(p).catch(function (e) { log.push(e === p); });
//@@
log.join()
//// promises: catch: invokes then through the property
var log = []; var o = { then: function (a, b) { log.push(a === undefined, typeof b); return 'r'; } }; log.push(Promise.prototype.catch.call(o, function () {}));
//@@
log.join()
//// promises: finally: passes the value and the reason through
var log = []; Promise.resolve(1).finally(function () { log.push('f1'); return 99; }).then(function (v) { log.push('v' + v); }); Promise.reject(2).finally(function () { log.push('f2'); }).catch(function (e) { log.push('e' + e); });
//@@
log.join()
//// promises: finally: a throw or a rejection in the callback wins
var log = []; Promise.resolve(1).finally(function () { throw 'x'; }).catch(function (e) { log.push('c' + e); }); Promise.resolve(1).finally(function () { return Promise.reject('y'); }).catch(function (e) { log.push('d' + e); });
//@@
log.join()
//// promises: finally: a non-callable is passed to then as it is
var log = []; var o = { then: function (a, b) { log.push(a === 5, b === 5); }, constructor: Promise }; Promise.prototype.finally.call(o, 5); log.join()
//@@
1
//// promises: species: then builds the derived promise with the subclass
var log = []; class P extends Promise { static get [Symbol.species]() { log.push('species'); return Promise; } } var p = P.resolve(1); var q = p.then(function () {}); log.push(q instanceof P, q instanceof Promise);
//@@
log.join()
//// promises: subclass: construct and then keep the class
var log = []; class P extends Promise { constructor(f) { super(f); log.push('ctor'); } } var p = new P(function (r) { r(1); }); log.push(p instanceof P); var q = p.then(function (v) { log.push('v' + v); }); log.push(q instanceof P, Object.getPrototypeOf(q) === P.prototype);
//@@
log.join()
//// promises: capability: a constructor whose executor is called twice
var log = []; function C(ex) { ex(function () {}, function () {}); ex(function () {}, function () {}); } try { Promise.resolve.call(C, 1); } catch (e) { log.push(e.name); } try { Promise.resolve.call(function () {}, 1); } catch (e) { log.push(e.name); } try { Promise.resolve.call(1, 1); } catch (e) { log.push(e.name); }
//@@
log.join()
//// promises: all: values in order, empty, non-promises
var log = []; Promise.all([]).then(function (v) { log.push('e' + v.length); }); Promise.all([3, new Promise(function (r) { setTimeoutLike = r; r(1); }), Promise.resolve(2)]).then(function (v) { log.push(v.join('')); }); var setTimeoutLike;
//@@
log.join()
//// promises: all: the first rejection wins
var log = []; Promise.all([Promise.resolve(1), Promise.reject('no'), Promise.reject('late')]).catch(function (e) { log.push(e); });
//@@
log.join()
//// promises: all: a non-iterable rejects, it does not throw
var log = []; Promise.all(5).catch(function (e) { log.push(e.name); }); Promise.all().catch(function (e) { log.push(e.name); });
//@@
log.join()
//// promises: all: calls resolve through this and closes the iterator on error
var log = []; var closed = 0; var it = { [Symbol.iterator]: function () { return { next: function () { return { value: 1, done: false }; }, return: function () { closed++; return {}; } }; } }; var C = function (ex) { return new Promise(ex); }; C.resolve = function () { throw new Error('boom'); }; Promise.all.call(C, it).catch(function (e) { log.push(e.message, closed); });
//@@
log.join()
//// promises: all: resolve is read once, before iterating
var log = []; var C = function (ex) { return new Promise(ex); }; var n = 0; Object.defineProperty(C, 'resolve', { get: function () { n++; return function (x) { return Promise.resolve(x); }; } }); Promise.all.call(C, [1, 2, 3]).then(function () { log.push(n); });
//@@
log.join()
//// promises: allSettled: fulfilled and rejected records
var log = []; Promise.allSettled([1, Promise.reject(2), Promise.resolve(3)]).then(function (r) { log.push(JSON.stringify(r)); }); Promise.allSettled([]).then(function (r) { log.push(r.length); });
//@@
log.join()
//// promises: any: first fulfilment, and the AggregateError
var log = []; Promise.any([Promise.reject(1), 2, Promise.reject(3)]).then(function (v) { log.push('v' + v); }); Promise.any([Promise.reject(1), Promise.reject(2)]).catch(function (e) { log.push(e instanceof AggregateError, e.name, e.errors.join(), e.message === '', Object.prototype.hasOwnProperty.call(e, 'message')); }); Promise.any([]).catch(function (e) { log.push(e.errors.length); });
//@@
log.join()
//// promises: race: first to settle, empty stays pending
var log = []; Promise.race([new Promise(function () {}), Promise.reject('r'), Promise.resolve('x')]).catch(function (e) { log.push(e); }); Promise.race([]).then(function () { log.push('never'); });
//@@
log.join()
//// promises: withResolvers: shape and use
var log = []; var w = Promise.withResolvers(); log.push(Object.keys(w).join(), w.promise instanceof Promise, typeof w.resolve, typeof w.reject); w.promise.then(function (v) { log.push('v' + v); }); w.resolve(7); w.resolve(8);
//@@
log.join()
//// promises: try: sync result and sync throw
var log = []; Promise.try(function (a, b) { return a + b; }, 1, 2).then(function (v) { log.push('v' + v); }); Promise.try(function () { throw 'e'; }).catch(function (e) { log.push('c' + e); }); log.push('sync');
//@@
log.join()
//// promises: AggregateError: constructor
var e = new AggregateError([1, 2], 'm', { cause: 'c' }); var d = Object.getOwnPropertyDescriptor; var r = [AggregateError.length, AggregateError.name, e.message, e.cause, e.errors.join(), d(e, 'errors').enumerable, d(e, 'errors').writable, Object.getPrototypeOf(AggregateError) === Error, Object.getPrototypeOf(AggregateError.prototype) === Error.prototype, AggregateError.prototype.name, Object.prototype.toString.call(e), AggregateError([3]).errors.length, e instanceof Error]; try { new AggregateError(); } catch (x) { r.push(x.name); } r.join()
//@@
1
//// promises: jobs: ordering with a generator-free microtask chain
var log = []; function tick(n) { if (n < 5) Promise.resolve().then(function () { log.push(n); tick(n + 1); }); } tick(0); Promise.resolve().then(function () { log.push('x'); });
//@@
log.join()
//// promises: jobs: a job that throws does not stop the others
var log = []; Promise.resolve().then(function () { throw 1; }); Promise.resolve().then(function () { log.push('ok'); });
//@@
log.join()
//// promises: jobs: a promise resolved inside a then of itself chains
var log = []; var p = Promise.resolve(1); p.then(function (v) { return p; }).then(function (v) { log.push('v' + v); });
//@@
log.join()
//// promises: handlers: this is undefined (sloppy: global)
var log = []; Promise.resolve().then(function () { 'use strict'; log.push(this === undefined); });
//@@
log.join()
//// promises: then on a non-promise throws
var log = []; try { Promise.prototype.then.call({}, function () {}); } catch (e) { log.push(e.name); } try { Promise.prototype.then.call(1); } catch (e) { log.push(e.name); }
//@@
log.join()
//// promises: thenable job: a throwing then rejects, after resolve it is ignored
var log = []; Promise.resolve({ then: function (r) { r(1); throw 2; } }).then(function (v) { log.push('v' + v); }); Promise.resolve({ then: function () { throw 3; } }).catch(function (e) { log.push('e' + e); });
//@@
log.join()
//// promises: memory: many pending reactions
var log = []; var p = new Promise(function () {}); for (var i = 0; i < 2000; i++) p.then(function () {}); log.push(i);
//@@
log.join()
