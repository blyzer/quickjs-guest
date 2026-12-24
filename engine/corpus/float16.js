//// the global and its properties
[typeof Float16Array, Float16Array.name, Float16Array.length, Float16Array.BYTES_PER_ELEMENT, Float16Array.prototype.BYTES_PER_ELEMENT, Object.getPrototypeOf(Float16Array) === Object.getPrototypeOf(Int8Array), Object.getOwnPropertyNames(Float16Array).sort().join('/'), Object.getOwnPropertyNames(Float16Array.prototype).sort().join('/')].join()
//// property attributes
[[globalThis, 'Float16Array'], [Float16Array, 'BYTES_PER_ELEMENT'], [Float16Array, 'prototype'], [Math, 'f16round'], [DataView.prototype, 'getFloat16'], [DataView.prototype, 'setFloat16']].map(function (p) { var d = Object.getOwnPropertyDescriptor(p[0], p[1]); return [d.writable, d.enumerable, d.configurable].join('/') }).join()
//// toString tag and names
[Object.prototype.toString.call(new Float16Array(1)), new Float16Array(1)[Symbol.toStringTag], new Float16Array(1).constructor.name, ArrayBuffer.isView(new Float16Array(1)), Float16Array[Symbol.species] === Float16Array].join()
//// call without new
try { Float16Array(1) } catch (e) { e.name }
//// every pattern reads the same value
var u = new Uint16Array(1), f = new Float16Array(u.buffer), d = new Float64Array(1), w = new Uint32Array(d.buffer), h = 0; for (var i = 0; i < 65536; i++) { u[0] = i; d[0] = f[0]; h = (Math.imul(h, 31) + (d[0] === d[0] ? w[0] ^ w[1] : 77)) | 0; } h
//// every pattern writes back
var u = new Uint16Array(1), f = new Float16Array(u.buffer), bad = 0, nan = 0; for (var i = 0; i < 65536; i++) { u[0] = i; var v = f[0]; f[0] = v; if (v !== v) nan++; else if (u[0] !== i) bad++; } bad + ',' + nan
//// every midpoint and one ulp on each side
var u = new Uint16Array(1), f = new Float16Array(u.buffer), d = new Float64Array(1), w = new BigUint64Array(d.buffer), h = 0;
for (var i = 0; i < 0x7c00; i++) { u[0] = i; var a = f[0]; u[0] = i + 1; var b = i === 0x7bff ? 65536 : f[0]; d[0] = (a + b) / 2; var m = w[0];
  f[0] = d[0]; h = (Math.imul(h, 31) + u[0]) | 0; w[0] = m - 1n; f[0] = d[0]; h = (Math.imul(h, 31) + u[0]) | 0; w[0] = m + 1n; f[0] = -d[0]; h = (Math.imul(h, 31) + u[0]) | 0; } h
