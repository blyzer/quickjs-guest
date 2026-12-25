//// super in an arrow called at once
class A { constructor(x) { this.a = x; } }
class B extends A { constructor() { (() => super(7))(); this.b = this.a + 1; } }
var b = new B(); [b.a, b.b, b instanceof B, b instanceof A].join()
//// super in an arrow: value of the call is the new this
class A { constructor() { this.t = 1; } }
class B extends A { constructor() { var r = (() => super())(); this.same = r === this; } }
new B().same
//// this before super in an arrow throws, after it works
class A {}
class B extends A { constructor() { var log = []; var get = () => this; try { get(); } catch (e) { log.push(e.name); } try { this; } catch (e) { log.push(e.name); } (() => { super(); })(); log.push(get() === this); this.log = log.join(); } }
new B().log
//// a second super runs the parent and then throws (arrow then plain)
var n = 0; class A { constructor() { n++; } }
class B extends A { constructor() { (() => super())(); try { super(); } catch (e) { this.e = e.name; } } }
var b = new B(); [n, b.e].join()
//// a second super runs the parent and then throws (plain then arrow)
var n = 0; class A { constructor() { n++; } }
class B extends A { constructor() { super(); try { (() => super())(); } catch (e) { this.e = e.name; } } }
var b = new B(); [n, b.e].join()
//// a second super runs the parent and then throws (arrow twice)
var n = 0; class A { constructor() { n++; } }
class B extends A { constructor() { var f = () => super(); var o = f(); try { f(); } catch (e) { this.e = e.name; } this.same = o === this; } }
var b = new B(); [n, b.e, b.same].join()
//// a second super does not run the fields again
var log = []; class A { constructor() { log.push('A'); } }
class B extends A { x = log.push('x'); constructor() { var f = () => super(); f(); try { f(); } catch (e) { log.push(e.name); } } }
new B(); log.join()
//// field initializers run after the bind and see this
class A { constructor() { this.a = 1; } }
class B extends A { f = this.a + 1; g = () => this.f; constructor() { (() => super())(); this.h = this.g(); } }
var b = new B(); [b.a, b.f, b.h].join()
//// private fields and methods are installed by an arrow's super
class A {} class B extends A { #p = 5; #m() { return this.#p * 2; } constructor() { (() => { super(); })(); this.r = this.#m(); } }
new B().r
//// nested arrows
class A { constructor(v) { this.v = v; } }
class B extends A { constructor() { (() => (() => (() => super('deep'))())())(); } }
new B().v
//// arrow kept and called after the constructor returned an object
var keep; class A { constructor() { this.made = 'yes'; } }
class B extends A { f = 'field'; constructor() { keep = () => super(); return {plain: 1}; } }
var o = new B(); var t = keep(); var r; try { keep(); r = 'no'; } catch (e) { r = e.name; }
[o.plain, o.made, t.made, t.f, t instanceof B, t !== o, r].join()
//// arrow kept and constructor returns nothing
var keep; class A {} class B extends A { constructor() { keep = () => super(); } }
var r; try { new B(); r = 'no'; } catch (e) { r = e.name; } [r, keep() instanceof B].join()
//// constructor returns undefined after an arrow's super
class A {} class B extends A { constructor() { (() => super())(); return undefined; } } new B() instanceof B
//// constructor returns a primitive after an arrow's super
class A {} class B extends A { constructor() { (() => super())(); return 1; } }
var r; try { new B(); r = 'no'; } catch (e) { r = e.name; } r
//// return from a nested block with captured variables
class A { constructor() { this.k = 3; } }
class B extends A { constructor() { (() => super())(); for (let i = 0; i < 3; i++) { let j = i; let f = () => j; if (f() === 1) { this.j = j; return; } } } }
var b = new B(); [b.k, b.j].join()
//// return through finally
class A { constructor() { this.k = 3; } }
class B extends A { constructor() { let s = () => super(); try { let q = 1; (() => q)(); return; } finally { s(); this.fin = 1; } } }
var b = new B(); [b.k, b.fin].join()
//// super in try, throw from the parent, then again
var n = 0; class A { constructor() { if (n++ === 0) throw new Error('first'); this.n = n; } }
class B extends A { constructor() { var s = () => super(); try { s(); } catch (e) { var m = e.message; s(); this.m = m; } } }
var b = new B(); [b.n, b.m].join()
//// super in a finally block
class A { constructor() { this.v = 1; } }
class B extends A { constructor() { try { try { throw 1; } finally { (() => super())(); } } catch (e) { this.e = e; } } }
var b = new B(); [b.v, b.e].join()
//// new.target reaches the parent
class A { constructor() { this.nt = new.target; } }
class B extends A { constructor() { (() => super())(); } } class C extends B {}
[new B().nt === B, new C().nt === C, new C() instanceof C].join()
//// new.target in an arrow
function F() { return (() => new.target)(); }
class K { constructor() { this.t = (() => () => new.target)()(); } }
[new K().t === K, F() === undefined, new F() instanceof Object].join()
//// new.target in an arrow default parameter and a method
var o = { m() { return (() => new.target)(); } };
function G(a = (() => new.target)()) { this.a = a; }
[o.m(), new G().a === G].join()
//// Reflect.construct passes new.target through
class A { constructor() { this.nt = new.target; } } class B extends A { constructor() { (() => super())(); } } class D {}
var o = Reflect.construct(B, [], D); [o.nt === D, o instanceof D, o instanceof B].join()
//// built-in parents take the prototype
class E2 extends Error { constructor(m) { (() => super(m))(); this.tag = 't'; } }
class L extends Array { constructor() { (() => super(3))(); } }
class M extends Map { constructor() { ((...a) => super(...a))([[1, 2]]); } }
var e = new E2('msg'), l = new L(), m = new M();
[e instanceof E2, e.message, e.tag, l.length, l instanceof L, m.get(1), m instanceof M].join()
//// bound and proxy parents
function P(a, b) { this.s = a + b; } var BP = P.bind(null, 'x'); BP.prototype = P.prototype;
class B extends BP { constructor() { (() => super('y'))(); } }
class C extends new Proxy(P, {}) { constructor() { (() => super(1, 2))(); } }
[new B().s, new C().s, new C() instanceof C].join()
//// spread arguments
class A { constructor(...a) { this.a = a.join('-'); } } class B extends A { constructor(...r) { (() => super(0, ...r, 9))(); } } new B(1, 2).a
//// arguments evaluated in order, the parent is read first
var log = []; class A { constructor() { log.push('A' + arguments.length); } } class A2 { constructor() { log.push('A2'); } }
class B extends A { constructor() { (() => super(log.push('x'), Object.setPrototypeOf(B, A2)))(); } }
new B(); log.join()
//// parent that is not a constructor: arguments run first
var log = []; class A {} class B extends A { constructor() { (() => super(log.push('arg')))(); } }
Object.setPrototypeOf(B, parseInt); try { new B(); } catch (e) { log.push(e.name); } Object.setPrototypeOf(B, null); try { new B(); } catch (e) { log.push(e.name); } log.join()
//// super.x and this in the same arrow
class A { constructor() { this.v = 2; } get dbl() { return this.v * 2; } m() { return 'm' + this.v; } }
class B extends A { constructor() { var f = () => { super(); return super.dbl + super.m(); }; this.r = f(); } get dbl() { return 'no'; } }
var r; try { r = new B().r; } catch (e) { r = e.name; } r
//// super.x before the arrow's super throws
class A { get k() { return 1; } } class B extends A { constructor() { try { (() => super.k)(); } catch (e) { var n = e.name; } (() => super())(); this.n = n; } } new B().n
//// recursion inside the parent's constructor
var depth = 0; class A { constructor() { if (depth++ < 3) this.child = new B(); this.d = depth; } }
class B extends A { f = depth; constructor() { (() => super())(); } }
var b = new B(), out = []; while (b) { out.push(b.d, b.f); b = b.child; } out.join()
//// a chain of classes, each with an arrow
class A { constructor(l) { this.l = l + 'A'; } } class B extends A { constructor(l) { ((x) => super(x + 'B'))(l); this.l += 'b'; } }
class C extends B { constructor(l) { const go = () => super(l + 'C'); go(); this.l += 'c'; } } new C('-').l
//// default parameter holds the arrow
class A { constructor() { this.v = 4; } } class B extends A { constructor(s = () => super(), t = s()) { this.same = t === this; } } var b = new B(); [b.v, b.same].join()
//// the arrow passed to another function
function twice(f) { var out = [f()]; try { f(); } catch (e) { out.push(e.name); } return out; }
class A { constructor() { this.v = 1; } } class B extends A { constructor() { var r = twice(() => super()); this.ok = r[0] === this; this.e = r[1]; } } var b = new B(); [b.v, b.ok, b.e].join()
//// arrow inside a loop with captured counter
class A { constructor(i) { this.i = i; } } class B extends A { constructor() { for (let i = 0; i < 3; i++) { let f = () => super(i); if (i == 2) f(); } this.j = this.i * 2; } } new B().j
//// a class in the constructor: super in its heritage and computed keys is the outer one
class A { constructor(v) { this.v = v; } get k() { return 'key' + this.v; } }
class B extends A { constructor() { var f = () => { class D extends (super(1), Object) { [super.k]() { return 'D'; } } return new D(); }; this.d = f(); } }
var b = new B(); [b.v, b.d.key1()].join()
//// super property in the computed key and heritage of a class in a method
class A { k() { return 'kk'; } P() { return class { p() { return 'P'; } }; } }
class B extends A { m() { class D extends super.P() { [super.k()]() { return super.p(); } } return new D().kk(); } } new B().m()
//// super property in an arrow in a nested class key
class A { k() { return 'kk'; } } class B extends A { m() { return new (class { [(() => super.k())()]() { return 1; } })().kk(); } } new B().m()
//// nested derived class with its own arrow
class A { constructor(v) { this.v = v; } }
class B extends A { constructor() { (() => super('outer'))(); class C extends A { constructor() { (() => super('inner'))(); } } this.c = new C(); } }
var b = new B(); [b.v, b.c.v].join()
//// arguments and rest inside the arrow
class A { constructor(...a) { this.a = a.join('+'); } } class B extends A { constructor() { (() => super(...arguments))(); } } new B(1, 2, 3).a
//// typeof this before the arrow's super
class A {} class B extends A { constructor() { var r; try { r = typeof this; } catch (e) { r = e.name; } (() => super())(); this.r = r; } } new B().r
//// conditional super in an arrow
class A { constructor() { this.v = 1; } } class B extends A { constructor(c) { if (c) (() => super())(); else super(); this.w = this.v + 1; } } [new B(true).w, new B(false).w].join()
//// parenthesised and comma forms
class A { constructor() { this.v = 1; } } class B extends A { constructor() { (() => (0, super()))(); } } new B().v
//// this in an arrow used as a default runs with this bound
function f(a = (() => this.q)()) { return a; } f.call({q: 5})
//// call without new still fails
class A {} class B extends A { constructor() { (() => super())(); } } var r; try { B(); r = 'no'; } catch (e) { r = e.name; } r
//// an async arrow calls super after an await
var log = []; class A { constructor(v) { this.v = v; } }
class B extends A { f = 'F'; constructor(o) { (async () => { await null; try { super(await 5); log.push(this.v, this.f, this instanceof B); super(6); } catch (e) { log.push(e.name); } })(); return o; } }
new B({}); log.push('sync');
//@@
log.join()
//// an async arrow calls super before its first await
var log = []; class A { constructor(v) { this.v = v; } }
class B extends A { constructor() { (async () => { super(5); await 1; log.push(this.v); })(); this.w = this.v; } }
log.push(new B().w);
//@@
log.join()
//// super in an arrow with a generator consumer
function* g(f) { yield f(); yield 2; } class A { constructor() { this.v = 1; } }
class B extends A { constructor() { var it = g(() => super()); it.next(); this.n = it.next().value; } } var b = new B(); [b.v, b.n].join()
//// super in the values and keys of a literal inside a method
var o = { __proto__: { k: 5 }, m() { return { a: super.k, ['b' + super.k]: () => super.k, ...{ c: super.k }, n() { return super.k; }, __proto__: { k: 7 } }; } }; var r = o.m(); [r.a, r.b5(), r.c, r.n()].join()
//// super in a nested literal that is never made
if (0) ({ m() { return { a: super.k }; } }); 1
//// super in a nested literal through eval
var o = { __proto__: { k: 5 }, m() { return { a: eval('super.k'), n() { return eval('super.k'); }, __proto__: { k: 7 } }; } }; var r = o.m(); [r.a, r.n()].join()
