//// for-of over an array
var s = 0; for (var x of [1, 2, 3]) s = s + x; s
//// for-of over a string, by code point
var out = []; for (var c of "a😀b") out.push(c.length); out.join()
//// for-of with let and closures per iteration
var fs = []; for (let i of [1, 2, 3]) fs.push(function () { return i; }); fs[0]() + fs[1]() * 10 + fs[2]() * 100
//// for-of with const
var s = ''; for (const k of ['a', 'b']) s = s + k; s
//// for-of with a member target
var o = {}; for (o.p of [1, 2, 3]); o.p
//// for-of with an index target
var o = []; for (o[1] of [7, 8]); o.join()
//// for-of over a hole
var out = []; for (var x of [1, , 3]) out.push(x); out.join('|')
//// for-of break
var s = 0; for (var x of [1, 2, 3, 4]) { if (x == 3) break; s = s + x; } s
//// for-of continue
var s = 0; for (var x of [1, 2, 3, 4]) { if (x % 2) continue; s = s + x; } s
//// for-of labelled continue outer
var out = ''; o: for (var a of [1, 2]) { for (var b of [1, 2, 3]) { if (b == 2) continue o; out = out + a + b + ';'; } } out
//// for-of labelled break outer
var out = ''; o: for (var a of [1, 2]) { for (var b of [1, 2, 3]) { if (b == 2) break o; out = out + a + b + ';'; } } out
//// for-of return from a function
function f() { for (var x of [1, 2, 3]) { if (x == 2) return x * 10; } return -1; } f()
//// for-of nested return value survives close
function f() { for (var a of [1]) { for (var b of [2]) { return a + b; } } } f()
//// for-of over an object with a custom iterator
var it = { [Symbol.iterator]() { var n = 0; return { next() { n = n + 1; return { done: n > 3, value: n }; } }; } };
var s = 0; for (var x of it) s = s + x; s
//// for-of break closes the iterator
var log = []; var it = { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { log.push('closed'); return {}; } }; } };
for (var x of it) break; log.join()
//// for-of exhaustion does not close
var log = []; var it = { [Symbol.iterator]() { var n = 0; return { next() { n = n + 1; return { done: n > 2, value: n }; }, return() { log.push('closed'); return {}; } }; } };
for (var x of it); log.join() + '|'
//// for-of return closes the iterator
var log = []; var it = { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { log.push('closed'); return {}; } }; } };
function f() { for (var x of it) return 5; } f() + log.join()
//// for-of throw closes the iterator and rethrows
var log = []; var it = { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { log.push('closed'); return {}; } }; } };
var r; try { for (var x of it) throw 'boom'; } catch (e) { r = e; } r + log.join()
//// for-of throw: an error from return is dropped
var it = { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { throw 'from return'; } }; } };
var r; try { for (var x of it) throw 'boom'; } catch (e) { r = e; } r
//// for-of break: an error from return propagates
var it = { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { throw 'from return'; } }; } };
var r; try { for (var x of it) break; } catch (e) { r = e; } r
//// for-of break: return must give an object
var it = { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { return 1; } }; } };
var r; try { for (var x of it) break; } catch (e) { r = e.name; } r
//// for-of throw: a non-object from return is dropped
var it = { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { return 1; } }; } };
var r; try { for (var x of it) throw 'boom'; } catch (e) { r = e; } r
//// for-of next throwing does not close
var log = []; var it = { [Symbol.iterator]() { return { next() { throw 'nx'; }, return() { log.push('closed'); return {}; } }; } };
var r; try { for (var x of it); } catch (e) { r = e; } r + log.join()
//// for-of non-object next result
var it = { [Symbol.iterator]() { return { next() { return 1; } }; } };
var r; try { for (var x of it); } catch (e) { r = e.name; } r
//// for-of a getter on done throws without closing
var log = []; var it = { [Symbol.iterator]() { return { next() { return { get done() { throw 'dn'; } }; }, return() { log.push('closed'); return {}; } }; } };
var r; try { for (var x of it); } catch (e) { r = e; } r + log.join()
//// for-of not iterable
var r; try { for (var x of 5); } catch (e) { r = e.name; } r
//// for-of undefined
var r; try { for (var x of undefined); } catch (e) { r = e.name; } r
//// for-of Symbol.iterator not callable
var r; try { for (var x of { [Symbol.iterator]: 1 }); } catch (e) { r = e.name; } r
//// for-of iterator not an object
var r; try { for (var x of { [Symbol.iterator]() { return 1; } }); } catch (e) { r = e.name; } r
//// for-of break through finally runs finally then closes
var log = []; var it = { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { log.push('closed'); return {}; } }; } };
for (var x of it) { try { break; } finally { log.push('fin'); } } log.join()
//// for-of return through finally
var log = []; var it = { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { log.push('closed'); return {}; } }; } };
function f() { for (var x of it) { try { return 7; } finally { log.push('fin'); } } } f() + log.join()
//// for-of finally around the loop sees the closed iterator
var log = []; var it = { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { log.push('closed'); return {}; } }; } };
function f() { try { for (var x of it) return 1; } finally { log.push('fin'); } } f() + log.join()
//// for-of continue outer through a finally inside the inner loop
var log = []; function mk(n) { return { [Symbol.iterator]() { var i = 0; return { next() { i = i + 1; return { done: i > 2, value: i }; }, return() { log.push('close' + n); return {}; } }; } }; }
o: for (var a of mk('A')) { for (var b of mk('B')) { try { continue o; } finally { log.push('fin'); } } } log.join()
//// for-of break outer closes both
var log = []; function mk(n) { return { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { log.push('close' + n); return {}; } }; } }; }
o: for (var a of mk('A')) { for (var b of mk('B')) break o; } log.join()
//// for-of return from nested loops closes inner then outer
var log = []; function mk(n) { return { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { log.push('close' + n); return {}; } }; } }; }
function f() { for (var a of mk('A')) { for (var b of mk('B')) return 1; } } f() + log.join()
//// for-of return through finally between two loops
var log = []; function mk(n) { return { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { log.push('close' + n); return {}; } }; } }; }
function f() { for (var a of mk('A')) { try { for (var b of mk('B')) return 1; } finally { log.push('fin'); } } } f() + log.join()
//// for-of break across a finally that encloses an outer loop
var log = []; function mk(n) { return { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { log.push('close' + n); return {}; } }; } }; }
function f() { for (var a of mk('A')) { try { for (var b of mk('B')) { for (var c of mk('C')) { return 2; } } } finally { log.push('fin'); } } } f() + log.join()
//// for-of throw in a nested loop closes both
var log = []; function mk(n) { return { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { log.push('close' + n); return {}; } }; } }; }
var r; try { for (var a of mk('A')) { for (var b of mk('B')) throw 'x'; } } catch (e) { r = e; } r + log.join()
//// for-of closing throws while breaking an outer loop
var log = []; var bad = { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { throw 'badclose'; } }; } };
var out = { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { log.push('outer'); return {}; } }; } };
var r; try { o: for (var a of out) { for (var b of bad) break o; } } catch (e) { r = e; } r + log.join()
//// for-of in a switch inside the loop
var s = ''; for (var x of [1, 2, 3]) { switch (x) { case 2: continue; default: s = s + x; } } s
//// for-of in a for-in
var s = ''; for (var k in { a: 1, b: 2 }) { for (var x of [k, k]) s = s + x; } s
//// for-of completion value
eval_free = 0; var r = 0; for (var x of [1, 2, 3]) { r = x; } r
//// for-of let shadow
var x = 'outer'; for (let x of ['a']) { } x
//// for-of const assignment
var r; try { for (const x of [1]) { x = 2; } } catch (e) { r = e.name; } r
//// for-of arguments
function f() { var s = 0; for (var x of arguments) s = s + x; return s; } 0
//// array iterator keys and entries
var out = []; for (var k of [7, 8].keys()) out.push(k); for (var e of [7, 8].entries()) out.push(e.join(':')); out.join()
//// array iterator next
var it = [1, 2].values(); var a = it.next(); var b = it.next(); var c = it.next(); [a.value, a.done, b.value, c.value, c.done, it.next().done].join()
//// array iterator is its own iterator
var it = [1].values(); it[Symbol.iterator]() === it
//// array iterator tag
Object.prototype.toString.call([].values())
//// array iterator sees growth
var a = [1]; var out = []; for (var x of a) { out.push(x); if (a.length < 4) a.push(x + 1); } out.join()
//// array iterator over array-like
var out = []; for (var x of Array.prototype.values.call({ length: 2, 0: 'a', 1: 'b' })) out.push(x); out.join()
//// array values is the array iterator
Array.prototype[Symbol.iterator] === Array.prototype.values
//// string iterator
var it = 'ab'[Symbol.iterator](); var a = it.next(); [a.value, a.done, it.next().value, it.next().done].join()
//// string iterator tag
Object.prototype.toString.call(''[Symbol.iterator]())
//// iterator prototype chain
var ip = Object.getPrototypeOf(Object.getPrototypeOf([].values())); ip[Symbol.iterator].call(5)
//// next on an incompatible receiver
var r; try { [].values().next.call({}); } catch (e) { r = e.name; } r
//// spread into an array
var a = [2, 3]; [1, ...a, 4].join()
//// spread of a string
[...'a😀'].length
//// spread of an iterator object
var it = [5, 6].values(); [0, ...it].join()
//// spread twice
var a = [1]; [...a, ...a, ...a].join()
//// spread with holes
[...[1, , 3]].length + ',' + (1 in [...[1, , 3]])
//// spread of a non-iterable
var r; try { [...5]; } catch (e) { r = e.name; } r
//// spread of undefined
var r; try { [...undefined]; } catch (e) { r = e.name; } r
//// spread in a call
function f(a, b, c) { return a + b * 10 + c * 100; } f(...[1, 2, 3])
//// spread in a call with other arguments
function f() { return Array.prototype.join.call(arguments, '-'); } f(0, ...[1, 2], 3, ...[4])
//// spread in a method call keeps this
var o = { v: 9, m: function (a, b) { return this.v + a + b; } }; o.m(...[1, 2])
//// spread in new
function P(a, b) { this.s = a + b; } new P(...[3, 4]).s
//// spread in new with no other arguments
function P() { this.n = arguments.length; } new P(...[1, 2, 3]).n
//// spread of a string into a call
function f(a, b) { return b + a; } f(...'xy')
//// spread of a Map-like custom iterable
var it = { [Symbol.iterator]() { var n = 0; return { next() { n = n + 1; return { done: n > 3, value: n * n }; } }; } }; [...it].join()
//// spread closes nothing on exhaustion, and the next getter throwing propagates
var r; try { [...{ [Symbol.iterator]() { return { next() { throw 'nx'; } }; } }]; } catch (e) { r = e; } r
//// spread of a very long array
var a = []; var i = 0; while (i < 20000) { a.push(i); i = i + 1; } Math.max(...a)
//// Array.from over a string with surrogates
Array.from('a😀b').length
//// Array.from over an iterator
Array.from([1, 2].values()).join()
//// Array.from over a custom iterable with a map
Array.from({ [Symbol.iterator]() { var n = 0; return { next() { n = n + 1; return { done: n > 3, value: n }; } }; } }, function (x, i) { return x * 10 + i; }).join()
//// Array.from closes on a map error
var log = []; var it = { [Symbol.iterator]() { return { next() { return { done: false, value: 1 }; }, return() { log.push('closed'); return {}; } }; } };
var r; try { Array.from(it, function () { throw 'm'; }); } catch (e) { r = e; } r + log.join()
//// Array.from still takes array-likes
Array.from({ length: 2, 0: 'a', 1: 'b' }).join()
//// Array.from with Object as this and an iterable
var r = Array.from.call(Object, [1]); [Array.isArray(r), r.length, r[0]].join()
//// Array.from reads Symbol.iterator once
var n = 0; var o = { get [Symbol.iterator]() { n = n + 1; return undefined; }, length: 0 }; Array.from(o); n
//// concat with spread
[].concat(...[[1], [2]]).join()
//// Math.max spread
Math.max(...[1, 5, 3])
//// spread arguments after default
function f(a, b = 2) { return a + b; } f(...[1])
//// arrow with spread
var f = (...r) => r.length; f(...[1, 2, 3])
//// destructuring is still unsupported
var r = 0; r
//// for-of lexical binding conflicts with a var in the body
for (const x of [1]) { var x; }
//// for-of per-iteration binding is fresh each time
var fs = []; for (const x of [1, 2]) { fs.push(() => x); } fs[0]() * 10 + fs[1]()
//// computed keys
var k = 'a' + 'b'; var o = { [k]: 1, ['c' + 1]: 2 }; o.ab + o.c1
//// computed key order of evaluation
var log = []; var o = { [(log.push('k1'), 'a')]: log.push('v1'), [(log.push('k2'), 'b')]: log.push('v2') }; log.join()
//// computed symbol key
var s = Symbol('d'); var o = { [s]: 5 }; o[s]
//// computed key converted once
var n = 0; var key = { toString() { n = n + 1; return 'p'; } }; var o = { [key]: 1 }; n + ':' + o.p
//// computed method name
var o = { ['m' + 1]() {} }; o.m1.name
//// computed symbol method name
var s = Symbol('desc'); var o = { [s]() {} }; o[s].name
//// computed anonymous function value name
var o = { ['f' + 'n']: function () {} }; o.fn.name
//// computed arrow value name
var o = { ['a' + 'r']: () => 1 }; o.ar.name
//// computed getter and setter
var v = 0; var o = { get ['g' + 1]() { return 7; }, set ['g' + 1](x) { v = x; } }; o.g1 = 3; o.g1 + v
//// computed accessor names
var d = Object.getOwnPropertyDescriptor({ get ['x']() { return 1; } }, 'x'); d.get.name
//// computed duplicates overwrite
var o = { a: 1, ['a']: 2 }; o.a
//// computed accessor over data
var o = { ['a']: 1, get ['a']() { return 9; } }; o.a
//// computed numeric key
var o = { [1 + 1]: 'two' }; o[2]
//// method shorthand
var o = { m(a, b) { return a + b; } }; o.m(1, 2)
//// method has no prototype and is not a constructor
var o = { m() {} }; var r; try { new o.m(); } catch (e) { r = e.name; } (o.m.prototype === undefined) + ',' + r
//// method name
var o = { m() {} }; o.m.name
//// method this
var o = { v: 4, m() { return this.v; } }; o.m()
//// method with defaults and rest
var o = { m(a, b = 2, ...c) { return a + b + c.length; } }; o.m(1, undefined, 5, 6) + ',' + o.m.length
//// duplicate method parameters are an error
var o = { m(a, a) {} };
//// shorthand property
var a = 1, b = 2; var o = { a, b }; o.a + o.b
//// shorthand property function name
var f = function () {}; var o = { f }; o.f.name
//// shorthand reserved word
var o = { if };
//// for-of under allocation pressure
var it = {}; it[Symbol.iterator] = function () { var n = 0; return { next() { n = n + 1; return { done: n > 4000, value: { a: [n, 'x' + n] } }; } }; };
var s = 0; for (var x of it) { var junk = [x.a[0], { k: x.a[1] }]; s = s + x.a[0] + junk[1].k.length; } s
//// spread under allocation pressure
var it = {}; it[Symbol.iterator] = function () { var n = 0; return { next() { n = n + 1; return { done: n > 3000, value: { v: n, s: 'v' + n } }; } }; };
var a = [...it]; a.length + ',' + a[2999].s + ',' + a[0].v
//// spread call under allocation pressure
function f() { return arguments.length; } var a = []; var i = 0; while (i < 3000) { a.push({ i: i }); i = i + 1; } 0
//// closing under allocation pressure
var log = 0; var it = {}; it[Symbol.iterator] = function () { return { next() { return { done: false, value: [1, 2, 3] }; }, return() { var j = []; var i = 0; while (i < 2000) { j.push({ z: i }); i = i + 1; } log = j.length; return {}; } }; };
var r; try { for (var x of it) { throw 'e'; } } catch (e) { r = e; } r + log
//// break closing under allocation pressure with a live return value
var it = {}; it[Symbol.iterator] = function () { return { next() { return { done: false, value: 1 }; }, return() { var j = []; var i = 0; while (i < 2000) { j.push({ z: i }); i = i + 1; } return {}; } }; };
function f() { for (var x of it) { return { keep: ['a', 'b'].join('-') }; } } f().keep
//// Array.from under allocation pressure
var it = {}; it[Symbol.iterator] = function () { var n = 0; return { next() { n = n + 1; return { done: n > 3000, value: 'item' + n }; } }; };
var a = Array.from(it, function (x, i) { return { x: x, i: i }; }); a.length + ',' + a[2999].x
//// Array.from builds the result before asking for the iterator
var C = function () { throw 'ctor'; }; var items = {}; items[Symbol.iterator] = function () {};
var r; try { Array.from.call(C, items); } catch (e) { r = e; } r
