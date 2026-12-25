//// header note
// `with`, compared with QuickJS: what a name means inside it, in what order the object is asked, and the
// places a name can be written.
//// reads, writes and names the object does not have
var o = { a: 1 }, b = 2, r = []; with (o) { r.push(a, b); a = 10; b = 20; c = 30; } [r, o.a, b, c, 'b' in o, 'c' in o].join()
//// compound, logical and update
var o = { a: 1, n: null, t: 0 }; with (o) { a += 5; a++; ++a; var p = a--; n ??= 'x'; t ||= 7; t &&= t + 1; a **= 2; } [o.a, p, o.n, o.t, typeof a].join()
//// update of outer names
var x = 1, o = {}; with (o) { x++; --x; x += 4; } [x, Object.keys(o).length].join()
//// var writes to the object when it has the name
var o = { x: 1 }; function f() { with (o) { var x = 2, y = 3; } return [typeof x, y]; } [f(), o.x, o.y].join()
//// destructuring and loop targets
var o = { a: 0, b: 0, k: 0, v: 0 }; var a = 'A', b = 'B', k, v; with (o) { [a, b] = [1, 2]; for (k in { z: 1 }) ; for (v of [9]) ; } [o.a, o.b, o.k, o.v, a, b, k, v].join()
//// var patterns and object patterns
var o = { p: 0, q: 0 }; with (o) { var { p, q } = { p: 4, q: 5 }; var [r] = [6]; } [o.p, o.q, r, p, q].join()
//// typeof and delete
var o = { a: 'x' }, r = []; with (o) { r.push(typeof a, typeof zz, delete a, typeof a, delete zz) } var g = 1; with (o) { r.push(delete g, g) } r.join()
//// calls take the object as this
var o = { v: 'o', f: function () { return this.v; } }; var v = 'global', g = function () { return typeof this.v; }; var r = []; with (o) { r.push(f(), (f)(), g(), f``, (0, f)()) } r.join()
//// methods of primitives
var r = []; with ('abc') { r.push(length, toUpperCase(), charAt(1)) } with (12.5) { r.push(toFixed(0)) } r.join()
//// null and undefined throw
var r = []; for (var t of [null, undefined]) { try { with (t) { } } catch (e) { r.push(e.name) } } r.join()
//// unscopables hide names
var o = { a: 'o', b: 'o', c: 'o' }; o[Symbol.unscopables] = { a: true, b: 0 }; var a = 'g', b = 'g'; var r; with (o) { r = [a, b, c] } r.join()
//// array methods are unscopable
var values = 'g', keys = 'g', map = 'g'; var r; with ([1]) { r = [values, keys, typeof map, length] } r.join()
//// the object is chosen before the right side
var o = { x: 1 }; var x = 'g'; with (o) { x = (delete o.x, 2); } [o.x, x].join()
//// deleted while reading, sloppy and strict
var r = []; var o = { x: 1, get [Symbol.unscopables]() { delete o.x; return null } }; var x = 'g'; with (o) { r.push(x) } var p = { y: 1, get [Symbol.unscopables]() { delete p.y; return null } }; with (p) { r.push((function () { 'use strict'; try { return y } catch (e) { return e.name } })()) } r.map(String).join()
//// strict assignment after the property is gone
var o = { x: 1 }, r = []; with (o) { (function () { 'use strict'; try { x = (delete o.x, 2) } catch (e) { r.push(e.name) } })() } [r, 'x' in o].join()
//// strict assignment to a read-only property
var o = Object.freeze({ x: 1 }), r = []; with (o) { x = 2; r.push(x); (function () { 'use strict'; try { x = 3 } catch (e) { r.push(e.name) } })() } r.join()
//// setters and getters run with the object
var o = { _v: 1, get v() { return this._v }, set v(n) { this._v = n + 1 } }; with (o) { v = 5; v += 1; } o._v
//// nested, inner first
var a = 'g', r = []; with ({ a: 'outer', b: 'ob' }) { with ({ a: 'inner' }) { r.push(a, b); b = 'n' } r.push(a, b) } r.join()
//// a declaration inside hides the object
var r = []; with ({ x: 'o', y: 'o' }) { let x = 'let'; const y = 'const'; r.push(x, y); { let z = 1; r.push(z) } try { throw 'c' } catch (x) { r.push(x, y) } } r.join()
//// closures keep the object
var o = { n: 1 }, get, set; with (o) { get = function () { return n }; set = (v) => { n = v }; } var n = 'g'; o.n = 5; var a = get(); set(8); delete o.n; [a, o.n, get()].join()
//// a function declared in the object's body
var o = { f: 'prop' }; function t() { with (o) { { function f() { return 'declared' } } } return typeof f; } [t(), o.f].join()
//// functions, parameters and arguments
function f(x, y) { var o = { x: 'ox', arguments: 'oa' }; with (o) { x = 'nx'; y = 'ny'; var a = arguments } return [x, y, o.x, a]; } f(1, 2).join()
//// arguments not on the object
function f() { with ({ z: 1 }) { return arguments.length + z } } f(1, 2, 3)
//// this is unchanged
var r = []; function f() { with ({ a: 1 }) { r.push(this.m) } } f.call({ m: 'me', a: 2 }); r.join()
//// break, continue, return and throw leave the scope
var x = 'g', r = []; for (var i = 0; i < 3; i++) { with ({ x: 'o' + i }) { if (i === 0) continue; if (i === 1) { r.push(x); break } } } r.push(x); function f() { with ({ x: 'ret' }) { return x } } r.push(f(), x); try { with ({ x: 't' }) { throw x } } catch (e) { r.push(e, x) } r.join()
//// generators keep the scope across yield
function* g(o) { with (o) { yield a; a++; yield a } yield typeof a } var o = { a: 1 }; var it = g(o); [it.next().value, it.next().value, it.next().value, o.a].join()
//// completion values
[eval('1; with ({}) { }'), eval('2; with ({}) { 3 }'), eval('L: with ({}) { 4; break L }'), eval('do { 5; with ({}) { break } } while (false)')].map(String).join()
//// eval inside with sees the object
var o = { a: 'o' }, a = 'g', r = []; with (o) { r.push(eval('a'), eval('a = "w"; a')); eval('var a = "v"'); r.push(a) } [r, o.a, a].join()
//// eval adds a var past the object
function f() { var o = { b: 'o' }; with (o) { eval('var b = 1; var c = 2') } return [o.b, typeof b, b, c]; } f().map(String).join()
//// a name eval added, looked up through a with
function f() { eval('var z = "added"'); var o = {}; var r = []; with (o) { r.push(z); z = 'set'; } r.push(z); with ({ z: 'obj' }) { r.push(z) } return r; } f().join()
//// eval found on the object
var r = []; with ({ eval: function (s) { return 'own ' + s } }) { r.push(eval('1')) } var x = 'g'; with ({ x: 'o' }) { r.push(eval('x')) } with ({ eval: eval, x: 'o2' }) { r.push(eval('x')) } r.join()
//// function made by Function has no with scope
var o = { q: 1 }; var r; with (o) { r = typeof Function('return typeof q')() ; r = Function('return typeof q')() } r
//// strict code refuses it
var r = []; try { eval('"use strict"; with ({}) {}') } catch (e) { r.push(e.name) } try { Function('"use strict"; with ({}) {}') } catch (e) { r.push(e.name) } r.join()
//// labels and loops inside
var o = { s: 0 }; with (o) { L: for (var i = 0; i < 100; i++) { if (i > 4) break L; s += i } } o.s
//// class inside with
var o = { v: 7 }; var r; with (o) { class A { m() { return v } static s = v } r = [new A().m(), A.s] } r.join()
//// async keeps the scope across await
var o = { a: 1 }, out = []; async function f() { with (o) { await null; a++; out.push(a) } } f(); out.push('first'); Promise.resolve().then(() => 0).then(() => 0).then(() => out.join() + ':' + o.a)
