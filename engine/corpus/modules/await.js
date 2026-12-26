//// top-level await
var log = [];
//@@ module a.js
log.push('a1'); export const x = await Promise.resolve(5); log.push('a2');
//@@ module main.js
import { x } from './a.js'; log.push('main', x); await null; log.push('end');
//@@ run main.js
//@@
log.join()
//// siblings run while one waits
var log = [];
//@@ module slow.js
log.push('slow1'); await 0; await 0; await 0; log.push('slow2');
//@@ module fast.js
log.push('fast1'); await 0; log.push('fast2');
//@@ module sync.js
log.push('sync');
//@@ module needs-slow.js
import './slow.js'; log.push('needs-slow');
//@@ module needs-fast.js
import './fast.js'; log.push('needs-fast');
//@@ module main.js
import './needs-slow.js'; import './sync.js'; import './needs-fast.js'; log.push('main');
//@@ run main.js
//@@
log.join()
//// ready modules go in the order they began to wait
var log = [];
//@@ module w.js
await 0; log.push('w');
//@@ module a.js
import './w.js'; log.push('a');
//@@ module b.js
import './w.js'; log.push('b'); await 0; log.push('b2');
//@@ module c.js
import './w.js'; import './a.js'; log.push('c');
//@@ module d.js
import './b.js'; import './w.js'; log.push('d');
//@@ module main.js
import './d.js'; import './c.js'; import './b.js'; import './a.js'; log.push('main');
//@@ run main.js
//@@
log.join()
//// a cycle with await
var log = [];
//@@ module a.js
import './b.js'; log.push('a'); await 0; log.push('a2');
//@@ module b.js
import './c.js'; import './a.js'; log.push('b'); await 0; log.push('b2');
//@@ module c.js
import './b.js'; log.push('c'); await 0; log.push('c2');
//@@ module d.js
import './c.js'; log.push('d');
//@@ module main.js
import './d.js'; import './a.js'; log.push('main');
//@@ run main.js
//@@
import('./b.js').then(() => log.push('again')); import('./d.js').then(() => log.push('d again'));
//@@
log.join()
//// a rejected await fails all that wait
var log = []; const t = (n) => (e) => log.push(n + String(e));
//@@ module bad.js
await 0; throw 'bad';
//@@ module mid.js
import './bad.js'; log.push('no');
//@@ module other.js
await 0; await 0; log.push('other');
//@@ module top.js
import './mid.js'; import './other.js'; log.push('no');
//@@
import('./top.js').then(t('then'), t('top ')); import('./bad.js').catch(t('bad ')); import('./mid.js').catch(t('mid ')); import('./other.js').then(() => log.push('other here'));
//@@
import('./mid.js').catch(t('later '));
//@@
log.sort().join()
//// the host sees the failure
//@@ module bad.js
await Promise.reject(new RangeError('x'));
//@@ module main.js
import './bad.js';
//@@ run main.js
//// a module that never gets on
//@@ module main.js
await new Promise(() => {});
//@@ run main.js
//// one that a job wakes
var log = [], wake;
//@@ module main.js
log.push('1'); await new Promise((r) => { wake = r; Promise.resolve().then(() => Promise.resolve().then(() => wake('up'))) }).then((v) => log.push(v)); log.push('2');
//@@ run main.js
//@@
log.join()
//// a module that waits for its own import
//@@ module main.js
await import('./main.js');
//@@ run main.js
//// await in every place
var log = [];
//@@ module main.js
const f = async () => 'f'; let { a = await 1, [await 'k']: k } = { k: await 2 }; for (let i = await 0; i < await 2; i += await 1) log.push(i);
for await (const x of [Promise.resolve('p'), 'q']) log.push(x); if (await true) log.push(a, k, `${await f()}`); try { await Promise.reject('r') } catch (e) { log.push(e) } finally { log.push(await 'fin') }
class C { static [await 'n'] = 3 } log.push(C.n, await new Promise((r) => r(4)), typeof await 5, -await 6, (await 7) ** 2); export default await 8; export const { z } = await { z: 9 }; label: { if (await 1) break label; log.push('no') }
switch (await 1) { case await 1: log.push('case') } log.push(this, (() => this)());
//@@ module m2.js
import d, { z } from './main.js'; log.push(d, z);
//@@ run m2.js
//@@
log.join()
//// for await alone makes a module wait
var log = [];
//@@ module a.js
for await (const x of [1]) log.push('a' + x);
//@@ module main.js
import './a.js'; log.push('main');
//@@ run main.js
//@@
log.join()
//// await is no name in a module
var log = [];
//@@ module main.js
for (const s of ['var await', 'await: 1', 'function await() {}', '(await) => 1', 'await 0', 'async () => await 0', 'function f() { await 0 }', 'x = { await }', 'x.await', '({ await: 1 })'])
  try { (0, eval)('"use strict"; ' + s); log.push('ok') } catch (e) { log.push(e.name) }
//@@ run main.js
//@@
log.join()
//// function in a module may not await
//@@ module main.js
function f() { await 0 }
//@@ run main.js
//// exports are set before those that wait go on
var log = [];
//@@ module a.js
export let v = 'early'; setLater(); await 0; v = 'late'; function setLater() { Promise.resolve().then(() => log.push(v)) }
//@@ module main.js
import { v } from './a.js'; log.push(v);
//@@ run main.js
//@@
log.join()
//// import() of one that waits, twice and from inside
var log = [];
//@@ module a.js
log.push('a'); await 0; await 0; export const x = 1; log.push('a2');
//@@ module b.js
const ns = await import('./a.js'); log.push('b' + ns.x);
//@@
Promise.all([import('./b.js'), import('./a.js'), import('./a.js')]).then((l) => log.push(l[1] === l[2], l[1].x)); 
//@@
log.join()
//// a sync module that throws after one that waits
var log = []; const t = (n) => (e) => log.push(n + String(e));
//@@ module w.js
await 0; log.push('w');
//@@ module s.js
import './w.js'; log.push('s'); throw 's threw';
//@@ module u.js
import './s.js'; log.push('no');
//@@ module v.js
import './w.js'; log.push('v');
//@@ module main.js
import './u.js'; import './v.js'; log.push('no');
//@@
import('./main.js').catch(t('main ')); import('./v.js').then(() => log.push('v here'));
//@@
log.join()
