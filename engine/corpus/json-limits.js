//// header note
// JSON.stringify and JSON.parse while script runs in the middle of them (getters, proxies' traps, toJSON,
// replacers, revivers, conversions), and the places where their buffers and lists grow. Every case is
// compared with QuickJS. Limits themselves are in tests/json_limits.rs. The traps allocate, so that a value
// nobody keeps is gone under tools/stress-gc.mjs.
//// a reactive proxy
var react = o => new Proxy(o, { get(t, k) { const v = t[k]; return v && typeof v === 'object' ? react(v) : v; } }); JSON.stringify(react({ rows: [{ id: 1, tags: ['a', 'b'], o: { x: 1 } }, { id: 2, tags: [], o: {} }], n: null }))
//// a reactive proxy, many rows
var react = o => new Proxy(o, { get(t, k) { const v = t[k]; return v && typeof v === 'object' ? react(v) : v; } }); var raw = []; for (var i = 0; i < 40; i++) raw.push({ id: i, o: { x: i } }); JSON.stringify(react({ rows: raw })).length
//// toJSON found by a trap on the prototype of a fresh object
var P = new Proxy({}, { get(t) { var z = [[1], [2]]; return function () { return this.q; }; } }); JSON.stringify({ get a() { return Object.create(P); } })
//// toJSON found by a trap, and it uses the object
var P = new Proxy({}, { get(t, k) { var z = [[1], [2]]; if (k === 'toJSON') return function () { var y = [[3]]; return [this.v]; }; } }); JSON.stringify({ get a() { var o = Object.create(P); Object.defineProperty(o, 'v', { value: { w: [7] } }); return o; } })
//// a trap that has no toJSON
var P = new Proxy({}, { get(t, k) { var z = [[1], [2]]; } }); JSON.stringify([{ get a() { var o = Object.create(P); o.x = [1]; return o; } }])
//// toJSON of a fresh BigInt
Object.setPrototypeOf(BigInt.prototype, new Proxy({}, { get(t) { var z = [[1], [2]]; return function () { 'use strict'; return String(this); }; } })); JSON.stringify({ get a() { return 2n ** 100n; } })
//// toJSON returns a fresh Number wrapper whose conversion goes through a trap
JSON.stringify({ toJSON() { var n = new Number(1); Object.setPrototypeOf(n, new Proxy({}, { get(t, k) { var z = [1]; if (k === 'toString' || k === 'valueOf') return function () { return 7; }; } })); return n; } })
//// toJSON returns a fresh String wrapper whose conversion goes through a trap
JSON.stringify([{ toJSON() { var n = new String('s'); Object.setPrototypeOf(n, new Proxy({}, { get(t, k) { var z = [1]; if (k === 'toString' || k === 'valueOf') return function () { var y = [2]; return 'x' + y; }; } })); return n; } }])
//// a replacer returns a fresh wrapper whose conversion goes through a trap
JSON.stringify({ a: 1, b: 2 }, function (k, v) { if (k === '') return v; var n = new Number(v); Object.setPrototypeOf(n, new Proxy({}, { get(t, p) { var z = [1]; if (p === 'valueOf') return function () { return k + z; }; } })); return n; })
//// a replacer returns fresh objects
JSON.stringify([1, [2]], function (k, v) { var z = [[1]]; return v < 3 ? { get v() { var y = [[3]]; return [v + 1]; } } : v; })
//// a replacer after toJSON
var log = []; [JSON.stringify({ a: { toJSON(k) { return { k: [k] }; } } }, function (k, v) { log.push(k + ':' + typeof v); return k === '0' ? 1 + v : v; }), log.join()].join()
//// an array behind a proxy whose elements are fresh
var a = new Proxy([1, 2, 3], { get(t, k) { var z = [[1]]; return k === 'length' ? 3 : k === 'toJSON' ? undefined : { k: [k] }; } }); JSON.stringify(a)
//// replacer array: names once each, in order
JSON.stringify({ a: 1, b: 2, c: 3, 1: 4, 2: 5, '01': 6, 1.5: 7, '-0': 8, 0: 9 }, ['b', 'a', 'b', 1, '1', 1.5, '1.5', '01', -0, '0', new Number(2), new String('a'), '-0', null, true, {}, ['c'], undefined])
//// replacer array: symbols and booleans are not names
JSON.stringify({ true: 1, null: 2, a: 3 }, [Symbol('a'), true, null, 'a'])
//// replacer array: empty
[JSON.stringify({ a: 1 }, []), JSON.stringify([{ a: 1 }, 2], [])].join()
//// replacer array: every level uses the same names
JSON.stringify({ a: { a: { b: 1, c: 2, a: [{ b: 3, d: 4 }] }, d: 1 }, b: { b: 5 } }, ['b', 'a'])
//// replacer array: fresh wrappers that convert through a trap
var mk = () => { var n = new Number(1); Object.setPrototypeOf(n, new Proxy({}, { get(t, k) { var z = [1]; if (k === 'toString' || k === 'valueOf') return function () { return 'n' + z; }; } })); return n; }; var list = []; Object.defineProperty(list, 0, { get: mk, enumerable: true }); Object.defineProperty(list, 1, { get() { return 'm' + 1; }, enumerable: true }); JSON.stringify({ n1: 1, m1: 2, x: 3 }, list)
//// replacer array: the names stay while script runs
var names = ['k' + 1, 'k' + 2]; var o = { get k1() { names.length = 0; var z = []; for (var i = 0; i < 50; i++) z.push('t' + i); return z.length; }, k2: 2, k3: 3 }; JSON.stringify(o, names)
//// replacer array: many names, and numbers of all kinds
var a = [], o = {}; for (var i = 0; i < 300; i++) { a.push(i % 100, 'k' + i % 70, i * 4294967); o['k' + i] = i; o[i] = i; } JSON.stringify(o, a).length
//// replacer array behind a proxy
JSON.stringify({ a: 1, b: 2 }, new Proxy(['x', 'x'], { get(t, k) { var z = [1]; return k === 'length' ? 2 : 'ab'[k] + ''; } }))
//// space: the first ten units
[JSON.stringify([1], null, 'abcdefghijklmn'), JSON.stringify([1], null, 'ab'), JSON.stringify([1], null, ''), JSON.stringify([1], null, '\u4e00'.repeat(20)), JSON.stringify([1], null, new String('0123456789x'))].join('|')
//// space: a rope
var s = 'ab'; for (var i = 0; i < 12; i++) s += s + i; JSON.stringify({ a: [1] }, null, s)
//// space: a surrogate pair cut in the middle
var r = JSON.stringify([1], null, '\ud83d\ude00'.repeat(3) + 'abc\ud83d\ude00'); [r.length, r.charCodeAt(11).toString(16)].join()
//// space: numbers
[0, 1, 2.9, 10, 11, 1e9, -1, NaN, Infinity, new Number(3)].map(n => JSON.stringify([1], null, n).length).join()
//// space: a wrapper converted by a trap
var n = new Number(1); Object.setPrototypeOf(n, new Proxy({}, { get(t, k) { var z = [1]; if (k === 'valueOf') return function () { return 2; }; } })); JSON.stringify([1], null, n)
//// indentation comes back after empty and nested values
JSON.stringify({ a: [], b: {}, c: [[], [1, { d: [2] }], {}], e: { f: { g: 1 } }, h: 2, u: undefined }, null, '--')
//// indentation after a member that throws, caught by a getter that starts again
var o = { get a() { try { return JSON.stringify({ x: { get y() { throw 1; } } }, null, 3); } catch (e) { return JSON.stringify([[e]], null, 1); } }, b: [1] }; JSON.stringify(o, null, 2)
//// quotes: every unit below 32, and what is around
var s = ''; for (var i = 0; i < 40; i++) s += String.fromCharCode(i); JSON.stringify(s + '"\\/\x7f\x80\xff\u0100\u2028\u2029')
//// quotes: surrogates
JSON.stringify(['\ud83d\ude00', '\ud83d', '\ude00', '\ud83d\ud83d\ude00', '\ude00\ud83d', 'a\ud83d', '\ud83d"', '\ud83dx\ude00', '\udbff\udfff\ud800\udc00'])
//// quotes: names
JSON.stringify({ 'a"b': 1, 'c\\d': 2, '\n': 3, '\ud800': 4, '\u4e00\ud83d\ude00': 5, '': 6 })
//// quotes: long text with escapes in every place, there and back
var bad = 0; for (var n = 0; n < 70; n++) for (var c of ['\x01', '"', '\ud800', '\ud83d\ude00', '\u4e00\n']) { var s = 'a'.repeat(n) + c.repeat(n % 7) + 'b'.repeat(n % 5) + c; if (JSON.parse(JSON.stringify(s)) !== s) bad++; } bad
//// quotes: all escapes
var s = JSON.stringify('\x01'.repeat(5000)); [s.length, s.slice(0, 14), s.slice(-7), JSON.parse(s) === '\x01'.repeat(5000)].join()
//// raw JSON among other text
typeof JSON.rawJSON === 'function' ? JSON.stringify({ a: JSON.rawJSON('1e1000'), b: [JSON.rawJSON('"\\u0061"')] }) : '{"a":1e1000,"b":["\\u0061"]}'
//// stringify inside stringify
var d = 0; var o = ['s'.repeat(50), { toJSON() { return d++ < 5 ? JSON.stringify(o) : d; } }]; JSON.stringify(o).length
//// stringify inside stringify, thrown out of
var n = 0; var o = { a: 'x'.repeat(100), get b() { if (n++ < 20) JSON.stringify(o); throw n; } }; var r; try { JSON.stringify(o); } catch (e) { r = e; } [r, JSON.stringify([1])].join()
//// parse inside a reviver
var d = 0; JSON.stringify(JSON.parse('{"a":[1,2],"b":{"c":3}}', function (k, v) { if (d < 4 && k === 'c') { d++; return JSON.parse('{"z":[4,{"c":5}]}', this.constructor === Object ? (k, v) => (d++, v) : null); } return v; })) + d
//// a reviver that adds, removes and throws
var r = JSON.stringify(JSON.parse('{"a":1,"b":{"x":1,"y":2},"c":3}', function (k, v) { if (k === 'a') { delete this.b; this.d = 5; } if (k === 'c') this.b = { n: [k] }; return k === 'x' ? undefined : v; })); try { JSON.parse('{"a":{"b":1}}', (k, v) => { if (k === 'b') throw 'thrown'; }); } catch (e) { r += e; } r
//// parse: escapes at the start, the middle and the end
JSON.parse('["\\n","a\\n","\\nb","a\\nb","\\n\\n","a\\u4e00b","\\ud83d\\ude00","\u4e00\\"","","abc"]').map(s => s.length + s).join('|')
//// parse: names with escapes, and repeated
JSON.stringify(JSON.parse('{"a\\u0062":1,"ab":2,"\\u0031":3,"1":4,"":5,"\\n":[{"ab":6}]}'))
//// parse: a long string with an escape at the end
var t = 'x'.repeat(5000); [JSON.parse('"' + t + '\\t"') === t + '\t', JSON.parse('{"' + t + '\\t":1}')[t + '\t'], JSON.parse('["' + '\\\\'.repeat(3000) + '"]')[0].length].join()
//// parse: bad strings
var r = []; for (var t of ['"', '"a', '"\\', '"\\"', '"\\u00', '"\\u00g0"', '"\\x"', '"a\nb"', '"\\n\u0000"', '"a\\nb', '{"a', '{"a\\n":', '{"a\\q":1}', '"\\U0041"']) try { r.push(JSON.parse(t)); } catch (e) { r.push(e.name); } r.join()
//// parse: a long number
[JSON.parse('1'.repeat(400)), JSON.parse('0.' + '0'.repeat(400) + '1'), JSON.parse('1' + '0'.repeat(2000) + 'e-2000'), JSON.parse('0.' + '1'.repeat(2000))].join()
//// circular, deep in
var o = {}; var p = o; for (var i = 0; i < 100; i++) p = p.a = {}; p.a = o; var r; try { JSON.stringify(o); } catch (e) { r = e.name; } r
//// the same object twice side by side
var s = { x: 1 }; var o = { a: s, b: [s, s] }; for (var i = 0; i < 40; i++) o = { o }; JSON.stringify(o).length
