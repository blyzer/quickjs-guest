//// a template object stays with its site
function churn() { for (let i = 0; i < 3; i++) { let big = new Array(80000).fill(i); for (let j = 0; j < 8; j++) new Function('return ' + j + ' + z' + i + 'q'); (0, eval)('({k' + i + 'x: 1})') } }
var seen = []; var f = new Function('tag', 'return tag`a${1}b`'), g = new Function('tag', 'return tag`c${1}d`');
var id = s => s; churn(); var wm = new WeakMap(); (() => { wm.set(f(id), 'alive') })(); churn();
[wm.get(f(id)), g(id)[0], f(id) === f(id), f(id).raw.join('|')].join()
//// a template object without its code
function churn() { for (let i = 0; i < 3; i++) { let big = new Array(80000).fill(i); for (let j = 0; j < 8; j++) new Function('return ' + j + ' + z' + i + 'q'); (0, eval)('({k' + i + 'x: 1})') } }
var t = eval('(s => s)`x${1}y\\n`'); churn(); t.raw.join('|') + t[1].length
//// generators of code that nothing else names
function churn() { for (let i = 0; i < 3; i++) { let big = new Array(80000).fill(i); for (let j = 0; j < 8; j++) new Function('return ' + j + ' + z' + i + 'q'); (0, eval)('({k' + i + 'x: 1})') } }
var it = new Function("return function*(a) { var k = yield a; try { yield* (function*() { yield k + 1; yield () => k + 2 })() } finally { yield 'fin' } }")()(1);
var out = [it.next().value]; churn(); out.push(it.next(10).value); churn(); var fn = it.next().value; churn(); out.push(fn());
churn(); out.push(it.return(5).value); churn(); out.push(it.next().value); churn(); out.push(it.next().done);
var g2 = new Function("return (function*() { yield /ab+/.exec('xabbb')[0]; yield (() => 7)() })()")(); churn();
out.push(g2.next().value, g2.next().value, g2.next().done); it = fn = null; churn(); out.push(g2.next().done); out.join()
//// a literal keeps its program, and compile gives another
function churn() { for (let i = 0; i < 3; i++) { let big = new Array(80000).fill(i); for (let j = 0; j < 8; j++) new Function('return ' + j + ' + z' + i + 'q'); (0, eval)('({k' + i + 'x: 1})') } }
var r = eval('/(?<n>a+)b/dg'); churn(); var o = [r.exec('xaab').groups.n, r.source, r.flags]; churn();
r.compile('z(q)', 'i'); churn(); o.push(r.exec('ZQ')[1]);
var it = new Function("return 'abab'.matchAll(/a(b)/g)")(); churn(); o.push([...it].map(m => m[1]).join(''));
var s = new Function('return new RegExp(/k(l)/y)')(); churn(); o.push(s.exec('kl')[1]); o.join()
//// evals inside evals, the outer ones gone
function churn() { for (let i = 0; i < 3; i++) { let big = new Array(80000).fill(i); for (let j = 0; j < 8; j++) new Function('return ' + j + ' + z' + i + 'q'); (0, eval)('({k' + i + 'x: 1})') } }
var mk = new Function('var big = 1; let two = 2; return function(s) { return eval(s) }');
var e = mk(); mk = null; churn(); var g = e('(function(s) { let three = 3; return eval(s) })'); e = null; churn();
var h = g("(() => eval('big + two + three'))"); g = null; churn(); h()
//// globals of an eval that is gone
function churn() { for (let i = 0; i < 3; i++) { let big = new Array(80000).fill(i); for (let j = 0; j < 8; j++) new Function('return ' + j + ' + z' + i + 'q'); (0, eval)('({k' + i + 'x: 1})') } }
var k = (0, eval)('var zz = 4; function qq() { return zz }; qq'); churn(); var o = [k(), qq(), typeof zz];
(function() { eval('var added = 9; function af() { return added }'); churn(); o.push(af(), eval('added')) })();
var w = { a: 1 }; with (w) { var wf = eval('(() => a)') } churn(); o.push(wf()); o.join()
//// a function that only shows itself
function churn() { for (let i = 0; i < 3; i++) { let big = new Array(80000).fill(i); for (let j = 0; j < 8; j++) new Function('return ' + j + ' + z' + i + 'q'); (0, eval)('({k' + i + 'x: 1})') } }
var c = eval('(function f() { return arguments.callee })'); churn(); [c() === c, c.name, '' + c].join()
//// names that only dropped code has
function churn() { for (let i = 0; i < 3; i++) { let big = new Array(80000).fill(i); for (let j = 0; j < 8; j++) new Function('return ' + j + ' + z' + i + 'q'); (0, eval)('({k' + i + 'x: 1})') } }
var o = new Function("return { qwNm: 1, 'qwStr': 2, get qwGet() { return 3 }, 'qw\\ud800': 4, 77: 5 }")(); churn();
[Object.keys(o).length, o['qw' + 'Nm'], o['qw' + 'Str'], o['qw' + 'Get'], o['qw' + '\ud800'], o[70 + 7],
Object.getOwnPropertyDescriptor(o, 'qw' + 'Get').get.name, 'qw' + 'Nmx' in o].join()
//// code that reads fresh names after a collection
function churn() { for (let i = 0; i < 3; i++) { let big = new Array(80000).fill(i); for (let j = 0; j < 8; j++) new Function('return ' + j + ' + z' + i + 'q'); (0, eval)('({k' + i + 'x: 1})') } }
var f = new Function('go', 'ob', "go(); globalThis.frG = 1; go(); frG++; ob.frP = 5; go(); with (ob) { go(); frP += 1 } go(); class C { frM() { go(); return this.frF } frF = (go(), 8); static 'fr S' = 3 } go(); return [frG, ob.frP, new C().frM(), C['fr S']].join()");
f(churn, {})
//// classes from dropped text
function churn() { for (let i = 0; i < 3; i++) { let big = new Array(80000).fill(i); for (let j = 0; j < 8; j++) new Function('return ' + j + ' + z' + i + 'q'); (0, eval)('({k' + i + 'x: 1})') } }
var C = new Function('B', "return class K extends B { #p = 1; static s = 'st'; get v() { return this.#p + super.v } m() { return super.m() + 'k' } static { this.t = 2 } }")(class { get v() { return 10 } m() { return 'b' } });
churn(); var c = new C(); churn(); [c.v, c.m(), C.s, C.t, C.name, Object.getOwnPropertyDescriptor(C.prototype, 'v').get.name].join()
//// functions held by bound ones, proxies and accessors
function churn() { for (let i = 0; i < 3; i++) { let big = new Array(80000).fill(i); for (let j = 0; j < 8; j++) new Function('return ' + j + ' + z' + i + 'q'); (0, eval)('({k' + i + 'x: 1})') } }
var b = new Function('a', 'b', 'return a + b + (new.target ? 1 : 0)').bind(null, 'p'); churn(); var o = [b('q'), b.name, b.length];
var P = new Proxy(new Function('return this.v'), {}); churn(); o.push(P.call({ v: 3 }));
var acc = Object.defineProperty({}, 'x', { get: new Function('return 8') }); churn(); o.push(acc.x);
var B = new Function('return function K() { this.a = 1 }')().bind(); churn(); o.push(new B().a);
o.push([3, 1, 2].sort(new Function('a', 'b', 'churn(); return a - b')).join('')); o.join()
//// a function gone while it runs
function churn() { for (let i = 0; i < 3; i++) { let big = new Array(80000).fill(i); for (let j = 0; j < 8; j++) new Function('return ' + j + ' + z' + i + 'q'); (0, eval)('({k' + i + 'x: 1})') } }
var f = new Function("f = null; churn(); var t = (s => s)`only${1}here`; churn(); var g = () => t.raw.length + /x+/.exec('yxx')[0]; churn(); return g()"); f()
//// an eval that throws, and declarations that clash
function churn() { for (let i = 0; i < 3; i++) { let big = new Array(80000).fill(i); for (let j = 0; j < 8; j++) new Function('return ' + j + ' + z' + i + 'q'); (0, eval)('({k' + i + 'x: 1})') } }
let L = 1; var n = 0; for (let i = 0; i < 40; i++) { for (const t of ['var u' + i + '; var L', 'throw u' + i, 'let a' + i + '; let a' + i, '({"q' + i + '": 1}) +'])
try { (0, eval)(t) } catch (e) { n += e.name.length } } churn(); [n, typeof u1, typeof u39].join()
//// async code that waits while everything else goes
function churn() { for (let i = 0; i < 3; i++) { let big = new Array(80000).fill(i); for (let j = 0; j < 8; j++) new Function('return ' + j + ' + z' + i + 'q'); (0, eval)('({k' + i + 'x: 1})') } }
var out = []; new Function('out', 'churn', "(async function() { out.push(1); await null; churn(); out.push(2); for await (const x of (async function*() { yield 3; churn(); yield 4 })()) out.push(x); return 5 })().then(v => { churn(); out.push(v) })")(out, churn); churn(); out
