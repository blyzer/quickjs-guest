//// declaration, methods, getter, static
class A { constructor(x) { this.x = x; } get dbl() { return this.x * 2; } static make(v) { return new A(v); } m() { return 'A.m' + this.x; } }
[A.make(5).x, new A(4).dbl, new A(1).m(), typeof A, A.name, A.length, Object.getPrototypeOf(A) === Function.prototype].join()
//// inheritance and super calls
class A { constructor(x) { this.x = x; } m() { return 'A' + this.x; } }
class B extends A { constructor(x, y) { super(x); this.y = y; } m() { return 'B>' + super.m(); } }
var b = new B(3, 4); [b.x, b.y, b.m(), b instanceof A, b instanceof B, Object.getPrototypeOf(B) === A, Object.getPrototypeOf(B.prototype) === A.prototype].join()
//// default derived constructor forwards all arguments
class A { constructor(a, b, c) { this.v = [a, b, c].join('-'); } }
class B extends A {}
class C extends B {}
[new C(1, 2, 3).v, B.length, C.length].join()
//// class expression names
var C1 = class {}; var C2 = class Named {}; var o = { K: class {} };
[C1.name, C2.name, o.K.name, (class {}).name, typeof Named].join()
//// class name binding inside is const
class A { static f() { try { A = 1; return 'assigned'; } catch (e) { return e.name; } } }
var r = A.f(); A = 5; [r, A].join()
//// class declaration is in TDZ before its definition
var r; try { new K(); r = 'no'; } catch (e) { r = e.name; } class K {} r
//// class name in TDZ during heritage
var r; try { class Q extends Q {} ; r = 'no'; } catch (e) { r = e.name; } r
//// call without new
class A {} var r; try { A(); r = 'no'; } catch (e) { r = e.name; } r
//// methods are not enumerable and not constructors
class A { m() {} static s() {} } var r;
try { new (new A().m)(); r = 'no'; } catch (e) { r = e.name; }
[Object.keys(A.prototype).length, Object.keys(A).length, Object.getOwnPropertyNames(A.prototype).join(), r].join()
//// prototype property attributes
class A {} var d = Object.getOwnPropertyDescriptor(A, 'prototype'), c = Object.getOwnPropertyDescriptor(A.prototype, 'constructor');
[d.writable, d.enumerable, d.configurable, c.writable, c.enumerable, c.configurable, c.value === A].join()
//// accessors: getter and setter, static, merged
class A { get v() { return this._v; } set v(x) { this._v = x * 2; } static get s() { return 's'; } }
var a = new A(); a.v = 4; var d = Object.getOwnPropertyDescriptor(A.prototype, 'v');
[a.v, A.s, typeof d.get, typeof d.set, d.enumerable, d.configurable, d.get.name, d.set.name].join()
//// computed keys, symbols
var k = 'dyn'; var s = Symbol('q');
class A { [k + 1]() { return 1; } static [k + 2]() { return 2; } get [k + 3]() { return 3; } [s]() { return 4; } }
var a = new A(); [a.dyn1(), A.dyn2(), a.dyn3, a[s](), A.prototype.dyn1.name, A.prototype[s].name].join()
//// computed key order and single evaluation
var log = []; function key(n) { log.push(n); return n; }
class A { [key('a')]() {} static [key('b')]() {} [key('c')] = 1; static [key('d')] = 2; }
log.join()
//// instance fields
class A { x = 1; y = this.x + 1; ['z'] = 3; f = () => this.x; }
var a = new A(); [a.x, a.y, a.z, a.f(), Object.keys(a).join()].join()
//// field without initializer, and static fields
class A { u; static s = 5; static t = A.s + 1; }
var a = new A(); [Object.keys(a).join(), 'u' in a, a.u, A.s, A.t].join()
//// fields run before the constructor body in a base class and after super in a derived one
var log = [];
class A { a = log.push('A.field'); constructor() { log.push('A.ctor'); } }
class B extends A { b = log.push('B.field'); constructor() { log.push('B.pre'); super(); log.push('B.post'); } }
new B(); log.join()
//// field functions get names
class A { f = function () {}; g = () => {}; static h = function () {}; ['c' + 1] = function () {}; }
var a = new A(); [a.f.name, a.g.name, A.h.name, a.c1.name].join()
//// field define semantics, not set
class P { set x(v) { throw new Error('setter ran'); } }
class A extends P { x = 1; }
var a = new A(); [Object.getOwnPropertyDescriptor(a, 'x').value, Object.getOwnPropertyDescriptor(a, 'x').enumerable].join()
//// this in static field initializer and static members
class A { static a = this; static b = () => this; static m() { return this; } }
[A.a === A, A.b() === A, A.m() === A].join()
//// extends null
class A extends null { } var r; try { new A(); r = 'no'; } catch (e) { r = e.name; }
[r, Object.getPrototypeOf(A.prototype), Object.getPrototypeOf(A) === Function.prototype].join()
//// extends a non-constructor
var r1, r2, r3; try { class A extends 1 {} } catch (e) { r1 = e.name; }
try { class A extends (() => {}) {} } catch (e) { r2 = e.name; }
function F() {} F.prototype = 3; try { class A extends F {} } catch (e) { r3 = e.name; }
[r1, r2, r3].join()
//// extends a plain function
function F(x) { this.f = x; } F.prototype.hi = function () { return 'hi' + this.f; };
class A extends F { constructor() { super(7); } } var a = new A(); [a.f, a.hi(), a instanceof F].join()
//// extends builtins: Array, Object, Number, String
class A extends Array { sum() { var t = 0; for (var i = 0; i < this.length; i++) t += this[i]; return t; } }
var a = new A(); a.push(1, 2, 3); class N extends Number {} class S extends String {} class O extends Object {}
[a.sum(), a.length, a instanceof Array, Array.isArray(a), new N(5) + 1, new S('ab').length, new N(1) instanceof N, new O() instanceof O].join()
//// species-free array subclass methods keep the subclass prototype for constructed values
class A extends Array {} var a = new A(3); [a.length, Object.getPrototypeOf(a) === A.prototype].join()
//// this before super and returning without super
class A {} var r1, r2, r3;
class B extends A { constructor() { this.x = 1; super(); } } try { new B(); } catch (e) { r1 = e.name; }
class C extends A { constructor() { } } try { new C(); } catch (e) { r2 = e.name; }
class D extends A { constructor() { super(); super(); } } try { new D(); } catch (e) { r3 = e.name; }
[r1, r2, r3].join()
//// derived constructor return values
class A {} var o = { z: 1 };
class B extends A { constructor() { return o; } } class C extends A { constructor() { super(); return undefined; } }
class D extends A { constructor() { super(); return 1; } } var r;
try { new D(); } catch (e) { r = e.name; }
[new B() === o, new C() instanceof C, r].join()
//// base constructor return values
var o = { z: 1 }; class A { constructor() { return o; } } class B { constructor() { return 1; } }
[new A() === o, new B() instanceof B].join()
//// new.target
var seen = [];
function F() { seen.push(new.target === F); } new F(); F();
class A { constructor() { seen.push(new.target === A, new.target === B); } } class B extends A {} new A(); new B();
seen.join()
//// new.target is undefined in a plain call
function f() { return new.target; } [f(), typeof new f()].join()
//// super property get with getters and this
class A { get v() { return this.n; } static s() { return 'A.s'; } m() { return 'A.m'; } }
class B extends A { constructor() { super(); this.n = 9; } get v() { return super.v + 1; } static s() { return super.s() + '>B.s'; } m() { return super['m']() + '>B'; } }
var b = new B(); [b.v, B.s(), b.m()].join()
//// super in arrow functions inside methods
class A { m() { return 'A.m'; } } class B extends A { m() { var f = () => super.m(); return f() + '>B'; } }
new B().m()
//// this and super call from arrow in derived constructor
class A { constructor() { this.t = 'A'; } } class B extends A { constructor() { var f = () => this; super(); this.u = f() === this; } }
var b = new B(); [b.t, b.u].join()
//// arrow before super returns reads this too early
class A {} class B extends A { constructor() { var f = () => this; var r; try { f(); r = 'no'; } catch (e) { r = e.name; } super(); this.r = r; } }
new B().r
//// super call with spread
class A { constructor(...r) { this.a = r.length; } }
class B extends A { constructor(...xs) { super(...xs, 9); } }
new B(1, 2).a
//// class getters, static name override, static length
class A { static name = 'custom'; static length = 7; } [A.name, A.length].join()
//// class toString
class A { m() { return 1; } } var s = A.toString(); [s.charAt(0), s.length].join()
//// methods of a class are strict
class A { m() { return this; } } var f = new A().m; f() === undefined
//// class methods see class name binding
class A { static self() { return A; } m() { return A; } } var B = A; A = null; [B.self() === B, new B().m() === B].join()
//// closures capture per class evaluation
var cs = []; for (var i = 0; i < 3; i++) { cs.push(class { static v = i; m() { return i; } }); }
[cs[0].v, cs[1].v, cs[2].v, new cs[1]().m()].join()
//// nested classes and super in object literal inside class
class A { m() { return 'A'; } } class B extends A { m() { class C extends A { m() { return super.m() + 'C'; } } return new C().m() + super.m(); } }
new B().m()
//// instanceof and prototype chain
class A {} class B extends A {} class C extends B {} var c = new C();
[c instanceof A, A.prototype.isPrototypeOf(c), Object.getPrototypeOf(C) === B, C.prototype.constructor === C].join()
//// symbol hasInstance static
class E { static [Symbol.hasInstance](x) { return x === 1; } } [1 instanceof E, 2 instanceof E].join()
//// classes with generators and async are unsupported or fine; plain method named get/set/static
class A { get() { return 'g'; } set() { return 's'; } static() { return 't'; } static static() { return 'ss'; } async() { return 'a'; } }
var a = new A(); [a.get(), a.set(), a.static(), A.static(), a.async()].join()
//// field named like keyword and quoted and numeric
class A { 'a b' = 1; 2 = 'two'; static 3 = 'three'; if = 4; } var a = new A(); [a['a b'], a[2], A[3], a.if].join()
//// semicolons and newlines between members
class A { a = 1
  b = 2
  m() { return this.a + this.b }
  ; ; static s = 3 }
