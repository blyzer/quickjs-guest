// Labels: one or more on every kind of statement, left with break and continue, also through finally.
// QuickJS refuses `a: b: for (;;) continue a`, and a labelled continue makes it reuse a `let` of the loop,
// so tests/labels.rs has those.

//// break to each label of block
var out = [], log;
log = []; a: { log.push(1); break a; log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: { log.push(1); break a; log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: { log.push(1); break b; log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: { log.push(1); break a; log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: { log.push(1); break b; log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: { log.push(1); break c; log.push(2); } log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of if
var out = [], log;
log = []; a: if (1) { log.push(1); break a; log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: if (1) { log.push(1); break a; log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: if (1) { log.push(1); break b; log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: if (1) { log.push(1); break a; log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: if (1) { log.push(1); break b; log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: if (1) { log.push(1); break c; log.push(2); } log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of if without a block
var out = [], log;
log = []; a: if (1) break a; log.push("end"); out.push(log.join(""));
log = []; a: b: if (1) break a; log.push("end"); out.push(log.join(""));
log = []; a: b: if (1) break b; log.push("end"); out.push(log.join(""));
log = []; a: b: c: if (1) break a; log.push("end"); out.push(log.join(""));
log = []; a: b: c: if (1) break b; log.push("end"); out.push(log.join(""));
log = []; a: b: c: if (1) break c; log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of else
var out = [], log;
log = []; a: if (0) log.push(1); else break a; log.push("end"); out.push(log.join(""));
log = []; a: b: if (0) log.push(1); else break a; log.push("end"); out.push(log.join(""));
log = []; a: b: if (0) log.push(1); else break b; log.push("end"); out.push(log.join(""));
log = []; a: b: c: if (0) log.push(1); else break a; log.push("end"); out.push(log.join(""));
log = []; a: b: c: if (0) log.push(1); else break b; log.push("end"); out.push(log.join(""));
log = []; a: b: c: if (0) log.push(1); else break c; log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of else if
var out = [], log;
log = []; a: if (0) log.push(1); else if (1) { log.push(3); break a; } else log.push(2); log.push("end"); out.push(log.join(""));
log = []; a: b: if (0) log.push(1); else if (1) { log.push(3); break a; } else log.push(2); log.push("end"); out.push(log.join(""));
log = []; a: b: if (0) log.push(1); else if (1) { log.push(3); break b; } else log.push(2); log.push("end"); out.push(log.join(""));
log = []; a: b: c: if (0) log.push(1); else if (1) { log.push(3); break a; } else log.push(2); log.push("end"); out.push(log.join(""));
log = []; a: b: c: if (0) log.push(1); else if (1) { log.push(3); break b; } else log.push(2); log.push("end"); out.push(log.join(""));
log = []; a: b: c: if (0) log.push(1); else if (1) { log.push(3); break c; } else log.push(2); log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of switch
var out = [], log;
log = []; a: switch (1) { case 1: log.push(1); break a; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: switch (1) { case 1: log.push(1); break a; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: switch (1) { case 1: log.push(1); break b; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: switch (1) { case 1: log.push(1); break a; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: switch (1) { case 1: log.push(1); break b; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: switch (1) { case 1: log.push(1); break c; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of switch default
var out = [], log;
log = []; a: switch (9) { default: log.push(1); break a; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: switch (9) { default: log.push(1); break a; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: switch (9) { default: log.push(1); break b; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: switch (9) { default: log.push(1); break a; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: switch (9) { default: log.push(1); break b; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: switch (9) { default: log.push(1); break c; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of break inside switch
var out = [], log;
log = []; a: switch (1) { case 1: switch (2) { case 2: break; } log.push(1); break a; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: switch (1) { case 1: switch (2) { case 2: break; } log.push(1); break a; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: switch (1) { case 1: switch (2) { case 2: break; } log.push(1); break b; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: switch (1) { case 1: switch (2) { case 2: break; } log.push(1); break a; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: switch (1) { case 1: switch (2) { case 2: break; } log.push(1); break b; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: switch (1) { case 1: switch (2) { case 2: break; } log.push(1); break c; case 2: log.push(2); } log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of try
var out = [], log;
log = []; a: try { log.push(1); break a; } finally { log.push("f"); } log.push("end"); out.push(log.join(""));
log = []; a: b: try { log.push(1); break a; } finally { log.push("f"); } log.push("end"); out.push(log.join(""));
log = []; a: b: try { log.push(1); break b; } finally { log.push("f"); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: try { log.push(1); break a; } finally { log.push("f"); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: try { log.push(1); break b; } finally { log.push("f"); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: try { log.push(1); break c; } finally { log.push("f"); } log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of catch
var out = [], log;
log = []; a: try { throw 1; } catch (e) { log.push(e); break a; } finally { log.push("f"); } log.push("end"); out.push(log.join(""));
log = []; a: b: try { throw 1; } catch (e) { log.push(e); break a; } finally { log.push("f"); } log.push("end"); out.push(log.join(""));
log = []; a: b: try { throw 1; } catch (e) { log.push(e); break b; } finally { log.push("f"); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: try { throw 1; } catch (e) { log.push(e); break a; } finally { log.push("f"); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: try { throw 1; } catch (e) { log.push(e); break b; } finally { log.push("f"); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: try { throw 1; } catch (e) { log.push(e); break c; } finally { log.push("f"); } log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of finally
var out = [], log;
log = []; a: try { log.push(1); throw 2; } finally { log.push("f"); break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: try { log.push(1); throw 2; } finally { log.push("f"); break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: try { log.push(1); throw 2; } finally { log.push("f"); break b; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: try { log.push(1); throw 2; } finally { log.push("f"); break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: try { log.push(1); throw 2; } finally { log.push("f"); break b; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: try { log.push(1); throw 2; } finally { log.push("f"); break c; } log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of try inside a block
var out = [], log;
log = []; a: { try { try { break a; } finally { log.push("a"); } } finally { log.push("b"); } log.push("no"); } log.push("end"); out.push(log.join(""));
log = []; a: b: { try { try { break a; } finally { log.push("a"); } } finally { log.push("b"); } log.push("no"); } log.push("end"); out.push(log.join(""));
log = []; a: b: { try { try { break b; } finally { log.push("a"); } } finally { log.push("b"); } log.push("no"); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: { try { try { break a; } finally { log.push("a"); } } finally { log.push("b"); } log.push("no"); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: { try { try { break b; } finally { log.push("a"); } } finally { log.push("b"); } log.push("no"); } log.push("end"); out.push(log.join(""));
log = []; a: b: c: { try { try { break c; } finally { log.push("a"); } } finally { log.push("b"); } log.push("no"); } log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of for
var out = [], log;
log = []; a: for (var i = 0; i < 3; i++) { log.push(i); if (i === 1) break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: for (var i = 0; i < 3; i++) { log.push(i); if (i === 1) break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: for (var i = 0; i < 3; i++) { log.push(i); if (i === 1) break b; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: for (var i = 0; i < 3; i++) { log.push(i); if (i === 1) break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: for (var i = 0; i < 3; i++) { log.push(i); if (i === 1) break b; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: for (var i = 0; i < 3; i++) { log.push(i); if (i === 1) break c; } log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of while
var out = [], log;
log = []; a: while (true) { log.push(1); break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: while (true) { log.push(1); break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: while (true) { log.push(1); break b; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: while (true) { log.push(1); break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: while (true) { log.push(1); break b; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: while (true) { log.push(1); break c; } log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of do while
var out = [], log;
log = []; a: do { log.push(1); break a; } while (true); log.push("end"); out.push(log.join(""));
log = []; a: b: do { log.push(1); break a; } while (true); log.push("end"); out.push(log.join(""));
log = []; a: b: do { log.push(1); break b; } while (true); log.push("end"); out.push(log.join(""));
log = []; a: b: c: do { log.push(1); break a; } while (true); log.push("end"); out.push(log.join(""));
log = []; a: b: c: do { log.push(1); break b; } while (true); log.push("end"); out.push(log.join(""));
log = []; a: b: c: do { log.push(1); break c; } while (true); log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of for of
var out = [], log;
log = []; a: for (var v of [1, 2, 3]) { log.push(v); if (v === 2) break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: for (var v of [1, 2, 3]) { log.push(v); if (v === 2) break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: for (var v of [1, 2, 3]) { log.push(v); if (v === 2) break b; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: for (var v of [1, 2, 3]) { log.push(v); if (v === 2) break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: for (var v of [1, 2, 3]) { log.push(v); if (v === 2) break b; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: for (var v of [1, 2, 3]) { log.push(v); if (v === 2) break c; } log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of for in
var out = [], log;
log = []; a: for (var k in { a: 1, b: 2 }) { log.push(k); break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: for (var k in { a: 1, b: 2 }) { log.push(k); break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: for (var k in { a: 1, b: 2 }) { log.push(k); break b; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: for (var k in { a: 1, b: 2 }) { log.push(k); break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: for (var k in { a: 1, b: 2 }) { log.push(k); break b; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: for (var k in { a: 1, b: 2 }) { log.push(k); break c; } log.push("end"); out.push(log.join(""));
out.join(" ");

//// break to each label of with
var out = [], log;
log = []; a: with ({ q: 1 }) { log.push(q); break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: with ({ q: 1 }) { log.push(q); break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: with ({ q: 1 }) { log.push(q); break b; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: with ({ q: 1 }) { log.push(q); break a; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: with ({ q: 1 }) { log.push(q); break b; } log.push("end"); out.push(log.join(""));
log = []; a: b: c: with ({ q: 1 }) { log.push(q); break c; } log.push("end"); out.push(log.join(""));
out.join(" ");

//// continue to the last label of for
var out = [], log, n, fs;
log = []; n = 0; fs = []; a: for (var i = 0; i < 4; i++) { log.push(i); if (i & 1) continue a; log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: for (var i = 0; i < 4; i++) { log.push(i); if (i & 1) continue b; log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: c: for (var i = 0; i < 4; i++) { log.push(i); if (i & 1) continue c; log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
out.join(" ");

//// continue to the last label of while
var out = [], log, n, fs;
log = []; n = 0; fs = []; a: while (n++ < 4) { log.push(n); if (n & 1) continue a; log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: while (n++ < 4) { log.push(n); if (n & 1) continue b; log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: c: while (n++ < 4) { log.push(n); if (n & 1) continue c; log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
out.join(" ");

//// continue to the last label of do while
var out = [], log, n, fs;
log = []; n = 0; fs = []; a: do { log.push(n); if (n & 1) continue a; log.push("-"); } while (n++ < 4); log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: do { log.push(n); if (n & 1) continue b; log.push("-"); } while (n++ < 4); log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: c: do { log.push(n); if (n & 1) continue c; log.push("-"); } while (n++ < 4); log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
out.join(" ");

//// continue to the last label of for of
var out = [], log, n, fs;
log = []; n = 0; fs = []; a: for (var v of [1, 2, 3]) { log.push(v); if (v === 2) continue a; log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: for (var v of [1, 2, 3]) { log.push(v); if (v === 2) continue b; log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: c: for (var v of [1, 2, 3]) { log.push(v); if (v === 2) continue c; log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
out.join(" ");

//// continue to the last label of for in
var out = [], log, n, fs;
log = []; n = 0; fs = []; a: for (var k in { a: 1, b: 2 }) { log.push(k); if (k === "a") continue a; log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: for (var k in { a: 1, b: 2 }) { log.push(k); if (k === "a") continue b; log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: c: for (var k in { a: 1, b: 2 }) { log.push(k); if (k === "a") continue c; log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
out.join(" ");

//// continue to the last label of from an inner loop
var out = [], log, n, fs;
log = []; n = 0; fs = []; a: for (var i = 0; i < 3; i++) { for (var j = 0; j < 3; j++) { log.push(i, j); if (j === 1) continue a; } } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: for (var i = 0; i < 3; i++) { for (var j = 0; j < 3; j++) { log.push(i, j); if (j === 1) continue b; } } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: c: for (var i = 0; i < 3; i++) { for (var j = 0; j < 3; j++) { log.push(i, j); if (j === 1) continue c; } } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
out.join(" ");

//// continue to the last label of from a switch
var out = [], log, n, fs;
log = []; n = 0; fs = []; a: for (var i = 0; i < 3; i++) { switch (i) { case 1: continue a; default: log.push(i); } log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: for (var i = 0; i < 3; i++) { switch (i) { case 1: continue b; default: log.push(i); } log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: c: for (var i = 0; i < 3; i++) { switch (i) { case 1: continue c; default: log.push(i); } log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
out.join(" ");

//// continue to the last label of from a labelled block
var out = [], log, n, fs;
log = []; n = 0; fs = []; a: for (var i = 0; i < 3; i++) { x: y: { if (i === 0) break x; if (i === 1) break y; if (i === 2) continue a; } log.push(i); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: for (var i = 0; i < 3; i++) { x: y: { if (i === 0) break x; if (i === 1) break y; if (i === 2) continue b; } log.push(i); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: c: for (var i = 0; i < 3; i++) { x: y: { if (i === 0) break x; if (i === 1) break y; if (i === 2) continue c; } log.push(i); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
out.join(" ");

//// continue to the last label of through finally
var out = [], log, n, fs;
log = []; n = 0; fs = []; a: for (var i = 0; i < 3; i++) { try { try { if (i === 1) continue a; log.push(i); } finally { log.push("f"); } } finally { log.push("g"); } log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: for (var i = 0; i < 3; i++) { try { try { if (i === 1) continue b; log.push(i); } finally { log.push("f"); } } finally { log.push("g"); } log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: c: for (var i = 0; i < 3; i++) { try { try { if (i === 1) continue c; log.push(i); } finally { log.push("f"); } } finally { log.push("g"); } log.push("-"); } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
out.join(" ");

//// continue to the last label of out of finally
var out = [], log, n, fs;
log = []; n = 0; fs = []; a: for (var i = 0; i < 3; i++) { try { throw i; } finally { log.push("f"); continue a; } } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: for (var i = 0; i < 3; i++) { try { throw i; } finally { log.push("f"); continue b; } } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: c: for (var i = 0; i < 3; i++) { try { throw i; } finally { log.push("f"); continue c; } } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
out.join(" ");

//// continue to the last label of out of an iterator
var out = [], log, n, fs;
log = []; n = 0; fs = []; a: for (var i = 0; i < 2; i++) { for (var v of { [Symbol.iterator]() { return { next() { return { value: 1, done: false }; }, return() { log.push("r"); return {}; } }; } }) { x: z: { log.push(v); continue a; } } } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: for (var i = 0; i < 2; i++) { for (var v of { [Symbol.iterator]() { return { next() { return { value: 1, done: false }; }, return() { log.push("r"); return {}; } }; } }) { x: z: { log.push(v); continue b; } } } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
log = []; n = 0; fs = []; a: b: c: for (var i = 0; i < 2; i++) { for (var v of { [Symbol.iterator]() { return { next() { return { value: 1, done: false }; }, return() { log.push("r"); return {}; } }; } }) { x: z: { log.push(v); continue c; } } } log.push("end"); out.push(log.concat(fs.map(f => f())).join(""));
out.join(" ");

//// a return through labelled try and finally
function f(m) { var log = []; a: b: try { c: d: { if (m === 0) return "r"; if (m === 1) break a; if (m === 2) break b; if (m === 3) break c; break d; } log.push("after"); } finally { log.push("f"); if (m === 5) break a; } log.push("end"); return log.join(); }
[0, 1, 2, 3, 4, 5].map(f).join(" ");

//// finally overrides a return with a labelled break
function f(l) { a: b: try { return 1; } finally { if (l) break a; else break b; } return 2; } [f(0), f(1)].join();

//// completion value of labelled statements 1
a: b: { 1; break a; 2 }

//// completion value of labelled statements 2
a: b: { 1; break b; 2 }

//// completion value of labelled statements 3
a: b: if (1) { 5; break a }

//// completion value of labelled statements 4
a: b: switch (1) { case 1: 6; break a; default: 7 }

//// completion value of labelled statements 5
a: b: 8

//// completion value of labelled statements 6
a: b: { }

//// completion value of labelled statements 7
1; a: b: ;

//// completion value of labelled statements 8
a: b: for (var i = 0; i < 2; i++) { i; continue b }

//// completion value of labelled statements 9
1; a: b: { break a }

//// labels in generators
function* g() { a: b: for (var i = 0; i < 3; i++) { c: d: try { yield i; if (i === 1) break c; if (i === 2) break a; } finally { yield "f" + i; } yield "-"; } yield "end"; } [...g()].join();

//// labels that are errors
[ "a: b: { break c }", "a: b: { continue a }", "a: a: ;", "a: b: a: { }", "a: b: { (function () { break a })() }", "a: b: switch (1) { case 1: continue b }", "a: { b: while (0) continue a }", "a: { } break a", "a: b: { } a: b: { break a }", "a: { } a: { break a }", "a: b: { c: d: { break a } }", "'use strict'; yield: 1", "yield: await: { break yield }", "a: b: { () => { a: { break a } } }", "a: while (0) { b: { continue a } }"].map(function (s) { try { Function(s); return "ok"; } catch (e) { return e.name; } }).join();

//// many labels on one block
var names = Array.from({ length: 200 }, (_, i) => "l" + i), text = names.map(n => n + ": ").join(""), sum = 0;
for (var n of names) sum += Function("var x = 1; " + text + "{ if (x) break " + n + "; x = 100; } return x")();
sum;

//// an unlabelled break inside labelled statements
var log = []; a: b: for (;;) { c: d: { e: switch (1) { case 1: break; } log.push(1); break; } log.push(2); } log.push(3); log.join();
//// completion of a try left with break, whose finally ends normally
a: try { 9; break a } finally { 10 }
//// completion of a try left with continue
do { 1; try { 2; continue } finally { 3 } } while (0)
//// completion of a finally left with break
a: try { 9 } finally { 10; break a }
//// completion of a finally with nothing in it left with break
1; a: try { 9 } finally { break a }
