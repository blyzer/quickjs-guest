//// a value that grows the buffer makes the index valid
var b = new ArrayBuffer(0, { maxByteLength: 8 }), out = []; [Int8Array, Uint8ClampedArray, Int16Array, Float16Array, Float32Array, Float64Array].forEach(function (K) { b.resize(0); var t = new K(b); t[0] = { valueOf: function () { b.resize(8); return 100 } }; out.push(t[0], t.length) }); out.join()
//// a value that grows the buffer, BigInt
var b = new ArrayBuffer(0, { maxByteLength: 8 }), t = new BigInt64Array(b); t[0] = { valueOf: function () { b.resize(8); return 7n } }; t[0]
//// a value that shrinks the buffer
var b = new ArrayBuffer(4, { maxByteLength: 8 }), t = new Uint8Array(b); t[3] = { valueOf: function () { b.resize(2); return 9 } }; b.resize(8); [t[3], t.length].join()
//// a value that shrinks and grows the buffer
var b = new ArrayBuffer(4, { maxByteLength: 8 }), t = new Uint8Array(b); t[3] = { valueOf: function () { b.resize(0); b.resize(8); return 9 } }; [t[3], t.length].join()
//// a value that detaches the buffer
var b = new ArrayBuffer(4), t = new Uint8Array(b); t[0] = { valueOf: function () { b.transfer(); return 9 } }; [t[0], t.length].join()
//// a key that can never be an element still converts the value
var n = 0, t = new Uint8Array(1), v = { valueOf: function () { n++; return 1 } }; t[-1] = v; t[1.5] = v; t['-0'] = v; t[5] = v; t.x = v; [n, Object.keys(t).join('/')].join()
//// a key that can never be an element still throws
[-1, 9, '1.5'].map(function (k) { try { new Uint8Array(1)[k] = 1n } catch (e) { return e.name } }).join()
//// defineProperty checks the index first and again after
var b = new ArrayBuffer(0, { maxByteLength: 8 }), t = new Uint8Array(b), n = 0; function v(k, x) { return { valueOf: function () { n++; b.resize(k); return x } } } var out = [Reflect.defineProperty(t, 0, { value: v(4, 1) }), n, t.length]; b.resize(4); out.push(Reflect.defineProperty(t, 3, { value: v(2, 1) }), n, t.length); b.resize(4); out.push(t[3]); out.join()
//// of into an array that shrinks and grows
var b = new ArrayBuffer(3, { maxByteLength: 4 }), t = new Int8Array(b); var r = Int8Array.of.call(function () { return t }, { valueOf: function () { b.resize(0); return 1 } }, { valueOf: function () { b.resize(4); return 2 } }, 3); [r === t, t.length, t.join('/')].join()
//// from into an array that shrinks and grows
var b = new ArrayBuffer(3, { maxByteLength: 4 }), t = new Int8Array(b); Int8Array.from.call(function () { return t }, [{ valueOf: function () { b.resize(0); return 1 } }, { valueOf: function () { b.resize(4); return 2 } }, 3]); t.join()
//// set from an array-like whose values resize the buffer
var b = new ArrayBuffer(3, { maxByteLength: 4 }), t = new Int8Array(b); t.set([{ valueOf: function () { b.resize(0); return 1 } }, { valueOf: function () { b.resize(4); return 2 } }, 3]); t.join()
//// map into an array that shrinks and grows
var b = new ArrayBuffer(3, { maxByteLength: 4 }), t = new Int8Array(b), s = new Int8Array(3); s.constructor = {}; s.constructor[Symbol.species] = function () { return t }; s.map(function (x, i) { return { valueOf: function () { b.resize(i === 0 ? 0 : 4); return i + 1 } } }); t.join()
//// an element on the prototype chain
var t = new Uint8Array(1), o = Object.create(t), n = 0; o[0] = 5; o[7] = { valueOf: function () { n++; return 1 } }; [t[0], Object.keys(o).join('/'), n].join()
//// a proxy in front
var b = new ArrayBuffer(0, { maxByteLength: 8 }), t = new Uint8Array(b), p = new Proxy(t, {}); p[0] = { valueOf: function () { b.resize(4); return 5 } }; t.join()
