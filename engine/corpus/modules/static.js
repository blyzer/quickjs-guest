//// named, default and namespace imports
var log = [];
//@@ module a.js
export const x = 1; export let y = 2; export var z = 3; export function f() { return 'f' } export class C {} export default 42;
//@@ module main.js
import d, { x, y as yy, z, f, C } from './a.js'; import * as ns from './a.js';
log.push(d, x, yy, z, f(), typeof C, Object.keys(ns).join(), ns.default, ns.f === f);
//@@ run main.js
//@@
log.join('|')
//// live bindings
var log = [];
//@@ module a.js
export let n = 0; export function inc() { n++; return n } export { n as m };
//@@ module main.js
import { n, m, inc } from 'a.js'; import * as a from 'a.js';
log.push(n, m, a.n); inc(); log.push(n, m, a.n, a.m); inc(); log.push(n + m + a.n);
//@@ run main.js
//@@
log.join()
//// evaluation order, each module once
var log = [];
//@@ module a.js
import './c.js'; log.push('a');
//@@ module b.js
import './c.js'; import './a.js'; log.push('b');
//@@ module c.js
log.push('c');
//@@ module main.js
import './b.js'; import './a.js'; import './b.js'; log.push('main');
//@@ run main.js
//@@ run main.js
//@@
log.join()
//// this is undefined, code is strict, and declarations are not global
var log = [];
//@@ module main.js
var v = 1; let l = 2; function f() { return this } log.push(this, (() => this)(), f(), typeof globalThis.v, delete globalThis.v);
try { undeclared = 1 } catch (e) { log.push(e.name) }
log.push(typeof undeclared, typeof v);
//@@ run main.js
//@@
log.join() + typeof v + typeof l
//// a cycle: functions work, variables are in their dead zone
var log = [];
//@@ module a.js
import { b, fb } from './b.js'; export let a = 'a'; export function fa() { return 'fa' } log.push(b, fb());
//@@ module b.js
import { a, fa } from './a.js'; import * as A from './a.js'; export let b = 'b'; export function fb() { return 'fb' + a }
log.push(fa()); try { a } catch (e) { log.push(e.name) } try { typeof a } catch (e) { log.push(e.name) }
try { A.a } catch (e) { log.push(e.name) } log.push('a' in A, Reflect.has(A, 'zz'));
try { Object.keys(A) } catch (e) { log.push(e.name) } try { for (var k in A) log.push(k) } catch (e) { log.push(e.name) }
try { Object.prototype.hasOwnProperty.call(A, 'a') } catch (e) { log.push(e.name) }
try { A.a = 1 } catch (e) { log.push(e.name) } log.push(Reflect.ownKeys(A).length, Reflect.set(A, 'a', 1), Reflect.deleteProperty(A, 'a'));
//@@ run a.js
//@@
log.join()
//// a var of a cycle is undefined first
var log = [];
//@@ module a.js
import './b.js'; export var a = 1; export { f as default }; function f() { return a }
//@@ module b.js
import f, { a } from './a.js'; log.push(a, f());
//@@ run a.js
//@@
log.join()
//// assignment to an import
var log = [];
//@@ module a.js
export let x = 1; export var o = { p: 1 };
//@@ module main.js
import { x, o } from './a.js'; import * as ns from './a.js';
for (const f of [() => { x = 2 }, () => { x++ }, () => { x += 1 }, () => { ({ x } = { x: 1 }) }, () => { [x] = [1] }, () => { ns = 1 },
  () => { ns.x = 1 }, () => { ns.new = 1 }, () => { delete ns.x }, () => { for (x of [1]); }, () => { eval('x = 5') }, () => { x ||= 1; log.push('kept') }])
  try { f(); log.push('ok') } catch (e) { log.push(e.name) }
