//// header note
// Arrays: the constructor and Array.prototype, sparse and attributed elements, length rules.
// Not compared: entries/keys/values and Array.from over iterables (no iterators yet), and
// Symbol.species / isConcatSpreadable (no symbols yet).
//// ctor
[Array(3).length, new Array(1,2,3).length, Array.isArray([]), Array.isArray({}), Array.of(7,8).join('-'), Array.from({length:3}, function(x, i) { return i * 2; }).join()]
//// push pop shift unshift
var a = [1,2]; a.push(3,4); var p = a.pop(); a.unshift(0); var s = a.shift(); [a.join(), p, s, a.length]
//// slice splice concat
var a = [1,2,3,4,5]; var s = a.slice(1,-1); var r = a.splice(1,2,'x','y','z'); [s.join(), r.join(), a.join(), [1].concat([2,3],4,[[5]]).length]
//// indexOf includes
var a = [1,2,NaN,3,2]; [a.indexOf(2), a.lastIndexOf(2), a.includes(NaN), a.indexOf(NaN), a.includes(3, 4), a.indexOf(2, -1)]
//// callbacks
var a = [1,2,3,4]; [a.map(function(x){return x*x}).join(), a.filter(function(x){return x%2}).join(), a.reduce(function(s,x){return s+x}), a.reduceRight(function(s,x){return s+'-'+x}), a.some(function(x){return x>3}), a.every(function(x){return x>3}), a.find(function(x){return x>2}), a.findIndex(function(x){return x>2}), a.findLast(function(x){return x<3}), a.findLastIndex(function(x){return x>9})]
//// sort
var a = [5,1,10,2,undefined,3]; a.sort(); var b = [5,1,10,2].sort(function(x,y){return x-y}); [a.join(), b.join(), [3,2,1].toSorted().join()]
//// stable sort
var a = []; var i = 0; while (i < 50) { a.push({k: i % 3, i: i}); i++; } a.sort(function(x,y){return x.k-y.k}); var ok = true; for (i = 1; i < 50; i++) { if (a[i-1].k === a[i].k && a[i-1].i > a[i].i) ok = false; } ok
//// reverse fill copyWithin
[[1,2,3].reverse().join(), [1,2,3,4].fill(0,1,3).join(), [1,2,3,4,5].copyWithin(0,3).join(), [1,2,3].toReversed().join(), [1,2,3].with(1,'x').join(), [1,2,3,4].toSpliced(1,2,'a').join()]
//// flat
[[1,[2,[3,[4]]]].flat().length, [1,[2,[3,[4]]]].flat(Infinity).join(), [1,2].flatMap(function(x){return [x,x*2]}).join(), [1,2,3].at(-1)]
//// holes
var a = [1,,3]; var seen = []; a.forEach(function(x, i){ seen.push(i) }); [seen.join(), a.length, 1 in a, a.indexOf(undefined), a.includes(undefined), a.join('|')]
//// array-like generic
var o = {length: 3, 0: 'a', 1: 'b', 2: 'c'}; [Array.prototype.join.call(o, '+'), Array.prototype.map.call(o, function(x){return x+x}).join(), Array.prototype.slice.call(o, 1).join(), Array.prototype.push.call(o, 'd'), o.length]
//// string this
[Array.prototype.map.call('abc', function(x){return x+x}).join(), Array.prototype.indexOf.call('abc', 'b')]
//// toString
[[1,[2,3]].toString(), ''+[1,2], [null,undefined,1].join(), [].join()]
//// errors
var r = []; function t(f) { try { f(); r.push('no') } catch (e) { r.push(e.name) } } t(function(){ [].reduce(function(){}) }); t(function(){ [].map() }); t(function(){ new Array(-1) }); t(function(){ [].sort(1) }); t(function(){ [1].with(5, 0) }); r.join()
//// length effects
var a = [1,2,3]; a.length = 1; var b = [1]; b[4] = 9; [a.join(), b.length, b.join(), Array(3).join('x')]

