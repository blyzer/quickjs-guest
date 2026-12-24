// Long lists and long chains: their length is not nesting, so nothing but fuel and memory limits them.
// The lengths are ones that QuickJS takes as well.

//// literals with 20,000 items
var r = function (s, n) { return s.repeat(n); }, each = function (n, f) { return Array.from({ length: n }, function (_, i) { return f(i); }).join(""); };
[
  "[" + r("1,", 20000) + "].length", "[" + r(",", 20000) + "].length", "[" + r("...[1],", 9000) + "].length",
  "Object.keys({" + each(20000, i => "a" + i + ": 1,") + "}).length", "(1" + r(", 1", 20000) + ", 7)", "`" + r("${1}", 9000) + "`.length",
  "(function () { return arguments.length })(" + r("1,", 20000) + "1)", "(function (" + each(9000, i => "a" + i + ",") + "b) {}).length",
  "Object.getOwnPropertyNames((class {" + each(9000, i => "m" + i + "() {}") + "}).prototype).length",
  "(function () { switch (-1) { " + each(9000, i => "case " + i + ":") + " default: return 7 } })()",
  "(function () { var a = 1" + r(", a = 7", 9000) + "; return a })()", "(function () { var [" + r("a,", 9000) + "b] = [3]; return a + '' + b })()",
  "(function () { var a, b; [" + r(",", 9000) + "a] = [3]; ({" + r("a,", 9000) + "b} = {a: 1, b: 2}); return a + b })()"
].map(function (t) { return Function("return " + t)(); }).join();

//// chains with 5,000 links
var r = function (s, n) { return s.repeat(n); }, each = function (n, f) { return Array.from({ length: n }, function (_, i) { return f(i); }).join(""); };
[
  "1" + r("+1", 5000), "(''" + r("+'ab'", 5000) + ").length", "1" + r("-1*2", 5000), "1" + r("&&1", 5000), "0" + r("||0", 5000), "null" + r("??null", 5000) + "??7",
  "1" + r("|2^3&4", 2000), "1" + r("<2", 5000), "o" + r(".o", 5000) + " === o", "o" + r("['o']", 5000) + " === o", "g" + r("()", 5000) + " === g",
  "o" + r(".f()", 5000) + " === o", "o" + r("?.o", 5000) + " === o", "o" + r("?.f?.()", 2000) + " === o", "typeof o.none?.a" + r(".b", 5000), "g" + r("``", 2000) + " === g",
  "typeof new g" + r(".g", 5000), "delete o" + r(".o", 5000) + ".x", "(o" + r(".o", 5000) + ".x = 5, o.x)", "(o.y = 1, o" + r(".o", 5000) + ".y++, o.y)", "typeof o" + r(".o", 5000)
].map(function (t) { return Function("var o = { f() { return this } }; o.o = o; function g() { return g } g.g = g; return " + t)(); }).join();

//// long else if and conditional chains
var r = function (s, n) { return s.repeat(n); }, each = function (n, f) { return Array.from({ length: n }, function (_, i) { return f(i); }).join(""); };
var f = Function("x", "if (x === -1) return 'a'; " + each(1500, i => "else if (x === " + i + ") return " + i * 2 + "; ") + "else return 'b'");
var g = Function("x", "return " + each(1500, i => "x === " + i + " ? " + i * 3 + " : ") + "'c'");
[-1, 0, 1, 750, 1499, 1500].map(function (x) { return f(x) + " " + g(x); }).join();

//// the evaluation order of a chain
var log = [], o = new Proxy({}, { get(_, k) { log.push(k); return k === "u" ? undefined : k === "f" ? function () { log.push(this === o); return o; } : o; } });
function v(x) { log.push(x); return x; }
v(1) + v(2) * v(3) - v(4) + (v(5) + v(6)); v(0) || v(null) || v(7) && v(8) && v(0) && v(9); v(null) ?? v(undefined) ?? v(10) ?? v(11);
o[v("a")][v("b")].c.f(v(12)).f(v(13), v(14))[v("d")]; o.f`x${v(15)}y${v(16)}`.e; o.u?.[v("no")].x.y(v("no")); o.a?.f(v(17))?.f?.(v(18)).b; (o.a?.f)(v(19)).c; (o?.f)?.(v(20)); o.u?.(v("no")).z;
log.join(" ");

