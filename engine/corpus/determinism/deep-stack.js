// The value stack as memory: both targets count the same, and stop at the same place.
//// functions with many locals, nested until the stack is full
var ps = []; for (var i = 0; i < 20000; i++) ps.push('p' + i); var f = Function(ps.join(), 'try { return p0(p0, p1) } catch (e) { return 1 }'); f(f)
//// the same with room for all of them
var ps = []; for (var i = 0; i < 200; i++) ps.push('p' + i); var f = Function(ps.join(), 'return p0 ? f(p0 - 1) : 1'); f(900)
//// a deep stack again and again, with collections between
var ps = []; for (var i = 0; i < 150; i++) ps.push('p' + i); var f = Function(ps.join(), 'return p0 ? f(p0 - 1) : 1'), k; for (var j = 0; j < 5; j++) { f(900); k = []; for (var i = 0; i < 20000; i++) k.push({ i }) } k.length
//// arguments of nested calls
var a = [], d = 0; for (var i = 0; i < 60000; i++) a.push(i); function f() { arguments; return d++ < 20 ? f.apply(null, a) : 1 } f()
//// bound functions and proxies with many arguments
var a = [], p = function () { return arguments.length }; for (var i = 0; i < 5000; i++) a.push(i); for (var i = 0; i < 10; i++) p = new Proxy(p.bind(null, ...a), {}); p()
//// generators with many locals, one inside the other
var ps = []; for (var i = 0; i < 1000; i++) ps.push('p' + i); var G = Object.getPrototypeOf(function* () {}).constructor; var g = G(ps.join(), 'if (p0 < 300) yield* p1(p0 + 1, p1); yield 1'); [...g(0, g)].length
//// a variable many scopes out, and a map as a queue
var r = Function('let z = 1; () => z; ' + '{ let a; () => a; '.repeat(200) + 'for (var i = 0; i < 100; i++) z = z + 1; return z;' + '}'.repeat(200))(); var m = new Map(); for (var i = 0; i < 5000; i++) m.set(i, i); for (var i = 0; i < 9000; i++) { var k = m.keys().next().value; m.delete(k); m.set(5000 + i, i) } [r, m.size].join()
//// the text of a deep result
var v = 1; for (var i = 0; i < 998; i++) v = i % 2 ? [v] : { v }; v
//// a result that is too deep
var v = 1; for (var i = 0; i < 1100; i++) v = i % 2 ? [v] : { v }; v
//// getters that recurse as deep as they can at the bottom of a deep result
var v = { get a() { var n = 0; (function f(x) { n++; return [x].map(f) })(1); return n }, get b() { return JSON.stringify(nest(900)).length }, get c() { var n = 0; try { new Proxy({}, { get(t, k, r) { n++; return r[k] } }).x } catch (e) { return [n, e.name] } } };
function nest(n) { for (var x = 1; n--;) x = { x }; return x }
Object.defineProperty(v, 'a', { get: (g => function () { try { return g.call(this) } catch (e) { return e.name } })(Object.getOwnPropertyDescriptor(v, 'a').get) });
for (var i = 0; i < 900; i++) v = i % 2 ? [v] : { v }; v
