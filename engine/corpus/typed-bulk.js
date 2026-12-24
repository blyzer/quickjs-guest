//// sort of random and special bytes, every kind
var s = 7; function rnd() { s = (Math.imul(s, 1103515245) + 12345) | 0; return s >>> 16 & 255 } [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float16Array, Float32Array, Float64Array, BigInt64Array, BigUint64Array].map(function (K) { var b = new Uint8Array(1600); for (var i = 0; i < 1600; i++) b[i] = i < 800 ? rnd() : [0, 0, 128, 255, 127, 1][rnd() % 6]; var a = new K(b.buffer).sort(), bad = 0; for (var i = 1; i < a.length; i++) if (a[i] < a[i - 1] || (a[i - 1] !== a[i - 1] && a[i] === a[i])) bad++; return bad + '/' + a[0] + '/' + a[a.length >> 1] }).join()
//// sort equals the comparator sort, every kind
var s = 9; function rnd() { s = (Math.imul(s, 1103515245) + 12345) | 0; return s / 1000 } [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float16Array, Float32Array, Float64Array].map(function (K) { var a = new K(777).map(rnd), x = a.toSorted(), y = a.toSorted(function (p, q) { return p - q }); a.sort(); return a.join() === y.join() && x.join() === y.join() }).join()
//// sort of zeros, NaN and infinities
[Float16Array, Float32Array, Float64Array].map(function (K) { return new K([0, NaN, -0, 1, -Infinity, -1, 0, Infinity, -0, NaN]).sort().join('/') + Object.is(new K([0, -0]).sort()[0], -0) }).join()
//// sort only the elements of a view
var b = new Uint16Array([9, 8, 7, 6, 5, 4, 3]); new Uint16Array(b.buffer, 4, 3).sort(); new Int16Array(b.buffer, 0, 2).sort(); b.join()
//// sort of nothing and of one
[new Uint8Array(0).sort().length, new Float64Array([3]).sort().join(), new Uint8Array(0).toSorted().length].join()
//// a comparator that returns NaN, strings and objects
new Uint8Array([3, 1, 2]).sort(function () { return NaN }).join() + '|' + new Uint8Array([3, 1, 2]).sort(function (a, b) { return String(a - b) }).join()
//// join with separators
[new Uint8Array(3).join(''), new Uint8Array(3).join('--'), new Uint8Array(2).join(null), new Uint8Array(2).join('\ud83d').length, new Uint8Array(2).join('é'), new Uint8Array(0).join('x').length].join('|')
//// join keeps a lone surrogate
new Uint8Array(2).join('\ud83d').charCodeAt(1)
//// join when the separator shrinks the buffer
var b = new ArrayBuffer(4, { maxByteLength: 8 }), t = new Uint8Array(b).fill(7); t.join({ toString: function () { b.resize(2); return '+' } })
//// toLocaleString when a call shrinks the buffer
var b = new ArrayBuffer(4, { maxByteLength: 8 }), t = new Uint8Array(b).fill(7), old = Number.prototype.toLocaleString, n = 0; Number.prototype.toLocaleString = function () { n++; b.resize(2); return 'x' }; var r = t.toLocaleString(); Number.prototype.toLocaleString = old; r + n
//// construct from an array-like reads and converts one element at a time
var log = []; function v(n) { return { valueOf: function () { log.push('v' + n); return n } } } var o = { length: 3 }; [0, 1, 2].forEach(function (i) { Object.defineProperty(o, i, { get: function () { log.push('g' + i); return v(i) } }) }); [new Uint8Array(o).join('/'), log.join('/')].join()
//// construct from an iterable reads them all first
var log = []; function v(n) { return { valueOf: function () { log.push('v' + n); return n } } } var g = { *[Symbol.iterator]() { for (var i = 0; i < 3; i++) { log.push('g' + i); yield v(i) } } }; [new Uint8Array(g).join('/'), log.join('/')].join()
//// from an iterable with a map function
var log = []; var g = { *[Symbol.iterator]() { for (var i = 0; i < 3; i++) { log.push('g' + i); yield i } } }; [Uint8Array.from(g, function (x, i) { log.push('m' + i); return x * 2 }).join('/'), log.join('/')].join()
//// from an array-like with a map function
var log = []; var o = { length: 2, get 0() { log.push('g0'); return 5 }, get 1() { log.push('g1'); return 6 } }; [Uint8Array.from(o, function (x, i) { log.push('m' + i); return x * 2 }).join('/'), log.join('/')].join()
//// an iterator that throws
var n = 0; try { new Uint8Array({ [Symbol.iterator]: function () { return { next: function () { if (n++ === 2) throw new RangeError('x'); return { done: false, value: 1 } }, return: function () { n = 100 } } } }) } catch (e) { e.name + n }
//// fill clamps after the buffer shrank
var b = new ArrayBuffer(8, { maxByteLength: 8 }), t = new Uint8Array(b); t.fill({ valueOf: function () { b.resize(5); return 3 } }, 2); b.resize(8); t.join()
//// fill of an empty and a reversed range
var t = new Uint8Array(4); [t.fill(1, 3, 1).join('/'), t.fill(2, 4).join('/'), t.fill(3, -1).join('/')].join()
//// resize keeps the bytes and clears the new ones
var b = new ArrayBuffer(4, { maxByteLength: 64 }), t = new Uint8Array(b), out = []; t.fill(9); [6, 2, 5, 0, 3, 64, 1, 4, 4].forEach(function (n) { b.resize(n); out.push(t.join('')); t.fill(9, 1, 2) }); out.join()
//// transfer keeps the bytes
var b = new Uint8Array([1, 2, 3, 4]).buffer, c = b.transfer(6), d = c.transferToFixedLength(2); [b.detached, c.detached, new Uint8Array(d).join('/'), b.byteLength].join()
//// ArrayBuffer slice through a species buffer
var b = new Uint8Array([1, 2, 3, 4]).buffer, big = new Uint8Array(6).fill(7).buffer; b.constructor = {}; b.constructor[Symbol.species] = function () { return big }; b.slice(1, 3) === big && new Uint8Array(big).join()
//// slice onto the same bytes copies forward
var b = new ArrayBuffer(8), t = new Uint8Array(b); t.set([1, 2, 3, 4, 5, 6, 7, 8]); t.constructor = {}; t.constructor[Symbol.species] = function (n) { return new Uint8Array(b, 2, n) }; t.slice(0, 5); t.join()
//// a set over the same buffer, one kind
var t = new Uint16Array([1, 2, 3, 4, 5, 6]); t.set(t.subarray(0, 4), 2); var u = new Uint16Array([1, 2, 3, 4, 5, 6]); u.set(u.subarray(2), 0); [t.join('/'), u.join('/')].join()
//// a copy from a view with an offset
var s = new Uint8Array([0, 0, 1, 0, 2, 0, 3, 0]); [new Float32Array(new Uint16Array(s.buffer, 2, 3)).join('/'), new Uint16Array(new Uint16Array(s.buffer, 2)).join('/')].join()
//// an array over a resizable buffer cannot be made non-extensible
[new Uint8Array(new ArrayBuffer(4, { maxByteLength: 4 })), new Uint8Array(new ArrayBuffer(4, { maxByteLength: 4 }), 0, 0), new Uint8Array(new ArrayBuffer(4)), new Uint8Array(0)].map(function (t) { return ['freeze', 'seal', 'preventExtensions'].map(function (m) { try { Object[m](t); return 'ok' } catch (e) { return e.name } }).join('/') + Reflect.preventExtensions(t) + Object.isExtensible(t) + Object.isFrozen(t) }).join()
