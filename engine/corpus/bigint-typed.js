//// construct and read
var a = new BigInt64Array(3); a[0] = 5n; a[1] = -1n; a[2] = 2n ** 63n; [a.length, a[0], a[1], a[2], a.BYTES_PER_ELEMENT, BigInt64Array.BYTES_PER_ELEMENT].join()
//// unsigned wrap
var a = new BigUint64Array(3); a[0] = -1n; a[1] = 2n ** 64n + 7n; a[2] = 2n ** 63n; [a[0], a[1], a[2]].join()
//// number into bigint array throws
var a = new BigInt64Array(1); try { a[0] = 1 } catch (e) { e.name }
//// bigint into number array throws
var a = new Int8Array(1); try { a[0] = 1n } catch (e) { e.name }
//// from array of bigints
BigInt64Array.from([1n, 2n, 3n]).join()
//// of
BigUint64Array.of(1n, 2n).join()
//// from iterable with map
BigInt64Array.from(new Set([1n, 2n]), function (x) { return x * 2n }).join()
//// from numbers throws
try { BigInt64Array.from([1, 2]) } catch (e) { e.name }
//// ctor from typed array of same content
var u = new BigUint64Array([1n, 2n ** 64n - 1n]); new BigInt64Array(u).join()
//// ctor from mixed content throws
try { new BigInt64Array(new Int8Array(2)) } catch (e) { e.name }
//// set between
var a = new BigInt64Array(3); a.set(new BigUint64Array([7n, 8n]), 1); a.join()
//// set mixed throws
var a = new BigInt64Array(3); try { a.set(new Float32Array(1)) } catch (e) { e.name }
//// set from array of bigints
var a = new BigInt64Array(3); a.set([4n, 5n], 1); a.join()
//// fill
new BigInt64Array(3).fill(9n).join()
//// fill number throws
try { new BigInt64Array(3).fill(9) } catch (e) { e.name }
//// fill with string and bool
var a = new BigInt64Array(2); a.fill('12'); var b = new BigInt64Array(2); b.fill(true); a.join() + '|' + b.join()
//// includes indexOf lastIndexOf
var a = new BigInt64Array([1n, 2n, 3n, 2n]); [a.includes(2n), a.includes(2), a.indexOf(2n), a.indexOf(2), a.lastIndexOf(2n), a.indexOf(9n)].join()
//// out of range bigint search
var a = new BigInt64Array([1n]); [a.includes(2n ** 64n + 1n), a.indexOf(2n ** 64n + 1n)].join()
//// join and toString
var a = new BigInt64Array([1n, -2n]); [a.join(), a.join('-'), String(a), a.toLocaleString()].join('|')
//// sort default
new BigInt64Array([3n, -1n, 2n]).sort().join()
//// sort unsigned order
new BigUint64Array([3n, 2n ** 64n - 1n, 2n]).sort().join()
//// sort comparator
new BigInt64Array([3n, 1n, 2n]).sort(function (a, b) { return a < b ? 1 : a > b ? -1 : 0 }).join()
//// toSorted toReversed with
var a = new BigInt64Array([3n, 1n, 2n]); [a.toSorted().join(), a.toReversed().join(), a.with(1, 9n).join()].join('|')
//// with number throws
try { new BigInt64Array(2).with(0, 1) } catch (e) { e.name }
//// reverse slice subarray
var a = new BigInt64Array([1n, 2n, 3n]); a.reverse(); [a.join(), a.slice(1).join(), a.subarray(1, 2).join()].join('|')
//// map filter
var a = new BigInt64Array([1n, 2n, 3n]); [a.map(function (x) { return x * x }).join(), a.filter(function (x) { return x > 1n }).join()].join('|')
//// map to number throws
try { new BigInt64Array(1).map(function () { return 1 }) } catch (e) { e.name }
//// find reduce every some
var a = new BigInt64Array([1n, 2n, 3n]); [a.find(function (x) { return x > 1n }), a.findLast(function (x) { return x < 3n }), a.reduce(function (s, x) { return s + x }, 0n), a.every(function (x) { return x > 0n }), a.some(function (x) { return x > 2n })].join()
//// at entries values keys
var a = new BigInt64Array([1n, 2n]); [a.at(-1), Array.from(a.entries()).join(), Array.from(a.values()).join(), typeof a.at(0)].join('|')
//// forEach order
var out = []; new BigUint64Array([5n, 6n]).forEach(function (x, i) { out.push(typeof x + x + i) }); out.join()
//// copyWithin
new BigInt64Array([1n, 2n, 3n, 4n]).copyWithin(0, 2).join()
//// toStringTag and proto
var a = new BigInt64Array(1); [Object.prototype.toString.call(a), Object.getPrototypeOf(BigInt64Array) === Object.getPrototypeOf(Int8Array), BigInt64Array.name, BigInt64Array.length, BigUint64Array.name].join()
//// buffer views share
var b = new ArrayBuffer(16); var a = new BigInt64Array(b); a[0] = 258n; var c = new Uint8Array(b); [c[0], c[1], c[8]].join()
//// offset and length ctor
var b = new ArrayBuffer(24); var a = new BigInt64Array(b, 8, 1); [a.length, a.byteOffset, a.byteLength].join()
//// misaligned ctor throws
try { new BigInt64Array(new ArrayBuffer(16), 4) } catch (e) { e.name }
//// ctor from array and array-like
[new BigInt64Array([1n, 2n]).join(), new BigInt64Array({length: 2, 0: 3n, 1: 4n}).join()].join('|')
//// ctor from numbers array throws
try { new BigInt64Array([1, 2]) } catch (e) { e.name }
//// own property descriptor and keys
var a = new BigInt64Array([1n, 2n]); var d = Object.getOwnPropertyDescriptor(a, 0); [typeof d.value, d.writable, d.enumerable, d.configurable, Object.keys(a).join()].join()
//// defineProperty value
var a = new BigInt64Array(1); Object.defineProperty(a, 0, {value: 5n}); a[0] + ''
//// defineProperty wrong type throws
var a = new BigInt64Array(1); try { Object.defineProperty(a, 0, {value: 5}) } catch (e) { e.name }
//// for-of and spread
var a = new BigUint64Array([1n, 2n]); var o = []; for (var x of a) o.push(x); [o.join(), [...a].join()].join('|')
//// JSON.stringify of bigint array throws, Array.from works
var a = new BigInt64Array([1n]); try { JSON.stringify(a) } catch (e) { e.name }
//// species mixed throws
class X extends BigInt64Array { static get [Symbol.species]() { return Int8Array } } try { new X(2).slice() } catch (e) { e.name }
//// species mixed throws map
class X extends BigInt64Array { static get [Symbol.species]() { return Float64Array } } try { new X(2).map(function (v) { return v }) } catch (e) { e.name }
//// DataView get/set
var d = new DataView(new ArrayBuffer(16)); d.setBigInt64(0, -2n); d.setBigUint64(8, 2n ** 64n - 1n, true); [d.getBigInt64(0), d.getBigUint64(0), d.getBigInt64(8, true), d.getBigUint64(8, true), d.getUint8(7), d.getUint8(8)].join()
//// DataView endianness
var d = new DataView(new ArrayBuffer(8)); d.setBigUint64(0, 0x0102030405060708n); var a = []; for (var i = 0; i < 8; i++) a.push(d.getUint8(i)); d.setBigUint64(0, 0x0102030405060708n, true); var b = []; for (var i = 0; i < 8; i++) b.push(d.getUint8(i)); a.join('') + '|' + b.join('')
//// DataView number rejected
var d = new DataView(new ArrayBuffer(8)); try { d.setBigInt64(0, 1) } catch (e) { e.name }
//// DataView string and boolean coerce
var d = new DataView(new ArrayBuffer(16)); d.setBigInt64(0, '77'); d.setBigInt64(8, true); d.getBigInt64(0) + ',' + d.getBigInt64(8)
//// DataView range
var d = new DataView(new ArrayBuffer(8)); var r = []; try { d.getBigInt64(1) } catch (e) { r.push(e.name) } try { d.setBigInt64(1, 0n) } catch (e) { r.push(e.name) } try { d.getBigInt64(-1) } catch (e) { r.push(e.name) } r.join()
//// DataView coercion order index before value
var d = new DataView(new ArrayBuffer(8)); var log = []; try { d.setBigInt64({ valueOf: function () { log.push('i'); return 0 } }, { valueOf: function () { log.push('v'); return 1n } }, { valueOf: function () { log.push('l'); return true } }) } catch (e) { log.push(e.name) } log.join()
//// DataView value coerced before range check
var d = new DataView(new ArrayBuffer(8)); var log = []; try { d.setBigInt64(100, { valueOf: function () { log.push('v'); return 1n } }) } catch (e) { log.push(e.name) } log.join()
//// DataView lengths and names
[DataView.prototype.getBigInt64.length, DataView.prototype.setBigInt64.length, DataView.prototype.getBigUint64.name, DataView.prototype.setBigUint64.name].join()
//// DataView getBigInt64 on a detached buffer
var b = new ArrayBuffer(8); var d = new DataView(b); b.transfer(); try { d.getBigInt64(0) } catch (e) { e.name }
//// typed array on a resizable buffer
var b = new ArrayBuffer(16, { maxByteLength: 32 }); var a = new BigInt64Array(b); a[1] = 3n; b.resize(32); [a.length, a[1], a[3]].join()
//// out of bounds reads are undefined
var a = new BigInt64Array(2); [a[2], a[-1], a['1.5'], 2 in a, 1 in a].join()
//// out of bounds writes are ignored
var a = new BigInt64Array(1); a[5] = 1n; a[-1] = 2n; a.length + ',' + Object.keys(a).join()
//// out of bounds write still coerces
var a = new BigInt64Array(1); var log = []; a[5] = { valueOf: function () { log.push('c'); return 1n } }; try { a[5] = 3 } catch (e) { log.push(e.name) } log.join()
//// Reflect.set and defineProperty on bigint arrays
var a = new BigInt64Array(1); [Reflect.set(a, 0, 5n), a[0], Reflect.set(a, 3, 1n), Reflect.defineProperty(a, 0, { value: 7n }), a[0], Reflect.has(a, 0)].join()
//// freezing a bigint array with elements throws
var a = new BigInt64Array(1); try { Object.freeze(a) } catch (e) { e.name }
//// a bigint element is a real bigint
var a = new BigInt64Array([3n]); [typeof a[0], a[0] === 3n, a[0] + 1n, Object.is(a[0], 3n), a[0] instanceof BigInt].join()
//// values are copies
var a = new BigInt64Array([1n]); var x = a[0]; a[0] = 2n; x + ',' + a[0]
//// large and edge values
var a = new BigInt64Array(4); a[0] = 2n ** 63n - 1n; a[1] = -(2n ** 63n); a[2] = 2n ** 64n + 5n; a[3] = -(2n ** 70n) - 1n; a.join()
var a = new BigUint64Array(4); a[0] = 2n ** 64n - 1n; a[1] = -1n; a[2] = 2n ** 128n + 9n; a[3] = -(2n ** 70n) + 3n; a.join()
//// signed and unsigned share bytes
var b = new ArrayBuffer(8); var s = new BigInt64Array(b); var u = new BigUint64Array(b); s[0] = -1n; u[0] + ',' + (u[0] = 5n, s[0])
//// sort mixed signs
new BigInt64Array([5n, -3n, 0n, -1n, 9n, -9n]).sort().join()
new BigUint64Array([5n, 2n ** 63n, 0n, 2n ** 64n - 1n, 9n]).toSorted().join()
//// sort comparator exceptions and number results
var a = new BigInt64Array([3n, 1n, 2n]); try { a.sort(function () { throw new RangeError('x') }) } catch (e) { e.name } 
var a = new BigInt64Array([3n, 1n, 2n]); a.sort(function (x, y) { return Number(x - y) }); a.join()
//// sort comparator result bigint throws
try { new BigInt64Array([3n, 1n]).sort(function (x, y) { return x - y }) } catch (e) { e.name }
//// sort comparator sees bigints
var seen = []; new BigInt64Array([3n, 1n, 2n]).sort(function (x, y) { seen.push(typeof x + typeof y); return 0 }); seen[0]
//// fill ranges and coercion order
var a = new BigInt64Array(5); a.fill(7n, 1, 3); a.join()
var a = new BigInt64Array(3); var log = []; try { a.fill({ valueOf: function () { log.push('v'); return 1n } }, { valueOf: function () { log.push('s'); return 0 } }) } catch (e) {} log.join()
//// copyWithin and slice across views
var b = new ArrayBuffer(32); var a = new BigInt64Array(b); a.set([1n, 2n, 3n, 4n]); a.copyWithin(1, 0, 3); a.join()
//// slice with species default keeps type
var a = new BigUint64Array([1n, 2n, 3n]); var s = a.slice(1); [s.constructor.name, s.join(), s.buffer === a.buffer].join()
//// subarray shares memory
var a = new BigInt64Array([1n, 2n, 3n]); var s = a.subarray(1); s[0] = 9n; a.join()
//// from with this and mapper
var out = BigUint64Array.from.call(BigUint64Array, [1n, 2n], function (x, i) { return x + BigInt(i) }); out.join()
//// from rejects number from mapper
try { BigInt64Array.from([1n], function () { return 1 }) } catch (e) { e.name }
//// of with mixed throws
try { BigInt64Array.of(1n, 2) } catch (e) { e.name }
//// entries values rooted across many allocations
var a = new BigInt64Array(200); for (var i = 0; i < 200; i++) a[i] = BigInt(i) * 1000000007n; var s = 0n; for (var x of a) s += x; s + ''
//// join is a string of decimal bigints
new BigInt64Array([2n ** 62n, -(2n ** 62n)]).join(' ')
//// toLocaleString
new BigInt64Array([1n, 22n]).toLocaleString()
//// includes with fromIndex
var a = new BigInt64Array([1n, 2n, 3n]); [a.includes(1n, 1), a.includes(3n, -1), a.indexOf(3n, -1), a.lastIndexOf(1n, -3), a.lastIndexOf(1n, -4)].join()
//// includes number against bigint array
var a = new BigInt64Array([1n]); [a.includes(1), a.includes('1'), a.includes(undefined), a.indexOf(1)].join()
//// Object.entries and getOwnPropertyNames
var a = new BigInt64Array([4n, 5n]); [Object.entries(a).join(';'), Object.getOwnPropertyNames(a).join(), JSON.stringify(Object.assign({}, a), function (k, v) { return typeof v === 'bigint' ? String(v) : v })].join('|')
//// array destructuring and spread
var [x, y] = new BigUint64Array([1n, 2n]); Array.from(new BigUint64Array([x, y, 3n])).join()
//// Array.prototype methods on bigint arrays
var a = new BigInt64Array([1n, 2n, 3n]); [Array.prototype.map.call(a, function (x) { return x * 2n }).join(), Array.prototype.slice.call(a, 1).join(), Array.prototype.indexOf.call(a, 2n), Array.isArray(a)].join()
//// TypedArray.prototype.set with overlap
var a = new BigInt64Array([1n, 2n, 3n, 4n]); a.set(a.subarray(0, 3), 1); a.join()
//// set with array-like of strings coerces
var a = new BigInt64Array(2); a.set(['5', true]); a.join()
//// set from array-like with number throws and stops
var a = new BigInt64Array(3); try { a.set([1n, 2, 3n]) } catch (e) { e.name + ':' + a.join() }
//// toString tag and species getter
[BigInt64Array[Symbol.species] === BigInt64Array, Object.getPrototypeOf(BigUint64Array.prototype) === Object.getPrototypeOf(Int8Array.prototype), new BigInt64Array(0)[Symbol.toStringTag]].join()
//// constructor length and not callable
try { BigInt64Array(1) } catch (e) { e.name }
//// ctor from arraybuffer with length tracking
var b = new ArrayBuffer(24); var a = new BigUint64Array(b, 8); [a.length, a.byteLength].join()
//// ctor length not multiple throws
try { new BigInt64Array(new ArrayBuffer(12)) } catch (e) { e.name }
//// ctor negative or huge length throws
var r = []; try { new BigInt64Array(-1) } catch (e) { r.push(e.name) } try { new BigInt64Array(2 ** 53) } catch (e) { r.push(e.name) } r.join()
//// ctor from iterable of strings coerces
new BigInt64Array(new Set(['1', '2'])).join()
//// ctor from generator
function* g() { yield 1n; yield 2n } new BigUint64Array(g()).join()
//// ctor from object with valueOf
var o = { length: 1, 0: { valueOf: function () { return 4n } } }; new BigInt64Array(o).join()
//// ctor throws on symbol and undefined element
var r = []; try { new BigInt64Array([Symbol()]) } catch (e) { r.push(e.name) } try { new BigInt64Array([undefined]) } catch (e) { r.push(e.name) } try { new BigInt64Array([null]) } catch (e) { r.push(e.name) } r.join()
//// ctor from string element parse errors
var r = []; try { new BigInt64Array(['x']) } catch (e) { r.push(e.name) } try { new BigInt64Array(['1.5']) } catch (e) { r.push(e.name) } new BigInt64Array(['0x10', ' 7 ', '']).join() + '|' + r.join()
