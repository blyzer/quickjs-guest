//// yield*: next values travel down three generators and results come back
var log = [];
function* c() { var x = yield 'c1'; log.push('c got ' + x); var y = yield 'c2'; log.push('c got ' + y); return 'rc' }
function* b() { var r = yield* c(); log.push('b sees ' + r); var z = yield 'b1'; log.push('b got ' + z); return 'rb' }
function* a() { var r = yield* b(); log.push('a sees ' + r); return 'ra' }
var g = a(); for (var i = 0; i < 6; i++) { var s = g.next('n' + i); log.push(s.value + '/' + s.done) } log.join('|')
//// yield*: return runs every finally, innermost first
var log = [];
function* d(n) { try { if (n) yield* d(n - 1); else yield 'leaf' } finally { log.push(n) } }
var g = d(5); g.next(); var r = g.return('R'); log.join() + ':' + r.value + ':' + r.done + ':' + g.next().done
//// yield*: throw is caught in the middle and the chain goes on
var log = [];
function* c() { try { yield 1 } finally { log.push('c fin') } }
function* b() { try { yield* c() } catch (e) { log.push('b caught ' + e); yield 'recovered' } return 'rb' }
function* a() { log.push(yield* b()) ; yield 'a end' }
var g = a(); g.next(); var x = g.throw('T'); log.push(x.value + '/' + x.done); x = g.next(); log.push(x.value + '/' + x.done); log.push(g.next().done); log.join('|')
//// yield*: a finally that yields during return keeps the chain alive
var log = [];
function* c() { try { yield 1 } finally { log.push('got ' + (yield 'from finally')); } }
function* b() { try { yield* c() } finally { yield 'b finally' } }
function* a() { yield* b() }
var g = a(); g.next(); var out = [];
var r = g.return('R'); out.push(r.value, r.done); r = g.next('N'); out.push(r.value, r.done); r = g.next(); out.push(r.value, r.done); r = g.next(); out.push(r.value, r.done);
out.join() + '|' + log.join()
//// yield*: a finally that returns overrides the return completion at one level only
function* c() { try { yield 1 } finally { return 'from c' } }
function* b() { var r = yield* c(); yield 'b goes on with ' + r; return 'rb' }
function* a() { return yield* b() }
var g = a(); g.next(); var r1 = g.return('R'); var r2 = g.next(); [r1.value, r1.done, r2.value, r2.done].join()
//// yield*: a finally that throws replaces the return
function* c() { try { yield 1 } finally { throw 'boom' } }
function* b() { try { yield* c() } catch (e) { yield 'caught ' + e } }
var g = b(); g.next(); var r = g.return('R'); var r2 = g.next(); [r.value, r.done, r2.value, r2.done].join()
//// yield*: a finally that returns swallows a throw
function* c() { try { yield 1 } finally { return 'calm' } }
function* b() { return 'b:' + (yield* c()) }
var g = b(); g.next(); var r = g.throw('E'); r.value + r.done
//// yield*: break in a finally overrides the return
function* c() { for (;;) { try { yield 1 } finally { break } } yield 'after loop' }
function* b() { yield* c(); yield 'b' }
var g = b(); g.next(); var r = g.return('R'); var out = [r.value, r.done]; r = g.next(); out.push(r.value, r.done); r = g.next(); out.push(r.value, r.done); out.join()
//// yield* over an array, a string, a Map and a generator in turn
function* g() { yield* [1, 2]; yield* 'ab'; yield* new Map([[1, 2]]); yield* (function* () { yield 'z' })() }
var o = []; for (var v of g()) o.push(String(v)); o.join('|')
//// yield* over a non-generator iterator under two generators: next, throw and return reach it
var log = [];
var it = { [Symbol.iterator]() { return this }, next(v) { log.push('next ' + v); return { value: 1, done: false } }, throw(e) { log.push('throw ' + e); return { value: 2, done: false } }, return(v) { log.push('return ' + v); return { value: 'R' + v, done: true } } };
function* b() { return yield* it } function* a() { return yield* b() }
var g = a(); g.next('x'); g.next('y'); var t = g.throw('E'); var r = g.return('q'); log.push(t.value, r.value, r.done); log.join('|')
//// yield* over a non-generator iterator: the result object passes through untouched, done is read once a level
var reads = [];
var res = { get done() { reads.push('d'); return false }, get value() { reads.push('v'); return 7 }, extra: 1 };
var it = { [Symbol.iterator]() { return this }, next() { return res } };
function* c() { yield* it } function* b() { yield* c() } function* a() { yield* b() }
var r = a().next(); (r === res) + ':' + r.extra + ':' + reads.join('')
//// yield* over a non-generator iterator: value is read when it is done
var reads = [];
var it = { [Symbol.iterator]() { return this }, next() { return { get done() { reads.push('d'); return true }, get value() { reads.push('v'); return 7 } } } };
function* c() { return yield* it } function* b() { return yield* c() } function* a() { return (yield* b()) + 1 }
var r = a().next(); r.value + ':' + r.done + ':' + reads.join('')
//// yield*: an error from the done getter is thrown at the innermost yield* first
var log = [];
var it = { [Symbol.iterator]() { return this }, next() { return { get done() { throw 'bad done' } } }, return() { log.push('closed'); return {} } };
function* c() { try { yield* it } catch (e) { log.push('c ' + e); throw e } } function* b() { try { yield* c() } catch (e) { log.push('b ' + e); yield 'ok' } }
log.push(b().next().value); log.join('|')
//// yield*: the done getter that throws only for the outer level
var n = 0, log = [];
var res = { get done() { if (++n === 2) throw 'second'; return false }, value: 1 };
var it = { [Symbol.iterator]() { return this }, next() { return res } };
function* b() { try { yield* it } finally { log.push('b fin') } }
function* a() { try { yield* b() } catch (e) { log.push('a ' + e); yield 'go on' } }
var g = a(); var r = g.next(); log.push(r.value, r.done, n); log.push(g.next().done); log.join('|')
//// yield*: a result that is not an object is a TypeError at the level that asked
var it = { [Symbol.iterator]() { return this }, next() { return 5 } };
function* b() { yield* it } function* a() { try { yield* b() } catch (e) { yield e instanceof TypeError } }
a().next().value
//// yield* over a delegate with no throw method, two levels down: it is closed, then a TypeError
var log = [];
var it = { [Symbol.iterator]() { return this }, next() { return { value: 1, done: false } }, return() { log.push('closed'); return {} } };
function* b() { yield* it } function* a() { try { yield* b() } catch (e) { log.push(e instanceof TypeError); yield 'x' } }
var g = a(); g.next(); log.push(g.throw('E').value); log.join()
//// yield* over a delegate with no return method, two levels down
var log = [];
var it = { [Symbol.iterator]() { return this }, next() { return { value: 1, done: false } } };
function* b() { try { yield* it } finally { log.push('b') } } function* a() { try { yield* b() } finally { log.push('a') } }
var g = a(); g.next(); var r = g.return('q'); log.join() + r.value + r.done
//// yield* over a generator whose next was replaced
var log = [];
function* c() { log.push('c got ' + (yield 1)); yield 2; return 'rc' }
function* b() { var i = c(), real = i.next; i.next = function (v) { log.push('next ' + v); return real.call(this, v + '!') }; return yield* i }
function* a() { return yield* b() }
var g = a(); g.next('p'); g.next('q'); var r = g.next('r'); log.push(r.value, r.done); log.join('|')
//// yield* over a generator whose return and throw were replaced
var log = [];
function* c() { try { yield 1; yield 2 } finally { log.push('c fin') } }
function* b() { var i = c(); i.return = function (v) { log.push('ret ' + v); return { value: 'mine', done: true } }; i.throw = function (e) { log.push('thr ' + e); return { value: 'thrown', done: false } }; yield* i }
function* a() { yield* b() }
var g = a(); g.next(); log.push(g.throw('E').value); var r = g.return('R'); log.push(r.value, r.done); log.join('|')
//// yield*: next is read once, before the first step
var reads = 0;
function* c() { yield 1; yield 2; yield 3 }
function* b() { var i = c(); var real = i.next; Object.defineProperty(i, 'next', { get() { reads++; return real } }); yield* i }
[...b()].join() + ':' + reads
//// yield*: return and throw are looked up on every use
var reads = [];
function* c() { while (true) { try { yield 1 } catch (e) { reads.push('caught') } } }
function* b() { var i = c(); var t = i.throw; Object.defineProperty(i, 'throw', { get() { reads.push('get'); return t } }); yield* i }
var g = b(); g.next(); g.throw(1); g.throw(2); reads.join()
//// yield*: the intrinsic next of one generator with another as the receiver
function* x() { yield 'x1'; yield 'x2' }
var fake = { [Symbol.iterator]() { return this }, next: x.prototype.__proto__.next };
function* a() { try { yield* fake } catch (e) { yield e instanceof TypeError } }
a().next().value
//// yield* a finished generator, and one that finishes at once
function* e() { return 'done' }
var used = e(); used.next();
function* a() { var p = yield* used; var q = yield* e(); return String(p) + q }
var r = a().next(); r.value + r.done
//// return on a generator that was never started, through yield* that has not begun
var log = [];
function* c() { log.push('c'); yield 1 } function* a() { log.push('a'); yield* c() }
var g = a(); var r = g.return(5); log.push(r.value, r.done, g.next().done); log.join()
//// the delegate is started elsewhere first
function* c() { yield 1; yield 2; yield 3 }
var shared = c(); shared.next();
function* a() { yield* shared } function* b() { yield* shared }
var x = a(), y = b(); [x.next().value, y.next().value, x.next().done, y.next().done].join()
//// the delegate is finished from outside while it is delegated to
function* c() { try { yield 1; yield 2 } finally { yield 'fin' } }
var i = c(); function* a() { return ['r', yield* i] }
var g = a(); g.next(); i.return('z'); var r = g.next(); r.value + ':' + r.done
//// a delegate closed from outside gives undefined to yield*
function* c() { yield 1; yield 2 }
var i = c(); function* a() { return [yield* i] }
var g = a(); g.next(); i.return('z'); var r = g.next(); r.value.length + ':' + r.value[0] + ':' + r.done
//// for-of: break closes a chain of for-of generators, innermost last to start and first to finish
var log = [];
function* d(n) { try { if (n) { for (var x of d(n - 1)) yield x } else { yield 1; yield 2 } } finally { log.push(n) } }
for (var v of d(4)) break; log.join()
//// for-of: a throw in the body closes the chain and the error survives
var log = [];
function* d(n) { try { if (n) { for (var x of d(n - 1)) yield x } else yield 1 } finally { log.push(n) } }
try { for (var v of d(3)) throw 'body' } catch (e) { log.push(e) } log.join()
//// for-of: a throw in the body outranks one from the finally of the generator
var log = [];
function* g() { try { yield 1 } finally { log.push('fin'); throw 'from finally' } }
try { for (var v of g()) throw 'body' } catch (e) { log.push(e) } log.join()
//// for-of: after the generator's own error was dropped the generator is finished
function* g() { try { yield 1 } finally { throw 'x' } }
var i = g(), r; try { for (var v of i) throw 'body' } catch (e) { r = e } r + i.next().done
//// for-of: a break outranked by a throw from the finally of the generator
function* g() { try { yield 1 } finally { throw 'from finally' } }
var r; try { for (var v of g()) break; r = 'no' } catch (e) { r = e } r
//// for-of: a finally that yields while the loop is closing leaves the generator suspended
var log = [];
function* g() { try { yield 1 } finally { log.push('f'); yield 'more'; log.push('end') } }
var i = g(); for (var v of i) break; log.push('after'); var r = i.next(); log.push(r.value, r.done); log.join()
//// for-of: a finally that yields while closing for a throw
var log = [];
function* g() { try { yield 1 } finally { log.push('f'); yield 'more'; log.push('end') } }
var i = g(); try { for (var v of i) throw 'E' } catch (e) { log.push(e) } var r = i.next(); log.push(r.value, r.done); log.join()
//// for-of: return from a function inside nested loops closes both, inner first
var log = [];
function* g(n) { try { yield 1; yield 2 } finally { log.push(n) } }
function f() { for (var a of g('outer')) for (var b of g('inner')) return 'ret' }
f() + ':' + log.join()
//// for-of: continue to an outer label closes the inner generator only
var log = [];
function* g(n) { try { yield 1; yield 2 } finally { log.push(n) } }
out: for (var a of g('outer')) { for (var b of g('inner')) { log.push(a); continue out } } log.join()
//// for-of: an error from the generator is not followed by a close
var log = [];
function* g() { try { yield 1; throw 'E' } finally { log.push('fin') } }
try { for (var v of g()) log.push(v) } catch (e) { log.push(e) } log.join()
//// for-of: the loop goes on after a caught error in the body
var log = [];
function* g() { yield 1; yield 2; yield 3 }
for (var v of g()) { try { if (v === 2) throw 'two'; log.push(v) } catch (e) { log.push(e) } } log.join()
//// for-of: a let binding captured on every turn
function* g() { yield 1; yield 2; yield 3 }
var fs = []; for (let v of g()) fs.push(() => v); fs.map((f) => f()).join()
//// for-of: a destructuring head over yielded generators
function* p(i) { yield i; yield i * 2 } function* g() { yield p(1); yield p(5) }
var o = []; for (var [a, b] of g()) o.push(a, b); o.join()
//// for-of over a generator with a return that is null
var log = [];
function* g() { try { yield 1 } finally { log.push('never') } }
var i = g(); i.return = null; for (var v of i) break; log.length + ':' + i.next().done
//// for-of over a generator with a return that is not callable
function* g() { yield 1 }
var i = g(); i.return = 5; var r; try { for (var v of i) break } catch (e) { r = e instanceof TypeError } r
//// for-of: a getter for return runs once and can throw
var log = [];
function* g() { yield 1 }
var i = g(); Object.defineProperty(i, 'return', { get() { log.push('get'); throw 'G' } });
try { for (var v of i) break } catch (e) { log.push(e) }
var j = g(); Object.defineProperty(j, 'return', { get() { log.push('get2'); throw 'G2' } });
try { for (var v of j) throw 'body' } catch (e) { log.push(e) } log.join()
//// destructuring: a partial pattern closes the generator
var log = [];
function* g() { try { yield 1; yield 2; yield 3 } finally { log.push('closed') } }
var [a, b] = g(); log.push(a, b); log.join()
//// destructuring: a pattern that drains the generator does not close it again
var log = [];
function* g() { try { yield 1 } finally { log.push('fin') } }
var [a, b, c] = g(); log.push(a, b, c); log.join('|')
//// destructuring: a rest element drains it, holes step it
var log = [];
function* g() { for (var i = 0; i < 5; i++) { log.push(i); yield i } }
var [, a, ...r] = g(); a + ':' + r.join() + ':' + log.join()
//// destructuring: a rest pattern over a rest pattern
function* g() { yield 1; yield 2; yield 3; yield 4 }
var [a, ...[b, ...c]] = g(); [a, b, c.length, c].join('|')
//// destructuring: rest of an exhausted generator is a new empty array
function* g() { yield 1 }
var [a, b, ...c] = g(); String(b) + c.length + Array.isArray(c)
//// destructuring: a throwing default closes the generator and its error wins
var log = [];
function* g() { try { yield undefined } finally { log.push('fin'); throw 'from finally' } }
function bad() { throw 'default' }
try { var [a = bad()] = g() } catch (e) { log.push(e) } log.join()
//// destructuring: a finally that throws while the pattern closes normally
function* g() { try { yield 1; yield 2 } finally { throw 'from finally' } }
var r; try { var [a] = g(); r = 'no' } catch (e) { r = a + e } r
//// destructuring: an error in next is not followed by a close
var log = [];
function* g() { try { yield 1; throw 'E' } finally { log.push('fin') } }
try { var [a, b] = g() } catch (e) { log.push(e) } log.join()
//// destructuring: an error in the middle of a rest element
var log = [];
function* g() { try { yield 1; yield 2; throw 'E' } finally { log.push('fin') } }
try { var [...a] = g() } catch (e) { log.push(e, a) } log.join('|')
//// destructuring: nested patterns, each with its own generator
var log = [];
function* p(n) { try { yield n; yield n + 1 } finally { log.push(n) } } function* g() { try { yield p(1); yield p(5) } finally { log.push('g') } }
var [[a], [b, c]] = g(); [a, b, c].join() + ':' + log.join()
//// destructuring: assignment targets are evaluated before the step
var log = [];
function* g() { log.push('step1'); yield 1; log.push('step2'); yield 2 }
var o = {}; function t(k) { log.push(k); return o } [t('a').a, t('b').b] = g(); log.join() + o.a + o.b
//// destructuring: parameters taken from a generator inside a generator
function* p() { yield 3; yield 4 } function* g([a, b] = p()) { yield a; yield b } [...g()].join()
//// destructuring across a yield: a generator suspended in the middle of a pattern
function* src() { yield undefined; yield undefined }
function* g() { var [a = yield 'da', b = yield 'db'] = src(); return a + b }
var i = g(); var o = [i.next().value, i.next(1).value, i.next(2).value]; o.join()
//// destructuring suspended in the middle and returned: the source is closed
var log = [];
function* src() { try { yield undefined; yield 2 } finally { log.push('src closed') } }
function* g() { try { var [a = yield 'da', b] = src() } finally { log.push('g fin') } }
var i = g(); i.next(); var r = i.return('R'); log.push(r.value, r.done); log.length > 1
//// spread: several generators in one array, one call, one new
function* g(n) { for (var i = 0; i < n; i++) yield i }
function f() { return arguments.length + ':' + [].slice.call(arguments).join('') } function C() { this.n = arguments.length }
[[...g(3), 'x', ...g(0), ...g(2)].join(''), f(...g(3), 9, ...g(1)), new C(...g(4), ...g(4)).n].join('|')
//// spread: an error in the middle of the generator
var log = [];
function* g() { try { yield 1; throw 'mid' } finally { log.push('fin') } }
try { log.push([0, ...g(), 9]) } catch (e) { log.push(e) } log.join()
//// spread: nested spreads of nested generators
function* d(n) { if (n) yield* [n, ...d(n - 1), ...d(n - 1)] } [...d(4)].join('')
//// spread inside a generator that yields between spreads
function* p() { yield 1; yield 2 } function* g() { return [...p(), yield 'q', ...p()].join() }
var i = g(); i.next(); i.next('A').value
//// spread does not close the generator when it ends
function* g() { yield 1 }
var i = g(), n = 0; i.return = function () { n++; return {} }; [...i].length + ':' + n
//// a generator that resumes itself with next, return and throw
var it, log = [];
function* g() { for (var m of ['next', 'return', 'throw']) { try { it[m](1); log.push('no') } catch (e) { log.push(e instanceof TypeError) } } yield 'alive' }
it = g(); log.push(it.next().value); log.push(it.next().done); log.join()
//// a generator that iterates itself with for-of, spread, yield* and a pattern
var it, log = [];
function* g() { try { for (var x of it) log.push('no') } catch (e) { log.push(e instanceof TypeError) } try { [...it] } catch (e) { log.push(e instanceof TypeError) } try { yield* it } catch (e) { log.push(e instanceof TypeError) } try { var [a] = it } catch (e) { log.push(e instanceof TypeError) } yield 'alive' }
it = g(); log.push(it.next().value); log.join()
//// a generator resumed from inside the generator it delegates to
var outer, log = [];
function* inner() { try { outer.next() } catch (e) { log.push(e instanceof TypeError) } yield 'inner'; try { outer.return() } catch (e) { log.push(e instanceof TypeError) } }
function* g() { yield* inner(); yield 'end' }
outer = g(); log.push(outer.next().value, outer.next().value); log.join()
//// two generators that resume each other
var a, b, log = [];
function* A() { log.push('A1'); log.push(b.next().value); yield 'a1'; log.push('A2'); yield 'a2' }
function* B() { log.push('B1'); try { a.next() } catch (e) { log.push(e instanceof TypeError) } yield 'b1'; log.push(a.next().value); yield 'b2' }
a = A(); b = B(); log.push(a.next().value); log.push(b.next().value); log.join()
//// a generator resumed from a getter, with a loop over it around
function* g() { yield 1; yield 2; yield 3 }
var i = g(); var o = { get v() { return i.next().value } }; var s = []; for (var x of i) s.push(x, o.v); s.join('|')
//// a generator resumed from toString and valueOf inside its own consumer
function* g() { var n = 0; while (true) yield ++n }
var i = g(); var o = { valueOf() { return i.next().value }, toString() { return 's' + i.next().value } }; [o + 1, `${o}`, o * 10, i.next().value].join()
//// a generator resumed from a Proxy get trap, and one running under it
function* g() { while (true) yield* h() } function* h() { yield 'h1'; yield 'h2' }
var i = g(); var p = new Proxy({}, { get(t, k) { return k + i.next().value } }); [p.a, p.b, p.c, i.next().value].join()
//// a generator as the iterator behind a Proxy
function* g() { yield 1; yield 2 }
var r; var p = new Proxy(g(), {}); try { r = [...p].join() } catch (e) { r = e instanceof TypeError } r
//// a Proxy around a generator that binds its methods
var log = [];
function* g() { try { yield 1; yield 2; yield 3 } finally { log.push('fin') } }
var i = g(); var p = new Proxy(i, { get(t, k) { log.push(String(k)); var v = t[k]; return typeof v === 'function' ? v.bind(t) : v } });
for (var x of p) { log.push(x); if (x === 2) break } log.join('|')
//// a generator resumed from a sort comparator, whose values come from yield*
function* bits() { yield* [1, -1, 1]; yield* bits() }
var i = bits(), n = 0; var a = [3, 1, 2, 5, 4]; a.sort(function (x, y) { n++; var b = i.next().value; return (x - y) * b * b }); a.join()
//// Array.from over a deep chain, with a mapper that runs another chain
function* d(n) { if (n) { yield n; yield* d(n - 1) } }
Array.from(d(4), function (x) { return [...d(x)].length }).join()
//// Array.from: a throwing mapper closes the chain
var log = [];
function* d(n) { try { if (n) yield* d(n - 1); else { yield 1; yield 2 } } finally { log.push(n) } }
try { Array.from(d(2), function () { throw 'map' }) } catch (e) { log.push(e) } log.join()
//// Map and Set built from a delegating generator
function* e() { yield ['a', 1]; yield ['b', 2] } function* g() { yield* e(); yield ['c', 3] }
new Map(g()).size + ':' + new Set(g()).size
//// next called through call, apply, bind and Reflect.apply
function* g() { var r = []; for (var i = 0; i < 5; i++) r.push(yield i); return r.join() }
var i = g(), n = i.next, b = n.bind(i, 'bound'); n.call(i); n.call(i, 'c'); n.apply(i, ['a']); b(); Reflect.apply(n, i, ['r']); n.call(i, 'last').value
//// a bound next driven by for-of
function* g() { yield 1; yield 2; return 3 }
var i = g(); var o = { [Symbol.iterator]() { return { next: i.next.bind(i) } } }; [...o].join() + ':' + i.next().done
//// return and throw taken off the prototype and bound
var log = [];
function* g() { try { yield 1 } catch (e) { log.push('c' + e); yield 2 } finally { log.push('f') } }
var i = g(); i.next(); var t = i.throw.bind(i), r = i.return.bind(i); log.push(t('E').value); log.push(r('R').value); log.join()
//// next with extra and missing arguments
function* g() { var a = yield; var b = yield; return [a, b, arguments.length].join('|') }
var i = g(7, 8); i.next(); i.next(1, 2, 3); i.next().value
//// next in the middle of an expression keeps the operands under it
function* g() { yield 10; yield 20; yield 30 }
var i = g(); function f(a, b, c) { return a + ',' + b + ',' + c } 1 + i.next().value * 2 + f(i.next().value, 'm', i.next().value)
//// next in the arguments of a super call and of new
function* g() { yield 'x'; yield 'y' }
var i = g(); class A { constructor(v) { this.v = v; this.nt = new.target === B } } class B extends A { constructor() { super(i.next().value) } }
var b = new B(); b.v + b.nt + new A(i.next().value).v
//// new.target and this inside and after a generator body run from a constructor
function* g() { yield new.target === undefined; yield typeof this }
function C() { this.a = [...g()]; this.nt = new.target === C } var c = new C(); c.a.join() + c.nt
//// new on next is a TypeError
function* g() { yield 1 } var i = g(), r; try { new i.next() } catch (e) { r = e instanceof TypeError } r + ':' + i.next().value
//// an exception crosses generator, plain function and constructor frames
var log = [];
function thrower() { throw 'deep' }
class K { constructor() { this.nt = new.target; for (var x of g3()) ; } }
function* g3() { try { yield* g2() } finally { log.push('g3') } }
function* g2() { try { plain() } finally { log.push('g2') } }
function plain() { try { [...g1()] } finally { log.push('plain') } }
function* g1() { try { thrower(); yield 1 } finally { log.push('g1') } }
try { new K() } catch (e) { log.push(e) } class N { constructor() { this.ok = new.target === N } } log.push(new N().ok); log.join()
//// an exception caught halfway, and every generator above still works
var log = [];
function* c(n) { yield n; throw 'c' + n } function* b() { for (var i = 0; i < 3; i++) { try { yield* c(i) } catch (e) { log.push(e) } } } function* a() { yield* b(); yield 'end' }
[...a()].join() + ':' + log.join()
//// an async function called from a generator body, and a generator inside it
var log = [];
async function f(n) { for (var x of g(n)) log.push('f' + x); await null; log.push('resumed'); for (var y of g(n)) log.push('r' + y); return n }
function* g(n) { yield n; yield* [n + 1] }
function* outer() { var p = f(1); log.push('called'); yield p; yield 'o2' }
var it = outer(); it.next().value.then(function (v) { log.push('then ' + v) }); log.push(it.next().value);
//@@
log.join()
//// an async function that throws under a generator, before and after its await
var log = [];
async function f(early) { if (early) throw 'early'; await null; throw 'late' }
function* g() { yield f(true); yield f(false) }
for (var p of g()) p.catch(function (e) { log.push(e) }); log.push('sync end');
//@@
log.join()
//// an await inside a for-of over a chain keeps the chain suspended in between
var log = [];
function* d(n) { try { if (n) yield* d(n - 1); else { yield 'a'; yield 'b' } } finally { log.push('fin' + n) } }
async function f() { for (var x of d(2)) { log.push(x); await null; log.push('after ' + x); if (x === 'b') break } return 'done' }
f().then(function (v) { log.push(v) }); log.push('sync');
//@@
log.join()
//// a rejected await inside a for-of closes the chain
var log = [];
function* d(n) { try { if (n) yield* d(n - 1); else { yield 1; yield 2 } } finally { log.push('fin' + n) } }
async function f() { try { for (var x of d(2)) await Promise.reject('no') } catch (e) { log.push('caught ' + e) } }
f(); log.push('sync');
//@@
log.join()
//// spread and patterns over generators inside async functions, in order with other jobs
var log = [];
function* g() { log.push('g1'); yield 1; log.push('g2'); yield 2 }
async function f(n) { var [a, ...r] = g(); log.push(n + ':' + a + r); await null; log.push(n + [...g()]) }
f('x'); f('y'); Promise.resolve().then(function () { log.push('job') });
//@@
log.join('|')
//// for await over a sync chain, with a break
var log = [];
function* d(n) { try { if (n) yield* d(n - 1); else { yield 1; yield Promise.resolve(2); yield 3 } } finally { log.push('fin' + n) } }
async function f() { for await (var x of d(2)) { log.push(x); if (x === 2) break } log.push('out') }
f(); Promise.resolve().then(function () { log.push('j1') }).then(function () { log.push('j2') }).then(function () { log.push('j3') });
//@@
log.join()
//// for await: a rejected value from a sync chain
var log = [];
function* d(n) { try { if (n) yield* d(n - 1); else { yield 1; yield Promise.reject('R'); yield 3 } } finally { log.push('fin' + n) } }
async function f() { try { for await (var x of d(1)) log.push(x) } catch (e) { log.push('caught ' + e) } }
f();
//@@
log[0] + log[log.length - 1]
//// async generators delegating to each other and to a sync chain
var log = [];
function* s() { yield 's1'; yield 's2'; return 'rs' }
async function* b() { log.push('b:' + (yield* s())); yield 'b1'; return 'rb' } async function* a() { log.push('a:' + (yield* b())); yield 'a1' }
(async function () { for await (var x of a()) log.push(x) })().then(function () { log.push('end') }); Promise.resolve().then(function () { log.push('job') });
//@@
log.join()
//// async generator: queued requests, and return through yield* with finally
var log = [];
async function* b() { try { yield 1; yield 2 } finally { log.push('b fin'); await null; log.push('b fin 2') } }
async function* a() { try { yield* b() } finally { log.push('a fin') } }
var i = a(); function show(n) { return function (r) { log.push(n + JSON.stringify(r)) } }
i.next().then(show('1')); i.return('R').then(show('2')); i.next().then(show('3'));
//@@
log.join('|')
//// async generator body that runs sync generators between awaits
var log = [];
function* s(n) { try { yield n; yield n + 1 } finally { log.push('s' + n) } }
async function* a() { for (var x of s(1)) { await null; yield x } var [y] = s(5); yield y; yield [...s(7)].length }
(async function () { for await (var x of a()) log.push(x) })();
//@@
log.join()
//// a generator run from a promise job, suspended across jobs
var log = [];
function* d(n) { if (n) { yield n; yield* d(n - 1) } } var i = d(3);
function step() { var r = i.next(); log.push(r.done ? 'end' : r.value); if (!r.done) return Promise.resolve().then(step) } step();
//@@
log.join()
//// a generator started in one step and finished in the next
var log = []; function* c() { try { yield 1; yield 2 } finally { log.push('fin') } } function* a() { yield* c() } var i = a(); i.next().value
//@@
log.push(i.next().value); log.push(i.return('R').value); log.join()
//// deep yield*: 400 levels, all values, all returns
function* d(n) { if (!n) { yield 'leaf'; return 0 } return 1 + (yield* d(n - 1)) }
var i = d(400); i.next().value + i.next().value
//// deep yield*: 400 levels, values received at the bottom
function* d(n) { if (!n) { var s = 0, v; while ((v = yield s) !== 'stop') s += v; return s } return yield* d(n - 1) }
var i = d(400); i.next(); for (var k = 1; k <= 20; k++) i.next(k); i.next('stop').value
//// deep for-of: 800 levels, drained
function* d(n) { if (n) { for (var x of d(n - 1)) yield x + 1 } else yield 0 } var s = 0; for (var v of d(800)) s += v; s
//// deep for-of: 400 levels, a break closes every one
var c = 0; function* d(n) { try { if (n) { for (var x of d(n - 1)) yield x } else { yield 1; yield 2 } } finally { c++ } } for (var v of d(400)) break; c
//// deep yield*: 400 levels, return and throw close every one
var c = 0; function* d(n) { try { if (n) yield* d(n - 1); else yield 1 } finally { c++ } }
var g = d(400); g.next(); var r = g.return('R').value; var h = d(400); h.next(); try { h.throw('T') } catch (e) { r += e } r + c
//// deep next(): 400 levels of explicit calls
function* d(n) { if (n) { var i = d(n - 1), r; while (!(r = i.next()).done) yield r.value + 1; return r.value } yield 0; return 'ret' } var i = d(400); i.next().value + i.next().value
//// deep spread, pattern and rest: 400 levels each
function* s(n) { if (n) yield [...s(n - 1)][0] + 1; else yield 0 } function* p(n) { if (n) { var [a] = p(n - 1); yield a + 1 } else yield 0 } function* r(n) { if (n) { var [...a] = r(n - 1); yield a[0] + 1 } else yield 0 }
[[...s(400)][0], p(400).next().value, r(400).next().value].join()
//// deep: a plain function and a generator taking turns
function f(n) { if (!n) return 0; for (var x of g(n - 1)) return x + 1 } function* g(n) { yield f(n) } f(400)
//// deep: an error at the bottom, caught at the top, over and over
function* d(n) { if (n) yield* d(n - 1); else throw 'bottom' } var c = 0; for (var i = 0; i < 20; i++) try { [...d(300)] } catch (e) { c++ } c
//// infinite recursion through yield*, for-of, spread, a pattern and next() can be caught
var r = []; function t(f) { try { f(); r.push('no') } catch (e) { r.push('caught') } }
function* a() { yield* a() } function* b() { for (var x of b()) yield x } function* c() { yield [...c()] } function* d() { var [x] = d(); yield x } function* e() { yield e().next() }
t(function () { a().next() }); t(function () { b().next() }); t(function () { c().next() }); t(function () { d().next() }); t(function () { e().next() }); function* ok() { yield* [1, 2] } r.push([...ok()].length); r.join()
//// infinite recursion that catches at every level still ends
var n = 0; function* a() { try { yield* a() } catch (e) { n++; throw e } } var r; try { a().next() } catch (e) { r = 'caught' } r + (n > 100)
//// walking a tree with a recursive generator
function T(v, l, r) { this.v = v; this.l = l; this.r = r } T.prototype[Symbol.iterator] = function* () { if (this.l) yield* this.l; yield this.v; if (this.r) yield* this.r };
function build(a, b) { if (a > b) return null; var m = (a + b) >> 1; return new T(m, build(a, m - 1), build(m + 1, b)) } [...build(1, 60)].join()
//// permutations
function* perm(a, n = a.length) { if (n <= 1) yield a.slice(); else for (let i = 0; i < n; i++) { yield* perm(a, n - 1); const j = n % 2 ? 0 : i; [a[n - 1], a[j]] = [a[j], a[n - 1]] } } var c = []; for (const p of perm(['a', 'b', 'c', 'd'])) c.push(p.join('')); c.length + ':' + new Set(c).size + ':' + c[5]
//// a sieve made of nested generators
function* from(n) { while (true) yield n++ } function* filter(s, p) { for (var x of s) if (x % p) yield x } function* primes() { var s = from(2); while (true) { var p = s.next().value; yield p; s = filter(s, p) } } var o = []; for (var p of primes()) { if (p > 100) break; o.push(p) } o.join()
//// a bound function recurses as deep as a plain one
function f(n) { return n ? f.bind(null, n - 1)() : 'bottom' } f(400)
//// bound functions: this, arguments, new and errors
function F(a, b) { if (new.target) { this.s = a + b; return } return [this && this.k, a, b].join() }
var B = F.bind({ k: 1 }, 'p').bind(null, 'q'); var r = [B(), new B().s, new B() instanceof F]; class K {} var KB = K.bind(null); try { KB() } catch (e) { r.push(e instanceof TypeError) } r.push(new KB() instanceof K); r.join('|')
//// a bound async function and a bound generator function
var log = []; async function f(a) { log.push('in' + a); await null; log.push('out' + a) } var b = f.bind(null, 1); b().then(function () { log.push('then') }); log.push('sync'); function* g(a, b) { yield a; yield b } log.push([...g.bind(null, 'x')('y')].join(''));
//@@
log.join()
//// collections while a deep chain is suspended
function* d(n) { var keep = { n: n, s: 'k' + n }; if (n) { var r = yield* d(n - 1); return r + (keep.s === 'k' + n) } yield keep.s; return 0 }
var i = d(300); var a = i.next().value; var junk = []; for (var k = 0; k < 30000; k++) junk = [{ k: k }, junk.length]; a + i.next().value
//// collections in the middle of resuming and closing a chain
var c = 0; function junk() { for (var k = 0, j; k < 40; k++) j = { a: [k], s: 'x' + k }; return j.a[0] }
function* d(n) { var o = { v: n }; try { junk(); if (n) { for (var x of d(n - 1)) { junk(); yield x + o.v } } else yield 0 } finally { junk(); c += o.v } }
var s = 0; for (var v of d(150)) { s += v; break } s + ':' + c
//// return at a yield in a pattern default closes the source
var log = []; function* src() { try { yield undefined; yield 2 } finally { log.push('closed') } }
function* g() { var [a = yield 1, b] = src() } var i = g(); i.next(); log.push(i.return('R').value); log.join()
//// return at a yield in a pattern: a finally that throws after the close
var log = []; function* src() { try { yield undefined; yield 2 } finally { log.push('closed') } }
function* g() { try { try { var [a = yield 1, b] = src() } finally { log.push('f'); throw 'F' } } catch (e) { log.push('c' + e) } } var i = g(); i.next(); log.push(i.return('R').value); log.join()
//// return with operands pending and a finally that yields
var log = []; function f(a, b, c) { return a + b + c } function* g() { try { log.push(f(1, 2, yield 3)) } finally { log.push(f(4, yield 5, 6)); } }
var i = g(); i.next(); log.push(i.return('R').value); var r = i.next(7); log.push(r.value, r.done); log.join()
//// return with operands pending: a for-of in a try
var log = []; function* src() { try { yield 1; yield 2 } finally { log.push('closed') } } function f() {}
function* g() { try { for (var x of src()) f(1, yield x) } finally { log.push('f') } } var i = g(); i.next(); log.push(i.return('R').value); log.join()
//// return with operands pending: a try in a for-of
var log = []; function* src() { try { yield 1; yield 2 } finally { log.push('closed') } } function f() {}
function* g() { for (var x of src()) try { f(1, yield x) } finally { log.push('f') } } var i = g(); i.next(); log.push(i.return('R').value); log.join()
//// return with operands pending under yield*
var log = []; function* src() { try { yield 1; yield 2 } finally { log.push('closed') } } function f() {}
function* g() { for (var x of src()) f([1, yield* src()]) } var i = g(); i.next(); log.push(i.return('R').value); log.join()
//// return at a yield in a rest pattern's neighbour target
var log = []; function* src(n) { try { yield 1; yield 2 } finally { log.push('closed') } } 
function* g() { var o = {}; [o.a, o[yield 5]] = src() } var i = g(); i.next(); log.push(i.return('R').value); log.join()
//// return at a yield in a pattern: the close throws
var log = []; function* src() { try { yield undefined; yield 2 } finally { throw 'S' } }
function* g() { try { var [a = yield 1, b] = src() } catch (e) { log.push('c' + e); return 'x' } } var i = g(); i.next(); log.push(i.return('R').value); log.join()
//// return at a yield in nested patterns closes both
var log = []; function* src(n) { try { yield n ? undefined : src(1); yield 2 } finally { log.push('closed' + n) } }
function* g() { var [[a = yield 1]] = src(0) } var i = g(); i.next(); log.push(i.return('R').value); log.join()
//// return with operands pending in a switch and a for-in in a for-of
var log = []; function* src() { try { yield 1; yield 2 } finally { log.push('closed') } } function f() {}
function* g() { for (var x of src()) switch (x) { case 1: for (var k in { a: 1 }) f(k, yield k) } } var i = g(); i.next(); log.push(i.return('R').value); log.join()
//// return with operands pending in a finally that holds an exception
var log = []; function* src() { try { yield 1; yield 2 } finally { log.push('closed') } } function f() {}
function* g() { for (var x of src()) { try { throw 'T' } finally { f(9, yield x) } } } var i = g(); i.next(); log.push(i.return('R').value); log.join()
//// async generator: return with operands pending in a for-of
var log = []; function* src() { try { yield 1; yield 2 } finally { log.push('closed') } } function f() {}
async function* g() { for (var x of src()) f(1, yield x) } var i = g(); i.next(); i.return('R').then(function (r) { log.push(r.value) });
//@@
log.join()
//// async generator: return with operands pending in a for await
var log = []; async function* src() { try { yield 1; yield 2 } finally { log.push('closed') } } function f() {}
async function* g() { for await (var x of src()) f(1, yield x) } var i = g(); i.next(); i.return('R').then(function (r) { log.push(r.value) });
//@@
log.join()
//// return with operands pending in a template literal
var log = []; function* src() { try { yield 1; yield 2 } finally { log.push('closed') } } function f() {}
function* g() { for (var x of src()) { let y = `${x}${yield x}`; } } var i = g(); i.next(); log.push(i.return('R').value); log.join()
//// continue in a finally drops a return that left a for-in
function f(){ var n=0; for (var k in {a:1,b:2}) { try { for (var j in {x:1}) return 1 } finally { n++; continue } } return n } f()
//// continue in a finally drops a return that left a yield's operands
function f(){} function* g(){ for (var k in {a:1,b:2}) { try { f(1, yield k) } finally { continue } } } var i=g(); var o=[i.next().value]; var r=i.return(3); o.push(r.value,r.done); r=i.return(4); o.push(r.value,r.done); o.join()
//// return in a finally over a return that left a for-in closes the outer iterator
var c=0; function f(){ for (var k of {[Symbol.iterator](){return this}, next(){return {value:1,done:false}}, return(){c++; return {}}}) { try { for (var j in {x:1}) return 1 } finally { return 2 } } } [f(),c].join()
//// break in a finally over a return that left a for-in closes the outer iterator
var c=0; function f(){ for (var k of {[Symbol.iterator](){return this}, next(){return {value:1,done:false}}, return(){c++; return {}}}) { try { for (var j in {x:1}) return 1 } finally { break } } return 'e' } [f(),c].join()
//// return through two finally blocks and four loops
var log=[]; function* s(n){ try { yield n; yield n } finally { log.push('s'+n) } }
function f(){ for (var a of s(1)) { try { for (var b in {x:1}) for (var c of s(2)) { try { switch (1) { case 1: for (var d of s(3)) return 'R' } } finally { log.push('f1'); for (var e of s(4)) break } } } finally { log.push('f2'); switch (2) { case 2: log.push('sw') } } } } log.push(f()); log.join()
//// a finally that yields in the middle of a return with loops open
var log=[]; function* s(n){ try { yield n; yield n } finally { log.push('s'+n) } } function id(a,b){ return b }
function* f(){ for (var a of s(1)) { try { for (var b in {x:1}) for (var c of s(2)) id(0, yield 'y') } finally { log.push(id(1, yield 'fy')); for (var e of s(4)) id(id(1, 2), yield 'fz') } } }
var i=f(); log.push(i.next().value, i.return('R1').value, i.next('n').value); var r=i.return('R2'); log.push(r.value, r.done); log.join()
//// infinite recursion through Array.from over a generator and a sort comparator can be caught, twice
function MIX(f) { [2, 1].sort(() => { f(); return 0 }) }
function* d(n) { yield Array.from(d2(n))[0] } function* d2(n) { MIX(() => { for (var x of d(n + 1)); }); yield 0 }
var r = []; for (var k = 0; k < 2; k++) try { for (var x of d(0)); r.push('no') } catch (e) { r.push(e instanceof Error) }
function* ok(n) { if (n) yield* ok(n - 1); else yield 'on' } r.push(ok(300).next().value); r.join()
//// infinite recursion through Array.from over a generator and a getter can be caught, twice
function MIX(f) { return { get a() { return f() } }.a }
function* d(n) { yield Array.from(d2(n))[0] } function* d2(n) { MIX(() => { for (var x of d(n + 1)); }); yield 0 }
var r = []; for (var k = 0; k < 2; k++) try { for (var x of d(0)); r.push('no') } catch (e) { r.push(e instanceof Error) }
function* ok(n) { if (n) yield* ok(n - 1); else yield 'on' } r.push(ok(300).next().value); r.join()
//// infinite recursion through Array.from over a generator and a Proxy trap can be caught, twice
function MIX(f) { return new Proxy({}, { get() { return f() } }).a }
function* d(n) { yield Array.from(d2(n))[0] } function* d2(n) { MIX(() => { for (var x of d(n + 1)); }); yield 0 }
var r = []; for (var k = 0; k < 2; k++) try { for (var x of d(0)); r.push('no') } catch (e) { r.push(e instanceof Error) }
function* ok(n) { if (n) yield* ok(n - 1); else yield 'on' } r.push(ok(300).next().value); r.join()
//// infinite recursion through Array.from over a generator and all of them in turn can be caught, twice
var turn = 0; function MIX(f) { switch (turn++ % 3) { case 0: [2, 1].sort(() => { f(); return 0 }); break; case 1: return { get a() { return f() } }.a; default: return new Proxy({}, { has() { f() } }) && ('a' in new Proxy({}, { has() { f(); return true } })) } }
function* d(n) { yield Array.from(d2(n))[0] } function* d2(n) { MIX(() => { for (var x of d(n + 1)); }); yield 0 }
var r = []; for (var k = 0; k < 2; k++) try { for (var x of d(0)); r.push('no') } catch (e) { r.push(e instanceof Error) }
function* ok(n) { if (n) yield* ok(n - 1); else yield 'on' } r.push(ok(300).next().value); r.join()
//// infinite recursion through a replaced next and a sort comparator can be caught, twice
function MIX(f) { [2, 1].sort(() => { f(); return 0 }) }
function wrap(i) { var o = i.next; i.next = function (v) { return Reflect.apply(o, this, [v]) }; return i } function* d(n) { MIX(() => { for (var x of wrap(d(n + 1))); }); yield* wrap(d(n + 1)) }
var r = []; for (var k = 0; k < 2; k++) try { for (var x of d(0)); r.push('no') } catch (e) { r.push(e instanceof Error) }
function* ok(n) { if (n) yield* ok(n - 1); else yield 'on' } r.push(ok(300).next().value); r.join()
//// infinite recursion through a replaced next and a getter can be caught, twice
function MIX(f) { return { get a() { return f() } }.a }
function wrap(i) { var o = i.next; i.next = function (v) { return Reflect.apply(o, this, [v]) }; return i } function* d(n) { MIX(() => { for (var x of wrap(d(n + 1))); }); yield* wrap(d(n + 1)) }
var r = []; for (var k = 0; k < 2; k++) try { for (var x of d(0)); r.push('no') } catch (e) { r.push(e instanceof Error) }
function* ok(n) { if (n) yield* ok(n - 1); else yield 'on' } r.push(ok(300).next().value); r.join()
//// infinite recursion through a replaced next and a Proxy trap can be caught, twice
function MIX(f) { return new Proxy({}, { get() { return f() } }).a }
function wrap(i) { var o = i.next; i.next = function (v) { return Reflect.apply(o, this, [v]) }; return i } function* d(n) { MIX(() => { for (var x of wrap(d(n + 1))); }); yield* wrap(d(n + 1)) }
var r = []; for (var k = 0; k < 2; k++) try { for (var x of d(0)); r.push('no') } catch (e) { r.push(e instanceof Error) }
function* ok(n) { if (n) yield* ok(n - 1); else yield 'on' } r.push(ok(300).next().value); r.join()
//// infinite recursion through a replaced next and all of them in turn can be caught, twice
var turn = 0; function MIX(f) { switch (turn++ % 3) { case 0: [2, 1].sort(() => { f(); return 0 }); break; case 1: return { get a() { return f() } }.a; default: return new Proxy({}, { has() { f() } }) && ('a' in new Proxy({}, { has() { f(); return true } })) } }
function wrap(i) { var o = i.next; i.next = function (v) { return Reflect.apply(o, this, [v]) }; return i } function* d(n) { MIX(() => { for (var x of wrap(d(n + 1))); }); yield* wrap(d(n + 1)) }
var r = []; for (var k = 0; k < 2; k++) try { for (var x of d(0)); r.push('no') } catch (e) { r.push(e instanceof Error) }
function* ok(n) { if (n) yield* ok(n - 1); else yield 'on' } r.push(ok(300).next().value); r.join()
//// infinite recursion through async generators and a sort comparator rejects, and the machine goes on
function MIX(f) { [2, 1].sort(() => { f(); return 0 }) }
var r = [];
async function* d(n) { MIX(() => { d(n + 1).next().catch(e => { if (!r.length) r.push(e instanceof Error) }) }); yield 0 }
async function* s(n) { yield* s(n + 1) } async function* w(n) { for await (var x of w(n + 1)) yield x }
async function* z(n) { MIX(() => { s(0).next().catch(e => r.push('s' + (e instanceof Error))) }); for await (var x of w(0)) yield x }
try { d(0).next().catch(e => r.push(e instanceof Error)) } catch (e) { r.push(e instanceof Error) }
z(0).next().catch(e => r.push('w' + (e instanceof Error)));
//@@
function* ok(n) { if (n) yield* ok(n - 1); else yield 'on' } r.push(ok(300).next().value); r.sort().join()
//// infinite recursion through async generators and a getter rejects, and the machine goes on
function MIX(f) { return { get a() { return f() } }.a }
var r = [];
async function* d(n) { MIX(() => { d(n + 1).next().catch(e => { if (!r.length) r.push(e instanceof Error) }) }); yield 0 }
async function* s(n) { yield* s(n + 1) } async function* w(n) { for await (var x of w(n + 1)) yield x }
async function* z(n) { MIX(() => { s(0).next().catch(e => r.push('s' + (e instanceof Error))) }); for await (var x of w(0)) yield x }
try { d(0).next().catch(e => r.push(e instanceof Error)) } catch (e) { r.push(e instanceof Error) }
z(0).next().catch(e => r.push('w' + (e instanceof Error)));
//@@
function* ok(n) { if (n) yield* ok(n - 1); else yield 'on' } r.push(ok(300).next().value); r.sort().join()
//// infinite recursion through async generators and a Proxy trap rejects, and the machine goes on
function MIX(f) { return new Proxy({}, { get() { return f() } }).a }
var r = [];
async function* d(n) { MIX(() => { d(n + 1).next().catch(e => { if (!r.length) r.push(e instanceof Error) }) }); yield 0 }
async function* s(n) { yield* s(n + 1) } async function* w(n) { for await (var x of w(n + 1)) yield x }
async function* z(n) { MIX(() => { s(0).next().catch(e => r.push('s' + (e instanceof Error))) }); for await (var x of w(0)) yield x }
try { d(0).next().catch(e => r.push(e instanceof Error)) } catch (e) { r.push(e instanceof Error) }
z(0).next().catch(e => r.push('w' + (e instanceof Error)));
//@@
function* ok(n) { if (n) yield* ok(n - 1); else yield 'on' } r.push(ok(300).next().value); r.sort().join()
//// infinite recursion through async generators and all of them in turn rejects, and the machine goes on
var turn = 0; function MIX(f) { switch (turn++ % 3) { case 0: [2, 1].sort(() => { f(); return 0 }); break; case 1: return { get a() { return f() } }.a; default: return new Proxy({}, { has() { f() } }) && ('a' in new Proxy({}, { has() { f(); return true } })) } }
var r = [];
async function* d(n) { MIX(() => { d(n + 1).next().catch(e => { if (!r.length) r.push(e instanceof Error) }) }); yield 0 }
async function* s(n) { yield* s(n + 1) } async function* w(n) { for await (var x of w(n + 1)) yield x }
async function* z(n) { MIX(() => { s(0).next().catch(e => r.push('s' + (e instanceof Error))) }); for await (var x of w(0)) yield x }
try { d(0).next().catch(e => r.push(e instanceof Error)) } catch (e) { r.push(e instanceof Error) }
z(0).next().catch(e => r.push('w' + (e instanceof Error)));
//@@
function* ok(n) { if (n) yield* ok(n - 1); else yield 'on' } r.push(ok(300).next().value); r.sort().join()
//// return through nested finally with loops and yields
var log = []; function* inner() { try { yield 1; yield 2; } finally { log.push('i'); yield 'fi'; log.push('i2'); } } function* g() { for (var k of [1, 2]) { try { for (var v of inner()) yield v; } finally { log.push('o' + k); if (k === 1) continue; } } return 'end'; } var it = g(), r = []; r.push(it.next().value, JSON.stringify(it.return('R')), JSON.stringify(it.next()), JSON.stringify(it.next()), JSON.stringify(it.next()), JSON.stringify(it.return('S')), JSON.stringify(it.next())); r.join() + '|' + log.join()
//// yield inside an expression with many operands, then return
var closed = 0; var src = { [Symbol.iterator]() { return { next() { return { value: 1, done: false }; }, return() { closed++; return {}; } }; } }; function* g() { for (var x of src) { var a = [1, 2, ...[3], f(4, yield x, 5)]; } } function f() { return 0; } var it = g(); it.next(); it.next(); JSON.stringify(it.return(7)) + closed
//// yield in a pattern default closes the pattern's iterator
var log = []; function mk(n) { return { [Symbol.iterator]() { return { i: 0, next() { return { value: undefined, done: false }; }, return() { log.push(n); return {}; } }; } }; } function* g() { var [a = yield 1, [b = yield 2] = mk('in')] = mk('out'); return 'x'; } var i1 = g(); i1.next(); i1.return(); var i2 = g(); i2.next(); i2.next(); i2.return(); var i3 = g(); i3.next(); i3.next(); try { i3.throw(new Error('t')); } catch (e) { log.push(e.message); } log.join()
//// return method that throws while closing for a throw
function* g() { try { yield 1; } finally { throw new Error('from finally'); } } var r = []; try { for (var x of g()) throw new Error('body'); } catch (e) { r.push(e.message); } try { for (var x of g()) break; } catch (e) { r.push(e.message); } try { var [a] = g(); } catch (e) { r.push(e.message); } r.join()
//// a finally that yields while a for-of is broken out of
var log = []; function* g() { try { yield 1; } finally { log.push('a'); yield 'ignored'; log.push('b'); } } for (var x of g()) break; var it = g(); it.next(); log.push(JSON.stringify(it.return(5)), JSON.stringify(it.next()), JSON.stringify(it.next())); log.join()
//// yield star over yield star over a hand-written iterator
var log = []; var h = { [Symbol.iterator]() { return this; }, next(v) { log.push('n' + v); return { value: v, done: v === 3 }; }, return(v) { log.push('r' + v); return { value: v + 1, done: true }; }, throw(e) { log.push('t' + e); return { value: 'T', done: false }; } }; function* a() { return yield* h; } function* b() { var x = yield* a(); log.push('x' + x); return x; } function* c() { yield* b(); yield 'after'; } var it = c(); var o = [it.next(1), it.next(2), it.throw('E'), it.next(3), it.return(8)]; var i2 = c(); i2.next(0); o.push(i2.return(10)); JSON.stringify(o) + log.join()
//// raw results pass through yield star untouched
var res = { value: 1, done: false, extra: 'kept' }; function* g() { yield* { [Symbol.iterator]() { return { next() { return res; } }; } }; } function* o() { yield* g(); } o().next() === res
//// reentry
var it; function* g() { try { it.next(); } catch (e) { yield e.name; } yield* { [Symbol.iterator]() { return { next() { try { it.return(); } catch (e) { return { value: 'in ' + e.name, done: false }; } } }; } }; } it = g(); [it.next().value, it.next().value].join()
//// recursion through bound functions
function f(n) { return n === 0 ? 0 : 1 + f.bind(null, n - 1)(); } var B = function (n) { this.n = n; if (n > 0) this.k = new (B.bind(null, n - 1))(); }; f(100) + ',' + new B(3).k.k.n + ',' + (new (B.bind(null, 1))() instanceof B)
//// bound new.target and derived constructors
class A { constructor() { this.t = new.target.name; } } class D extends A { constructor(...a) { super(...a); this.a = a.join(); } } var b = D.bind(null, 1, 2); var x = new b(3); class E extends b {} var r = []; r.push(x.t, x.a); try { r.push(new E(4).a); } catch (e) { r.push(e.name); } r.push(Reflect.construct(b, [5], A).t); r.join()
//// bound generator functions and methods
function* g(a, b) { yield a; yield b; yield this.z; } var o = { z: 9 }; var bg = g.bind(o, 1); var n = bg(2); var nx = n.next.bind(n); [nx().value, nx().value, [...n].join(), nx().done].join()
//// next called through call, apply, Reflect and a proxy
function* g() { var x = 0; while (x < 9) x += yield x; } var it = g(); var P = new Proxy(it.next, {}); [it.next.call(it).value, it.next.apply(it, [1]).value, Reflect.apply(it.next, it, [2]).value, P.call(it, 3).value, [4].map(it.next, it)[0].value].join()
//// spread of generators into calls, arrays, constructors with errors halfway
function* g(n) { for (var i = 0; i < n; i++) { if (i === 3) throw new RangeError('at' + i); yield i; } } var r = [Math.max(...g(3), ...g(2), 7), [...g(2), ...g(3)].join(), new Array(...g(3)).length]; try { [...g(2), ...g(9)]; } catch (e) { r.push(e.message); } try { Math.max(1, ...g(5)); } catch (e) { r.push(e.message); } r.join()
//// rest patterns pulling from generators
function* g(n) { while (n) yield n--; } var [a, ...[b, ...c]] = g(5), { length: L, ...q } = [...g(2)]; function f([x, ...y], ...[z, ...w]) { return [x, y, z, w].join('/'); } a + ',' + b + ',' + c + ',' + L + JSON.stringify(q) + f(g(3), ...g(4))
//// async function awaiting inside generator loops
var out = []; async function f() { function* g() { try { yield 1; yield 2; } finally { out.push('fin'); } } for (var x of g()) { out.push(await x); if (x === 1) await null; else break; } var [y] = g(); return y; } async function top() { out.push(await f()); return out.join(); } top()
//// throw into a generator suspended under catch in a loop
function* g() { var n = 0; while (true) { try { yield n; } catch (e) { n += e; if (n > 5) return 'done' + n; } finally { n++; } } } var it = g(); it.next(); [it.throw(2).value, it.next().value, it.throw(3).value, it.next().done].join()
//// deep chain of delegations, thrown from the bottom
function* d(n) { if (n) { try { yield* d(n - 1); } finally { cnt++; } } else { yield 1; throw new Error('bottom'); } } var cnt = 0, it = d(300), r = it.next().value; try { it.next(); } catch (e) { r += e.message; } r + cnt
//// labels, switch and finally around yields
function* g() { outer: for (var i = 0; i < 3; i++) { switch (i) { case 0: try { yield 'a'; continue outer; } finally { yield 'b'; } case 1: with1: { try { yield 'c'; break with1; } finally { yield 'd'; } } yield 'e'; break; default: try { return yield 'f'; } finally { try { yield 'g'; } finally { break outer; } } } } yield 'h'; } var a = [...g()].join(''); var it = g(), s = ''; for (var k = 0; k < 6; k++) s += it.next().value; a + s + JSON.stringify(it.return(1)) + JSON.stringify(it.return(2)) + JSON.stringify(it.next())
//// tagged template and optional call with yields as operands
function* g() { var t = (s, ...v) => s.join('_') + v.join(); var o = { m(...a) { return a.join('+'); } }; return [t`x${yield 1}y${yield 2}z`, o?.m?.(yield 3, ...[yield 4]), `${yield 5}`, { [yield 6]: yield 7 }]; } var it = g(), v = it.next(), i = 0; while (!v.done) v = it.next('v' + i++); JSON.stringify(v.value)
//// return resumes in the middle of a super call, class and object literal
function* g() { class A { constructor(x) { this.x = x; } [yield 'k']() { return 1; } static s = 2; } var o = { a: 1, b: [yield 'arr', 2], ...(yield 'sp') }; return new A(o); } var i = g(); i.next(); var r = [JSON.stringify(i.return('early'))]; i = g(); i.next(); i.next('mm'); i.next(5); var v = i.next({ c: 3 }).value; r.push(v.mm(), JSON.stringify(v)); r.join()
