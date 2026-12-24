//// header note
// WeakRef and FinalizationRegistry where the answer depends on when a collection runs. These are
// not compared with QuickJS (it frees a target the moment its last reference goes); they are run
// natively and in wasm by tools/determinism.mjs, which requires the result, the fuel, the peak
// memory and the number of collections to be identical. A step boundary (`//@@`) ends a job.
//// weakref: kept for the job, gone in the next
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var wr; (function () { wr = new WeakRef({a: 1}); })(); churn();
var during = wr.deref() === undefined ? 'gone' : 'alive';
//@@
churn(); var after = wr.deref() === undefined ? 'gone' : 'alive';
//@@
during + '/' + after
//// weakref: deref keeps the target for the rest of the job
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var wr; (function () { wr = new WeakRef({a: 1}); })();
//@@
var seen = wr.deref() === undefined ? 'gone' : 'alive'; churn(); seen + '/' + (wr.deref() === undefined ? 'gone' : 'alive')
//@@
churn(); wr.deref() === undefined
//// weakref: many references, some of their targets held by the program
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var refs = [], held = []; for (var i = 0; i < 200; i++) { var o = {i: i}; refs.push(new WeakRef(o)); if (i % 3 === 0) held.push(o); }
o = null;
//@@
churn();
//@@
var alive = 0; for (var r of refs) { if (r.deref() !== undefined) alive++; } alive + '/' + held.length
//// weakref: a symbol is never cleared
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var wr; (function () { wr = new WeakRef(Symbol('k')); })();
//@@
churn();
//@@
typeof wr.deref()
//// weakref: a weak map entry goes with its key
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var wm = new WeakMap(), wr; (function () { var k = {}; wm.set(k, {big: [1, 2, 3]}); wr = new WeakRef(k); })();
//@@
churn();
//@@
wr.deref() === undefined
//// registry: callbacks run after the collection, with the held values in registration order
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var log = []; var fr = new FinalizationRegistry(function (h) { log.push(h); });
(function () { for (var i = 0; i < 50; i++) { fr.register({}, i); } })(); churn(); var inside = log.length;
//@@
inside + ':' + log.length + ':' + log.slice(0, 5).join()
//@@
log.join()
//// registry: three registries, the order of their jobs
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var log = []; var a = new FinalizationRegistry(function (h) { log.push('a' + h); }); var b = new FinalizationRegistry(function (h) { log.push('b' + h); }); var c = new FinalizationRegistry(function (h) { log.push('c' + h); });
(function () { for (var i = 0; i < 4; i++) { c.register({}, i); a.register({}, i); b.register({}, i); } })(); churn();
//@@
log.join()
//// registry: an unreachable registry never calls back
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var log = []; (function () { var fr = new FinalizationRegistry(function (h) { log.push(h); }); fr.register({}, 'h'); })(); churn();
//@@
churn(); log.length
//// registry: unregister before the target dies
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var log = []; var fr = new FinalizationRegistry(function (h) { log.push(h); }); var tok = {};
(function () { fr.register({}, 'quiet', tok); fr.register({}, 'loud'); })(); var removed = fr.unregister(tok); churn();
//@@
removed + ':' + log.join()
//// registry: unregister after the target died but before the callback ran
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var log = []; var fr = new FinalizationRegistry(function (h) { log.push(h); }); var tok = {};
(function () { fr.register({}, 'x', tok); })(); churn(); var removed = fr.unregister(tok);
//@@
removed + ':' + log.length
//// registry: a held value that refers to its target keeps it
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var log = []; var wr; var fr = new FinalizationRegistry(function (h) { log.push(1); });
(function () { var o = {a: 1}; wr = new WeakRef(o); fr.register(o, {ref: o}); })();
//@@
churn();
//@@
(wr.deref() === undefined ? 'gone' : 'alive') + '/' + log.length
//// registry: a throwing callback and the cells after it
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var log = []; var fr = new FinalizationRegistry(function (h) { log.push(h); if (h === 1) { throw new Error('boom'); } });
(function () { for (var i = 0; i < 4; i++) { fr.register({}, i); } })(); churn();
//@@
log.join()
//// registry: a callback that collects while it holds its argument
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var log = []; var fr = new FinalizationRegistry(function (h) { churn(); log.push(h.tag + h.items.length); });
(function () { for (var i = 0; i < 3; i++) { fr.register({}, {tag: 't' + i, items: [i, i, i]}); } })(); churn();
//@@
log.join()
//// registry: a callback that registers more
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var log = []; var n = 0; var fr = new FinalizationRegistry(function (h) { log.push(h); if (n < 3) { n++; fr.register({}, 'again' + n); churn(); } });
(function () { fr.register({}, 'first'); })(); churn();
//@@
log.join()
//// registry: promise jobs go before cleanups
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var log = []; var fr = new FinalizationRegistry(function (h) { log.push('cleanup' + h); });
(function () { fr.register({}, 1); })(); churn(); Promise.resolve().then(function () { log.push('p1'); }).then(function () { log.push('p2'); });
//@@
log.join()
//// registry: a token that died unregisters nothing
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var log = []; var fr = new FinalizationRegistry(function (h) { log.push(h); }); var wr;
(function () { var tok = {}; wr = new WeakRef(tok); fr.register({}, 'x', tok); })(); churn();
//@@
churn(); (wr.deref() === undefined) + ':' + log.join()
//// registry: a weak reference over a registered target
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var log = []; var fr = new FinalizationRegistry(function (h) { log.push(h); }); var wr;
(function () { var o = {a: 1}; wr = new WeakRef(o); fr.register(o, 'h'); })(); churn();
//@@
churn();
//@@
(wr.deref() === undefined) + ':' + log.join()
//// registry: a lot of cells
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var count = 0; var sum = 0; var fr = new FinalizationRegistry(function (h) { count++; sum += h; });
(function () { for (var i = 0; i < 3000; i++) { fr.register({k: i}, i); } })(); churn();
//@@
count + ':' + sum
//// both: memory is returned when the cells are
function churn() { var j = 0; for (var i = 0; i < 300000; i++) { j += ({x: i}).x; } return j; }
var fr = new FinalizationRegistry(function () {}); var keep = [];
for (var i = 0; i < 2000; i++) { var o = {}; keep.push(o); fr.register(o, i, o); } for (var o of keep) { fr.unregister(o); } churn();
//@@
keep.length
