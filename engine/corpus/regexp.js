//// literal and constructor
[/a+b/.source, new RegExp('a+b').source, RegExp('x', 'gi').flags, /a/g.global, /a/.global].join()
//// flags order and getters
var r = new RegExp('a', 'ygmisud'); [r.flags, r.hasIndices, r.global, r.ignoreCase, r.multiline, r.dotAll, r.unicode, r.sticky].join()
//// invalid flags
var out = []; ['gg', 'x', 'uv', 'i i'].forEach(function (f) { try { new RegExp('a', f); out.push('ok') } catch (e) { out.push(e.name) } }); out.join()
//// invalid patterns
var out = []; ['(', ')', '[', 'a**', '\\', '(?<n>a)(?<n>b)', 'a{2,1}', '(?<=a)*', '\\k<x>(?<y>a)'].forEach(function (p) { try { new RegExp(p, 'u'); out.push('ok') } catch (e) { out.push(e.name) } }); out.join()
//// annex b leniency
var out = []; ['{', 'a{', ']', '\\8', '\\1', '(?=a)*', '\\c', 'a{,5}', '[\\d-x]'].forEach(function (p) { try { new RegExp(p); out.push('ok') } catch (e) { out.push(e.name) } }); out.join()
//// exec result shape
var m = /(a)(b)?/.exec('xab'); [m.length, m.index, m.input, m[0], m[1], m[2], Object.keys(m).join()].join()
//// exec result with unmatched group and names
var m = /(?<x>a)|(?<y>b)/.exec('b'); [m[0], m[1], m[2], JSON.stringify(m.groups), Object.getPrototypeOf(m.groups)].join()
//// property order of an exec result
Object.getOwnPropertyNames(/(?<n>a)/d.exec('a')).join()
//// indices
var m = /a(?<n>b)?(c)/d.exec('xacz'); [JSON.stringify(m.indices), JSON.stringify(m.indices.groups), m.indices.length].join(';')
//// no match returns null
[/a/.exec('b'), /a/.test('b'), 'b'.match(/a/), 'b'.search(/a/)].join()
//// lastIndex with g
var r = /a/g; var s = 'aaa'; var out = []; while (r.test(s)) out.push(r.lastIndex); out.push(r.lastIndex); out.join()
//// lastIndex with y
var r = /a/y; r.lastIndex = 1; [r.test('ba'), r.lastIndex, r.test('ba'), r.lastIndex].join()
//// lastIndex without g or y is ignored
var r = /a/; r.lastIndex = 5; [r.test('a'), r.lastIndex].join()
//// lastIndex beyond the end resets
var r = /a/g; r.lastIndex = 10; [r.test('aaa'), r.lastIndex].join()
//// lastIndex is coerced
var r = /a/g; r.lastIndex = { valueOf: function () { return 1 } }; [r.exec('aa').index, r.lastIndex].join()
//// lastIndex is writable only
var r = /a/; var d = Object.getOwnPropertyDescriptor(r, 'lastIndex'); [d.writable, d.enumerable, d.configurable].join()
//// greedy and lazy
['aaa'.match(/a+/)[0], 'aaa'.match(/a+?/)[0], 'aaa'.match(/a{2}/)[0], 'aaa'.match(/a{1,2}?/)[0], 'aaaa'.match(/a{2,}/)[0]].join()
//// alternation order
['abcd'.match(/ab|abc/)[0], 'abcd'.match(/abc|ab/)[0], 'abcd'.match(/(?:a|ab)(?:c|bcd)/)[0]].join()
//// backreferences
['abab'.match(/(ab)\1/)[0], 'aa'.match(/(a)\1/)[0], 'ab'.match(/(a)\2/) === null, /\1(a)/.exec('a')[0], /(?<x>a)\k<x>/.exec('aa')[0]].join()
//// backreference to a group that did not take part
[/(a)|b\1/.exec('b')[0], /(?:(a)|b)\1/.exec('b')[0]].join()
//// empty iteration capture clearing
JSON.stringify([/(z)((a+)?(b+)?(c))*/.exec('zaacbbbcac'), /(a*)*/.exec('b'), /(a*)+/.exec('b')])
//// lookahead
['ab'.match(/a(?=b)/)[0], 'ac'.match(/a(?=b)/), 'ac'.match(/a(?!b)/)[0], /(?=(a))a/.exec('a')[1], /(?!(a))b/.exec('b')[1]].join()
//// lookbehind
['ab'.match(/(?<=a)b/)[0], 'cb'.match(/(?<=a)b/), 'cb'.match(/(?<!a)b/)[0], /(?<=(\d+)(\d+))$/.exec('1053').slice(1).join('|'), /(?<=\1(a))b/.exec('aab').join('|')].join()
//// anchors
['a\nb'.match(/^b/), 'a\nb'.match(/^b/m)[0], 'a\nb'.match(/a$/), 'a\nb'.match(/a$/m)[0], /^$/.test(''), /\bfoo\b/.test('a foo b'), /\Bo/.test('foo')].join()
//// dot and dotAll
['a\nb'.match(/a.b/), 'a\nb'.match(/a.b/s)[0].length, /./.test(' '), /./.test('\r'), /./su.test(' ')].join()
//// classes
['a-b'.match(/[a\-b]+/)[0], '5'.match(/[\d]/)[0], 'x'.match(/[^\d]/)[0], 'ab'.match(/[^]/)[0], 'a'.match(/[]/), '-'.match(/[a-]/)[0], ']'.match(/[\]]/)[0]].join()
//// predefined classes
[' '.match(/\s/) !== null, '﻿'.match(/\s/) !== null, '_'.match(/\w/) !== null, 'K'.match(/\w/i) !== null, 'K'.match(/\w/iu) !== null, 'a'.match(/\W/)].join()
//// case insensitive
['ABC'.match(/abc/i)[0], 'abc'.match(/ABC/i)[0], 'ſ'.match(/s/i), 'ſ'.match(/s/iu)[0], 'K'.match(/k/i), 'K'.match(/k/iu)[0], 'ß'.match(/SS/i)].join()
//// case insensitive classes and ranges
['B'.match(/[a-c]/i)[0], 'b'.match(/[A-C]/i)[0], 'Z'.match(/[^a-y]/i)[0], 'z'.match(/[^a-y]/i)[0], 'a'.match(/[^A]/i)].join()
//// case insensitive backreference
['aA'.match(/(a)\1/i)[0], 'Aa'.match(/(a)\1/i)[0]].join()
//// unicode mode counts code points
['😀'.match(/./u)[0].length, '😀'.match(/./)[0].length, '😀'.match(/^.$/u) !== null, '😀'.match(/^..$/) !== null, /\u{1F600}/u.test('😀'), /\ud83d/u.test('😀'), /\ud83d/.test('😀')].join()
//// unicode mode lone surrogates and escapes
[/\ud83d/u.test('\ud83d'), /[😀]/u.test('😀'), /[\ud83d]/u.test('😀'), /\u{61}/u.test('a'), /\u{61}/.test('u'.repeat(61))].join()
//// unicode property escapes that are supported
[/\p{ASCII}/u.test('a'), /\p{Lu}/u.test('a') , /\P{ASCII}/u.test('é'), /\p{Alphabetic}/u.test('é'), /\p{White_Space}/u.test(' '), /\p{Any}/u.test('x')].join()
//// sticky matching in a string loop
var r = /(\d+)|(\s+)|([a-z]+)/y; var s = '12 ab'; var out = []; var m; while ((m = r.exec(s)) !== null) out.push(m[0]); out.join('|')
//// global match
['a1b22c333'.match(/\d+/g).join(), 'abc'.match(/x/g), 'abc'.match(/(?:)/g).length].join()
//// global match resets lastIndex
var r = /a/g; r.lastIndex = 2; ['aaa'.match(r).length, r.lastIndex].join()
//// empty matches advance
['abc'.replace(/(?:)/g, '-'), 'abc'.split(/(?:)/).join(), '😀'.replace(/(?:)/gu, '-').length, '😀'.replace(/(?:)/g, '-').length].join()
//// search ignores lastIndex and global
var r = /b/g; r.lastIndex = 5; ['abc'.search(r), r.lastIndex].join()
//// match all
var out = []; for (var m of 'a1b2'.matchAll(/[a-z](\d)/g)) out.push(m[0] + m[1] + m.index); out.join()
//// match all requires g
try { 'a'.matchAll(/a/); 'no' } catch (e) { e.name }
//// match all leaves the original lastIndex
var r = /a/g; r.lastIndex = 1; var it = 'aaa'.matchAll(r); [r.lastIndex, [...it].length, r.lastIndex].join()
//// match all iterator
var it = 'a'.matchAll(/a/g); [Object.prototype.toString.call(it), typeof it.next, it[Symbol.iterator]() === it, it.next().done, it.next().done].join()
//// replace with strings and patterns
['aXbX'.replace('X', '-'), 'aXbX'.replace(/X/, '-'), 'aXbX'.replace(/X/g, '-'), 'aXbX'.replaceAll('X', '-'), 'aXbX'.replaceAll(/X/g, '-')].join()
//// replaceAll needs g
try { 'a'.replaceAll(/a/, 'b'); 'no' } catch (e) { e.name }
//// replacement patterns
['abc'.replace(/(b)/, '[$1]'), 'abc'.replace(/(b)/, '[$&]'), 'abc'.replace(/(b)/, '[$`]'), 'abc'.replace(/(b)/, "[$']"), 'abc'.replace(/b/, '$$'), 'abc'.replace(/(b)/, '$2'), 'abc'.replace(/(b)/, '$01'), 'abc'.replace(/(b)/, '$10')].join()
//// named replacement patterns
['abc'.replace(/(?<x>b)/, '[$<x>]'), 'abc'.replace(/(?<x>b)/, '[$<y>]'), 'abc'.replace(/(b)/, '[$<x>]'), 'abc'.replace(/(?<x>b)/, '$<x')].join()
//// function replacer arguments
var args; 'xabcz'.replace(/(b)(?<n>c)/, function () { args = [].slice.call(arguments); return '' }); JSON.stringify(args)
//// function replacer arguments without groups
var args; 'xabz'.replace(/b/, function () { args = [].slice.call(arguments); return '' }); JSON.stringify(args)
//// function replacer result is converted
'abc'.replace(/b/, function () { return { toString: function () { return 'Q' } } })
//// replace with a getter that changes the match
var calls = []; var r = /a/g; r.exec = function (s) { calls.push('exec'); return RegExp.prototype.exec.call(this, s) }; 'aa'.replace(r, 'b'); calls.length
//// split
['a1b2c'.split(/\d/).join('|'), 'a1b2c'.split(/(\d)/).join('|'), 'abc'.split(/(?:)/).join('|'), ''.split(/a/).length, ''.split(/(?:)/).length, 'abc'.split(/b/, 1).join('|')].join()
//// split with captures that do not take part
JSON.stringify('ab'.split(/(x)?b/))
//// split with sticky and unicode
['a,b'.split(/,/y).join('|'), '😀'.split(/(?:)/u).length, '😀'.split(/(?:)/).length].join()
//// split limit
['a,b,c'.split(/,/, 0).length, 'a,b,c'.split(/,/, 2).join('|'), 'a,b,c'.split(/,/, -1).length, 'a,b,c'.split(/,/, 2 ** 32 + 1).length].join()
//// test and exec on non-regexp this
var out = []; try { RegExp.prototype.exec.call({}, 'a') } catch (e) { out.push(e.name) } try { RegExp.prototype.test.call({exec: function () { return null }}, 'a'); out.push('ok') } catch (e) { out.push(e.name) } out.join()
//// exec result that is not an object
var r = /a/; r.exec = function () { return 1 }; try { r.test('a'); 'no' } catch (e) { e.name }
//// custom exec is used by test and match
var r = /a/; r.exec = function () { return { 0: 'z', index: 0, length: 1 } }; [r.test('q'), 'q'.match(r)[0]].join()
//// toString and source
[String(/a\/b/), /[/]/.source, new RegExp('/').source, new RegExp('\n').source, new RegExp('').source, RegExp.prototype.toString.call({source: 'S', flags: 'F'})].join()
//// source and flags on the prototype
[RegExp.prototype.source, RegExp.prototype.flags, RegExp.prototype.global, String(RegExp.prototype), Object.prototype.toString.call(RegExp.prototype)].join()
//// flags getter reads the flag getters
var o = { hasIndices: 1, global: 1, ignoreCase: 0, multiline: 1, dotAll: 0, unicode: 1, unicodeSets: 0, sticky: 1 }; Object.getOwnPropertyDescriptor(RegExp.prototype, 'flags').get.call(o)
//// constructor copies a regexp
var a = /x/gi; var b = new RegExp(a); var c = new RegExp(a, 'm'); [a === RegExp(a), b === a, b.source, b.flags, c.flags].join()
//// constructor with a regexp-like object
var o = { source: 'q', flags: 'g', constructor: RegExp }; o[Symbol.match] = true; var r = RegExp(o); [r === o, r.source, r.flags].join()
//// constructor called as a function with the same constructor
var a = /x/; [RegExp(a) === a, new RegExp(a) === a].join()
//// compile
var r = /a/g; r.lastIndex = 3; var s = r.compile('b', 'i'); [s === r, r.source, r.flags, r.lastIndex].join()
//// species
var r = /a/; r.constructor = {}; r.constructor[Symbol.species] = function (p, f) { this.source = 'species:' + f }; var out = 'x,y'.split(r); out.length
//// symbol methods exist
[typeof RegExp.prototype[Symbol.match], typeof RegExp.prototype[Symbol.matchAll], typeof RegExp.prototype[Symbol.replace], typeof RegExp.prototype[Symbol.search], typeof RegExp.prototype[Symbol.split]].join()
//// function lengths and names
[RegExp.length, RegExp.name, RegExp.prototype.exec.length, RegExp.prototype[Symbol.replace].length, RegExp.prototype[Symbol.replace].name, RegExp.prototype[Symbol.split].length].join()
//// isRegExp through Symbol.match
var o = { source: 'a', flags: '' }; o[Symbol.match] = true; try { 'a'.startsWith(o); 'no' } catch (e) { e.name }
//// startsWith with a regexp
try { 'a'.startsWith(/a/); 'no' } catch (e) { e.name }
//// string match with a non regexp argument
['abc'.match('b').index, 'a.c'.match('.').index, 'abc'.match().index, 'abc'.match(undefined)[0] === '', 'abc'.search('c'), 'abc'.search()].join()
//// string match with a symbol method
var o = {}; o[Symbol.match] = function (s) { return 'M' + s }; 'abc'.match(o)
//// catastrophic backtracking stops at the budget [expect: limit]
/(a+)+$/.test('aaaaaaaaaaaaaaaaaaaaaaaaaaaa!') ? 'matched' : 'no'
//// large inputs
var s = 'ab'.repeat(5000); [s.match(/(?:ab)+/)[0].length, s.replace(/a/g, '').length, s.split(/b/).length].join()
//// quantifier bounds
['aaaa'.match(/a{0}/)[0].length, 'aaaa'.match(/a{0,}/)[0].length, 'a'.match(/a{1,3}/)[0], /a{2147483648}/.test('a')].join()
//// nested quantifiers and groups
['abcabc'.match(/(?:abc){2}/)[0], 'aabb'.match(/(a+)(b+)/).slice(1).join('|'), 'abc'.match(/((a)(b))(c)/).join('|')].join()
//// named groups with unicode names
var m = /(?<𝒜>a)(?<\u{1d4d1}>b)/u.exec('ab'); Object.keys(m.groups).length
//// match result array is a plain array
var m = /a/.exec('a'); [Array.isArray(m), Object.getPrototypeOf(m) === Array.prototype, m.length].join()
//// instanceof and constructor
[/a/ instanceof RegExp, /a/.constructor === RegExp, Object.getPrototypeOf(/a/) === RegExp.prototype, typeof /a/].join()
//// regexp literal in a loop makes fresh objects
var out = []; for (var i = 0; i < 2; i++) out.push(/a/g); [out[0] === out[1], out[0].lastIndex].join()
//// regexp after a token that makes it division
var a = 4, g = 2; [a / 2 / g, 'x'.replace(/x/, 'y')].join()
//// escapes in patterns
[/\t\n\v\f\r/.test('\t\n\v\f\r'), /\x41B\cJ/.test('AB\n'), /[\b]/.test('\b'), /\0/.test('\0'), /\//.test('/'), /\-/.test('-')].join()
//// control letter escapes
[/\cA/.test('\x01'), /[\cA]/.test('\x01'), /\c1/.test('\\c1'), /[\c1]/.test('\x11')].join()
//// octal escapes
[/\101/.test('A'), /[\101]/.test('A'), /\18/.test('\x018'), /(a)\1/.test('aa')].join()
//// case folding of non-ascii
['É'.match(/é/i) !== null, 'ǅ'.match(/ǆ/i) !== null, 'ǅ'.match(/ǆ/iu) !== null, 'Σ'.match(/ς/i) !== null, 'Σ'.match(/ς/iu) !== null, 'ς'.match(/σ/iu) !== null, 'İ'.match(/i/i), 'ı'.match(/I/i), 'ı'.match(/I/iu)].join()
//// case folding ranges
['é'.match(/[À-Þ]/i) !== null, 'ÿ'.match(/Ÿ/i) !== null, 'ÿ'.match(/Ÿ/iu) !== null, 'ſ'.match(/[a-z]/i), 'ſ'.match(/[a-z]/iu) !== null, 'K'.match(/[K]/i), 'K'.match(/[K]/iu) !== null].join()
//// many groups and dollar replacements
var re = /(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)/; ['abcdefghijk'.replace(re, '$11'), 'abcdefghijk'.replace(re, '$12'), 'abcdefghijk'.replace(re, '$011'), 'abcdefghijk'.replace(re, '$1$2'), 'abcdefghijk'.replace(re, '$0')].join()
//// lookbehind captures backward
[/(?<=(\d+)(\d+))$/.exec('1053').join('|'), /(?<=\1(a))b/.exec('aab').join('|'), /(?<!(a))b/.exec('cb').join('|'), /(?<=([abc])+)d/.exec('abcd').join('|')].join(';')
//// lookahead with backtracking into it is not allowed
['aaab'.match(/(?=(a+))a*b\1/).join('|'), 'baaabac'.match(/(?=(a+))a*b\1/).join('|'), 'baaabac'.match(/(.*?)a(?!(a+)b\2c)\2(.*)/).join('|')].join(';')
//// backtracking into groups
['aaa'.match(/^(a+)\1*,\1+$/), 'aaa,aaaaaa'.match(/^(a+)\1*,\1+$/).join('|'), 'abcabc'.match(/(abc)\1/)[0], /(a|ab)(c|bcd)(d*)/.exec('abcd').join('|')].join(';')
//// quantified groups reset captures
[/(?:(a)|b)*/.exec('ab').join('|'), /(?:(a)|(b))+/.exec('ab').join('|'), /(a)|(b)/.exec('b').join('|'), /((a)|(b))+/.exec('ab').join('|')].join(';')
//// lastIndex at the end and empty matches
var r = /(?:)/g; var out = []; var m; while ((m = r.exec('ab')) && out.length < 6) { out.push(m.index); if (m[0] === '') r.lastIndex++ } out.join()
//// global exec loop with captures
var r = /(\w)(\d)/g; var s = 'a1 b2 c3'; var out = []; var m; while ((m = r.exec(s))) out.push(m[1] + m[2] + m.index + ':' + r.lastIndex); out.join()
//// sticky with global
var r = /a/gy; ['aab'.replace(r, 'x'), r.lastIndex, 'baa'.replace(/a/gy, 'x'), 'aab'.match(/a/gy).length].join()
//// regexp with lastIndex non writable
var r = /a/g; Object.defineProperty(r, 'lastIndex', {writable: false, value: 0}); var out = []; try { r.exec('a'); out.push('ok') } catch (e) { out.push(e.name) } try { r.exec('b'); out.push('ok') } catch (e) { out.push(e.name) } out.join()
//// regexp lastIndex frozen without g
var r = /a/; Object.freeze(r); [r.test('a'), r.test('b')].join()
//// toString of weird this
var out = []; try { RegExp.prototype.toString.call(1); out.push('ok') } catch (e) { out.push(e.name) } out.push(RegExp.prototype.toString.call({source: 'a', flags: 'g'})); out.join()
//// global getters on a non regexp
var out = []; ['global', 'source', 'flags'].forEach(function (k) { try { Object.getOwnPropertyDescriptor(RegExp.prototype, k).get.call({}); out.push('ok') } catch (e) { out.push(e.name) } }); out.join()
//// symbol methods on non objects
var out = []; try { RegExp.prototype[Symbol.match].call(1, 'a'); out.push('ok') } catch (e) { out.push(e.name) } try { RegExp.prototype[Symbol.replace].call(undefined, 'a', 'b'); out.push('ok') } catch (e) { out.push(e.name) } out.join()
//// custom exec returning a non-array object
var r = /a/g; var n = 0; r.exec = function () { return n++ < 2 ? { 0: 'x', index: 0, length: 1 } : null }; 'abc'.match(r).join()
//// replace with custom exec
var r = /a/; r.exec = function (s) { return { 0: 'zz', index: 1, length: 1 } }; 'abc'.replace(r, '[$&]')
//// split with a custom constructor
var r = /,/; var seen = []; r.constructor = function (p, f) { seen.push(f); return new RegExp(p, f) }; r.constructor[Symbol.species] = r.constructor; 'a,b'.split(r).join('|') + seen.join()
//// regexp in template and string concat
[`${/a/g}`, '' + /b/i, [/c/].join(), String(/d/y)].join()
//// regexp equality and keys
var a = /a/, b = /a/; [a === b, Object.keys(a).length, Object.getOwnPropertyNames(a).join(), JSON.stringify(a)].join()
//// regexp as a property key and in a Map
var m = new Map(); var r = /a/; m.set(r, 1); [m.get(r), m.get(/a/), ({[r]: 2})['/a/']].join()
//// huge repeat counts that fit
['a'.repeat(1000).match(/a{1000}/)[0].length, 'a'.repeat(1000).match(/a{999,}/)[0].length, 'a'.repeat(10).match(/a{0,100000}/)[0].length].join()
//// nested empty alternatives
['abc'.match(/(?:|a)*/)[0], 'abc'.match(/(?:a|)*/)[0], 'abc'.match(/(a|)+/)[0], 'aaa'.match(/(a?)*/)[0], 'aaa'.match(/(?:a?)*?b/)].join()
//// word boundary and unicode
['é'.match(/\b/) === null, 'aé'.match(/a\b/) !== null, 'a_b'.match(/\b/g).length, 'ſ'.match(/\b/iu) !== null, 'K'.match(/\w/iu) !== null].join()
//// dot with unicode surrogates
['\ud83d'.match(/./u)[0].length, '\ude00\ud83d'.match(/./gu).length, '😀\ud83d'.match(/./gu).length, '😀'.match(/./g).length].join()
//// named groups in replace and indices
['2020-12-16'.replace(/(?<y>\d+)-(?<m>\d+)-(?<d>\d+)/, '$<d>/$<m>/$<y>'), JSON.stringify(/(?<a>.)(?<b>.)?/.exec('x').groups), JSON.stringify(/(?<a>.)(?<b>.)?/d.exec('x').indices.groups)].join()
//// regexp methods called on a subclass
class R extends RegExp { exec(s) { return super.exec(s) } } var r = new R('a', 'g'); [r instanceof RegExp, r.test('a'), 'aaa'.replace(r, 'b'), r.flags, 'a-b'.split(new R('-')).join()].join()
//// subclass with constructor and species
class R extends RegExp { static get [Symbol.species]() { return RegExp } } [new R('a') instanceof R, 'a,b'.split(new R(',')).length, new R('a').constructor === R].join()
//// string iterator regexp
var it = 'ab'.matchAll(/./g); var a = it.next(); var b = it.next(); var c = it.next(); [a.value[0], b.value[0], c.done, c.value].join()
//// matchAll with sticky regexp
[...'aab'.matchAll(/a/gy)].length + ',' + [...'baa'.matchAll(/a/gy)].length
//// search with sticky
['abc'.search(/b/y), 'bbc'.search(/b/y), 'abc'.search(/c/y)].join()
//// replace of unmatched named group
['ab'.replace(/(?<x>z)?b/, '[$<x>]'), 'ab'.replace(/(z)?b/, '[$1]'), 'ab'.replace(/(z)?b/, function (m, g) { return typeof g })].join()
//// toString and valueOf are called in order
var log = []; var r = /a/; r.constructor = undefined; 'a'.replace(r, { toString: function () { log.push('s'); return 'x' } }); log.join()
//// pattern coerced with toString
var log = []; var r = new RegExp({ toString: function () { log.push('p'); return 'a' } }, { toString: function () { log.push('f'); return 'g' } }); log.join() + r.source + r.flags
//// undefined pattern
[new RegExp().source, new RegExp(undefined).source, new RegExp(null).source, new RegExp(undefined, undefined).flags, RegExp('a', undefined).flags].join()
//// dotless i and the iota-subscript letters
['\u0131'.match(/I/iu), '\u0131'.match(/i/iu), 'I'.match(/\u0131/iu), '\u0131'.match(/\u0131/iu)[0].length, '\u1f88'.match(/\u1f80/iu) !== null, '\u0390'.match(/\u1fd3/iu) !== null, '\u1f88'.match(/\u1f80/i)].join()
//// gc in lastIndex valueOf during exec
var junk; function churn() { for (var i = 0; i < 3000; i++) junk = { a: i, b: [i, i + 1], c: 'x' + i }; } var r = /a(b)?/g; r.lastIndex = { valueOf: function () { churn(); return 1 } }; var m = r.exec('xabab'); [m[0], m[1], m.index, m.input, r.lastIndex].join()
//// gc in argument toString
var junk; function churn() { for (var i = 0; i < 3000; i++) junk = { a: i, b: [i], c: 'y' + i }; } var s = { toString: function () { churn(); return 'foo' + 'bar' + 1 } }; [/o+/.exec(s)[0], /(b)(a)/.exec(s).join('|'), /r1/.test(s)].join()
//// gc in replace function
var junk; function churn() { for (var i = 0; i < 2000; i++) junk = { a: i, b: [i], c: 'z' + i }; } var out = 'a1b22c333'.replace(/(\d+)/g, function (m, g, off, str) { churn(); return '<' + m + g + off + str.length + '>' }); out
//// gc in replace function with named groups and long input
var junk; function churn() { for (var i = 0; i < 1500; i++) junk = [i, { k: i }]; } var s = ''; for (var i = 0; i < 200; i++) s += 'k' + i + ';'; var n = 0; var out = s.replace(/(?<k>k\d+);/g, function () { churn(); n++; return arguments[arguments.length - 1].k.toUpperCase() + '.' }); [n, out.length, out.slice(0, 30)].join()
//// gc in split with species
var junk; function churn() { for (var i = 0; i < 3000; i++) junk = { a: i, s: 'q' + i }; } var r = /,/; r.constructor = function (p, f) { churn(); return new RegExp(p, f) }; r.constructor[Symbol.species] = r.constructor; 'a,b,c,d'.split(r).join('|')
//// gc in custom exec and match
var junk; function churn() { for (var i = 0; i < 3000; i++) junk = { a: i, s: 'w' + i }; } var calls = 0; var r = /a/g; r.exec = function (s) { churn(); calls++; if (calls > 3) return null; return { 0: 'm' + calls, index: calls, length: 1 } }; var m = 'aaaaa'.match(r); [m.join(), calls].join()
//// gc between matchAll steps
var junk; function churn() { for (var i = 0; i < 3000; i++) junk = { a: i, s: 'v' + i }; } var out = []; for (var m of 'a1b2c3d4'.matchAll(/([a-z])(\d)/g)) { churn(); out.push(m[0] + m[1] + m[2] + m.index) } out.join()
//// gc during a global match loop with a getter on flags
var junk; function churn() { for (var i = 0; i < 3000; i++) junk = { a: i, s: 'u' + i }; } var r = /\d/g; Object.defineProperty(r, 'flags', { get: function () { churn(); return 'g' } }); 'a1b2c3'.match(r).join()
//// gc in the flags getters during replace
var junk; function churn() { for (var i = 0; i < 3000; i++) junk = { a: i }; } var r = /b/g; Object.defineProperty(r, 'unicode', { get: function () { churn(); return false } }); 'abcbd'.replace(r, '[$&]')
//// gc while coercing the replacement
var junk; function churn() { for (var i = 0; i < 3000; i++) junk = { a: i }; } var rep = { toString: function () { churn(); return '<$1>' } }; 'a1b2'.replace(/([a-z])/g, rep)
//// gc in exec result getters during replace
var junk; function churn() { for (var i = 0; i < 3000; i++) junk = { a: i, s: 'p' + i }; } var r = /(a)/g; var calls = 0; r.exec = function (s) { if (calls++ > 1) return null; var res = ['A' + calls, 'g' + calls]; res.index = calls - 1; Object.defineProperty(res, 'groups', { get: function () { churn(); return undefined } }); return res }; 'aaa'.replace(r, '[$1|$&]')
//// gc with lastIndex coerced in sticky split loop
var junk; function churn() { for (var i = 0; i < 2000; i++) junk = { a: i }; } var r = /,/y; var out = 'a,b,c'.split(r); out.join('|')
//// many matches with a tight memory pattern
var s = 'ab'.repeat(3000); var out = s.replace(/a(b)/g, function (m, g) { return g + 'a' }); [out.length, out.slice(0, 8)].join()
//// gc inside a symbol-keyed replace on a custom object
var junk; function churn() { for (var i = 0; i < 3000; i++) junk = { a: i, s: 't' + i }; } var o = {}; o[Symbol.replace] = function (s, r) { churn(); return s + '|' + r }; 'abc'.replace(o, 'Z')
//// exec: compile while lastIndex is converted
var r = /(b)/g; r.lastIndex = {valueOf() { r.compile('(c)'); return 0 }}; String(r.exec('abc'))
//// exec: compile adds the g flag while lastIndex is converted
var r = /(b)/; r.lastIndex = {valueOf() { r.compile('(b)', 'g'); return 2 }}; String(r.exec('abc')) + r.lastIndex