//// completion value of else if with x = -1
var x = -1; 9; if (x === 0) 1; else if (x === 1) ; else if (x === 2) { 5; } else if (x === 3) { }

//// completion value of else if with x = 0
var x = 0; 9; if (x === 0) 1; else if (x === 1) ; else if (x === 2) { 5; } else if (x === 3) { }

//// completion value of else if with x = 1
var x = 1; 9; if (x === 0) 1; else if (x === 1) ; else if (x === 2) { 5; } else if (x === 3) { }

//// completion value of else if with x = 2
var x = 2; 9; if (x === 0) 1; else if (x === 1) ; else if (x === 2) { 5; } else if (x === 3) { }

//// completion value of else if with x = 3
var x = 3; 9; if (x === 0) 1; else if (x === 1) ; else if (x === 2) { 5; } else if (x === 3) { }

//// what conditionals and else if bind to
[ "1 ? 2 : 3 ? 4 : 5", "0 ? 2 : 3 ? 4 : 5", "0 ? 2 : 0 ? 4 : 5", "0 ? 1 ? 2 : 3 : 0 ? 4 : 5 ? 6 : 7", "0 ? 1 : a = 3 ? 4 : 5", "(0 ? 1 : 0 ? 2 : 3, 8)", "0 ? 1 : x => x ? 1 : 2", "0 ? 1 : (0, 0) ? 1 : 3", "[0 ? 1 : 0 ? 2 : 3 , 4]", "1 ? 0 ? 1 : 2 : 3", "0 ? 1 : 2 = 3", "0 ? 1 : 0 ? 2 : a += 3", "0 ? 1 : 0 ? 2", "0 ? 1 : {a = 1} ? 1 : 2", "0 ? 1 : [b] = [5] ? 6 : 7", "0 ? 1 : 0 ? 2 : 3 = 4", "(0 ? 1 : 0 ? 2 : 3) ? 4 : 5" ].map(function (t) { var a = 1; try { var v = Function("var a = 1, b = 1; return " + t)(); return typeof v === "function" ? "f" : String(v); } catch (e) { return e.name; } }).join(" ");