var a = new A(); [a.m(), A.s].join()
//// error: duplicate constructor
class A { constructor() {} constructor() {} }
//// error: constructor accessor
class A { get constructor() {} }
//// error: super call in a base class
class A { constructor() { super(); } }
//// error: super property outside a method
function f() { return super.x; }
//// error: class field named constructor
class A { constructor = 1; }
//// error: static prototype
class A { static prototype() {} }
//// error: class declaration without a name
class { }
//// error: duplicate declaration
class A {} class A {}
//// class body is strict: octal and with
class A { m() { return 010; } }
//// strict reserved word as class name
class let {}
//// class declaration in a block is block scoped
{ class Z {} } typeof Z
//// class as a statement-level value in for loops
var out = []; for (class A {} of []) {} out.length
//// accessor with a symbol key is named after it
var s = Symbol('sy'); class A { get [s]() { return 1; } set [s](v) {} static [s]() {} }
var d = Object.getOwnPropertyDescriptor(A.prototype, s); [d.get.name, d.set.name, A[s].name].join()
//// static initializer sees the class name bound, static fields in order
class A { static x = A.y; static y = 1; static z = A.y + 1; } [A.x, A.y, A.z].join()
//// super property in a field initializer and in a static field
class A { get g() { return 'ag'; } static get sg() { return 'asg'; } }
class B extends A { f = super.g; static sf = super.sg; } [new B().f, B.sf].join()
//// derived class with fields and an arrow capturing this
class A {} class B extends A { x = 1; f = () => this.x; constructor() { var g = () => this; super(); this.h = g; } }
var b = new B(); [b.f(), b.h() === b, b.x].join()
//// heritage evaluation order and prototype getter side effects
var log = []; function P() {} Object.defineProperty(P, 'prototype', { get() { log.push('get prototype'); return {}; } });
class A extends (log.push('heritage'), P) { [(log.push('key'), 'm')]() {} } log.join()
//// heritage that throws and a prototype that is not an object or null
var r1, r2; try { class A extends (function () { throw new RangeError('x'); })() {} } catch (e) { r1 = e.name; }
function G() {} G.prototype = undefined; try { class A extends G {} } catch (e) { r2 = e.name; }
[r1, r2].join()
//// a mixin function returning a class
var Mix = (Base) => class extends Base { mixed() { return 'mixed'; } };
class A { a() { return 'a'; } } class B extends Mix(A) { b() { return 'b'; } }
var b = new B(); [b.a(), b.mixed(), b.b()].join()
//// call, bind and construct through bind
class A { constructor(x) { this.x = x; } } var r;
try { A.call({}, 1); r = 'no'; } catch (e) { r = e.name; }
var B = A.bind(null, 5); [r, new B().x, new B() instanceof A, B.name].join()
//// class with computed methods returning from loops
var o = {}; var names = ['a', 'b', 'c'];
class A { static init() { for (var i = 0; i < names.length; i++) o[names[i]] = i; return o; } } A.init(); [o.a, o.b, o.c].join()
//// a long chain of derived classes
var C = class { constructor() { this.d = 0; } }; for (var i = 0; i < 50; i++) { C = class extends C { constructor() { super(); this.d++; } }; }
new C().d
//// a very long chain of derived classes stays an error not a crash
var C = class {}; for (var i = 0; i < 400; i++) { C = class extends C {}; }
var r; try { new C(); r = 'ok'; } catch (e) { r = e.name; } r === 'ok' || r === 'RangeError'
//// object tostring tag and keys of an instance
class A { constructor() { this.p = 1; } } Object.prototype.toString.call(new A()) + Object.keys(new A()).join()
//// getter on prototype chain through classes and shadowing
class A { get x() { return 'A'; } } class B extends A { get x() { return 'B'; } } class C extends B {} [new C().x, new B().x, new A().x].join()
//// instance method and static method of the same name
class A { m() { return 'i'; } static m() { return 's'; } } [new A().m(), A.m()].join()
//// methods defined later override earlier ones
class A { m() { return 1; } m() { return 2; } get g() { return 1; } g() { return 3; } } var a = new A(); [a.m(), typeof Object.getOwnPropertyDescriptor(A.prototype, 'g').value].join()
//// super call result is this and fields exist after
class A { constructor() { this.a = 1; } } class B extends A { f = 2; constructor() { var r = super(); this.same = r === this; } } var b = new B(); [b.a, b.f, b.same].join()
//// new.target through a derived chain
var nts = []; class A { constructor() { nts.push(new.target.name); } } class B extends A {} class C extends B {} new C(); new B(); new A(); nts.join()
//// default constructor of a derived class does not use the array iterator
var saved = Array.prototype[Symbol.iterator]; Array.prototype[Symbol.iterator] = function () { throw new Error('observed'); };
var r; try { class A { constructor(x) { this.x = x; } } class B extends A {} r = new B(5).x; } catch (e) { r = e.message; }
Array.prototype[Symbol.iterator] = saved; r
//// stress: allocation inside computed keys and fields
var out = []; class A { [String(out.push([1, 2, 3].map(x => x * 2)))]() {} f = [1, 2, 3].map(x => x + 1); static g = [4, 5].map(x => x * 3); }
[new A().f.join(), A.g.join(), out.length].join()
//// many instance and static fields keep the stack balanced
class C { a; b; c; d; e; f = 6; static g; static h; static i; static j; static k = 11; }
var c = new C(); [Object.keys(c).join(''), Object.keys(C).join(''), c.f, C.k].join()
//// field definitions inside a constructor-less derived class
class A { z = 0; } class B extends A { a; b; c; d; e; static s1; static s2; static s3; static s4 = 4; }
var b = new B(); [Object.keys(b).join(''), B.s4].join()
//// strict function caller and arguments are throwing accessors
class A {} class B extends A {} var r = [];
try { A.caller; } catch (e) { r.push(e.name); }
try { B.arguments = 1; } catch (e) { r.push(e.name); }
r.push(A.hasOwnProperty('caller'), A.hasOwnProperty('arguments'));
var d = Object.getOwnPropertyDescriptor(Function.prototype, 'caller'); r.push(typeof d.get, d.get === d.set, d.enumerable, d.configurable);
r.join()
//// a class field on a frozen or non-extensible object, and a non-configurable key
class Frozen { f = Object.freeze(this); g = 1; } var r = [];
try { new Frozen(); } catch (e) { r.push(e.name); }
try { class C { static ['prototype'] = 1; } } catch (e) { r.push(e.name); }
try { class C { static get ['prototype']() {} } } catch (e) { r.push(e.name); }
try { class C { static ['prototype']() {} } } catch (e) { r.push(e.name); }
r.join()
//// super[expr] reads this before the key
class A {} class B extends A { constructor() { super[super()]; } } var r;
try { new B(); } catch (e) { r = e.name; } r
//// escaped identifier characters in field names
class C { ℘; ZW_‌_NJ; \u{6F}; a·b; } var c = new C(); Object.keys(c).length
//// an arrow made before super() reads this once super() has returned, even from a field initializer
var probe, during, fromProbe;
class Base {}
var C = class extends Base { field = (during = this, fromProbe = probe()); constructor() { probe = () => this; var r; try { probe(); r = 'no'; } catch (e) { r = e.name; } super(); this.r = r; } };
var i = new C(); [during === i, fromProbe === i, i.r].join()
//// use strict directive over a non-simple parameter list in a class method
class A { m(a, ...r) { 'use strict'; } }
//// async before a name that is no method
class A { async a
 }
//// async on a line of its own is a field
class A { async
 a() { return 1 } } var o = new A; [Object.keys(o), o.a()].join()
