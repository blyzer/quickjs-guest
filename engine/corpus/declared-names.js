// Which declarations clash, and where the variables end up, with many names and with none that clash.
// QuickJS gives the same answers; `tests/compile.rs` has what it lets pass.

//// what may be declared twice and what may not
[
  "let a; let a", "let a; var a", "var a; let a", "var a; var a", "let a; { var a }", "{ let a; { var a } }", "{ let a; { { var a } } }",
  "{ let a } var a", "{ { var a } let a }", "{ function a(){} var a }", "{ function a(){} { var a } }", "{ let a; function a(){} }",
  "for (let a;;) { var a; break }", "for (let a;;) { { var a } break }", "for (let a in {}) { var a }", "for (let [b, a] of []) { var a }",
  "for (let a;;) { let a; break }", "for (let a of []) var a", "switch (1) { case 1: let a; case 2: var a }", "switch (1) { case 1: { var a } default: let a }",
  "switch (1) { case 1: let a; case 2: let a }", "switch (1) { case 1: let a } var a", "try {} catch (a) { var a }", "try {} catch ([a]) { var a }",
  "try {} catch ({a}) { { var a } }", "try {} catch (a) { let a }", "try {} catch (a) { { let a } }",
  "class a {} var a", "var a; class a {}", "class a {} { var b }", "let a; if (1) var a; else ;", "let a; if (1) ; else var a", "let a; while (0) var a",
  "let a; do var a; while (0)", "let a; x: var a", "let a; for (var a;;) break", "let a; for (var a in {}) ;", "let a; for (var {b, c: [a]} of []) ;",
  "let a; try { var a } finally {}", "let a; try {} finally { var a }", "let a; try {} catch { var a }", "let a; function f() { var a }",
  "let a; (() => { var a })", "var {a, b: [, c, ...d], ...e} = {b: []}; let e", "var [a = function(){ let b }] = []; let b"
].map(function (t) {
  return ['', 'l', 'f'].map(function (k) {
    try { Function(k === 'l' ? '{' + t + '}' : k === 'f' ? '!function(){' + t + '}' : t); return 'ok'; } catch (e) { return e.name; }
  }).join('/');
}).join('\n')

//// parameters, patterns and a function's own name
[
  "(function(a){ let a })", "(function(a){ var a })", "(function(a){ { let a } })", "(function({a}){ var a; return a })({a: 1})",
  "(function([a], b = 2){ var b; return a + b })([1])", "(function(...a){ let a })", "(function(...a){ var a; return a.length })(1, 2)",
  "(function([a, [b]], {c, d: {e}}){ return [a, b, c, e].join() })([1, [2]], {c: 3, d: {e: 4}})", "(function f(){ var f; return typeof f })()",
  "(function f(){ let f = 1; return typeof f })()", "(function f(){ return typeof f })()", "(function f(f){ return typeof f })()",
  "(function f(){ function f(){ return 1 } return f() })()", "(function f(){ { let f = 2 } return typeof f })()", "(function f(){ { var f } return typeof f })()"
].map(function (t) { try { return String(Function('return ' + t)()).slice(0, 30); } catch (e) { return e.name; } }).join('\n')

//// who sees arguments
[
  "(function(){ return typeof arguments })()", "(function(arguments){ return arguments })(5)", "(function(){ var arguments; return typeof arguments })(5)",
  "(function(){ let arguments = 3; return arguments })(5)", "(function(){ function arguments(){} return typeof arguments })(5)", "(function({arguments}){ return arguments })({arguments: 4})",
  "(function(...arguments){ return arguments.length })(1, 2, 3)", "(function(){ { let arguments = 1 } return arguments.length })(5)", "(function(){ { var arguments } return arguments.length })(5)",
  "(function(){ return (() => arguments[0])() })(6)", "(function(a = arguments.length){ return a })()", "(function(){ for (var arguments of [1, 2]) ; return arguments })(9)"
].map(function (t) { try { return String(Function('return ' + t)()); } catch (e) { return e.name; } }).join('\n')

//// the order of the first error does not depend on how many names there are
var many = Array.from({ length: 300 }, (_, i) => 'v' + i).join();
[
  "let " + many + "; var v299", "let " + many + "; var w", "{ let " + many + "; { var v7 } }", "{ let " + many + "; { var w } }", "for (let [" + many + "] of []) { var v3 }",
  "for (let [" + many + "] of []) { var w }", "switch (1) { case 0: let " + many + "; case 1: var v5 }", "try {} catch ([" + many + "]) { var v0 }", "try {} catch ([" + many + "]) { var w }",
  "var " + many + "; let v150", "var " + many + "; let w", "var " + many + "; class v1 {}"
].map(function (t) { try { Function(t); return 'ok'; } catch (e) { return e.name; } }).join()

//// blocks inside blocks around many variables
var s = '';
for (var i = 0; i < 40; i++) s += '{ let l' + i + ' = ' + i + ';';
for (var i = 0; i < 200; i++) s += 'var b' + i + ' = l' + (i % 40) + ' + ' + i + ';';
var f = Function(s + '}'.repeat(40) + 'return b0 + b1 + b199 + typeof l0');
f()

//// names of every length are told apart
var long = 'n'.repeat(5000), s = '';
for (var i = 0; i < 20; i++) s += 'var ' + long + i + ' = ' + i + ';';
Function(s + 'return (() => () => ' + long + 7 + ' + ' + long + 19 + ' + typeof ' + long + ')()()')()

//// names of the same function read from many functions at different depths
var s = 'let a = 1, b = 2, c = 3; var r = [];';
for (var i = 0; i < 30; i++) s += '{ let d' + i + ' = ' + i + '; r.push(() => a + d' + i + ', () => { let a = 10; return () => a + b + d' + i + ' }); }';
Function(s + 'b = 5; return r.map(f => f()).map(f => typeof f === "function" ? f() : f).join()')()

//// private names in classes inside classes
Function('class A { #x = 1; #y() { return 2 } get #z() { return 3 } m(o) { class B { #x = 4; n(q) { return [this.#x, q.#y(), q.#z].join() } } return new B().n(this) } } return new A().m()')()
