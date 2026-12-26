//// header note
// ArrayBuffer, the typed arrays and DataView, compared with QuickJS: construction from every kind
// of source, the integer-indexed property behaviour, each prototype method, species, detaching
// through transfer, and the codec of every element type. Nothing here reads the clock.
//// buffers: the constructor
var r = [typeof ArrayBuffer, ArrayBuffer.length, ArrayBuffer.name, new ArrayBuffer(0).byteLength, new ArrayBuffer(5).byteLength, new ArrayBuffer().byteLength, new ArrayBuffer('3').byteLength, new ArrayBuffer(2.9).byteLength, Object.prototype.toString.call(new ArrayBuffer(1))]; ['-1', -1, 2 ** 53, Infinity, NaN].forEach(function (n) { try { r.push(new ArrayBuffer(n).byteLength); } catch (e) { r.push(e.name); } }); try { ArrayBuffer(1); } catch (e) { r.push(e.name); } r.join()
//// buffers: isView and species
var b = new ArrayBuffer(4); [ArrayBuffer.isView(new Uint8Array(1)), ArrayBuffer.isView(new DataView(b)), ArrayBuffer.isView(b), ArrayBuffer.isView({}), ArrayBuffer.isView(), ArrayBuffer[Symbol.species] === ArrayBuffer, ArrayBuffer.isView.length]
//// buffers: slice
var b = new ArrayBuffer(8); new Uint8Array(b).set([1, 2, 3, 4, 5, 6, 7, 8]); function s(a, c) { return Array.prototype.join.call(new Uint8Array(b.slice(a, c)), ','); } [s(), s(2), s(2, 5), s(-3), s(-3, -1), s(5, 2), s(0, 100), s(100), b.slice(1, 3).byteLength, b.slice.length, b.slice(1) instanceof ArrayBuffer]
//// buffers: slice through a species constructor
class B extends ArrayBuffer {} var b = new B(8); var s = b.slice(2); [s instanceof B, s.byteLength, Object.getPrototypeOf(s) === B.prototype]
//// buffers: slice species errors
function mk(f) { var b = new ArrayBuffer(4); b.constructor = {}; b.constructor[Symbol.species] = f; return b; } var r = []; [function () { return {}; }, function () { return new ArrayBuffer(1); }, function (n) { return new ArrayBuffer(n); }, function () { return 5; }].forEach(function (f) { try { var x = mk(f).slice(0, 4); r.push(x.byteLength); } catch (e) { r.push(e.name); } }); var same = new ArrayBuffer(4); same.constructor = {}; same.constructor[Symbol.species] = function () { return same; }; try { same.slice(); } catch (e) { r.push(e.name); } r.join()
//// buffers: byteLength and friends on a wrong receiver
var r = []; ['byteLength', 'resizable', 'maxByteLength', 'detached'].forEach(function (n) { var g = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, n).get; [{}, 1, new Uint8Array(1), undefined].forEach(function (t) { try { g.call(t); r.push('ok'); } catch (e) { r.push(e.name); } }); }); r.join()
//// buffers: the property list
Object.getOwnPropertyNames(ArrayBuffer.prototype).filter(function (n) { return n.indexOf('mmutable') < 0 && n !== 'resize'; }).sort().join() + '|' + Object.getOwnPropertyNames(ArrayBuffer).sort().join() + '|' + ArrayBuffer.prototype[Symbol.toStringTag]
//// buffers: transfer detaches
var b = new ArrayBuffer(8); new Uint8Array(b)[0] = 9; var c = b.transfer(); [b.byteLength, b.detached, c.byteLength, c.detached, new Uint8Array(c)[0], b === c, c.resizable, b.transfer.length]
//// buffers: transfer to a new length
var b = new ArrayBuffer(4); new Uint8Array(b).set([1, 2, 3, 4]); var c = b.transfer(6); var d = c.transfer(2); [c.byteLength, d.byteLength, Array.prototype.join.call(new Uint8Array(d)), Array.prototype.join.call(new Uint8Array(new ArrayBuffer(3).transfer(5)))]
//// buffers: transfer of a detached buffer and bad lengths
var b = new ArrayBuffer(4); b.transfer(); var r = []; [function () { b.transfer(); }, function () { b.slice(); }, function () { new ArrayBuffer(4).transfer(-1); }, function () { new ArrayBuffer(4).transfer(2 ** 53); }, function () { b.transferToFixedLength(); }].forEach(function (f) { try { f(); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// buffers: transferToFixedLength
var b = new ArrayBuffer(4); var c = b.transferToFixedLength(8); [b.detached, c.byteLength, c.resizable, b.transferToFixedLength.length]
//// buffers: a view on a detached buffer
var b = new ArrayBuffer(8); var a = new Uint8Array(b); var d = new DataView(b); b.transfer(); var r = [a.length, a.byteLength, a.byteOffset, a[0], 0 in a, Object.keys(a).length, a.buffer === b]; try { a.fill(1); } catch (e) { r.push(e.name); } try { d.getInt8(0); } catch (e) { r.push(e.name); } try { new Uint8Array(b); } catch (e) { r.push(e.name); } r.join()
//// typed: the constructors and their lists
['Int8Array', 'Uint8Array', 'Uint8ClampedArray', 'Int16Array', 'Uint16Array', 'Int32Array', 'Uint32Array', 'Float32Array', 'Float64Array'].map(function (n) { var C = globalThis[n]; return [n, C.length, C.name, C.BYTES_PER_ELEMENT, C.prototype.BYTES_PER_ELEMENT, Object.getPrototypeOf(C) === Object.getPrototypeOf(Int8Array), Object.getPrototypeOf(C.prototype) === Object.getPrototypeOf(Int8Array.prototype), C.prototype.constructor === C, Object.getOwnPropertyNames(C).filter(function (n) { return n.indexOf('Base64') < 0 && n.indexOf('Hex') < 0; }).sort().join(), Object.getOwnPropertyNames(C.prototype).filter(function (n) { return n.indexOf('Base64') < 0 && n.indexOf('Hex') < 0; }).sort().join()].join(':'); }).join(';')
//// typed: the abstract constructor
var T = Object.getPrototypeOf(Int8Array); var r = [T.name, T.length, typeof T, Object.getPrototypeOf(T) === Function.prototype, typeof globalThis.TypedArray, T.prototype === Object.getPrototypeOf(Int8Array.prototype), T.prototype.constructor === T]; try { new T(); } catch (e) { r.push(e.name); } try { T(); } catch (e) { r.push(e.name); } try { Int8Array(1); } catch (e) { r.push(e.name); } r.join()
//// typed: the prototype property list
Object.getOwnPropertyNames(Object.getPrototypeOf(Int8Array.prototype)).sort().join() + '|' + Object.getOwnPropertyNames(Object.getPrototypeOf(Int8Array)).sort().join()
//// typed: lengths and names of the prototype methods
var P = Object.getPrototypeOf(Int8Array.prototype); Object.getOwnPropertyNames(P).filter(function (n) { return typeof Object.getOwnPropertyDescriptor(P, n).value === 'function' && n !== 'constructor'; }).sort().map(function (n) { return n + ':' + P[n].length + ':' + P[n].name; }).join()
//// typed: toString and values are shared
var P = Object.getPrototypeOf(Int8Array.prototype); [P.toString === Array.prototype.toString, P[Symbol.iterator] === P.values, P.values.name, P[Symbol.iterator].name]
//// typed: from a length
var r = []; [0, 1, 5, '3', 2.7, undefined, null, true, false].forEach(function (n) { try { r.push(new Uint8Array(n).length); } catch (e) { r.push(e.name); } }); [-1, NaN, Infinity, 2 ** 53, 2 ** 31, {}].forEach(function (n) { try { r.push(new Uint8Array(n).length); } catch (e) { r.push(e.name); } }); r.join()
//// typed: from a list and an iterable
[new Int8Array([1, 2, 3]).join(), new Int8Array([128, -129, 1.9, -1.9, '5', null, undefined, true, 'x']).join(), new Float32Array(new Set([1, 2])).join(), new Uint8Array({length: 3, 0: 7, 2: 9}).join(), new Uint8Array('abc').length]
//// typed: from another typed array
var s = new Float64Array([1.5, -1, 300, NaN]); [new Int8Array(s).join(), new Uint8Array(s).join(), new Uint8ClampedArray(s).join(), new Float32Array(s).join(), new Uint8Array(new Uint8Array([1, 2])).join(), new Int16Array(s).buffer === s.buffer]
//// typed: from an ArrayBuffer
var b = new ArrayBuffer(16); var r = [new Int32Array(b).length, new Int32Array(b, 4).length, new Int32Array(b, 4, 2).length, new Int32Array(b, 16).length, new Int32Array(b, 4).byteOffset, new Int32Array(b, 4, 2).byteLength, new Int32Array(b).buffer === b, new Uint8Array(b, 0, 0).length]; [[b, 1], [b, 20], [b, 4, 4], [b, 4, -1], [b, -4], [new ArrayBuffer(5)], [b, 4, 5]].forEach(function (a) { try { r.push(new (a.length > 2 && a[1] === 4 ? Int32Array : Int32Array)(a[0], a[1], a[2]).length); } catch (e) { r.push(e.name); } }); r.join()
//// typed: shared buffers see each other
var b = new ArrayBuffer(8); var a = new Uint8Array(b), c = new Uint16Array(b), d = new Float32Array(b, 4, 1); a[0] = 1; a[1] = 1; c[1] = 513; d[0] = 1; [c[0], a[2], a[3], Array.prototype.join.call(a)]
//// typed: reading and writing elements
var a = new Int8Array(3); a[0] = 1; a[1] = 'x'; a[2] = {valueOf: function () { return 7; }}; a[3] = 5; a[-1] = 5; a[1.5] = 5; a['1e0'] = 5; a.foo = 1; [a.join(), a.length, a[3], a[-1], a[1.5], a['1e0'], a.foo, Object.keys(a).join(), a['01'], a['-0'], a[Infinity], a[NaN]]
//// typed: writes coerce even when out of range
var n = 0; var a = new Int8Array(1); a[5] = {valueOf: function () { n++; return 1; }}; a[-1] = {valueOf: function () { n++; return 1; }}; a['1.5'] = {valueOf: function () { n++; return 1; }}; [n, a.length, Object.keys(a).join()]
//// typed: canonical numeric keys are not ordinary properties
var a = new Int8Array(2); a['-0'] = 1; a['1.0'] = 2; a['2'] = 3; a['Infinity'] = 4; a['-Infinity'] = 6; [Object.getOwnPropertyNames(a).join(), a['1.0'], a['-0'], a.Infinity, a['-Infinity']]
//// typed: has, delete, defineProperty and descriptors
var a = new Int8Array([5, 6]); var d = Object.getOwnPropertyDescriptor(a, 0); var r = [0 in a, 2 in a, '1.5' in a, '-0' in a, delete a[2], delete a[5], d.value, d.writable, d.enumerable, d.configurable, Object.getOwnPropertyDescriptor(a, 2), Reflect.defineProperty(a, 0, {value: 9}), a[0], Reflect.defineProperty(a, 2, {value: 9}), Reflect.defineProperty(a, 0, {value: 1, writable: false}), Reflect.defineProperty(a, 0, {get: function () {}}), Reflect.defineProperty(a, 0, {configurable: false}), Reflect.defineProperty(a, 0, {enumerable: false}), Reflect.defineProperty(a, 0, {value: 3, writable: true, enumerable: true, configurable: true}), a[0]]; try { delete a[0]; r.push('sloppy'); } catch (e) { r.push(e.name); } r.join()
//// typed: strict-mode delete and write
'use strict'; var a = new Int8Array(2); var r = []; try { delete a[0]; } catch (e) { r.push(e.name); } try { delete a[5]; r.push('ok'); } catch (e) { r.push(e.name); } try { a[5] = 1; r.push('ok'); } catch (e) { r.push(e.name); } r.join()
//// typed: freeze and seal
var r = []; [function () { Object.freeze(new Int8Array(0)); }, function () { Object.freeze(new Int8Array(1)); }, function () { Object.seal(new Int8Array(1)); }, function () { Object.preventExtensions(new Int8Array(1)); }].forEach(function (f) { try { f(); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// typed: the order of own keys
var a = new Int8Array(3); a.z = 1; a.b = 2; a[Symbol.iterator] = 3; [Object.getOwnPropertyNames(a).join(), Reflect.ownKeys(a).length, JSON.stringify(a), JSON.stringify(Object.entries(a))]
//// typed: a typed array on a prototype chain
var a = new Int8Array([1, 2]); var o = Object.create(a); o[0] = 9; o[5] = 9; o['-1'] = 9; var r = [o[0], a[0], Object.keys(o).join(), 5 in o, o[1], 1 in o]; r.join()
//// typed: accessors
var a = new Int16Array(new ArrayBuffer(10), 2, 3); [a.length, a.byteLength, a.byteOffset, a.buffer.byteLength, Object.getOwnPropertyDescriptor(Object.getPrototypeOf(Int16Array.prototype), 'length').get.name, a[Symbol.toStringTag], Object.prototype.toString.call(a)]
//// typed: accessors on the wrong receiver
var T = Object.getPrototypeOf(Int8Array.prototype); var r = []; ['buffer', 'byteLength', 'byteOffset', 'length'].forEach(function (n) { var g = Object.getOwnPropertyDescriptor(T, n).get; [{}, 1, new ArrayBuffer(1), new DataView(new ArrayBuffer(1))].forEach(function (t) { try { g.call(t); r.push('ok'); } catch (e) { r.push(e.name); } }); }); var tag = Object.getOwnPropertyDescriptor(T, Symbol.toStringTag).get; r.push(tag.call({}), tag.call(1), tag.call(new Uint8ClampedArray(1))); r.join()
//// typed: at
var a = new Int8Array([10, 20, 30]); [a.at(0), a.at(-1), a.at(3), a.at(-4), a.at(1.9), a.at('1'), a.at(), a.at(NaN), a.at(Infinity)]
//// typed: join and toString
var a = new Float32Array([1.5, NaN, -0, 1e21]); [a.join(), a.join(''), a.join('-'), a.join(undefined), a.join(null), a.toString(), String(a), a + '', new Int8Array(0).join(), new Int8Array(1).join(',')]
//// typed: toLocaleString
[new Int8Array([1, 2, 3]).toLocaleString(), new Int8Array(0).toLocaleString(), new Float64Array([1.5]).toLocaleString()]
//// typed: fill
var a = new Int8Array(5); [a.fill(1).join(), a.fill(2, 1).join(), a.fill(3, 1, 3).join(), a.fill(4, -2).join(), a.fill(5, -3, -1).join(), a.fill(300).join(), a.fill('7', 0, 2).join(), a.fill().join(), a.fill(1, 3, 1).join(), a.fill(9, 1, 1e9).join(), a.fill(1) === a]
//// typed: fill coerces the value once and first
var n = 0; var a = new Int8Array(3); a.fill({valueOf: function () { n++; return 1; }}); [n, a.join()]
//// typed: reverse
var a = new Int8Array([1, 2, 3, 4]); var e = new Int8Array(0); var o = new Int8Array([1]); [a.reverse().join(), a.reverse() === a, e.reverse().length, o.reverse().join(), new Int8Array([1, 2, 3]).reverse().join(), new Int8Array([1, 2, 3]).toReversed().join()]
//// typed: indexOf, lastIndexOf and includes
var a = new Float64Array([1, 2, NaN, 2, -0, 0]); [a.indexOf(2), a.indexOf(2, 2), a.indexOf(2, -3), a.indexOf(NaN), a.indexOf(0), a.indexOf(-0), a.indexOf('2'), a.lastIndexOf(2), a.lastIndexOf(2, 2), a.lastIndexOf(2, -4), a.lastIndexOf(2, -10), a.lastIndexOf(NaN), a.includes(NaN), a.includes(2, 4), a.includes(0), a.includes(-0), a.includes('2'), a.includes(undefined), a.includes(1, -100), a.indexOf(1, Infinity), a.lastIndexOf(1, -Infinity), new Int8Array(0).includes(1), a.indexOf(), a.includes()]
//// typed: copyWithin
function c() { var a = new Int8Array([1, 2, 3, 4, 5]); return a.copyWithin.apply(a, arguments).join(); } [c(0, 3), c(1, 3), c(1, 2, 4), c(0, -2), c(-2, 0, 2), c(0, 1, -1), c(3, 0), c(2, 2), c(), c(0, 0, 100), c(100, 0)]
//// typed: copyWithin on different element sizes
var a = new Int16Array([1, 2, 3, 4, 5, 6]); a.copyWithin(2, 0, 3); a.join()
//// typed: set from an array
var a = new Int8Array(5); a.set([1, 2]); a.set([7, 8], 3); var r = [a.join()]; [[[1, 2, 3], 4], [[1], -1], [[1], Infinity], [[], 5], [[], 6]].forEach(function (x) { try { a.set(x[0], x[1]); r.push('ok'); } catch (e) { r.push(e.name); } }); r.push(a.set.length, a.set([1]), a.set('45', 1), a.join()); r.join()
//// typed: set from a typed array
var a = new Int16Array(6); a.set(new Int8Array([1, -2, 3])); a.set(new Float32Array([1.9, -1.9]), 4); var r = [a.join()]; var b = new Uint8Array([1, 2, 3, 4]); b.set(b.subarray(0, 3), 1); r.push(b.join()); var c = new Uint8Array([1, 2, 3, 4]); c.set(c.subarray(1), 0); r.push(c.join()); var d = new Uint8Array(new ArrayBuffer(8)); new Uint16Array(d.buffer).set(new Uint8Array([1, 2, 3, 4]), 0); r.push(d.join()); r.join()
//// typed: set coerces and tolerates getters
var a = new Int8Array(3); var o = {length: 3, get 0() { return 5; }, 1: {valueOf: function () { return 6; }}, 2: 'x'}; a.set(o); a.join()
//// typed: slice
var a = new Int8Array([1, 2, 3, 4, 5]); var s = a.slice(1, 3); [a.slice().join(), a.slice(2).join(), a.slice(-2).join(), a.slice(1, -1).join(), a.slice(3, 1).length, s.join(), s.buffer === a.buffer, s.buffer.byteLength, a.slice(1, 3) instanceof Int8Array, new Int16Array([1, 2, 3]).slice(1).join()]
//// typed: slice through species
class S extends Int8Array {} var a = new S([1, 2, 3]); var s = a.slice(1); [s instanceof S, s.join(), Object.getPrototypeOf(s) === S.prototype, a.map(function (x) { return x * 2; }) instanceof S, a.filter(function () { return true; }) instanceof S, a.subarray(1) instanceof S]
//// typed: species to another element type
var a = new Int8Array([1, 2, 300]); a.constructor = {}; a.constructor[Symbol.species] = Float32Array; [a.slice().constructor === Float32Array, a.slice().join(), a.map(function (x) { return x + 0.5; }).join(), a.filter(function (x) { return x > 1; }).join()]
//// typed: species errors
var r = []; [function () { return {}; }, function () { return new Int8Array(1); }, function () { return new Int8Array(5); }, undefined, null, 3].forEach(function (f) { var a = new Int8Array([1, 2, 3]); a.constructor = {}; a.constructor[Symbol.species] = f; try { r.push(a.slice().length); } catch (e) { r.push(e.name); } }); var a = new Int8Array(1); a.constructor = 5; try { a.slice(); } catch (e) { r.push(e.name); } a.constructor = undefined; r.push(a.slice().length); r.join()
//// typed: subarray
var a = new Int16Array([1, 2, 3, 4, 5]); var s = a.subarray(1, 4); s[0] = 9; [a.join(), s.join(), s.byteOffset, s.length, s.buffer === a.buffer, a.subarray(3).join(), a.subarray(-2).join(), a.subarray(2, 1).length, a.subarray().length, a.subarray(1, 3).subarray(1).join(), a.subarray.length]
//// typed: map
var a = new Int8Array([1, 2, 3]); var seen = []; var m = a.map(function (x, i, arr) { seen.push(x + ':' + i + ':' + (arr === a) + ':' + (this === undefined || this === globalThis)); return x * 100; }); [m.join(), seen.join(), m instanceof Int8Array, a.map(function (x) { return x; }, 1).length, a.map.length]
//// typed: filter
var a = new Int8Array([1, 2, 3, 4]); [a.filter(function (x) { return x % 2; }).join(), a.filter(function () { return false; }).length, a.filter(function (x, i) { return i > 1; }).join(), a.filter(Boolean) instanceof Int8Array]
//// typed: forEach, every, some
var a = new Int8Array([1, 2, 3]); var s = []; a.forEach(function (x, i) { s.push(x * i); }); [s.join(), a.every(function (x) { return x > 0; }), a.every(function (x) { return x > 1; }), a.some(function (x) { return x > 2; }), a.some(function (x) { return x > 3; }), new Int8Array(0).every(function () { return false; }), new Int8Array(0).some(function () { return true; }), a.forEach(function () {})]
//// typed: find family
var a = new Int8Array([5, 6, 7, 8]); [a.find(function (x) { return x > 5; }), a.findIndex(function (x) { return x > 5; }), a.findLast(function (x) { return x < 8; }), a.findLastIndex(function (x) { return x < 8; }), a.find(function (x) { return x > 9; }), a.findIndex(function (x) { return x > 9; }), a.findLast(function (x) { return x > 9; }), a.findLastIndex(function (x) { return x > 9; })]
//// typed: reduce and reduceRight
var a = new Int8Array([1, 2, 3, 4]); var r = [a.reduce(function (s, x) { return s + x; }), a.reduce(function (s, x) { return s + x; }, 10), a.reduceRight(function (s, x) { return s + '' + x; }), a.reduceRight(function (s, x) { return s + '' + x; }, ''), a.reduce(function (s, x, i) { return s + i; }, 0), a.reduce(function (s, x, i, o) { return o === a ? s + 1 : s; }, 0)]; try { new Int8Array(0).reduce(function () {}); } catch (e) { r.push(e.name); } try { new Int8Array(0).reduceRight(function () {}); } catch (e) { r.push(e.name); } r.push(new Int8Array(0).reduce(function () {}, 'init')); r.join()
//// typed: callbacks must be callable
var a = new Int8Array(1); var r = []; ['forEach', 'map', 'filter', 'every', 'some', 'find', 'findIndex', 'findLast', 'findLastIndex', 'reduce', 'reduceRight'].forEach(function (n) { [undefined, 1, {}, null].forEach(function (f) { try { a[n](f); r.push('ok'); } catch (e) { r.push(e.name); } }); }); r.join()
//// typed: sort
[new Int8Array([3, 1, 2]).sort().join(), new Float64Array([3, NaN, -0, 0, -1, Infinity, -Infinity, 1]).sort().join(), Object.is(new Float64Array([0, -0]).sort()[0], -0), new Uint8Array([10, 9, 100, 1]).sort().join(), new Int8Array([3, 1, 2]).sort(function (a, b) { return b - a; }).join(), new Int8Array([3, 1, 2]).sort(undefined).join(), new Int8Array(0).sort().length, new Int8Array([2, 1]).sort() instanceof Int8Array, new Int8Array([5, 4, 3, 2, 1, 0]).sort(function (a, b) { return 0; }).join()]
//// typed: sort comparator rules
var r = []; [null, 1, {}, 'x'].forEach(function (c) { try { new Int8Array(2).sort(c); r.push('ok'); } catch (e) { r.push(e.name); } }); try { new Int8Array(2).sort(function () { throw new RangeError('boom'); }); } catch (e) { r.push(e.name); } var calls = 0; new Int8Array([3, 2, 1]).sort(function (a, b) { calls++; return a - b; }); r.push(calls > 0); r.push(new Int8Array([1, 2, 3, 4]).sort(function (a, b) { return NaN; }).join()); r.join()
//// typed: stability of sort
var a = new Uint8Array([5, 3, 5, 1, 3, 5]); var order = []; a.sort(function (x, y) { return (x % 2) - (y % 2); }); a.join()
//// typed: toSorted, toReversed and with
var a = new Int8Array([3, 1, 2]); var r = [a.toSorted().join(), a.toSorted(function (x, y) { return y - x; }).join(), a.toReversed().join(), a.with(1, 9).join(), a.with(-1, 8).join(), a.join(), a.toSorted() === a, a.toSorted().buffer === a.buffer, a.with(0, 300).join()]; [3, -4, 1.5, NaN].forEach(function (i) { try { r.push(a.with(i, 1).join()); } catch (e) { r.push(e.name); } }); try { a.toSorted(1); } catch (e) { r.push(e.name); } r.join()
//// typed: iteration
var a = new Int8Array([7, 8]); [[...a].join(), [...a.keys()].join(), [...a.values()].join(), [...a.entries()].join(';'), Array.from(a).join(), Object.prototype.toString.call(a.values()), a.values().next().value, Array.prototype.slice.call(a).join(), [...a][Symbol.iterator] === Array.prototype[Symbol.iterator]]
//// typed: Array methods apply to typed arrays
var a = new Int8Array([3, 1, 2]); [Array.prototype.map.call(a, function (x) { return x * 2; }).join(), Array.prototype.slice.call(a, 1).join(), Array.prototype.concat.call([], a).length, Array.prototype.includes.call(a, 2), Array.prototype.join.call(a, '+'), Array.isArray(a), Array.prototype.indexOf.call(a, 2), Array.from(a, function (x) { return x + 1; }).join(), Array.of.call(Int8Array, 1, 2).length]
//// typed: from
var r = [Int8Array.from([1, 2, 3]).join(), Int8Array.from('123').join(), Int8Array.from({length: 2, 0: 5, 1: 6}).join(), Int8Array.from([1, 2], function (x, i) { return x * 10 + i; }).join(), Int8Array.from(new Set([4, 5])).join(), Int8Array.from([1, 2], function (x) { return this.k + x; }, {k: 100}).join(), Int8Array.from.length, Int8Array.from([]).length, Float32Array.from([1.5]) instanceof Float32Array, Int8Array.from(new Int16Array([1, 2])).join()]; [undefined, null, 1].forEach(function (s) { try { r.push(Int8Array.from(s).length); } catch (e) { r.push(e.name); } }); try { Int8Array.from([], 1); } catch (e) { r.push(e.name); } try { Int8Array.from.call({}, []); } catch (e) { r.push(e.name); } try { Int8Array.from.call(Array, []); } catch (e) { r.push(e.name); } r.join()
//// typed: of
var r = [Int8Array.of(1, 2, 3).join(), Int8Array.of().length, Uint8Array.of(300).join(), Int8Array.of.length, Float64Array.of(1.5) instanceof Float64Array]; try { Int8Array.of.call({}, 1); } catch (e) { r.push(e.name); } try { Int8Array.of.call(Array, 1); } catch (e) { r.push(e.name); } r.join()
//// typed: from and of with a subclass
class S extends Int8Array {} var a = S.from([1, 2]); var b = S.of(3); [a instanceof S, a.join(), b instanceof S, b.join(), S.from === Int8Array.from]
//// typed: methods on the wrong receiver
var r = []; var T = Object.getPrototypeOf(Int8Array.prototype); ['at', 'copyWithin', 'entries', 'every', 'fill', 'filter', 'find', 'findIndex', 'findLast', 'findLastIndex', 'forEach', 'includes', 'indexOf', 'join', 'keys', 'lastIndexOf', 'map', 'reduce', 'reduceRight', 'reverse', 'set', 'slice', 'some', 'sort', 'subarray', 'toLocaleString', 'toReversed', 'toSorted', 'values', 'with'].forEach(function (n) { [{}, [], 1, undefined, new ArrayBuffer(1)].forEach(function (t) { try { T[n].call(t, function () {}); r.push('ok'); } catch (e) { r.push(e.name); } }); }); r.join()
//// typed: element codec of each type
function f(C, v) { return String(new C([v])[0]); } var vals = [0, -0, 1, -1, 1.5, -1.5, 127, 128, 255, 256, 32768, 65536, 2147483648, 4294967296, 4294967295, 1e10, -1e10, NaN, Infinity, -Infinity, 0.1, 16777217, 1e40, 1e-50, 5e-324]; ['Int8Array', 'Uint8Array', 'Uint8ClampedArray', 'Int16Array', 'Uint16Array', 'Int32Array', 'Uint32Array', 'Float32Array', 'Float64Array'].map(function (n) { return vals.map(function (v) { return f(globalThis[n], v); }).join(); }).join(';')
//// typed: Uint8Clamped rounds half to even
new Uint8ClampedArray([0.5, 1.5, 2.5, 3.5, 254.5, 255.5, 0.49999, 0.50001, -0.5, 254.4999]).join()
//// typed: Float32 rounds to nearest
var a = new Float32Array(1); [0.1, 0.5, 16777217, 3.4028235677973366e38, 3.4028236e38, 1e-46, 1.401298464324817e-45, 7e-46].map(function (v) { a[0] = v; return a[0]; }).join()
//// typed: negative zero survives in floats
[Object.is(new Float64Array([-0])[0], -0), Object.is(new Float32Array([-0])[0], -0), Object.is(new Int8Array([-0])[0], 0), Object.is(new Float32Array([-1e-60])[0], -0)]
//// typed: NaN has one pattern
var f = new Float64Array(1); f[0] = NaN; var u = new Uint8Array(f.buffer); var g = new Float32Array(1); g[0] = NaN; var v = new Uint8Array(g.buffer); [Array.prototype.join.call(u), Array.prototype.join.call(v)]
//// typed: little-endian layout
var b = new ArrayBuffer(8); var u = new Uint8Array(b); new Uint32Array(b)[0] = 0x01020304; new Uint16Array(b)[2] = 0x0506; new Int8Array(b)[7] = -2; u.join()
//// typed: Float64 bytes
var b = new ArrayBuffer(8); new Float64Array(b)[0] = 1; new Float32Array(new ArrayBuffer(4)); Array.prototype.join.call(new Uint8Array(b))
//// dataview: the constructor
var b = new ArrayBuffer(16); var r = [DataView.length, DataView.name, new DataView(b).byteLength, new DataView(b, 4).byteLength, new DataView(b, 4, 8).byteLength, new DataView(b, 4).byteOffset, new DataView(b).buffer === b, new DataView(b, 16).byteLength, Object.prototype.toString.call(new DataView(b))]; [[b, 17], [b, 4, 13], [b, -1], [b, 0, -1], [{}], [1], [], [new Uint8Array(1)]].forEach(function (a) { try { new DataView(a[0], a[1], a[2]); r.push('ok'); } catch (e) { r.push(e.name); } }); try { DataView(b); } catch (e) { r.push(e.name); } r.join()
//// dataview: getters and setters
var d = new DataView(new ArrayBuffer(16)); d.setInt8(0, -1); d.setUint8(1, 255); d.setInt16(2, -2); d.setUint16(4, 65535, true); d.setInt32(6, -3); d.setUint32(8, 4294967295, true); d.setFloat32(12, 1.5); [d.getInt8(0), d.getUint8(0), d.getUint8(1), d.getInt16(2), d.getUint16(2), d.getInt16(2, true), d.getUint16(4), d.getUint16(4, true), d.getInt32(6), d.getUint32(6), d.getUint32(8, true), d.getInt32(8, true), d.getFloat32(12), d.getFloat32(12, true), new Uint8Array(d.buffer).join()]
//// dataview: float64 and endianness
var d = new DataView(new ArrayBuffer(8)); d.setFloat64(0, Math.PI); var a = d.getFloat64(0); var b = d.getFloat64(0, true); d.setFloat64(0, -0, true); [a, b, Object.is(d.getFloat64(0, true), -0), new Uint8Array(d.buffer).join()]
//// dataview: setters coerce and return undefined
var d = new DataView(new ArrayBuffer(8)); var r = [d.setInt8(0, 300), d.getInt8(0), d.setUint8(0, -1), d.getUint8(0), d.setInt16(0, '5'), d.getInt16(0), d.setFloat32(0, 0.1), d.getFloat32(0), d.setInt8(0), d.getInt8(0), d.setInt32(0, NaN), d.getInt32(0)]; r.join()
//// dataview: out of range and bad indices
var d = new DataView(new ArrayBuffer(8), 2, 4); var r = []; [[0, 4], [1, 4], [3, 4], [4, 4], [-1, 1], [2 ** 53, 1], ['1', 1], [1.9, 1], [undefined, 1], [NaN, 1]].forEach(function (a) { try { r.push(d.getUint8(a[0]) + ''); d.getInt32(a[0]); r.push('ok'); } catch (e) { r.push(e.name); } }); try { d.setInt16(3, 1); } catch (e) { r.push(e.name); } try { d.setInt16(-1, 1); } catch (e) { r.push(e.name); } r.join()
//// dataview: a view into the middle of a buffer
var b = new ArrayBuffer(8); var d = new DataView(b, 2, 4); d.setUint8(0, 7); d.setUint8(3, 9); Array.prototype.join.call(new Uint8Array(b))
//// dataview: argument order of coercions
var order = []; function c(n, v) { return {valueOf: function () { order.push(n); return v; }}; } var d = new DataView(new ArrayBuffer(8)); d.setInt8(c('i', 0), c('v', 1)); d.getInt8(c('g', 0)); d.setInt16(c('i2', 0), c('v2', 1), c('e', true)); order.join()
//// dataview: the property list
Object.getOwnPropertyNames(DataView.prototype).filter(function (n) { return n.indexOf('Big') < 0 && n.indexOf('Float16') < 0; }).sort().join() + '|' + DataView.prototype[Symbol.toStringTag] + '|' + ['getInt8', 'setInt8', 'getFloat64', 'setFloat64'].map(function (n) { return DataView.prototype[n].length + DataView.prototype[n].name; }).join()
//// dataview: wrong receivers
var r = []; var P = DataView.prototype; ['getInt8', 'setInt8', 'buffer', 'byteLength', 'byteOffset'].forEach(function (n) { var f = typeof Object.getOwnPropertyDescriptor(P, n).value === 'function' ? P[n] : Object.getOwnPropertyDescriptor(P, n).get; [{}, 1, new Int8Array(1), new ArrayBuffer(1), undefined].forEach(function (t) { try { f.call(t, 0, 0); r.push('ok'); } catch (e) { r.push(e.name); } }); }); r.join()
//// subclassing
class A extends Uint8Array { sum() { return this.reduce(function (a, b) { return a + b; }, 0); } } class B extends ArrayBuffer { } class D extends DataView { } var a = new A([1, 2, 3]); var d = new D(new B(4)); [a.sum(), a instanceof Uint8Array, a.length, Object.prototype.toString.call(a), new A(2).length, d instanceof DataView, d.byteLength, new A(new B(4)).length, a.slice(1).sum()]
//// Reflect.construct with a new target
function F() {} F.prototype = Object.create(Uint8Array.prototype); var a = Reflect.construct(Uint8Array, [3], F); var b = Reflect.construct(ArrayBuffer, [4], F); [Object.getPrototypeOf(a) === F.prototype, a.length, Uint8Array.prototype.join.call(a), Object.getPrototypeOf(b) === F.prototype, Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, 'byteLength').get.call(b)]
//// typed arrays and JSON, Object helpers
var a = new Uint8Array([1, 2]); [JSON.stringify(a), JSON.stringify({a: a}), Object.assign({}, a)[1], Object.entries(a).join(), Object.values(a).join(), JSON.stringify(Object.getOwnPropertyDescriptors(a)), Object.isFrozen(new Int8Array(0)), Object.isExtensible(a), Object.isSealed(a)]
//// typed arrays as Map keys and with Symbol.toPrimitive
var a = new Uint8Array([1, 2]); var m = new Map([[a, 'x']]); [m.get(a), m.get(new Uint8Array([1, 2])), a + '', `${a}`, a == '1,2', [a] + '', String(new Float64Array([0.5, 2]))]
//// typed arrays with a getter-defining prototype
Object.defineProperty(Int8Array.prototype, 'extra', {get: function () { return this.length * 2; }, configurable: true}); var a = new Int8Array(3); var r = [a.extra, a.hasOwnProperty('extra'), 'extra' in a]; delete Int8Array.prototype.extra; r.push(a.extra); r.join()
//// a larger fill and loop
var a = new Int32Array(1000); for (var i = 0; i < a.length; i++) a[i] = i * i; var s = 0; for (var i = 0; i < a.length; i++) s += a[i]; [s, a[999], a.slice(990).join(), a.indexOf(250000), a.lastIndexOf(0), a.subarray(10, 13).join(), new Uint8Array(a.buffer, 4, 4).join()]
//// typed arrays and garbage collection
var keep = []; for (var i = 0; i < 1200; i++) { var a = new Uint8Array(1000); a[999] = i % 256; if (i % 50 === 0) keep.push(a); } var s = 0; keep.forEach(function (a) { s += a[999] + a.length; }); [keep.length, s]
//// resizable: a length-tracking array follows the buffer
var b = new ArrayBuffer(8, { maxByteLength: 16 }); var t = new Uint8Array(b); var out = [b.resizable, b.maxByteLength, t.length]; b.resize(12); out.push(t.length, b.byteLength); b.resize(4); out.push(t.length); out.join()
//// resizable: a fixed-length array goes out of bounds and back
var b = new ArrayBuffer(8, { maxByteLength: 16 }); var f = new Uint8Array(b, 0, 4); var out = [f.length]; b.resize(2); out.push(f.length, f.byteLength, f.byteOffset); b.resize(8); out.push(f.length, f.byteOffset); out.join()
//// resizable: an offset array tracking the end
var b = new ArrayBuffer(8, { maxByteLength: 16 }); var t = new Uint16Array(b, 2); var out = [t.length]; b.resize(3); out.push(t.length); b.resize(1); out.push(t.length, t.byteOffset); out.join()
//// resizable: subarray of a length-tracking array
var b = new ArrayBuffer(4, { maxByteLength: 8 }); var t = new Uint8Array(b); var s = t.subarray(1); var u = t.subarray(1, 3); b.resize(8); [s.length, u.length].join()
//// resizable: constructor limits
var r = []; try { new ArrayBuffer(8, { maxByteLength: 4 }); r.push('no throw'); } catch (e) { r.push(e.name); } var b = new ArrayBuffer(4); try { b.resize(2); r.push('no throw'); } catch (e) { r.push(e.name); } r.push(b.resizable, b.maxByteLength); var c = new ArrayBuffer(4, { maxByteLength: 8 }); try { c.resize(9); r.push('no throw'); } catch (e) { r.push(e.name); } r.join()
//// resizable: a DataView tracks the buffer
var b = new ArrayBuffer(4, { maxByteLength: 8 }); var d = new DataView(b, 2); var r = [d.byteLength]; b.resize(8); r.push(d.byteLength); b.resize(1); try { d.getInt8(0); } catch (e) { r.push(e.name); } r.join()
//// resizable: iteration sees a resize
var b = new ArrayBuffer(4, { maxByteLength: 8 }); var t = new Uint8Array(b); var n = 0; for (var x of t) { n++; if (n === 1) b.resize(6); } n
//// resizable: transfer keeps the maximum, transferToFixedLength drops it
var b = new ArrayBuffer(4, { maxByteLength: 8 }); var c = b.transfer(); var r = [c.resizable, c.maxByteLength, b.detached]; var d = c.transferToFixedLength(6); r.push(d.resizable, d.byteLength, c.detached); r.join()
//// resizable: methods on an out-of-bounds array throw
var b = new ArrayBuffer(8, { maxByteLength: 16 }); var f = new Uint8Array(b, 4, 4); b.resize(6); var r = []; ['fill', 'join', 'reverse', 'sort'].forEach(function (m) { try { f[m](0); r.push('no throw'); } catch (e) { r.push(e.name); } }); r.join()
//// names that spell a number and names that nearly do
var t=new Uint8Array(3);t.x=1;['1','-0','1.5','1e21','1e+21','123456789012345680000','1234567890123456789','0.000001','1e-7','0.0000001','5e-324','4.2560181230567925e-307','-4.2560181230567925e-307','1.7976931348623157e+308','2.4703282292062327208e-324','2.00000000000000000000','00000000000000000000000001','Infinity','-Infinity','0.1','0.10','-1.2345678901234567e-300','1000000000000000000000000000','0.00012345678901234567'].map(k=>[Reflect.set(t,k,9),k in t,Object.hasOwn(t,k)].map(Number).join('')).join()+Object.keys(t).length
