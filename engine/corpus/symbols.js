//// typeof and identity
var s = Symbol('a'); var t = Symbol('a'); [typeof s, s === s, s === t, s == t, typeof Symbol.iterator, Symbol.iterator === Symbol.iterator].join()
//// description and toString
var a = Symbol('desc'); var b = Symbol(); var c = Symbol(''); [a.description, b.description, c.description, a.toString(), b.toString(), c.toString(), Symbol.iterator.description].join('|')
//// description of undefined is undefined
Symbol().description === undefined && Symbol('').description === ''
//// no new
var r; try { new Symbol() } catch (e) { r = e.name } r
//// conversions throw
var r = []; var s = Symbol('x'); try { s + '' } catch (e) { r.push(e.name) } try { s * 1 } catch (e) { r.push(e.name) } try { s + 1 } catch (e) { r.push(e.name) } try { +s } catch (e) { r.push(e.name) } r.join()
//// explicit conversions
var s = Symbol('x'); [s.toString(), Object(s) == s, typeof Object(s), Object(s).valueOf() === s].join()
//// symbol keys
var k = Symbol('k'); var o = {}; o[k] = 1; [o[k], k in o, Object.keys(o).length, Object.getOwnPropertyNames(o).length, Object.getOwnPropertySymbols(o).length, Object.getOwnPropertySymbols(o)[0] === k].join()
//// for-in skips symbols
var o = {a: 1}; o[Symbol('s')] = 2; var r = ''; for (var k in o) r = r + k; r
//// defineProperty with symbol key
var k = Symbol(); var o = {}; Object.defineProperty(o, k, {value: 5, enumerable: false}); [o[k], Object.getOwnPropertySymbols(o).length, Object.getOwnPropertyDescriptor(o, k).value, delete o[k], o[k]].join()
//// assign copies symbols
var k = Symbol(); var s = {}; s[k] = 7; s.x = 1; var t = Object.assign({}, s); [t[k], t.x].join()
//// descriptors include symbols
var k = Symbol(); var s = {}; s[k] = 7; var d = Object.getOwnPropertyDescriptors(s); [d[k].value, Object.getOwnPropertySymbols(d).length].join()
//// registry
var a = Symbol.for('app'); var b = Symbol.for('app'); [a === b, Symbol.keyFor(a), Symbol.keyFor(Symbol('app')), Symbol.keyFor(Symbol.iterator), Symbol.for('x') === Symbol('x')].join()
//// keyFor non symbol
var r; try { Symbol.keyFor('x') } catch (e) { r = e.name } r
//// well known statics
var d = Object.getOwnPropertyDescriptor(Symbol, 'iterator'); [d.writable, d.enumerable, d.configurable, Symbol.toStringTag.toString(), Symbol.asyncIterator.description].join()
//// toStringTag
var o = {}; o[Symbol.toStringTag] = 'Custom'; [Object.prototype.toString.call(o), Object.prototype.toString.call(Symbol()), Object.prototype.toString.call([]), Object.prototype.toString.call(null)].join()
//// toPrimitive
var o = {}; o[Symbol.toPrimitive] = function (hint) { return hint }; [o + '', o * 1 + '', +(function () { var q = {}; q[Symbol.toPrimitive] = function () { return 42 }; return q })()].join()
//// toPrimitive returning object throws
var o = {}; o[Symbol.toPrimitive] = function () { return {} }; var r; try { o + '' } catch (e) { r = e.name } r
//// toPrimitive non callable throws
var o = {}; o[Symbol.toPrimitive] = 1; var r; try { o + '' } catch (e) { r = e.name } r
//// hasInstance
var o = {}; o[Symbol.hasInstance] = function (v) { return v === 1 }; [1 instanceof o, 2 instanceof o].join()
//// hasInstance on functions
function F() {} var f = new F(); [f instanceof F, Function.prototype[Symbol.hasInstance].call(F, f), F[Symbol.hasInstance]({})].join()
//// bound function instanceof
function F() {} var B = F.bind(null); [new F() instanceof B, Object.getOwnPropertyDescriptor(Function.prototype, Symbol.hasInstance).writable].join()
//// species
var a = [1, 2, 3]; a.constructor = {}; a.constructor[Symbol.species] = function (n) { var r = []; r.tag = 'sp'; return r }; a.map(function (x) { return x * 2 }).tag
//// species default
var a = [1, 2]; [Array[Symbol.species] === Array, a.map(function (x) { return x }) instanceof Array, a.filter(function (x) { return true }).length].join()
//// species null falls back
var a = [1, 2]; a.constructor = {}; a.constructor[Symbol.species] = null; Array.isArray(a.slice())
//// species non constructor throws
var a = [1, 2]; a.constructor = {}; a.constructor[Symbol.species] = 1; var r; try { a.slice() } catch (e) { r = e.name } r
//// isConcatSpreadable
var o = {length: 2, 0: 'a', 1: 'b'}; o[Symbol.isConcatSpreadable] = true; var a = [1]; a[Symbol.isConcatSpreadable] = false; [[0].concat(o).join(), [0].concat(a).length].join('|')
//// symbol as map key in object literals via bracket
var k = Symbol('m'); var o = {}; o[k] = function () { return this === o }; o[k]()
//// symbol equality semantics
var s = Symbol('q'); [s == Object(s), Object(s) == Object(s), s !== Symbol('q'), !s, s ? 1 : 2].join()
//// symbol wrapper
var s = Symbol('w'); var w = Object(s); [typeof w, w instanceof Symbol, w.description, w.toString(), Object.prototype.toString.call(w)].join()
//// property names of Symbol.prototype
Object.getOwnPropertyNames(Symbol.prototype).sort().join()
//// symbol key survives gc
var k = Symbol('gc'); var o = {}; o[k] = 1; var junk = []; var i = 0; while (i < 3000) { junk.push({a: i, b: [i]}); if (i % 7 == 0) junk = []; i = i + 1; } [o[k], Object.getOwnPropertySymbols(o)[0] === k, k.description].join()
//// many symbols
var o = {}; var ks = []; var i = 0; while (i < 300) { var k = Symbol('s' + i); ks.push(k); o[k] = i; i = i + 1; } var sum = 0; i = 0; while (i < 300) { sum = sum + o[ks[i]]; i = i + 1; } [sum, Object.getOwnPropertySymbols(o).length].join()
//// symbol call errors
var r = []; try { Symbol.prototype.toString.call(1) } catch (e) { r.push(e.name) } try { Symbol.prototype.valueOf.call({}) } catch (e) { r.push(e.name) } r.join()
//// json omits symbols
var o = {a: 1}; o[Symbol('j')] = 2; JSON_ = Object.keys(o).join(); JSON_
//// freeze with symbol keys
var k = Symbol(); var o = {}; o[k] = 1; Object.freeze(o); o[k] = 2; [o[k], Object.isFrozen(o), Object.getOwnPropertyDescriptor(o, k).writable].join()
