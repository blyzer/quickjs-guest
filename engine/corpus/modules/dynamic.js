//// import() from a script and from a module
var log = [];
//@@ module lib/a.js
export const x = 1; export default 'd';
//@@ module lib/b.js
export const p = import('./a.js'); log.push('b');
//@@
import('./lib/a.js').then((ns) => log.push(ns.x, ns.default, Object.keys(ns).join(' '), String(ns)));
import('lib/b.js').then(async (ns) => { log.push((await ns.p) === await import('lib/a.js')) });
log.push('sync');
//@@
log.join()
//// what import() rejects with
var log = []; const fail = (n) => (e) => log.push(n + ':' + (e && e.name || e));
//@@ module throws.js
throw new RangeError('x');
//@@ module bad.js
let let;
//@@ module needs-bad.js
import './bad.js'; log.push('not run');
//@@ module needs-none.js
import './none.js';
//@@
import('./none.js').catch(fail(1)); import('./throws.js').catch(fail(2)); import('./bad.js').catch(fail(3));
import('./needs-bad.js').catch(fail(4)); import('./needs-none.js').catch(fail(5));
import('../x.js').catch(fail(7));
//@@
log.sort().join()
//// import() of a module that does not link
var log = [];
//@@ module a.js
export {}; log.push('not run');
//@@ module link.js
import { q } from './a.js';
//@@
import('./link.js').catch((e) => log.push(e.name));
//@@
log.join()
//// what import() rejects with, by operand
var log = []; const fail = (n) => (e) => log.push(n + ':' + (e && e.name || e));
//@@ module a.js
export const a = 1;
//@@
import({ toString() { throw 'ts' } }).catch(fail(1)); import(Symbol()).catch(fail(2)); import('./a.js', 1).catch(fail(3)); import('./a.js', null).catch(fail(4));
import('./a.js', { with: 1 }).catch(fail(5)); import('./a.js', { with: { type: 1 } }).catch(fail(6)); import('./a.js', { get with() { throw 'g' } }).catch(fail(7));
import('./a.js', { with: { get type() { throw 'h' } } }).catch(fail(8)); import('./a.js', undefined).then((n) => log.push('9' + n.a)); import('./a.js', {}).then((n) => log.push('A' + n.a));
import('./a.js', { with: {} }).then((n) => log.push('B' + n.a)); import(null).catch(fail('C')); import({ toString: () => './a.js' }).then((n) => log.push('D' + n.a));
import('./a.js', { with: undefined }).then((n) => log.push('E' + n.a)); import('./a.js', { with: Object.defineProperty({}, 'type', { value: 1 }) }).then((n) => log.push('F' + n.a));
try { import((() => { throw 'now' })()) } catch (e) { log.push(e) } try { import('./a.js', (() => { throw 'now2' })()) } catch (e) { log.push(e) }
//@@
log.sort().join()
//// each evaluation once, errors kept
var log = [], n = 0;
//@@ module a.js
globalThis.n++; throw globalThis.err = { e: 1 };
//@@
for (let i = 0; i < 3; i++) import('./a.js').catch((e) => log.push(e === err));
//@@
import('./a.js').catch((e) => log.push(e === err));
//@@
log.join() + n
//// import() relative to the module it is written in: in Function and eval too
var log = [];
//@@ module d/a.js
export const from = (n) => log.push('d' + n);
//@@ module a.js
export const from = (n) => log.push('root' + n);
//@@ module d/m.js
export const f = Function('return import("./a.js")'), g = eval('() => import("./a.js")'), h = (0, eval)('() => import("./a.js")');
export const later = () => new Function('return import("./a.js")');
//@@ run d/m.js
//@@
import('d/m.js').then(async (m) => { (await m.f()).from(1); (await m.g()).from(2); (await m.h()).from(3); (await m.later()()).from(4); (await import('./a.js')).from(5); });
//@@
log.join()
//// import.meta
var log = [];
//@@ module a.js
export const meta = import.meta, again = () => import.meta;
//@@ module main.js
import { meta, again } from './a.js';
log.push(meta === again(), meta !== import.meta, typeof import.meta, (() => import.meta)() === import.meta, Object.isExtensible(meta));
import.meta.x = 1; log.push(import.meta.x, delete import.meta.x, 'x' in import.meta);
for (const s of ['import.meta', '() => import.meta']) for (const f of [Function, eval]) try { f(s); log.push('ok') } catch (e) { log.push(e.name) }
//@@ run main.js
//@@
log.join()
//// import.meta in a script
import.meta
//// new import() and other shapes
var r = []; for (const s of ['new import("x")', 'import()', 'import("a", "b", "c")', 'import(...[])', 'import("a", )', 'import("a", {}, )', 'import("a").then', 'typeof import("a")', 'import', 'import.x', 'new (import("a"))', 'import("a")`x`', 'import("a") = 1', 'import("a")++', '[import("a")]', 'import.meta', 'imp\\u006frt("x")'])
  try { eval('(function () { ' + s + ' })'); r.push('ok') } catch (e) { r.push(e.name) } r.join()