//// element attributes
var a = [1,2,3]; Object.defineProperty(a, 1, {value: 'x', writable: false, enumerable: false}); a[1] = 'y'; var d = Object.getOwnPropertyDescriptor(a, 1); [a.join(), d.writable, d.enumerable, d.configurable, Object.keys(a).join(), a.length]
//// accessor element
var a = [1,2,3]; Object.defineProperty(a, 1, {get: function() { return 'g'; }, configurable: true}); [a[1], a.join(), a.length, a[2], Object.keys(a).join()]
//// accessor in middle then push
var a = [1,2,3]; Object.defineProperty(a, 0, {get: function() { return 7; }}); a.push(4); [a[0], a[3], a.length, a.join()]
//// freeze array
var a = Object.freeze([1,2,3]); var r = []; function t(f) { try { f(); r.push('no') } catch (e) { r.push(e.name) } }
t(function(){ 'use strict'; a[0] = 9 }); t(function(){ 'use strict'; a.push(4) }); t(function(){ 'use strict'; a.length = 0 }); t(function(){ 'use strict'; delete a[0] }); [r.join(), a.join(), Object.isFrozen(a), a.length]
//// seal array
var a = Object.seal([1,2]); a[0] = 5; var r = delete a[1]; [a.join(), r, Object.isSealed(a), Object.isFrozen(a)]
//// preventExtensions array
var a = Object.preventExtensions([1]); a[1] = 2; a.length = 5; [a.length, a[1], Object.isExtensible(a)]
//// length readonly
var a = [1,2,3]; Object.defineProperty(a, 'length', {writable: false}); a[5] = 1; a.length = 0; [a.length, a.join(), Object.getOwnPropertyDescriptor(a, 'length').writable]
//// length truncate stops at nonconfigurable
var a = [1,2,3,4]; Object.defineProperty(a, 2, {value: 'k', configurable: false}); a.length = 0; [a.length, a.join()]
//// huge length
var a = []; a.length = 4294967295; a[4294967294] = 'z'; [a.length, a[4294967294], a[0], Object.keys(a).join()]
//// huge new Array
var a = new Array(4294967295); [a.length, a.indexOf(1, 4294967290)]
//// sparse push
var a = []; a[1000000] = 1; var n = a.push('p'); [a.length, n, a[1000001], a.indexOf('p')]
//// sparse order keys
var a = []; a[5] = 'e'; a[2] = 'b'; a[100000] = 'z'; a.foo = 1; Object.keys(a).join()
//// sparse length shrink
var a = [1,2,3]; a[100000] = 9; a.length = 2; [a.length, a.join(), 100000 in a]
//// define length value
var a = [1,2,3]; Object.defineProperty(a, 'length', {value: 1}); var r = []; try { Object.defineProperty(a, 'length', {value: -1}) } catch (e) { r.push(e.name) } try { Object.defineProperty(a, 'length', {get: function(){}}) } catch (e) { r.push(e.name) } [a.length, r.join()]
//// length coercion order
var log = []; var a = [1,2,3]; Object.defineProperty(a, 'length', {value: {valueOf: function() { log.push('v'); return 2 }}}); [a.length, log.join()]
//// holes then fill
var a = [1,,3]; a.fill(0); var b = new Array(5); b.fill(1, 1, 3); [a.join(), b.join(), 0 in b, 1 in b]
//// sort with holes and sparse
var a = [3,,1,undefined,2]; a.sort(); [a.length, a.join(), 4 in a, 3 in a, 2 in a]
//// reverse sparse
var a = [1]; a[4] = 5; a.reverse(); [a.join(), 0 in a, 3 in a, 4 in a]
//// concat sparse
var a = [1]; a[3] = 4; var c = a.concat([5]); [c.length, c.join(), 1 in c]
//// splice big
var a = []; a[10] = 1; var r = a.splice(5, 3, 'x'); [a.length, r.length, a.join()]
//// defineProperty index past length
var a = [1]; Object.defineProperty(a, 5, {value: 'v', enumerable: true, configurable: true, writable: true}); [a.length, a[5], a.join()]
//// accessor setter on index
var log = []; var a = []; Object.defineProperty(a, 0, {set: function(v) { log.push(v) }, configurable: true}); a[0] = 'q'; [log.join(), a.length, a[0]]
//// inherited setter
var log = []; Object.defineProperty(Array.prototype, 3, {set: function(v) { log.push(v) }, configurable: true}); var a = []; a[3] = 'w'; var r = [log.join(), a.length, a.hasOwnProperty(3)]; delete Array.prototype[3]; r
//// Array.prototype.length
[Array.prototype.length, Array.isArray(Array.prototype), Array.prototype.concat().length]