//// names used deep inside chains are captured
var r = function (s, n) { return s.repeat(n); }, each = function (n, f) { return Array.from({ length: n }, function (_, i) { return f(i); }).join(""); };
Function("var a = 1, b = 2, o = { k: 3, f(x) { return { v: x } } }; return [function () { return 1" + r("+1", 1000) + " + a }, function () { return o.f(b).v" + r("+ 0", 1000) + " }, function () { return a > 5 ? 1 : a > 4 ? 2 : b > 1 ? o.k : 0 }, function () { if (a > 5) return 1; else if (a > 4) return 2; else if (b > 1) { var c = o[(() => 'k')()]; return c } }]")().map(function (f) { return f(); }).join();
//// long mixed chains evaluate left to right
var log = []; function t(x) { log.push(x); return x; } var r = t(1) + t(2) * t(3) - t(4) || t(5); var o = { a: { b(x) { log.push('b' + x); return this === o.a ? { c: [7, 8] } : 'no'; } } }; r += o.a.b(t(6)).c[t(1)]; r + log.join()
//// this through long optional chains
var o = { n: 1, f() { return this; }, g: null, get h() { return { n: 5, f: this.f }; } }; [o.f().f?.().f().n, o?.f?.()?.h.f().n, o.g?.x.y.z(), o.g?.[(o.n = 9)], o.n, (o?.f)().n, (o?.h.f)().n, (o.f)?.().n, o.h?.f?.().n, delete o?.n, o.n].join()
//// calls of calls, tags of tags
function f(a) { return (...b) => f(a + b.length + (b[0] && b[0].raw ? b[0].raw.length : '')); } var x = f('')`a${1}b`(1, 2)`c`(...[1, 2, 3])(); typeof x + (function () { return this === undefined; }).call(undefined) + (() => 5)()
//// else if chains with completion values
var r = []; for (var i = 0; i < 6; i++) r.push(1 ? (function (i) { if (i === 0) return 'a'; else if (i === 1) return 'b'; else if (i === 2) { if (i) return 'c'; else return 'd'; } else if (i === 3) ; else if (i === 4) return 'e'; else return 'f'; return 'g'; })(i) : 0); r.join()
//// completion of if in a script
1; if (0) 2; else if (0) 3;
//// completion of an else if taken
1; if (0) 2; else if (1) { 3; } else 4;
//// completion through a loop and labels
var i = 0; a: b: do { if (i++) break a; else if (i) { 'x'; continue b; } } while (1);
//// dangling else
var r = []; for (var a of [0, 1]) for (var b of [0, 1]) { if (a) if (b) r.push('ab'); else r.push('a'); } if (0) ; else if (1) if (0) r.push('no'); else r.push('yes'); r.join()
//// conditional chains with every kind of alternative
var f = x => x ? y => y ? 'yy' : 'yn' : z => z ? 'zy' : 'zn'; var a, b; var r = [f(1)(0), f(0)(1), 1 ? a = 2 : 3, a, 0 ? 1 : b = 4, b, 0 ? 1 : 0 ? 2 : (3, 4), 1 ? 0 ? 'p' : 'q' : 's']; for (var i = 0 ? 1 : 'k' in { k: 1 } ? 2 : 3; i < 3; i++) r.push(i); r.join()
//// a conditional is not an assignment target
var r = []; for (var s of ['0?1:a=1', '(0?1:a)=1', '1?a:b=1', 'a?b:c?d:e=1', 'a?b', 'a?b:', '1?2:3?4', 'a??b||c', '(a?.b)=1', 'a?.b=1', 'a?.`x`', 'a?b:c=>d?e:f', 'a?(b):c=>d', 'a?(b)=>(c):d=>e']) { try { Function('a', 'b', s); r.push('ok'); } catch (e) { r.push(e.name); } } r.join()
//// label errors
var r = []; for (var s of ['a:a:;', 'a:{a:;}', 'a:b:{continue a}', 'a:;break a', 'a:{(function(){break a})}', 'a:b:for(;;){continue c}', 'a: function f(){} ', 'a: let\nx', 'a:{}a:{}', 'yield:1', 'await:1']) { try { Function(s); r.push('ok'); } catch (e) { r.push(e.name); } } r.join()
//// regular expressions after statement heads inside arrow parameters
var f = (a = function (x) { if (x) /b)/.test('b)') ; while (0) /[)]/g; for (;;) { /}/; break; } return x ? 4 / 2 / 1 : 0 }) => a(1); var o = { if(x) { return x; }, while: 8 }; var g = (a = o.if(8) / 2 / 1, b = o.while / 4) => a + b; [f(), g()].join()
//// chains with very many links
var s = '1'; for (var i = 0; i < 12; i++) s = s + '+' + s; var c = 'o'; for (i = 0; i < 3000; i++) c += '.o'; var m = 'f'; for (i = 0; i < 3000; i++) m += '()'; var e = ''; for (i = 0; i < 2000; i++) e += 'if(x==' + i + ')return ' + i + ';else '; var q = ''; for (i = 0; i < 2000; i++) q += 'x==' + i + '?' + i + ':'; [Function('return ' + s)(), Function('var o={};o.o=o;return ' + c + '===o')(), Function('function f(){return f}return ' + m + '===f')(), Function('x', e + 'return -1')(1999), Function('x', e + 'return -1')(9999), Function('x', 'return ' + q + '-1')(1500), Function('return [' + '1,'.repeat(9000) + ']')().length].join()
//// closures and TDZ inside chain arms
var r = []; { try { x + 1; } catch (e) { r.push(e.name); } let x = 2; var fs = x == 1 ? () => x : x == 2 ? () => x * 10 : null; r.push(fs()); if (x == 1) { let y = 1; r.push(y); } else if (x == 2) { let y = 5; r.push((() => y)()); } } r.join()
//// private names at the ends of chains
class A { #p = { q: () => this }; static t(o) { return o.#p.q().#p.q() === o && #p in o && o?.#p.q?.().#p !== undefined; } } A.t(new A)
