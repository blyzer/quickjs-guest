//// member on a defined base
var a = {b: 1}; a?.b
//// member on undefined and null
var u; var n = null; [u?.b, n?.b, typeof u?.b].join()
//// the whole chain stops, not only the first link
var u; [u?.b.c.d, u?.b.c(), u?.[0].x, u?.b[1](2)].join()
//// a link after the short-circuit is not evaluated
var log = []; function f() { log.push('f'); return 1; } var u; u?.b[f()]; u?.b(f()); log.join()
//// computed member
var a = [1, 2]; var u; [a?.[1], u?.[0], a?.['length']].join()
//// computed key is not evaluated when short-circuited
var log = []; var u; u?.[log.push('k')]; log.length
//// call
var o = {f: function () { return 7; }}; var u; [o.f?.(), o?.f(), u?.(), o.g?.()].join()
//// optional call keeps this
var o = {x: 5, f: function () { return this.x; }}; [o?.f(), o.f?.(), o?.['f'](), (o?.f)(), (o.f)?.()].join()
//// optional call of a plain function has undefined this
function f() { 'use strict'; return typeof this; } f?.()
//// call on a missing method stops the chain
var o = {}; o.f?.(1).x.y
//// a non-function callee throws
var o = {f: 1}; try { o.f?.(); 'no' } catch (e) { e.name }
//// a null callee under ?. is skipped, a non-nullish non-callable throws
var o = {f: 0}; try { o.f?.() } catch (e) { e.name }
//// arguments are not evaluated when the call is skipped
var n = 0; var o = {}; o.f?.(n++); n
//// spread arguments in an optional call
var f = function () { return arguments.length; }; [f?.(...[1, 2, 3]), (void 0)?.(...[1])].join()
//// delete with a chain
var o = {a: {b: 1}}; var r = [delete o?.a.b, 'b' in o.a, delete o.x?.y, delete o?.zz]; r.join()
//// delete on a null base is true and does nothing
var n = null; delete n?.x
//// delete with an index
var o = [1, 2]; [delete o?.[0], o[0], delete o?.[5]].join()
//// parenthesized chain does not short-circuit the rest
var u; try { (u?.a).b; 'no' } catch (e) { e.name }
//// parenthesized chain followed by call keeps this
var a = {b() { return this === a; }}; [(a?.b)(), (a.b)?.(), (a?.['b'])()].join()
//// parenthesized chain on undefined then call throws
var u; try { (u?.b)(); 'no' } catch (e) { e.name }
//// nested chains
var a = {b: {c: {d: 4}}}; var u; [a?.b?.c?.d, a?.x?.c?.d, a?.b?.x?.d, u?.a?.b].join()
//// chain after a call result
function f() { return null; } [f()?.x, f()?.x.y.z, f()?.[0]].join()
//// chain in the base of the chain
var a = {b: null}; [a?.b?.c, a.b?.c.d].join()
//// optional chain as a template substitution and argument
var a = {b: 2}; var u; `${a?.b}-${u?.b}` + [a?.b].join() + String(u?.b)
//// short circuit inside a longer expression
var u; [u?.a + 1, 1 + (u?.a ?? 5), !u?.a, typeof u?.a, void u?.a].join()
//// logical and coalesce around chains
var u, a = {b: 0}; [u?.a ?? 'd', a?.b ?? 'd', a?.b || 'e', u?.a && 'x'].join()
//// the ternary is not confused with ?.
var a = 1; [a?.5:2, a ?.5:1, true?.5:1].join()
//// ?. followed by digit inside a ternary with a member
var o = {x: 1}; var r = true?.5:o; r
//// a getter runs once
var n = 0; var o = {get g() { n++; return {h: 1}; }}; [o?.g.h, o?.g?.h, n].join()
//// receiver of the getter on an optional member
var o = {get g() { return this === o; }}; o?.g
//// optional chaining on strings and numbers
['abc'?.length, (5)?.toFixed(1), 'x'?.[0]].join()
//// optional chain over a primitive null prototype object
var o = Object.create(null); o.a = 1; [o?.a, o?.b?.c].join()
//// long chain
var o = {a: {b: {c: {d: {e: 'deep'}}}}}; [o?.a?.b?.c?.d?.e, o?.a?.x?.c?.d?.e].join()
//// optional private names
class C { #p = 3; static g(o) { return o?.#p; } static h(o) { return o?.#p?.toString(); } } [C.g(new C), C.g(undefined), C.h(null), C.h(new C)].join()
//// optional call of a private method
class C { #m() { return this === c; } static t(o) { return o?.#m(); } } var c = new C; [C.t(c), C.t(null)].join()
//// super in a method with optional call
class A { f() { return 1; } } class B extends A { g() { return super.f?.(); } h() { return super.nope?.(); } } var b = new B; [b.g(), b.h()].join()
//// optional chain in a default parameter and a destructuring default
function f(a, b = a?.x) { return b; } var {y = null?.z} = {}; [f({x: 3}), f(), y].join()
//// optional chain in a closure
var o = {x: 1}; var f = () => o?.x; var g = () => null?.x; [f(), g()].join()
//// optional chain in a loop condition and a switch
var o = null; var i = 0; while (o?.next) i++; switch (o?.k) { case undefined: i = 9; } i
//// optional call result used as a this-less call
var o = {f() { return function () { return typeof this; }; }}; var r = o?.f()?.(); r
//// new on a chain result is fine
var o = {C: function () { this.v = 1; }}; var x = new (o?.C)(); x.v
//// the chain does not catch errors from the callee itself
var o = {f() { throw new TypeError('boom'); }}; try { o?.f() } catch (e) { e.message }
//// the chain evaluates the base once
var n = 0; function b() { n++; return {x: 1}; } [b()?.x, n].join()
//// the callee is read once
var n = 0; var o = {get f() { n++; return function () { return 1; }; }}; [o.f?.(), n].join()
//// the receiver is evaluated once with an optional call
var n = 0; function b() { n++; return {f() { return 2; }}; } [b().f?.(), n].join()
//// short-circuit leaves the stack balanced in a call argument list
function f() { return [].slice.call(arguments).join('|'); } var u; f(1, u?.a.b, 2, u?.[0](), 3)
//// short-circuit leaves the stack balanced in an array and object literal
var u; JSON.stringify([1, u?.a.b, 2, {k: u?.x.y, j: 1}])
//// short-circuit inside a template and a compound assignment
var u; var s = 'a'; s += u?.x.y; s += `${u?.x.y}`; s
//// chain over a getter that throws is not caught
var o = {get g() { throw new RangeError('r'); }}; try { o?.g } catch (e) { e.name }
//// chains in a generator and across yield
function* g(o) { var a = o?.x; var b = yield a; return o?.y + b; } var it = g({x: 1, y: 2}); [it.next().value, it.next(10).value].join()
//// chains with await
var r = []; async function f(o) { return (await o)?.x; } f(null).then(function (v) { r.push(v); }); f({x: 2}).then(function (v) { r.push(v); }); r
//// optional call on a bound and on a class constructor
class C {} try { C?.(); } catch (e) { e.name }
//// Function.prototype.call through a chain
var o = {f() { return this.v; }}; o.f?.call({v: 6})
//// an optional chain as an argument to new
var o = {C: function (x) { this.x = x; }}; var u; new o.C(u?.a).x
//// optional chain with a line break
var a = {b: {c: 1}}; a
  ?.b
  ?.c
//// property names that are keywords
var o = {if: 1, class: 2, new: 3}; [o?.if, o?.class, o?.new].join()
//// optional chain in a for-of and spread
var o = {a: [1, 2]}; var u; var r = []; for (var x of o?.a) r.push(x); [...(u?.a ?? [9])].concat(r).join()
//// assignment to a member of a parenthesized chain
var o = {a: {}}; (o?.a).b = 5; (o?.a).b += 2; (o?.a).c = 1; [o.a.b, o.a.c, delete (o?.a).c, 'c' in o.a].join()
//// update of a member of a parenthesized chain
var o = {a: {n: 1}}; (o?.a).n++; ++(o?.a).n; o.a.n
//// parenthesized chain on a null base then a member assignment throws
var u; try { (u?.a).b = 1; 'no' } catch (e) { e.name }
//// delete of a parenthesized chain
var o = {a: 1}; var u; [delete (o?.a), 'a' in o, delete (u?.a)].join()
//// yield inside the arguments of an optional call
function* g(o) { return o?.f(yield 1, yield 2); } var it = g({f(a, b) { return a + b; }}); it.next(); it.next(10); it.next(20).value
//// yield in the index of an optional member
function* g(o) { return o?.[yield 'k']; } var it = g({z: 9}); it.next(); it.next('z').value
//// a short circuit skips the yield
function* g(o) { var r = o?.f(yield 1); return r; } var it = g(null); var n = it.next(); [n.done, n.value].join()
//// await inside an optional call's arguments
var r = []; async function f(o) { r.push(o?.f(await 3)); } f({f(x) { return x * 2; }}); r
//// optional chain across a try and finally
function f(o) { try { return o?.a.b; } finally { f.x = 1; } } [f(null), f({a: {b: 4}}), f.x].join()
//// optional call with a method that returns another chain base
var o = {m() { return {k: () => 'k'}; }}; [o?.m().k?.(), o.m?.()?.k(), o?.m()?.z?.()].join()
//// short circuit in the middle of a long mixed chain
var o = {a: {b: [{c: null}]}}; [o?.a.b[0].c?.d.e(), o?.a.b[1]?.c.d, o.a?.b?.[0]?.c?.[0]].join()
//// garbage collection while a chain holds values on the stack
var junk = []; var o = {get a() { for (var i = 0; i < 3000; i++) junk.push({i: i, t: 'x' + i}); junk = []; return {b: {c: 'ok'}}; }}; [o?.a?.b?.c, o?.a.b.c].join()
//// garbage collection inside an optional call's arguments
var junk = []; function mk() { for (var i = 0; i < 2000; i++) junk.push([i, 'y' + i]); junk = []; return 'arg'; } var o = {f(a, b) { return a + b; }}; [o?.f(mk(), mk()), o.g?.(mk())].join()
//// the receiver survives a collection between the callee read and the call
var junk = []; var o = {tag: 't', f(x) { return this.tag + x; }}; function arg() { for (var i = 0; i < 3000; i++) junk.push({i: i}); junk = []; return 1; } o?.f(arg()) + o.f?.(arg())
//// an optional chain as a for-in subject and in a conditional
var o = {a: {x: 1, y: 2}}; var u; var r = []; for (var k in o?.a) r.push(k); for (var k in u?.a) r.push('never'); r.join()
//// an optional chain in a switch case and a comma sequence
var o = {k: 2}; var r; switch (2) { case o?.k: r = 'hit'; break; default: r = 'miss'; } [r, (o?.k, 5)].join()
//// a very short call through undefined
var u; [u?.(), u?.(1, 2), u?.[0], (u)?.x].join()
//// optional call in a constructor and in a field initializer
class C { f = this.g?.() ?? 'none'; g() { return 'g'; } } class D { f = this.g?.() ?? 'none'; } [new C().f, new D().f].join()
//// optional chaining in static blocks and computed keys
class C { static { C.v = C.w?.x; } static ['a' + 1] = C.z?.q; } [C.v, C.a1].join()
//// optional chaining with strings that look like numbers
var o = {'1': 'one', a: 1}; [o?.[1], o?.['1'], o?.[0 + 1]].join()
//// optional chain in a label and loop with continue
var o = {n: 3}; var c = 0; outer: for (var i = 0; i < 5; i++) { if (i > (o?.n ?? 0)) continue outer; c++; } c
//// tagged template as the object of a chain is a normal call
function t(s) { return {k: s[0]}; } [t`z`?.k, t`z`.k].join()
//// the property named like a keyword after ?.
var o = {delete: 1, in: 2, typeof: 3, void: 4, return: 5, function: 6}; [o?.delete, o?.in, o?.typeof, o?.void, o?.return, o?.function].join()
//// optional chain used as the callee of a spread call
function f() { return arguments.length; } var o = {f}; [o?.f(...[1, 2]), o.f?.(...[1, 2, 3]), o.g?.(...[1])].join()
//// a getter on the prototype with the chain base as the receiver
var p = {get w() { return this.n; }}; var o = Object.create(p); o.n = 8; var u; [o?.w, u?.w].join()
//// a parenthesized chain under an optional call keeps this
var a = {b() { return this._b; }, _b: {c: 42}}; [a?.b().c, (a?.b)().c, a.b?.().c, (a.b)?.().c, a?.b?.().c, (a?.b)?.().c].join()
//// a parenthesized chain under an optional call, short-circuited and not
var a = {b() { return this === a; }}; var u; [(a?.b)?.(), (u?.b)?.(), (a?.['b'])?.(), (u?.['b'])?.(), ((a?.b))?.()].join()
//// nested parenthesized chains as callees
var a = {b: {c() { return this === a.b; }}}; [(a?.b?.c)(), (a?.b?.c)?.(), ((a?.b)?.c)?.(), (a?.b).c?.()].join()
//// a parenthesized chain callee that is not a member
var f = function () { return typeof this; }; var o = {f: f}; var u; [(o?.f)?.(), (u?.f)?.()].join()