//// f16round at the edges
[65519.99999999999, 65520, 65504, 65535, -65520, 1e308, Infinity, -Infinity, Math.pow(2, -24), Math.pow(2, -25), Math.pow(2, -25) + Math.pow(2, -77), Math.pow(2, -25) - Math.pow(2, -78), 5e-324, Math.pow(2, -14), Math.pow(2, -14) - Math.pow(2, -25), Math.pow(2, -14) - Math.pow(2, -26), 0.1, 1 / 3, 1.0009765625, 1.00048828125, 1.0004882812500002, 1.00146484375, 2049, 2051, NaN].map(function (x) { return Math.f16round(x) * 16777216 }).join()
//// f16round signed zeros
[0, -0, -5e-324, -Math.pow(2, -25), 5e-324].map(function (x) { return 1 / Math.f16round(x) }).join()
//// f16round rounds once
var x = 1 + Math.pow(2, -11) + Math.pow(2, -40); [Math.f16round(x), Math.f16round(Math.fround(x)), Math.f16round(-x)].join()
//// f16round coerces
var log = []; [Math.f16round.length, Math.f16round.name, Math.f16round(), Math.f16round('1.1'), Math.f16round(null), Math.f16round([5]), Math.f16round({ valueOf: function () { log.push('v'); return 0.3 } }), log.length].join()
//// f16round refuses BigInt and Symbol
[1n, Symbol()].map(function (v) { try { Math.f16round(v) } catch (e) { return e.name } }).join()
//// f16round agrees with an element
var f = new Float16Array(1), bad = 0; for (var i = 0; i < 2000; i++) { var x = Math.sin(i) * Math.pow(2, i % 45 - 26); f[0] = x; if (f[0] !== Math.f16round(x)) bad++; } bad
//// stored bytes are little-endian
var f = new Float16Array([1, -2, 65504, Infinity, -0]); new Uint8Array(f.buffer).join()
//// store conversions
var f = new Float16Array(9); f[0] = '3.14159'; f[1] = true; f[2] = undefined; f[3] = null; f[4] = 1e9; f[5] = -1e9; f[6] = 1e-9; f[7] = []; f[8] = {}; f.join()
//// keys that are not elements
var f = new Float16Array(2); f[-1] = 1; f[2] = 1; f[1.5] = 1; f['-0'] = 1; f.x = 7; [Object.keys(f), f[2], f[-1], '1' in f, '2' in f, '-0' in f, f.x].join()
//// define and delete
var f = new Float16Array(2); Object.defineProperty(f, 0, { value: 0.1 }); var r = [f[0], Reflect.defineProperty(f, 0, { value: 1, writable: false }), Reflect.deleteProperty(f, 0), Reflect.deleteProperty(f, 5), Reflect.set(f, 1, 2049), f[1]]; r.join()
//// descriptor
JSON.stringify(Object.getOwnPropertyDescriptor(new Float16Array([0.1]), 0))
//// json
JSON.stringify([new Float16Array([0.1, 1, NaN])])
//// from every numeric kind
[Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float16Array, Float32Array, Float64Array].map(function (K) { return new Float16Array(new K([1, 100.7, -3, 2051, 70000, 1e-7, NaN])).join('/') }).join()
//// to every numeric kind
var f = new Float16Array([1.5, 2.5, -3.7, 300, -0, 65504, Infinity, NaN]); [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float16Array, Float32Array, Float64Array].map(function (K) { return new K(f).join('/') }).join()
//// set from every numeric kind
[Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float16Array, Float32Array, Float64Array].map(function (K) { var f = new Float16Array(6); f.set(new K([7.1, -1, 2051, 65520]), 1); return f.join('/') }).join()
//// set into every numeric kind
[Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float16Array, Float32Array, Float64Array].map(function (K) { var a = new K(5); a.set(new Float16Array([7.1, -1, 2051, Infinity]), 1); return a.join('/') }).join()
//// set over the same buffer, every kind
[Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float16Array, Float32Array].map(function (K) { var b = new ArrayBuffer(32), out = []; { new Uint8Array(b).set([0, 60, 0, 64, 0, 66, 0, 68, 1, 60, 2, 64, 3, 66, 4, 68]); var f = new Float16Array(b, 0, 4), k = new K(b, 8, 4); f.set(k); out.push(new Uint8Array(b).join(' ')); k.set(f); out.push(new Uint8Array(b).join(' ')); } return out.join('/') }).join()
//// set overlapping itself
var f = new Float16Array([1, 2, 3, 4, 5]); f.set(f.subarray(0, 3), 2); var g = new Float16Array([1, 2, 3, 4, 5]); g.set(g.subarray(2), 0); f.join() + '|' + g.join()
//// a copy between arrays of one kind keeps the bits of a NaN
function bits(a) { return Array.from(new Uint16Array(a.buffer, a.byteOffset, a.length), function (x) { return x.toString(16) }).join('/') } var f = new Float16Array(new Uint16Array([0x7c01, 0xfe12, 0x7fff, 0x3c00]).buffer), g = new Float16Array(4); g.set(f); var c = new Float16Array(f); [bits(g), bits(c), bits(f.slice(1)), bits(f.subarray(1, 3))].join()
//// so do the wider float kinds
var f = new Float32Array(new Uint32Array([0x7f800001, 0xffc12345]).buffer), g = new Float32Array(3); g.set(f, 1); var d = new Float64Array(new BigUint64Array([0x7ff8000000000123n]).buffer), e = new Float64Array(d); [new Uint32Array(g.buffer).join('/'), new Uint32Array(new Float32Array(f).buffer).join('/'), new BigUint64Array(e.buffer)[0]].join()
//// copyWithin keeps the bits of a NaN
var u = new Uint16Array([0x7c01, 0xfe12, 1, 2, 3]); new Float16Array(u.buffer).copyWithin(2, 0, 2); u.join()
//// BigInt kinds do not mix
[function () { new Float16Array(new BigInt64Array(1)) }, function () { new BigUint64Array(new Float16Array(1)) }, function () { new Float16Array(1).set(new BigInt64Array(1)) }, function () { new BigInt64Array(1).set(new Float16Array(1)) }, function () { new Float16Array(1)[0] = 1n }, function () { new Float16Array([1n]) }, function () { Float16Array.of(1n) }, function () { Float16Array.from([1n]) }, function () { new Float16Array(1).fill(1n) }, function () { new Float16Array(1).with(0, 1n) }, function () { new Float16Array(1).map(function () { return 1n }) }, function () { new DataView(new ArrayBuffer(2)).setFloat16(0, 1n) }].map(function (f) { try { f(); return 'none' } catch (e) { return e.name } }).join()
//// of and from
[Float16Array.of(0.1, '2', 2049).join(), Float16Array.from([1, 2, 3], function (x) { return x / 3 }).join(), Float16Array.from(new Set([0.2, 7])).join(), Float16Array.from({ length: 2, 0: 5 }).join(), Float16Array.from('12').join(), Float16Array.from(new Float32Array([0.1])).join()].join('|')
//// from passes the source value to the map function
var seen = []; Float16Array.from([0.1, 0.2], function (x) { seen.push(x); return x }); seen.join()
//// constructor arguments
[new Float16Array().length, new Float16Array(undefined).length, new Float16Array('3').length, new Float16Array([1, , 3]).join('/'), new Float16Array(new Set([1, 2])).join('/'), new Float16Array({ length: 2, 1: 0.1 }).join('/')].join()
//// views of a buffer
var b = new ArrayBuffer(8); var f = new Float16Array(b, 2, 2); f[0] = 1.5; [f.length, f.byteLength, f.byteOffset, new Uint8Array(b).join('/'), new Float16Array(b, 4).length].join()
//// bad views
[[7, 0], [8, 1], [8, 10], [8, 2, 4], [8, -2], [8, 0, -1]].map(function (a) { try { return new Float16Array(new ArrayBuffer(a[0]), a[1], a[2]).length } catch (e) { return e.name } }).join()
//// too long
try { new Float16Array(Math.pow(2, 53)) } catch (e) { e.name }
//// includes, indexOf and lastIndexOf
var f = new Float16Array([1, NaN, 0.1, -0, 1]); [f.includes(NaN), f.indexOf(NaN), f.lastIndexOf(NaN), f.includes(0.1), f.includes(Math.f16round(0.1)), f.indexOf(0), f.includes(-0), f.lastIndexOf(1), f.indexOf(1, 1), f.includes('1'), f.includes(1n), f.indexOf(1n)].join()
//// sort
var f = new Float16Array([5, NaN, -1, 0, -0, Infinity, -Infinity, 1e-7, -1e-7, 65504, 10, 9]).sort(); f.join() + '|' + Object.is(f[3], -0) + Object.is(f[4], 0)
//// sort every value
var u = new Uint16Array(65536); for (var i = 0; i < 65536; i++) u[i] = Math.imul(i, 40503); var f = new Float16Array(u.buffer).sort(), bad = 0, n = 0; for (var i = 1; i < 65536; i++) { if (f[i] !== f[i]) n++; else if (!(f[i - 1] < f[i]) && !(Object.is(f[i - 1], -0) && Object.is(f[i], 0))) bad++; } bad + ',' + n
//// sort with a comparator and toSorted
var f = new Float16Array([3, 1, 2.5, 2]); [f.toSorted().join(), f.toSorted(function (a, b) { return b - a }).join(), f.join(), f.sort(function (a, b) { return b - a }).join()].join('|')
//// reverse, toReversed, with
var f = new Float16Array([1, 2, 3]); [f.toReversed().join(), f.with(1, 0.1).join(), f.with(-1, 65520).join(), f.reverse().join(), f.with(0, 1).constructor.name].join('|')
//// with a bad index
try { new Float16Array(2).with(2, 1) } catch (e) { e.name }
//// fill, at, join, toString, toLocaleString
var f = new Float16Array(4).fill(0.1, 1, 3); [f.join(), f.at(-2), f.at(9), f.join('-'), String(new Float16Array([1.5, 2])), new Float16Array([1.5, 2]).toLocaleString()].join('|')
//// slice and subarray
var f = new Float16Array([1, 2, 3, 4]); var s = f.subarray(1, 3); s[0] = 0.1; [f.slice(-2).join(), f.slice(1, 3).constructor.name, s.length, s.byteOffset, s.buffer === f.buffer, f.join()].join('|')
//// callbacks
var f = new Float16Array([1, 2, 3, 4]); [f.map(function (x) { return x / 3 }).join(), f.filter(function (x) { return x % 2 }).join(), f.reduce(function (a, b) { return a + b }), f.reduceRight(function (a, b) { return a + '' + b }), f.every(function (x) { return x > 0 }), f.some(function (x) { return x > 4 }), f.find(function (x) { return x > 2 }), f.findIndex(function (x) { return x > 2 }), f.findLast(function (x) { return x < 3 }), f.findLastIndex(function (x) { return x > 9 })].join('|')
//// iterators
var f = new Float16Array([0.5, 0.1]); [Array.from(f).join(), Array.from(f.keys()).join(), Array.from(f.entries()).join(), [...f.values()].join(), Math.max(...f)].join('|')
//// species of every numeric kind
[Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float16Array, Float32Array, Float64Array].map(function (K) { var f = new Float16Array([1.5, 300, -2]); f.constructor = {}; f.constructor[Symbol.species] = K; var g = new K([1.5, 300, -2]); g.constructor = {}; g.constructor[Symbol.species] = Float16Array; return [f.slice().join('/'), f.map(function (x) { return x * 2 }).join('/'), f.filter(function (x) { return x > 0 }).constructor.name, g.slice(1).join('/'), g.slice().constructor.name].join(' ') }).join()
//// species of a BigInt kind is refused
var f = new Float16Array(1); f.constructor = {}; f.constructor[Symbol.species] = BigInt64Array; try { f.slice() } catch (e) { e.name }
//// species gives a view of the same buffer
var b = new ArrayBuffer(16), f = new Float16Array(b, 0, 4); f.set([1, 2, 3, 4]); f.constructor = {}; f.constructor[Symbol.species] = function (n) { return new Float16Array(b, 2, n) }; f.slice(); new Float16Array(b).join()
//// subclass
class F extends Float16Array { sum() { return this.reduce((a, b) => a + b, 0) } } var f = F.of(1, 2.5); [f.sum(), f.map(function (x) { return x * 2 }).sum(), f instanceof Float16Array, f.constructor.name, Object.prototype.toString.call(f)].join()
//// a growing and shrinking buffer
var b = new ArrayBuffer(4, { maxByteLength: 16 }), t = new Float16Array(b), x = new Float16Array(b, 2, 1), out = []; function see() { out.push(t.length + '/' + t.byteLength + '/' + x.length + '/' + x.byteOffset) } see(); b.resize(9); t[3] = 0.1; see(); out.push(t.join('/')); b.resize(3); see(); b.resize(2); see(); b.resize(1); see(); b.resize(8); see(); out.push(t.join('/')); out.join()
//// an argument that shrinks the buffer
var b = new ArrayBuffer(8, { maxByteLength: 16 }), f = new Float16Array(b); f.set([1, 2, 3, 4]); f.fill({ valueOf: function () { b.resize(4); return 0.5 } }); var g = f.join(); b.resize(8); g + '|' + f.join()
//// slice when an argument empties the buffer
[Float16Array, Uint8Array].map(function (K) { var b = new ArrayBuffer(16, { maxByteLength: 16 }), f = new K(b).fill(1); return [f.slice(3, { valueOf: function () { b.resize(0); return 6 } }).join('/'), (b.resize(16), f.fill(1), f.slice({ valueOf: function () { b.resize(8); return 2 } }, 6).join('/'))].join(' ') }).join()
//// other methods when an argument empties the buffer
var b = new ArrayBuffer(16, { maxByteLength: 16 }), f = new Float16Array(b), g = new Float16Array(8), out = []; function v(x) { return { valueOf: function () { b.resize(0); return x } } } [function () { return f.copyWithin(v(1), 3).length }, function () { return f.copyWithin(0, 3, v(5)).length }, function () { return f.fill(1, 3, v(5)).length }, function () { return f.indexOf(1, v(3)) }, function () { return f.lastIndexOf(1, v(3)) }, function () { return f.includes(undefined, v(3)) }, function () { return f.at(v(3)) }, function () { return f.with(v(3), 1).length }, function () { f.set([1], v(1)) }, function () { f.set(g, v(0)) }, function () { return f.sort(function () { b.resize(0); return 0 }).length }, function () { return f.map(function () { b.resize(0); return 1 }).join('/') }].forEach(function (t) { b.resize(16); f.fill(1); try { out.push(t()) } catch (e) { out.push(e.name) } }); out.join()
//// an out-of-bounds array
var b = new ArrayBuffer(8, { maxByteLength: 8 }), f = new Float16Array(b, 4, 2); b.resize(6); ['join', 'sort', 'slice', 'fill', 'includes', 'reverse'].map(function (m) { try { f[m](); return 'none' } catch (e) { return e.name } }).join() + '|' + f.length + f[0]
//// a detached array
var b = new ArrayBuffer(4), f = new Float16Array(b); b.transfer(); f[0] = 1; [f.length, f.byteLength, f.byteOffset, f[0], 0 in f, (function () { try { f.at(0) } catch (e) { return e.name } })()].join()
//// DataView in both orders
var d = new DataView(new ArrayBuffer(6)); d.setFloat16(0, 1.5); d.setFloat16(2, 1.5, true); d.setFloat16(4, 0.1, false); [new Uint8Array(d.buffer).join('/'), d.getFloat16(0), d.getFloat16(0, true), d.getFloat16(2), d.getFloat16(2, true), d.getFloat16(4), d.getFloat16(3), d.getFloat16(1, true)].join()
//// DataView every pattern in both orders
var d = new DataView(new ArrayBuffer(4)), bad = 0, h = 0; for (var i = 0; i < 65536; i++) { d.setUint16(0, i); var v = d.getFloat16(0); d.setUint16(0, i, true); if (!Object.is(v, d.getFloat16(0, true))) bad++; d.setFloat16(2, v); if (v === v && d.getUint16(2) !== i) bad++; d.setFloat16(2, v, true); if (v === v) h = (Math.imul(h, 31) + d.getUint16(2)) | 0; } bad + ',' + h
//// DataView shape
[DataView.prototype.getFloat16.length, DataView.prototype.setFloat16.length, DataView.prototype.getFloat16.name, DataView.prototype.setFloat16.name, new DataView(new ArrayBuffer(2)).setFloat16(0, 1)].join()
//// DataView special values
var d = new DataView(new ArrayBuffer(2)); [Infinity, -Infinity, -0, 65520, 65519, null, '2'].map(function (x) { d.setFloat16(0, x); return d.getUint16(0).toString(16) }).join()
//// DataView range
var d = new DataView(new ArrayBuffer(8), 1, 4); [2, 3, 4, -1, Infinity, 2.9, undefined, '1'].map(function (i) { try { d.setFloat16(i, 1); return d.getFloat16(i) } catch (e) { return e.name } }).join()
//// DataView coercion order
var log = [], d = new DataView(new ArrayBuffer(2)); function v(n, x) { return { valueOf: function () { log.push(n); return x } } } try { d.setFloat16(v('i', 5), v('x', 1)) } catch (e) { log.push(e.name) } try { d.setFloat16(-1, v('never', 1)) } catch (e) { log.push(e.name) } log.join()
//// DataView detached and resized
var b = new ArrayBuffer(4, { maxByteLength: 8 }), d = new DataView(b), out = []; function t(f) { try { out.push(f()) } catch (e) { out.push(e.name) } } t(function () { return d.setFloat16(2, { valueOf: function () { b.resize(3); return 1 } }) }); b.resize(8); t(function () { d.setFloat16(6, 2.5); return d.getFloat16(6) }); b.transfer(); t(function () { return d.getFloat16(0) }); t(function () { return d.getFloat16(-1) }); out.join()
//// accessors on the wrong receiver
[function () { DataView.prototype.getFloat16.call({}, 0) }, function () { DataView.prototype.setFloat16.call(new Float16Array(1), 0, 1) }, function () { new Math.f16round(1) }, function () { new DataView.prototype.getFloat16(0) }].map(function (f) { try { f(); return 'none' } catch (e) { return e.name } }).join()
//// equality and arithmetic on elements
var f = new Float16Array([0.1, 0.2]); [f[0] === 0.1, f[0] === Math.f16round(0.1), f[0] + f[1], f[0]++, f[0], f[1] *= 3, f[1]].join()
