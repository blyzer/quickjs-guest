//// empty template
``
//// plain text
`hello`
//// one substitution
var a = 5; `a is ${a}`
//// several substitutions
var a = 1, b = 2; `${a}+${b}=${a + b}`
//// substitution at the edges
var s = 'x'; `${s}mid${s}`
//// adjacent substitutions
`${1}${2}${3}`
//// numbers format as ToString
`${0.1 + 0.2} ${-0} ${1e21} ${1e-7} ${NaN} ${1 / 0} ${255}`
//// undefined and null
`${undefined} ${null}`
//// booleans
`${true}${false}`
//// array and object substitutions use toString
`${[1, 2, 3]} ${{}}`
//// the string hint: toString before valueOf
var o = { toString: function () { return 'T'; }, valueOf: function () { return 'V'; } }; `${o}`
//// the default hint would pick valueOf
var o = { toString: function () { return 'T'; }, valueOf: function () { return 'V'; } }; o + ''
//// a Symbol substitution is a TypeError
try { `${Symbol('s')}` } catch (e) { e.name }
//// a throwing toString propagates
var o = { toString: function () { throw new Error('boom'); } }; try { `${o}` } catch (e) { e.message }
//// evaluation order
var log = []; function f(n) { log.push(n); return n; } `${f(1)}${f(2)}${f(3)}`; log.join()
//// toString is called once per substitution, in order
var log = []; var a = { toString: function () { log.push('a'); return 'A'; } }; var b = { toString: function () { log.push('b'); return 'B'; } }; `${a}${b}${a}`; log.join()
//// nested template
var a = 1; `outer ${`inner ${a}`} end`
//// deeply nested
`${`${`${'x'}`}`}`
//// object literal inside a substitution
`${{ a: 1 }.a}`
//// braces and strings inside a substitution
`${'}'}${"{"}`
//// function with a body inside a substitution
`${(function () { return 7; })()}`
//// arrow inside a substitution
`${((x) => x * 2)(4)}`
//// conditional inside a substitution
var n = 3; `${n > 2 ? 'big' : 'small'}`
//// comma operator inside a substitution
`${(1, 2)}`
//// assignment inside a substitution
var x; `${x = 4}${x}`
//// template as an operand
`a` + `b`
//// template length
`abc`.length
//// template with a method call
`abc`.toUpperCase()
//// template as an argument
var f = s => s + '!'; f(`hi ${1}`)
//// template in a conditional
true ? `yes` : `no`
//// template in an array literal
[`a`, `b${1}`].join()
//// template as an object value
var o = { k: `v${2}` }; o.k
//// escape sequences
`a\tb\nc`.length
//// escaped backtick and dollar
`\`` + `\${x}` + `$` + `$$` + `$ {`
//// dollar not followed by a brace
`$a $ ${1}`
//// hex and unicode escapes
`\x41B\u{43}\u{1F600}`.length
//// a null escape
`\0`.charCodeAt(0)
//// a line continuation
`a\
b`
//// a raw newline is kept
`a
b`.length
//// unicode text
`héllo ✓ ${'é'}`
//// string concatenation of a template and a number
`${1}` + 2
//// template followed by a member access chain
`a,b`.split(',').length
//// template in a for loop header
var s = ''; for (var i = 0; i < 3; i++) s += `${i};`; s
//// template inside a function body
function g(a, b) { return `${a}-${b}`; } g(1, 2)
//// template inside a closure
function mk(p) { return n => `${p}${n}`; } mk('x')(1)
//// this in a template inside a method
var o = { v: 3, m: function () { return `v=${this.v}`; } }; o.m()
//// template in an arrow with this
var o = { v: 4, m: function () { return (() => `v=${this.v}`)(); } }; o.m()
//// a long template
var a = []; for (var i = 0; i < 50; i++) a.push(i); `${a.join('')}${a.length}`.length
//// a template with many substitutions
`${1}${2}${3}${4}${5}${6}${7}${8}${9}${10}${11}${12}`
//// invalid hex escape is a SyntaxError
`\xZ`
//// invalid unicode escape is a SyntaxError
`\u{110000}`
//// octal escape is a SyntaxError
`\1`
//// unterminated template is a SyntaxError
`abc
//// unterminated substitution is a SyntaxError
`${1
//// empty substitution is a SyntaxError
`${}`
//// a closing brace without an opening substitution is text
`a}b`
//// tagged templates are not built yet but a plain call with a template argument form is
String(`x${1}`)