o.p = 2; log.push(x, ns.o.p, delete ns.nothing);
//@@ run main.js
//@@
log.join()
//// export * and what it leaves out
var log = [];
//@@ module a.js
export * from './b.js'; export * from './c.js'; export const own = 'a';
//@@ module b.js
export const own = 'b', both = 'b', fromB = 1; export default 'b';
//@@ module c.js
export const own = 'c', both = 'c', fromC = 2;
//@@ module main.js
import * as a from './a.js'; import { own, fromB, fromC } from './a.js';
log.push(Object.keys(a).join(' '), own, fromB, fromC, a.both, a.default, 'both' in a);
//@@ run main.js
//@@
log.join()
//// an ambiguous import
//@@ module a.js
export * from './b.js'; export * from './c.js';
//@@ module b.js
export const x = 1;
//@@ module c.js
export const x = 1;
//@@ module main.js
import { x } from './a.js';
//@@ run main.js
//// a diamond is not ambiguous
var log = [];
//@@ module a.js
export * from './b.js'; export * from './c.js';
//@@ module b.js
export * from './d.js';
//@@ module c.js
export { x } from './d.js'; export { x as y } from './d.js';
//@@ module d.js
export const x = 'd';
//@@ module main.js
import { x, y } from './a.js'; log.push(x, y);
//@@ run main.js
//@@
log.join()
//// circular export * and a name nobody has
//@@ module a.js
export * from './b.js'; export { nope } from './b.js';
//@@ module b.js
export * from './a.js';
//@@ run a.js
//// a circular indirect export
//@@ module a.js
export { x } from './b.js';
//@@ module b.js
export { x } from './a.js';
//@@ run a.js
//// a missing export
//@@ module a.js
export const x = 1;
//@@ module main.js
import { y } from './a.js';
//@@ run main.js
//// a missing module
//@@ module main.js
import './nope.js';
//@@ run main.js
//// nothing runs when a later import is missing
var ran = 0;
//@@ module a.js
globalThis.ran++; throw 'not run';
//@@ module main.js
import './a.js'; import 'nope';
//@@ run main.js
//// a SyntaxError in an imported module
//@@ module a.js
let x = ;
//@@ module main.js
import './a.js'; throw 'not run';
//@@ run main.js
//// an error while a module runs
//@@ module a.js
throw new RangeError('x');
//@@ module main.js
import './a.js'; throw 'not run';
//@@ run main.js
//// a module that threw stays broken
//@@ module a.js
throw 'thrown';
//@@ module main.js
try { import.meta } catch {} export {}; import './a.js';
//@@ run main.js
//// relative names
var log = [];
//@@ module lib/x/main.js
import '../a.js'; import './../../b.js'; import '../x/./c.js'; import 'lib/a.js';
//@@ module lib/a.js
log.push('lib/a');
//@@ module b.js
log.push('b');
//@@ module lib/x/c.js
log.push('c');
//@@ run lib/x/main.js
//@@
log.join()
//// climbing above the root
//@@ module lib/main.js
import '../../a.js';
//@@ module a.js
//@@ run lib/main.js
//// aliases do not apply to relative names
var log = [];
//@@ module npm/dep/index.js
log.push('dep');
//@@ module dep
log.push('own');
//@@ module main.js
import 'dep'; import './dep';
//@@ alias dep npm/dep/index.js
//@@ run main.js
//@@
log.join()
//// the shape of a namespace object
var log = [];
//@@ module a.js
export const b = 1, a = 2, B = 3, $ = 4; export { a as 'é', a as '\u{1F600}', a as '\uFF5E', a as '' }; export default 5;
//@@ module main.js
import * as ns from './a.js';
const d = Object.getOwnPropertyDescriptor(ns, 'a'), t = Object.getOwnPropertyDescriptor(ns, Symbol.toStringTag);
log.push(Reflect.ownKeys(ns).map(String).join(' '), JSON.stringify(d), JSON.stringify(t), Object.getPrototypeOf(ns), Object.isExtensible(ns), ns[9], ns['é']);
log.push(Object.prototype.toString.call(ns), Object.isFrozen(ns), Object.isSealed(ns), Object.keys(ns).length, JSON.stringify(ns), typeof ns);
for (const k in ns) log.push(k);
log.push(Reflect.defineProperty(ns, 'a', { value: 2 }), Reflect.defineProperty(ns, 'a', { value: 3 }), Reflect.defineProperty(ns, 'a', { value: 2, writable: true, enumerable: true, configurable: false }), Reflect.defineProperty(ns, 'zz', { value: 3 }), Reflect.defineProperty(ns, 'a', { configurable: true }), Reflect.defineProperty(ns, 'a', {}));
log.push(Reflect.setPrototypeOf(ns, null), Reflect.setPrototypeOf(ns, {}), Reflect.preventExtensions(ns), Reflect.deleteProperty(ns, 'a'), Reflect.deleteProperty(ns, 'zz'), Reflect.deleteProperty(ns, Symbol.toStringTag), Reflect.deleteProperty(ns, Symbol.iterator));
try { Object.freeze(ns) } catch (e) { log.push(e.name) } log.push(Object.seal(ns) === ns);
const o = Object.create(ns); log.push(o.a, 'a' in o, Reflect.set({}, 'a', 1, ns));
log.push({ ...ns }.B, Object.entries(ns).length, Object.assign({}, ns).$, new Proxy(ns, {}).a, Reflect.ownKeys(new Proxy(ns, {})).length);
//@@ run main.js
//@@
log.join()
//// a namespace that holds itself, and one passed on
var log = [];
//@@ module a.js
export * as self from './a.js'; import * as me from './a.js'; export { me }; export const x = 1;
//@@ module main.js
import { self, me } from './a.js'; import * as ns from './a.js'; log.push(self === ns, me === ns, ns.self.me.self.x, Object.keys(ns).join(' '));
//@@ run main.js
//@@
log.join()
//// names of default exports
var log = [];
//@@ module f.js
export default function () {}
//@@ module g.js
export default (class {});
//@@ module h.js
export default () => {};
//@@ module i.js
export default class { static name = 'own' }
//@@ module j.js
export default function named() { return named.name } named = 1;
//@@ module k.js
export default async function* () {}
//@@ module l.js
const o = {}; export default o.x = function () {};
//@@ module main.js
import f from './f.js'; import g from './g.js'; import h from './h.js'; import i from './i.js'; import j from './j.js'; import k from './k.js'; import l from './l.js';
log.push(f.name, g.name, h.name, i.name, j, k.name, l.name, f.toString());
//@@ run main.js
//@@
log.join('|')
//// hoisted default function
var log = [];
//@@ module a.js
import './b.js'; export default function () { return 'hoisted' }
//@@ module b.js
import f from './a.js'; log.push(f(), f.name);
//@@ run a.js
//@@
log.join()
//// export default is a value, export { x as default } is a binding
var log = [];
//@@ module a.js
let x = 1; export default x; export { x as y }; x = 2;
//@@ module main.js
import d, { y } from './a.js'; log.push(d, y);
//@@ run main.js
//@@
log.join()
//// closures over imports, in loops, classes, generators and eval
var log = [];
//@@ module a.js
export let n = 1; export const set = (v) => { n = v };
//@@ module main.js
import { n, set } from './a.js'; import * as ns from './a.js';
class K { f = n; static s = n; get g() { return n } m(a = n) { return a } } function* gen() { yield n; yield n }
const fs = []; for (let i = 0; i < 3; i++) fs.push(() => n * 10 + i);
const it = gen(), k = new K(); it.next(); set(5);
log.push(k.f, K.s, k.g, k.m(), it.next().value, fs.map((f) => f()).join(' '), eval('n + 1'), eval('(() => ns.n)()'), (0, eval)('typeof n'), `${n}`);
var { n: m, ...rest } = { n, z: 1 }; log.push(m, rest.z, { n }.n, [n].length, n?.toFixed(1));
//@@ run main.js
//@@
log.join()
//// eval in a module sees its variables and keeps its own
var log = [];
//@@ module main.js
let a = 1; const c = 2; var v = 3; function f() { return 4 }
eval('a = 10; var inner = 5; log.push(a, c, v, f(), typeof inner, this, inner)');
log.push(a, typeof inner); try { eval('c = 1') } catch (e) { log.push(e.name) }
for (const s of ['new.target', 'import.meta', 'import x from "y"', 'export {}', '(() => super.x)']) try { eval(s) } catch (e) { log.push(e.name) }
log.push(eval('var await = 1; await'));
//@@ run main.js
//@@
log.join()
//// modules and scripts share the globals
var log = [], shared = 1; let lex = 2;
//@@ module main.js
shared++; lex++; log.push(shared, lex, typeof Array); globalThis.made = 5; Array.prototype.extra = 1;
//@@ run main.js
//@@
log.push(shared, lex, made, [].extra); log.join()
//// declarations that clash: function twice
//@@ module main.js
function f() {} function f() {}
//@@ run main.js
//// declarations that clash: an import and a var
//@@ module main.js
import * as a from './main.js'; var a;
//@@ run main.js
//// declarations that clash: an import and a function
//@@ module main.js
import { a } from './main.js'; function a() {}
//@@ run main.js
//// declarations that clash: a var in a block and a let
//@@ module main.js
let a; { var a }
//@@ run main.js
//// an export of nothing
//@@ module main.js
export { a };
//@@ run main.js
//// an export of a global
//@@ module main.js
export { Array };
//@@ run main.js
//// an export declared later, and in a pattern
var log = [];
//@@ module a.js
export { x, y, z }; const { x, q: [y, ...z] } = { x: 1, q: [2, 3, 4] }; export const { w = 9 } = {}; export let u;
//@@ module main.js
import * as ns from './a.js'; log.push(JSON.stringify(ns), 'u' in ns, ns.u);
//@@ run main.js
//@@
log.join()
//// jobs run after the module, in order
var log = [];
//@@ module a.js
Promise.resolve().then(() => log.push('job a')); log.push('a');
//@@ module main.js
import './a.js'; Promise.resolve().then(() => log.push('job main')); log.push('main');
//@@ run main.js
//@@
log.join()
//// the empty module, and one with only a comment
var log = [];
//@@ module a.js
//@@ module b.js
// nothing <!-- here
//@@ module main.js
import * as a from './a.js'; import {} from './b.js'; log.push(Reflect.ownKeys(a).length);
//@@ run main.js
//@@
log.join()
//// HTML comments are no comments
//@@ module main.js
<!-- x
//@@ run main.js
//// await is reserved
//@@ module main.js
var await;
//@@ run main.js
//// a function of a module called long after
var log = [], later;
//@@ module a.js
let hidden = 0; later = () => ++hidden;
//@@ run a.js
//@@
later(); later(); log.push(later()); log.join()
