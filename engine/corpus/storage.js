// Lists that shrink a lot and grow again (arrays, the keys of objects, maps, registries, resizable
// buffers), and the order and flags of listed keys.
//// an array filled and emptied in every way, then used again
var r = []; for (var how of [a => a.length = 0, a => a.length = 3, a => { while (a.length) a.pop() }, a => { while (a.length > 2) a.shift() }, a => a.splice(0), a => a.splice(4, 290), a => Object.defineProperty(a, 'length', { value: 7 })]) { var a = []; for (var i = 0; i < 300; i++) a.push('v' + i); how(a); var before = a.join(); a.push('x', 'y'); a.unshift('w'); a[a.length + 3] = 'z'; r.push(before + '|' + a.length + '|' + a.join() + '|' + Object.keys(a).join()); } r.join('\n')
//// push and pop around every small size
var a = [], h = 0; for (var n = 1; n < 40; n++) { while (a.length < n) a.push(a.length); for (var i = 0; i < 9; i++) { h = (h * 31 + a.pop()) % 1000003; a.push(h); h = (h + a.length) % 1000003; } a.length = n >> 2; } h + ':' + a.join()
//// a stack that empties each time
var a = [], h = 0; for (var i = 0; i < 500; i++) { for (var j = 0; j < i % 7; j++) a.push(i * j); while (a.length) h = (h * 7 + a.pop()) % 1000003; } h
//// an accessor empties the dense part
var a = []; for (var i = 0; i < 200; i++) a.push(i); a.length = 100; Object.defineProperty(a, 1, { get() { return 'g' }, configurable: true, enumerable: true }); a.push('end'); a.length = 60; delete a[1]; a[1] = 'one'; Object.keys(a).length + a.join()
//// an object loses its keys and gets others
var r = []; for (var n of [3, 5, 8, 9, 12, 70, 300]) { var o = {}; for (var i = 0; i < n; i++) o['k' + i] = i; for (var i = 0; i < n; i++) if (i % 5 != 2) delete o['k' + i]; var left = Object.entries(o).join('/'); for (var i = 0; i < n; i++) delete o['k' + i]; for (var i = 0; i < n; i += 2) o['m' + i] = i; r.push(left + '|' + JSON.stringify(o)); } r.join('\n')
//// a map drained and filled while an iterator waits
var m = new Map; for (var i = 0; i < 300; i++) m.set(i, 'a' + i); var it = m.entries(); it.next(); for (var i = 0; i < 299; i++) m.delete(i); for (var i = 0; i < 2000; i++) { m.set('t', i); m.delete('t'); } for (var i = 400; i < 420; i++) m.set(i, i); m.size + [...it].join('/') + [...m.keys()].join()
//// a set cleared and filled
var s = new Set; for (var k = 0; k < 5; k++) { for (var i = 0; i < 200; i++) s.add(i * k); var n = s.size; s.clear(); s.add('only' + n); } [...s].join() + s.size
//// a resizable buffer
var b = new ArrayBuffer(2000, { maxByteLength: 3000 }), u = new Uint8Array(b); u.fill(7); b.resize(3); var x = u.join(); b.resize(9); x + '|' + u.join() + '|' + Object.keys(u).join()
//// short differences of long bigints
var a = 1n << 90000n, k = []; for (var i = 0; i < 50; i++) k.push(a + BigInt(i) - a, (a + BigInt(i)) % a, a / (a - 1n)); k.join()
//// the order of keys: indices, names, symbols
var s = Symbol('s'), t = Symbol('t'), o = { b: 1, [s]: 1, 10: 1, a: 1, 9: 1, '01': 1, [t]: 1, 4294967295: 1, 4294967294: 1, '-1': 1, 0: 1 }; [Reflect.ownKeys(o).map(String), Object.keys(o), Object.getOwnPropertyNames(o), Object.getOwnPropertySymbols(o).map(String), Object.keys({ ...o }), JSON.stringify(o)].join('\n')
//// keys of exotic objects
var s = Symbol('s'), r = []; for (var o of [[1, , 3], new String('abc'), new Uint8Array(3), new Array(3), function f(a) { }, (function () { return arguments })(1, 2)]) { o.zz = 1; o[s] = 2; if (!(o instanceof Uint8Array)) o[7] = 3; Object.defineProperty(o, 'hid', { value: 1 }); var fi = []; for (var k in o) fi.push(k); r.push([Reflect.ownKeys(o).map(String), Object.keys(o), Object.getOwnPropertySymbols(o).map(String), fi].join(' ; ')); } r.join('\n')
//// many keys in a random order, some hidden
var o = {}; for (var i = 0; i < 400; i++) { var k = i * 7919 % 401; if (k % 3) o[k] = i; else Object.defineProperty(o, (k % 2 ? 'n' : '') + k, { value: i, enumerable: k % 4 == 0, configurable: true }); } var fi = []; for (var k in o) fi.push(k); [Object.keys(o), Reflect.ownKeys(o), fi, Object.values(o), Object.keys(Object.assign({}, o))].join('\n')
//// frozen, sealed and neither, at several sizes
var r = []; for (var n of [0, 1, 20, 300]) for (var pre of ['k', '']) { var o = {}; for (var i = 0; i < n; i++) o[pre + i] = i; var q = [Object.isFrozen(o), Object.isSealed(o)]; Object.preventExtensions(o); q.push(Object.isFrozen(o), Object.isSealed(o)); Object.seal(o); q.push(Object.isFrozen(o), Object.isSealed(o)); Object.freeze(o); q.push(Object.isFrozen(o), Object.isSealed(o), Object.isFrozen(Object.freeze(o))); r.push(n + pre + q.map(Number).join('')); } r.join()
//// for-in with shadowed and hidden names on the chain
var p = {}, o = Object.create(p); for (var i = 0; i < 60; i++) { p['k' + i] = i; if (i % 2) Object.defineProperty(o, 'k' + i, { value: 1, enumerable: i % 3 == 0 }); } var r = []; for (var k in o) r.push(k); r.join()
//// an ownKeys trap checked against a frozen target
var o = {}; for (var i = 0; i < 100; i++) o['k' + i] = i; o[5] = 1; Object.freeze(o); var good = Reflect.ownKeys(o).reverse(); var r = []; for (var ks of [good, good.slice(1), good.concat('more'), good.concat('k7'), good.map(k => k == 'k9' ? 'k9x' : k)]) { try { r.push(Reflect.ownKeys(new Proxy(o, { ownKeys: () => ks })).join()) } catch (e) { r.push(e.name) } } r.join('\n')
//// an ownKeys trap checked against a target that lost its extensibility only
var o = Object.preventExtensions({ a: 1, b: 2, 3: 3 }), r = []; for (var ks of [['b', '3', 'a'], ['a', 'b'], ['a', 'b', '3', 'c'], ['a', 'b', '4']]) { try { r.push(Object.keys(new Proxy(o, { ownKeys: () => ks })).join()) } catch (e) { r.push(e.name) } } r.join('\n')
//// registered and unregistered many times
var t = {}, u = {}, f = new FinalizationRegistry(() => 0), r = []; for (var k = 0; k < 3; k++) { for (var i = 0; i < 200; i++) f.register(t, i, i % 50 ? t : u); r.push(f.unregister(t), f.unregister(t)); } r.push(f.unregister(u), f.unregister(u)); r.join()
//// frozen and sealed: arrays, typed arrays and String objects of every kind
var r = []; for (var mk of [() => [], () => [1], () => [, 1], () => [, ,], () => new Uint8Array(0), () => new Uint8Array(3), () => new Float64Array(new ArrayBuffer(16, { maxByteLength: 32 }), 0, 1), () => new String(''), () => new String('abc'), () => Object.assign(new String('abc'), { x: 1 }), () => (function () { return arguments })(1, 2), () => ({ 5: 1 })]) { for (var f of [Object.preventExtensions, Object.seal, Object.freeze]) { var o = mk(), e = ''; try { f(o) } catch (x) { e = x.name } r.push(e + Number(Object.isFrozen(o)) + Number(Object.isSealed(o)) + Number(Object.isExtensible(o))) } } r.join()
//// frozen: elements with attributes, in front of and behind a plain one
var r = []; for (var ks of [[0], [1], [0, 1], [0, 1, 2]]) { var a = [1, 2, 3]; for (var k of ks) Object.defineProperty(a, k, { writable: false, configurable: false }); Object.preventExtensions(a); r.push(Object.isFrozen(a), Object.isSealed(a)); Object.defineProperty(a, 'length', { writable: false }); r.push(Object.isFrozen(a), Object.isSealed(a)) } r.join()
//// frozen: a proxy of an array is asked for every key
var log = []; var p = new Proxy(Object.preventExtensions([1, 2]), { ownKeys(t) { log.push('keys'); return Reflect.ownKeys(t) }, getOwnPropertyDescriptor(t, k) { log.push(k); return Reflect.getOwnPropertyDescriptor(t, k) } }); [Object.isFrozen(p), log].join()
//// index keys that are properties: hidden and not, in everything that lists them
var o = { b: 1 }; for (var i = 0; i < 9; i++) Object.defineProperty(o, 4e9 + i * 7 % 9, { value: i, enumerable: i % 2 > 0 }); var { b, ...rest } = o, ks = []; for (var k in o) ks.push(k); JSON.stringify([Object.values(o), Object.entries(o), Object.assign({}, o), { ...o }, rest, ks, o, Object.keys(Object.getOwnPropertyDescriptors(o))])
//// an ownKeys trap checked against fixed and removable keys in turn
var t = {}; for (var i = 0; i < 12; i++) Object.defineProperty(t, i % 3 ? 'k' + i : i, { value: i, configurable: i % 2 > 0, enumerable: true }); var all = Reflect.ownKeys(t), r = []; for (var ext of [true, false]) { if (!ext) Object.preventExtensions(t); for (var j = -1; j < all.length; j++) { var ks = all.filter((_, i) => i !== j).reverse(); try { r.push(Reflect.ownKeys(new Proxy(t, { ownKeys: () => ks })).length) } catch (x) { r.push(x.name) } } } r.join()
