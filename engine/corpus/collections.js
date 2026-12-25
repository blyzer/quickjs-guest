//// header note
// Map and Set: keys, order, iteration while the collection changes, the constructors, subclassing
// and the receiver checks. Every case is compared with QuickJS.
//// map: basic operations
var m = new Map(); m.set('a', 1).set('b', 2).set('a', 3); [m.size, m.get('a'), m.get('b'), m.get('c'), m.has('a'), m.has('c'), m.delete('a'), m.delete('a'), m.size]
//// map: keys are compared by SameValueZero
var m = new Map(); m.set(NaN, 'nan'); m.set(0, 'zero'); m.set(-0, 'negzero'); m.set('0', 'str'); m.set(1, 'one'); m.set(true, 't'); m.set(null, 'n'); m.set(undefined, 'u'); [m.size, m.get(NaN), m.get(0), m.get(-0), m.get('0'), m.get(true), m.get(null), m.get(undefined)]
//// map: negative zero is stored as positive zero
var m = new Map([[-0, 'x']]); var k = m.keys().next().value; [1 / k, Object.is(k, 0)]
//// map: objects are keys by identity
var a = {}, b = {}, m = new Map([[a, 1], [b, 2]]); [m.get(a), m.get(b), m.get({}), m.size]
//// map: functions and symbols as keys
var f = function () {}, s = Symbol('s'), m = new Map([[f, 'f'], [s, 's'], [Symbol('s'), 'other']]); [m.get(f), m.get(s), m.size, m.has(Symbol('s'))]
//// map: strings are compared by contents, including ropes
var m = new Map(); var long = 'x'.repeat(40); m.set(long + 'y', 1); var r = long; r = r + 'y'; [m.get(r), m.get('x'.repeat(40) + 'y'), m.has('x'.repeat(41))]
//// map: updating a key keeps its place
var m = new Map([['a', 1], ['b', 2], ['c', 3]]); m.set('a', 9); Array.from(m.keys()).join() + '|' + Array.from(m.values()).join()
//// map: deleting and adding again moves a key to the end
var m = new Map([['a', 1], ['b', 2], ['c', 3]]); m.delete('a'); m.set('a', 1); Array.from(m.keys()).join()
//// map: set returns the map and has no other effect on size for a repeat
var m = new Map(); [m.set(1, 1) === m, m.set(1, 2) === m, m.size, m.get(1)]
//// map: delete and clear
var m = new Map([[1, 1], [2, 2]]); var r = [m.clear(), m.size, m.get(1), Array.from(m).length]; m.set(3, 3); r.push(m.size, m.get(3)); r
//// map: entries, keys and values
var m = new Map([[1, 'a'], [2, 'b']]); [JSON.stringify(Array.from(m.entries())), JSON.stringify(Array.from(m.keys())), JSON.stringify(Array.from(m.values())), JSON.stringify(Array.from(m))]
//// map: entries are fresh arrays each time
var m = new Map([[1, 2]]); var a = m.entries().next().value, b = m.entries().next().value; [a !== b, a.length, Array.isArray(a)]
//// map: spread and destructuring
var m = new Map([[1, 'a'], [2, 'b']]); var [first, second] = m; [JSON.stringify([...m]), JSON.stringify(first), JSON.stringify(second)]
//// map: for-of over a map
var m = new Map([['x', 1], ['y', 2]]), out = []; for (var [k, v] of m) out.push(k + v); out.join()
//// map: forEach arguments and thisArg
var m = new Map([['k', 'v']]), got; var self = {}; m.forEach(function (v, k, mm) { got = [v, k, mm === m, this === self]; }, self); got
//// map: forEach with no thisArg in a strict function
var m = new Map([[1, 1]]), t; m.forEach(function () { 'use strict'; t = this; }); t
//// map: forEach rejects a non-callable
var r = []; [undefined, null, 1, {}, 'f'].forEach(function (c) { try { new Map().forEach(c); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// map: forEach sees entries added during the walk
var m = new Map([[1, 1]]), seen = []; m.forEach(function (v, k) { seen.push(k); if (k < 5) m.set(k + 1, 1); }); seen.join()
//// map: forEach skips entries deleted before they are reached
var m = new Map([[1, 1], [2, 2], [3, 3]]), seen = []; m.forEach(function (v, k) { seen.push(k); if (k === 1) m.delete(2); }); seen.join()
//// map: forEach visits an entry deleted and re-added
var m = new Map([[1, 1], [2, 2]]), seen = []; m.forEach(function (v, k) { seen.push(k); if (seen.length < 4 && k === 1) { m.delete(1); m.set(1, 1); } }); seen.join()
//// map: forEach after clear sees only later additions
var m = new Map([[1, 1], [2, 2], [3, 3]]), seen = []; m.forEach(function (v, k) { seen.push(k); if (k === 1) { m.clear(); m.set(9, 9); } }); seen.join()
//// map: forEach that throws stops the walk
var m = new Map([[1, 1], [2, 2]]), n = 0, r; try { m.forEach(function () { n++; throw new RangeError('x'); }); } catch (e) { r = e.name; } [n, r]
//// map: an iterator sees additions made after it was created
var m = new Map([[1, 1]]), it = m.keys(); m.set(2, 2); Array.from(it).join()
//// map: an exhausted iterator stays exhausted
var m = new Map([[1, 1]]), it = m.keys(); it.next(); it.next(); m.set(2, 2); [it.next().done, Array.from(it).length]
//// map: an iterator survives churn that compacts the entries
var m = new Map(); for (var i = 0; i < 50; i++) m.set(i, i); var it = m.keys(); var got = []; for (var i = 0; i < 10; i++) got.push(it.next().value); for (var i = 0; i < 40; i++) m.delete(i); for (var i = 100; i < 400; i++) { m.set(i, i); m.delete(i - 90); } got.push('|'); var n = it.next(); while (!n.done) { got.push(n.value); n = it.next(); } [got.slice(0, 11).join(), got.length, got.slice(11, 16).join()]
//// map: clearing under an iterator
var m = new Map([[1, 1], [2, 2], [3, 3]]), it = m.keys(); it.next(); m.clear(); m.set(7, 7); [it.next().value, it.next().done]
//// map: iterator protocol objects
var it = new Map([[1, 2]])[Symbol.iterator](); [typeof it.next, it[Symbol.iterator]() === it, Object.prototype.toString.call(it), JSON.stringify(it.next()), JSON.stringify(it.next())]
//// map: iterators share one prototype per kind
var a = new Map().keys(), b = new Map().entries(); [Object.getPrototypeOf(a) === Object.getPrototypeOf(b), Object.getPrototypeOf(a) === Object.getPrototypeOf(new Set().values())]
//// map: the iterator prototype chain reaches the iterator prototype
var ip = Object.getPrototypeOf(Object.getPrototypeOf([][Symbol.iterator]())); var mp = Object.getPrototypeOf(new Map().keys()); [Object.getPrototypeOf(mp) === ip, Object.getOwnPropertyNames(mp).sort().join(), mp[Symbol.toStringTag]]
//// map: next on the wrong receiver
var mp = Object.getPrototypeOf(new Map().keys()), sp = Object.getPrototypeOf(new Set().values()), r = []; [function () { mp.next.call({}); }, function () { mp.next.call(new Set().values()); }, function () { sp.next.call(new Map().keys()); }, function () { mp.next.call(undefined); }].forEach(function (f) { try { f(); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// map: the prototype and the tag
[Object.prototype.toString.call(new Map()), Map.prototype[Symbol.toStringTag], Map.prototype.constructor === Map, Object.getPrototypeOf(Map.prototype) === Object.prototype, Map.prototype[Symbol.iterator] === Map.prototype.entries]
//// map: names and lengths
[Map.name, Map.length, Map.prototype.get.length, Map.prototype.set.length, Map.prototype.has.name, Map.prototype.forEach.length, Map.groupBy.length, Map.prototype.entries.name]
//// map: property attributes
var d = Object.getOwnPropertyDescriptor(Map.prototype, 'get'); var s = Object.getOwnPropertyDescriptor(Map.prototype, 'size'); [d.writable, d.enumerable, d.configurable, typeof s.get, s.set, s.enumerable, s.configurable, Object.keys(Map.prototype).length, Object.getOwnPropertyDescriptor(Map, 'prototype').writable]
//// map: size is a getter
var s = Object.getOwnPropertyDescriptor(Map.prototype, 'size').get; [s.name, s.call(new Map([[1, 1]])), (function () { try { s.call(new Set()); } catch (e) { return e.name; } })(), (function () { try { return Map.prototype.size; } catch (e) { return e.name; } })()]
//// map: the species getter
var d = Object.getOwnPropertyDescriptor(Map, Symbol.species); [typeof d.get, d.set, d.get.call(5), Map[Symbol.species] === Map, d.get.name]
//// map: methods on the wrong receiver
var r = []; ['get', 'set', 'has', 'delete', 'clear', 'forEach', 'keys', 'values', 'entries'].forEach(function (n) { [undefined, null, 1, 'x', {}, [], new Set(), Map.prototype].forEach(function (t) { try { Map.prototype[n].call(t, function () {}); r.push('ok'); } catch (e) { r.push(e.name); } }); }); r.join()
//// map: Map called without new
var r; try { Map(); } catch (e) { r = e.name; } r
//// map: constructor from an array of pairs
var m = new Map([[1, 'a'], [2, 'b'], [1, 'c']]); [m.size, m.get(1), m.get(2)]
//// map: constructor from another map and from an iterator
var a = new Map([[1, 2]]); var b = new Map(a); b.set(3, 4); var c = new Map(a.entries()); [a.size, b.size, c.size, c.get(1)]
//// map: constructor from a generator-like iterable
var it = { [Symbol.iterator]: function () { var i = 0; return { next: function () { return i < 3 ? {value: [i, i * i], done: i++ >= 3} : {done: true}; } }; } }; Array.from(new Map(it)).join(';')
//// map: constructor ignores undefined and null
[new Map().size, new Map(undefined).size, new Map(null).size]
//// map: constructor rejects a non-iterable
var r = []; [1, true, {}, 'ab', function () {}].forEach(function (x) { try { new Map(x); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// map: entries that are not objects
var r = []; [[1], ['ab'], [undefined], [null], [true]].forEach(function (x) { try { new Map(x); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// map: entries that are array-likes and strings of length two are not accepted
var r = []; try { new Map([{0: 'k', 1: 'v'}]); r.push('ok'); } catch (e) { r.push(e.name); } try { new Map(['ab']); r.push('ok'); } catch (e) { r.push(e.name); } r.join()
//// map: an entry object with missing parts
var m = new Map([{}, [], [1], {0: 'k'}]); [m.size, m.get(undefined), m.get(1), m.get('k')]
//// map: constructor calls an overridden set
var calls = []; var orig = Map.prototype.set; Map.prototype.set = function (k, v) { calls.push(k); return orig.call(this, k, v); }; try { new Map([[1, 1], [2, 2]]); } finally { Map.prototype.set = orig; } calls.join()
//// map: constructor rejects a non-callable set
var orig = Map.prototype.set, r; Map.prototype.set = 5; try { new Map([[1, 1]]); r = 'ok'; } catch (e) { r = e.name; } try { new Map(); r += ',empty-ok'; } catch (e) { r += ',empty-' + e.name; } finally { Map.prototype.set = orig; } r
//// map: constructor closes the iterator when set throws
var closed = 0; var it = { [Symbol.iterator]: function () { return { next: function () { return {value: [1, 2], done: false}; }, return: function () { closed++; return {}; } }; } }; var orig = Map.prototype.set; Map.prototype.set = function () { throw new RangeError('x'); }; var r; try { new Map(it); } catch (e) { r = e.name; } finally { Map.prototype.set = orig; } [r, closed]
//// map: constructor closes the iterator on a bad entry
var closed = 0; var it = { [Symbol.iterator]: function () { return { next: function () { return {value: 1, done: false}; }, return: function () { closed++; return {}; } }; } }; var r; try { new Map(it); } catch (e) { r = e.name; } [r, closed]
//// map: subclass
class M extends Map { constructor(x) { super(x); this.tag = 't'; } get2(k) { return this.get(k) * 2; } } var m = new M([[1, 5]]); [m.get2(1), m instanceof Map, m instanceof M, m.tag, m.size, Object.prototype.toString.call(m), Object.getPrototypeOf(m) === M.prototype]
//// map: subclass overriding set is used by the constructor
var seen = []; class M extends Map { set(k, v) { seen.push(k); return super.set(k, v); } } new M([[1, 1], [2, 2]]); seen.join()
//// map: Reflect-free construction with new.target through a subclass without a constructor
class M extends Map {} var m = new M(); m.set(1, 1); [m.size, m.constructor === M, M.name, Object.getPrototypeOf(M) === Map]
//// map: groupBy
var g = Map.groupBy([1, 2, 3, 4, 5, 6], function (x) { return x % 3; }); JSON.stringify(Array.from(g))
//// map: groupBy keys by identity and SameValueZero
var o = {}; var g = Map.groupBy(['a', 'b', 'c'], function (x, i) { return i === 1 ? -0 : (i === 0 ? o : NaN); }); [g.size, g.get(o).join(), g.get(0).join(), g.get(NaN).join(), 1 / Array.from(g.keys())[1]]
//// map: groupBy rejects bad arguments
var r = []; [[null, function () {}], [undefined, function () {}], [[1], null], [[1], 5], [5, function () {}]].forEach(function (a) { try { Map.groupBy(a[0], a[1]); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// map: groupBy over a string and a set
JSON.stringify([Array.from(Map.groupBy('abca', function (c) { return c; })), Array.from(Map.groupBy(new Set([1, 2, 3]), function (x) { return x > 1; }))])
//// map: many entries and string keys
var m = new Map(); for (var i = 0; i < 3000; i++) m.set('key' + i, i); var s = 0; for (var i = 0; i < 3000; i += 7) s += m.get('key' + i); for (var i = 0; i < 3000; i += 2) m.delete('key' + i); [m.size, s, m.get('key1'), m.get('key2'), Array.from(m.keys()).slice(0, 3).join()]
//// map: number keys that look alike
var m = new Map(); for (var i = 0; i < 200; i++) { m.set(i, i); m.set(i + 0.5, -i); m.set(-i - 1, 'n'); } [m.size, m.get(100), m.get(100.5), m.get(-100), m.get(1e9)]
//// map: objects survive collection while they are keys or values
var m = new Map(); for (var i = 0; i < 400; i++) { m.set({id: i}, {v: [i, i]}); var junk = []; for (var j = 0; j < 20; j++) junk.push({j: j}); } var n = 0, t = 0; m.forEach(function (v, k) { n++; t += k.id + v.v[1]; }); [m.size, n, t]
//// map: a map holding itself
var m = new Map(); m.set('self', m); m.set(m, 'key'); [m.get('self') === m, m.get(m), m.size]
//// map: deleting while iterating with for-of
var m = new Map([[1, 1], [2, 2], [3, 3], [4, 4]]), out = []; for (var [k] of m) { out.push(k); m.delete(k + 1); } out.join()
//// map: adding while iterating with for-of stops when it stops adding
var m = new Map([[1, 1]]), out = []; for (var [k] of m) { out.push(k); if (k < 4) m.set(k + 1, 1); } out.join()
//// map: heavy churn keeps the size and the order right
var m = new Map(); for (var r = 0; r < 20; r++) { for (var i = 0; i < 100; i++) m.set(r * 100 + i, i); for (var i = 0; i < 95; i++) m.delete(r * 100 + i); } [m.size, Array.from(m.keys()).slice(0, 7).join()]
//// map: a queue pattern
var m = new Map(), head = 0, out = []; for (var i = 0; i < 500; i++) { m.set(i, i); if (i % 3 === 2) { var k = m.keys().next().value; m.delete(k); out.push(k); } } [m.size, out.length, out.slice(-3).join(), m.keys().next().value]
//// set: basic operations
var s = new Set(); s.add(1).add(2).add(1); [s.size, s.has(1), s.has(3), s.delete(1), s.delete(1), s.size, s.add(5) === s]
//// set: values are compared by SameValueZero
var s = new Set([NaN, NaN, 0, -0, '0', 1, '1', true, null, undefined, undefined]); [s.size, s.has(NaN), s.has(-0), s.has('1')]
//// set: negative zero is stored as positive zero
var s = new Set([-0]); var v = s.values().next().value; [1 / v]
//// set: order is insertion order, a repeat keeps its place
var s = new Set([3, 1, 2, 1, 3]); Array.from(s).join()
//// set: keys is values is the iterator
[Set.prototype.keys === Set.prototype.values, Set.prototype[Symbol.iterator] === Set.prototype.values, Set.prototype.keys.name, Set.prototype.entries.name]
//// set: entries yield pairs of the value
JSON.stringify(Array.from(new Set(['a', 'b']).entries()))
//// set: forEach arguments
var s = new Set(['k']), got; var self = {}; s.forEach(function (v, k, ss) { got = [v, k, ss === s, this === self]; }, self); got
//// set: forEach rejects a non-callable
var r = []; [undefined, null, 1, {}].forEach(function (c) { try { new Set().forEach(c); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// set: forEach with adds and deletes
var s = new Set([1, 2, 3]), seen = []; s.forEach(function (v) { seen.push(v); if (v === 1) { s.delete(2); s.add(4); } }); seen.join()
//// set: forEach and clear
var s = new Set([1, 2, 3]), seen = []; s.forEach(function (v) { seen.push(v); if (v === 1) { s.clear(); s.add(9); } }); seen.join()
//// set: an iterator and compaction
var s = new Set(); for (var i = 0; i < 50; i++) s.add(i); var it = s.values(); for (var i = 0; i < 5; i++) it.next(); for (var i = 0; i < 45; i++) s.delete(i); for (var i = 100; i < 300; i++) { s.add(i); s.delete(i - 80); } var out = []; var n = it.next(); while (!n.done) { out.push(n.value); n = it.next(); } [out.length, out.slice(0, 6).join()]
//// set: iterators
var it = new Set([1])[Symbol.iterator](); [it[Symbol.iterator]() === it, Object.prototype.toString.call(it), JSON.stringify(it.next()), JSON.stringify(it.next())]
//// set: the prototype and the tag
[Object.prototype.toString.call(new Set()), Set.prototype[Symbol.toStringTag], Set.prototype.constructor === Set, Set.name, Set.length, Set.prototype.add.length, Set.prototype.add.name, Set[Symbol.species] === Set]
//// set: size
var s = Object.getOwnPropertyDescriptor(Set.prototype, 'size'); [s.get.name, s.get.call(new Set([1, 2])), (function () { try { s.get.call(new Map()); } catch (e) { return e.name; } })()]
//// set: methods on the wrong receiver
var r = []; ['add', 'has', 'delete', 'clear', 'forEach', 'values', 'keys', 'entries'].forEach(function (n) { [undefined, null, 1, {}, new Map(), Set.prototype].forEach(function (t) { try { Set.prototype[n].call(t, function () {}); r.push('ok'); } catch (e) { r.push(e.name); } }); }); r.join()
//// set: Set called without new
var r; try { Set(); } catch (e) { r = e.name; } r
//// set: constructor from arrays, strings and sets
[new Set([1, 2, 2]).size, Array.from(new Set('hello')).join(''), new Set(new Set([1, 2])).size, new Set(null).size, new Set(undefined).size]
//// set: constructor rejects a non-iterable
var r = []; [1, true, {}, function () {}].forEach(function (x) { try { new Set(x); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// set: constructor calls an overridden add
var calls = []; var orig = Set.prototype.add; Set.prototype.add = function (v) { calls.push(v); return orig.call(this, v); }; try { new Set([1, 2, 2]); } finally { Set.prototype.add = orig; } calls.join()
//// set: constructor closes the iterator when add throws
var closed = 0; var it = { [Symbol.iterator]: function () { return { next: function () { return {value: 1, done: false}; }, return: function () { closed++; return {}; } }; } }; var orig = Set.prototype.add; Set.prototype.add = function () { throw new RangeError('x'); }; var r; try { new Set(it); } catch (e) { r = e.name; } finally { Set.prototype.add = orig; } [r, closed]
//// set: subclass
class S extends Set { constructor(x) { super(x); this.n = 1; } sum() { var t = 0; this.forEach(function (v) { t += v; }); return t; } } var s = new S([1, 2, 3]); [s.sum(), s instanceof Set, s.size, s.n, Object.prototype.toString.call(s)]
//// set: many values
var s = new Set(); for (var i = 0; i < 3000; i++) s.add('v' + (i % 1000)); for (var i = 0; i < 1000; i += 3) s.delete('v' + i); [s.size, s.has('v1'), s.has('v0'), Array.from(s).slice(0, 3).join()]
//// set: objects as members across collections
var s = new Set(); for (var i = 0; i < 300; i++) { s.add({i: i}); var junk = []; for (var j = 0; j < 30; j++) junk.push([j]); } var t = 0; s.forEach(function (o) { t += o.i; }); [s.size, t]
//// set: a set can contain maps and sets
var inner = new Set([1]), m = new Map(), s = new Set([inner, m, inner, m]); [s.size, s.has(inner), s.has(new Set([1]))]
//// set: dedupe idiom
Array.from(new Set([3, 1, 3, 2, 1, 4, 4])).join()
//// set: intersection by hand
var a = new Set([1, 2, 3, 4]), b = new Set([3, 4, 5]); Array.from(a).filter(function (x) { return b.has(x); }).join()
//// collections: JSON of a map and set is empty
[JSON.stringify(new Map([[1, 2]])), JSON.stringify(new Set([1])), JSON.stringify({m: new Map(), s: new Set()})]
//// collections: Object.keys and for-in see nothing
var m = new Map([[1, 2]]); m.extra = 1; var out = []; for (var k in m) out.push(k); [Object.keys(m).join(), out.join(), Object.getOwnPropertyNames(m).join()]
//// collections: frozen collections still change
var m = Object.freeze(new Map()); m.set(1, 1); var s = Object.freeze(new Set()); s.add(1); [m.size, s.size]
//// collections: the global bindings
[typeof Map, typeof Set, Object.getOwnPropertyDescriptor(globalThis, 'Map').enumerable, Object.getOwnPropertyDescriptor(globalThis, 'Set').writable, Map.prototype.constructor.name]
//// collections: an exception from a getter in the constructor
var r; try { new Map({[Symbol.iterator]: function () { throw new RangeError('g'); }}); } catch (e) { r = e.name; } r
//// collections: mixed use as a graph
var g = new Map(); function edge(a, b) { if (!g.has(a)) g.set(a, new Set()); g.get(a).add(b); } edge('a', 'b'); edge('a', 'c'); edge('b', 'c'); edge('c', 'a'); var order = [], seen = new Set(), stack = ['a']; while (stack.length) { var n = stack.pop(); if (seen.has(n)) continue; seen.add(n); order.push(n); (g.get(n) || new Set()).forEach(function (m) { stack.push(m); }); } order.join()
//// collections: counting words
var words = 'the quick brown fox jumps over the lazy dog the end'.split(' '), c = new Map(); words.forEach(function (w) { c.set(w, (c.get(w) || 0) + 1); }); Array.from(c).filter(function (e) { return e[1] > 1; }).join()
//// map: getOrInsert
var m = new Map([['a', 1]]); [m.getOrInsert('a', 9), m.getOrInsert('b', 2), m.size, m.get('b'), m.getOrInsert(-0, 'z'), 1 / Array.from(m.keys())[2]]
//// map: getOrInsertComputed
var calls = []; var m = new Map([['a', 1]]); [m.getOrInsertComputed('a', function () { calls.push('a'); return 9; }), m.getOrInsertComputed('b', function (k) { calls.push(k); return k + '!'; }), m.size, calls.join(), m.get('b')]
//// map: getOrInsertComputed replaces what the callback stored
var m = new Map(); var r = m.getOrInsertComputed('k', function () { m.set('k', 'inner'); return 'outer'; }); [r, m.get('k'), m.size]
//// map: getOrInsertComputed with a throwing callback leaves the map alone
var m = new Map(); var r; try { m.getOrInsertComputed('k', function () { throw new RangeError('x'); }); } catch (e) { r = e.name; } [r, m.size]
//// map: getOrInsertComputed rejects a non-callable before looking at the key
var m = new Map([['k', 1]]), r = []; [undefined, 1, {}].forEach(function (c) { try { m.getOrInsertComputed('k', c); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// map: getOrInsertComputed canonicalizes a negative zero key
var seen; var m = new Map(); m.getOrInsertComputed(-0, function (k) { seen = 1 / k; return 1; }); [seen, 1 / Array.from(m.keys())[0]]
//// map: getOrInsert on the wrong receiver
var r = []; [new Set(), {}, undefined].forEach(function (t) { try { Map.prototype.getOrInsert.call(t, 1, 1); r.push('ok'); } catch (e) { r.push(e.name); } try { Map.prototype.getOrInsertComputed.call(t, 1, function () {}); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// weakmap: basic operations
var a = {}, b = {}, w = new WeakMap(); w.set(a, 1).set(b, 2); [w.get(a), w.get(b), w.get({}), w.has(a), w.has({}), w.delete(a), w.delete(a), w.has(a), w.get(a)]
//// weakmap: set returns the map and replaces
var a = {}, w = new WeakMap(); [w.set(a, 1) === w, w.set(a, 2) === w, w.get(a)]
//// weakmap: primitive keys
var w = new WeakMap(), r = []; [1, 'a', true, null, undefined, 1.5].forEach(function (k) { try { w.set(k, 1); r.push('ok'); } catch (e) { r.push(e.name); } }); [r.join(), w.get(1), w.has('a'), w.delete(null)]
//// weakmap: function and array keys
var f = function () {}, a = [], w = new WeakMap([[f, 'f'], [a, 'a']]); [w.get(f), w.get(a), w.has([])]
//// weakmap: constructor from entries and iterators
var k1 = {}, k2 = {}; var w = new WeakMap([[k1, 1], [k2, 2]]); [w.get(k1), w.get(k2)]
//// weakmap: constructor rejects bad entries and keys
var r = []; [[1], [[1, 2]], 5, [{}]].forEach(function (x) { try { new WeakMap(x); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// weakmap: called without new
var r; try { WeakMap(); } catch (e) { r = e.name; } r
//// weakmap: receiver checks
var r = []; ['get', 'set', 'has', 'delete'].forEach(function (n) { [undefined, 1, {}, new Map(), new Set(), new WeakSet(), WeakMap.prototype].forEach(function (t) { try { WeakMap.prototype[n].call(t, {}, 1); r.push('ok'); } catch (e) { r.push(e.name); } }); }); r.join()
//// weakmap: no size, no iteration
var w = new WeakMap(); [typeof w.size, typeof w.forEach, typeof w.keys, typeof w[Symbol.iterator], typeof w.clear, Object.prototype.toString.call(w), WeakMap.prototype[Symbol.toStringTag], WeakMap.length, WeakMap.name, WeakMap.prototype.set.length]
//// weakmap: values may be anything and keys survive collection
var keep = [], w = new WeakMap(); for (var i = 0; i < 300; i++) { var k = {i: i}; if (i % 3 === 0) keep.push(k); w.set(k, {v: [i]}); var junk = []; for (var j = 0; j < 20; j++) junk.push({j: j}); } var t = 0; keep.forEach(function (k) { t += w.get(k).v[0]; }); [keep.length, t]
//// weakmap: a value that refers to its own key stays reachable through the key
var w = new WeakMap(); var a = {name: 'a'}; w.set(a, {back: a}); for (var i = 0; i < 400; i++) { var junk = {i: [i, i]}; } w.get(a).back.name
//// weakmap: a chain of values reachable only through the map
var w = new WeakMap(), root = {}, k = root; for (var i = 0; i < 50; i++) { var next = {i: i}; w.set(k, next); k = next; } for (var i = 0; i < 600; i++) { var junk = [i, {i: i}]; } var n = 0, cur = root; while (w.has(cur)) { cur = w.get(cur); n++; } [n, cur.i]
//// weakmap: long chains against the order of insertion, with values of every kind and maps found late
var w = new WeakMap(), ks = [], n = 40; for (var i = 0; i < n; i++) ks.push({ i }); for (var i = n - 1; i > 0; i--) w.set(ks[i - 1], i % 10 === 5 ? { next: ks[i], w: new WeakMap([[ks[i], 's' + i], [ks[0], 7n ** 90n], [{}, 1]]) } : ks[i]); var w2 = new WeakMap([[ks[n - 1], 'end' + n], [ks[n - 2], Symbol.for('q' + n)], [ks[n - 3], 3n ** 80n]]), k = ks[0]; ks = 0; for (var i = 0; i < 400; i++) { var junk = { i: [i, 't' + i] }; } var r = [], x = k; for (var i = 1; i < n; i++) { var v = w.get(x); if (v.w) { r.push(v.w.get(v.next), v.w.get(k)); v = v.next; } if (w2.has(v)) r.push(String(w2.get(v))); x = v; } r.push(x.i); r.join()
//// weakmap: symbols as keys
var s = Symbol('s'), w = new WeakMap(); var r = []; try { w.set(s, 1); r.push(w.get(s)); } catch (e) { r.push(e.name); } try { w.set(Symbol.for('reg'), 1); r.push('ok'); } catch (e) { r.push(e.name); } try { w.set(Symbol.iterator, 2); r.push(w.get(Symbol.iterator)); } catch (e) { r.push(e.name); } r.join()
//// weakmap: subclass
class W extends WeakMap { constructor(x) { super(x); this.t = 1; } } var k = {}, w = new W([[k, 5]]); [w.get(k), w instanceof WeakMap, w.t]
//// weakset: basic operations
var a = {}, b = {}, s = new WeakSet([a]); [s.has(a), s.has(b), s.add(b) === s, s.has(b), s.delete(a), s.delete(a), s.has(a)]
//// weakset: primitive members
var s = new WeakSet(), r = []; [1, 'a', true, null, undefined].forEach(function (k) { try { s.add(k); r.push('ok'); } catch (e) { r.push(e.name); } }); [r.join(), s.has(1), s.delete('a')]
//// weakset: constructor and receiver checks
var r = []; try { WeakSet(); } catch (e) { r.push(e.name); } [undefined, {}, new Set(), new WeakMap(), WeakSet.prototype].forEach(function (t) { try { WeakSet.prototype.add.call(t, {}); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// weakset: shape of the API
var s = new WeakSet(); [typeof s.size, typeof s.forEach, typeof s.values, Object.prototype.toString.call(s), WeakSet.length, WeakSet.prototype.add.length, WeakSet.prototype.constructor === WeakSet]
//// weakset: membership survives collection
var keep = [], s = new WeakSet(); for (var i = 0; i < 300; i++) { var k = {i: i}; s.add(k); if (i % 10 === 0) keep.push(k); var junk = [i, [i]]; } var n = 0; keep.forEach(function (k) { if (s.has(k)) n++; }); [keep.length, n]
//// weakset: the same object twice is one member
var a = {}, s = new WeakSet([a, a]); [s.has(a), s.delete(a), s.has(a)]
//// weakmap: getOrInsert and getOrInsertComputed
var w = new WeakMap(); var a = {}, b = Symbol('b'); var calls = []; [typeof WeakMap.prototype.getOrInsert, WeakMap.prototype.getOrInsert.length, WeakMap.prototype.getOrInsertComputed.length, w.getOrInsert(a, 1), w.getOrInsert(a, 2), w.get(a), w.getOrInsert(b, 'sym'), w.getOrInsert(b, 'again'), w.getOrInsertComputed({}, function (k) { calls.push(typeof k); return 7; }), w.getOrInsertComputed(a, function () { calls.push('never'); return 9; }), calls.join()]
//// weakmap: getOrInsert and getOrInsertComputed reject keys that cannot be held weakly
var w = new WeakMap(); var out = []; for (var k of [undefined, null, 1, 'x', true, 1n, Symbol.for('r')]) { try { w.getOrInsert(k, 1); out.push('ok'); } catch (e) { out.push(e.constructor.name); } try { w.getOrInsertComputed(k, function () { return 1; }); out.push('ok'); } catch (e) { out.push(e.constructor.name); } } out.join()
//// weakmap: getOrInsertComputed checks the key before the callback and does not call it for a present key
var w = new WeakMap(); var o = {}; var out = []; try { w.getOrInsertComputed(1, 1); } catch (e) { out.push(e.constructor.name); } try { w.getOrInsertComputed(o, 1); } catch (e) { out.push(e.constructor.name); } w.set(o, 'there'); out.push(w.getOrInsertComputed(o, 1 === 1 ? function () { out.push('called'); } : 0)); out.join()
//// weakmap: getOrInsertComputed keeps what the callback stored out of the result and replaces it
var w = new WeakMap(); var o = {}; var r = w.getOrInsertComputed(o, function (k) { w.set(k, 'inner'); return 'outer'; }); [r, w.get(o)]
//// weakmap: getOrInsertComputed leaves the map alone when the callback throws
var w = new WeakMap(); var o = {}; var out = []; try { w.getOrInsertComputed(o, function () { throw new RangeError('boom'); }); } catch (e) { out.push(e.constructor.name); } out.push(w.has(o)); out
//// weakmap: getOrInsert on the wrong receiver
var out = []; for (var v of [undefined, null, 1, {}, [], new Map(), new WeakSet(), WeakMap.prototype, Object.create(WeakMap.prototype)]) { try { WeakMap.prototype.getOrInsert.call(v, {}, 1); out.push('ok'); } catch (e) { out.push(e.constructor.name); } try { WeakMap.prototype.getOrInsertComputed.call(v, {}, function () {}); out.push('ok'); } catch (e) { out.push(e.constructor.name); } } out.join()
//// keys made to collide in the hash table: order, lookups and deletion
var M = (1n << 64n) - 1n; var inv = function (a) { var x = 1n; for (var i = 0; i < 7; i++) x = x * (2n - a * x) & M; return x & M; }; var i1 = inv(0xff51afd7ed558ccdn), i2 = inv(0xc4ceb9fe1a85ec53n); var xs = function (x) { return x ^ (x >> 33n); }; var un = function (y) { var x = xs(y); x = x * i2 & M; x = xs(x); x = x * i1 & M; return xs(x); }; var u = new BigUint64Array(1), f = new Float64Array(u.buffer), keys = []; for (var k = 1n; keys.length < 400; k++) { u[0] = (un(k << 32n) & M) ^ 0x9e3779b97f4a7c15n; if (Number.isFinite(f[0])) keys.push(f[0]); } var m = new Map(keys.map(function (k, i) { return [k, i]; })); var r = [m.size, m.get(keys[399]), m.get(keys[0]), m.has(0.1), [...m.keys()].every(function (k, i) { return k === keys[i]; })]; for (var i = 0; i < 400; i += 3) m.delete(keys[i]); r.push(m.size, m.has(keys[3]), m.has(keys[4])); m.set(keys[3], 'again').set('text', 1).set(m, 2).set(null, 3).set(7n, 4).set(NaN, 5); r.push([...m].slice(-6).map(function (e) { return e[1]; }).join(), m.get(NaN), m.get(7n), m.get('te' + 'xt')); for (var i = 4; i < 400; i++) m.delete(keys[i]); m.set(-0, 'z'); r.push(m.size, [...m.values()].join(), Object.is([...m.keys()].pop(), 0)); m.clear(); r.push(m.size, m.has(keys[3])); r
//// keys made to collide: iterating while the set changes
var M = (1n << 64n) - 1n; var inv = function (a) { var x = 1n; for (var i = 0; i < 7; i++) x = x * (2n - a * x) & M; return x & M; }; var i1 = inv(0xff51afd7ed558ccdn), i2 = inv(0xc4ceb9fe1a85ec53n); var xs = function (x) { return x ^ (x >> 33n); }; var un = function (y) { var x = xs(y); x = x * i2 & M; x = xs(x); x = x * i1 & M; return xs(x); }; var u = new BigUint64Array(1), f = new Float64Array(u.buffer), keys = []; for (var k = 1n; keys.length < 400; k++) { u[0] = (un(k << 32n) & M) ^ 0x9e3779b97f4a7c15n; if (Number.isFinite(f[0])) keys.push(f[0]); } var s = new Set(keys.slice(0, 200)), seen = 0, late = 0; for (var k of s) { seen++; if (seen <= 150) s.delete(keys[seen - 1]); if (seen <= 100) s.add(keys[199 + seen]); if (seen === 60) s.add('late'); if (k === 'late') late = seen; } [seen, late, s.size, [...s].slice(-3).join() === keys.slice(297, 300).join()]
