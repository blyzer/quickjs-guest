//// header note
// The accessor methods of Annex B, Array.prototype[Symbol.unscopables], and corrections: redefining
// an array element that has attributes of its own, digits just below a power of ten, Object as a
// base class, Array.prototype.toString without a join, and a revoked proxy as new.target.
//// __defineGetter__ and __defineSetter__: one pair, enumerable and configurable
var o = {}, seen; var r = [o.__defineGetter__('x', function () { return 5; }), o.__defineSetter__('x', function (v) { seen = v; })]; o.x = 8; var d = Object.getOwnPropertyDescriptor(o, 'x'); [r[0], r[1], o.x, seen, d.enumerable, d.configurable, typeof d.get, typeof d.set]
//// __defineGetter__: over a data property, an index, and a symbol
var s = Symbol(); var a = [1, 2, 3]; a.__defineGetter__(1, function () { return 'g'; }); var o = {p: 1}; o.__defineGetter__('p', function () { return 2; }); o.__defineGetter__(s, function () { return 3; }); [a.join(), a.length, o.p, o[s]].join('|')
//// __defineGetter__: what it refuses, and in which order
var log = []; var key = {toString: function () { log.push('key'); return 'k'; }}; [[{}, key, 5], [Object.freeze({}), key, function () {}], [Object.defineProperty({}, 'k', {value: 1}), key, function () {}], [undefined, key, function () {}]].forEach(function (c) { try { Object.prototype.__defineGetter__.call(c[0], c[1], c[2]); log.push('ok'); } catch (e) { log.push(e.name); } }); log.join()
//// __lookupGetter__ and __lookupSetter__: own, inherited, shadowed, missing
var g = function () {}, s = function (v) {}; var p = Object.defineProperty({}, 'x', {get: g, set: s, configurable: true}); var c = Object.create(p); var d = Object.create(p, {x: {value: 1}}); var h = Object.defineProperty({}, 'x', {get: g}); [c.__lookupGetter__('x') === g, c.__lookupSetter__('x') === s, d.__lookupGetter__('x'), h.__lookupSetter__('x'), c.__lookupGetter__('y'), (5).__lookupGetter__('x')]
//// __lookupGetter__: through a proxy
var log = []; var t = Object.create({get a() { return 1; }}); var p = new Proxy(t, {getOwnPropertyDescriptor: function (t, k) { log.push('desc ' + String(k)); return Reflect.getOwnPropertyDescriptor(t, k); }, getPrototypeOf: function (t) { log.push('proto'); return Reflect.getPrototypeOf(t); }}); [typeof p.__lookupGetter__('a'), log.join()].join('|')
//// accessor methods: names and lengths
['__defineGetter__', '__defineSetter__', '__lookupGetter__', '__lookupSetter__'].map(function (n) { var d = Object.getOwnPropertyDescriptor(Object.prototype, n); return [d.value.name, d.value.length, d.enumerable, d.writable].join(':'); }).join()
//// unscopables: names, prototype and attributes
var u = Array.prototype[Symbol.unscopables]; var d = Object.getOwnPropertyDescriptor(Array.prototype, Symbol.unscopables); [Object.keys(u).join(), Object.getPrototypeOf(u), u.keys, d.writable, d.enumerable, d.configurable].join('|')
//// array element: a read-only one redefined as plain
var a = [1]; Object.defineProperty(a, 0, {value: 0, writable: false, enumerable: false}); Object.defineProperty(a, 0, {value: 7, writable: true, enumerable: true, configurable: true}); var d = Object.getOwnPropertyDescriptor(a, 0); a[0]++; [JSON.stringify(d), a.join(), a.length, Object.keys(a).join()].join('|')
//// array element: an accessor redefined as plain
var a = [1, 2, 3]; Object.defineProperty(a, 1, {get: function () { return 'g'; }, configurable: true}); var before = a[1]; Object.defineProperty(a, 1, {value: 9, writable: true, enumerable: true, configurable: true}); a[1] += 1; [before, a.join(), JSON.stringify(Object.getOwnPropertyDescriptor(a, 1)), Object.keys(a).join()].join('|')
//// array element: assignment keeps the attributes
var a = [1, 2]; Object.defineProperty(a, 0, {enumerable: false}); a[0] = 5; a.push(6); [JSON.stringify(Object.getOwnPropertyDescriptor(a, 0)), Object.keys(a).join(), a.join()].join('|')
//// array methods: results replace read-only elements of the species array
function make() { var q = []; [0, 1].forEach(function (i) { Object.defineProperty(q, i, {value: 0, writable: false, enumerable: false, configurable: true}); }); return q; } ['map', 'filter', 'slice', 'splice', 'concat', 'flat'].map(function (m) { var a = [3, 4]; a.constructor = {}; a.constructor[Symbol.species] = make; var r = m === 'map' ? a.map(function (x) { return x + 1; }) : m === 'filter' ? a.filter(function () { return true; }) : m === 'splice' ? a.splice(0) : a[m](); return m + ':' + r.join('.') + ':' + JSON.stringify(Object.getOwnPropertyDescriptor(r, 0)); }).join('|')
//// digits: just below and at a power of ten
[1e-21, 1e-22, 1e-7, 1e21, 1e22, 1e23, 9.5, 99.5, 0.00099995, 1e-5, 123456789].map(function (x) { return [1, 2, 3, 7, 15, 16, 17, 18, 21].map(function (p) { return x.toPrecision(p) + '/' + x.toExponential(p - 1); }).join(); }).join('|')
//// digits: every power of ten at every precision near its own
var h = 0; for (var e = -320; e < 309; e++) { var x = Number('1e' + e); for (var p = 14; p < 20; p++) { var s = x.toPrecision(p) + x.toExponential(p); for (var i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) | 0; } } h
//// Object as a base class ignores its argument
class O extends Object { constructor(x) { super(x); this.own = 1; } } var a = new O({a: 1}); var b = Reflect.construct(Object, [{b: 2}], O); var arg = {}; [a.a, a.own, a instanceof O, b.b, b instanceof O, new Object(arg) === arg, Object(arg) === arg, Reflect.construct(Object, [arg], Object) === arg, typeof new Object(1), Object.getPrototypeOf(new Object()) === Object.prototype]
//// Object as a base class: new.target without an object prototype
function F() {} F.prototype = 3; var r = Reflect.construct(Object, [{b: 2}], F); [Object.getPrototypeOf(r) === Object.prototype, r.b]
//// Array.prototype.toString: the intrinsic when there is no join
var saved = Object.prototype.toString; Object.prototype.toString = function () { return 'mine'; }; var f = Array.prototype.toString; var r = [f.call({join: null}), f.call({join: function () { return 'joined'; }}), f.call(new Error), f.call(new Map), f.call(function () {}), f.call({join: 1, [Symbol.toStringTag]: 'T'})]; Object.prototype.toString = saved; r.join()
//// new on a proxy revoked while its prototype is read
[function () {}, class {}, Array, Map, Object].map(function (T) { var h = Proxy.revocable(T, {get: function () { h.revoke(); }}); try { new h.proxy(); return 'ok'; } catch (e) { return e.name; } }).join()
