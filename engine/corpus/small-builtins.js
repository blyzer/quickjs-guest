//// header note
// Error cause, stack and isError; Object.groupBy; Math.sumPrecise; JSON source text and rawJSON;
// Uint8Array base64 and hex. The text of a stack is not compared: QuickJS adds positions.
//// error cause: own, hidden, and only when given
var a = new Error('m', {cause: 1}), b = new Error('m', {}), c = new Error('m', {cause: undefined}), d = Object.getOwnPropertyDescriptor(a, 'cause'); [a.cause, 'cause' in b, 'cause' in c, c.cause, d.writable, d.enumerable, d.configurable, Object.getOwnPropertyNames(a).join('/')]
//// error cause: every constructor, called or constructed
[TypeError, RangeError, SyntaxError, ReferenceError, EvalError, URIError].map(function (E) { return [E('x', {cause: 2}).cause, new E('x', {cause: 3}).cause, new E('x', 5).hasOwnProperty('cause')].join(); }).join('|')
//// error cause: inherited, a getter that throws, and order after message
var log = []; var o = Object.create({get cause() { log.push('cause'); return 9; }}); var e = new Error({toString: function () { log.push('msg'); return 't'; }}, o); var r; try { new Error('x', {get cause() { throw 4; }}); } catch (x) { r = x; } [e.cause, log.join(), r]
//// error cause: through a subclass
class E2 extends Error { constructor(m, o) { super(m, o); } } var e = new E2('a', {cause: 'why'}); [e.cause, e.message, e instanceof E2]
//// error stack: accessor shape
var d = Object.getOwnPropertyDescriptor(Error.prototype, 'stack'); [typeof d.get, typeof d.set, d.get.name, d.set.name, d.get.length, d.set.length, d.enumerable, d.configurable]
//// error stack: a string on errors, undefined on others
var g = Object.getOwnPropertyDescriptor(Error.prototype, 'stack').get; var thrown; try { null.x; } catch (e) { thrown = e; } [typeof new Error('x').stack, typeof thrown.stack, typeof new AggregateError([]).stack, g.call({}), g.call(Object.create(new Error('x'))), Error.prototype.stack, new Error('x').hasOwnProperty('stack')]
//// error stack: innermost call first
function inner() { return new Error('x').stack; } function outer() { return inner(); } var s = outer(); [s.indexOf('at inner') >= 0, s.indexOf('at inner') < s.indexOf('at outer')]
//// error stack: assignment makes an own property
var e = new Error('x'); e.stack = 'mine'; var d = Object.getOwnPropertyDescriptor(e, 'stack'); var before = e.stack; delete e.stack; [before, d.writable, d.enumerable, d.configurable, typeof e.stack]
//// error stack: assignment refuses what is not a string
[1, null, undefined, {}, new String('s')].map(function (v) { try { new Error('x').stack = v; return 'ok'; } catch (e) { return e.name; } }).join()
//// error stack: assignment to the prototype and to frozen errors
var r = []; try { Error.prototype.stack = 'a'; } catch (e) { r.push(e.name); } try { Object.freeze(new Error('x')).stack = 'a'; } catch (e) { r.push(e.name); } r.join()
//// Error.isError
[new Error, new TypeError, new AggregateError([]), {}, Object.create(new Error), Error.prototype, null, 'Error', new Proxy(new Error, {})].map(Error.isError).join()
//// Error.isError: tag and prototype do not matter
var fake = {__proto__: Error.prototype, [Symbol.toStringTag]: 'Error'}; var e = new Error; Object.setPrototypeOf(e, null); [Error.isError(fake), Error.isError(e), Error.isError(), Error.isError.length]
//// groupBy: groups, order, and null prototype
var g = Object.groupBy([3, 1, 4, 1, 5, 9], function (x) { return x % 2 ? 'odd' : 'even'; }); [JSON.stringify(g), Object.getPrototypeOf(g) === null]
//// groupBy: integer keys sort first, symbols and __proto__ are keys
var s = Symbol('s'); var i = 0; var g = Object.groupBy('abcde', function () { return ['z', 2, s, '__proto__', 1][i++]; }); [Object.keys(g).join(), g[s].join(), g['__proto__'].join()]
//// groupBy: index and argument count
var seen = []; Object.groupBy(['a', 'b'], function (v, i) { 'use strict'; seen.push([v, i, arguments.length].join(':')); return 0; }); seen.join()
//// groupBy: bad arguments
[[null, function () {}], [undefined, function () {}], [[1], null], [5, function () {}]].map(function (a) { try { Object.groupBy(a[0], a[1]); return 'ok'; } catch (e) { return e.name; } }).join()
//// sumPrecise: exact where addition is not
[Math.sumPrecise([1e20, 0.1, -1e20]), [1e20, 0.1, -1e20].reduce(function (a, b) { return a + b; }), Math.sumPrecise([0.1, 0.2, 0.3]), Math.sumPrecise([1e308, 1e308, -1e308]), Math.sumPrecise([5e-324, 5e-324])].join()
//// sumPrecise: zeros and empty
[[], [-0], [-0, -0], [-0, 0], [0], [1, -1]].map(function (a) { return Object.is(Math.sumPrecise(a), -0); }).join()
//// sumPrecise: infinities and NaN
[[Infinity], [-Infinity, 1], [Infinity, -Infinity], [NaN, Infinity], [1e308, 1e308]].map(Math.sumPrecise).join()
//// sumPrecise: only numbers, from any iterable
var r = [Math.sumPrecise(new Set([1, 2, 3])), Math.sumPrecise((function* () { yield 1; yield 2; })())]; ['5', [1, '2'], [1n], [{}], null, 5].forEach(function (v) { try { r.push(Math.sumPrecise(v)); } catch (e) { r.push(e.name); } }); r.join()
//// sumPrecise: many values against an integer sum
var a = []; var s = 7; for (var i = 0; i < 3000; i++) { s = (s * 1103515245 + 12345) % 2147483648; a.push((s - 1073741824) * Math.pow(2, s % 40 - 60)); } [Math.sumPrecise(a), Math.sumPrecise(a.slice().reverse()), Math.sumPrecise(a.slice().sort())].join()
//// JSON.parse: the source of each primitive
var log = []; JSON.parse(' [1.0, -0, 1e3, "a\\u0062", true, null, {"k": 12345678901234567890}] ', function (k, v, c) { log.push(k + '=' + c.source + ':' + Object.keys(c).length); return v; }); log.join('|')
//// JSON.parse: no source once script changed the value
var log = []; JSON.parse('[1,2,[3],{"x":4}]', function (k, v, c) { log.push(k + '=' + c.source); if (k === '0') { this[1] = 9; this[2] = [3]; this[3].x = 5; } return v; }); log.join('|')
//// JSON.parse: the same value put back keeps its source
var log = []; JSON.parse('["a","b"]', function (k, v, c) { log.push(k + '=' + c.source); if (k === '0') this[1] = 'b'; return v; }); log.join('|')
//// JSON.parse: big integers through the source
JSON.parse('{"id":9007199254740993}', function (k, v, c) { return typeof v === 'number' ? BigInt(c.source) : v; }).id.toString()
//// JSON.parse: a proxy put in by a reviver sees the traps
var log = []; var p = new Proxy({a: 1}, {defineProperty: function (t, k, d) { log.push('define ' + String(k) + ' ' + d.value); return false; }, deleteProperty: function (t, k) { log.push('delete ' + String(k)); return true; }}); JSON.parse('[0,1]', function (k, v) { if (k === '0') this[1] = p; return k === 'a' ? 6 : v; }); log.join('|')
//// rawJSON: written as given
JSON.stringify({a: JSON.rawJSON('1.000'), b: [JSON.rawJSON('"\\u0061"'), JSON.rawJSON('12345678901234567890')], c: JSON.rawJSON(null)})
//// rawJSON: with an indent, a replacer and toJSON
[JSON.stringify([JSON.rawJSON('1e2')], null, 1), JSON.stringify({x: 5n}, function (k, v) { return typeof v === 'bigint' ? JSON.rawJSON(String(v)) : v; }), JSON.stringify({toJSON: function () { return JSON.rawJSON('0.10'); }})].join('|')
//// rawJSON: the object
var r = JSON.rawJSON('1'); var d = Object.getOwnPropertyDescriptor(r, 'rawJSON'); [Object.isFrozen(r), Object.getPrototypeOf(r), d.value, typeof d.value, d.enumerable, JSON.isRawJSON(r), JSON.isRawJSON({rawJSON: '1'}), JSON.isRawJSON()]
//// rawJSON: what it refuses
['', ' 1', '1 ', '{}', '[]', '1 2', 'x', '01', '"a', undefined, Symbol(), '\t1', '1\n', 'tru'].map(function (v) { try { JSON.rawJSON(v); return 'ok'; } catch (e) { return e.name; } }).join()
//// base64: round trip of every byte and length
var ok = true; for (var n = 0; n < 40; n++) { var a = new Uint8Array(n).map(function (_, i) { return i * 37 + n; }); [{}, {alphabet: 'base64url'}, {omitPadding: true}].forEach(function (o) { if (Uint8Array.fromBase64(a.toBase64(o), o).join() !== a.join()) ok = false; }); if (Uint8Array.fromHex(a.toHex()).join() !== a.join()) ok = false; } ok
//// base64: known text
[new Uint8Array([102, 111, 111, 98]).toBase64(), new Uint8Array([251, 255]).toBase64(), new Uint8Array([251, 255]).toBase64({alphabet: 'base64url', omitPadding: true}), new Uint8Array([0, 15, 255]).toHex(), new Uint8Array(0).toBase64()].join('|')
//// base64: every short text under every mode
var alpha = ['A', 'B', '=', ' ', '-', '/']; var modes = ['loose', 'strict', 'stop-before-partial']; var h = 0, n = 0; function f(s, d) { modes.forEach(function (m) { var r; try { r = Uint8Array.fromBase64(s, {lastChunkHandling: m}).join(); } catch (e) { r = e.name; } n++; for (var i = 0; i < r.length; i++) h = (h * 31 + r.charCodeAt(i)) | 0; }); if (d) alpha.forEach(function (c) { f(s + c, d - 1); }); } f('', 5); [n, h]
//// setFromBase64: every short text into every small size
var alpha = ['A', 'E', '=', ' ', '#']; var h = 0, n = 0; function f(s, d) { for (var z = 0; z < 4; z++) { var t = new Uint8Array(z).fill(9), r; try { var q = t.setFromBase64(s); r = q.read + '/' + q.written; } catch (e) { r = e.name; } r += t.join(); n++; for (var i = 0; i < r.length; i++) h = (h * 31 + r.charCodeAt(i)) | 0; } if (d) alpha.forEach(function (c) { f(s + c, d - 1); }); } f('', 5); [n, h]
//// setFromHex: read, written, and what is stored before an error
var r = []; [['aabbcc', 2], ['aabbcc', 5], ['aaxx', 3], ['aab', 3], ['', 1], ['AaFf', 2], ['zz', 0]].forEach(function (c) { var t = new Uint8Array(c[1]); try { var q = t.setFromHex(c[0]); r.push(q.read + '/' + q.written); } catch (e) { r.push(e.name); } r.push(t.join('.')); }); r.join('|')
//// base64: a subarray writes only its own part
var b = new Uint8Array(8); b.subarray(2, 5).setFromBase64('////////'); [b.join(), b.subarray(1, 4).toHex()].join('|')
//// base64: receivers and arguments
var r = []; [function () { Uint8Array.fromBase64(5); }, function () { Uint8Array.fromHex(); }, function () { Uint8Array.prototype.toHex.call(new Uint8ClampedArray(1)); }, function () { Uint8Array.prototype.toBase64.call([]); }, function () { new Uint8Array(1).toBase64(null); }, function () { Uint8Array.fromBase64('', {alphabet: 'x'}); }, function () { Uint8Array.fromBase64('', {lastChunkHandling: null}); }, function () { new Uint8Array(1).setFromHex(new String('aa')); }].forEach(function (f) { try { f(); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// base64: option order
var log = []; var o = {get omitPadding() { log.push('omit'); }, get lastChunkHandling() { log.push('last'); }, get alphabet() { log.push('alpha'); }}; Uint8Array.fromBase64('', o); new Uint8Array(1).toBase64(o); new Uint8Array(1).setFromBase64('', o); log.join()
