//// array pattern in a declaration
var [a, b, c] = [1, 2]; [a, b, c].join() + typeof c
//// array pattern with elisions
var [, , x, , y] = [1, 2, 3, 4, 5]; x + y
//// array pattern with defaults
var [a = 10, b = 20, c = 30] = [1, undefined]; a + ',' + b + ',' + c
//// array pattern with rest
var [h, ...t] = [1, 2, 3, 4]; h + ':' + t.join() + ':' + t.length
//// array rest of nothing
var [...r] = []; r.length
//// array pattern over a string
var [p, q] = 'xyz'; p + q
//// array pattern over a custom iterable
var it = {}; it[Symbol.iterator] = function () { var i = 0; return { next: function () { i = i + 1; return { value: i, done: i > 3 }; } }; };
var [a, b, c, d] = it; [a, b, c, d].join()
//// array pattern closes the iterator when it is not exhausted
var log = []; var it = {}; it[Symbol.iterator] = function () { return { next: function () { log.push('n'); return { value: 1, done: false }; }, return: function () { log.push('r'); return {}; } }; };
var [a] = it; log.join()
//// array pattern does not close an exhausted iterator
var log = []; var it = {}; it[Symbol.iterator] = function () { return { next: function () { log.push('n'); return { value: 1, done: true }; }, return: function () { log.push('r'); return {}; } }; };
var [a] = it; log.join()
//// array pattern with a rest does not close
var log = []; var it = {}; it[Symbol.iterator] = function () { var i = 0; return { next: function () { log.push('n'); i = i + 1; return { value: i, done: i > 2 }; }, return: function () { log.push('r'); return {}; } }; };
var [...a] = it; log.join() + ':' + a.join()
//// array pattern closes the iterator when a default throws
var log = []; var it = {}; it[Symbol.iterator] = function () { return { next: function () { return { value: undefined, done: false }; }, return: function () { log.push('r'); return {}; } }; };
var r; try { var [a = (function () { throw 7; })()] = it; } catch (e) { r = e } r + ':' + log.join()
//// array pattern does not close when next throws
var log = []; var it = {}; it[Symbol.iterator] = function () { return { next: function () { throw 9; }, return: function () { log.push('r'); return {}; } }; };
var r; try { var [a] = it; } catch (e) { r = e } r + ':' + log.join()
//// array pattern: a throwing return is ignored when an error is passing
var it = {}; it[Symbol.iterator] = function () { return { next: function () { return { value: undefined, done: false }; }, return: function () { throw 'ret'; } }; };
var r; try { var [a = (function () { throw 'first'; })()] = it; } catch (e) { r = e } r
//// array pattern: a throwing return propagates on a normal end
var it = {}; it[Symbol.iterator] = function () { return { next: function () { return { value: 1, done: false }; }, return: function () { throw 'ret'; } }; };
var r; try { var [a] = it; } catch (e) { r = e } r
//// array pattern of undefined throws a TypeError
var r; try { var [a] = undefined; } catch (e) { r = e instanceof TypeError } r
//// array pattern of null throws a TypeError
var r; try { var [a] = null; } catch (e) { r = e instanceof TypeError } r
//// array pattern of a non-iterable throws a TypeError
var r; try { var [a] = 5; } catch (e) { r = e instanceof TypeError } r
//// nested array patterns
var [a, [b, [c]], d] = [1, [2, [3]], 4]; a + b + c + d
//// object pattern in a declaration
var { a, b } = { a: 1, b: 2 }; a + b
//// object pattern with renames
var { a: x, b: y } = { a: 1, b: 2 }; x + y
//// object pattern with defaults
var { a = 5, b = 6 } = { a: 1 }; a + b
//// object pattern with a renamed default
var { a: x = 5 } = {}; x
//// object pattern with a computed key
var k = 'foo'; var { [k]: v } = { foo: 3 }; v
//// object pattern with string and number keys
var { 'a b': x, 0: y, 1.5: z } = { 'a b': 1, 0: 2, 1.5: 3 }; x + y + z
//// object pattern with a rest
function ser(o) { return Object.keys(o).map(function (k) { return k + '=' + o[k]; }).join(); } var { a, ...r } = { a: 1, b: 2, c: 3 }; ser(r)
//// object rest leaves out a computed key
function ser(o) { return Object.keys(o).map(function (k) { return k + '=' + o[k]; }).join(); } var k = 'b'; var { [k]: v, ...r } = { a: 1, b: 2, c: 3 }; ser(r) + v
//// object rest copies only own enumerable properties
function ser(o) { return Object.keys(o).map(function (k) { return k + '=' + o[k]; }).join(); } var proto = { inherited: 1 }; var o = Object.create(proto); o.own = 2; Object.defineProperty(o, 'hidden', { value: 3, enumerable: false });
var { ...r } = o; ser(r)
//// object rest copies symbol keys
var s = Symbol('s'); var o = { a: 1 }; o[s] = 2; var { ...r } = o; r[s]
//// object rest of a string
function ser(o) { return Object.keys(o).map(function (k) { return k + '=' + o[k]; }).join(); } var { length, ...r } = 'ab'; length + ser(r)
//// object pattern of undefined throws a TypeError
var r; try { var { a } = undefined; } catch (e) { r = e instanceof TypeError } r
//// object pattern of null throws a TypeError
var r; try { var { a } = null; } catch (e) { r = e instanceof TypeError } r
//// object pattern of a primitive reads from its prototype
var { toFixed } = 5; typeof toFixed
//// an empty object pattern still checks its value
var r; try { var {} = null; } catch (e) { r = e instanceof TypeError } r
//// an empty pattern accepts a number
var {} = 5; 'ok'
//// getters run in order
var log = []; var o = { get a() { log.push('a'); return 1; }, get b() { log.push('b'); return 2; } };
var { b, a } = o; log.join()
//// nested object and array patterns
var { a: [x, { b: y }] } = { a: [1, { b: 2 }] }; x + y
//// nested default patterns
var { a: { b = 3 } = {} } = {}; b
//// let and const declarations
let [p, q] = [1, 2]; const { r, s } = { r: 3, s: 4 }; p + q + r + s
//// const pattern is read-only
const [c] = [1]; var r; try { c = 2; } catch (e) { r = e instanceof TypeError } r
//// let pattern in the temporal dead zone
var r; try { [a] = [1]; let [a] = [2]; } catch (e) { r = e instanceof ReferenceError } r
//// assignment pattern to existing variables
var a, b; [a, b] = [1, 2]; a + b
//// assignment pattern swaps
var a = 1, b = 2; [a, b] = [b, a]; a + ',' + b
//// assignment pattern value is the right side
var a; var v = [1, 2]; ([a] = v) === v
//// object assignment pattern
var a, b; ({ a, b } = { a: 1, b: 2 }); a + b
//// object assignment pattern with renames
var x, y; ({ a: x, b: y } = { a: 1, b: 2 }); x + y
//// assignment pattern to member targets
var o = {}; [o.a, o['b']] = [1, 2]; o.a + o.b
//// assignment pattern to member targets in an object pattern
var o = {}; ({ a: o.x, b: o.y } = { a: 1, b: 2 }); o.x + o.y
//// assignment pattern rest to a member
var o = {}; [...o.r] = [1, 2, 3]; o.r.join()
//// the target object is evaluated before the value is fetched
var log = []; var o = {}; function t() { log.push('t'); return o; }
var src = {}; Object.defineProperty(src, 'a', { get: function () { log.push('g'); return 1; } });
({ a: t().x } = src); log.join()
//// the target object is evaluated before the iterator step
var log = []; var o = {}; function t() { log.push('t'); return o; }
var it = {}; it[Symbol.iterator] = function () { return { next: function () { log.push('n'); return { value: 1, done: false }; }, return: function () { log.push('r'); return {}; } }; };
[t().x] = it; log.join()
//// assignment pattern in an expression statement
var a, b, c; [a, [b, c]] = [1, [2, 3]]; a + b + c
//// assignment pattern defaults
var a, b; [a = 1, b = a + 1] = []; a + ',' + b
//// assignment pattern from a call
function f() { return [1, 2]; } var a, b; [a, b] = f(); a + b
//// assignment pattern to a const throws
const k = 1; var r; try { [k] = [2]; } catch (e) { r = e instanceof TypeError } r
//// anonymous functions in defaults are named
var { f = function () {} } = {}; f.name
//// anonymous arrows in array defaults are named
var [g = () => 1] = []; g.name
//// destructuring parameters
function f([a, b], { c, d }) { return a + b + c + d; } f([1, 2], { c: 3, d: 4 })
//// destructuring parameter with a default
function f({ a, b } = { a: 1, b: 2 }) { return a + b; } f() + f({ a: 10, b: 20 })
//// destructuring parameter defaults inside the pattern
function f({ a = 1, b = 2 } = {}) { return a + b; } f() + f({ a: 5 })
//// rest parameter pattern
function f(...[a, b]) { return a + b; } f(1, 2, 3)
//// rest parameter object pattern
function f(...{ length }) { return length; } f(1, 2, 3)
//// parameter patterns and function length
(function ([a], { b }) {}).length + (function ([a], b = 1) {}).length * 10
//// parameter pattern with a captured name
function f({ a }) { return function () { return a; }; } f({ a: 7 })()
//// parameter pattern with arguments object absent: closures see the bound names
function f([a, b]) { var g = function () { return a + b; }; return g(); } f([3, 4])
//// parameter pattern throws on undefined
function f({ a }) { return a; } var r; try { f(); } catch (e) { r = e instanceof TypeError } r
//// arrow with destructuring parameters
var f = ({ a }, [b]) => a + b; f({ a: 1 }, [2])
//// arrow with a destructuring parameter and a default
var f = ([a, b] = [1, 2]) => a + b; f() + f([10, 20])
//// method with a destructuring parameter
var o = { m({ a }) { return a; } }; o.m({ a: 4 })
//// catch with an array pattern
var r; try { throw [1, 2]; } catch ([a, b]) { r = a + b } r
//// catch with an object pattern
var r; try { throw { m: 'hi' }; } catch ({ m }) { r = m } r
//// catch pattern with a default
var r; try { throw {}; } catch ({ m = 'dflt' }) { r = m } r
//// for-of with an array pattern
var s = 0; for (var [a, b] of [[1, 2], [3, 4]]) s = s + a * b; s
//// for-of with an object pattern and let
var s = ''; for (let { k, v } of [{ k: 'a', v: 1 }, { k: 'b', v: 2 }]) s = s + k + v; s
//// for-of with const patterns and closures
var fs = []; for (const [i, j] of [[1, 2], [3, 4]]) fs.push(function () { return i + j; }); fs[0]() + fs[1]()
//// for-of with an assignment pattern
var a, b; for ([a, b] of [[1, 2], [3, 4]]); a + b
//// for-of with a destructuring entry
var m = [['x', 1], ['y', 2]]; var s = ''; for (var [k, v] of m) s = s + k + v; s
//// for-in with a pattern
var s = ''; for (var [c] in { ab: 1, cd: 2 }) s = s + c; s
//// for-in with an assignment pattern
var c; var s = ''; for ([c] in { ab: 1, cd: 2 }) s = s + c; s
//// plain for with a pattern declaration
var s = 0; for (var [i, j] = [1, 2]; i < 4; i++) s = s + i + j; s
//// plain for with let patterns and closures
var fs = []; for (let [i] = [0]; i < 3; i++) fs.push(function () { return i; }); fs[0]() + fs[1]() * 10 + fs[2]() * 100
//// break out of a for-of with a pattern closes the iterator
var log = []; var it = {}; it[Symbol.iterator] = function () { return { next: function () { return { value: [1], done: false }; }, return: function () { log.push('r'); return {}; } }; };
for (var [a] of it) break; log.join()
//// object spread in a literal
function ser(o) { return Object.keys(o).map(function (k) { return k + '=' + o[k]; }).join(); } var a = { x: 1, y: 2 }; var o = { ...a, z: 3 }; ser(o)
//// object spread overrides in order
function ser(o) { return Object.keys(o).map(function (k) { return k + '=' + o[k]; }).join(); } var o = { x: 1, ...{ x: 2, y: 3 }, y: 4 }; ser(o)
//// object spread of null and undefined
function ser(o) { return Object.keys(o).map(function (k) { return k + '=' + o[k]; }).join(); } ser({ ...null, ...undefined, a: 1 })
//// object spread skips non-enumerable and copies getters' values
function ser(o) { return Object.keys(o).map(function (k) { return k + '=' + o[k]; }).join(); } var s = { get g() { return 5; } }; Object.defineProperty(s, 'h', { value: 1, enumerable: false }); ser({ ...s })
//// object spread copies symbols
var sym = Symbol('q'); var s = {}; s[sym] = 1; ({ ...s })[sym]
//// object spread does not copy the prototype
var o = { ...Object.create({ p: 1 }) }; 'p' in o
//// spread defines instead of setting
var log = []; var o = { ...{ a: 1 } }; Object.getOwnPropertyDescriptor(o, 'a').writable
//// destructuring swap in a loop
var a = 0, b = 1; for (var i = 0; i < 10; i++) [a, b] = [b, a + b]; a
//// destructuring of function results in a loop
function pair(i) { return [i, i * 2]; } var s = 0; for (var i = 0; i < 100; i++) { var [x, y] = pair(i); s = s + x + y; } s
//// shadowing in nested patterns
var a = 1; { let [a] = [2]; var inner = a; } inner + a
//// redeclaring a pattern name with var is allowed
var [a] = [1]; var [a] = [2]; a
//// let pattern redeclaration is an error
let [a] = [1]; let a = 2;
//// duplicate names in a let pattern are an error
let [a, a] = [1, 2];
//// duplicate names in a const object pattern are an error
const { a, b: a } = { a: 1, b: 2 };
//// duplicate names in a var pattern are fine
var [a, a] = [1, 2]; a
//// a var after a let pattern is an error
let [a] = [1]; var a = 2;
//// a catch pattern name may not be redeclared by var
try { throw [1]; } catch ([a]) { var a = 2; }
//// a catch pattern may not bind a name twice
try { throw [1, 2]; } catch ([a, a]) { }
//// a simple catch parameter may be redeclared by var
var r; try { throw 1; } catch (e) { var e = 2; r = e } r
//// a for-of let pattern name may not be redeclared by var in the body
for (let [a] of [[1]]) { var a = 2; }
//// parameter patterns may not repeat a name
function f(a, [b, b]) { } f(1, [2, 3])
//// a parenthesized literal is not a pattern
var a; [({ a })] = [{}];
//// a parenthesized target is
var a; [(a)] = [5]; a
//// a parenthesized member target is
var o = {}; [(o.x)] = [6]; o.x
//// object pattern on a function
function f() {} f.p = 4; var { p, name } = f; p + name
//// destructuring with symbols as computed keys
var s = Symbol('k'); var o = {}; o[s] = 8; var { [s]: v } = o; v
//// computed key evaluated once with a rest
function ser(o) { return Object.keys(o).map(function (k) { return k + '=' + o[k]; }).join(); } var n = 0; function k() { n = n + 1; return 'a'; } var { [k()]: v, ...r } = { a: 1, b: 2 }; n + ':' + ser(r)
//// getter order with defaults and rest
function ser(o) { return Object.keys(o).map(function (k) { return k + '=' + o[k]; }).join(); } var log = []; var o = { get a() { log.push('a'); }, get b() { log.push('b'); return 2; } };
var { a = 1, ...r } = o; log.join() + ser(r)
//// a default sees earlier bindings
var [a = 1, b = a + 1, c = b + 1] = []; a + b + c
//// a default that closes over an earlier binding
var [a, f = function () { return a; }] = [5]; f()
//// statements in a function after a shorthand default in an assignment pattern
var a, b; ({a = 1, b = () => { a++ }} = {}); b(); a
//// the same in an array pattern
var a, b; [{a = 1}, b = () => { a++ }] = [{}]; b(); a
//// the same in the head of a for-of
var a, b; for ({a = 1, b = function () { a++ }} of [{}]) b(); a
//// a for loop in a function after a shorthand default
var a, b; for ({a = 1, b = function () { for (0; a < 3;) a++ }} of [{}]) b(); a
//// a class with a method body after a shorthand default
var d, O; ({d = 1, x: O = class { m() { 1 } }} = {}); d + typeof O
//// a function in a parameter default after a shorthand default
var d, O; ({d = 1, x: O = (e = function () { 1 }) => typeof e} = {}); d + O()
//// a pattern of its own in the function
var a, b, c; ({a = 1, b = () => { ({c = 2} = {}); }} = {}); b(); a + c
//// a shorthand default outside a pattern, in a function in one
var a, b; ({a = 1, b = () => { ({c = 1}); }} = {});
//// a shorthand default in the head of a for loop
for ({a = 1};;) break;
//// a function after a shorthand default makes no pattern
({a = 1, b = function () { a++ }});
//// a shorthand default in a condition
if ({a = 1}) 1;
//// shorthand defaults for properties named get, set and async
var get, set, async, r = []; ({ get = 1, set = 2 } = {}); r.push(get, set); ({ get = 3, set = 4 } = { get: 7, get x() { return 1 }, set y(v) {} }); r.push(get, set); [{ get = 5 }] = [{}]; for ({ set = 6 } of [{}]) r.push(get, set); r.join()
//// a shorthand default for get in an object that is no pattern
({ get = 1 })
