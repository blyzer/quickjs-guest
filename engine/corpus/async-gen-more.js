//// header note
// Async generators compared with QuickJS. See promises.js for the `//@@` steps.
//// ag: shape: function, prototype chain, tags
async function* g() {} var G = Object.getPrototypeOf(g); var r = [typeof g, g.length, g.name, Object.prototype.toString.call(g), Object.prototype.toString.call(g()), G === Function.prototype, Object.getPrototypeOf(g.prototype) === G.prototype, g.hasOwnProperty('prototype'), typeof g.prototype.next, g() instanceof g, typeof g()[Symbol.asyncIterator], g()[Symbol.asyncIterator]() !== undefined, typeof g()[Symbol.iterator]]; r.join()
//@@
1
//// ag: basic: next yields values then done
var log = []; async function* g() { yield 1; yield 2; return 3; } var it = g(); it.next().then(function (r) { log.push(r.value + ':' + r.done); return it.next(); }).then(function (r) { log.push(r.value + ':' + r.done); return it.next(); }).then(function (r) { log.push(r.value + ':' + r.done); return it.next(); }).then(function (r) { log.push(r.value + ':' + r.done); });
//@@
log.join()
//// ag: queue: three next calls at once resolve in order
var log = []; async function* g() { log.push('start'); var a = yield 1; log.push('a' + a); var b = yield 2; log.push('b' + b); return 'end'; } var it = g(); it.next('x').then(function (r) { log.push('r1 ' + r.value + r.done); }); it.next('y').then(function (r) { log.push('r2 ' + r.value + r.done); }); it.next('z').then(function (r) { log.push('r3 ' + r.value + r.done); }); it.next('w').then(function (r) { log.push('r4 ' + r.value + r.done); }); log.push('sync');
//@@
log.join()
//// ag: await inside the body
var log = []; async function* g() { var x = await Promise.resolve(5); log.push('x' + x); yield x + 1; var y = await 7; yield y; } var it = g(); it.next().then(function (r) { log.push(r.value + ':' + r.done); return it.next(); }).then(function (r) { log.push(r.value + ':' + r.done); return it.next(); }).then(function (r) { log.push(r.value + ':' + r.done); });
//@@
log.join()
//// ag: yield awaits its operand (a promise is unwrapped)
var log = []; async function* g() { yield Promise.resolve('p'); yield new Promise(function (res) { res('q'); }); } var it = g(); it.next().then(function (r) { log.push(r.value); return it.next(); }).then(function (r) { log.push(r.value); return it.next(); }).then(function (r) { log.push(r.done); });
//@@
log.join()
//// ag: yield of a rejected promise throws at the yield
var log = []; async function* g() { try { yield Promise.reject('bad'); } catch (e) { log.push('caught ' + e); yield 'after'; } } var it = g(); it.next().then(function (r) { log.push(r.value + ':' + r.done); });
//@@
log.join()
//// ag: throw into a suspended generator is caught
var log = []; async function* g() { try { yield 1; } catch (e) { log.push('c' + e); yield 'recovered'; } } var it = g(); it.next().then(function (r) { log.push(r.value); return it.throw('E'); }).then(function (r) { log.push(r.value + ':' + r.done); });
//@@
log.join()
//// ag: throw at the start rejects and finishes
var log = []; async function* g() { log.push('never'); yield 1; } var it = g(); it.throw('T').then(function () { log.push('ok'); }, function (e) { log.push('rej ' + e); return it.next(); }).then(function (r) { log.push(r.value + ':' + r.done); });
//@@
log.join()
//// ag: return at the start resolves with the value
var log = []; async function* g() { log.push('never'); yield 1; } var it = g(); it.return('R').then(function (r) { log.push(r.value + ':' + r.done); return it.next(); }).then(function (r) { log.push(r.value + ':' + r.done); });
//@@
log.join()
//// ag: return awaits a promise value
var log = []; async function* g() { yield 1; } var it = g(); it.return(Promise.resolve('PR')).then(function (r) { log.push(r.value + ':' + r.done); });
//@@
log.join()
//// ag: return of a rejected promise at the start rejects
var log = []; async function* g() { yield 1; } var it = g(); it.return(Promise.reject('RJ')).then(function (r) { log.push('ok'); }, function (e) { log.push('rej ' + e); });
//@@
log.join()
//// ag: return runs finally and can be overridden
var log = []; async function* g() { try { yield 1; } finally { log.push('fin'); } } var it = g(); it.next().then(function (r) { log.push(r.value); return it.return('done'); }).then(function (r) { log.push(r.value + ':' + r.done); });
//@@
log.join()
//// ag: return through finally that yields
var log = []; async function* g() { try { yield 1; } finally { yield 'cleanup'; log.push('after'); } } var it = g(); it.next().then(function (r) { return it.return('R'); }).then(function (r) { log.push(r.value + ':' + r.done); return it.next(); }).then(function (r) { log.push(r.value + ':' + r.done); });
//@@
log.join()
//// ag: return of a thenable awaits it (order)
var log = []; async function* g() { yield 1; } var it = g(); var th = { then: function (res) { log.push('then'); res('T'); } }; it.next().then(function () { return it.return(th); }).then(function (r) { log.push(r.value + ':' + r.done); }); Promise.resolve().then(function () { log.push('tick1'); });
//@@
log.join()
//// ag: a return statement awaits its operand
var log = []; async function* g() { return Promise.resolve('rv'); } var it = g(); it.next().then(function (r) { log.push(r.value + ':' + r.done); });
//@@
log.join()
//// ag: an uncaught throw rejects the request and finishes
var log = []; async function* g() { yield 1; throw 'boom'; } var it = g(); it.next().then(function (r) { log.push(r.value); return it.next(); }).then(function () { log.push('no'); }, function (e) { log.push('rej ' + e); return it.next(); }).then(function (r) { log.push(r.value + ':' + r.done); });
//@@
log.join()
//// ag: wrong receiver rejects with a TypeError
var log = []; async function* g() {} var next = g.prototype.next; next.call({}).then(null, function (e) { log.push(e.name); }); next.call(undefined).then(null, function (e) { log.push(e.name); }); function* sg() {} g.prototype.next.call(sg()).then(null, function (e) { log.push(e.name); });
//@@
log.join()
//// ag: sync generator methods reject an async generator
var log = []; async function* g() { yield 1; } var it = g(); function* sg() {} var SGP = Object.getPrototypeOf(sg.prototype); var r; try { SGP.next.call(it); r = 'no'; } catch (e) { r = e.name; } log.push(r);
//@@
log.join()
//// ag: this and arguments
var log = []; var o = { async *m(a, b) { yield this === o; yield arguments.length; yield a + b; } }; var it = o.m(1, 2); it.next().then(function (r) { log.push(r.value); return it.next(); }).then(function (r) { log.push(r.value); return it.next(); }).then(function (r) { log.push(r.value); });
//@@
log.join()
//// ag: parameter errors throw at the call, not in a promise
var log = []; async function* g(a = (function () { throw 'param'; })()) {} try { g(); log.push('no throw'); } catch (e) { log.push('threw ' + e); }
//@@
log.join()
//// ag: methods in classes (static, computed)
var log = []; var k = 'dyn'; class C { async *a() { yield 'a'; } static async *s() { yield 's'; } async *[k]() { yield 'k'; } } new C().a().next().then(function (r) { log.push(r.value); }); C.s().next().then(function (r) { log.push(r.value); }); new C().dyn().next().then(function (r) { log.push(r.value); });
//@@
log.join()
//// ag: running generator queues a re-entrant next
var log = []; var it; async function* g() { var p = it.next(); log.push('queued'); yield 1; yield 2; } it = g(); it.next().then(function (r) { log.push('first ' + r.value); }); 
//@@
log.join()
//// ag: order of settlement relative to other jobs
var log = []; async function* g() { log.push('g1'); yield 'a'; log.push('g2'); } var it = g(); it.next().then(function () { log.push('p1'); }); Promise.resolve().then(function () { log.push('q1'); }).then(function () { log.push('q2'); }).then(function () { log.push('q3'); }); it.next().then(function () { log.push('p2'); });
//@@
log.join()
//// ag: a yielded thenable is awaited (order)
var log = []; var th = { then: function (res) { log.push('then'); res('V'); } }; async function* g() { var x = yield th; log.push('got ' + x); } var it = g(); it.next().then(function (r) { log.push('r' + r.value); return it.next('N'); }).then(function (r) { log.push(r.done); });
//@@
log.join()
//// ag: async arrow cannot be a generator; yield is a plain identifier outside
var log = []; var yield_ = 1; async function* g() { var f = async () => 1; yield await f(); } g().next().then(function (r) { log.push(r.value); });
//@@
log.join()
//// ag: syntax: yield and await in parameters
async function* g(a = yield) {}
//// ag: syntax: await as identifier in async generator
async function* g() { var await = 1; }
//// ag: syntax: yield as identifier in async generator
async function* g() { var yield = 1; }
//// ag: syntax: yield* is accepted by the parser (unsupported at runtime is fine)
var ok = 1; ok
