//// basic next
function* g() { yield 1; yield 2; return 3; } var it = g(); var a = it.next(), b = it.next(), c = it.next(), d = it.next(); JSON.stringify([a, b, c, d])
//// for-of over a generator
function* g() { yield 1; yield 2; yield 3; } var s = 0; for (var x of g()) s += x; s
//// received values
function* g() { var a = yield 1; var b = yield a + 1; return a + b; } var it = g(); it.next(); var r1 = it.next(10); var r2 = it.next(5); JSON.stringify([r1, r2])
//// first next argument is ignored
function* g() { var a = yield 'x'; return a; } var it = g(); it.next('ignored'); it.next('seen').value
//// throw into a generator, caught inside
function* g() { try { yield 1; } catch (e) { yield 'caught ' + e; } return 'end'; } var it = g(); it.next(); var a = it.throw('boom'); var b = it.next(); JSON.stringify([a, b])
//// throw not caught propagates
function* g() { yield 1; } var it = g(); it.next(); var r; try { it.throw(new TypeError('x')); } catch (e) { r = e.name + ':' + it.next().done; } r
//// throw before start
function* g() { yield 1; } var it = g(); var r; try { it.throw('early'); } catch (e) { r = e + ':' + JSON.stringify(it.next()); } r
//// return before start
function* g() { yield 1; } var it = g(); var a = it.return(7); var b = it.next(); JSON.stringify([a, b])
//// return while suspended
function* g() { yield 1; yield 2; } var it = g(); it.next(); var a = it.return(9); var b = it.next(); JSON.stringify([a, b])
//// return runs finally
var log = []; function* g() { try { yield 1; yield 2; } finally { log.push('fin'); } } var it = g(); it.next(); var a = it.return(5); JSON.stringify([a, log])
//// finally can yield during return
function* g() { try { yield 1; } finally { yield 'cleanup'; } } var it = g(); it.next(); var a = it.return('r'); var b = it.next(); var c = it.next(); JSON.stringify([a, b, c])
//// finally overrides the return
function* g() { try { yield 1; } finally { return 'override'; } } var it = g(); it.next(); JSON.stringify(it.return('r'))
//// yield in a loop
function* count(n) { for (var i = 0; i < n; i++) yield i * i; } var out = []; for (var v of count(5)) out.push(v); out.join(',')
//// yield* over an array
function* g() { yield 0; yield* [1, 2]; yield 3; } var o = []; for (var v of g()) o.push(v); o.join(',')
//// yield* over a generator and its return value
function* inner() { yield 'a'; return 'ret'; } function* outer() { var r = yield* inner(); yield r; } var o = []; for (var v of outer()) o.push(v); o.join(',')
//// yield* forwards next values
function* inner() { var x = yield 1; var y = yield x + 1; return x + y; } function* outer() { var r = yield* inner(); return r * 2; } var it = outer(); it.next(); it.next(10); JSON.stringify(it.next(20))
//// yield* forwards throw
function* inner() { try { yield 1; } catch (e) { yield 'in:' + e; } } function* outer() { yield* inner(); } var it = outer(); it.next(); JSON.stringify(it.throw('t'))
//// yield* forwards return
var log = []; function* inner() { try { yield 1; } finally { log.push('inner fin'); } } function* outer() { try { yield* inner(); } finally { log.push('outer fin'); } } var it = outer(); it.next(); var r = it.return('x'); JSON.stringify([r, log])
//// yield* with no throw method closes and throws
var closed = false; var iter = { [Symbol.iterator]() { return { next() { return { value: 1, done: false }; }, return() { closed = true; return {}; } }; } }; function* g() { yield* iter; } var it = g(); it.next(); var r; try { it.throw('x'); } catch (e) { r = e.constructor.name + ':' + closed; } r
//// yield* result must be an object
var iter = { [Symbol.iterator]() { return { next() { return 5; } }; } }; function* g() { yield* iter; } var r; try { g().next(); } catch (e) { r = e.constructor.name; } r
//// yield* passes the inner result object through
var res = { value: 'v', done: false, extra: 1 }; var iter = { [Symbol.iterator]() { return { next() { return res; } }; } }; function* g() { yield* iter; } g().next() === res
//// generator is its own iterator
function* g() { yield 1; } var it = g(); it[Symbol.iterator]() === it
//// running generator cannot be re-entered
var it; function* g() { try { it.next(); } catch (e) { yield e.constructor.name; } } it = g(); it.next().value
//// generator objects and prototypes
function* g() {} var it = g(); var P = Object.getPrototypeOf(g); [typeof g, Object.getPrototypeOf(it) === g.prototype, Object.getPrototypeOf(g.prototype) === P.prototype, P.prototype[Symbol.toStringTag], P[Symbol.toStringTag], g.prototype.hasOwnProperty('constructor'), it instanceof g].join()
//// generator functions are not constructors
function* g() {} var r; try { new g(); } catch (e) { r = e.constructor.name; } r
//// prototype property attributes
function* g() {} var d = Object.getOwnPropertyDescriptor(g, 'prototype'); [d.writable, d.enumerable, d.configurable].join()
//// object.prototype fallback when prototype is not an object
function* g() { yield 1; } g.prototype = null; var it = g(); Object.getPrototypeOf(it) === Object.getPrototypeOf(function*(){}).prototype
//// custom prototype is used
function* g() { yield 1; } var p = { hello() { return 'hi'; } }; Object.setPrototypeOf(p, Object.getPrototypeOf(g).prototype); g.prototype = p; g().hello()
//// arguments default and rest evaluated at call time
var log = []; function* g(a = log.push('default'), ...r) { log.push('body'); yield r.length; } var it = g(1, 2, 3); log.push('called'); it.next().value + ':' + log.join()
//// parameter error throws at call time
function* g(a = (function () { throw new Error('p'); })()) { yield 1; } var r; try { g(); r = 'no'; } catch (e) { r = e.message; } r
//// this in generators
var o = { v: 5, *g() { yield this.v; } }; o.g().next().value
//// generator methods in classes
class A { *items() { yield 1; yield 2; } static *s() { yield 'static'; } } var o = []; for (var v of new A().items()) o.push(v); o.push(A.s().next().value); o.join()
//// computed generator method
var k = 'gen'; var o = { *[k]() { yield 1; } }; o.gen().next().value
//// closures capture across yields
function* g() { var fs = []; for (let i = 0; i < 3; i++) { fs.push(() => i); yield i; } yield fs.map(f => f()).join(); } var o = []; for (var v of g()) o.push(v); o.join('|')
//// local state survives
function* fib() { var a = 0, b = 1; while (true) { yield a; var t = a + b; a = b; b = t; } } var it = fib(), o = []; for (var i = 0; i < 10; i++) o.push(it.next().value); o.join()
//// spread and destructuring from a generator
function* g() { yield 1; yield 2; yield 3; } var [a, ...r] = g(); var s = [...g()]; [a, r.join(), s.join()].join('|')
//// Array.from and Object.fromEntries style consumption
function* g() { yield 1; yield 2; } Array.from(g(), x => x * 2).join()
//// early exit from for-of closes the generator
var log = []; function* g() { try { yield 1; yield 2; } finally { log.push('closed'); } } for (var v of g()) { break; } log.join()
//// exception in body marks the generator done
function* g() { yield 1; throw new Error('bad'); } var it = g(); it.next(); var r; try { it.next(); } catch (e) { r = e.message; } r + ':' + JSON.stringify(it.next())
//// yield precedence and expressions
function* g() { var x = (yield 1) + (yield 2); yield x; } var it = g(); it.next(); it.next(10); it.next(20).value
//// yield without operand and with newline
function* g() { var a = yield; yield
1; return a; } var it = g(); var r = [it.next().value, it.next('A').value, it.next().value, it.next().value]; JSON.stringify(r)
//// yield as an identifier outside generators
var yield_ = 1; function f() { var yield = 3; return yield; } f()
//// yield inside nested function is not a yield
function* g() { var f = function () { return 1; }; yield f(); } g().next().value
//// yield in conditional and logical expressions
function* g() { var a = (yield 1) || (yield 2); var b = (yield 3) ? 'y' : 'n'; return a + b; } var it = g(); it.next(); it.next(0); it.next('A'); JSON.stringify(it.next(0))
//// yield inside try/catch/finally flow
var log = []; function* g() { try { log.push('t'); yield 1; throw 'x'; } catch (e) { log.push('c' + e); yield 2; } finally { log.push('f'); yield 3; } log.push('after'); } var o = []; for (var v of g()) o.push(v); o.join() + '|' + log.join()
//// labelled break out of a loop with yield
function* g() { out: for (var i = 0; i < 3; i++) { for (var j = 0; j < 3; j++) { if (j == 2) continue out; if (i == 2) break out; yield i + ':' + j; } } } var o = []; for (var v of g()) o.push(v); o.join()
//// switch with yield
function* g(x) { switch (x) { case 1: yield 'one'; case 2: yield 'two'; break; default: yield 'other'; } } var o = []; for (var v of g(1)) o.push(v); for (var v of g(3)) o.push(v); o.join()
//// destructuring params in generator
function* g({ a, b = 2 }, [c]) { yield a + b + c; } g({ a: 1 }, [10]).next().value
//// recursion through yield*
function* walk(t) { if (!t) return; yield* walk(t.l); yield t.v; yield* walk(t.r); } var tree = { v: 2, l: { v: 1 }, r: { v: 4, l: { v: 3 } } }; var o = []; for (var v of walk(tree)) o.push(v); o.join()
//// many live generators
var gens = []; function* g(i) { var x = yield i; yield x * 2; } for (var i = 0; i < 100; i++) { gens.push(g(i)); gens[i].next(); } var s = 0; for (var i = 0; i < 100; i++) s += gens[i].next(i).value; s
//// generator in generator via next
function* inner() { yield 1; yield 2; } function* outer() { var i = inner(); yield i.next().value; yield i.next().value; yield i.next().done; } var o = []; for (var v of outer()) o.push(v); o.join()
//// toString and name
function* gen() {} [gen.name, typeof gen.toString(), Object.prototype.toString.call(gen()), Object.prototype.toString.call(gen)].join()
//// length of generator functions
function* g(a, b = 1, c) {} g.length
//// symbol toStringTag and next descriptor
function* g() {} var P = Object.getPrototypeOf(g.prototype); [typeof P.next, P.next.length, P.return.length, P.throw.length, P.next.name].join()
//// next on a non-generator
function* g() {} var next = Object.getPrototypeOf(g.prototype).next; var r; try { next.call({}); } catch (e) { r = e.constructor.name; } r
//// strict mode and this in a sloppy generator
function* g() { yield typeof this; } g().next().value
//// getter and setter cannot be generators
var r; try { eval('({ get *x() {} })'); r = 'ok'; } catch (e) { r = e.constructor.name; } r
//// yield in parameters is a SyntaxError
var r; try { eval('function* g(a = yield) {}'); r = 'ok'; } catch (e) { r = e.constructor.name; } r
//// yield as a binding in a generator
var r; try { eval('function* g() { var yield; }'); r = 'ok'; } catch (e) { r = e.constructor.name; } r
//// await is still an identifier
function* g() { var await = 1; yield await; } g().next().value
//// generator in a class with fields
class C { x = 1; *g() { yield this.x; } } new C().g().next().value
//// arrow functions inside generators
function* g() { var f = () => 5; yield f(); } g().next().value
//// deep delegation chain
function* d(n) { if (n == 0) { yield 'bottom'; return; } yield* d(n - 1); } d(50).next().value
//// GC while suspended
function* g() { var big = []; for (var i = 0; i < 200; i++) big.push({ i: i, s: 'v' + i }); yield big.length; yield big[199].s; } var it = g(); it.next(); var junk = []; for (var i = 0; i < 3000; i++) junk.push({ a: i, b: [i] }); it.next().value
//// source text of generator functions and methods
function* g(a, b) { yield a; } var o = { *m() { yield 1; } }; class C { static *s() {} } [g.toString(), o.m.toString(), C.s.toString()].join('|')
//// generator function expression name binding
var f = function* named() { yield typeof named; }; f().next().value
//// generators with strict mode and arguments-free bodies
function* g() { 'use strict'; yield this; } g().next().value === undefined
//// next with many yields keeps order under GC pressure
function* g() { for (var i = 0; i < 2000; i++) yield { i: i, s: 'x' + i }; } var s = 0; for (var v of g()) s += v.i + v.s.length; s
//// yield* over a string and a Set-like iterable
function* g() { yield* 'ab'; yield* [1, 2]; } var o = []; for (var v of g()) o.push(v); o.join()
//// arguments inside a generator
function* g(a, b) { yield arguments.length; yield arguments[1]; } var it = g(1, 2, 3); [it.next().value, it.next().value].join()
//// mapped arguments shared with a parameter across yields
function* g(a) { yield arguments[0]; a = 9; yield arguments[0]; arguments[0] = 4; yield a; } var it = g(1), o = []; for (var v of it) o.push(v); o.join()
//// arguments of a generator method
var o = { *m() { yield arguments.length; } }; o.m(1, 2).next().value
//// generator holding a Map and a Date across yields
function* g() { var m = new Map([[1, 'a']]); yield m.get(1); m.set(2, 'b'); yield m.size; var d = new Date(0); yield d.getTime(); } var o = []; for (var v of g()) o.push(v); o.join()
