//// header note
// super in object-literal methods, and assignment to super properties (plain, compound, logical,
// update and destructuring targets), compared with QuickJS.
//// object super: reads
var base = { x: 1, hi() { return 'base:' + this.name; } }; var o = { __proto__: base, name: 'o', m() { return super.x; }, hi() { return 'o>' + super.hi(); }, get g() { return super.x + 10; }, arrow() { return (() => super.x)(); }, ['c' + 1]() { return super.x; } }; [o.m(), o.hi(), o.g, o.arrow(), o.c1()].join()
//// object super: the prototype is read when super is used
var o = { m() { return super.y; } }; var a = o.m(); Object.setPrototypeOf(o, { y: 'late' }); [a, o.m()].join()
//// object super: nested literals and a method returning a literal
var o = { __proto__: { a: 'A' }, m() { return { __proto__: { a: 'inner' }, n() { return super.a; } }.n() + super.a; } }; o.m()
//// object super: computed
var o = { __proto__: { k: 'K' }, m() { return super['k'] + super['k'.toUpperCase().toLowerCase()]; } }; o.m()
//// object super: a null prototype
var o = { __proto__: null, m() { return super.x; } }; try { o.m(); } catch (e) { e.name }
//// object super: generators, async methods and setters
var base = { v: 'B' }; var o = { __proto__: base, *g() { yield super.v; }, async a() { return super.v; }, set s(x) { this.got = super.v + x; } }; o.s = 1; var r = [o.g().next().value, o.got]; o.a().then(function (v) { r.push(v); }); r.join()
//// object super: this is the receiver
var base = { who() { return this.id; } }; var o = { __proto__: base, id: 'me', m() { return super.who(); } }; var p = Object.create(o); p.id = 'child'; [o.m(), p.m()].join()
//// object super: a method taken out keeps its home
var base = { x: 'home' }; var o = { __proto__: base, m() { return super.x; } }; var other = { __proto__: { x: 'other' } }; other.m = o.m; other.m()
//// object super: a getter on the prototype sees this
var base = { get who() { return this.id; } }; var o = { __proto__: base, id: 'o', m() { return super.who; } }; var p = Object.create(o); p.id = 'p'; [o.m(), p.m()].join()
//// object super: a class inside a method
var o = { __proto__: { p: 'P' }, m() { return class { n() { return typeof super.n; } }; } }; typeof o.m()
//// object super: several literals in a loop
var out = []; for (var i = 0; i < 3; i++) { var o = { __proto__: { v: i }, m() { return super.v; } }; out.push(o.m()); } out.join()
//// object super: not allowed in a function property
try { new Function('return ({ f: function () { return super.x; } })'); 'ok' } catch (e) { e.name }
//// super set: a setter on the prototype
var base = { set v(x) { this._v = 'set:' + x; } }; var o = { __proto__: base, m() { super.v = 5; return this._v; } }; o.m()
//// super set: a new property lands on this
var base = {}; var o = { __proto__: base, n() { super.fresh = 7; return [Object.hasOwn(this, 'fresh'), this.fresh, 'fresh' in base].join(); } }; o.n()
//// super set: an own property of this is written
var base = { data: 1 }; var o = { __proto__: base, data: 10, m() { super.data = 5; return [this.data, base.data].join(); } }; o.m()
//// super set: compound
var base = { data: 1 }; var o = { __proto__: base, data: 10, m() { super.data += 5; super.data *= 2; return [this.data, base.data].join(); } }; o.m()
//// super set: update expressions
var base = { n: 3 }; var o = { __proto__: base, n: 10, m() { var a = super.n++; var b = ++super.n; var c = super.n--; var d = --super.n; return [a, b, c, d, this.n, base.n].join(); } }; o.m()
//// super set: logical assignment
var base = { a: 0, b: 1, c: null }; var o = { __proto__: base, m() { super.a ||= 9; super.b &&= 8; super.c ??= 7; super.d ??= 6; return [this.a, this.b, this.c, this.d, base.a, base.b, base.c].join(); } }; o.m()
//// super set: logical assignment that short circuits does not set
var l = []; var base = { get v() { l.push('get'); return 1; }, set v(x) { l.push('set'); } }; var o = { __proto__: base, m() { super.v ||= 2; super.v &&= 3; return l.join(); } }; o.m()
//// super set: computed key
var o = { __proto__: {}, m() { var k = 'kk'; super[k] = 3; super['k' + 'j'] += 1; return [this.kk, this.kj].join(); } }; o.m()
//// super set: the key is converted once
var n = 0; var key = { toString() { n++; return 'z'; } }; var o = { __proto__: {}, m() { super[key] = 1; super[key] += 1; return [this.z, n].join(); } }; o.m()
//// super set: evaluation order
var l = []; var o = { __proto__: { set x(v) { l.push('set ' + v); } }, m() { super[(l.push('key'), 'x')] = (l.push('value'), 1); return l.join(); } }; o.m()
//// super set: destructuring targets
var o = { __proto__: {}, m() { [super.d1, super.d2] = [1, 2]; ({a: super.o1, b: super['o2']} = {a: 8, b: 9}); for (super.f of [5]); return [this.d1, this.d2, this.o1, this.o2, this.f].join(); } }; o.m()
//// super set: strict refusal and sloppy silence
var frozen = Object.freeze({ ro: 1 }); var o = { __proto__: frozen, strict() { 'use strict'; try { super.ro = 2; } catch (e) { return e.name; } return 'no'; }, sloppy() { super.ro = 2; return this.ro; } }; [o.strict(), o.sloppy()].join()
//// super set: a null prototype
var o = { __proto__: null, m() { try { super.x = 1; } catch (e) { return e.name; } return 'no'; } }; o.m()
//// super set: classes, static and instance
class A { static s() { super.sv = 1; return this.sv; } m() { super.x = 2; return this.x; } } [A.s(), new A().m()].join()
//// super set: derived constructor before super()
var r = []; class A {} class B extends A { constructor() { try { super.x = 1; } catch (e) { r.push(e.name); } super(); super.y = 2; r.push(this.y); } } new B(); r.join()
//// super set: from an arrow
var o = { __proto__: {}, m() { var f = () => { super.q = 4; return super.q; }; return f() + ':' + this.q; } }; o.m()
//// super set: a setter that throws leaves the target alone
var o = { __proto__: { set x(v) { throw new Error('no'); } }, m() { try { super.x = 1; } catch (e) { return e.message + ':' + Object.hasOwn(this, 'x'); } } }; o.m()
//// super set: a read-only inherited data property
var base = Object.defineProperty({}, 'ro', { value: 1, writable: false }); var o = { __proto__: base, m() { 'use strict'; try { super.ro = 2; } catch (e) { return e.name + ':' + Object.hasOwn(this, 'ro'); } } }; o.m()
//// super set: an accessor on this stays an accessor
var o = { __proto__: {}, set acc(v) { this._a = v; }, get acc() { return this._a; }, m() { super.acc = 9; return Object.getOwnPropertyDescriptor(this, 'acc').set !== undefined; } }; o.m()
//// super set: a receiver that is an array
var arr = [1, 2]; var o = { __proto__: {}, m() { super[0] = 'x'; super.length = 1; return JSON.stringify(this); } }; o.m.call(arr)
