//// basic static block
var r = []; class A { static x = 1; static { r.push(this === A, A.x); A.y = 2 } static z = A.y + 1; } r.push(A.z); r.join()
//// order with static fields
var log = []; class A { static a = log.push('a'); static { log.push('b') } static c = log.push('c'); static { log.push('d') } } log.join()
//// var scope is per block
var r; class A { static { var x = 1; r = typeof x } static { r += typeof x } } r
//// this and super in static block
var r; class B { static f() { return 'B.f' } } class A extends B { static { r = super.f() + (this === A) } } r
//// new.target and arguments
var r = []; class A { static { r.push(typeof new.target) } } r.join()
//// arrow inside block keeps this
var r; class A { static { var f = () => this; r = f() === A } } r
//// closure captures
var fs = []; class A { static { let k = 5; fs.push(function () { return k }) } } fs[0]()
//// block scoped let does not leak
var r; class A { static { let q = 1; } } r = typeof q; r
//// class name binding visible
var r; class A { static { r = typeof A } } r
//// anonymous class expression
var r; var C = class { static { r = this.name } }; r
//// try catch in block
var r; class A { static { try { throw 1 } catch (e) { r = e } } } r
//// loops and labels
var s = 0; class A { static { for (var i = 0; i < 5; i++) { if (i == 3) continue; s += i } } } s
//// empty block
class A { static {} } typeof A
//// static as a method name still works
class A { static() { return 1 } static static() { return 2 } } new A().static() + A.static()
//// static field named static
class A { static static = 3; } A.static
//// return is a syntax error
class A { static { return } }
//// await is reserved
class A { static { await } }
//// await as identifier reference
class A { static { var await } }
//// arguments is an error
class A { static { arguments } }
//// duplicate lexical in block
class A { static { let a; let a } }
//// super call is an error
class A extends Object { static { super() } }
//// yield is reserved (strict)
class A { static { yield } }
//// await in arrow inside block
class A { static { (() => await)() } }
//// await as label or property is fine
var r; class A { static { r = ({await: 1}).await } } r
//// function declaration inside block
var r; class A { static { function f() { return 7 } r = f() } } r
//// throws propagate
var r; try { class A { static { throw new RangeError('x') } } } catch (e) { r = e.name } r
//// block sees later declared outer var
var r; class A { static { r = typeof later } } var later = 1; r
//// nested classes with static blocks
var r = []; class A { static { r.push('a'); class B { static { r.push('b') } } r.push('c') } } r.join()
//// subclass static block order
var r = []; class A { static { r.push('A') } } class B extends A { static { r.push('B') } } r.join()
//// static block with generator inside
var r; class A { static { function* g() { yield 1 } r = [...g()].join() } } r
//// toString
class A { static { } } A.toString()
