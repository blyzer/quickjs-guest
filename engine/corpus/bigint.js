//// typeof and truthiness
[typeof 1n, typeof Object(1n), !!0n, !!1n, !!-1n, !0n, 0n ? 'y' : 'n', 1n ? 'y' : 'n'].join()
//// literals in every radix
[0n, 1n, 0x10n, 0XFFn, 0o17n, 0b101n, 1_000n, 0xdead_beefn].map(String).join()
//// large literal
String(123456789012345678901234567890123456789012345678901234567890n)
//// negative zero does not exist
[String(-0n), 0n === -0n, Object.is(0n, -0n), 1n / -1n < 0n].join()
//// addition and subtraction
[1n + 2n, 5n - 7n, -3n + 3n, 2n ** 64n + 1n, 2n ** 64n - 2n ** 64n].map(String).join()
//// multiplication
[3n * 4n, -3n * 4n, -3n * -4n, 0n * -5n, 10n ** 20n * 10n ** 20n].map(String).join()
//// division truncates toward zero
[7n / 2n, -7n / 2n, 7n / -2n, -7n / -2n, 0n / 5n, 10n ** 30n / 10n ** 10n].map(String).join()
//// remainder takes the sign of the dividend
[7n % 3n, -7n % 3n, 7n % -3n, -7n % -3n, 6n % 3n, 10n ** 30n % 7n].map(String).join()
//// division by zero
try { 1n / 0n } catch (e) { e.name }
//// remainder by zero
try { 1n % 0n } catch (e) { e.name }
//// exponent
[2n ** 0n, 0n ** 0n, 0n ** 5n, 1n ** 1000n, (-1n) ** 3n, (-1n) ** 4n, (-2n) ** 3n, 3n ** 40n].map(String).join()
//// negative exponent
try { 2n ** -1n } catch (e) { e.name }
//// exponent too large
try { 2n ** (2n ** 40n) } catch (e) { e.name }
//// huge exponent of one and minus one
[1n ** (2n ** 100n), (-1n) ** (2n ** 100n), (-1n) ** (2n ** 100n + 1n), 0n ** (2n ** 100n)].map(String).join()
//// shifts
[1n << 0n, 1n << 10n, 1n << 100n, 1024n >> 3n, -1024n >> 3n, -1n >> 100n, 5n >> 100n, 5n << -1n, 5n >> -2n].map(String).join()
//// shift of zero by a huge amount
[0n << 2n ** 100n, 0n >> 2n ** 100n, 0n << -(2n ** 100n)].map(String).join()
//// shift left too far
try { 1n << (2n ** 100n) } catch (e) { e.name }
//// shift right by a huge amount
[5n >> (2n ** 100n), -5n >> (2n ** 100n), 5n << -(2n ** 100n), -5n << -(2n ** 100n)].map(String).join()
//// unsigned right shift is a TypeError
try { 1n >>> 0n } catch (e) { e.name }
//// bitwise on non-negative
[5n & 3n, 5n | 3n, 5n ^ 3n, ~5n, ~0n, ~-1n].map(String).join()
//// bitwise on negative
[-5n & 3n, -5n | 3n, -5n ^ 3n, -5n & -3n, -5n | -3n, -5n ^ -3n, ~-5n].map(String).join()
//// bitwise on wide values
[(2n ** 100n - 1n) & (2n ** 64n), (-(2n ** 100n)) | 1n, (-(2n ** 100n)) ^ (2n ** 100n - 1n), (-(2n ** 100n)) & (2n ** 100n - 1n)].map(String).join()
//// unary minus and plus
[String(-5n), String(-(-5n)), String(-0n)].join() + (function () { try { return +5n } catch (e) { return e.name } })()
//// increment and decrement
var a = 5n; var b = a++; var c = ++a; var d = a--; var e = --a; [a, b, c, d, e].map(String).join()
//// increment on a property and an element
var o = { n: 1n }; o.n++; ++o.n; var arr = [10n]; arr[0]--; [String(o.n), String(arr[0])].join()
//// compound assignment
var x = 10n; x += 5n; x -= 3n; x *= 2n; x /= 5n; x **= 2n; x %= 7n; x <<= 3n; x >>= 1n; x |= 1n; x &= 7n; x ^= 2n; String(x)
//// mixing is a TypeError
var r = []; for (var f of [function () { return 1n + 1 }, function () { return 1n - 1 }, function () { return 1n * 1 }, function () { return 1n / 1 }, function () { return 1n % 1 }, function () { return 1n ** 1 }, function () { return 1n & 1 }, function () { return 1n << 1 }, function () { return 1 + 1n }, function () { return 1.5 * 1n }]) { try { f(); r.push('no') } catch (e) { r.push(e.name) } } r.join()
//// mixing with strings concatenates for plus only
[1n + '1', '1' + 1n, `${1n}`, String(1n), 1n + 'a' + 2n].join() + (function () { try { return '5' * 2n } catch (e) { return e.name } })()
//// mixing with undefined, null and booleans
var r = []; for (var f of [function () { return 1n + undefined }, function () { return 1n + null }, function () { return 1n + true }, function () { return 1n * false }, function () { return 1n + Symbol() }]) { try { r.push(String(f())) } catch (e) { r.push(e.name) } } r.join()
//// relational operators
[1n < 2n, 2n < 1n, 1n <= 1n, 1n >= 2n, 1n > 0n, -1n < 0n, 2n ** 100n > 2n ** 99n, -(2n ** 100n) < -(2n ** 99n)].join()
//// relational with numbers
[1n < 2, 2n < 1, 1n < 1.5, 2n > 1.5, 1n <= 1, 1n >= 1, 2n ** 64n > 1.8e19, 2n ** 64n < 1.9e19, 1n < NaN, 1n > NaN, 1n < Infinity, 1n > -Infinity, 5 > 3n, 3 < 5n].join()
//// relational with strings
[1n < '2', '2' > 1n, 1n < 'x', 1n > 'x', 1n < '', 1n > '', 1n <= '1', '0x10' > 15n, '0x10' < 17n, 1n < ' 2 ', 1n < '1n'].join()
//// relational with booleans and null
[1n > true, 1n >= true, 0n < true, 0n >= null, 1n > null, 1n > undefined, 1n < undefined].join()
//// exactness against numbers beyond 2 ** 53
[9007199254740993n > 9007199254740992, 9007199254740993n == 9007199254740992, 9007199254740992n == 9007199254740992, 9007199254740993n < 9007199254740994, 2n ** 1024n > Number.MAX_VALUE].join()
//// a BigInt beyond the largest double against infinities
[-(2n ** 1024n) < -Infinity, -(2n ** 1024n) > -Infinity, (2n ** 1024n) > Number.MAX_VALUE, (2n ** 1024n) < Infinity].join()
//// loose equality
[1n == 1, 1n == 1.5, 1n == '1', 1n == '1.0', 1n == ' 1 ', 1n == 'x', 1n == true, 0n == false, 0n == '', 1n == null, 1n == undefined, 1n == 1n, 1n == 2n, 0n == -0, 0n == NaN].join()
//// loose equality with objects
[1n == Object(1n), Object(1n) == 1n, Object(1n) == Object(1n), 1n == { valueOf() { return 1n } }, 1n == { valueOf() { return 1 } }, 1n == [1]].join()
//// strict equality
[1n === 1n, 1n === 1, 1n !== 1, 2n ** 70n === 2n ** 70n, -1n === -1n, 1n === Object(1n), 0n === -0n].join()
//// equality of equal values in different cells
var a = 2n ** 80n; var b = 2n ** 79n * 2n; [a === b, a == b, Object.is(a, b), [a].includes(b), [a].indexOf(b)].join()
//// Object.is and SameValueZero
[Object.is(1n, 1n), Object.is(1n, 1), Object.is(0n, -0n), [1n].includes(1n), [1n].includes(1), [NaN].includes(NaN)].join()
//// the BigInt function
[BigInt(0), BigInt(10), BigInt(-10), BigInt(1e21), BigInt(2 ** 53), BigInt(true), BigInt(false), BigInt('12'), BigInt(' 12 '), BigInt('-12'), BigInt('+12'), BigInt(''), BigInt('  '), BigInt('0x1f'), BigInt('0o17'), BigInt('0b101'), BigInt(5n)].map(String).join()
//// BigInt of a Number with a fraction
try { BigInt(1.5) } catch (e) { e.name }
//// BigInt of NaN and Infinity
var r = []; for (var v of [NaN, Infinity, -Infinity]) { try { BigInt(v) } catch (e) { r.push(e.name) } } r.join()
//// BigInt of bad strings
var r = []; for (var v of ['1.5', '1e3', 'x', '1n', '0x', '-0x1', '+0x1', '1_0', '--1', '+-1', '0b2', '0o8', '1 1']) { try { r.push(String(BigInt(v))) } catch (e) { r.push(e.name) } } r.join()
//// BigInt of undefined, null and symbol
var r = []; for (var v of [undefined, null, Symbol()]) { try { BigInt(v) } catch (e) { r.push(e.name) } } r.join()
//// BigInt of an object
[String(BigInt({ valueOf() { return 7 } })), String(BigInt({ valueOf() { return 7n } })), String(BigInt({ toString() { return '9' } })), String(BigInt([5])), String(BigInt(Object(3n)))].join()
//// BigInt is not a constructor
var r = []; try { new BigInt(1) } catch (e) { r.push(e.name) } try { new BigInt() } catch (e) { r.push(e.name) } [typeof BigInt, BigInt.length, BigInt.name, BigInt.prototype.constructor === BigInt].concat(r).join()
//// asIntN and asUintN
[BigInt.asIntN(8, 255n), BigInt.asIntN(8, 128n), BigInt.asIntN(8, 127n), BigInt.asIntN(8, -129n), BigInt.asIntN(0, 5n), BigInt.asIntN(64, 2n ** 63n), BigInt.asIntN(64, -(2n ** 63n)), BigInt.asIntN(1, 1n), BigInt.asIntN(1, 2n), BigInt.asIntN(200, -5n), BigInt.asUintN(8, 256n), BigInt.asUintN(8, -1n), BigInt.asUintN(0, 5n), BigInt.asUintN(64, -1n), BigInt.asUintN(65, -1n), BigInt.asUintN(1, 3n)].map(String).join()
//// asIntN and asUintN arguments
var r = []; for (var f of [function () { return BigInt.asIntN(-1, 1n) }, function () { return BigInt.asIntN(2 ** 53, 1n) }, function () { return BigInt.asIntN(8, 1) }, function () { return BigInt.asUintN(8, '12') }, function () { return BigInt.asUintN('8', 300n) }, function () { return BigInt.asIntN(8.9, 255n) }, function () { return BigInt.asIntN(undefined, 5n) }, function () { return BigInt.asUintN(2 ** 53 - 1, 5n) }, function () { return BigInt.asUintN(2 ** 53 - 1, -5n) }]) { try { r.push(String(f())) } catch (e) { r.push(e.name) } } r.join()
//// toString with a radix
[(255n).toString(), (255n).toString(16), (255n).toString(2), (-255n).toString(36), (0n).toString(7), (2n ** 100n).toString(36), (2n ** 100n).toString(2).length].join()
//// toString radix errors
var r = []; for (var v of [1, 0, 37, 'x', null]) { try { r.push((10n).toString(v)) } catch (e) { r.push(e.name) } } r.join()
//// toString of a wrapper and with no radix
[Object(5n).toString(), Object(5n).toString(2), (5n).toString(undefined), (5n).toLocaleString(), BigInt.prototype.toString.call(7n)].join()
//// valueOf and wrapper identity
var w = Object(3n); [typeof w.valueOf(), w.valueOf() === 3n, w + 1n === 4n, typeof w, w instanceof BigInt, Object(3n) === Object(3n)].join()
//// this checks
var r = []; for (var f of [function () { return BigInt.prototype.toString.call(1) }, function () { return BigInt.prototype.valueOf.call({}) }, function () { return BigInt.prototype.toString.call('1') }, function () { return BigInt.prototype.toLocaleString.call(undefined) }]) { try { r.push(String(f())) } catch (e) { r.push(e.name) } } r.join()
//// methods on a primitive
[(5n).toString(), (5n).valueOf() === 5n, 5n.constructor === BigInt, (5n).hasOwnProperty('x'), (5n)['toString'] === BigInt.prototype.toString].join()
//// Object.prototype.toString
[Object.prototype.toString.call(1n), Object.prototype.toString.call(Object(1n)), BigInt.prototype[Symbol.toStringTag], Object.getPrototypeOf(Object(1n)) === BigInt.prototype].join()
//// descriptor of the prototype tag
var d = Object.getOwnPropertyDescriptor(BigInt.prototype, Symbol.toStringTag); [d.value, d.writable, d.enumerable, d.configurable].join()
//// own keys of the constructor and prototype
[Object.getOwnPropertyNames(BigInt).sort().join(), Object.getOwnPropertyNames(BigInt.prototype).filter(function (n) { return n !== 'toLocaleString' }).sort().join()].join('|')
//// property keys from a BigInt
var o = {}; o[1n] = 'a'; o[2n ** 70n] = 'b'; [Object.keys(o).join(), o[1], o['1'], o[1], o[2n ** 70n]].join()
//// BigInt keys in object literals and classes
var o = { 1n: 'a', 0x10n: 'b' }; class C { 2n() { return 'm' } static 3n = 'f' } [Object.keys(o).join(), new C()[2](), C[3]].join()
//// Number conversion
[Number(5n), Number(-5n), Number(2n ** 53n), Number(2n ** 53n + 1n), Number(2n ** 53n + 2n), Number(2n ** 1024n), Number(-(2n ** 1024n)), Number(2n ** 1024n - 1n), Number(2n ** 1023n), Number(0n), Number(2n ** 64n + 2n ** 11n), Number(2n ** 64n + 2n ** 11n + 1n), Number(2n ** 64n + 3n * 2n ** 11n)].join()
//// Number conversion is exact about ties
[Number(2n ** 53n + 1n) === 2 ** 53, Number(2n ** 53n + 3n) === 2 ** 53 + 4, Number((2n ** 53n + 1n) * 2n ** 64n + 1n) === (2 ** 53 + 2) * 2 ** 64, Number((2n ** 53n + 1n) * 2n ** 64n) === 2 ** 53 * 2 ** 64].join()
//// functions that refuse a BigInt
var r = []; for (var f of [function () { return +1n }, function () { return Math.abs(1n) }, function () { return Math.max(1n) }, function () { return isNaN(1n) }, function () { return Number.isInteger(1n) }, function () { return parseInt(1n) }, function () { return new Date(1n) }, function () { return [1, 2][1n] }, function () { return 'abc'.charAt(1n) }, function () { return new Array(1n).length }, function () { return isFinite(1n) }]) { try { r.push(String(f())) } catch (e) { r.push(e.name) } } r.join()
//// BigInt as an index
var a = ['a', 'b', 'c']; [a[1n], a[2n], a[3n], a.at(0), 1n in a, 5n in a, 'length' in a].join()
//// Map and Set
var m = new Map([[1n, 'a'], [2n ** 80n, 'b']]); var s = new Set([1n, 1n, 2n, 2n ** 80n, 2n ** 80n, 1]); [m.get(1n), m.get(2n ** 80n), m.get(1), m.has(2n ** 80n), s.size, s.has(1n), s.has(1), s.has(2n ** 80n)].join()
//// WeakMap rejects a BigInt key
var r = []; try { new WeakMap().set(1n, 1) } catch (e) { r.push(e.name) } try { new WeakSet().add(1n) } catch (e) { r.push(e.name) } r.join()
//// Array methods
[[3n, 1n, 2n].sort().join(), [3n, 1n, 2n].sort(function (a, b) { return a < b ? -1 : a > b ? 1 : 0 }).join(), [1n, 2n].indexOf(2n), [1n, 2n].lastIndexOf(1n), [1n, 2n].includes(2n), [1n, [2n]].join(), [1n, 2n].toString(), String([10n, 9n].sort())].join('|')
//// reduce with BigInt
[1n, 2n, 3n, 4n].reduce(function (a, b) { return a * b }, 1n).toString()
//// factorial and fibonacci
var f = 1n; for (var i = 1n; i <= 30n; i++) f *= i; var a = 0n, b = 1n; for (var i = 0; i < 200; i++) { var t = a + b; a = b; b = t } [String(f), String(a)].join()
//// JSON
var r = []; for (var f of [function () { return JSON.stringify(1n) }, function () { return JSON.stringify({ a: 1n }) }, function () { return JSON.stringify([1n]) }, function () { return JSON.stringify(Object(1n)) }, function () { return JSON.stringify({ a: 1n }, function (k, v) { return typeof v === 'bigint' ? String(v) : v }) }, function () { BigInt.prototype.toJSON = function () { return 'J' + this }; try { return JSON.stringify([1n, { b: 2n }]) } finally { delete BigInt.prototype.toJSON } }, function () { return JSON.stringify(Object(5n), function (k, v) { return typeof v }) }]) { try { r.push(String(f())) } catch (e) { r.push(e.name) } } r.join()
//// toJSON on the prototype sees a primitive this
var seen; BigInt.prototype.toJSON = function () { 'use strict'; seen = typeof this; return 1 }; var out = JSON.stringify(2n); delete BigInt.prototype.toJSON; [out, seen].join()
//// ToPrimitive hints
var log = []; var o = { [Symbol.toPrimitive](h) { log.push(h); return 3n } }; o * 2n; o + 2n; o < 2n; o == 3n; `${o}`; [log.join(), String(o * 2n)].join('|')
//// valueOf returning a BigInt
var o = { valueOf() { return 5n } }; [o + 1n, o * 2n, -o, ~o, o > 4n, o == 5n, o === 5n].map(String).join()
//// order of conversion
var log = []; var a = { valueOf() { log.push('a'); return 1n } }, b = { valueOf() { log.push('b'); return 2n } }; a + b; a - b; a < b; b < a; a == b; log.join('')
//// object operands that give mixed types
var r = []; try { ({ valueOf() { return 1n } }) + 1 } catch (e) { r.push(e.name) } try { ({ valueOf() { return 1 } }) * 1n } catch (e) { r.push(e.name) } r.join()
//// typeof with the typeof operator and comparisons of types
[typeof 1n === 'bigint', typeof BigInt(1), typeof Object(1n), typeof BigInt, typeof BigInt.prototype].join()
//// switch and equality
function f(x) { switch (x) { case 1n: return 'one'; case 2: return 'two'; default: return 'other' } } [f(1n), f(1), f(2), f(2n)].join()
//// conditionals and loops
var n = 0n, c = 0; while (n < 5n) { n++; c++ } var k = 3n; var out = []; for (; k; k--) out.push(String(k)); [c, out.join(), 0n || 'z', 1n && 'y', 0n ?? 'n', null ?? 1n].join()
//// string conversions
[String(2n ** 64n), (2n ** 64n) + '', `${-(2n ** 64n)}`, 'x'.repeat(Number(3n)), ('' + 10n).length, [1n, 22n, 333n].join('-')].join()
//// parsing and printing round trip
var s = '123456789'.repeat(20); [BigInt(s).toString() === s, BigInt('-' + s).toString() === '-' + s, BigInt('0x' + 'f'.repeat(50)).toString(16) === 'f'.repeat(50), BigInt('0b' + '1'.repeat(100)) === 2n ** 100n - 1n, BigInt('0o' + '7'.repeat(30)) === 8n ** 30n - 1n].join()
//// whitespace around BigInt strings
[BigInt('\n12\t'), BigInt(' 12 '), BigInt('﻿7'), BigInt('0x1F  ')].map(String).join()
//// exceptions are thrown in the right order
var log = []; try { (log.push(1), 1n) / (log.push(2), 0n) } catch (e) { log.push(e.name) } log.join()
//// closures and BigInt state
function counter() { var n = 0n; return function () { return ++n } } var c = counter(); c(); c(); String(c())
//// generators and BigInt
function* g() { var a = 0n, b = 1n; while (true) { yield a; var t = a + b; a = b; b = t } } var out = []; for (var v of g()) { if (v > 100n) break; out.push(v) } out.join()
//// destructuring and spread
var [a, b = 2n, ...r] = [1n, undefined, 3n, 4n]; var { x = 5n } = {}; [a, b, r.join(), x].map(String).join()
//// default parameters and rest
function f(a = 1n, ...r) { return a + BigInt(r.length) } [f(), f(5n), f(undefined, 1, 2)].map(String).join()
//// class fields with BigInt
class A { static n = 1n; m = 2n; get v() { return this.m * A.n } } String(new A().v)
//// async
async function f() { var a = await 5n; return a * 2n } f().then(function (v) { return String(v) })
//// huge multiplication
var a = 2n ** 5000n; var b = 3n ** 3000n; var c = a * b; [(c / b === a), (c / a === b), c % a === 0n, c.toString().length, (c >> 4000n).toString(36).slice(0, 20)].join()
//// huge division with a remainder
var a = 7n ** 4000n + 12345n; var b = 5n ** 1500n + 1n; var q = a / b, r = a % b; [q * b + r === a, r < b, r >= 0n, (-a) / b === -q, (-a) % b === -r].join()
//// division corner cases
var a = (1n << 128n) - 1n, b = (1n << 64n); var c = (1n << 96n) + 5n; [a / b, a % b, (a * a) / a === a, (c * c) / (c - 1n), (c * c) % (c - 1n), ((1n << 200n) - 1n) / ((1n << 100n) + 1n), ((1n << 200n) - 1n) % ((1n << 100n) + 1n), (0x8000000000000000n * 0xffffffffffffffffn) / 0x8000000000000001n].map(String).join()
//// Karatsuba-sized values are exact
var a = (10n ** 3000n - 1n) / 9n; var b = a * a; [b.toString().length, (b % 1000000007n).toString(), (b / a === a)].join()
//// results too large
var r = []; try { 2n ** 1048577n } catch (e) { r.push(e.name) } try { (2n ** 1048576n) * 2n } catch (e) { r.push(e.name) } try { 1n << 1048577n } catch (e) { r.push(e.name) } r.join()
//// a large size works
var a = 1n << 1000000n; [a.toString(16).length, (a >> 999999n) === 2n, (a / a) === 1n].join()
//// one bit more than the limit does not
try { 1n << 1048577n; 'no' } catch (e) { e.name }
//// toString in every radix, power-of-two radices included
var r = []; var vals = [0n, 1n, -1n, 31n, 32n, 33n, 255n, 256n, 4294967295n, 4294967296n, -4294967297n, 2n ** 64n - 1n, 2n ** 64n, -(2n ** 100n) + 7n, 123456789012345678901234567890123456789n, (1n << 333n) - 1n, -(1n << 333n)]; for (var i = 0; i < vals.length; i++) for (var b = 2; b <= 36; b++) r.push(vals[i].toString(b)); var h = r.join(',').length; r.slice(0, 40).join('|') + '|' + h + '|' + r[r.length - 1] + '|' + r[r.length - 20]
//// toString and parse round trip across radices
var ok = true; var x = (1n << 700n) - (3n ** 200n); for (var b = 2; b <= 36; b++) { var s = x.toString(b); var back = 0n; var bb = BigInt(b); for (var i = (s[0] === '-' ? 1 : 0); i < s.length; i++) back = back * bb + BigInt(parseInt(s[i], b)); if (s[0] === '-') back = -back; if (back !== x) ok = false } ok
