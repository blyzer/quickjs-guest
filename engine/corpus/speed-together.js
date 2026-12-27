//// a cached write to the global object is seen by a read of the global, and the other way round
var g = 0, out = []; function w(o, v) { o.g = v; } var p = {g: 1};
for (var i = 0; i < 6; i++) { w(globalThis, i); out.push(g); w(p, -i); out.push(p.g, g); g = i * 10; out.push(globalThis.g); } out.join()
//// a constructor called as a function adds its properties to the global object
function C(n) { this.addedOne = n; this.addedTwo = n + 1; return this; } var out = [];
for (var i = 0; i < 5; i++) { new C(i); } for (var i = 0; i < 4; i++) { C.call(undefined, i); out.push(addedOne, addedTwo); new C(9); } out.join()
//// a site that adds to new objects and then to the global object
function add(o, v) { o.fresh1 = v; } var out = []; for (var i = 0; i < 5; i++) add({}, i); out.push(typeof fresh1);
add(globalThis, 7); out.push(fresh1); add(globalThis, 8); out.push(fresh1); delete globalThis.fresh1; out.push(typeof fresh1); add(globalThis, 9); out.push(fresh1); out.join()
//// a method of a global that becomes another kind of value on the way
var o = {m: function () { return 1; }}, out = [];
for (var i = 0; i < 8; i++) { if (i === 3) o = 'text'; if (i === 5) o = {m: function () { return 3; }}; if (i === 4) String.prototype.m = function () { return 2; };
  try { out.push(o.m()); } catch (e) { out.push(e.name); } } delete String.prototype.m; out.join()
//// a getter on the global object between two globals of one instruction
var b = 1, out = []; Object.defineProperty(globalThis, 'a', {configurable: true, get: function () { b += 1; return b; }});
for (var i = 0; i < 4; i++) { out.push(a + b, a < b, a === b); } out.join()
//// steps of a global that is a string, an object and read-only
var out = []; var n = '5'; n++; out.push(n, typeof n); n = {valueOf: function () { return 7; }}; out.push(n++, n); n = 5n; n++; out.push(String(n));
Object.defineProperty(globalThis, 'ro', {value: 1, writable: false, configurable: true}); for (var i = 0; i < 3; i++) ro++; out.push(ro); out.join()
//// elements of a global array by a local index, with a hole, past the end and with a getter
var arr = [1, , 3]; Object.prototype[1] = 'up'; function f() { var s = ''; for (var i = 0; i < 5; i++) s += arr[i] + ' '; return s; } var r = f() + f(); delete Object.prototype[1]; r + f()
//// built-ins of a global array while the array is replaced, frozen and made sparse
var a = [], out = []; for (var i = 0; i < 12; i++) { if (i === 4) a = [9]; if (i === 7) Object.freeze(a); if (i === 9) a = new Array(5); if (i === 10) a[4000000000] = 1;
  try { out.push(a.push(i), a.pop()); } catch (e) { out.push(e.name); } } out.push(a.length); out.join()
//// Math replaced and wrapped at a warm place
var out = [], floor = Math.floor; function f(x) { return Math.floor(x); } for (var i = 0; i < 6; i++) { if (i === 2) Math.floor = function (x) { return 'mine' + x; }; if (i === 4) Math.floor = floor; out.push(f(i + 0.5)); } out.join()
//// prototypes changed while a constructor and a method are warm
function A(v) { this.v = v; this.w = v; } A.prototype.m = function () { return this.v; }; var out = [];
for (var i = 0; i < 9; i++) { if (i === 3) Object.defineProperty(A.prototype, 'w', {configurable: true, set: function (x) { out.push('set' + x); }}); if (i === 5) delete A.prototype.w;
  if (i === 7) A.prototype = {m: function () { return -this.v; }}; var o = new A(i); out.push(o.m(), Object.keys(o).length); } out.join()
//// the lexical global is written by eval, by a function and in one instruction with another
let x1 = 1, y1 = 5; var out = []; function bump() { x1++; } for (let i = 0; i < 5; i++) { bump(); (0, eval)('y1 -= 1'); if (x1 < y1) out.push('lt'); else out.push(x1, y1); } out.join()
//// a dead zone between two globals of one instruction
var out = []; function f() { return one < two; } var one = 1; try { f(); } catch (e) { out.push(e.name); } let two = 2; out.push(f(), f()); out.join()
