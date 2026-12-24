//// header note
// The fused ops for local variables and array elements (fuse.rs): each case runs the same on the
// stack machine with and without them, so a wrong fusion or slow path shows as a mismatch with
// QuickJS. Locals only exist inside functions, so most programs wrap the loop in one.
//// step local: number, postfix and prefix, both directions
function f() { var a = 0, b = 10, c = 5, d = 5; a++; ++a; b--; --b; c++; --d; return [a, b, c, d].join(); } f()
//// step local: the result of the statement is not used but the variable is a number afterwards
function f() { var a = '5'; a++; var b = '7'; --b; var c = true; c++; var d = null; d++; var e; e++; var g = [3]; g--; return [typeof a, a, typeof b, b, c, d, e, g].join(); } f()
//// step local: a string that is not a number, and objects
function f() { var a = 'x'; a++; var b = {}; b--; var c = [1, 2]; c++; return [a, b, c].join(); } f()
//// step local: valueOf runs once, in order, and may throw
function f() { var log = []; var o = {valueOf: function () { log.push('v'); return 41; }}; o++; var p = {valueOf: function () { log.push('w'); throw new Error('boom'); }}; try { p--; } catch (e) { log.push(e.message); } return [o, typeof p, log.join('')].join('|'); } f()
//// step local: BigInt and mixed
function f() { var a = 5n; a++; var b = 0n; b--; var c = -(2n ** 70n); ++c; return [a, b, c, typeof a].join(); } f()
//// step local: a symbol throws a TypeError and leaves the variable alone
function f() { var s = Symbol('q'); var r; try { s++; } catch (e) { r = e.name; } return [r, typeof s].join(); } f()
//// step local: near the limits of doubles
function f() { var a = 9007199254740992; a++; var b = 1.5; b++; var c = -0; c++; var d = Infinity; d++; var e = NaN; e--; var g = -0; g--; return [a, b, c, d, e, g, 1 / c].join(); } f()
//// step local: in loops with continue, break and a nested loop
function f() { var s = 0; for (var i = 0; i < 20; i++) { if (i % 3 === 0) continue; if (i > 15) break; for (var j = 0; j < i; j++) { s += j; } } return s; } f()
//// step local: a decrementing loop and a prefix loop
function f() { var s = ''; for (var i = 5; i > 0; i--) s += i; for (var j = 0; j < 3; ++j) s += j; var k = 3; while (k--) s += k; var m = 0; while (m++ < 3) s += m; return s; } f()
//// step local: a let loop with a closure per iteration keeps its own counter
function f() { var fs = []; for (let i = 0; i < 4; i++) fs.push(function () { return i; }); return fs.map(function (g) { return g(); }).join(); } f()
//// step local: a let counter and the temporal dead zone are not fused
function f() { var r = []; try { i++; let i = 0; } catch (e) { r.push(e.name); } let j = 1; j++; r.push(j); return r.join(); } f()
//// step local: the counter of a variable that a closure captures
function f() { var n = 0; function bump() { n++; } bump(); bump(); n++; return n; } f()
//// step local: a counter changed by a getter during the loop
function f() { var n = 0; var o = {get x() { n = 100; return 1; }}; for (var i = 0; i < 3; i++) { n++; o.x; } return n; } f()
//// step local: inside a generator across yields
function* g() { var i = 0; while (i < 3) { yield i; i++; } return i; } var it = g(), out = []; for (var r = it.next(); !r.done; r = it.next()) out.push(r.value); out.push(r.value); out.join()
//// step local: inside an async function across awaits
var log = []; async function f() { var i = 0; while (i < 3) { await null; log.push(i); i++; } return i; } f().then(function (v) { log.push('done' + v); }); log.push('sync'); log.join()
//// step local: an exception in the middle of a loop is caught with the counter intact
function f() { var i = 0, r; try { for (; i < 10; i++) { if (i === 4) throw new Error('at4'); } } catch (e) { r = e.message + i; } return r; } f()
//// step local: strict mode function
function f() { 'use strict'; var i = 0; i++; ++i; var s = 'a'; s++; return [i, s].join(); } f()
//// compare locals: numbers and every operator
function f(a, b) { var out = []; if (a < b) out.push('lt'); if (a > b) out.push('gt'); if (a <= b) out.push('le'); if (a >= b) out.push('ge'); if (a === b) out.push('eq'); if (a !== b) out.push('ne'); return out.join(); } [f(1, 2), f(2, 1), f(2, 2), f(NaN, 1), f(1, NaN), f(NaN, NaN), f(-0, 0), f(0, -0)].join(';')
//// compare locals: strings, mixed types and nullish
function f(a, b) { var out = ''; if (a < b) out += 'a'; if (a > b) out += 'b'; if (a <= b) out += 'c'; if (a >= b) out += 'd'; if (a === b) out += 'e'; if (a !== b) out += 'f'; return out; } var v = ['a', 'b', '10', '9', 10, 9, null, undefined, true, 0, '', {}]; var r = []; for (var i = 0; i < v.length; i++) for (var j = 0; j < v.length; j++) r.push(f(v[i], v[j])); r.join()
//// compare locals: valueOf order and count
function f() { var log = []; var a = {valueOf: function () { log.push('a'); return 1; }}; var b = {valueOf: function () { log.push('b'); return 2; }}; var r = []; if (a < b) r.push('lt'); if (a >= b) r.push('ge'); if (b > a) r.push('gt'); if (a <= b) r.push('le'); return r.join() + '/' + log.join(''); } f()
//// compare locals: a valueOf that throws leaves the branch untaken
function f() { var a = {valueOf: function () { throw new Error('v'); }}, b = 1, r; try { if (a < b) r = 'lt'; else r = 'ge'; } catch (e) { r = e.message; } return r; } f()
//// compare locals: BigInt against numbers and strings
function f(a, b) { return [a < b, a > b, a <= b, a >= b, a === b, a !== b].join(); } [f(1n, 2), f(2, 1n), f(1n, 1), f(1n, '1'), f('2', 1n), f(1n, 1n), f(10n, NaN)].join(';')
//// compare locals: a symbol relational comparison throws
function f(a, b) { var r; try { if (a < b) r = 'lt'; else r = 'ge'; } catch (e) { r = e.name; } return r; } [f(Symbol('x'), 1), f(1, Symbol('y')), f(Symbol.iterator, Symbol.iterator)].join()
//// compare locals: loops that depend on the branch
function f(n) { var c = 0; for (var i = 0, j = n; i < j; i++, j--) c++; var k = 0, m = 10; while (k <= m) { k += 3; } return [c, k].join(); } [f(10), f(11), f(0)].join(';')
//// compare locals: strict equality of objects and symbols
function f() { var o = {}, p = o, q = {}, s = Symbol('s'), t = s; return [o === p, o === q, o !== q, s === t, s !== t].join(); } f()
//// binary on locals: every arithmetic operator
function f(a, b) { var x = a + b; var y = a - b; var z = a * b; var w = a / b; var r = a % b; return [x, y, z, w, r].join(); } [f(7, 3), f(-7, 3), f(7, -3), f(7, 0), f(0, 0), f(1.5, 0.5), f(2 ** 53, 1), f(-0, 5), f(5, -0)].join(';')
//// binary on locals: strings concatenate and coerce
function f(a, b) { return [a + b, a - b, a * b].join('|'); } [f('a', 'b'), f('3', '4'), f(1, '2'), f('2', 1), f(null, 1), f(undefined, 1), f(true, 1), f([1], [2]), f({}, 1)].join(';')
//// binary on locals: valueOf and toString order
function f() { var log = []; var a = {valueOf: function () { log.push('a'); return 6; }}; var b = {valueOf: function () { log.push('b'); return 3; }}; return [a + b, a - b, a * b, a / b, a % b].join() + '/' + log.join(''); } f()
//// binary on locals: toString and Symbol.toPrimitive
function f() { var a = {toString: function () { return 'T'; }}, b = {[Symbol.toPrimitive]: function (h) { return h; }}; return [a + 1, 1 + a, b + 1, a + b, `${b}`].join(); } f()
//// binary on locals: BigInt arithmetic and the mixed TypeError
function f(a, b) { var r; try { r = [a + b, a - b, a * b, a / b, a % b].join(); } catch (e) { r = e.name; } return r; } [f(7n, 2n), f(7n, 2), f(2, 7n), f(7n, '2'), f('7', 2n), f(7n, 0n)].join(';')
//// binary on locals: a symbol throws
function f(a, b) { var r; try { r = a + b; } catch (e) { r = e.name; } return r; } [f(Symbol('x'), 1), f('a', Symbol('y')), f(1, 2)].join()
//// binary on locals: in a loop with an accumulator
function f(n) { var s = 0, t = 1; for (var i = 1; i <= n; i++) { s += i; t *= 2; t %= 1000; } return [s, t].join(); } [f(10), f(100), f(1000)].join(';')
//// binary set: s op= expression for each operator
function f() { var a = 10, b = 10, c = 10, d = 10, e = 10; a += 3; b -= 3; c *= 3; d /= 4; e %= 4; return [a, b, c, d, e].join(); } f()
//// binary set: every operator with a right side that is neither a constant nor a local
function f() { function g(x) { return x; } var a = 20, b = 20, c = 20, d = 20, e = 20, h = 'x'; a += g(3); b -= g(3); c *= g(3); d /= g(8); e %= g(6); h += g(1); var arr = [3, 4]; var s = 100; s -= arr[0]; s *= arr[1]; s /= arr[0]; s %= arr[1]; return [a, b, c, d, e, h, s].join(); } f()
//// binary set: with strings, mixed types and objects
function f() { var a = 'x'; a += 1; a += null; a += undefined; a += [1, 2]; a += {}; var b = 5; b += '5'; var c = '5'; c -= 2; var d = true; d += 1; return [a, b, c, d].join('|'); } f()
//// binary set: right side evaluated before the store, left operand read first
function f() { var s = 1; function g() { s = 100; return 2; } s += g(); var t = 1; t = t + g(); return [s, t].join(); } f()
//// binary set: valueOf order on both sides and a throwing valueOf
function f() { var log = []; var s = {valueOf: function () { log.push('s'); return 1; }}; var o = {valueOf: function () { log.push('o'); return 2; }}; s += o; var p = {valueOf: function () { throw new Error('p'); }}; var q = 3, r; try { q += p; } catch (e) { r = e.message; } return [s, q, r, log.join('')].join('|'); } f()
//// binary set: BigInt, and mixing it with a number throws
function f() { var a = 5n; a += 2n; a *= 3n; var b = 1, r; try { b += 1n; } catch (e) { r = e.name; } return [a, b, r].join(); } f()
//// binary set: an accumulator over an array
function f(a) { var s = 0; for (var i = 0; i < a.length; i++) s += a[i]; return s; } [f([1, 2, 3]), f([1.5, 2.5]), f(['a', 'b']), f([1, , 3]), f([])].join(';')
//// binary set: the old value of the variable is the left operand even when it changes in between
function f() { var s = 1; s += (s = 10, 5); var t = 1; t = t + (t = 10, 5); return [s, t].join(); } f()
//// element read from locals: dense arrays, holes and out-of-range
function f(a, i) { return a[i]; } var a = [10, 20, , 40]; [f(a, 0), f(a, 1), f(a, 2), f(a, 3), f(a, 4), f(a, -1), f(a, 1.5), f(a, NaN), f(a, Infinity), f(a, '1'), f(a, 1e0), f(a, -0), f(a, 4294967295), f(a, 4294967294)].join()
//// element read from locals: a hole sees an element on the prototype
function f(a, i) { return a[i]; } var a = [1, , 3]; var r = [f(a, 1)]; Array.prototype[1] = 'p'; r.push(f(a, 1)); Object.prototype[1] = 'o'; delete Array.prototype[1]; r.push(f(a, 1)); delete Object.prototype[1]; r.push(f(a, 1)); r.join()
//// element read from locals: an accessor element and a getter that changes the array
function f(a, i) { return a[i]; } var a = [1, 2, 3]; Object.defineProperty(a, 1, {get: function () { a.length = 0; return 'g'; }}); [f(a, 0), f(a, 1), f(a, 2), a.length].join()
//// element read from locals: frozen, sealed and non-extensible arrays
function f(a, i) { return a[i]; } var a = Object.freeze([1, 2]), b = Object.seal([3, 4]), c = Object.preventExtensions([5, 6]); [f(a, 0), f(a, 5), f(b, 1), f(c, 0)].join()
//// element read from locals: sparse arrays and arrays grown by length
function f(a, i) { return a[i]; } var a = []; a[1000000] = 'far'; var b = [1]; b.length = 5; [f(a, 1000000), f(a, 5), f(b, 0), f(b, 3), b.length].join()
//// element read from locals: strings, objects with index keys and typed arrays
function f(a, i) { return a[i]; } var u = new Uint8Array([7, 8, 9]), fl = new Float64Array([1.5, 2.5]); [f('abc', 1), f('abc', 5), f({0: 'z', 1: 'y'}, 1), f(u, 2), f(u, 3), f(fl, 1), f(function () {}, 0)].join()
//// element read from locals: arguments objects and array-likes
function f(a, i) { return a[i]; } function g() { return f(arguments, 1); } [g(4, 5, 6), f({length: 2, 0: 'a', 1: 'b'}, 0), f(new String('xyz'), 2)].join()
//// element read from locals: a proxy over an array sees the trap
function f(a, i) { return a[i]; } var log = []; var p = new Proxy([1, 2, 3], {get: function (t, k, r) { log.push(typeof k + ':' + String(k)); return Reflect.get(t, k, r); }}); [f(p, 1), f(p, 7), log.join('/')].join('|')
//// element read from locals: null and undefined bases throw a TypeError (the wording differs between engines)
function f(a, i) { try { return a[i]; } catch (e) { return e.name + (e.message.length > 0); } } [f(null, 0), f(undefined, 1), f(null, 'k'), f(undefined, Symbol.iterator), f(null, {})].join('|')
//// element read from locals: numbers, booleans and symbols as bases
function f(a, i) { return a[i]; } Number.prototype[0] = 'n0'; var r = [f(5, 0), f(true, 0), f(Symbol('s'), 0), f(5n, 0)]; delete Number.prototype[0]; r.join()
//// element read from locals: a key with toString runs it once
function f(a, i) { return a[i]; } var n = 0; var k = {toString: function () { n++; return '1'; }}; [f([0, 'one'], k), n].join()
//// element read from locals: the key of a symbol, boolean and null
function f(a, i) { return a[i]; } var o = {true: 't', null: 'n', undefined: 'u'}; [f(o, true), f(o, null), f(o, undefined), f([1], false)].join()
//// element read: chained reads of nested arrays
function f(a, i, k) { return a[i][k]; } var m = [[1, 2], [3, 4], , [5]]; var r = [f(m, 0, 1), f(m, 1, 0), f(m, 3, 0), f(m, 3, 1)]; try { f(m, 2, 0); } catch (e) { r.push(e.name); } try { f(m, 9, 0); } catch (e) { r.push(e.name); } r.join()
//// element read: a getter on the middle of a chain
function f(a, i, k) { return a[i][k]; } var log = []; var m = [[1, 2]]; Object.defineProperty(m, 1, {get: function () { log.push('get'); return [7, 8]; }}); [f(m, 1, 1), f(m, 0, 0), log.join()].join()
//// element read: an element read while the array is being resized
function f(a) { var s = 0; for (var i = 0; i < a.length; i++) { s += a[i]; if (i === 2) a.length = 4; if (i === 3) a.push(100); } return s + '/' + a.length; } f([1, 2, 3, 4, 5])
//// element read: a read inside a loop over a growing array
function f(a) { var n = 0; for (var i = 0; i < a.length; i++) { if (a[i] < 5) a.push(a[i] + 5); n++; } return n + ':' + a.join(); } f([1, 2, 3])
//// element write: dense stores, appends and growth
function f(a) { a[0] = 'x'; a[a.length] = 'end'; a[a.length + 2] = 'far'; return a.length + ':' + a.join(); } [f([1, 2, 3]), f([])].join(';')
//// element write: a store into a hole sees a setter on the prototype
function f(a, i, v) { a[i] = v; } var a = [1, , 3], log = []; Object.defineProperty(Array.prototype, 1, {set: function (v) { log.push('set' + v); }, configurable: true}); f(a, 1, 'x'); f(a, 0, 'y'); delete Array.prototype[1]; [a.join(), log.join()].join('|')
//// element write: a read-only element on the prototype blocks a store into a hole
function f(a, i, v) { a[i] = v; } 'use strict'; var a = [1, , 3]; Object.defineProperty(Array.prototype, 1, {value: 'ro', writable: false, configurable: true}); f(a, 1, 'x'); var r = a[1]; delete Array.prototype[1]; r + ',' + a[1]
//// element write: frozen, sealed and non-extensible arrays in sloppy mode
function f(a, i, v) { a[i] = v; return a.join() + '/' + a.length; } [f(Object.freeze([1, 2]), 0, 9), f(Object.seal([1, 2]), 0, 9), f(Object.seal([1, 2]), 5, 9), f(Object.preventExtensions([1, , 3]), 1, 9), f(Object.preventExtensions([1, 2]), 0, 9)].join(';')
//// element write: the same stores in strict mode throw
function f(a, i, v) { 'use strict'; try { a[i] = v; return 'ok:' + a.join(); } catch (e) { return e.name; } } [f(Object.freeze([1, 2]), 0, 9), f(Object.seal([1, 2]), 5, 9), f(Object.preventExtensions([1, , 3]), 1, 9), f([1, 2], 0, 9), f(Object.freeze([1]), 3, 4)].join(';')
//// element write: an accessor element and a getter-only element
function f(a, i, v) { a[i] = v; } var log = [], a = [1, 2, 3]; Object.defineProperty(a, 1, {set: function (v) { log.push('s' + v); }, get: function () { return 'g'; }}); var b = [1, 2]; Object.defineProperty(b, 0, {get: function () { return 'only'; }}); f(a, 1, 'x'); f(b, 0, 'y'); [a.join(), log.join(), b.join()].join('|')
//// element write: a non-writable element defined on a plain array
function f(a, i, v) { a[i] = v; } var a = [1, 2, 3]; Object.defineProperty(a, 1, {value: 'fixed', writable: false}); f(a, 1, 'x'); f(a, 0, 'y'); a.join()
//// element write: index forms
function f(a, i, v) { a[i] = v; } var a = [0, 1, 2]; f(a, 1.5, 'f'); f(a, -1, 'm'); f(a, '2', 'two'); f(a, NaN, 'nan'); f(a, 1e0, 'one'); var keys = Object.keys(a).join(); [a.join(), keys].join('|')
//// element write: typed arrays convert and clamp
function f(a, i, v) { a[i] = v; } var u = new Uint8Array(3), c = new Uint8ClampedArray(3), fl = new Float32Array(2); f(u, 0, 300); f(u, 1, -1); f(u, 5, 9); f(c, 0, 300); f(c, 1, -5); f(c, 2, 1.5); f(fl, 0, 0.1); [u.join(), c.join(), fl[0], u.length].join('|')
//// element write: a typed array write runs valueOf once
function f(a, i, v) { a[i] = v; } var n = 0, u = new Int16Array(2); f(u, 1, {valueOf: function () { n++; return 12; }}); [u.join(), n].join()
//// element write: a proxy sees the set trap
function f(a, i, v) { a[i] = v; } var log = []; var p = new Proxy([1, 2], {set: function (t, k, v, r) { log.push(String(k) + '=' + v); return Reflect.set(t, k, v, r); }}); f(p, 0, 'a'); f(p, 5, 'b'); [log.join(), p.length].join('|')
//// element write: null and undefined bases throw (the wording differs between engines)
function f(a, i, v) { try { a[i] = v; } catch (e) { return e.name + (e.message.length > 0); } } [f(null, 0, 1), f(undefined, 'k', 1), f(null, {toString: function () { return 'ts'; }}, 1)].join('|')
//// element write: a primitive base ignores the store, strict mode throws
function f(a, i, v) { a[i] = v; return typeof a; } function g(a, i, v) { 'use strict'; try { a[i] = v; } catch (e) { return e.name; } } [f(5, 0, 1), f('abc', 0, 'x'), f(true, 1, 2), g('abc', 0, 'x'), g(5, 0, 1)].join()
//// element write: the value of the assignment and a chained assignment
function f(a, b) { var x = (a[0] = b[0] = 7); a[1] = b[1] = a[0] + 1; return [x, a.join(), b.join()].join('|'); } f([0, 0], [0, 0])
//// element write: a store of the loop value into a growing array
function f(n) { var a = []; for (var i = 0; i < n; i++) a[i] = i * i; return a.length + ':' + a.slice(-3).join(); } [f(0), f(1), f(50)].join(';')
//// element write: holes stay holes and delete leaves a hole
function f() { var a = [1, 2, 3]; delete a[1]; var r = [1 in a, a.length]; a[1] = 'back'; r.push(1 in a, a.join()); return r.join(); } f()
//// element write: a store during a getter that clears the array
function f(a, v) { a[1] = v; return a.length + ':' + a.join(); } var a = [1, 2, 3]; Object.defineProperty(a, 0, {get: function () { a.length = 1; return 'g'; }, configurable: true}); [f([5, 6, 7], 'x'), f([], 'y')].join(';')
//// element write: swap through temporaries
function f(a, i, j) { var t = a[i]; a[i] = a[j]; a[j] = t; return a.join(); } [f([1, 2, 3], 0, 2), f([1, , 3], 0, 1), f(['a'], 0, 0), f([1, 2], 0, 5)].join(';')
//// element ops: a sort written with index loops
function sort(a) { for (var i = 1; i < a.length; i++) { var v = a[i], j = i - 1; while (j >= 0 && a[j] > v) { a[j + 1] = a[j]; j--; } a[j + 1] = v; } return a; } sort([5, 2, 9, 1, 5, 6, 0, -3, 2.5]).join()
//// element ops: a matrix product
function mul(a, b, n) { var c = []; for (var i = 0; i < n; i++) { var row = []; for (var j = 0; j < n; j++) { var s = 0; for (var k = 0; k < n; k++) s += a[i][k] * b[k][j]; row.push(s); } c.push(row); } return c; } mul([[1, 2], [3, 4]], [[5, 6], [7, 8]], 2).join('|')
//// element ops: a sieve
function sieve(n) { var f = []; for (var i = 0; i <= n; i++) f.push(true); f[0] = f[1] = false; for (var p = 2; p * p <= n; p++) if (f[p]) for (var m = p * p; m <= n; m += p) f[m] = false; var c = 0; for (var k = 0; k <= n; k++) if (f[k]) c++; return c; } [sieve(10), sieve(100), sieve(1000)].join()
//// element ops: a binary search and a reverse
function search(a, x) { var lo = 0, hi = a.length - 1; while (lo <= hi) { var mid = (lo + hi) >> 1; if (a[mid] < x) lo = mid + 1; else if (a[mid] > x) hi = mid - 1; else return mid; } return -1; } function rev(a) { for (var i = 0, j = a.length - 1; i < j; i++, j--) { var t = a[i]; a[i] = a[j]; a[j] = t; } return a; } [search([1, 3, 5, 7, 9], 7), search([1, 3, 5], 4), rev([1, 2, 3, 4]).join(), rev([]).length].join()
//// collection: valueOf that allocates a lot while a fused op holds its operands
function f() { var junk = []; var a = {valueOf: function () { for (var i = 0; i < 3000; i++) junk.push([i, {x: i}]); junk.length = 0; return 5; }}; var s = {valueOf: function () { for (var i = 0; i < 3000; i++) junk.push({y: [i]}); junk.length = 0; return 2; }}; var r = []; r.push(a + s); var t = a; t += s; r.push(t); var u = 1; u += a; r.push(u); r.push(a < s); r.push(a * s); var w = a; w++; r.push(w); return r.join(); } f()
//// collection: a getter that allocates during an element read from locals
function f() { var junk = []; var a = [1, 2, 3]; Object.defineProperty(a, 1, {get: function () { for (var i = 0; i < 4000; i++) junk.push({i: i, a: [i]}); junk.length = 0; return 'got'; }}); var k = 1; var v = a[k]; var m = [[7, 8]]; Object.defineProperty(m, 1, {get: function () { for (var i = 0; i < 4000; i++) junk.push([i]); junk.length = 0; return [9, 10]; }}); var j = 1, l = 0; return [v, m[j][l], a[0]].join(); } f()
//// collection: a setter that allocates during an element store
function f() { var junk = [], log = []; var a = [1, 2, 3]; Object.defineProperty(a, 1, {set: function (v) { for (var i = 0; i < 4000; i++) junk.push({i: i}); junk.length = 0; log.push(v); }, get: function () { return 'g'; }}); var k = 1, v = {z: [1, 2]}; a[k] = v; a[0] = 'plain'; return log.length + ':' + a[0] + ':' + typeof log[0].z; } f()
//// collection: a long loop that allocates between fused ops keeps its arrays
function f() { var rows = [], s = 0; for (var i = 0; i < 300; i++) { var r = []; for (var j = 0; j < 20; j++) r.push(i * j); rows.push(r); } for (var a = 0; a < rows.length; a++) for (var b = 0; b < rows[a].length; b++) s += rows[a][b]; return s + ':' + rows.length; } f()
//// fusion boundaries: a jump into the middle of a pattern leaves it unfused
function f(n) { var s = 0, i = 0; for (; i < n; i++) { s += i; } do { i--; s += i; } while (i > 0); return s; } [f(5), f(0), f(1)].join()
//// fusion boundaries: a ternary, logical operators and comma around locals
function f(a, b) { var c = a < b ? a + b : a - b; var d = a < b && b < 10; var e = (a, b); var g = a > b || a === b; return [c, d, e, g].join(); } [f(1, 2), f(5, 2), f(3, 3), f(1, 20)].join(';')
//// fusion boundaries: a switch and try/finally around local updates
function f(x) { var n = 0; try { switch (x) { case 1: n++; case 2: n++; break; default: n--; } } finally { n += 10; } return n; } [f(1), f(2), f(3)].join()
//// fusion boundaries: a labelled continue to an update
function f() { var s = 0; outer: for (var i = 0; i < 4; i++) { for (var j = 0; j < 4; j++) { if (j === 2) continue outer; s += i * 10 + j; } } return s; } f()
//// fusion boundaries: a for-in and for-of with locals
function f(o, a) { var s = ''; for (var k in o) s += k; for (var v of a) s += v; var n = 0; for (var i = 0; i < a.length; i++) n += a[i]; return s + n; } f({x: 1, y: 2}, [3, 4])
//// fusion boundaries: closures reading a variable that a fused loop updates
function f() { var i = 0, fs = []; for (; i < 3; i++) fs.push(function () { return i; }); return fs.map(function (g) { return g(); }).join(); } f()
//// fusion boundaries: default and rest parameters with element reads
function f(a, i = 1, ...r) { return [a[i], r[0], r.length].join(); } [f([5, 6]), f([5, 6], 0, 'x', 'y'), f([5, 6], 9)].join(';')
//// fusion boundaries: a class method and an arrow using fused locals
class C { constructor() { this.a = [1, 2, 3]; } sum() { var s = 0; for (var i = 0; i < this.a.length; i++) s += this.a[i]; return s; } } var g = (a, i) => a[i] + i; [new C().sum(), g([4, 5], 1)].join()
//// fusion boundaries: a local function recursion with locals
function fib(n) { if (n < 2) return n; var a = fib(n - 1), b = fib(n - 2); return a + b; } fib(15)
//// fusion boundaries: a loop in a function that runs out of nothing but resumes through a generator
function* g(a) { for (var i = 0; i < a.length; i++) { var v = a[i]; yield v * 2; } } var out = []; for (var x of g([1, 2, 3])) out.push(x); out.join()
//// fusion boundaries: an exception from an element read inside try in a loop
function f(a) { var r = [], i = 0; for (; i < 4; i++) { try { r.push(a[i].length); } catch (e) { r.push(e.name); } } return r.join() + ':' + i; } f(['ab', null, 'abc'])
//// fusion boundaries: an exception from a fused compare leaves the loop and the counter
function f() { var i = 0, o = {valueOf: function () { if (i === 3) throw new Error('stop'); return 100; }}, r; try { for (; i < o; i++); } catch (e) { r = e.message + i; } return r; } f()
//// fusion boundaries: a conditional whose branches end in the statement pop after an element store
function f(c, a, i, b, j) { c ? a[i] = 1 : b[j] = 2; return a.join() + '|' + b.join(); } [f(true, [0, 0], 1, [0, 0], 0), f(false, [0, 0], 1, [0, 0], 0)].join(';')
//// fusion boundaries: a conditional whose branches end in a postfix step
function f(c) { var i = 5, j = 5; c ? i++ : j--; return i + ',' + j; } [f(true), f(false)].join(';')
//// fusion boundaries: a conditional whose branches end in a compound assignment of a call
function f(c) { var s = 10; function g() { return 3; } c ? s += g() : s -= g(); return s; } [f(true), f(false)].join(';')
//// fusion boundaries: a conditional operand in front of a local compare and branch
function f(c, a, b, d) { var r = ''; if ((c ? a : b) < d) r += 'lt'; else r += 'ge'; return r; } [f(true, 1, 9, 5), f(false, 1, 9, 5), f(true, 7, 0, 5), f(false, 7, 0, 5)].join()
//// fusion boundaries: a conditional operand in front of a local element read
function f(c, a, b, i) { return (c ? a : b)[i]; } [f(true, [1, 2], [3, 4], 1), f(false, [1, 2], [3, 4], 1), f(true, [1, 2], [3, 4], 5)].join()
//// fusion boundaries: a conditional operand in front of a local binary operation
function f(c, a, b, d) { return (c ? a : b) + d; } [f(true, 1, 2, 10), f(false, 1, 2, 10), f(true, 'x', 2, 'y')].join()
//// fusion boundaries: a conditional element in a pair of operands
function f(c, a, b, i, j) { return [(c ? a : b), i, j].join(); } [f(true, 1, 2, 3, 4), f(false, 1, 2, 3, 4)].join(';')
//// fusion boundaries: the value of a logical expression feeding an increment and a store
function f(a, b) { var i = 0, t = []; (a || b) ? i++ : i--; t[i] = a && b; t[i + 1] = a || b; return [i, t.join()].join(); } [f(1, 0), f(0, 0), f(1, 1)].join(';')
//// fusion boundaries: statements after a label that other code jumps to
function f(n) { var s = 0, i = 0; top: while (i < n) { i++; if (i % 2) continue top; s += i; } return s; } [f(7), f(0)].join()
