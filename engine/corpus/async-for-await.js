//// header note
// `for await` compared with QuickJS. See promises.js for the `//@@` steps.
//// fa: over an async generator
var log = []; async function* g() { yield 1; yield 2; yield 3; } (async function () { for await (var x of g()) log.push(x); log.push('end'); })();
//@@
log.join()
//// fa: break closes the generator (finally runs)
var log = []; async function* g() { try { yield 1; yield 2; } finally { log.push('fin'); } } (async function () { for await (var x of g()) { log.push(x); break; } log.push('after'); })();
//@@
log.join()
//// fa: return inside the loop closes it
var log = []; async function* g() { try { yield 1; yield 2; } finally { log.push('fin'); } } async function f() { for await (var x of g()) { return 'ret' + x; } } f().then(function (v) { log.push(v); });
//@@
log.join()
//// fa: throw in the body closes the iterator and rethrows
var log = []; async function* g() { try { yield 1; yield 2; } finally { log.push('fin'); } } async function f() { for await (var x of g()) { throw 'boom'; } } f().then(null, function (e) { log.push('rej ' + e); });
//@@
log.join()
//// fa: continue and labeled break
var log = []; async function* g() { yield 1; yield 2; yield 3; } (async function () { outer: for await (var x of g()) { for await (var y of g()) { if (y == 2) continue; if (y == 3) continue outer; log.push(x + '' + y); } } log.push('end'); })();
//@@
log.join()
//// fa: let/const bindings and destructuring heads
var log = []; async function* g() { yield [1, 2]; yield [3, 4]; } (async function () { for await (let [a, b] of g()) log.push(a + b); for await (const v of g()) log.push(v.length); var o = {}; for await (o.k of g()) log.push(o.k[0]); })();
//@@
log.join()
//// fa: a custom async iterable
var log = []; var it = { [Symbol.asyncIterator]() { var i = 0; return { next() { i++; return Promise.resolve({ value: i, done: i > 3 }); }, return() { log.push('ret'); return Promise.resolve({}); } }; } }; (async function () { for await (var x of it) { log.push(x); if (x == 2) break; } log.push('end'); })();
//@@
log.join()
//// fa: next returning a non-promise object is awaited
var log = []; var i = 0; var it = { [Symbol.asyncIterator]() { return { next() { i++; return { value: i, done: i > 2 }; } }; } }; (async function () { for await (var x of it) log.push(x); log.push('end'); })();
//@@
log.join()
//// fa: values are not awaited by for await over an async iterator
var log = []; var it = { [Symbol.asyncIterator]() { var i = 0; return { next() { i++; return Promise.resolve({ value: Promise.resolve(i), done: i > 2 }); } }; } }; (async function () { for await (var x of it) log.push(typeof x); })();
//@@
log.join()
//// fa: next result not an object is a TypeError
var log = []; var it = { [Symbol.asyncIterator]() { return { next() { return 1; } }; } }; (async function () { try { for await (var x of it) {} } catch (e) { log.push(e.name); } })();
//@@
log.join()
//// fa: return that throws does not mask a body error
var log = []; var it = { [Symbol.asyncIterator]() { return { next() { return { value: 1, done: false }; }, return() { throw 'ret-err'; } }; } }; (async function () { try { for await (var x of it) { throw 'body'; } } catch (e) { log.push(e); } })();
//@@
log.join()
//// fa: return that rejects is swallowed on a throw but surfaces on break
var log = []; var mk = function () { return { [Symbol.asyncIterator]() { return { next() { return { value: 1, done: false }; }, return() { return Promise.reject('r'); } }; } }; }; (async function () { try { for await (var x of mk()) { throw 'body'; } } catch (e) { log.push(e); } try { for await (var x of mk()) { break; } } catch (e) { log.push('break ' + e); } })();
//@@
log.join()
//// fa: return result not an object is a TypeError on break
var log = []; var it = { [Symbol.asyncIterator]() { return { next() { return { value: 1, done: false }; }, return() { return 5; } }; } }; (async function () { try { for await (var x of it) { break; } } catch (e) { log.push(e.name); } })();
//@@
log.join()
//// fa: tick order against other jobs
var log = []; async function* g() { yield 'a'; yield 'b'; } (async function () { for await (var x of g()) log.push(x); })(); Promise.resolve().then(function () { log.push('p1'); }).then(function () { log.push('p2'); }).then(function () { log.push('p3'); }).then(function () { log.push('p4'); }).then(function () { log.push('p5'); });
//@@
log.join()
//// fa: not iterable is a TypeError
var log = []; (async function () { try { for await (var x of 5) {} } catch (e) { log.push(e.name); } try { for await (var y of undefined) {} } catch (e) { log.push(e.name); } })();
//@@
log.join()
//// fa: for await in a nested try/finally with return
var log = []; async function* g() { yield 1; yield 2; } async function f() { try { for await (var x of g()) { try { return x; } finally { log.push('inner fin'); } } } finally { log.push('outer fin'); } } f().then(function (v) { log.push('v' + v); });
//@@
log.join()
//// fa: in an async generator
var log = []; async function* src() { yield 1; yield 2; } async function* dbl() { for await (var x of src()) yield x * 2; } (async function () { for await (var y of dbl()) log.push(y); })();
//@@
log.join()
//// fa: syntax: not in a plain function
function f() { for await (var x of []) {} }
//// fa: syntax: not at the top level of a script
for await (var x of []) {}
//// fa: syntax: in with `in`
async function f() { for await (var x in {}) {} }
//// fa: syntax: no initializer
async function f() { for await (var x = 1 of []) {} }
//// fa: syntax: let as the head
async function f() { for await (let of []) {} }
//// fa: sync: an array of plain values
var log = []; (async function () { for await (var x of [1, 2, 3]) log.push(x); log.push('end'); })();
//@@
log.join()
//// fa: sync: an array of promises is awaited, in order
var log = []; (async function () { for await (var x of [Promise.resolve('a'), new Promise(function (r) { r('b'); }), 'c']) log.push(x); })();
//@@
log.join()
//// fa: sync: a rejected element throws into the loop and closes the iterator
var log = []; var it = { [Symbol.iterator]() { var i = 0; return { next() { i++; return { value: i == 2 ? Promise.reject('bad') : i, done: i > 3 }; }, return() { log.push('closed'); return {}; } }; } }; (async function () { try { for await (var x of it) log.push(x); } catch (e) { log.push('caught ' + e); } })();
//@@
log.join()
//// fa: sync: break calls return on the sync iterator
var log = []; var it = { [Symbol.iterator]() { return { next() { return { value: 1, done: false }; }, return() { log.push('ret'); return {}; } }; } }; (async function () { for await (var x of it) { log.push(x); break; } log.push('after'); })();
//@@
log.join()
//// fa: sync: a string and a Map and a Set
var log = []; (async function () { for await (var c of 'ab') log.push(c); for await (var [k, v] of new Map([[1, 2]])) log.push(k + v); for await (var s of new Set([7])) log.push(s); })();
//@@
log.join()
//// fa: sync: a generator
var log = []; function* g() { yield 1; yield Promise.resolve(2); try { yield 3; } finally { log.push('fin'); } } (async function () { for await (var x of g()) { log.push(x); if (x == 3) break; } })();
//@@
log.join()
//// fa: sync: tick order
var log = []; (async function () { for await (var x of [1, 2]) log.push(x); })(); Promise.resolve().then(function () { log.push('p1'); }).then(function () { log.push('p2'); }).then(function () { log.push('p3'); }).then(function () { log.push('p4'); }).then(function () { log.push('p5'); }).then(function () { log.push('p6'); });
//@@
log.join()
//// fa: sync: a non-object result is a TypeError
var log = []; var it = { [Symbol.iterator]() { return { next() { return 1; } }; } }; (async function () { try { for await (var x of it) {} } catch (e) { log.push(e.name); } })();
//@@
log.join()
//// fa: sync: done with a promise value is awaited
var log = []; var it = { [Symbol.iterator]() { return { next() { return { value: Promise.resolve('last'), done: true }; } }; } }; (async function () { for await (var x of it) log.push('not here'); log.push('end'); })();
//@@
log.join()
//// fa: sync: asyncIterator preferred over iterator
var log = []; var it = { [Symbol.asyncIterator]() { var i = 0; return { next() { i++; return Promise.resolve({ value: 'async' + i, done: i > 1 }); } }; }, [Symbol.iterator]() { throw 'sync used'; } }; (async function () { for await (var x of it) log.push(x); })();
//@@
log.join()
//// fa: sync: null asyncIterator falls back
var log = []; var it = { [Symbol.asyncIterator]: null, [Symbol.iterator]() { return [9][Symbol.iterator](); } }; (async function () { for await (var x of it) log.push(x); })();
//@@
log.join()
//// fa: the loop's name is in its dead zone in the head
var log = []; let a = [1, 2], p; (async function () { for (const h of [async () => { for await (const a of a); }, async () => { for await (let [a] of eval('a')); }, async () => { for await (const c of a) log.push(c); }, async () => { for await (const a of (p = () => a, [await 5])) log.push(a); p(); }]) { try { await h(); log.push('none'); } catch (e) { log.push(e.name); } } })();
//@@
log.join()
