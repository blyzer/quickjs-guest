//// header note
// Array.fromAsync, compared with QuickJS: sync and async iterables, array-likes, the map function and
// its awaiting, `this` as the constructor, closing on errors, and the order of reads. Each case collects
// into `log` and the step after the jobs have run reads it.
//// fromAsync: shape
var d = Object.getOwnPropertyDescriptor(Array, 'fromAsync'); var log = [d.writable, d.enumerable, d.configurable, Array.fromAsync.length, Array.fromAsync.name, typeof Array.fromAsync.prototype, Object.getPrototypeOf(Array.fromAsync) === Function.prototype]; try { new Array.fromAsync([]); } catch (e) { log.push(e.name); } log.join()
//@@
1
//// fromAsync: returns a promise, always
var log = []; var p = Array.fromAsync([1]); log.push(p instanceof Promise); log.push(Object.getPrototypeOf(Array.fromAsync(null)) === Promise.prototype); Array.fromAsync(null).catch(function (e) { log.push(e.name); }); log.join()
//@@
log.join()
//// fromAsync: a sync iterable awaits each value
var log = []; Array.fromAsync([1, Promise.resolve(2), new Promise(function (r) { r(3); }), 4]).then(function (a) { log.push(a.join()); });
//@@
log.join()
//// fromAsync: a string and a Set and a Map and a generator
var log = []; function* g() { yield 1; yield Promise.resolve(2); } Promise.all([Array.fromAsync('ab'), Array.fromAsync(new Set([1, 2])), Array.fromAsync(new Map([[1, 2]])), Array.fromAsync(g())]).then(function (r) { log.push(r.map(function (x) { return JSON.stringify(x); }).join('|')); });
//@@
log.join()
//// fromAsync: an async iterable
var log = []; async function* g() { yield 1; yield Promise.resolve(2); yield 3; } Array.fromAsync(g()).then(function (a) { log.push(a.join()); });
//@@
log.join()
//// fromAsync: an object with only Symbol.asyncIterator
var log = []; var o = {[Symbol.asyncIterator]() { var i = 0; return {next() { return Promise.resolve(i < 3 ? {done: false, value: i++} : {done: true}); }}; }}; Array.fromAsync(o).then(function (a) { log.push(a.join()); });
//@@
log.join()
//// fromAsync: the async iterator wins over the sync one
var log = []; var o = {[Symbol.iterator]() { log.push('sync'); return [][Symbol.iterator](); }, [Symbol.asyncIterator]() { log.push('async'); return {next() { return {done: true}; }}; }}; Array.fromAsync(o).then(function (a) { log.push(a.length); });
//@@
log.join()
//// fromAsync: an array-like
var log = []; Array.fromAsync({length: 3, 0: 'a', 1: Promise.resolve('b'), 2: 'c'}).then(function (a) { log.push(a.join()); });
//@@
log.join()
//// fromAsync: a number, a boolean and a symbol are array-likes of length 0
var log = []; Promise.all([Array.fromAsync(5), Array.fromAsync(true), Array.fromAsync(Symbol())]).then(function (r) { log.push(r.map(function (x) { return x.length; }).join()); });
//@@
log.join()
//// fromAsync: null and undefined reject with TypeError
var log = []; Array.fromAsync(null).catch(function (e) { log.push('n:' + e.name); }); Array.fromAsync(undefined).catch(function (e) { log.push('u:' + e.name); }); Array.fromAsync().catch(function (e) { log.push('0:' + e.name); });
//@@
log.join()
//// fromAsync: a map function
var log = []; Array.fromAsync([1, 2, 3], function (x, i) { return x * 10 + i; }).then(function (a) { log.push(a.join()); });
//@@
log.join()
//// fromAsync: a map function that returns promises
var log = []; Array.fromAsync([1, 2], function (x) { return Promise.resolve(x + 100); }).then(function (a) { log.push(a.join()); });
//@@
log.join()
//// fromAsync: thisArg reaches the map function
var log = []; Array.fromAsync([1], function () { return this.k; }, {k: 'T'}).then(function (a) { log.push(a.join()); });
//@@
log.join()
//// fromAsync: a map function over an array-like
var log = []; Array.fromAsync({length: 2, 0: 5, 1: 6}, function (x, i) { return [x, i].join(':'); }).then(function (a) { log.push(a.join()); });
//@@
log.join()
//// fromAsync: a map function that is not callable rejects
var log = []; [1, null, 'f', {}].forEach(function (m) { Array.fromAsync([1], m).then(function () { log.push('ok'); }, function (e) { log.push(e.name); }); });
//@@
log.join()
//// fromAsync: a map function that throws closes the iterator
var log = []; var it = {[Symbol.asyncIterator]() { return {next() { log.push('next'); return {done: false, value: 1}; }, return() { log.push('return'); return {}; }}; }}; Array.fromAsync(it, function () { throw new Error('boom'); }).catch(function (e) { log.push(e.message); });
//@@
log.join()
//// fromAsync: a map function whose promise rejects closes the iterator
var log = []; var it = {[Symbol.asyncIterator]() { return {next() { return {done: false, value: 1}; }, return() { log.push('return'); return {}; }}; }}; Array.fromAsync(it, function () { return Promise.reject(new Error('rej')); }).catch(function (e) { log.push(e.message); });
//@@
log.join()
//// fromAsync: this as a constructor (iterable and array-like)
var log = []; function C() { this.made = arguments.length; } Promise.all([Array.fromAsync.call(C, [1, 2]), Array.fromAsync.call(C, {length: 2, 0: 'a', 1: 'b'})]).then(function (r) { log.push(r.map(function (x) { return [x instanceof C, x.made, x.length, x[0]].join(':'); }).join('|')); });
//@@
log.join()
//// fromAsync: a subclass
var log = []; class A extends Array {} A.fromAsync([1, 2]).then(function (a) { log.push([a instanceof A, a.length].join()); });
//@@
log.join()
//// fromAsync: a result property that cannot be defined closes the iterator
var log = []; function C() { Object.defineProperty(this, '0', {value: 1, writable: false, configurable: false}); } var it = {[Symbol.asyncIterator]() { return {next() { return {done: false, value: 1}; }, return() { log.push('return'); return {}; }}; }}; Array.fromAsync.call(C, it).catch(function (e) { log.push(e.name); });
//@@
log.join()
//// fromAsync: the length of the result is set at the end
var log = []; function C() {} Array.fromAsync.call(C, [7, 8, 9]).then(function (a) { log.push(a.length); });
//@@
log.join()
//// fromAsync: reads happen in order
var log = []; var o = {get [Symbol.asyncIterator]() { log.push('get async'); return undefined; }, get [Symbol.iterator]() { log.push('get sync'); return function () { log.push('call sync'); return [][Symbol.iterator](); }; }}; Array.fromAsync(o).then(function () { log.push('done'); });
//@@
log.join()
//// fromAsync: a method that is not callable rejects
var log = []; Array.fromAsync({[Symbol.asyncIterator]: 1}).catch(function (e) { log.push('a:' + e.name); }); Array.fromAsync({[Symbol.iterator]: 'x'}).catch(function (e) { log.push('s:' + e.name); });
//@@
log.join()
//// fromAsync: null for a method falls through
var log = []; Array.fromAsync({[Symbol.asyncIterator]: null, [Symbol.iterator]: null, length: 1, 0: 'z'}).then(function (a) { log.push(a.join()); });
//@@
log.join()
//// fromAsync: replacing globals does not change it
var log = []; var P = Promise, A = Array, S = Symbol; Promise = function () { throw 1; }; Reflect = undefined; Array.fromAsync([1, 2]).then(function (a) { log.push(a.join()); }); Promise = P;
//@@
log.join()
//// fromAsync: interleaving of two calls
var log = []; function* g(n) { for (var i = 0; i < 3; i++) yield n + i; } Array.fromAsync(g('a')).then(function (a) { log.push(a.join()); }); Array.fromAsync(g('b')).then(function (a) { log.push(a.join()); }); Promise.resolve().then(function () { log.push('tick'); });
//@@
log.join()
//// fromAsync: collection while a call is pending
var log = []; var big = []; for (var i = 0; i < 200; i++) big.push({n: i, s: 'x'.repeat(40)}); Array.fromAsync(big, function (x) { var junk = []; for (var j = 0; j < 20; j++) junk.push({j: j}); return x.n; }).then(function (a) { log.push(a.length + ':' + a[199]); });
//@@
log.join()
//// fromAsync: an array-like with length 0 or a string length
var log = []; Array.fromAsync({length: 0}).then(function (a) { log.push('0:' + a.length); }); Array.fromAsync({length: 'x'}).then(function (a) { log.push('x:' + a.length); });
//@@
log.join()
//// fromAsync: this that is not a constructor makes an array
var log = []; Array.fromAsync.call(undefined, [1]).then(function (a) { log.push('u:' + Array.isArray(a)); }); Array.fromAsync.call(5, [1]).then(function (a) { log.push('5:' + Array.isArray(a)); });
//@@
log.join()
//// fromAsync: a bound constructor is a constructor
var log = []; Array.fromAsync.call(function () {}.bind(), [1]).then(function (a) { log.push('bound:' + Array.isArray(a)); });
//@@
log.join()
