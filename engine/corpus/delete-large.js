// Deleting from objects large enough to have an index: what is left, and in what order.
//// from the front
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
function sum(o) { var ks = Object.keys(o), h = 0; for (var i = 0; i < ks.length; i++) h = (h * 31 + ks[i].length * 7 + o[ks[i]]) % 1000003; return ks.length + ':' + ks[0] + ':' + ks[ks.length - 1] + ':' + h; }
var r = []; for (var i = 0; i < 300; i++) { delete o['k' + i]; if (i % 23 == 0) r.push(sum(o)); } r.join() + Object.keys(o).length
//// from the back
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
function sum(o) { var ks = Object.keys(o), h = 0; for (var i = 0; i < ks.length; i++) h = (h * 31 + ks[i].length * 7 + o[ks[i]]) % 1000003; return ks.length + ':' + ks[0] + ':' + ks[ks.length - 1] + ':' + h; }
var r = []; for (var i = 299; i >= 0; i--) { delete o['k' + i]; if (i % 23 == 0) r.push(sum(o)); } r.join()
//// from the middle
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
function sum(o) { var ks = Object.keys(o), h = 0; for (var i = 0; i < ks.length; i++) h = (h * 31 + ks[i].length * 7 + o[ks[i]]) % 1000003; return ks.length + ':' + ks[0] + ':' + ks[ks.length - 1] + ':' + h; }
var r = []; for (var i = 0; i < 149; i++) { delete o['k' + (150 + i)]; delete o['k' + (149 - i)]; if (i % 17 == 0) r.push(sum(o)); } r.join()
//// in no order
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
function sum(o) { var ks = Object.keys(o), h = 0; for (var i = 0; i < ks.length; i++) h = (h * 31 + ks[i].length * 7 + o[ks[i]]) % 1000003; return ks.length + ':' + ks[0] + ':' + ks[ks.length - 1] + ':' + h; }
var r = []; for (var i = 0; i < 299; i++) { delete o['k' + i * 7919 % 300]; if (i % 17 == 0) r.push(sum(o)); } r.join()
//// a key added again goes to the end
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
var r = []; for (var i = 0; i < 300; i += 7) { delete o['k' + i]; o['k' + i] = -i; } Object.keys(o).join() + JSON.stringify(o).length
//// add and delete in turn, one key
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
for (var i = 0; i < 2000; i++) { delete o.k5; if ('k5' in o || o.k5 !== undefined) throw i; o.k5 = i; } Object.keys(o).slice(-2).join() + o.k5 + o.k6 + o.k299
//// add new and delete old in turn
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
function sum(o) { var ks = Object.keys(o), h = 0; for (var i = 0; i < ks.length; i++) h = (h * 31 + ks[i].length * 7 + o[ks[i]]) % 1000003; return ks.length + ':' + ks[0] + ':' + ks[ks.length - 1] + ':' + h; }
for (var i = 0; i < 1500; i++) { delete o['k' + i]; o['k' + (i + 300)] = i; } sum(o)
//// delete until empty and fill again
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
function sum(o) { var ks = Object.keys(o), h = 0; for (var i = 0; i < ks.length; i++) h = (h * 31 + ks[i].length * 7 + o[ks[i]]) % 1000003; return ks.length + ':' + ks[0] + ':' + ks[ks.length - 1] + ':' + h; }
for (var i = 0; i < 300; i++) delete o['k' + i]; var e = JSON.stringify(o); for (var i = 299; i >= 0; i--) o['k' + i] = i; e + sum(o)
//// around the size of the index
var r = []; for (var n = 6; n < 40; n++) { var o = {}; for (var i = 0; i < n; i++) o['a' + i] = i; delete o.a3; delete o.a0; o.a3 = 'x'; for (var i = 4; i < n; i += 2) delete o['a' + i]; r.push(Object.entries(o).join('/')); } r.join('\n')
//// index keys
var o = {}; for (var i = 299; i >= 0; i--) { o[i] = i; o['s' + i] = i; } for (var i = 0; i < 300; i += 3) { delete o[i]; delete o['s' + (299 - i)]; } Object.keys(o).join()
//// symbols stay last
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
var s = Symbol('s'), t = Symbol('t'); o[s] = 1; o[t] = 2; for (var i = 0; i < 290; i++) delete o['k' + i]; delete o[s]; o[s] = 3; Reflect.ownKeys(o).map(String).join() + o[s] + o[t]
//// for-in deletes what it visits
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
var n = 0; for (var k in o) { n++; delete o[k]; } n + ':' + Object.keys(o).length
//// for-in deletes keys not visited yet
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
var seen = []; for (var k in o) { seen.push(k); for (var i = 1; i < 5; i++) delete o['k' + (+k.slice(1) + i)]; } seen.join() + Object.keys(o).length
//// for-in deletes and adds again
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
var seen = []; for (var k in o) { seen.push(k); if (k == 'k3') { for (var i = 4; i < 280; i++) delete o['k' + i]; o.k10 = 'again'; } } seen.filter(function (k) { return k != 'k10'; }).join() + Object.keys(o).slice(-1)
//// the global object
for (var i = 0; i < 300; i++) globalThis['g_' + i] = i; var r = [g_7, g_299]; for (var i = 0; i < 299; i++) { delete globalThis['g_' + i]; if (g_299 !== 299) throw i; } r.push(typeof g_7, typeof g_298, g_299, typeof Array, r.length); g_7 = 'new'; r.push(g_7, delete globalThis.g_7, typeof g_7); r.join()
//// a global read through a cached position
function get() { return g_b; } function set(v) { g_b = v; } var r = []; for (var i = 0; i < 100; i++) globalThis['g_x' + i] = i; globalThis.g_b = 1; r.push(get()); for (var i = 0; i < 100; i++) { delete globalThis['g_x' + i]; set(i); r.push(get()); } delete globalThis.g_b; try { get(); } catch (e) { r.push(e.name); } r.join()
//// Reflect.deleteProperty
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
Object.defineProperty(o, 'k9', {configurable: false}); var n = 0; for (var i = 0; i < 300; i++) if (Reflect.deleteProperty(o, 'k' + i)) n++; n + JSON.stringify(o) + Reflect.deleteProperty(o, 'nope')
//// strict delete of a fixed key
'use strict';
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
Object.defineProperty(o, 'k9', {configurable: false}); delete o.k8; try { delete o.k9; } catch (e) { e.name + Object.keys(o).length }
//// a reviver that drops keys
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
var p = JSON.parse(JSON.stringify(o), function (k, v) { return v % 5 ? undefined : v; }); JSON.stringify(p)
//// a reviver that deletes from its holder
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
var p = JSON.parse(JSON.stringify(o), function (k, v) { if (k == 'k2') for (var i = 3; i < 290; i++) delete this['k' + i]; return v; }); JSON.stringify(p)
//// Object.assign from an object with deleted keys
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
for (var i = 0; i < 140; i++) delete o['k' + 2 * i]; var t = Object.assign({z: 1}, o); var u = {...o}; Object.keys(t).join() + (JSON.stringify(u) == JSON.stringify(o))
//// Object.assign whose getter deletes from the source
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
Object.defineProperty(o, 'k1', {enumerable: true, configurable: true, get() { for (var i = 2; i < 295; i++) delete o['k' + i]; return 'g'; }}); JSON.stringify(Object.assign({}, o))
//// a proxy deletes from a large target
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
var p = new Proxy(o, {}); for (var i = 0; i < 295; i++) delete p['k' + i]; JSON.stringify(p) + Reflect.ownKeys(p)
//// flags and accessors after deletions
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
for (var i = 0; i < 100; i++) delete o['k' + i]; Object.defineProperty(o, 'k150', {enumerable: false}); Object.defineProperty(o, 'k151', {get() { return 'acc'; }}); for (var i = 100; i < 148; i++) delete o['k' + i]; [Object.keys(o).length, Object.keys(o).slice(0, 4), o.k150, o.k151, JSON.stringify(Object.getOwnPropertyDescriptor(o, 'k150'))].join()
//// freeze after deletions
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
for (var i = 0; i < 140; i++) delete o['k' + i]; Object.freeze(o); [Object.isFrozen(o), delete o.k200, delete o.k1, Reflect.set(o, 'k200', 1), o.k200, Object.keys(o).length].join()
//// a prototype that loses keys
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
var c = Object.create(o), r = []; function get() { return c.k200; } r.push(get(), get()); for (var i = 0; i < 200; i++) delete o['k' + i]; r.push(get()); delete o.k200; r.push(get()); o.k200 = 'new'; r.push(get()); r.join()
//// a sparse array
var a = []; a[1000000] = 'end'; for (var i = 0; i < 300; i++) a[i * 3] = i; for (var i = 0; i < 300; i += 2) delete a[i * 3]; Object.keys(a).join() + a.length
//// a large class instance with private names
class A { #p = 1; constructor() { for (var i = 0; i < 100; i++) this['k' + i] = i; } drop() { for (var i = 0; i < 98; i++) delete this['k' + i]; return this.#p++ + this.#p; } } var a = new A(); [a.drop(), a.drop(), JSON.stringify(a)].join()
//// collections while keys come and go
var o = {}; for (var i = 0; i < 300; i++) o['k' + i] = i;
function sum(o) { var ks = Object.keys(o), h = 0; for (var i = 0; i < ks.length; i++) h = (h * 31 + ks[i].length * 7 + o[ks[i]]) % 1000003; return ks.length + ':' + ks[0] + ':' + ks[ks.length - 1] + ':' + h; }
for (var i = 0; i < 20000; i++) { delete o['k' + i]; o['k' + (i + 300)] = [i].length; } sum(o)
//// many objects with one key each
var a = []; for (var i = 0; i < 2000; i++) { var o = {}; o['only' + i % 700] = i; a.push(o); } var n = 0; for (var i = 0; i < 2000; i++) n += a[i]['only' + i % 700] === i; n + JSON.stringify(a[1999])
