//// map: values, index argument, laziness
var log = []; var it = [10, 20, 30].values().map(function (v, i) { log.push('f' + i); return v + i; }); log.push('made'); var r = it.next(); log.push(r.value, r.done); log.join()
//// filter: predicate, index and order
var log = []; var r = [1, 2, 3, 4, 5].values().filter(function (v, i) { log.push(v + ':' + i); return v % 2 === 0; }).toArray(); log.join() + '|' + r.join()
//// take and drop: counts, zero, infinity, fractions
[[1,2,3,4].values().take(2).toArray().join(), [1,2,3,4].values().drop(2).toArray().join(), [1,2,3].values().take(0).toArray().length, [1,2,3].values().drop(0).toArray().join(), [1,2,3].values().take(Infinity).toArray().join(), [1,2,3].values().drop(Infinity).toArray().length, [1,2,3,4].values().take(2.9).toArray().join(), [1,2,3,4].values().drop(1.5).toArray().join(), [1,2,3,4].values().take(-0.5).toArray().length, [1,2,3].values().take('2').toArray().join(), [1,2,3].values().take(null).toArray().length].join('|')
//// take and drop: invalid limits are RangeErrors
var r = []; [undefined, NaN, -1, -Infinity, 9007199254740992, 1e300].forEach(function (n) { try { [1].values().take(n); r.push('ok'); } catch (e) { r.push(e.name); } try { [1].values().drop(n); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// take and drop: the largest safe integer is accepted
var r = []; try { [1].values().take(9007199254740991).toArray(); r.push('ok'); } catch (e) { r.push(e.name); } try { [1].values().drop(9007199254740991).toArray(); r.push('ok'); } catch (e) { r.push(e.name); } r.join()
//// take closes the underlying iterator once the count is reached
var log = []; var it = { __proto__: Iterator.prototype, i: 0, next() { log.push('next'); return { value: this.i++, done: false }; }, return() { log.push('return'); return {}; } }; var r = it.take(2).toArray(); log.join() + '|' + r.join()
//// take(0) closes without calling next
var log = []; var it = { __proto__: Iterator.prototype, next() { log.push('next'); return { value: 1, done: false }; }, return() { log.push('return'); return {}; } }; var r = it.take(0).toArray(); log.join() + '|' + r.length
//// drop does not read the value of a dropped result
var log = []; var it = { __proto__: Iterator.prototype, n: 0, next() { var n = ++this.n; var self = this; return n > 3 ? { done: true } : { done: false, get value() { log.push('v' + n); return n; } }; } }; var r = it.drop(2).toArray(); log.join() + '|' + r.join()
//// flatMap: flattens iterables and iterators
[[1, 2].values().flatMap(function (v) { return [v, v * 10]; }).toArray().join(), [1, 2].values().flatMap(function (v) { return [v].values(); }).toArray().join(), [1, 2, 3].values().flatMap(function (v) { return v === 2 ? [] : [v]; }).toArray().join()].join('|')
//// flatMap rejects strings and other primitives
var r = []; ['ab', 5, null, undefined, true, Symbol()].forEach(function (x) { try { [1].values().flatMap(function () { return x; }).next(); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// flatMap accepts a boxed string and an object with next
var r = []; try { r.push([1].values().flatMap(function () { return new String('ab'); }).toArray().join('')); } catch (e) { r.push(e.name); } try { r.push([1].values().flatMap(function () { return { next: function () { return { done: true }; } }; }).toArray().length); } catch (e) { r.push(e.name); } r.join('|')
//// flatMap: an iterable with no Symbol.iterator but a next method
var log = []; var inner = { next: function () { log.push('inext'); return { done: true }; } }; [1].values().flatMap(function () { return inner; }).toArray(); log.join()
//// reduce: with and without an initial value, index
var log = []; var a = [1, 2, 3].values().reduce(function (acc, v, i) { log.push(acc + ',' + v + ',' + i); return acc + v; }); var b = [1, 2, 3].values().reduce(function (acc, v, i) { log.push(acc + ',' + v + ',' + i); return acc + v; }, 10); log.join(';') + '|' + a + '|' + b
//// reduce of an empty iterator
var r = []; try { [].values().reduce(function () {}); } catch (e) { r.push(e.name); } r.push([].values().reduce(function () {}, 7)); r.join()
//// toArray and forEach
var log = []; [5, 6].values().forEach(function (v, i) { log.push(v + ':' + i); }); log.join() + '|' + [7, 8].values().toArray().join() + '|' + typeof [1].values().forEach(function () {})
//// some, every, find: results and early close
var log = []; var mk = function () { return { __proto__: Iterator.prototype, i: 0, next() { return { value: ++this.i, done: this.i > 5 }; }, return() { log.push('closed'); return {}; } }; }; [mk().some(function (v) { return v === 2; }), mk().every(function (v) { return v < 2; }), mk().find(function (v) { return v === 3; }), mk().some(function (v) { return v > 9; }), mk().every(function (v) { return v > 0; }), mk().find(function (v) { return v > 9; })].join() + '|' + log.join()
//// callback throws: the underlying iterator is closed, the error goes on
var log = []; var it = { __proto__: Iterator.prototype, next() { return { value: 1, done: false }; }, return() { log.push('return'); return {}; } }; var r = []; ['map', 'filter', 'flatMap', 'forEach', 'some', 'every', 'find'].forEach(function (m) { try { it[m](function () { throw new RangeError('boom'); }).next(); } catch (e) { r.push(m + ':' + e.name); } try { it[m](function () { throw new RangeError('boom'); }); } catch (e) { r.push(m + ':' + e.name); } }); r.join() + '|' + log.length
//// reduce: callback throws closes the iterator
var log = []; var it = { __proto__: Iterator.prototype, i: 0, next() { return { value: ++this.i, done: false }; }, return() { log.push('return'); return {}; } }; try { it.reduce(function () { throw new TypeError('x'); }, 0); } catch (e) { log.push(e.name); } log.join()
//// a failing return does not hide the callback's error
var it = { __proto__: Iterator.prototype, next() { return { value: 1, done: false }; }, return() { throw new SyntaxError('from return'); } }; try { it.map(function () { throw new RangeError('from callback'); }).next(); } catch (e) { e.name }
//// a throwing return is reported when the close is a normal completion
var it = { __proto__: Iterator.prototype, i: 0, next() { return { value: ++this.i, done: false }; }, return() { throw new SyntaxError('from return'); } }; var r = []; try { it.some(function () { return true; }); } catch (e) { r.push(e.name); } try { it.take(1).toArray(); } catch (e) { r.push(e.name); } r.join()
//// return() result must be an object on a normal close
var it = { __proto__: Iterator.prototype, i: 0, next() { return { value: ++this.i, done: false }; }, return() { return 1; } }; var r = []; try { it.find(function () { return true; }); r.push('ok'); } catch (e) { r.push(e.name); } r.join()
//// argument validation closes the underlying iterator and never reads next
var log = []; var it = { __proto__: Iterator.prototype, get next() { log.push('get next'); return function () { return { done: true }; }; }, return() { log.push('return'); return {}; } }; ['map', 'filter', 'flatMap', 'forEach', 'some', 'every', 'find', 'reduce'].forEach(function (m) { try { it[m](); } catch (e) { log.push(m + ':' + e.name); } try { it[m]({}); } catch (e) { log.push(m + ':' + e.name); } }); log.join()
//// take and drop validation closes the underlying iterator
var log = []; var it = { __proto__: Iterator.prototype, get next() { log.push('get next'); return function () { return { done: true }; }; }, return() { log.push('return'); return {}; } }; ['take', 'drop'].forEach(function (m) { [undefined, NaN, -1].forEach(function (x) { try { it[m](x); } catch (e) { log.push(m + ':' + e.name); } }); try { it[m]({ valueOf() { throw new URIError('v'); } }); } catch (e) { log.push(m + ':' + e.name); } }); log.join()
//// next is read once, when the helper is made
var log = []; var it = { __proto__: Iterator.prototype, get next() { log.push('get'); return function () { return { done: true }; }; } }; var h = it.map(function (x) { return x; }); h.next(); h.next(); log.join()
//// next of the underlying iterator is called with the iterator as this and no arguments
var seen = []; var it = { __proto__: Iterator.prototype, next() { seen.push(this === it, arguments.length); return { done: true }; } }; it.map(function (x) { return x; }).next(); seen.join()
//// next returning a non-object is a TypeError
var it = { __proto__: Iterator.prototype, next() { return 1; } }; var r = []; ['map', 'filter', 'flatMap'].forEach(function (m) { try { it[m](function () { return 1; }).next(); } catch (e) { r.push(e.name); } }); try { it.toArray(); } catch (e) { r.push(e.name); } r.join()
//// a helper is an iterator with its own prototype
var h = [1].values().map(function (x) { return x; }); var HP = Object.getPrototypeOf(h); [Object.getPrototypeOf(HP) === Iterator.prototype, HP[Symbol.toStringTag], Object.prototype.toString.call(h), typeof HP.next, typeof HP.return, h[Symbol.iterator]() === h, Object.getOwnPropertyNames(HP).sort().join()].join('|')
//// helper methods reject the wrong receiver
var h = [1].values().map(function (x) { return x; }); var HP = Object.getPrototypeOf(h); var r = []; [undefined, null, {}, [], 1, 'x', [1].values()].forEach(function (x) { try { HP.next.call(x); r.push('ok'); } catch (e) { r.push(e.name); } try { HP.return.call(x); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// array iterator next rejects a helper object
var h = [1].values().map(function (x) { return x; }); var r = []; try { Object.getPrototypeOf([].values()).next.call(h); r.push('ok'); } catch (e) { r.push(e.name); } r.join()
//// helper return before the first next closes the underlying iterator
var log = []; var it = { __proto__: Iterator.prototype, next() { log.push('next'); return { done: true }; }, return() { log.push('return'); return {}; } }; var h = it.map(function (x) { return x; }); var r = h.return(); log.push(r.done, r.value); var n = h.next(); log.push(n.done); log.join()
//// helper return after exhaustion does not call return again
var log = []; var it = { __proto__: Iterator.prototype, next() { return { done: true }; }, return() { log.push('return'); return {}; } }; var h = it.map(function (x) { return x; }); h.next(); h.return(); h.return(); log.length
//// helper return after a yield closes once, then the helper is finished
var log = []; var it = { __proto__: Iterator.prototype, i: 0, next() { return { value: ++this.i, done: false }; }, return() { log.push('return'); return {}; } }; var h = it.map(function (x) { return x * 2; }); var a = h.next().value; h.return(); h.return(); var b = h.next(); log.join() + '|' + a + '|' + b.done + '|' + b.value
//// a helper that threw is finished
var n = 0; var it = { __proto__: Iterator.prototype, next() { n++; if (n === 1) throw new RangeError('once'); return { value: n, done: false }; } }; var h = it.map(function (x) { return x; }); var r = []; try { h.next(); } catch (e) { r.push(e.name); } var s = h.next(); r.push(s.done, n); r.join()
//// re-entering a running helper is a TypeError
var h; var r = []; var it = { __proto__: Iterator.prototype, next() { try { h.next(); r.push('ok'); } catch (e) { r.push(e.name); } try { h.return(); r.push('ok'); } catch (e) { r.push(e.name); } return { done: true }; } }; h = it.map(function (x) { return x; }); h.next(); r.join()
//// re-entry from the mapper
var h; var r = []; h = [1, 2].values().map(function (x) { try { h.next(); } catch (e) { r.push(e.name); } return x; }); h.next(); r.join()
//// helpers can be chained
[1, 2, 3, 4, 5, 6].values().filter(function (x) { return x % 2 === 0; }).map(function (x) { return x * x; }).take(2).toArray().join()
//// helpers over generators close the generator
var log = []; function* g() { try { yield 1; yield 2; yield 3; } finally { log.push('finally'); } } var r = g().take(2).toArray(); log.join() + '|' + r.join()
//// helpers over generators: return closes
var log = []; function* g() { try { yield 1; yield 2; } finally { log.push('finally'); } } var h = g().map(function (x) { return x; }); h.next(); h.return(); log.join()
//// helpers over Map, Set and String iterators
[new Map([[1, 'a'], [2, 'b']]).entries().map(function (e) { return e.join(''); }).toArray().join(), new Set([3, 4]).values().map(function (x) { return x + 1; }).toArray().join(), 'abc'[Symbol.iterator]().map(function (c) { return c.toUpperCase(); }).toArray().join(''), Object.keys({a: 1, b: 2}).values().toArray().join()].join('|')
//// helpers over a regexp match iterator
Array.from(/a/g[Symbol.matchAll] ? 'aXa'.matchAll(/a/g).map(function (m) { return m.index; }) : []).join()
//// Iterator is a constructor that cannot be called or constructed directly
var r = []; try { Iterator(); } catch (e) { r.push(e.name); } try { new Iterator(); } catch (e) { r.push(e.name); } r.join()
//// subclassing Iterator
class Counter extends Iterator { constructor(n) { super(); this.i = 0; this.n = n; } next() { return this.i < this.n ? { value: this.i++, done: false } : { value: undefined, done: true }; } } var c = new Counter(4); [c instanceof Iterator, c instanceof Counter, Object.getPrototypeOf(Counter.prototype) === Iterator.prototype, c.map(function (x) { return x * 2; }).toArray().join(), new Counter(3).reduce(function (a, b) { return a + b; })].join()
//// Reflect.construct with a new.target
function F() {} var o = Reflect.construct(Iterator, [], F); [Object.getPrototypeOf(o) === F.prototype, o instanceof Iterator].join()
//// Iterator: length, name, descriptor and prototype
var d = Object.getOwnPropertyDescriptor(globalThis, 'Iterator'); var p = Object.getOwnPropertyDescriptor(Iterator, 'prototype'); [Iterator.length, Iterator.name, d.writable, d.enumerable, d.configurable, p.writable, p.enumerable, p.configurable, Iterator.prototype === Object.getPrototypeOf(Object.getPrototypeOf([][Symbol.iterator]()))].join()
//// Iterator.prototype method shapes
['map', 'filter', 'take', 'drop', 'flatMap', 'reduce', 'toArray', 'forEach', 'some', 'every', 'find'].map(function (m) { var d = Object.getOwnPropertyDescriptor(Iterator.prototype, m); return m + ':' + Iterator.prototype[m].length + Iterator.prototype[m].name + d.writable + d.enumerable + d.configurable; }).join()
//// Iterator.prototype.constructor and toStringTag are accessors
var c = Object.getOwnPropertyDescriptor(Iterator.prototype, 'constructor'); var t = Object.getOwnPropertyDescriptor(Iterator.prototype, Symbol.toStringTag); [typeof c.get, typeof c.set, c.enumerable, c.configurable, typeof t.get, typeof t.set, t.enumerable, t.configurable, Iterator.prototype.constructor === Iterator, Iterator.prototype[Symbol.toStringTag]].join()
//// the weird setters
var r = []; var IP = Iterator.prototype; try { IP.constructor = 1; } catch (e) { r.push(e.name); } try { IP[Symbol.toStringTag] = 'x'; } catch (e) { r.push(e.name); } var o = Object.create(IP); o.constructor = 'mine'; o[Symbol.toStringTag] = 'tag'; r.push(Object.getOwnPropertyNames(o).join(), o.constructor, Object.prototype.toString.call(o), IP.constructor === Iterator); var d = Object.getOwnPropertyDescriptor(Iterator.prototype, 'constructor'); try { d.set.call(1, 2); } catch (e) { r.push(e.name); } r.join()
//// the weird setter on a frozen own property
var o = Object.create(Iterator.prototype); Object.defineProperty(o, 'constructor', { value: 1, writable: false, configurable: true }); var r = []; try { 'use strict'; o.constructor = 2; r.push(o.constructor); } catch (e) { r.push(e.name); } r.join()
//// Iterator.from: an iterator that already inherits from Iterator.prototype is returned as it is
var it = [1].values(); var g = (function* () {})(); [Iterator.from(it) === it, Iterator.from(g) === g].join()
//// Iterator.from: an iterable that is not an Iterator is wrapped
var o = { [Symbol.iterator]() { return { next() { return { value: 1, done: false }; } }; } }; var w = Iterator.from(o); var WP = Object.getPrototypeOf(w); [w instanceof Iterator, Object.getPrototypeOf(WP) === Iterator.prototype, Object.getOwnPropertyNames(WP).sort().join(), w.next().value, w.take(3).toArray().join()].join()
//// Iterator.from: an object with only next, and strings
var o = { next() { return { value: 5, done: false }; } }; var s = Iterator.from('hey'); [Iterator.from(o).next().value, s.toArray().join(''), Object.prototype.toString.call(s)].join()
//// Iterator.from: wrapper forwards next and return
var log = []; var o = { next() { log.push('next:' + this === o); return { value: 1, done: false }; }, return() { log.push('return'); return { done: true, value: 'r' }; } }; var w = Iterator.from(o); w.next(); var r = w.return(); log.join() + '|' + r.value
//// Iterator.from: wrapper return with no return method
var o = { next() { return { done: true }; } }; var w = Iterator.from(o); var r = w.return(); [r.done, r.value, Object.keys(r).join()].join()
//// Iterator.from: primitives other than strings are rejected
var r = []; [1, true, null, undefined, Symbol(), 1n].forEach(function (x) { try { Iterator.from(x); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// Iterator.from: a non-callable Symbol.iterator is a TypeError
var r = []; try { Iterator.from({ [Symbol.iterator]: 1 }); } catch (e) { r.push(e.name); } try { Iterator.from({ [Symbol.iterator]() { return 1; } }); } catch (e) { r.push(e.name); } r.join()
//// Iterator.from: wrapper methods reject the wrong receiver
var w = Iterator.from({ next() { return { done: true }; } }); var WP = Object.getPrototypeOf(w); var r = []; [undefined, {}, [1].values(), [1].values().map(function (x) { return x; })].forEach(function (x) { try { WP.next.call(x); r.push('ok'); } catch (e) { r.push(e.name); } try { WP.return.call(x); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// a helper's next is not inherited by the wrapper and the reverse
var h = [1].values().map(function (x) { return x; }); var w = Iterator.from({ next() { return { done: true }; } }); var r = []; try { Object.getPrototypeOf(w).next.call(h); r.push('ok'); } catch (e) { r.push(e.name); } try { Object.getPrototypeOf(h).next.call(w); r.push('ok'); } catch (e) { r.push(e.name); } r.join()
//// methods on a non-object receiver throw before anything else
var r = []; ['map', 'filter', 'take', 'drop', 'flatMap', 'reduce', 'toArray', 'forEach', 'some', 'every', 'find'].forEach(function (m) { [undefined, null, 1, 'x', true].forEach(function (x) { try { Iterator.prototype[m].call(x, function () {}); r.push('ok'); } catch (e) { r.push(e.name); } }); }); r.filter(function (x) { return x !== 'TypeError'; }).length + ':' + r.length
//// methods work on any object with a next method
var o = { i: 0, next() { return { value: this.i++, done: this.i > 3 }; } }; Iterator.prototype.map.call(o, function (x) { return x * 3; }).toArray().join()
//// a done result with a value ends the loop without yielding the value
var o = { __proto__: Iterator.prototype, i: 0, next() { return this.i++ < 2 ? { value: this.i, done: false } : { value: 'last', done: true }; } }; o.toArray().join()
//// the done and value properties are read in order, once
var log = []; var o = { __proto__: Iterator.prototype, n: 0, next() { var n = ++this.n; return { get done() { log.push('done' + n); return n > 2; }, get value() { log.push('value' + n); return n; } }; } }; o.map(function (x) { return x; }).toArray(); log.join()
//// a getter that throws while stepping propagates without closing
var log = []; var o = { __proto__: Iterator.prototype, next() { return { get done() { throw new EvalError('d'); } }; }, return() { log.push('return'); return {}; } }; var r = []; try { o.map(function (x) { return x; }).next(); } catch (e) { r.push(e.name); } r.push(log.length); r.join()
//// next throwing does not close the underlying iterator
var log = []; var o = { __proto__: Iterator.prototype, next() { throw new EvalError('n'); }, return() { log.push('return'); return {}; } }; var r = []; try { o.filter(function () { return true; }).next(); } catch (e) { r.push(e.name); } r.push(log.length); r.join()
//// flatMap: the inner iterator is closed first on return, then the outer
var log = []; var outer = { __proto__: Iterator.prototype, i: 0, next() { return { value: ++this.i, done: false }; }, return() { log.push('outer'); return {}; } }; var inner = { __proto__: Iterator.prototype, next() { return { value: 'x', done: false }; }, return() { log.push('inner'); return {}; } }; var h = outer.flatMap(function () { return inner; }); h.next(); h.return(); log.join()
//// flatMap: the inner iterator throwing closes the outer one
var log = []; var outer = { __proto__: Iterator.prototype, next() { return { value: 1, done: false }; }, return() { log.push('outer'); return {}; } }; var inner = { __proto__: Iterator.prototype, next() { throw new RangeError('in'); } }; var r = []; try { outer.flatMap(function () { return inner; }).next(); } catch (e) { r.push(e.name); } r.push(log.join()); r.join()
//// flatMap: return with a throwing inner return still closes the outer
var log = []; var outer = { __proto__: Iterator.prototype, next() { return { value: 1, done: false }; }, return() { log.push('outer'); return {}; } }; var inner = { __proto__: Iterator.prototype, next() { return { value: 1, done: false }; }, return() { throw new RangeError('inner'); } }; var h = outer.flatMap(function () { return inner; }); h.next(); var r = []; try { h.return(); } catch (e) { r.push(e.name); } r.push(log.join()); r.join()
//// flatMap: mapper results that are not objects close the outer iterator
var log = []; var outer = { __proto__: Iterator.prototype, next() { return { value: 1, done: false }; }, return() { log.push('outer'); return {}; } }; var r = []; try { outer.flatMap(function () { return 1; }).next(); } catch (e) { r.push(e.name); } r.push(log.join()); r.join()
//// flatMap: an iterable whose iterator method returns a non-object
var log = []; var outer = { __proto__: Iterator.prototype, next() { return { value: 1, done: false }; }, return() { log.push('outer'); return {}; } }; var r = []; try { outer.flatMap(function () { return { [Symbol.iterator]() { return 1; } }; }).next(); } catch (e) { r.push(e.name); } r.push(log.join()); r.join()
//// flatMap: the index passed to the mapper counts outer values only
var log = []; [5, 6].values().flatMap(function (v, i) { log.push(i); return [v, v, v]; }).toArray(); log.join()
//// map: the mapper receives only the value and the index
var n = []; [1].values().map(function () { n.push(arguments.length); return 0; }).toArray(); [1].values().filter(function () { n.push(arguments.length); return 0; }).toArray(); [1].values().forEach(function () { n.push(arguments.length); }); [1].values().reduce(function () { n.push(arguments.length); }, 0); n.join()
//// the callback is called with undefined as this
var t = []; [1].values().map(function () { 'use strict'; t.push(this); return 0; }).toArray(); [1].values().forEach(function () { 'use strict'; t.push(this); }); t.join()
//// exhausted helpers stay exhausted even if the source revives
var o = { __proto__: Iterator.prototype, n: 0, next() { this.n++; return { value: this.n, done: this.n === 2 }; } }; var h = o.map(function (x) { return x; }); h.next(); h.next(); var a = h.next().done; var b = h.next().done; a + ',' + b + ',' + o.n
//// stateful sources: take after drop
var o = { __proto__: Iterator.prototype, n: 0, next() { return { value: ++this.n, done: false }; } }; o.drop(3).take(2).toArray().join()
//// large helper pipelines stay correct
var s = 0; var it = (function* () { for (var i = 0; i < 2000; i++) yield i; })().map(function (x) { return x + 1; }).filter(function (x) { return x % 3 === 0; }).take(100); for (var v of it) s += v; s
//// helpers survive a garbage collection inside the callback
var keep = []; var r = [1, 2, 3, 4, 5, 6].values().map(function (x) { var junk = []; for (var i = 0; i < 400; i++) junk.push({ a: [i, x], s: 'k' + i + x }); keep.push(junk.length); return { v: x, tag: 'item' + x }; }).filter(function (o) { var j = []; for (var i = 0; i < 300; i++) j.push({ q: i }); return o.v % 2 === 1; }).toArray(); r.map(function (o) { return o.tag + o.v; }).join() + '|' + keep.length
//// flatMap survives a collection while an inner iterator is live
var r = [1, 2, 3].values().flatMap(function (x) { var junk = []; for (var i = 0; i < 500; i++) junk.push({ i: i, s: 'z' + i }); return [{ x: x }, { x: x * 10 }].values().map(function (o) { var j = []; for (var i = 0; i < 100; i++) j.push([i]); return o.x; }); }).toArray(); r.join()
//// the state survives while the helper is only reachable through a wrapper
var h = (function () { var it = [1, 2, 3, 4].values().map(function (x) { return { v: x }; }); var o = { it: it }; return o; })(); var junk = []; for (var i = 0; i < 3000; i++) junk.push({ i: i, t: 'q' + i }); var r = []; var n; while (!(n = h.it.next()).done) r.push(n.value.v); r.join()
//// reduce keeps its accumulator alive across collections
var r = [1, 2, 3, 4].values().reduce(function (acc, x) { var j = []; for (var i = 0; i < 600; i++) j.push({ i: i }); acc.push({ x: x }); return acc; }, []); r.map(function (o) { return o.x; }).join()
//// toArray keeps the partial array alive while the source allocates
var o = { __proto__: Iterator.prototype, n: 0, next() { var j = []; for (var i = 0; i < 500; i++) j.push({ i: i }); return this.n < 5 ? { value: { n: this.n++ }, done: false } : { done: true }; } }; o.toArray().map(function (x) { return x.n; }).join()
//// a symbol and bigint values pass through
var s = Symbol('k'); var r = [s, 1n, 'x'].values().map(function (x) { return x; }).toArray(); [r[0] === s, r[1], r[2]].join()
//// arrays are not iterators: the helpers need Iterator.prototype
var r = []; try { [1, 2].map === Iterator.prototype.map; r.push(typeof [].values().map); r.push(typeof [].map); r.push(typeof Iterator.prototype.map.call([1, 2].values(), function (x) { return x; }).next); } catch (e) { r.push(e.name); } r.join()
//// helper objects have no own properties and are extensible
var h = [1].values().map(function (x) { return x; }); [Object.getOwnPropertyNames(h).length, Object.isExtensible(h), Object.getOwnPropertySymbols(h).length].join()
//// the helper prototype chain
var h = [1].values().take(1); var p1 = Object.getPrototypeOf(h); var p2 = Object.getPrototypeOf(p1); [p2 === Iterator.prototype, p1 !== p2, Object.getPrototypeOf(Iterator.prototype) === Object.prototype, h.constructor === Iterator, String(h)].join()
//// user overrides of next on a derived helper-free iterator
var o = Object.create(Iterator.prototype); var i = 0; o.next = function () { return { value: i, done: i++ > 2 }; }; o.map(function (x) { return -x; }).toArray().join()
//// Symbol.iterator on helpers returns the helper itself
var h = [1].values().filter(function () { return true; }); [h[Symbol.iterator]() === h, Iterator.prototype[Symbol.iterator].call(5)].join()
