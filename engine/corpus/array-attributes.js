//// freeze and seal of arrays with holes, strings and objects made on the spot
var a = []; for (var i = 0; i < 12; i++) if (i % 5) a[i] = i % 2 ? { v: 'v' + i } : 's' + i; Object.freeze(a); var b = [['x' + 1], [2n ** 70n], , ['z']]; Object.seal(b); [a.length, a[1].v, a[4], 5 in a, Object.isFrozen(a), Object.isSealed(b), Object.isFrozen(b), b[0][0], String(b[1][0]), Object.keys(b).join(), Object.keys(a).join()]
//// the same through a proxy, with a trap and without
var log = []; var a = ['p' + 1, { q: 2 }, 3]; Object.freeze(new Proxy(a, {})); var b = ['r' + 1, { q: 3 }]; Object.seal(new Proxy(b, { defineProperty(t, k, d) { log.push(k + ':' + Object.keys(d).join('/')); return Reflect.defineProperty(t, k, d) } })); [Object.isFrozen(a), a[0], a[1].q, Object.isSealed(b), b[0], b[1].q, log.join()]
//// one element gets attributes, with a value that nothing else holds
var a = []; for (var i = 0; i < 70; i++) a.push({ n: 'n' + i }); Object.defineProperty(a, 3, { value: { n: 'new' + 3 }, writable: false }); Object.defineProperty(a, 7, { get() { return this[8].n + '!' }, configurable: true }); var d = Object.getOwnPropertyDescriptor(a, 3); [a[2].n, a[3].n, a[7], a[69].n, d.writable, d.enumerable, a.length]
//// defineProperties with values made by getters
var a = [1, 2, 3, 4]; Object.defineProperties(a, { 0: { get value() { return { m: 'm' + 0 } }, writable: false, enumerable: true }, 2: { get value() { return 'k' + 2 }, enumerable: false }, 3: { get get() { return () => 'g' + 3 } } }); [a[0].m, a[1], a[2], a[3], Object.keys(a).join(), JSON.stringify(Object.getOwnPropertyDescriptors(a))]
//// an accessor on an element, the old way
var a = [{ a: 1 }, 'b' + 1, 'c' + 2]; a.__defineGetter__(1, () => 'got' + a[2]); a.__defineSetter__(0, function (v) { this.w = v }); a[0] = 'w' + 1; [a[0], a[1], a[2], a.w, a.length]
//// jobs that run native code only
var p = Promise.resolve({ a: 'a' + 1, b: ['b'] }), out = []; for (var i = 0; i < 3; i++) p.finally(() => 0).then(Object.entries).then(JSON.stringify).then(out.push.bind(out)); Promise.all([p, 'x' + 1]).then(Object.values).then(r => out.push(r[1]));
//@@
out.sort().join()
