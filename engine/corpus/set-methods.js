//// union: order, sharing nothing with the receiver
var a = new Set([3, 1, 2]), b = new Set([5, 2, 4, 1]), u = a.union(b); u.add(9); a.add(8); [[...u].join(), u.size, [...a].join(), [...b].join()].join('|')
//// intersection: the order of the smaller side
var a = new Set([1, 2, 3, 4, 5]), b = new Set([5, 9, 3, 1]); [[...a.intersection(b)].join(), [...b.intersection(a)].join(), [...a.intersection(new Set)].length].join('|')
//// difference and symmetricDifference
var a = new Set([1, 2, 3, 4]), b = new Set([4, 6, 2]); [[...a.difference(b)].join(), [...b.difference(a)].join(), [...a.symmetricDifference(b)].join(), [...b.symmetricDifference(a)].join()].join('|')
//// the three questions
var a = new Set([1, 2]), b = new Set([2, 1, 3]), c = new Set([7]), e = new Set; [a.isSubsetOf(b), b.isSubsetOf(a), b.isSupersetOf(a), a.isSupersetOf(b), a.isDisjointFrom(c), b.isDisjointFrom(a), e.isSubsetOf(a), a.isSupersetOf(e), e.isDisjointFrom(e), a.isSubsetOf(a)].join()
//// a set with itself
var a = new Set([1, 2, 3]); [a.union(a).size, a.intersection(a).size, a.difference(a).size, a.symmetricDifference(a).size, a.isSubsetOf(a), a.isSupersetOf(a), a.isDisjointFrom(a), a.union(a) === a].join()
//// values that are the same: NaN, both zeros, texts, big integers, objects
var o = {}, a = new Set([NaN, 0, 'ab', 12345678901234567890n, o, undefined]), b = new Set([undefined, o, 1234567890n * 10000000001n, 'a' + 'b', -0, 0 / 0]); [a.intersection(b).size, a.union(b).size, a.difference(b).size, a.symmetricDifference(b).size, a.isDisjointFrom(b)].join()
//// -0 from a set-like object is 0
var like = {size: 1, has() { return false }, keys() { return [-0].values() }}; [...new Set([1, 2]).union(like), ...new Set().symmetricDifference(like)].map(v => 1 / v).join()
//// a Map gives its keys
var m = new Map([[1, 'x'], [2, 'y'], [3, 'z']]), a = new Set([2, 3, 4, 5]); [[...a.union(m)].join(), [...a.intersection(m)].join(), [...a.difference(m)].join(), [...a.symmetricDifference(m)].join(), new Set([1]).isSubsetOf(m), a.isSupersetOf(m), a.isDisjointFrom(m)].join('|')
//// what is not a set
var out = []; for (var v of [undefined, null, 1, 'ab', [1], {}, {size: NaN}, {size: 1}, {size: 1, has() {}}, {size: 1, has() {}, keys: 3}, {size: 1n, has() {}, keys() {}}, {size: -1, has() {}, keys() {}}, {size: -Infinity}, {size: Symbol()}, new WeakSet]) for (var m of ['union', 'intersection', 'difference', 'symmetricDifference', 'isSubsetOf', 'isSupersetOf', 'isDisjointFrom']) { try { new Set([1])[m](v); out.push('no error'); } catch (e) { out.push(e.name); } } out.join()
//// receivers that are not sets
var out = []; for (var v of [undefined, {}, [], new Map, new WeakSet, Set.prototype, Object.create(new Set)]) for (var m of ['union', 'intersection', 'difference', 'symmetricDifference', 'isSubsetOf', 'isSupersetOf', 'isDisjointFrom']) { try { Set.prototype[m].call(v, new Set); out.push('no error'); } catch (e) { out.push(e.name); } } out.join()
//// what is read of the other set, and when
var log = [], other = new Proxy({size: 2, has(v) { log.push('has ' + v); return v === 1 }, keys() { log.push('keys'); return [1, 5].values() }}, {get(t, k) { log.push('get ' + String(k)); return t[k] }}), a = new Set([1, 2]), b = new Set([1, 2, 3]); for (var m of ['union', 'intersection', 'difference', 'symmetricDifference', 'isSubsetOf', 'isSupersetOf', 'isDisjointFrom']) for (var s of [a, b]) { var r = s[m](other); log.push(m + '=' + (r instanceof Set ? [...r].join('/') : r)); } log.join()
//// the size: fractions, Infinity, objects
var ask = size => { var log = []; new Set([1, 2]).intersection({size, has() { log.push('h'); return true }, keys() { log.push('k'); return [].values() }}); return log.join('') }; [ask(1.9), ask(2.9), ask(Infinity), ask('2'), ask({valueOf() { return 1 }}), ask(true), ask(null)].join()
//// add, has, size and species of the receiver are not used
class S extends Set { add() { throw 1 } has() { throw 2 } keys() { throw 3 } get size() { throw 4 } static get [Symbol.species]() { throw 5 } } var s = Object.setPrototypeOf(new Set([1, 2]), S.prototype), o = new Set([2, 3]); [s.union(o), s.intersection(o), s.difference(o), s.symmetricDifference(o)].map(r => [...r].join('/') + (r.constructor === Set)).join() + s.isSubsetOf(o) + s.isSupersetOf(o) + s.isDisjointFrom(o)
//// the keys iterator: closed when the answer is known, and only then
var log = [], other = values => ({size: 1, has() { return true }, keys() { return {i: 0, next() { log.push('next'); return this.i < values.length ? {done: false, value: values[this.i++]} : {done: true} }, return() { log.push('return'); return {} }} }}), a = new Set([1, 2, 3]); log.push(a.isSupersetOf(other([1, 9, 2])), a.isSupersetOf(other([1, 2])), a.isDisjointFrom(other([9, 2, 1])), a.isDisjointFrom(other([9]))); log.join()
//// the keys iterator: what goes wrong
var out = [], a = new Set([1, 2, 3]); for (var keys of [() => 1, () => ({}), () => ({next: 1}), () => ({next() { return 1 }}), () => ({next() { throw new RangeError }}), () => ({next() { return {get done() { throw new EvalError }} }}), () => ({next() { return {done: false, get value() { throw new URIError }} }}), () => ({next() { return {value: 7} }, return() { return 1 }}), () => ({next() { return {value: 7} }, get return() { throw new SyntaxError }})]) for (var m of ['intersection', 'isSupersetOf']) { try { if (m === 'intersection' && /return/.test(keys)) continue; out.push(a[m]({size: 1, has() {}, keys})); } catch (e) { out.push(e.name) } } out.join()
//// a generator for keys
var fin = 0, like = {size: 2, has: v => v < 3, *keys() { try { yield 1; yield 2; yield 77; yield 3 } finally { fin++ } }}, a = new Set([1, 2, 3]); [[...a.union(like)].join('/'), [...a.intersection(like)].join('/'), a.isSupersetOf(like), fin].join()
//// the iterator of a set, begun and changed before it is used
var o = new Set([1, 2, 3, 4]), it = o.keys(); it.next(); o.delete(2); o.add(5); var like = {size: 0, has() {}, keys: () => it}; [[...new Set([9]).union(like)].join(), it.next().done, [...new Set([9]).union(like)].join()].join('|')
//// the iterator of entries gives pairs
var o = new Set([1]), r = new Set([9]).union({size: 0, has() {}, keys: () => o.entries()}); JSON.stringify([...r])
//// next replaced on the iterator and on its prototype
var P = Object.getPrototypeOf(new Set().keys()), own = P.next, o = new Set([1, 2]), r = []; P.next = function () { var x = own.call(this); if (!x.done) x.value *= 10; return x }; r.push([...new Set([9]).union(o)].join()); P.next = own; r.push([...new Set([9]).union({size: 0, has() {}, keys() { var it = o.keys(); it.next = () => ({done: true}); return it }})].join()); r.join('|')
//// has takes values out of the receiver: intersection
var a = new Set([1, 2, 3, 4]); var r = a.intersection({size: 9, has(v) { a.delete(v); a.delete(3); if (v === 1) a.add(7); return true }, keys() {}}); [[...r].join(), [...a].join()].join('|')
//// has takes a value out and puts it back: visited again, added once
var a = new Set([1, 2]), n = 0; var r = a.intersection({size: 9, has(v) { if (n++ < 4) { a.delete(v); a.add(v) } return true }, keys() {}}); [[...r].join(), n].join('|')
//// has adds values: isSubsetOf and isDisjointFrom go on with them
var ask = m => { var a = new Set([1]), seen = []; var r = a[m]({size: 9, has(v) { seen.push(v); if (v < 4) a.add(v + 1); return m === 'isSubsetOf' }, keys() {}}); return r + seen.join('/') }; [ask('isSubsetOf'), ask('isDisjointFrom')].join()
//// symmetricDifference looks at the receiver as it is
var a = new Set([1, 2, 3]); var r = a.symmetricDifference({size: 1, has() {}, *keys() { a.delete(2); yield 2; a.add(4); yield 4; yield 5; yield 5; yield 1; yield 1 }}); [...r].join()
//// texts made while it runs, and objects
var a = new Set(), b = {size: 1e9, has: v => v.length % 2 === 1, keys() { throw 1 }}; for (var i = 0; i < 2000; i++) a.add('n' + i); var o = {size: 0, has() {}, *keys() { for (var i = 1000; i < 4000; i++) yield 'n' + i }}; [a.intersection(b).size, a.difference(b).size, a.union(o).size, a.symmetricDifference(o).size, a.difference(o).size].join()
//// most values taken out, then used on
var a = new Set(Array.from({length: 500}, (_, i) => i)), r = a.difference(new Set(Array.from({length: 495}, (_, i) => i))); r.delete(496); r.add(1).add(499).add(0); [[...r].join(), r.size, r.has(496), r.has(498)].join('|')
//// names, lengths, attributes
['union', 'intersection', 'difference', 'symmetricDifference', 'isSubsetOf', 'isSupersetOf', 'isDisjointFrom'].map(m => { var d = Object.getOwnPropertyDescriptor(Set.prototype, m); return [d.value.name === m, d.value.length, d.writable, d.enumerable, d.configurable, 'prototype' in d.value].join('/') }).join()
