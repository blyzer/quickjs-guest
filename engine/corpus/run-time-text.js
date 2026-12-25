//// parentheses that are arrows and parentheses that are not
[
  "(a, b) => a + b", "(a, b)", "((a), b)", "((a) => a)", "((a, b) => (c) => a + b + c)", "(a = (b) => b) => a",
  "(a = (1, 2)) => a", "({a, b: [c]}, ...d) => c", "({a, b: [c]})", "([a, , b] = [1, 2, 3]) => b", "([a, , b] = [1, 2, 3])",
  "(a)\n=> a", "(a, b) =>\n a", "(a) => (b) => (c) => a", "(((((a)))))", "((((a) => a)))(4)", "()", "() => ({})", "(...a)", "(a, ...b,) => b",
  "(a,) => a", "(a,)", "async (a) => a", "async (a)", "async\n(a) => a", "async (a, (b) => b)", "(async (a) => a)"
].map(function (t) {
  var a = 1, b = 2;
  try { var v = Function('a', 'b', 'async', 'return ' + t)(3, 4, function () { return 'called'; }); return typeof v; }
  catch (e) { return e.name; }
}).join(' ')

//// brackets inside templates, strings, patterns and comments do not close a parenthesis
[
  "(`)`) ", "(`${')'}`)", "(`${`${1})`}`)", "(a = `${`}`})`) => a", "(a = `${{b: `)`}.b}`) => a", "(a = ')') => a", "(a = /[)]/) => a", "(a = [1, /\\)`/]) => a", "(a = typeof /'/) => a", "(a = `${/\\)/}`) => a", "(a = 4 / 2 / (1)) => a", "(a = {} / 1) => a", "((a) / 2)",
  "(a = /* ) => */ 1) => a", "(a // ) =>\n) => a", "(a = {b: ')', c: {d: `}`}}) => a.c.d", "(a = [')', (1, 2)]) => a", "(a = b => c => (1)) => a"
].map(function (t) {
  try { var v = eval0(t); return typeof v === 'function' ? 'f:' + String(typeof v()) : JSON.stringify(v); } catch (e) { return e.name; }
}).join(' ');
function eval0(t) { return Function('return ' + t)(); }

//// a function keeps every argument while the later ones are converted
var junk = [];
function churn(s) { return { toString: function () { for (var i = 0; i < 3000; i++) junk = [junk.length, 'x' + i, {}]; return s; } }; }
var out = [];
for (var i = 0; i < 20; i++) out.push(Function(churn('first' + i), churn('second' + i), churn('return first' + i + ' + second' + i))(i, 1));
out.join()

//// a pattern is kept while the flags are converted
var junk = [], out = [];
function churn(s) { return { toString: function () { for (var i = 0; i < 3000; i++) junk = [junk.length, 'x' + i, {}]; return s; } }; }
for (var i = 0; i < 20; i++) { var r = new RegExp(churn('a' + i + '+'), churn('gi')); out.push(r.source + r.flags + r.test('xA' + i)); }
out.join()

//// nesting that is well inside the limits
var r = function (s, n) { return s.repeat(n); };
[
  r('(', 250) + 1 + r(')', 250), r('[', 200) + r(']', 200), r('!', 500) + 1, r('a=>', 200) + 1, r('`${', 200) + 1 + r('}`', 200),
  r('(function(){return ', 60) + 1 + r('})()', 60), r('1+(', 200) + 1 + r(')', 200), '1' + r('+1', 500), r('1?', 500) + 2 + r(':1', 500)
].map(function (t) { var v = Function('var a; return ' + t)(); return typeof v === 'object' ? JSON.stringify(v).length : typeof v === 'function' ? 'f' : v; }).join()

//// the parser and the compiler give the same errors for long texts
var pad = '1;'.repeat(3000);
['}', '"', '`${', '/(/', 'let q; let q', 'break', 'class { #a; #a }', '({a(){super()}})', 'x => {'].map(function (t) {
  try { Function(pad + t); return 'ok'; } catch (e) { return e.name; }
}).join()

//// JSON nested as deep as before
var t = '['.repeat(400) + ']'.repeat(400), n = 0;
JSON.parse(t, function (k, v) { n++; return v; });
[JSON.stringify(JSON.parse(t)) === t, n].join()

//// a slash after a call of a method named like a keyword divides in arrow parameters
[
  "((o, d = o.if(8) / 2 / (1)) => d)({if: a => a})", "((o, d = o?.while(8) / 2 / (1)) => d)({while: a => a})",
  "((d = new class { #if(a) { return a } m() { return this.#if(8) / 2 / (1) } }().m()) => d)()", "((d = (8) / 2 / (1)) => d)()"
].map(function (t) { try { return Function("return " + t)(); } catch (e) { return e.name; } }).join();

//// a slash after the brace of an expression divides in arrow parameters
[
  "((d = function(){} / 2, e = ')') => e)()", "((d = class{} / 2, e = ')') => e)()", "((d = {} / 2, e = ')') => e)()",
  "((d = class extends class {} {} / 2, e = ')') => e)()", "((d = async function(){} / 2, e = ')') => e)()", "((d = () => { return {} / 2 }, e = ')') => e)()",
  "((d = () => { x = 1 ? {} / 2 : {} / 3 }, e = ')') => e)()", "((d = () => { switch (1) { case {} / 2: case 1 ? {} / 2 : 3: } }, e = ')') => e)()",
  "((d = [{a(){}, function(){}, class: 1, get if(){ return 1 }} / 2], e = ')') => e)()", "((d = `${{} / 2}`, e = ')') => e)()", "((d = () => { a: b = {} / 2 }, e = ')') => e)()"
].map(function (t) { try { return Function("return " + t)(); } catch (e) { return e.name; } }).join();

//// a slash after a word that is sometimes an operator divides in arrow parameters
[
  "((d = () => { if (1) { var a = 1, of = 2; a = 3\n of = a / (1) } }) => 1)()",
  "((d = async () => { y = await\n{} / (2) }) => 1)()", "((d = async () => { y = await\nfunction () {} / (2) }) => 1)()",
  "((d = () => { y = await / (2) }) => 1)()", "((d = () => { y++ / (2) }) => 1)()",
  "((d = async x => await x, e = await / (2)) => e)()", "((d = { async m() { y = await\n{} / (2) }, async() { y = await / (2) } }) => 1)()"
].map(function (t) { try { return Function("var await = 4, y; return " + t)(); } catch (e) { return e.name; } }).join();
