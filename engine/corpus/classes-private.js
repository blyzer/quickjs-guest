//// private field basic
class A { #x = 1; get() { return this.#x; } set(v) { this.#x = v; return this; } } var a = new A(); a.set(5); a.get()
//// private field without initializer is undefined
class A { #x; get() { return this.#x; } } String(new A().get())
//// private fields are not properties
class A { #x = 1; y = 2; } var a = new A(); Object.keys(a).join() + '|' + Object.getOwnPropertyNames(a).join() + '|' + JSON.stringify(a) + '|' + Reflect.ownKeys(a).length
//// private fields are not copied
class A { #x = 1; y = 2; } var o = Object.assign({}, new A()); Object.keys(o).join() + Reflect.ownKeys({...new A()}).length
//// private fields survive freezing and preventExtensions
class A { #x = 1; inc() { return ++this.#x; } } var a = new A(); Object.freeze(a); a.inc(); a.inc()
//// private field on a non-extensible base object
class B { constructor(o) { return o; } } class A extends B { #x = 7; static get(o) { return o.#x; } } var o = Object.preventExtensions({}); new A(o); A.get(o)
//// reading a private field of the wrong object throws
class A { #x = 1; static get(o) { return o.#x; } } try { A.get({}) } catch (e) { e.constructor.name }
//// reading a private field of a primitive throws
class A { #x = 1; static get(o) { return o.#x; } } try { A.get(1) } catch (e) { e.constructor.name }
//// writing a private field of the wrong object throws
class A { #x = 1; static set(o) { o.#x = 1; } } try { A.set({}) } catch (e) { e.constructor.name }
//// private fields are not inherited through the prototype chain
class A { #x = 1; static get(o) { return o.#x; } } var o = Object.create(new A()); try { A.get(o) } catch (e) { e.constructor.name }
//// private fields in a subclass
class A { #x = 1; getA() { return this.#x; } } class B extends A { #x = 2; getB() { return this.#x; } } var b = new B(); b.getA() + ',' + b.getB()
//// initialisation order: fields run in order after super
var log = []; class A { constructor() { log.push('A'); } } class B extends A { #a = log.push('a'); #b = log.push('b'); constructor() { log.push('pre'); super(); log.push('post'); } } new B(); log.join()
//// a field initialiser can read an earlier private field
class A { #a = 2; #b = this.#a * 3; get() { return this.#b; } } new A().get()
//// private method
class A { #m() { return 41; } call() { return this.#m() + 1; } } new A().call()
//// private method uses this
class A { v = 3; #m() { return this.v * 2; } call() { return this.#m(); } } new A().call()
//// private method is not writable
class A { #m() {} w() { this.#m = 1; } } try { new A().w() } catch (e) { e.constructor.name }
//// private method name
class A { #m() {} static n(o) { return o.#m.name; } } A.n(new A())
//// private methods are shared across instances
class A { #m() {} static same(a, b) { return a.#m === b.#m; } } A.same(new A(), new A())
//// private getter and setter
class A { #v = 1; get #p() { return this.#v; } set #p(x) { this.#v = x * 2; } t() { this.#p = 5; return this.#p; } } new A().t()
//// private getter only: write throws
class A { get #p() { return 1; } t() { this.#p = 2; } } try { new A().t() } catch (e) { e.constructor.name }
//// private setter only: read throws
class A { set #p(x) {} t() { return this.#p; } } try { new A().t() } catch (e) { e.constructor.name }
//// accessor names
class A { get #p() { return 1; } set #p(x) {} static n(o) { var d = 0; return 'ok'; } } A.n(new A())
//// static private field
class A { static #c = 10; static inc() { return ++A.#c; } } A.inc() + A.inc()
//// static private method
class A { static #m() { return 'sm'; } static call() { return A.#m(); } } A.call()
//// static private on a subclass throws
class A { static #m() { return 1; } static call() { return this.#m(); } } class B extends A {} try { B.call() } catch (e) { e.constructor.name }
//// static private field via this
class A { static #x = 5; static get() { return this.#x; } } A.get()
//// static fields and blocks see static privates
class A { static #x = 1; static y = A.#x + 1; static { A.z = A.#x + 10; } } A.y + ',' + A.z
//// #x in o
class A { #x; static has(o) { return #x in o; } } A.has(new A()) + ',' + A.has({}) + ',' + A.has(Object.create(new A()))
//// #x in primitive throws
class A { #x; static has(o) { return #x in o; } } try { A.has(1) } catch (e) { e.constructor.name }
//// #m in o for a method and an accessor
class A { #m() {} get #g() { return 1; } static has(o) { return (#m in o) + ',' + (#g in o); } } A.has(new A()) + ',' + A.has({})
//// compound assignment on a private field
class A { #x = 5; t() { this.#x += 3; this.#x *= 2; this.#x -= 1; return this.#x; } } new A().t()
//// increment and decrement
class A { #x = 5; t() { var a = this.#x++; var b = ++this.#x; var c = this.#x--; var d = --this.#x; return [a, b, c, d, this.#x].join(); } } new A().t()
//// logical assignment
class A { #a = null; #b = 1; #c = 0; t() { this.#a ??= 7; this.#b &&= 9; this.#c ||= 4; return [this.#a, this.#b, this.#c].join(); } } new A().t()
//// logical assignment short-circuits without writing
class A { get #p() { return 1; } t() { this.#p ||= 2; return 'ok'; } } new A().t()
//// destructuring to private targets
class A { #a; #b; t() { [this.#a, this.#b] = [1, 2]; ({ x: this.#a } = { x: 9 }); return this.#a + ',' + this.#b; } } new A().t()
//// for-of into a private target
class A { #x; t() { for (this.#x of [1, 2, 3]); return this.#x; } } new A().t()
//// private name inside an arrow
class A { #x = 4; t() { return [1, 2].map((v) => v * this.#x).join(); } } new A().t()
//// private name inside a nested function with a captured object
class A { #x = 4; static read(o) { return (function () { return o.#x; })(); } } A.read(new A())
//// nested classes share outer private names
class A { #x = 1; static B = class { read(a) { return a.#x; } }; } new A.B().read(new A())
//// inner class shadows an outer private name
class A { #x = 1; static B = class { #x = 2; read(b) { return b.#x; } }; } new A.B().read(new A.B())
//// two evaluations of a class make distinct private names
function mk() { return class { #x = 1; static get(o) { return o.#x; } }; } var A = mk(), B = mk(); try { A.get(new B()) } catch (e) { e.constructor.name }
//// same class, two instances
class A { #x; constructor(v) { this.#x = v; } eq(o) { return this.#x === o.#x; } } new A(1).eq(new A(1)) + ',' + new A(1).eq(new A(2))
//// private method called with the right this
class A { #m() { return this; } t() { return this.#m() === this; } } new A().t()
//// private method extracted loses this
class A { #m() { return this === undefined; } t() { var f = this.#m; return f(); } } new A().t()
//// double initialisation throws (return override)
class B { constructor(o) { return o; } } class A extends B { #x = 1; } var o = {}; new A(o); try { new A(o) } catch (e) { e.constructor.name }
//// private field defined on the object returned by super
class B { constructor() { return Object.create(null); } } class A extends B { #x = 3; get() { return this.#x; } } new A().get()
//// private names are not seen by in/for-in/hasOwnProperty
class A { #x = 1; } var a = new A(); ('#x' in a) + ',' + a.hasOwnProperty('#x') + ',' + Object.getOwnPropertySymbols(a).length
//// getters on private fields from subclass instance methods
class A { #x = 1; static get(o) { return o.#x; } } class B extends A {} A.get(new B())
//// private methods and fields together, order
var log = []; class A { #m() { return 1; } f = (log.push(this.#m()), 2); } new A(); log.join()
//// field value function name
class A { #f = function () {}; #g = () => {}; static n(o) { return o.#f.name + ',' + o.#g.name; } } A.n(new A())
//// field value class name
class A { #c = class {}; static n(o) { return o.#c.name; } } A.n(new A())
//// getter and setter function names
class A { get #p() { return 1; } set #p(v) {} static names() { return 'x'; } } A.names()
//// toString of a private method
class A { #m(a, b) { return a + b; } static s(o) { return o.#m.toString(); } } A.s(new A())
//// generator private method
class A { *#g() { yield 1; yield 2; } t() { return [...this.#g()].join(); } } new A().t()
//// async private method
class A { async #m() { return 5; } t() { return this.#m(); } } var r; new A().t().then(function (v) { r = v; }); Promise.resolve().then(function () {}).then(function () { return r; }); 'queued'
//// private method with super
class A { m() { return 'A'; } } class B extends A { #p() { return super.m() + 'B'; } t() { return this.#p(); } } new B().t()
//// private static with super
class A { static m() { return 'A'; } } class B extends A { static #p() { return super.m() + 'B'; } static t() { return B.#p(); } } B.t()
//// private getter on the class with inheritance
class A { get #p() { return 'a'; } static g(o) { return o.#p; } } class B extends A {} A.g(new B())
//// instance and static private with the same name in different classes
class A { static #x = 'A'; static g() { return A.#x; } } class B { static #x = 'B'; static g() { return B.#x; } } A.g() + B.g()
//// private field holding a closure over this
class A { #f = () => this; t() { return this.#f() === this; } } new A().t()
//// private and public with the same spelling
class A { #x = 1; x = 2; t() { return this.#x + ',' + this.x; } } new A().t()
//// private name used in a computed key
class A { #k = 'z'; static make(o) { return { [o.#k]: 1 }; } } Object.keys(A.make(new A())).join()
//// private reference in an arrow field
class A { #x = 3; f = () => this.#x; } new A().f()
//// private field in a class expression with a name
var C = class N { #x = 2; static g(o) { return o.#x; } }; C.g(new C())
//// early error: undeclared private name
class A { f() { return this.#y; } }
//// early error: private name outside a class
function f(o) { return o.#x; }
//// early error: duplicate private names
class A { #x; #x; }
//// early error: field and method share a name
class A { #x; #x() {} }
//// early error: getter and setter pair is fine
class A { get #x() { return 1; } set #x(v) {} } 'ok'
//// early error: two getters
class A { get #x() { return 1; } get #x() { return 2; } }
//// early error: static getter and instance setter
class A { static get #x() { return 1; } set #x(v) {} }
//// early error: #constructor
class A { #constructor; }
//// early error: delete a private field
class A { #x; f() { delete this.#x; } }
//// early error: delete parenthesised private field
class A { #x; f() { delete (this.#x); } }
//// early error: super private
class A { #x; } class B extends A { #y; f() { super.#x; } }
//// early error: stray hash
var o = {}; o.# x
//// early error: space after hash
class A { # x; }
//// early error: private name in an object literal
class A { #x; f() { return { #x: 1 }; } }
//// early error: bare private name expression
class A { #x; f() { return #x; } }
//// early error: private name on the left of a non-in operator
class A { #x; f(o) { return #x + o; } }
//// early error: #x in in a lower precedence position
class A { #x; f(o) { return 1 + #x in o; } }
//// early error: #x in #y in o
class A { #x; #y; f(o) { return #x in #y in o; } }
//// early error: for head cannot contain in
class A { #x; f(o) { for (#x in o;;) break; } }
//// private name use before declaration is fine
class A { f(o) { return o.#x; } #x = 1; } new A().f(new A())
//// private name in heritage refers to the outer class
class A { #x = 1; static mk() { return class extends (class { static f(o) { return o.#x; } }) {}; } } 'ok'
//// private name in heritage is not the class's own
class A extends (class { f(o) { return o.#x; } }) { #x; }
//// private name of an outer class used in an inner method body
class A { #x = 1; static B = class { f(a) { return a.#x; } }; } new A.B().f(new A())
//// new with a private member callee
class A { #C = class { constructor() { this.v = 1; } }; t() { return new this.#C().v; } } new A().t()
//// async arrow and generator capture
class A { #x = 1; t() { var f = async () => this.#x; return typeof f; } } new A().t()
//// private field in a derived class before super throws on this
class B {} class A extends B { #x = 1; constructor() { try { this.#x; } catch (e) { globalThis.k = e.constructor.name; } super(); } } new A(); globalThis.k
//// instances share one initialiser closure shape
class A { #x = 1; #y = 2; sum() { return this.#x + this.#y; } } var s = 0; for (var i = 0; i < 50; i++) s += new A().sum(); s
//// many private fields
class A { #a = 1; #b = 2; #c = 3; #d = 4; #e = 5; #f = 6; #g = 7; #h = 8; t() { return this.#a + this.#b + this.#c + this.#d + this.#e + this.#f + this.#g + this.#h; } } new A().t()
//// private field with a getter-defining name on the prototype
class A { get x() { return 1; } #x = 2; t() { return this.x + this.#x; } } new A().t()
//// proxy-free brand check pattern
class A { #brand; static is(o) { return #brand in o; } } A.is(new A()) + ',' + A.is(Object.create(new A()))
//// private field values are GC-safe
class A { #x; constructor() { this.#x = { n: [1, 2, 3] }; } t() { return this.#x.n.length; } } var a = new A(); for (var i = 0; i < 3000; i++) { new A(); [i, {}]; } a.t()
//// string key lookalike
class A { #x = 1; } var a = new A(); a['#x'] === undefined
//// class static name collision with private
class A { static #name = 'p'; static get() { return A.#name; } } A.get() + A.name
//// escaped private name
class A { #\u{61}bc = 1; g() { return this.#abc; } } new A().g()
//// reserved word private names
class A { #if = 1; #class = 2; #in = 3; g() { return this.#if + this.#class + this.#in; } } new A().g()
//// private name in Function constructor body
try { Function('o', 'return o.#x') } catch (e) { e.constructor.name }
//// private name in a class created by Function
new Function('class A { #x = 4; g() { return this.#x; } } return new A().g()')()
//// async generator private method
class A { async *#g() { yield 1; yield 2; } t() { var out = []; var it = this.#g(); return typeof it.next; } } new A().t()
//// static async private method
class A { static async #m() { return 1; } static t() { return typeof A.#m().then; } } A.t()
//// setter before getter
class A { set #p(v) { this.v = v; } get #p() { return this.v + 1; } t() { this.#p = 4; return this.#p; } } new A().t()
//// static accessor
class A { static get #p() { return 'sg'; } static set #p(v) { A.last = v; } static t() { A.#p = 2; return A.#p + A.last; } } A.t()
//// private in a static block
class A { static #x = 3; static { A.y = A.#x * 2; } } A.y
//// anonymous class with private
var C = class { #x = 1; static g(o) { return o.#x; } }; C.g(new C())
//// class toString includes private members
class A { #x = 1; } A.toString()
//// private field and Object.entries and for-in
class A { #x = 1; y = 2; } var a = new A(); var ks = []; for (var k in a) ks.push(k); Object.entries(a).join() + '|' + ks.join()
//// deep nesting of classes with privates
class A { #a = 1; static B = class { #b = 2; static C = class { #c = 3; t(a, b) { return a.#a + b.#b + this.#c; } }; }; } new A.B.C().t(new A(), new (A.B)())
//// private field default initialiser referencing this and other classes
class X { v = 5; } class A { #x = new X(); g() { return this.#x.v; } } new A().g()
//// delete of a public property named like private
class A { #x = 1; } var a = new A(); a['#x'] = 5; delete a['#x']; Object.keys(a).length
//// private method access from a static method
class A { #m() { return 7; } static call(o) { return o.#m(); } } A.call(new A())
//// calling a private field that holds a function
class A { #f = function () { return this === a; }; t() { return this.#f(); } } var a = new A(); a.t()
//// private method as callback
class A { #m(x) { return x * 2; } t() { return [1, 2, 3].map((v) => this.#m(v)).join(); } } new A().t()
//// instance fields and private with same name different classes via inheritance chain
class A { #x = 'A'; ga() { return this.#x; } } class B extends A { #x = 'B'; gb() { return this.#x; } } class C extends B { #x = 'C'; gc() { return this.#x; } } var c = new C(); c.ga() + c.gb() + c.gc()
//// return override with private on a function
class B { constructor(f) { return f; } } class A extends B { #x = 1; static g(f) { return f.#x; } } var f = function () {}; new A(f); A.g(f)
//// private on a frozen return override throws
class B { constructor(f) { return f; } } class A extends B { #x = 1; } try { new A(Object.freeze({})) } catch (e) { e.constructor.name }
//// symbol keyed methods unaffected
class A { #x = 1; [Symbol.iterator]() { return [this.#x][Symbol.iterator](); } } [...new A()].join()
//// in operator ordinary still works
class A { #x; static t(o) { return ('a' in o) + ',' + (#x in o); } } A.t({ a: 1 })
//// parenthesised private in
class A { #x; static t(o) { return (#x in o) === true; } } A.t(new A())
//// private in with logical operators
class A { #x; static t(o) { return #x in o && !(#x in {}); } } A.t(new A())
//// private in as condition and in a ternary
class A { #x; static t(o) { return #x in o ? 'y' : 'n'; } } A.t(new A()) + A.t({})
//// private in precedence with ||
class A { #x; static t(o) { return #x in o || false; } } A.t(new A())
//// early error: private in with unary
class A { #x; static t(o) { return typeof #x in o; } }
//// early error: assigning to a private name expression
class A { #x; f() { #x = 1; } }
//// early error: private name as shorthand
class A { #x; f() { return { #x }; } }
//// early error: private name in argument position
class A { #x; f() { return this.#x(); } } 'ok'
//// early error: new.target style
class A { #x; f() { return new.#x; } }
//// early error: private static and instance clash
class A { static #x; #x; }
//// ok: accessor pair same staticness
class A { static get #x() { return 1; } static set #x(v) {} } 'ok'
//// early error: private method duplicate with field in same class later
class A { #x() {} #x = 1; }
//// frozen and sealed with private fields
class A { #x = 1; y = 2; } var a = new A(); Object.freeze(a); [Object.isFrozen(a), Object.isSealed(a), Object.isExtensible(a)].join()
//// seal then write private
class A { #x = 1; w() { this.#x = 9; return this.#x; } } var a = Object.seal(new A()); a.w()
//// atoms of private names outlive the class
var o = (function () { class A { #x = 42; } return new A(); })(); var junk = []; for (var i = 0; i < 20000; i++) { junk.push(Symbol('s' + i)); if (junk.length > 50) junk = []; var k = {}; k['p' + i] = i; } var sy = Object.getOwnPropertySymbols(o).length; var s = {}; for (var j = 0; j < 100; j++) s[Symbol('t' + j)] = j; sy + ',' + Reflect.ownKeys(o).length
//// private field value kept alive only by the field
class A { #x; constructor() { this.#x = { big: new Array(1000).fill(7) }; } sum() { return this.#x.big.length; } } var as = []; for (var i = 0; i < 300; i++) as.push(new A()); var junk = []; for (var i = 0; i < 20000; i++) junk.push({ i }); as.reduce(function (a, b) { return a + b.sum(); }, 0)
//// private accessors keep their functions alive
class A { get #p() { return { v: 3 }; } t() { return this.#p.v; } } var a = new A(); var junk = []; for (var i = 0; i < 30000; i++) junk.push([i]); a.t()
//// symbol keyed ops on object with private fields
class A { #x = 1; } var a = new A(); var s = Symbol('q'); a[s] = 2; Reflect.ownKeys(a).length + ',' + Object.getOwnPropertySymbols(a).length
//// delete and redefine around private fields
class A { #x = 1; y = 2; g() { return this.#x; } } var a = new A(); delete a.y; a.z = 3; a.y = 4; a.g() + ',' + Object.keys(a).join()
//// class instance spread and assign do not carry privates
class A { #x = 1; y = 2; static g(o) { return o.#x; } } var b = { ...new A() }; var c = Object.assign({}, new A()); try { A.g(b) } catch (e) { e.constructor.name + Object.keys(c).join() }
//// array subclass with private field
class L extends Array { #t = 'tag'; tag() { return this.#t; } } var l = new L(); l.push(1, 2); l.tag() + l.length
//// function return override object with a getter
class B { constructor() { return { get v() { return 1; } }; } } class A extends B { #p = 2; static g(o) { return o.#p; } } var o = new A(); A.g(o) + o.v
//// many instances then a private method call
class A { #m() { return 1; } t() { return this.#m(); } } var s = 0; for (var i = 0; i < 5000; i++) s += new A().t(); s
