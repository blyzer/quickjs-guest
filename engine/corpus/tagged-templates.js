//// the strings and the substitutions
function t(s) { return s.join('|') + ':' + [].slice.call(arguments, 1).join(','); } var a = 1, b = 2; t`x${a}y${b}z`
//// no substitutions
function t(s) { return s.length + ':' + s[0] + ':' + s.raw[0]; } t`plain`
//// empty template
function t(s) { return s.length + ',' + JSON.stringify(s) + ',' + JSON.stringify(s.raw); } t``
//// adjacent substitutions
function t(s) { return JSON.stringify(s) + JSON.stringify([].slice.call(arguments, 1)); } t`${1}${2}${3}`
//// raw keeps the escapes as written
function t(s) { return s.raw[0] + '|' + s[0]; } t`a\nb\t\x41\u0042\u{43}`
//// cooked is undefined for an invalid escape
function t(s) { return [s[0], s.raw[0], s.length].join(); } t`\unicode and \xerxes`
//// invalid escapes in each position
function t(s) { return JSON.stringify([s[0], s[1], s[2]]) + JSON.stringify(s.raw); } t`\u${1}\x${2}\01`
//// octal escapes are invalid in templates
function t(s) { return s[0] === undefined ? 'undef' : s[0]; } [t`\1`, t`\7`, t`\08`, t`\0`].join()
//// line continuations and line terminators in raw
function t(s) { return JSON.stringify(s[0]) + JSON.stringify(s.raw[0]); } t`a\
b`
//// carriage returns normalize to a line feed
function t(s) { return JSON.stringify(s[0]) + JSON.stringify(s.raw[0]); } t`a
b`
//// the template object is frozen
function t(s) { return [Object.isFrozen(s), Object.isFrozen(s.raw), Array.isArray(s), Array.isArray(s.raw)].join(); } t`a${1}b`
//// raw is not enumerable, not writable, not configurable
function t(s) { var d = Object.getOwnPropertyDescriptor(s, 'raw'); return [d.enumerable, d.writable, d.configurable].join(); } t`a`
//// the array has no extra own properties
function t(s) { return Object.getOwnPropertyNames(s).join() + '/' + Object.getOwnPropertyNames(s.raw).join(); } t`a${1}b`
//// the same site gives the same object each time
function t(s) { return s; } function f() { return t`x`; } f() === f()
//// the same site in a loop
function t(s) { return s; } var last, same = true; for (var i = 0; i < 3; i++) { var x = t`x`; if (i > 0 && x !== last) same = false; last = x; } same
//// different sites give different objects
function t(s) { return s; } t`x` === t`x`
//// the same text on different lines is different sites
function t(s) { return s; } var a = t`x`; var b = t`x`; a === b
//// a site inside a closure is shared by every closure
function t(s) { return s; } function mk() { return function () { return t`x`; }; } mk()() === mk()()
//// a site inside a generator and an arrow
function t(s) { return s; } var f = () => t`x`; function* g() { yield t`y`; } [f() === f(), g().next().value === g().next().value].join()
//// a site in a function called with different substitutions keeps one object
function t(s) { return s; } function f(v) { return t`a${v}b`; } f(1) === f(2)
//// strings is not mutable
function t(s) { 'use strict'; try { s[0] = 'z'; return 'no'; } catch (e) { return e.name; } } t`a`
//// raw is not replaceable
function t(s) { 'use strict'; try { s.raw = 1; return 'no'; } catch (e) { return e.name; } } t`a`
//// member tag keeps this
var o = {n: 5, t(s) { return this.n + s[0]; }}; o.t`x`
//// index tag keeps this
var o = {n: 6, t(s) { return this.n + s[0]; }}; o['t']`y`
//// plain function tag has undefined this in strict mode
function t(s) { 'use strict'; return typeof this; } t`x`
//// a tag that is a call result
function mk() { return function (s) { return s[0] + '!'; }; } mk()`hi`
//// a tag that is a parenthesized expression
(function (s) { return s.raw[0]; })`a\n`
//// the tag is a template call too: chained
function t(s) { return function (u) { return s[0] + u[0]; }; } t`a``b`
//// nested template in a substitution
function t(s, v) { return s[0] + v + s[1]; } t`a${`in${1 + 1}ner`}b`
//// a tagged template in a substitution of a tagged template
function t(s, v) { return s.raw[0] + '<' + v + '>'; } t`x${t`y${1}`}`
//// untagged and tagged in one expression
function t(s) { return s[0]; } `${t`a`}-${t`b`}`
//// String.raw
String.raw`a\nb${1 + 2}c\u0041`
//// String.raw with an object
String.raw({raw: ['a', 'b', 'c']}, 1, 2, 3)
//// String.raw with few substitutions and an empty raw
[String.raw`${1}${2}`, String.raw``, String.raw`a${}`.length].join()
//// String.raw with an invalid escape works from the raw text
String.raw`\u` + String.raw`\xz`
//// member tag on a primitive
String.raw`${1}x`.toUpperCase()
//// new with a tagged template as callee
function C(s) { this.v = s[0]; } var f = function () { return C; }; new (f`a`)().v
//// new on a tag with arguments: the template is the callee's argument list
var o = {C: function (s) { return {v: 1}; }}; typeof new o.C`x`
//// the tag is evaluated before the substitutions
var log = []; function t() { log.push('call'); } function tag() { log.push('tag'); return t; } tag()`a${log.push('sub')}`; log.join()
//// substitution order
var log = []; function t(s, a, b) { return log.join(); } t`${log.push(1)}${log.push(2)}`
//// a throwing substitution
function t() { return 'no'; } try { t`${(function () { throw new RangeError('x'); })()}`; } catch (e) { e.name }
//// the toString of a substitution is not called for a tag
var o = {toString() { return 'S'; }}; function t(s, v) { return typeof v; } t`${o}`
//// a getter that throws as the tag
var o = {get t() { throw new TypeError('g'); }}; try { o.t`x`; } catch (e) { e.message }
//// the tag is not callable
try { (1)`x`; } catch (e) { e.name }
//// a tag that is undefined
var u; try { u`x`; } catch (e) { e.name }
//// strings after a symbol substitution
function t(s, v) { return typeof v; } t`${Symbol('q')}`
//// many substitutions
function t(s) { return s.length + ',' + arguments.length; } t`${1}${2}${3}${4}${5}${6}${7}${8}${9}${10}`
//// a long raw string
function t(s) { return s[0].length + ',' + s.raw[0].length; } t`aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n`
//// unicode and astral characters
function t(s) { return s[0].length + ',' + s.raw[0].length + ',' + s[0].codePointAt(0); } t`😀\u{1F600}`
//// a lone surrogate escape
function t(s) { return s[0].charCodeAt(0) + ',' + s.raw[0]; } t`\uD800`
//// the template object survives garbage collection
function t(s) { return s; } var first = t`keep`; var junk = []; for (var i = 0; i < 3000; i++) junk.push({i: i, s: 'x' + i}); function f() { return t`keep`; } [first === first, f() === f(), first[0]].join()
//// an object created from a site is not collected while cached
function mk() { return function (s) { return s; }; } function site() { return mk()`k${1}`; } var a = site(); var junk = []; for (var i = 0; i < 4000; i++) junk.push([i, 'q' + i]); a === site() && a.raw.length === 2
//// a tagged template as a default parameter and a class member
function t(s) { return s[0]; } function f(a = t`d`) { return a; } class C { static s = t`st`; m() { return t`m`; } } [f(), C.s, new C().m()].join()
//// the tag's own name and call in an async function
function t(s) { return s[0]; } var r = []; (async function () { r.push(t`a` + await 1 + t`b`); })(); r
//// optional chain base with a template tag in parentheses
var o = {t(s) { return s[0]; }}; (o?.t)`x`
//// call with a template after a parenthesized chain keeps this
var o = {v: 3, t(s) { return this.v; }}; (o?.t)`x`
//// arguments object in a tag
function t() { return arguments.length + ':' + typeof arguments[0] + ':' + arguments[1]; } t`a${'b'}c`
//// Function.prototype.call on a tag
function t(s, v) { return this.k + s[0] + v; } t.call({k: 1}, ['z'], 2)
//// tag that returns its template to compare across realms-free calls
function t(s) { return s; } var a = []; for (var i = 0; i < 2; i++) a.push(t`same`); a[0] === a[1]
//// a template with a substitution that is a function call that collects
var junk = []; function g() { for (var i = 0; i < 3000; i++) junk.push({i: i}); junk = []; return 'g'; } function t(s, a, b) { return s.raw.join('|') + a + b; } t`x${g()}y${g()}z`
//// the site object is the same after a collection inside the tag
var junk = []; function t(s) { for (var i = 0; i < 3000; i++) junk.push({i: i}); junk = []; return s; } function f() { return t`s`; } var a = f(); var b = f(); [a === b, a[0]].join()
//// many sites alive at once
function t(s) { return s; } var a = [t`1`, t`2`, t`3`, t`4`, t`5`, t`6`, t`7`, t`8`]; var j = []; for (var i = 0; i < 3000; i++) j.push([i]); a.map(function (s) { return s[0]; }).join()
//// sites inside recursion
function t(s) { return s; } function r(n) { return n ? r(n - 1) : t`base`; } r(5) === r(9)
//// a tag with the same name as a variable
var tag = function (s) { return 'a' + s[0]; }; var o = {tag}; [tag`b`, o.tag`c`, o['tag']`d`].join()
//// tagged template as an argument and in an array
function t(s) { return s[0]; } [t`a`, t`b`].concat(String(t`c`)).join()
//// the object is a real Array for Array.isArray and has the Array prototype
function t(s) { return [Array.isArray(s), Object.getPrototypeOf(s) === Array.prototype, Object.getPrototypeOf(s.raw) === Array.prototype].join(); } t`a`
//// frozen array methods that would mutate throw
function t(s) { 'use strict'; var r = []; try { s.push(1); } catch (e) { r.push(e.name); } try { s.raw.pop(); } catch (e) { r.push(e.name); } try { s.length = 0; } catch (e) { r.push(e.name); } return r.join(); } t`a${1}b`
//// the length of strings and raw are equal
function t(s) { return s.length === s.raw.length && s.length; } [t``, t`${1}`, t`a${1}b${2}c`].join()
//// substitutions are evaluated with the surrounding scope
function f(x) { function t(s, v) { return s[0] + v + s[1]; } return t`<${x * 2}>`; } f(21)
//// escapes: unicode and hex in raw and cooked
function t(s) { return s[0] + '/' + s.raw[0]; } t`\x41\u0042\u{43}\n`.length
//// a tag with a very long substitution list and spread of strings
function t(s, ...v) { return s.length + ':' + v.length + ':' + s.raw.join(''); } t`a${1}b${2}c${3}d`
//// lone dollar and brace characters
function t(s) { return JSON.stringify(s.raw); } t`$ ${1} { } $${2}$`
//// line terminators inside a template literal
function t(s) { return JSON.stringify(s.raw[0]); } t`a b
 c`
//// LS and PS characters in a template
function t(s) { return s.raw[0].length + ',' + s[0].charCodeAt(1).toString(16); } t`a b`
//// CR and CRLF line endings inside a tagged template
function t(s) { return JSON.stringify(s[0]) + JSON.stringify(s.raw[0]); } t`a
bc\
d`
