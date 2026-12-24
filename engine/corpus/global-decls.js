//// header note
// What a script may declare in the global scope: it is checked before any of it is created. A line `//@@`
// starts the next script.
//// global declarations: a var on a global object that is not extensible
Object.preventExtensions(globalThis);
//@@
var zz;
//// global declarations: a function on a global object that is not extensible
Object.preventExtensions(globalThis);
//@@
function zz() {}
//// global declarations: names that are there already can be declared again
var a = 1; function f() { return 1; } Object.preventExtensions(globalThis);
//@@
let l = 5; const c = 6; class K {} var a; function f() { return 2; } [a, f(), l, c, typeof K].join()
//// global declarations: a function over a property that cannot take it
Object.defineProperty(globalThis, 'q', { value: 1, writable: true, enumerable: false, configurable: false });
//@@
function q() {}
//// global declarations: a function over a fixed property that can take it
Object.defineProperty(globalThis, 'q', { value: 1, writable: true, enumerable: true, configurable: false });
//@@
function q() {} typeof q + delete globalThis.q
//// global declarations: a let over a fixed property, and a var over a let
var r = []; Object.defineProperty(globalThis, 'q', { value: 1, configurable: false }); let l; for (var t of ['var l', 'function l() {}', 'var q; q']) { try { r.push((0, eval)(t)); } catch (e) { r.push(e.name); } } r.join()
//@@
let q;
//// global declarations: a var with the name of an earlier let
let l;
//@@
var n1, l;
