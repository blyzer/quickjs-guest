// The text paths with a fast form: short strings, number text, sorting by text, property keys made
// at run time, searching, case mapping. A wrong fast path shows as a mismatch with QuickJS.
//// number text: integers and their edges
[0, -0, 1, -1, 9, 10, 99, 100, 2147483647, 2147483648, -2147483648, -2147483649, 4294967295, 4294967296, 9007199254740991, 9007199254740992, 9007199254740994, -9007199254740992, 1e15, 1e16, 123456789012345680000, 1e20, 1e21, 1.5e21, -1e21, 999999999999999900000].map(String).join()
//// number text: fractions and exponents
[0.5, -0.5, 1.5, 100.25, 0.1 + 0.2, 1 / 3, 1e-6, 1.5e-6, 1e-7, 1.25e-7, 123456.789, 5e-324, 2.2250738585072014e-308, 1.7976931348623157e308, 1e100, 1.1e-100, 4.35, 0.000001234, 1234567890.125, 4503599627370495.5, NaN, Infinity, -Infinity].map(String).join()
//// number text: powers of two and ten both ways
var out = []; for (var i = -30; i <= 80; i += 5) out.push(String(Math.pow(2, i)), String(-Math.pow(10, i / 5)), String(Math.pow(2, i) + 1)); out.join()
//// number text agrees across its users
var n = [0, -0, 7, -12, 3.25, 1e21, 1e-7, 4294967295]; n.map(function (x) { return [x + '', String(x), x.toString(), `${x}`, JSON.stringify(x), Object.keys((function () { var o = {}; o[x] = 1; return o; })())[0]].join('|'); }).join()
//// sort: prefixes, ties past eight units, empty strings
['banana', 'b', '', 'banan', 'bananas', 'abcdefgh', 'abcdefg', 'abcdefghi', 'abcdefghj', 'abcdefgh', 'a', '', 'ab\0', 'ab', 'ab\0\0'].sort().map(function (s) { return JSON.stringify(s); }).join()
//// sort: code units, not code points, and lone surrogates
['\uffff', '\ud83d\ude00', '\ud83d', '\ude00', '\ue000', 'z', '\u00ff', '\u0100', 'a\u0100', 'a\u00ff', 'a\ud83d', 'aa', '\ud83d\ude00a', '\ud83d\ud83d'].sort().map(function (s) { return s.split('').map(function (c) { return c.charCodeAt(0).toString(16); }).join('.'); }).join()
//// sort: mixed widths with long common starts
var p = 'the same long start of every string '; [p + '\u0101', p + '\u00fe', p, p + 'a', p + '\u0101a', p + '\ud800', p + 'b\u4e00', p + 'b'].sort().map(function (s) { return s.length + ':' + s.charCodeAt(s.length - 1); }).join()
//// sort: numbers, null, undefined, booleans, holes and objects by their text
var a = [10, 9, 1, , undefined, null, true, 'null', -1, 1.5, [2], {}, , 'undefined', undefined, 100]; a.sort(); [a.length, a.map(String).join(), 14 in a, 15 in a]
//// sort: stable for equal text
var a = []; for (var i = 0; i < 60; i++) a.push({k: i % 7, i: i, toString: function () { return 'k' + this.k; }}); a.sort().map(function (o) { return o.i; }).join()
//// sort: comparators that lie, return NaN, strings and booleans
[[5, 1, 4].sort(function () { return NaN; }), [5, 1, 4].sort(function (a, b) { return String(a - b); }), [3, 1, 2].sort(function (a, b) { return a > b; }), [3, 1, 2].sort(function () { return -1; }).length].join(';')
//// sort: a throwing toString and a throwing comparator leave the array alone
var a = [3, {toString: function () { throw new Error('no'); }}, 1], b = [3, 2, 1], m = []; try { a.sort(); } catch (e) { m.push(e.message); } try { b.sort(function () { throw new Error('cmp'); }); } catch (e) { m.push(e.message); } [m, a[0], a[2], b]
//// sort: ropes as elements
var a = []; for (var i = 0; i < 40; i++) { var s = 'common beginning, '; s += 'then more text '; s += (i * 7) % 40; a.push(s); } a.sort(); a.map(function (s) { return s.slice(33); }).join()
//// toSorted by text
var a = ['b', 'a', , 'c']; [a.toSorted().length, a.toSorted().join(), a.join()]
//// sort: many strings, against a comparator
var a = [], x = 11; for (var i = 0; i < 3000; i++) { x = (x * 16807) % 2147483647; a.push((x % 3 ? 'k' : 'key-number-') + x % 5000); } var b = a.slice().sort(), c = a.slice().sort(function (p, q) { return p < q ? -1 : p > q ? 1 : 0; }); b.join() === c.join() && b[0] + b[2999] + b[1500]
//// keys made at run time: one string used several times, and equal strings
var o = {}, n = 0; for (var i = 0; i < 300; i++) { var k = 'w' + (i % 50); if (k in o) o[k] = o[k] + 1; else o[k] = 1; if (o['w' + (i % 50)] === o[k]) n++; } [Object.keys(o).length, o.w0, o.w49, n]
//// keys: the same string on several objects, with deletes between
var k = 'na' + 'me' + 1, a = {}, b = {}; a[k] = 1; b[k] = 2; delete a[k]; a[k] = 3; b[k + 0] = 4; [a[k], b[k], b.name10, k in a, delete b[k], k in b, Object.keys(b)]
//// keys: index text and nearly index text
var o = {}; ['1', '01', '1.0', '-1', '4294967294', '4294967295', '0', '', ' 1', '1e3', '10', '2'].forEach(function (k, i) { o[k] = i; }); Object.keys(o).join()
//// keys: wide, long and escaped
var o = {}, l = new Array(60).join('long '); o['\u4e00' + 1] = 1; o[l + 1] = 2; o[l + 2] = 3; o['\ud800'] = 4; o['\u00e9'] = 5; [o['\u4e001'], o[l + '1'], o[l + '2'], o['\ud800'], o['e\u0301'], o['\xe9'], Object.keys(o).length]
//// keys: hundreds on one object, deleted and added again
var o = {}; for (var i = 0; i < 700; i++) o['k' + i] = i; for (var i = 0; i < 700; i += 3) delete o['k' + i]; for (var i = 0; i < 700; i += 6) o['k' + i] = -i; var s = 0, n = 0; for (var k in o) { s += o[k]; n++; } [n, s, 'k3' in o, 'k6' in o, 'k7' in o, Object.keys(o).slice(-3)]
//// search: single units, ends, misses and overlaps
var s = 'abracadabra, abracadabra'; [s.indexOf('a'), s.indexOf('abra', 1), s.indexOf('abra', 8), s.indexOf(''), s.indexOf('', 99), s.indexOf('z'), s.indexOf('abra', 21), s.lastIndexOf('abra'), s.lastIndexOf('abra', 19), s.lastIndexOf('a', 0), s.lastIndexOf(''), s.lastIndexOf('b', -5), 'aaaa'.lastIndexOf('aa'), 'aaaa'.indexOf('aa', 1), s.includes('dab'), s.includes('dab', 7)]
//// search: across widths
var w = 'x\u4e00yabc\u00ffz\ud83d\ude00q'; [w.indexOf('abc'), w.indexOf('\u00ffz'), w.indexOf('\u4e00'), w.indexOf('\ude00'), 'plain text'.indexOf('\u4e00'), 'plain text'.lastIndexOf('\u4e00'), w.lastIndexOf('\ud83d'), w.lastIndexOf('abc'), w.indexOf('q')]
//// search: every position of a unit in a long text
var s = '', out = []; for (var i = 0; i < 40; i++) s += '.'; for (var i = 0; i < 40; i++) { var t = s.slice(0, i) + 'X' + s.slice(i); out.push(t.indexOf('X') === i && t.lastIndexOf('X') === i && t.indexOf('X.') === (i < 40 ? i : -1) && t.indexOf('\x00') === -1 && t.indexOf('\x80') === -1); } out.every(Boolean)
//// search: repetitive text and patterns
var a = new Array(2001).join('a'), p = new Array(1001).join('a'), ab = new Array(801).join('ab'); [a.indexOf(p + 'b'), (a + 'b').indexOf(p + 'b'), a.indexOf('b' + p), ('b' + a).lastIndexOf('b' + p), a.lastIndexOf('b' + p), ab.indexOf('ba' + ab.slice(0, 700) + 'aa'), (ab + 'aa').indexOf('bab' + 'abababaa'), (ab + 'abb' + ab).indexOf('abb')]
//// split and replace over long text
var s = 'one,two,,three,'; [s.split(','), s.split(',', 2), s.split(''), s.split('two'), s.split('zzz'), s.replace(',', ';'), s.replaceAll(',', ';'), s.replaceAll('', '-'), s.replace('two', "[$&$`$'$$]")].map(function (x) { return JSON.stringify(x); }).join()
//// replace in a long wide text
var s = new Array(30).join('ab\u4e00'); [s.replace('b\u4e00', 'Z').length, s.replaceAll('\u4e00', '').length, s.replaceAll('\u4e00', '') === new Array(30).join('ab'), s.replaceAll('a', '\ud83d').charCodeAt(3)]
//// case: ASCII, unchanged, long and with neighbours of the letters
var s = '@AZ[`az{ 09'; [s.toUpperCase(), s.toLowerCase(), new Array(20).join('MiXed ').toLowerCase(), new Array(20).join('MiXed ').toUpperCase().length, 'same'.toLowerCase(), ''.toUpperCase()]
//// case: beyond ASCII
['stra\u00dfe'.toUpperCase(), '\u00ff'.toUpperCase().charCodeAt(0), '\u00b5'.toUpperCase().charCodeAt(0), '\u0130'.toLowerCase().length, '\u039f\u03a3 \u03a3'.toLowerCase(), '\ufb01x'.toUpperCase(), 'A\ud800b'.toUpperCase().charCodeAt(1), '\u00c9A'.toLowerCase(), '\ud801\udc00'.toLowerCase().charCodeAt(1)].join()
//// lengths on both sides of the short form
var out = []; for (var n = 20; n < 36; n++) { var a = new Array(n + 1).join('x'), b = a.slice(0, 5) + a.slice(5), c = 'x'.repeat(n), d = a.slice(0, n - 1) + '\u4e00'; out.push(a === b && b === c && a.length === n && d !== a && d.slice(0, n - 1) === a.slice(1) && ({})[a] === undefined && d.length === n && a < d); } out.every(Boolean)
//// a wide string that narrows when cut
var s = 'abc\u4e00def', t = s.slice(4), o = {def: 1, abc: 2}; [t === 'def', o[t], o[s.slice(0, 3)], t < 'deg', [t, 'dee', 'deg'].sort().join(), t.concat('') === 'def']
//// ropes with a wide leaf in every place
var x = 'a run of narrow text....', w = '\u4e00\u4e8c'; [w + x + x, x + w + x, x + x + w, x + (w + x), (x + x) + (x + w)].map(function (s) { return s.length + ':' + s.indexOf('\u4e8c') + ':' + s.lastIndexOf('.') + ':' + s.charCodeAt(30); }).join()
//// ropes built from both ends
var s = ''; for (var i = 0; i < 200; i++) s = i % 2 ? s + i + ',' : i + ',' + s; [s.length, s.slice(0, 20), s.slice(-20), s.split(',').length]
//// charCodeAt with odd positions
var s = 'h\u00e9\u4e00'; [s.charCodeAt(0), s.charCodeAt(-0), s.charCodeAt(1.9), s.charCodeAt(-0.5), s.charCodeAt(-1), s.charCodeAt(3), s.charCodeAt(NaN), s.charCodeAt(), s.charCodeAt('2'), s.charCodeAt(4294967296), s.charCodeAt(4294967295), s.charCodeAt({valueOf: function () { return 1; }}), String.prototype.charCodeAt.call(1234, 1)].join()
//// globals: missing, typeof, dead zone and created late
var r = []; try { missingName; } catch (e) { r.push(e.name + ': ' + e.message); } try { missingName.p; } catch (e) { r.push(e.name + ': ' + e.message); } r.push(typeof missingName); try { lateLet; } catch (e) { r.push(e.name); } let lateLet = 5; globalThis.missingName = 7; r.push(missingName, lateLet, delete globalThis.missingName, typeof missingName); r.join()
//// globals: a getter on the global object
var n = 0; Object.defineProperty(globalThis, 'counted', {get: function () { return ++n; }, configurable: true}); [counted, counted, typeof counted, counted + counted, n]
