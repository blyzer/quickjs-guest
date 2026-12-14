//// number literals
0x1F + 0b101 + 0o17 + 1e3 + .5
//// number formatting 1e21
1e21
//// number formatting small
1e-7
//// number formatting big
123456789012345680000
//// number formatting subnormal
5e-324
//// number formatting max
1.7976931348623157e308
//// number formatting third
0.1 + 0.2
//// division by zero
1 / 0
//// zero divided
0 / 0
//// negative zero
-0
//// negative zero in object
({z: -0})
//// remainder signs
-7 % 3 + 7 % -3
//// remainder float
5.5 % 2
//// precedence
1 + 2 * 3 - 4 / 2
//// associativity
10 - 5 - 2
//// unary chain
- - 3 + + "4" - !0
//// string concat number
"a" + 1 + 2
//// number then string
1 + 2 + "a"
//// string times
"3" * "4"
//// string to number empty
"" * 1
//// string to number hex
"0x10" * 1
//// string to number space
"  12  " * 1
//// string to number bad
"12px" * 1
//// string to number infinity
"Infinity" * 1
//// string to number exponent
"1e3" * 1
//// null arithmetic
null + 1
//// undefined arithmetic
undefined + 1
//// bool arithmetic
true + true
//// object to string
({}) + ""
//// object to number
({}) * 1
//// string comparison
"a" < "b"
//// string comparison numeric text
"10" < "9"
//// mixed comparison
10 < "9"
//// nan comparison
0 / 0 < 1
//// strict equality
1 === 1
//// strict equality strings
"ab" === "a" + "b"
//// strict equality nan
(0/0) === (0/0)
//// strict equality zeros
0 === -0
//// loose equality null undefined
null == undefined
//// loose equality null zero
null == 0
//// loose equality bool
true == 1
//// loose equality string number
"1" == 1
//// loose equality object string
({}) == "[object Object]"
//// logical or
0 || "x"
//// logical and
1 && 2
//// logical and falsy
0 && 2
//// short circuit
var n = 0; 1 || (n = 5); n
//// conditional
1 ? "y" : "n"
//// conditional nested
0 ? 1 : 0 ? 2 : 3
//// conditional assignment
var a = 0; var b = 1 ? a = 7 : a = 9; a + b
//// typeof values
typeof 1 + typeof "s" + typeof true + typeof undefined + typeof null + typeof ({})
//// typeof undeclared
typeof nothingHere
//// comma operator
(1, 2, 3)
//// var hoisting
x; var x = 1
//// var hoisting value
var r = typeof x; var x = 1; r
//// var redeclare
var v = 1; var v; v
//// var multiple
var a = 1, b = a + 1, c = b + 1; c
//// global assign
undeclared = 5; undeclared
//// object literal
({a: 1, b: "two", c: {d: "".length}})
//// object literal keys
({"quoted key": 1, 2: "num", c: 3})
//// object key order
({b: 1, a: 2, 1: 3, 0: 4, "-1": 5, "01": 6})
//// object undefined value omitted
({a: undefined, b: 1})
//// object nested
({a: {b: {c: {d: 1}}}})
//// object duplicate keys
({a: 1, a: 2})
//// member computed
var o = {a: 1}; o["a"] + o["b"]
//// member assign
var o = {}; o.x = 1; o["y"] = 2; o.x + o.y
//// member number key
var o = {}; o[1] = "a"; o[1.5] = "b"; o["1"] + o["1.5"]
//// member order after assign
var o = {}; o.z = 1; o[5] = 2; o.a = 3; o[1] = 4; o
//// assign returns value
var a; (a = 5) + 1
//// string length
"héllo".length
//// string index
"abc"[1] + "abc"[5]
//// string index out of range
"abc"[3]
//// string escape
"a\tb\n"
//// string escape unicode
"A\x42\u{43}"
//// string lone surrogate
"\ud800"
//// string surrogate pair
"😀".length
//// completion if false
1; if (false) 2
//// completion if true
1; if (true) 2
//// completion var
1; var x = 2
//// completion while
var i = 0; while (i < 3) i = i + 1
//// completion block
1; {}
//// completion nested
var i = 0; 5; while (i < 2) { i = i + 1; if (i === 1) 7 }
//// while loop sum
var i = 0, s = 0; while (i < 1000) { s = s + i; i = i + 1 } s
//// while false
var n = 0; while (false) n = 1; n
//// if else
var r; if (0) r = "a"; else r = "b"; r
//// dangling else
var r = 0; if (1) if (0) r = 1; else r = 2; r
//// throw number
throw 5
//// throw string
throw "boom"
//// throw object
throw {a: 1}
//// reference error
missing
//// reference error in expression
1 + missing
//// type error read null
null.a
//// type error read undefined
undefined.a
//// type error set undefined
undefined.a = 1
//// type error computed null
var k = "x"; null[k]
//// syntax error incomplete
1 +
//// syntax error var number
var 1
//// syntax error reserved
var if = 1
//// syntax error assign target
1 = 2
//// syntax error unterminated string
"abc
//// syntax error stray brace
}
//// syntax error else
else 1
//// syntax error throw newline
throw
1
//// strict undeclared
"use strict"; undeclared = 1
//// strict reserved word
"use strict"; var public = 1
//// strict assign eval
"use strict"; eval = 1
//// sloppy reserved word
var public = 1; public
//// strict later string is not directive
1; "use strict"; undeclared = 1; undeclared
//// asi var
var a = 1
var b = 2
a + b
//// asi expression statements
1
2
//// comment line
1 + // two
2
//// comment block
1 + /* two */ 2
//// comment block newline asi
var a = 1 /*
*/ var b = 2; a + b
//// whitespace
 	 1   +   2 
//// long concat
var s = ""; var i = 0; while (i < 5000) { s = s + "ab"; i = i + 1 } s.length
//// many keys
var o = {}; var i = 0; while (i < 300) { o["k" + i] = i; i = i + 1 } o.k0 + o.k299
//// many keys order
var o = {}; var i = 0; while (i < 70) { o["k" + (i % 10) + "x" + i] = i; i = i + 1 } o.k0x0 + o.k9x69
//// linked list
var head = null, i = 0; while (i < 2000) { head = {next: head, n: i}; i = i + 1 } head.n + head.next.n
//// object cycle through assignment
var a = {}; var b = {a: a}; a.b = b; 1
//// object cycle in result
var a = {}; a.self = a; a
//// deep object result
var o = {}; var i = 0; while (i < 200) { o = {n: o}; i = i + 1 } 1
//// number to string keys
var o = {}; o[0.1 + 0.2] = 1; o[1e21] = 2; o[-0] = 3; o
//// equality objects
var a = {}; var b = {}; (a === a) + "" + (a === b) + (a == b)
//// bool to string
"" + true + false + null + undefined
//// number to string
"" + 1.0 + " " + 0.5 + " " + -1e-7
//// big integer arithmetic precision
9007199254740992 + 1
//// big multiplication
123456789 * 987654321
//// not
!"" + !"a" + !0 + !1 + !null + !undefined + !({})
//// unary plus string
+"  42  "
//// unary plus bool
+true