//// gc map filter
function junk(n) { var j = []; var i = 0; while (i < n) { j[i] = {x: i}; i = i + 1; } return j; }
var a = []; var i = 0; while (i < 40) { a[i] = {v: i}; i = i + 1; }
var m = a.map(function(o) { junk(2000); return {w: o.v * 2}; });
var f = m.filter(function(o) { junk(1500); return o.w % 4 === 0; });
var r = f.reduce(function(acc, o) { junk(1000); return {t: acc.t + o.w}; }, {t: 0});
[m.length, f.length, r.t, m[39].w]
//// gc sort comparator
function junk(n) { var j = []; var i = 0; while (i < n) { j[i] = {x: i}; i = i + 1; } return j; }
var a = []; var i = 0; while (i < 60) { a[i] = {k: (i * 37) % 60, s: 's' + i}; i = i + 1; }
a.sort(function(x, y) { junk(300); return x.k - y.k; });
var ok = true; for (i = 1; i < 60; i++) if (a[i-1].k > a[i].k) ok = false; [ok, a[0].s, a[59].s]
//// gc join toString
function junk(n) { var j = []; var i = 0; while (i < n) { j[i] = {x: i}; i = i + 1; } return j; }
var parts = []; var i = 0; while (i < 30) { parts[i] = {toString: function() { junk(2000); return 'p'; }}; i = i + 1; }
parts.join('-').length
//// gc slice splice concat
function junk(n) { var j = []; var i = 0; while (i < n) { j[i] = {x: i}; i = i + 1; } return j; }
var a = []; var i = 0; while (i < 50) { a[i] = {n: i}; i = i + 1; }
var s = a.slice(10, 40); var sp = a.splice(5, 20, {n: 'new'}); var c = s.concat(sp, a); junk(20000);
[s.length, sp.length, a.length, c.length, c[0].n, c[c.length - 1].n]
//// gc flat flatMap
function junk(n) { var j = []; var i = 0; while (i < n) { j[i] = {x: i}; i = i + 1; } return j; }
var a = [[1,[2]],[3,[4,[5]]]]; var f = a.flatMap(function(x) { junk(3000); return x; }); var g = a.flat(Infinity); [f.length, g.join()]
//// gc getters in generic methods
function junk(n) { var j = []; var i = 0; while (i < n) { j[i] = {x: i}; i = i + 1; } return j; }
var o = {length: 5}; var k = 0; while (k < 5) { (function(k) { Object.defineProperty(o, k, {get: function() { junk(3000); return {v: k}; }, enumerable: true}); })(k); k = k + 1; }
var m = Array.prototype.map.call(o, function(x) { return x.v; }); var r = Array.prototype.reverse.call(o); [m.join(), r === o, o[0].v, o[4].v]
//// callbacks mutate
var a = [1,2,3,4,5]; var seen = []; a.forEach(function(x, i, arr) { seen.push(x); if (i === 1) { arr.pop(); arr.push(9); } }); var b = [1,2,3]; var r = b.map(function(x, i, arr) { if (i === 0) arr.length = 1; return x }); [seen.join(), r.length, r.join()]
//// thisArg and args
var o = {k: 5}; var r = []; [1,2].forEach(function(x, i, arr) { r.push(this.k + x + i + arr.length) }, o); r.join()
//// callback not function
var r = []; ['forEach','map','filter','some','every','find','findIndex','findLast','findLastIndex','flatMap','reduce'].forEach(function(n) { try { [1][n](5); r.push('no') } catch (e) { r.push(e.name) } }); r.join()
//// indexOf from
var a = [1,2,3,2,1]; [a.indexOf(2, 2), a.indexOf(1, -1), a.lastIndexOf(2, 2), a.lastIndexOf(1, -2), a.indexOf(9), a.includes(1, 5), a.includes(1, -1), a.lastIndexOf(2, -9)]
//// splice forms
var r = []; var a = [1,2,3,4,5]; r.push(a.splice().length); r.push(a.splice(2).join()); r.push(a.join()); a = [1,2,3,4,5]; r.push(a.splice(1, 0, 'a', 'b').length); r.push(a.join()); r.push(a.splice(-2, 1).join()); r.push(a.splice(1, undefined).length); r.join('|')
//// slice negative
var a = [1,2,3,4,5]; [a.slice(-2).join(), a.slice(1, -1).join(), a.slice(3, 1).length, a.slice().length, a.slice(undefined, 2).join(), a.slice(-100, 100).length]
//// copyWithin forms
[[1,2,3,4,5].copyWithin(-2).join(), [1,2,3,4,5].copyWithin(0, 3, 4).join(), [1,2,3,4,5].copyWithin(1, 0).join(), [1,2,3,4,5].copyWithin(0, -2, -1).join()]
//// at with
var a = [1,2,3]; [a.at(0), a.at(-1), a.at(3), a.at(-4), a.at(1.9), a.with(-1, 'x').join(), a.toSpliced(0, 1).join(), a.toSorted(function(x, y) { return y - x }).join(), a.join()]
//// join forms
[[1,2,3].join(undefined), [1,2,3].join(null), [1,2,3].join(''), [[1,2],[3]].join(';'), [undefined, null].join('x'), [1,2].join(0)]
//// from forms
var r = []; r.push(Array.from('abc').join()); r.push(Array.from({length: 2, 0: 'a', 1: 'b'}).join()); r.push(Array.from([1,2,3], function(x) { return x * 2 }).join()); r.push(Array.from({length: 3}).length); r.push(Array.from([1,2], function(x) { return this.k + x }, {k: 10}).join()); r.join('|')
//// of from custom constructor
function C(n) { this.n = n; } var x = Array.of.call(C, 'a', 'b'); var y = Array.from.call(C, {length: 2, 0: 'p', 1: 'q'}); [x.n, x[0], x[1], x.length, y.n, y.length, x instanceof C]
//// species like
var a = [1,2,3]; a.constructor = undefined; var r = []; r.push(Array.isArray(a.map(function(x) { return x }))); a.constructor = null; try { a.map(function(x) { return x }) } catch (e) { r.push(e.name) } a.constructor = 1; try { a.slice() } catch (e) { r.push(e.name) } r.join()
//// reduce forms
var r = []; r.push([1,2,3].reduce(function(a, b) { return a + b })); r.push([1,2,3].reduce(function(a, b) { return a + b }, 10)); r.push([,,3].reduce(function(a, b) { return a + b })); r.push([1,2,3].reduceRight(function(a, b) { return a + '' + b })); try { [,,].reduce(function(){}) } catch (e) { r.push(e.name) } r.join('|')
//// unshift shift on arraylike
var o = {length: 2, 0: 'a', 1: 'b'}; Array.prototype.unshift.call(o, 'x', 'y'); var p = Array.prototype.shift.call(o); [o.length, o[0], o[1], o[2], p, o[3]]
//// push on frozen via call
var o = Object.freeze({length: 0}); try { Array.prototype.push.call(o, 1) } catch (e) { e.name }
//// pop empty length
var o = {length: 0}; var r = Array.prototype.pop.call(o); [r, o.length]
//// length string number
var o = {length: '2', 0: 'a', 1: 'b', 2: 'c'}; var p = {length: -5}; var q = {length: NaN}; var r = {length: 2.9, 0: 1, 1: 2, 2: 3}; [Array.prototype.join.call(o), Array.prototype.join.call(p).length, Array.prototype.join.call(q).length, Array.prototype.join.call(r)]
//// sort comparator forms
var r = []; r.push([3,1,2].sort(undefined).join()); r.push([3,1,2].sort(function() { return 0 }).join()); r.push([3,1,2].sort(function(a, b) { return b - a }).join()); r.push(['b', undefined, 'a'].sort().join()); r.push([5,25,100,1].sort().join()); r.push([,'b',,'a'].sort().length); r.join('|')
//// array growth patterns
var a = []; var i = 0; while (i < 5000) { a.push(i); i++; } var s = 0; for (i = 0; i < a.length; i++) s += a[i]; a.length = 10; a.length = 20; [s, a.length, a[10], 15 in a, a.join().length]
//// freeze then sort throws
var a = Object.freeze([3,1,2]); var r; try { a.sort(); r = 'no' } catch (e) { r = e.name } [r, a.join()]
//// frozen push pop shift
var a = Object.freeze([1,2]); var r = []; ['push','pop','shift','unshift','reverse','fill','splice'].forEach(function(m) { try { a[m](1); r.push('no') } catch (e) { r.push(e.name) } }); r.join()
//// sealed length assign
var a = Object.seal([1,2,3]); a.length = 1; var b = Object.seal([1,2,3]); var r; try { 'use strict'; b.pop(); r = 'no' } catch (e) { r = e.name } [a.length, a.join(), r, b.length]
//// getter index + slice map
var a = [1,2,3]; Object.defineProperty(a, 1, {get: function() { return 'G' }, enumerable: true}); [a.slice().join(), a.map(function(x) { return x + '!' }).join(), a.concat().join()]
//// setter-only index read
var a = [1,2]; Object.defineProperty(a, 0, {set: function(v) {}, configurable: true}); [a[0], a.join(), a.indexOf(undefined), a.includes(undefined)]
//// delete nonconfigurable in array
var a = [1,2,3]; Object.defineProperty(a, 2, {value: 3, configurable: false}); var r = delete a[2]; var s = delete a[1]; [r, s, a.length, a.join(), 1 in a]
//// pop nonconfigurable last
var a = [1,2,3]; Object.defineProperty(a, 2, {value: 3, configurable: false}); var r; try { a.pop(); r = 'no' } catch (e) { r = e.name } [r, a.length]
//// shorten with nonconfigurable middle sparse
var a = []; a[10] = 'x'; a[50000] = 'y'; Object.defineProperty(a, 20000, {value: 'k', configurable: false}); a.length = 0; [a.length, a[20000], a[50000], 10 in a]
//// length to uint32 edge
var a = []; var r = []; [4294967295, 4294967296, -1, 1.5, '3', NaN, null].forEach(function(n) { try { a.length = n; r.push(a.length) } catch (e) { r.push(e.name) } }); r.join()
//// array index string keys
var a = []; a['5'] = 1; a['05'] = 2; a['4294967295'] = 3; a['4294967294'] = 4; [a.length, Object.keys(a).join()]
//// large index property then length
var a = []; a[4294967294] = 'last'; var r = []; r.push(a.length); a[4294967295] = 'no'; r.push(a.length); r.push(Object.keys(a).join()); r.join()
//// concat spreads sparse and holes
var a = [1,,3]; var b = [].concat(a, [,5]); [b.length, 1 in b, 3 in b, b.join()]
//// reduce on sparse skipping
var a = []; a[3] = 3; a[7] = 7; var seen = []; a.reduce(function(s, x) { seen.push(x); return s }, 0); [seen.join(), a.length]
//// map preserves holes
var a = [1,,3]; var m = a.map(function(x) { return x * 2 }); [m.length, 1 in m, m.join()]
//// filter forEach delete in callback
var a = [1,2,3,4]; var out = []; a.forEach(function(x, i) { out.push(x); if (i === 0) delete a[1]; if (i === 1) a.length = 3; }); out.join()
//// indexOf proto elements
var p = [10,20,30]; var a = Object.create(Array.prototype); a.length = 3; Array.prototype[1] = 'protoval'; var r = [a.indexOf('protoval'), a.join()]; delete Array.prototype[1]; r
//// array subclass-ish via setPrototypeOf
var o = Object.setPrototypeOf({length: 2, 0: 'a', 1: 'b'}, Array.prototype); [o.join('-'), o.map(function(x) { return x + x }).join(), Array.isArray(o), o.concat([1]).length]
//// Object.entries values keys on sparse
var a = [1]; a[5] = 'f'; a.k = 'v'; [Object.keys(a).join(), Object.values(a).join(), Object.entries(a).length, Object.getOwnPropertyNames(a).join()]
//// for-in over sparse
var a = [1]; a[3] = 'x'; a[100000] = 'y'; a.n = 1; var ks = []; for (var k in a) ks.push(k); ks.join()
//// JSON-ish render of sparse
var a = []; a[3] = 1; a
//// fill big sparse
var a = new Array(10000); a.fill(7, 9998); [a.length, a[9998], a[9999], a[0], 5000 in a]
//// sort stability w/ undefined and holes mix
var a = [,'b',undefined,'a',,'c']; a.sort(); [a.length, a.join('|'), 0 in a, 2 in a, 3 in a, 4 in a]
//// reverse with accessor
var log = []; var a = [1,2,3]; Object.defineProperty(a, 0, {get: function() { log.push('g0'); return 'A' }, set: function(v) { log.push('s0:' + v) }, configurable: true}); a.reverse(); [log.join(), a[2]]
//// copyWithin overlap holes
var a = [1,,3,,5]; a.copyWithin(1, 0); [a.join(), 2 in a, 4 in a]
//// array literal with trailing holes and length
var a = [,]; var b = [1,,]; var c = [,,]; [a.length, b.length, c.length, 0 in c]
//// toSorted/toReversed on sparse yield dense
var a = [3,,1]; var s = a.toSorted(); var r = a.toReversed(); [s.length, 2 in s, s.join(), r.length, 1 in r, r.join()]
//// with RangeError and conversions
var a = [1,2,3]; var r = []; [3, -4, 1.5, '1', NaN].forEach(function(i) { try { r.push(a.with(i, 'x').join()) } catch (e) { r.push(e.name) } }); r.join('|')
//// Array.from edge
var r = []; r.push(Array.from({length: 2.5}).length); r.push(Array.from({length: -1}).length); r.push(Array.from([1,,3]).length); r.push(1 in Array.from([1,,3])); try { Array.from(null) } catch (e) { r.push(e.name) } r.join()
//// ctor forms
var r = []; r.push(new Array('3').length); r.push(Array(2, 3).length); r.push(new Array(0).length); try { new Array(1.5) } catch (e) { r.push(e.name) } try { Array(-1) } catch (e) { r.push(e.name) } r.push(Array.length, Array.name, Array.prototype.constructor === Array); r.join()
//// deep flat
var a = [1]; var i = 0; while (i < 90) { a = [a, 2]; i = i + 1; } a.flat(Infinity).length
//// big sort
var a = []; var i = 0; while (i < 20000) { a[i] = (i * 7919) % 20011; i = i + 1; } a.sort(function(x, y) { return x - y }); [a[0], a[19999], a.length]
//// big join/concat/slice
var a = []; var i = 0; while (i < 30000) { a[i] = i; i = i + 1; } [a.join().length, a.concat(a).length, a.slice(100, 29000).length, a.indexOf(29999), a.map(function(x) { return x }).length]
//// nested callbacks depth
function d(n) { return n === 0 ? 0 : [n].map(function(x) { return d(x - 1) })[0] + 1 } var r; try { r = d(60) } catch (e) { r = e.name } r
//// Array.from with a non-array constructor and a source that is an array
var r = Array.from.call(Object, []); [Array.isArray(r), typeof r, Object.prototype.toString.call(r), r.length, r instanceof Number]
//// Array.from.call(Object, ...) copies array elements into the constructed object
var r = Array.from.call(Object, ['a', 'b']); [Object.prototype.toString.call(r), r.length, r[0], r[1]]
//// Array.from.call with a string source
var r = Array.from.call(Object, 'xy'); [Object.prototype.toString.call(r), r.length, r[0], r[1]]
