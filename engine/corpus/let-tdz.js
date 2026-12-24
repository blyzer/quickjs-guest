//// read before the declaration in the same block
function f() { try { return x; let x = 1; } catch (e) { return e.name; } } f()
//// write before the declaration
function f() { try { x = 2; let x = 1; return x; } catch (e) { return e.name; } } f()
//// self reference in the initializer
function f() { var r = []; try { let a = a; } catch (e) { r.push(e.name); } try { const b = b + 1; } catch (e) { r.push(e.name); } try { let c = (c = 1); } catch (e) { r.push(e.name); } try { let d = typeof d; } catch (e) { r.push(e.name); } return r.join(); } f()
//// typeof in the dead zone throws, of an undeclared name does not
function f() { var r = [typeof nope]; { try { typeof z; r.push('no'); let z; } catch (e) { r.push(e.name); } } let y; r.push(typeof y); return r.join(); } f()
//// let without an initializer is initialized to undefined
function f() { let a; a = a === undefined ? 1 : 2; return a; } f()
//// later declarator reads an earlier one, an earlier one a later
function f() { var r = []; let a = 1, b = a + 1; r.push(b); try { let c = d, d = 1; } catch (e) { r.push(e.name); } return r.join(); } f()
//// destructuring defaults see only what is bound already
function f() { var r = []; let {a = 1, b = a + 1} = {}; r.push(a, b); try { let {c = d, d = 1} = {}; } catch (e) { r.push(e.name); } try { let [g = g] = []; } catch (e) { r.push(e.name); } let [h = 1, i = h * 5] = []; r.push(i); return r.join(); } f()
//// destructuring: computed key and target of a later name
function f() { var r = []; try { let {[k]: v, k} = {k: 'q', q: 1}; } catch (e) { r.push(e.name); } let {n, [n]: w} = {n: 'z', z: 9}; r.push(w); return r.join(); } f()
//// destructuring from itself
function f() { try { let [p] = [p]; } catch (e) { return e.name; } } f()
//// destructuring assignment before and after the declaration
function f() { var r = []; try { [u] = [1]; let u; } catch (e) { r.push(e.name); } let v; [v, r[1]] = [5, 6]; ({v} = {v: v + 1}); r.push(v); return r.join(); } f()
//// switch: a case past the declaration
function f(n) { try { switch (n) { case 0: let x = 'zero'; return x; case 1: return x; case 2: x = 3; return x; case 3: return typeof x; } } catch (e) { return e.name; } } [f(0), f(1), f(2), f(3)].join()
//// switch: fall through initializes, a jump does not
function f(n) { var r = []; try { switch (n) { case 0: let x = 5; r.push(x); case 1: r.push(x); x++; r.push(x); } } catch (e) { r.push(e.name); } return r.join(); } [f(0), f(1)].join('/')
//// switch: default in the middle
function f(n) { try { switch (n) { case 0: const c = 1; default: return c; case 2: return c + 1; } } catch (e) { return e.name; } } [f(0), f(1), f(2)].join()
//// switch: declared in a later case, used in an earlier one
function f(n) { try { switch (n) { case 0: return x; case 1: let x = 1; return x; } } catch (e) { return e.name; } } [f(0), f(1)].join()
//// switch: the case expressions run before any declaration
function f(n) { try { switch (n) { case x: return 1; default: let x = 2; return x; } } catch (e) { return e.name; } } f(0)
//// switch inside a loop: each entry starts over
function f() { var r = []; for (var i = 0; i < 3; i++) { try { switch (i) { case 0: let x = i; r.push(x); break; default: r.push(x); } } catch (e) { r.push(e.name); } } return r.join(); } f()
//// switch: an outer let is not affected
function f(n) { let o = 1; switch (n) { case 0: let p = 2; o += p; break; case 1: o += 10; case 2: p = 1; } return o; } var r = [f(0)]; try { f(1); } catch (e) { r.push(e.name); } r.join()
//// switch nested in a case
function f(n, m) { try { switch (n) { case 0: let a = 1; switch (m) { case 0: let b = a; return b; case 1: return a + 1; case 2: return b; } case 1: return a; } } catch (e) { return e.name; } } [f(0, 0), f(0, 1), f(0, 2), f(0, 3), f(1, 0)].join()
//// switch: class and destructuring declarations
function f(n) { try { switch (n) { case 0: class K { v() { return 1; } } let {q} = {q: 2}; case 1: return new K().v() + q; case 2: return q; } } catch (e) { return e.name; } } [f(0), f(1), f(2)].join()
//// a loop enters the block again: uninitialized each time
function f() { var r = []; for (var i = 0; i < 3; i++) { try { if (i > 0) r.push(x); let x = i; r.push(x); } catch (e) { r.push(e.name); } } return r.join(); } f()
//// while and do-while enter the block again
function f() { var r = [], n = 0; while (n++ < 2) { try { if (n == 2) r.push(typeof y); let y = n; r.push(y); } catch (e) { r.push(e.name); } } do { try { if (n == 4) z = 1; let z = n; r.push(z); } catch (e) { r.push(e.name); } } while (n++ < 4); return r.join(); } f()
//// continue skips the declaration
function f() { var r = []; for (var i = 0; i < 4; i++) { if (i % 2) continue; let x = i * 10; x++; r.push(x); } return r.join(); } f()
//// the slot of a finished block is reused
function f() { var r = []; { let a = 'old'; r.push(a); } { try { r.push(b); } catch (e) { r.push(e.name); } let b = 'new'; r.push(b); } return r.join(); } f()
//// for-of and for-in bindings
function f() { var r = []; for (let x of [1, 2]) { x += 1; r.push(x); } for (const k in {a: 1, b: 2}) { r.push(k); try { k = 1; } catch (e) { r.push(e.name); } } for (let [a, b = a] of [[1], [2, 3]]) r.push(a + b); return r.join(); } f()
//// for-of: the body redeclares and reads early
function f() { var r = []; for (let x of [1, 2]) { try { r.push(x); let x = 5; } catch (e) { r.push(e.name); } } return r.join(); } f()
//// for-let: head, body and update
function f() { var r = []; for (let i = 0, n = i + 3; i < n; i++) { let j = i * 2; r.push(j); } return r.join(); } f()
//// for-let: the head reads itself
function f() { try { for (let i = i; ;) return 'no'; } catch (e) { return e.name; } } f()
//// for-const
function f() { var r = []; try { for (const i = 0; i < 2; i++) r.push(i); } catch (e) { r.push(e.name); } return r.join(); } f()
//// for-let captured per iteration
function f() { var fs = []; for (let i = 0; i < 3; i++) { fs.push(() => i); i += 0; } return fs.map(g => g()).join(); } f()
//// for-let captured and changed by the closure
function f() { var fs = []; for (let i = 0; i < 3; i++) fs.push([() => ++i, () => i]); fs[0][0](); fs[2][0](); return fs.map(p => p[1]()).join(); } f()
//// for-let captured in the head only
function f() { var g; for (let i = 0, h = () => i; i < 3; i++) g = h; return g(); } f()
//// a closure called before the declaration
function f() { var r = []; function g() { return x; } try { r.push(g()); } catch (e) { r.push(e.name); } let x = 1; r.push(g()); return r.join(); } f()
//// a hoisted function assigns early
function f() { try { set(); let x = 1; return x; } catch (e) { return e.name; } function set() { x = 5; } } f()
//// a closure made in the initializer
function f() { var r = []; let g = () => g; r.push(g() === g); try { let h = (() => h)(); } catch (e) { r.push(e.name); } return r.join(); } f()
//// a closure from an earlier iteration sees its own variable
function f() { var fs = []; for (var i = 0; i < 2; i++) { fs.push(() => x); try { if (i) fs[0](); else fs[0](); } catch (e) { fs.push(() => e.name); } let x = i; } return fs.map(g => g()).join(); } f()
//// a label jumps out before the declaration
function f(b) { a: { if (b) break a; let x = 1; x++; return x; } return 'out'; } [f(true), f(false)].join()
//// a label around the block, entered again
function f() { var n = 0, r = []; o: while (true) { let x; if (n++ < 2) { r.push(x); x = n; continue o; } r.push(x === undefined); break; } return r.join(); } f()
//// try, catch and finally around declarations
function f() { var r = []; try { throw 1; let a = 1; } catch (e) { let a = e + 1; r.push(a); } finally { let a = 9; r.push(a++); r.push(a); } return r.join(); } f()
//// the initializer throws and the block is left
function f() { var r = []; for (var i = 0; i < 2; i++) { try { let x = i ? 7 : null.q; r.push(x); } catch (e) { r.push(e.name); } } return r.join(); } f()
//// class declarations
function f() { var r = []; try { new C(); } catch (e) { r.push(e.name); } class C { constructor() { this.v = 1; } } r.push(new C().v); C = 5; r.push(C); return r.join(); } f()
//// generator: a declaration after a yield
function* g() { let a = yield 1; a += 1; let b = yield a; { try { yield c; } catch (e) { yield e.name; } let c = 3; yield a + b + c; } } var it = g(); [it.next().value, it.next(10).value, it.next(5).value, it.next().value].join()
//// generator: return and throw into a dead zone
function* g() { try { let a = yield 1; yield a; } finally { let a = 'fin'; yield a; } } var i = g(); i.next(); var x = i.return(3); var y = i.next(); [x.value, x.done, y.value, y.done].join()
//// async function locals
var out; async function f() { let r = []; for (let i = 0; i < 3; i++) { const v = await i; r.push(v * 2); } try { q; let q = await 1; } catch (e) { r.push(e.name); } out = r.join(); } f();
//@@
out
//// logical assignment and update forms
function f() { let a = null, b = 1, c = 0; a ??= 5; b &&= 7; c ||= 9; a++; --b; c **= 2; return [a, b, c].join(); } f()
//// logical assignment in the dead zone
function f() { var r = []; for (var g of [() => { a ??= 1; let a; }, () => { a++; let a; }, () => { a += 1; let a; }]) try { g(); } catch (e) { r.push(e.name); } return r.join(); } f()
//// shadowing: the inner declaration hides an initialized outer one
function f() { let x = 'outer'; var r = [x]; { try { r.push(x); let x = 'inner'; } catch (e) { r.push(e.name); } } { let x = 'in'; x += '!'; r.push(x); } r.push(x); return r.join(); } f()
//// conditional expression around the declaration's use
function f(c) { let r = c ? 'a' : 'b'; let s = c && r; return [r, s].join(); } [f(true), f(false)].join()
//// a function declared in a block reads a later let
function f() { { try { g(); } catch (e) { var n = e.name; } let y = 4; function g() { return y; } return [n, g()].join(); } } f()
//// script-level dead zone
var r = []; try { t; } catch (e) { r.push(e.name); } try { t = 1; } catch (e) { r.push(e.name); } let t = 5; r.push(t); r.join()
//// script-level block and loop
var r = []; { try { v; } catch (e) { r.push(e.name); } let v = 1; v += 2; r.push(v); } for (let i = 0; i < 2; i++) { const w = i + 1; r.push(w); } r.join()
//// nested loops with inner lets
function f(n) { let s = 0; for (let i = 0; i < n; i++) { for (let j = i; j < n; j++) { let k = i * j; if (k % 2) continue; s += k; } } return s; } f(8)
//// objects and strings held in a let
function f() { let a = [1, 2, 3], t = ''; for (let i = 0; i < a.length; i++) { let v = a[i]; a[i] = v * v; t += v; } return a.join() + t; } f()
//// for-of and for-in heads: the loop's name is in its dead zone
let a = [1, 2]; let r = []; for (const f of [() => { for (const a of a); }, () => { for (let a of a); }, () => { for (const a in a); }, () => { for (let a in a); }, () => { for (let zz of [typeof zz]); }, () => { for (let zz of [zz = 1]); }, () => { for (var b of a); }]) { try { f(); r.push('none'); } catch (e) { r.push(e.name); } } r.join()
//// for-of and for-in heads: names of a pattern
let a = [[1], [2]]; let r = []; for (const f of [() => { for (const [a] of a); }, () => { for (let { x: [b, ...a] } of a); }, () => { for (const { length: a } in a); }, () => { for (const [, c = a] of a) r.push(c.length); }]) { try { f(); r.push('none'); } catch (e) { r.push(e.name); } } r.join()
//// for-of heads: a closure in the head keeps the dead variable
let x = 'outer', p, q, r = []; for (let x of (p = () => x, [1, 2])) { q = q || (() => x); r.push(x); try { r.push(p()); } catch (e) { r.push(e.name); } } try { r.push(p()); } catch (e) { r.push(e.name); } r.push(q(), x); r.join()
//// for-in heads: a closure in the head keeps the dead variable
let x = 'outer', p, r = []; for (const x in (p = () => x, { k: 1 })) { r.push(x); try { r.push(p()); } catch (e) { r.push(e.name); } } r.join()
//// for-of heads: a direct eval in the head
let a = [1, 2]; let r = []; for (const f of [() => { for (const a of eval('a')); }, () => { 'use strict'; for (const [a] of eval('a')); }, () => { for (let a in (() => eval('a'))()); }, () => { for (const b of eval('a')) r.push(b); }, () => { for (const b of eval('var c = 5; [c]')) r.push(b + c); }, () => { for (let b of eval('var b; [1]')); }]) { try { f(); r.push('none'); } catch (e) { r.push(e.name); } } r.join()
//// for-of heads: a yield in a head with a scope of its own
var r = []; function* g() { try { for (const a of [yield () => a]) r.push(a); } finally { r.push('f'); } } var i = g(), f = i.next().value; try { f(); } catch (e) { r.push(e.name); } i.next(9); i = g(); f = i.next().value; i.return(4); try { f(); } catch (e) { r.push(e.name); } r.join()
//// for-of heads: nested loops of one name
let r = []; for (let a of [[1, 2], [3]]) for (let b of a) r.push(b); try { for (let a of [[1]]) for (let a of a) r.push(a); } catch (e) { r.push(e.name); } r.join()
