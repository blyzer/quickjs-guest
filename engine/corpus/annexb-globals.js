//// escape: what stays, and the two forms
escape('aZ09@*_+-./ ~!"#$%&()=?[]{}|\\^`\x00\xff\u0100\uffff\ud83d\ude00')
//// escape: every unit below 512
var r = ''; for (var i = 0; i < 512; i++) r += escape(String.fromCharCode(i)); r
//// escape: conversions and shape
var d = Object.getOwnPropertyDescriptor(globalThis, 'escape'); [escape(), escape(null), escape(-1.5), escape({toString(){return ' '}}), escape.length, escape.name, unescape.length, unescape.name, d.writable, d.enumerable, d.configurable].join()
//// escape: a symbol
try { escape(Symbol()) } catch (e) { e.name }
//// unescape: what is no escape stays
['%', '%%', '%u', '%u12', '%u123', '%u12G4', '%uD83D%uDE00', '%2', '%2g', '%zz', '%u0', '%U0041', 'a%20b', '%e9%E9', '%u%41', '%u00%41', '%%41', '%u0041%', '%25u0041'].map(unescape).map(s => JSON.stringify(s)).join(' ')
//// unescape undoes escape
var s = ''; for (var i = 0; i < 65536; i += 7) s += String.fromCharCode(i); unescape(escape(s)) === s
//// unescape: conversions
[unescape(), unescape(null), unescape(12), unescape('')].join()
//// half a surrogate pair in a string literal of an eval text
var r = []; for (var c of ['\ud800', '\udbff', '\udc00', '\udfff', '\ufffd', '\ud83d\ude00', '\ude00\ud83d']) { var v = eval("'" + c + "'"); r.push(v === c, v.length) } r.join()
//// half a pair after a backslash
var r = []; for (var c of ['\ud800', '\udc00', '\ufffd']) r.push(eval("'\\" + c + "'") === c, eval('`\\' + c + '`') === c); r.join()
//// half a pair in templates, cooked and raw
var t = (s, x) => [s[0] === '\ud800', s.raw[0] === '\ud800', s[1] === 'b\udc00', s.raw[1] === 'b\udc00', x].join(); eval('t`\ud800${1}b\udc00`')
//// raw of an escaped half
String.raw`x`; eval('String.raw`\\\ud800`') === '\\\ud800'
//// half a pair in Function
[Function('return "\ud800"')() === '\ud800', Function('a', 'b', 'return a + "\udc00" + b')('\ud83d', '') === '\ud83d\udc00'].join()
//// two halves that two pieces of text put side by side
var f = Function('a', '/*\ud83d*/ return "\ud83d' + '\ude00".length'); f()
//// half a pair in a regular expression literal
var r = []; for (var c of ['\ud800', '\udc00', '[\ud800]', '\ud800+', '[^\ud800]', '\\\udc00', '\ud83d\ude00']) { var e = eval('/' + c + '/'); r.push(e.source === c, e.test('\ud800'), e.test('\udc00'), e.test('\ufffd')) } r.join()
//// half a pair in a regular expression literal with the u flag
eval('/^\ud800$/u').test('\ud800') + ',' + eval('/^[\ud800]$/u').test('\ud800\udc00')
//// toString gives the halves back
var s = 'function f(){/*\ud800\ufffd\udc00*/ return "\udfff"}'; [eval('(' + s + ')').toString() === s, Function('/*\ud800*/').toString().indexOf('\ud800')].join()
//// toString of a long text with halves
var s = 'function f(){' + '/*\ud800\u{1f600}x*/'.repeat(500) + '}'; eval('(' + s + ')').toString() === s
//// half a pair as a property name
var o = eval('({"\ud800": 1, ["\udc00"]: 2})'); [o['\ud800'], o['\udc00'], o['\ufffd'], Object.keys(o).length].join()
//// half a pair is in no name
var r = []; for (var c of ['\ud800', 'a\ud800', '\udc00b', 'a.\ud800', '#\ud800', '/a/\ud800']) try { eval(c); r.push('ok') } catch (e) { r.push(e.name) } r.join()
//// half a pair in comments
eval('1 //\ud800\n + /*\udc00*/ 2')
//// U+FFFD beside halves
var s = '\ufffd\ud800\ufffd\udc00\ufffd'; eval("'" + s + "'") === s
//// calls that are not assigned to
var r = []; for (var c of ['f()&&=1', 'f()||=1', 'f()??=1', '"use strict"; f()=1', '"use strict"; f()++', '[f()]=[1]', '({a:f()}={})', '[...f()]=[]', 'new f()=1', 'new f++', 'f?.()=1', 'f``=1', 'f()=/(/', '(f(),g())=1', 'let f()=1', '(f())=>1', 'import("a")=1', 'class A{m(){f()=1}}', 'class A extends B{constructor(){super()=1}}']) try { Function(c); r.push('ok') } catch (e) { r.push(e.name) } r.join()
