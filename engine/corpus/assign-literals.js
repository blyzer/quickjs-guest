//// header note
// A key converted once by compound assignment, and names and early errors of object literals.
//// case 1
var n = 0; var k = { toString: function () { n++; return "a"; } }; var o = { a: 1 }; o[k] += 2; [n, o.a].join()
//// case 2
var n = 0; var k = { toString: function () { n++; return "a"; } }; var o = { a: 1 }; [o[k]++, ++o[k], n, o.a].join()
//// case 3
var n = 0; var k = { toString: function () { n++; return "a"; } }; var o = { a: 0 }; o[k] ||= 5; o[k] &&= 6; o[k] ??= 7; [n, o.a].join()
//// case 4
var n = 0; var k = { toString: function () { n++; return "a"; } }; try { null[k] += 1 } catch (e) { [e.name, n].join() }
//// case 5
var k = { valueOf: function () { return 9; }, toString: function () { return 1; } }; var a = [1, 2]; a[k] += 5; a.join()
//// case 6
var a = [1, 2, 3]; var i = 1; a[i] += 10; a["2"] *= 3; a.join()
//// case 7
var __proto__ = 2; var o = { __proto__, __proto__ }; [Object.getPrototypeOf(o) === Object.prototype, o.__proto__].join()
//// case 8
({ __proto__: 1, __proto__: 2 })
//// case 9
({ "__proto__": 1, __proto__: 2 })
//// case 10
var a, b; ({ __proto__: a, __proto__: b } = { __proto__: null }); [a, b].join()
//// case 11
var f = ({ __proto__: a, __proto__: b }) => 1; f({})
//// case 12
({ __proto__: null, ["__proto__"]: 1 }).__proto__
//// case 13
var async = 1; ({ async async })
//// case 14
({ async a: 1 })
//// case 15
var async = 1; ({ async }).async
//// case 16
({ async async() {} }).async.name
//// case 17
var s = Symbol("d"); var o = { get a() {}, set a(v) {}, get 1() {}, get [s]() {}, get [Symbol()]() {} }; var d = k => Object.getOwnPropertyDescriptor(o, k); var y = Object.getOwnPropertySymbols(o); [d("a").get.name, d("a").set.name, d(1).get.name, d(y[0]).get.name, d(y[1]).get.name].join("|")
//// case 18
var s = Symbol("d"); var o = { [s]: class {}, ["x"]: class {}, y: class {}, [Symbol()]: class {} }; [o[s].name, o.x.name, o.y.name].join("|")
//// case 19
var o = { ["x"]: class { static name() { return 1 } } }; typeof o.x.name
//// case 20
var o = { ["x"]: class Y {} }; o.x.name
//// case 21
class C { ["f"] = class {}; static ["g"] = class {} }; [new C().f.name, C.g.name].join()
//// names of classes with computed keys: static members that read the name or replace it
var k='key',s=Symbol('sy'),r=[];var o={[k]:class{static x=this.name},[k+1]:class{static [k]=1},[s]:class{static x=this.name;static m(){}},[k+2]:class{static name(){}},[k+3]:class{static ['na'+'me']=7},get [k+4](){},get a(){},set 'b c'(v){},[k+5]:(class{}),[k+6]:class N{static x=this.name}};for(var q of [k,k+1,s,k+2,k+3,k+5,k+6])r.push(typeof o[q].name=='function'?'fn':o[q].name,o[q].x,Object.keys(o[q]).join('/'));for(var q of [k+4,'a','b c']){var d=Object.getOwnPropertyDescriptor(o,q);r.push((d.get||d.set).name)}r.join()