//// a module whose namespace has then
var log = [];
//@@ module a.js
export function then(resolve) { log.push(arguments.length); resolve('mine') }
//@@
import('./a.js').then((v) => log.push(v));
//@@
log.join()
//// import() of a module while it runs
var log = [];
//@@ module a.js
import('./a.js').then((ns) => log.push(ns.x)); export let x = 1; log.push('a'); x = 2;
//@@ run a.js
//@@
log.join()
//// await import() inside try, loops and async functions
var log = [];
//@@ module a.js
export let n = 0; export const up = () => ++n;
//@@
(async () => { for (let i = 0; i < 3; i++) { const { up } = await import('./a.js'); up() } log.push((await import('./a.js')).n); try { await import('nope') } catch (e) { log.push(e instanceof TypeError) } finally { log.push('f') } })();
//@@
log.join()
//// Promise.all over imports
var log = [];
//@@ module a.js
export default 'a';
//@@ module b.js
export default 'b';
//@@
Promise.all(['./a.js', './b.js', './a.js'].map((s) => import(s))).then((all) => log.push(all.map((m) => m.default).join(''), all[0] === all[2]));
//@@
log.join()
//// JSON
var log = [];
//@@ module data.json
{ "a": [1, 2, { "b": null }], "c": "text" }
//@@ module n.json
12
//@@ module main.js
import data from './data.json' with { type: 'json' }; import * as ns from './data.json' with { type: "json" }; import n, { default as m } from './n.json' with { type: 'json', };
data.c = 'changed'; log.push(JSON.stringify(data), ns.default === data, Object.keys(ns).join(), n, m, Object.getPrototypeOf(data) === Object.prototype);
log.push((await import('./data.json', { with: { type: 'json' } })).default === data);
//@@ run main.js
//@@
log.join()
//// JSON without the attribute
//@@ module data.json
{}
//@@ module main.js
import './data.json';
//@@ run main.js
//// JavaScript with the attribute
//@@ module a.js
export default 1;
//@@ module main.js
import './a.js' with { type: 'json' };
//@@ run main.js
//// bad JSON
//@@ module data.json
{ a: 1 }
//@@ module main.js
import './data.json' with { type: 'json' };
//@@ run main.js
//// named import of JSON
//@@ module data.json
{ "a": 1 }
//@@ module main.js
import { a } from './data.json' with { type: 'json' };
//@@ run main.js
//// another attribute
//@@ module a.js
//@@ module main.js
import './a.js' with { kind: 'x' };
//@@ run main.js
//// another type
//@@ module a.js
//@@ module main.js
import './a.js' with { type: 'text' };
//@@ run main.js
//// attributes of import()
var log = []; const t = (p) => p.then((m) => log.push('ok' + m.default), (e) => log.push(e.name));
//@@ module data.json
7
//@@ module a.js
export default 8;
//@@
(async () => { await t(import('./data.json', { with: { type: 'json' } })); await t(import('./data.json')); await t(import('./a.js', { with: { type: 'json' } })); await t(import('./a.js', { with: { type: 'x' } })); await t(import('./a.js')) })();
//@@
log.join()
//// import() reads every attribute before it looks at one
var log = []; const say = (e) => log.push(e && e.name || e);
//@@ module a.js
export {}
//@@
(async () => {
  await import('a.js', { with: { a: 1, get b() { log.push('b read'); throw 'later' } } }).catch(say);
  await import('a.js', { with: { get a() { log.push('a'); return 1 }, get b() { log.push('b'); return 2 } } }).catch(say);
  await import('a.js', { with: { get a() { log.push('a'); return Symbol() }, get type() { log.push('type'); return 'json' } } }).catch(say);
  await import('a.js', { with: { get type() { log.push('type'); return {} }, get z() { throw 'z' } } }).catch(say);
  await import('none', { with: { a: undefined } }).catch(say);
  await import('a.js', { with: { a: 'x', get b() { log.push('b'); return 'y' }, get c() { throw 'c' } } }).catch(say);
  await import('a.js', { with: { a: 'x', get b() { log.push('b'); return 'y' } } }).catch(() => log.push('unknown'));
  await import('a.js', { with: { type: 'text', get b() { throw 'not the type' } } }).catch(say);
})();
//@@
log.join()
//// import() keeps the specifier and the type while attributes are read
var log = []; const junk = (n) => { let s = []; for (let i = 0; i < 50; i++) s.push('junk' + n + i); return s.join('') };
//@@ module data.json
7
//@@
(async () => {
  let n = 0;
  const specifier = { toString: () => ['da', 'ta.js', 'on'].join('') };
  const kind = () => ['js', 'on'].join('');
  const hidden = (o) => Object.defineProperty(o, 'later', { get() { junk(n++) }, enumerable: false });
  log.push((await import(specifier, { get with() { junk(n++); return { get type() { junk(n++); return kind() } } } })).default);
  log.push((await import(specifier, { with: hidden({ type: kind() }) })).default);
  log.push((await import(specifier, { with: new Proxy({ type: '', no: 1 }, {
    ownKeys() { return ['type', 'no'] },
    getOwnPropertyDescriptor(t, k) { junk(n++); return { value: t[k], enumerable: k !== 'no', configurable: true, writable: true } },
    get(t, k) { junk(n++); return kind() } }) })).default);
  const gone = { get a() { delete this['b' + 1]; delete this.c; junk(n++); return kind() }, ['b' + 1]: 2, get c() { log.push('no') }, get d() { junk(n++); throw 'd' } };
  await import(specifier, { with: gone }).catch((e) => log.push(e));
  await import(specifier, { with: { ['long name '.repeat(5) + n]: kind(), get x() { junk(n++); return 'x' } } }).catch(() => log.push('unknown'));
})();
//@@
log.join()
