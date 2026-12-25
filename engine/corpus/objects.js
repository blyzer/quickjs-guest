//// header note
// Three behaviours are deliberately not compared here, because the engine follows the
// specification where QuickJS does not or prints differently (see tests/builtins.rs):
//   Object.defineProperties validates every descriptor before defining any (QuickJS defines
//   as it goes), and the text of a native or bound function's toString. Object.assign also
//   skips a key that an earlier getter deleted, as the specification says, where QuickJS
//   still copies it (as undefined); Object.entries and values agree, so they are compared.
1
//// descriptor of data prop
var d = Object.getOwnPropertyDescriptor({a: 1}, 'a'); [d.value, d.writable, d.enumerable, d.configurable]
//// descriptor of accessor
var d = Object.getOwnPropertyDescriptor({get x() { return 1; }}, 'x'); [typeof d.get, typeof d.set, d.enumerable, d.configurable]
//// descriptor of missing
Object.getOwnPropertyDescriptor({}, 'a')
//// descriptor of inherited
Object.getOwnPropertyDescriptor({}, 'toString')
//// descriptor of function length
var d = Object.getOwnPropertyDescriptor(function f(a, b) {}, 'length'); [d.value, d.writable, d.enumerable, d.configurable]
//// descriptor of function name
var d = Object.getOwnPropertyDescriptor(function foo() {}, 'name'); [d.value, d.writable, d.enumerable, d.configurable]
//// descriptor of function prototype
var d = Object.getOwnPropertyDescriptor(function f() {}, 'prototype'); [typeof d.value, d.writable, d.enumerable, d.configurable]
//// descriptor of string index
var d = Object.getOwnPropertyDescriptor('abc', '1'); [d.value, d.writable, d.enumerable, d.configurable]
//// descriptor of string length
var d = Object.getOwnPropertyDescriptor('abc', 'length'); [d.value, d.writable, d.enumerable, d.configurable]
//// define defaults
var o = {}; Object.defineProperty(o, 'x', {value: 1}); var d = Object.getOwnPropertyDescriptor(o, 'x'); [d.value, d.writable, d.enumerable, d.configurable]
//// define then assign
var o = {}; Object.defineProperty(o, 'x', {value: 1}); o.x = 2; o.x
//// define then delete
var o = {}; Object.defineProperty(o, 'x', {value: 1}); [delete o.x, o.x]
//// define then keys
var o = {}; Object.defineProperty(o, 'x', {value: 1}); Object.keys(o).length
//// define enumerable keys
var o = {}; Object.defineProperty(o, 'x', {value: 1, enumerable: true}); Object.keys(o)
//// redefine nonconfig value
var o = {}; Object.defineProperty(o, 'x', {value: 1}); try { Object.defineProperty(o, 'x', {value: 2}); 'no' } catch (e) { e.name }
//// redefine nonconfig same
var o = {}; Object.defineProperty(o, 'x', {value: 1}); Object.defineProperty(o, 'x', {value: 1}); o.x
//// redefine nonconfig to configurable
var o = {}; Object.defineProperty(o, 'x', {value: 1}); try { Object.defineProperty(o, 'x', {configurable: true}); 'no' } catch (e) { e.name }
//// redefine nonconfig enumerable
var o = {}; Object.defineProperty(o, 'x', {value: 1}); try { Object.defineProperty(o, 'x', {enumerable: true}); 'no' } catch (e) { e.name }
//// redefine to accessor nonconfig
var o = {}; Object.defineProperty(o, 'x', {value: 1}); try { Object.defineProperty(o, 'x', {get: function () {}}); 'no' } catch (e) { e.name }
//// redefine writable nonconfig
var o = {}; Object.defineProperty(o, 'x', {value: 1, writable: true}); Object.defineProperty(o, 'x', {value: 2}); o.x
//// redefine writable to false
var o = {}; Object.defineProperty(o, 'x', {value: 1, writable: true}); Object.defineProperty(o, 'x', {writable: false}); o.x = 5; o.x
//// redefine nonwritable to true
var o = {}; Object.defineProperty(o, 'x', {value: 1}); try { Object.defineProperty(o, 'x', {writable: true}); 'no' } catch (e) { e.name }
//// redefine configurable value
var o = {}; Object.defineProperty(o, 'x', {value: 1, configurable: true}); Object.defineProperty(o, 'x', {value: 2}); o.x
//// redefine keeps flags
var o = {}; Object.defineProperty(o, 'x', {value: 1, configurable: true, enumerable: true}); Object.defineProperty(o, 'x', {value: 2}); var d = Object.getOwnPropertyDescriptor(o, 'x'); [d.value, d.writable, d.enumerable, d.configurable]
//// accessor get
var o = {}; Object.defineProperty(o, 'x', {get: function () { return 7; }}); o.x
//// accessor set
var o = {v: 0}; Object.defineProperty(o, 'x', {set: function (n) { this.v = n; }}); o.x = 5; o.v
//// accessor get only assign
var o = {}; Object.defineProperty(o, 'x', {get: function () { return 7; }}); o.x = 1; o.x
//// accessor to data
var o = {}; Object.defineProperty(o, 'x', {get: function () { return 1; }, configurable: true}); Object.defineProperty(o, 'x', {value: 9}); var d = Object.getOwnPropertyDescriptor(o, 'x'); [d.value, d.writable, typeof d.get]
//// data to accessor
var o = {x: 1}; Object.defineProperty(o, 'x', {get: function () { return 2; }}); var d = Object.getOwnPropertyDescriptor(o, 'x'); [o.x, typeof d.get, d.enumerable, d.configurable]
//// accessor keep setter
var o = {}; var s = function () {}; Object.defineProperty(o, 'x', {set: s, configurable: true}); Object.defineProperty(o, 'x', {get: function () { return 1; }}); Object.getOwnPropertyDescriptor(o, 'x').set === s
//// bad getter
try { Object.defineProperty({}, 'x', {get: 1}); 'no' } catch (e) { e.name }
//// bad setter
try { Object.defineProperty({}, 'x', {set: 'a'}); 'no' } catch (e) { e.name }
//// mixed descriptor
try { Object.defineProperty({}, 'x', {get: function () {}, value: 1}); 'no' } catch (e) { e.name }
//// mixed descriptor writable
try { Object.defineProperty({}, 'x', {set: function () {}, writable: true}); 'no' } catch (e) { e.name }
//// define on primitive
try { Object.defineProperty(1, 'x', {}); 'no' } catch (e) { e.name }
//// descriptor not object
try { Object.defineProperty({}, 'x', 1); 'no' } catch (e) { e.name }
//// define returns object
var o = {}; Object.defineProperty(o, 'x', {}) === o
//// define nonextensible
var o = Object.preventExtensions({}); try { Object.defineProperty(o, 'x', {value: 1}); 'no' } catch (e) { e.name }
//// define on function
var f = function () {}; Object.defineProperty(f, 'name', {value: 'zed'}); f.name
//// define function length
var f = function (a, b) {}; Object.defineProperty(f, 'length', {value: 7}); f.length
//// define string index
try { Object.defineProperty(new Object('abc'), '0', {value: 'z'}); 'no' } catch (e) { e.name }
//// define inherited desc fields
var proto = {value: 5}; var d = Object.create(proto); var o = {}; Object.defineProperty(o, 'x', d); o.x
//// define getter order
var log = ''; var d = {}; Object.defineProperty(d, 'enumerable', {get: function () { log += 'e'; return true; }}); Object.defineProperty(d, 'configurable', {get: function () { log += 'c'; return true; }}); Object.defineProperty(d, 'value', {get: function () { log += 'v'; return 1; }}); Object.defineProperty(d, 'writable', {get: function () { log += 'w'; return true; }}); Object.defineProperty({}, 'p', d); log
//// define properties
var o = {}; Object.defineProperties(o, {a: {value: 1, enumerable: true}, b: {value: 2}}); [o.a, o.b, Object.keys(o).length]
//// keys order
Object.keys({b: 1, a: 2, 1: 3, 0: 4})
//// keys of string
Object.keys('ab')
//// keys of null
try { Object.keys(null); 'no' } catch (e) { e.name }
//// keys of number
Object.keys(1).length
//// values
Object.values({a: 1, b: 2})
//// entries
Object.entries({a: 1, b: 2})
//// own names plain
Object.getOwnPropertyNames({a: 1, 0: 2})
//// own names array
Object.getOwnPropertyNames([1, 2])
//// own names function
Object.getOwnPropertyNames(function f(a) {})
//// own names hidden
var o = {a: 1}; Object.defineProperty(o, 'h', {value: 2}); Object.getOwnPropertyNames(o)
//// own names string
Object.getOwnPropertyNames('ab')
//// own symbols none
Object.getOwnPropertySymbols({a: 1}).length
//// create proto
var p = {z: 3}; Object.create(p).z
//// create null
Object.getPrototypeOf(Object.create(null))
//// create with props
Object.create(null, {x: {value: 5, enumerable: true}}).x
//// create bad proto
try { Object.create(1); 'no' } catch (e) { e.name }
//// set proto
var a = {}, b = {k: 1}; Object.setPrototypeOf(a, b); a.k
//// set proto cycle
var a = {}, b = Object.create(a); try { Object.setPrototypeOf(a, b); 'no' } catch (e) { e.name }
//// set proto nonextensible
try { Object.setPrototypeOf(Object.preventExtensions({}), {}); 'no' } catch (e) { e.name }
//// set proto same nonextensible
var o = Object.preventExtensions({}); Object.setPrototypeOf(o, Object.prototype) === o
//// set proto on primitive
Object.setPrototypeOf(1, null)
//// set proto bad
try { Object.setPrototypeOf({}, 1); 'no' } catch (e) { e.name }
//// proto accessor get
({}).__proto__ === Object.prototype
//// proto accessor set
var o = {}; o.__proto__ = {q: 2}; o.q
//// proto accessor set primitive
var o = {}; o.__proto__ = 5; Object.getPrototypeOf(o) === Object.prototype
//// proto accessor null
var o = {}; o.__proto__ = null; Object.getPrototypeOf(o)
//// freeze basic
var o = Object.freeze({a: 1}); o.a = 2; o.b = 3; delete o.a; o.a + ':' + ('b' in o)
//// freeze strict
'use strict'; var o = Object.freeze({a: 1}); try { o.a = 2; 'no' } catch (e) { e.name }
//// freeze is
Object.isFrozen(Object.freeze({a: 1}))
//// frozen plain
Object.isFrozen({a: 1})
//// frozen nonextensible empty
Object.isFrozen(Object.preventExtensions({}))
//// frozen primitive
Object.isFrozen(1)
//// seal basic
var o = Object.seal({a: 1}); o.a = 2; delete o.a; o.a
//// sealed is
Object.isSealed(Object.seal({a: 1}))
//// sealed frozen
Object.isSealed(Object.freeze({a: 1}))
//// frozen sealed
Object.isFrozen(Object.seal({a: 1}))
//// frozen accessor
var o = Object.freeze({get x() { return 4; }}); [o.x, Object.isFrozen(o)]
//// extensible
[Object.isExtensible({}), Object.isExtensible(Object.preventExtensions({})), Object.isExtensible(1)]
//// prevent extensions add
var o = Object.preventExtensions({a: 1}); o.b = 2; 'b' in o
//// assign basic
var t = {a: 1}; Object.assign(t, {b: 2}, null, {a: 3}); t.a + ':' + t.b
//// assign string
Object.assign({}, 'ab')[1]
//// assign null target
try { Object.assign(null, {}); 'no' } catch (e) { e.name }
//// assign getter
var n = 0; Object.assign({}, {get x() { n++; return 5; }}).x + n
//// assign nonenumerable
var s = {}; Object.defineProperty(s, 'h', {value: 1}); 'h' in Object.assign({}, s)
//// assign readonly
var t = Object.freeze({a: 1}); try { Object.assign(t, {a: 2}); 'no' } catch (e) { e.name }
//// is nan
Object.is(NaN, NaN)
//// is zeros
[Object.is(0, -0), Object.is(-0, -0), Object.is(0, 0)]
//// is strings
[Object.is('a', 'a'), Object.is('a', 'b'), Object.is({}, {})]
//// has own
[Object.hasOwn({a: 1}, 'a'), Object.hasOwn({}, 'toString')]
//// has own null
try { Object.hasOwn(null, 'a'); 'no' } catch (e) { e.name }
//// property is enumerable
var o = {a: 1}; Object.defineProperty(o, 'h', {value: 1}); [o.propertyIsEnumerable('a'), o.propertyIsEnumerable('h'), o.propertyIsEnumerable('z')]
//// from entries
Object.fromEntries([['a', 1], ['b', 2]]).b
//// to locale string
({}).toLocaleString()
//// descriptors map
var g = Object.getOwnPropertyDescriptors({a: 1, get b() { return 2; }}); [g.a.value, typeof g.b.get]
//// bind this and args
function f(a, b) { return this.k + a + b; } f.bind({k: 1}, 10)(100)
//// bind length
function f(a, b, c) {} [f.bind(null, 1).length, f.bind(null, 1, 2, 3, 4).length, f.bind().length]
//// bind name
function foo() {} [foo.bind().name, foo.bind().bind().name]
//// bind new
function C(x) { this.x = x; } var B = C.bind(null, 7); new B().x
//// bind instanceof
function C() {} var B = C.bind(null); [new B() instanceof C, new C() instanceof B]
//// bind this primitive strict
function f() { 'use strict'; return this; } f.bind(5)()
//// bind this primitive sloppy
function f() { return typeof this; } f.bind(5)()
//// bind not callable
try { Function.prototype.bind.call({}); 'no' } catch (e) { e.name }
//// bind proto
var f = function () {}; Object.getPrototypeOf(f.bind()) === Function.prototype
//// bind call apply
function f() { return this.v; } var g = f.bind({v: 3}); g.call({v: 9}) + g.apply({v: 8})
//// bind twice
function f(a) { return a; } f.bind(null, 'x').bind(null, 'y')()
//// bind prototype
function C() {} typeof C.bind().prototype
//// bind own names
function C(a) {} Object.getOwnPropertyNames(C.bind())
//// function to string
function f(a, b) { return a + b; } f.toString()
//// function expression to string
var f = function () { return 1; }; f.toString()
//// to string non function
try { Function.prototype.toString.call({}); 'no' } catch (e) { e.name }
//// function prototype props
[Function.prototype.length, Function.prototype.name, typeof Function.prototype]
//// function prototype call
Function.prototype()
//// function prototype descriptor
var d = Object.getOwnPropertyDescriptor(Function.prototype, 'length'); [d.value, d.writable, d.enumerable, d.configurable]
//// immutable prototype via setPrototypeOf
try { Object.setPrototypeOf(Object.prototype, Object.create(null)); 'no' } catch (e) { e.name }
//// immutable prototype via __proto__
try { Object.prototype.__proto__ = Object.create(null); 'no' } catch (e) { e.name }
//// immutable prototype same value
Object.setPrototypeOf(Object.prototype, null) === Object.prototype
//// bound chain order
function g(a, b, c) { return this.k + a + b + c; } g.bind({k: 'k'}, 'a').bind({k: 'x'}, 'b').bind(null, 'c')()
//// entries after a getter deletes runtime-named keys
var from = {}; var names = ['dyn' + 1, 'dyn' + 2, 'dyn' + 3];
Object.defineProperty(from, 'a', {enumerable: true, get: function () {
  var i = 0; while (i < 3) { delete from[names[i]]; i = i + 1; }
  var junk = []; var j = 0; while (j < 20000) { junk[j] = {x: j}; j = j + 1; }
  var m = 0; while (m < 3) { from['fresh' + m] = m; m = m + 1; }
  return 1; }});
var k = 0; while (k < 3) { from[names[k]] = k; k = k + 1; }
var out = ''; var es = Object.entries(from); var q = 0;
while (q < es.length) { out = out + es[q][0] + ';'; q = q + 1; } out
//// delete of what a primitive string owns
var s = 'abc', r = [delete s[0], delete s[3], delete s.length, delete s.x, delete (5).x, delete s['1']]; for (var f of [() => { 'use strict'; return delete s[1] }, () => { 'use strict'; return delete s.length }, () => { 'use strict'; return delete s[9] }, function () { 'use strict'; delete ('ab' + s)[4] }]) try { r.push(f()) } catch (e) { r.push(e.name) } r.join()
