//// ctor and typeof
[typeof String(1), typeof new String(1), String(), String(null), String(undefined), String(true), String(1.5), String([1,2]), new String('ab').length].join()
//// ctor with symbol
var s = Symbol('d'); var r = []; r.push(String(s)); try { new String(s) } catch (e) { r.push(e.name) } r.join()
//// wrapper behavior
var w = new String('abc'); [w[0], w[2], w[3], w.length, Object.keys(w).join(), typeof w.valueOf(), w + 'd', w == 'abc', w === 'abc'].join()
//// string prototype
[String.prototype.length, typeof String.prototype.valueOf(), Object.prototype.toString.call(String.prototype), String.prototype.constructor === String].join()
//// charAt charCodeAt at
var s = 'hello'; [s.charAt(1), s.charAt(9) === '', s.charAt(-1) === '', s.charAt(), s.charCodeAt(1), s.charCodeAt(9), s.at(-1), s.at(0), s.at(9), s.at(-9)].join('|')
//// codePointAt surrogates
var s = 'a😀b'; [s.length, s.codePointAt(1), s.codePointAt(2), s.codePointAt(3), s.codePointAt(9)].join()
//// fromCharCode fromCodePoint
[String.fromCharCode(72, 105), String.fromCharCode(65.9, -1 + 65537, 0x10041), String.fromCodePoint(128512).length, String.fromCodePoint(65, 0x1F600).length, String.fromCharCode().length].join('|')
//// fromCodePoint errors
var r = []; [-1, 1.5, 0x110000, NaN, Infinity].forEach(function (n) { try { String.fromCodePoint(n) } catch (e) { r.push(e.name) } }); r.join()
//// raw
var o = {raw: ['a', 'b', 'c']}; [String.raw(o, 1, 2), String.raw(o), String.raw({raw: []}), String.raw({raw: {length: 2, 0: 'x', 1: 'y'}}, 'S')].join('|')
//// concat
['a'.concat('b', 1, null, undefined, true), ''.concat(), 'x'.concat([1, 2])].join('|')
//// indexOf lastIndexOf
var s = 'abcabcabc'; [s.indexOf('c'), s.indexOf('c', 3), s.indexOf(''), s.indexOf('', 99), s.indexOf('z'), s.lastIndexOf('c'), s.lastIndexOf('c', 7), s.lastIndexOf('abc', 0), s.lastIndexOf(''), s.lastIndexOf('a', -5), s.lastIndexOf('a', NaN)].join()
//// includes startsWith endsWith
var s = 'Hello World'; [s.includes('World'), s.includes('world'), s.includes('', 99), s.startsWith('Hello'), s.startsWith('World', 6), s.startsWith(''), s.endsWith('World'), s.endsWith('Hello', 5), s.endsWith('Hello', 4), s.endsWith('')].join()
//// regexp argument rejected
var re = {}; re[Symbol.match] = true; var r = []; ['includes', 'startsWith', 'endsWith'].forEach(function (m) { try { 'abc'[m](re) } catch (e) { r.push(e.name) } }); r.join()
//// regexp symbol false allowed
var re = {toString: function () { return 'b' }}; re[Symbol.match] = false; ['abc'.includes(re), 'abc'.startsWith(re), 'abc'.indexOf(re)].join()
//// slice substring substr
var s = 'abcdefgh'; [s.slice(2), s.slice(2, 4), s.slice(-3), s.slice(-3, -1), s.slice(5, 2), s.slice(), s.slice(NaN, 3), s.substring(2, 4), s.substring(4, 2), s.substring(-3, 2), s.substring(5), s.substr(2, 3), s.substr(-3, 2), s.substr(2), s.substr(-100, 2), s.substr(2, -1) === '', s.substr(1, Infinity)].join('|')
//// padStart padEnd
['5'.padStart(3, '0'), '5'.padEnd(3, '0'), 'abc'.padStart(2), 'abc'.padStart(8, '12'), 'abc'.padEnd(8, '12'), 'a'.padStart(5), 'a'.padEnd(5, ''), 'a'.padStart(4, undefined) + '|'].join('|')
//// repeat
['ab'.repeat(3), 'ab'.repeat(0) === '', ''.repeat(5) === '', 'x'.repeat(1), 'ab'.repeat(2.9)].join('|')
//// repeat errors
var r = []; [-1, Infinity].forEach(function (n) { try { 'a'.repeat(n) } catch (e) { r.push(e.name) } }); r.join()
//// case
['Hello'.toUpperCase(), 'HeLLo'.toLowerCase(), 'straße'.toUpperCase(), 'ΑΣ'.toLowerCase(), 'ΑΣ Β'.toLowerCase(), 'İ'.toLowerCase().length, 'ǆ'.toUpperCase(), 'abc'.toLocaleUpperCase(), 'ÀÉ'.toLowerCase()].join('|')
//// case lone surrogate
var s = 'a\uD800B'; var l = s.toLowerCase(); [l.length, l.charCodeAt(1), l.charAt(2), 'x\uDC00y'.toUpperCase().charCodeAt(1)].join()
//// trim
['  a b  '.trim() + '|', '  a  '.trimStart() + '|', '  a  '.trimEnd() + '|', '\t\n\v\f\r         　﻿x﻿'.trim(), '᠎x'.trim().length, String.prototype.trimLeft === String.prototype.trimStart, String.prototype.trimRight === String.prototype.trimEnd, String.prototype.trimLeft.name].join('|')
//// split string
['a,b,c'.split(',').join('|'), 'a,b,c'.split(',', 2).join('|'), 'abc'.split('').join('|'), 'abc'.split().length, ''.split('').length, ''.split('x').length, 'abc'.split('abc').length, 'a,,b'.split(',').length, 'abc'.split('', 2).length, 'abc'.split(',', 0).length, 'abc'.split(undefined, 0).length, ',a,'.split(',').length].join('/')
//// split limit conversion
['a,b,c'.split(',', -1).length, 'a,b,c'.split(',', 4294967297).length, 'a,b,c'.split(',', 2.9).length, 'a,b,c'.split(',', '2').length].join()
//// split with custom splitter
var sp = {}; sp[Symbol.split] = function (s, lim) { return 'custom:' + s + ':' + lim }; ['abc'.split(sp, 3), 'abc'.split(sp)].join('|')
//// replace string
['abcabc'.replace('b', 'X'), 'abcabc'.replace('z', 'X'), 'abc'.replace('', '_'), 'abc'.replace('b', '[$&]'), 'abc'.replace('b', '[$`]'), 'abc'.replace('b', "[$']"), 'abc'.replace('b', '$$'), 'abc'.replace('b', '$1'), 'abc'.replace('b', '$<x>'), 'abc'.replace('b', '$'), 'abc'.replace('b', '$0')].join('|')
//// replace function
var args; var r = 'xaby'.replace('ab', function (m, p, s) { args = [m, p, s]; return '<' + m + '>' }); [r, args.join(','), args.length].join('|')
//// replace non-string replacer
['abc'.replace('b', 1), 'abc'.replace('b'), 'abc'.replace('b', null), 'a-b'.replace('-', undefined)].join('|')
//// replaceAll
['aaa'.replaceAll('a', 'b'), 'abab'.replaceAll('ab', '[$&]'), 'abc'.replaceAll('', '-'), 'abc'.replaceAll('z', 'y'), 'a.b.c'.replaceAll('.', function (m, p) { return '(' + p + ')' }), 'aaa'.replaceAll('aa', 'b'), 'x'.replaceAll('x', '$`|$\'')].join('|')
//// replace with custom replacer symbol
var o = {}; o[Symbol.replace] = function (s, r) { return 'rep(' + s + ',' + r + ')' }; ['abc'.replace(o, 'Z'), 'abc'.replaceAll(o, 'Z')].join('|')
//// replaceAll rejects non global regexp-like
var re = {flags: 'i'}; re[Symbol.match] = true; re[Symbol.replace] = function () { return 'no' }; var r; try { 'abc'.replaceAll(re, 'x') } catch (e) { r = e.name } r
//// replaceAll accepts global regexp-like
var re = {flags: 'gi'}; re[Symbol.match] = true; re[Symbol.replace] = function (s, r) { return 'ok' + s + r }; 'abc'.replaceAll(re, 'x')
//// replaceAll flags undefined
var re = {}; re[Symbol.match] = true; var r; try { 'abc'.replaceAll(re, 'x') } catch (e) { r = e.name } r
//// match custom
var o = {}; o[Symbol.match] = function (s) { return 'm:' + s }; o[Symbol.search] = function (s) { return 's:' + s }; ['abc'.match(o), 'abc'.search(o)].join('|')
//// matchAll custom and flag check
var o = {flags: 'g'}; o[Symbol.matchAll] = function (s) { return 'ma:' + s }; var bad = {flags: ''}; bad[Symbol.match] = true; var r = ['abc'.matchAll(o)]; try { 'abc'.matchAll(bad) } catch (e) { r.push(e.name) } r.join('|')
//// localeCompare ascii
['a'.localeCompare('a'), 'a'.localeCompare('b'), 'b'.localeCompare('a'), 'abc'.localeCompare('abd'), ''.localeCompare('a')].join()
//// normalize ascii
['abc'.normalize(), 'abc'.normalize('NFD'), 'abc'.normalize(undefined)].join('|')
//// normalize bad form
var r; try { 'a'.normalize('x') } catch (e) { r = e.name } r
//// isWellFormed toWellFormed
['abc'.isWellFormed(), 'a\uD800'.isWellFormed(), '😀'.isWellFormed(), 'a\uD800b'.toWellFormed().charCodeAt(1), 'abc'.toWellFormed(), '\uDC00\uD800'.toWellFormed().length].join()
//// toString valueOf this checks
var r = []; try { String.prototype.toString.call(1) } catch (e) { r.push(e.name) } try { String.prototype.valueOf.call({}) } catch (e) { r.push(e.name) } r.push(String.prototype.toString.call(new String('w'))); r.join()
//// null this
var r = []; ['charAt', 'indexOf', 'slice', 'trim', 'split', 'replace', 'padStart', 'concat', 'at'].forEach(function (m) { try { String.prototype[m].call(null) } catch (e) { r.push(e.name) } try { String.prototype[m].call(undefined) } catch (e) { r.push(e.name) } }); r.length + r[0]
//// generic this
['charAt', 'slice', 'toUpperCase', 'trim'].map(function (m) { return String.prototype[m].call({toString: function () { return ' ab ' }}, 1) }).join('|')
//// number this
String.prototype.padStart.call(5, 3, '0') + String.prototype.slice.call(12345, 1, 3)
//// html
['a'.anchor('n"x'), 'a'.big(), 'a'.bold(), 'a'.fontcolor('red'), 'a'.link('u'), 'a'.sup(), 'a'.fixed(), 'a'.strike(), 'a'.sub(), 'a'.small(), 'a'.italics(), 'a'.blink(), 'a'.fontsize(3)].join('')
//// method properties
var d = Object.getOwnPropertyDescriptor(String.prototype, 'slice'); [d.writable, d.enumerable, d.configurable, String.prototype.slice.length, String.prototype.slice.name, String.prototype.replaceAll.length, String.fromCharCode.length, String.length, String.name].join()
//// string comparison and keys
var s = 'abc'; var r = []; for (var k in s) r.push(k); [r.join(), Object.getOwnPropertyNames(new String('ab')).join(), 'a' < 'b', 'a' + 1 + 2, 1 + 2 + 'a'].join('|')
//// long strings
var s = 'abcdefghij'.repeat(1000); [s.length, s.indexOf('j', 5000), s.lastIndexOf('a'), s.slice(9995).length, s.split('j').length, s.replaceAll('a', '').length, s.toUpperCase().charAt(9999), s.padEnd(10005, 'xy').slice(-6)].join()
//// gc under replace callback
var junk = []; var r = 'a-b-c-d-e-f'.replaceAll('-', function (m, p) { var i = 0; while (i < 400) { junk.push({a: [i, p]}); if (i % 9 == 0) junk = []; i = i + 1; } return '<' + p + '>' }); r
//// callback modifies
var s = 'abc'; var order = []; var r = s.replace('b', function () { order.push('cb'); return 'X' }); order.push(r); order.join()
//// conversion order
var log = []; var o = {toString: function () { log.push('this'); return 'abc' }}; var p = {toString: function () { log.push('pat'); return 'b' }}; var q = {toString: function () { log.push('rep'); return 'Z' }}; String.prototype.replace.call(o, p, q); log.join()
//// split conversion order
var log = []; var o = {toString: function () { log.push('this'); return 'abc' }}; var sep = {toString: function () { log.push('sep'); return 'b' }}; var lim = {valueOf: function () { log.push('lim'); return 5 }}; String.prototype.split.call(o, sep, lim); log.join()
//// indexOf arg conversion
var log = []; var pos = {valueOf: function () { log.push('pos'); return 1 }}; var pat = {toString: function () { log.push('pat'); return 'b' }}; 'abc'.indexOf(pat, pos) + ':' + log.join()
//// symbol args throw
var s = Symbol(); var r = []; ['indexOf', 'concat', 'padStart', 'includes', 'slice'].forEach(function (m) { try { 'a'[m](s) } catch (e) { r.push(e.name) } }); r.join()
