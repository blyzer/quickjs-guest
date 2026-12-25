//// ctor
[Number(), Number(''), Number(' 12 '), Number('0x1f'), Number('1e3'), Number('abc'), Number(null), Number(undefined), Number(true), Number([5]), Number([1, 2]), typeof new Number(1), new Number(3) + 1].join()
//// ctor symbol
var r; try { Number(Symbol()) } catch (e) { r = e.name } r
//// wrapper and prototype
var n = new Number(7); [n.valueOf(), n + 1, n == 7, n === 7, typeof n.valueOf(), Number.prototype.valueOf(), Object.prototype.toString.call(n), Object.prototype.toString.call(Number.prototype)].join()
//// statics
[Number.MAX_SAFE_INTEGER, Number.MIN_SAFE_INTEGER, Number.EPSILON, Number.MAX_VALUE, Number.MIN_VALUE, Number.NaN, Number.NEGATIVE_INFINITY, Number.POSITIVE_INFINITY].join()
//// static descriptors
var d = Object.getOwnPropertyDescriptor(Number, 'EPSILON'); [d.writable, d.enumerable, d.configurable].join()
//// is predicates
[Number.isFinite(1), Number.isFinite('1'), Number.isFinite(Infinity), Number.isInteger(5), Number.isInteger(5.5), Number.isInteger('5'), Number.isInteger(Infinity), Number.isNaN(NaN), Number.isNaN('NaN'), Number.isSafeInteger(9007199254740991), Number.isSafeInteger(9007199254740992), Number.isSafeInteger(-5)].join()
//// global predicates
[isNaN('abc'), isNaN('12'), isNaN(undefined), isNaN(null), isFinite('12'), isFinite(Infinity), isFinite('x'), isFinite(null)].join()
//// parseFloat
[parseFloat('3.14abc'), parseFloat('  -.5e1x'), parseFloat('1e'), parseFloat('Infinityx'), parseFloat('-Infinity'), parseFloat('abc'), parseFloat('.'), parseFloat('0x10'), parseFloat('1.2.3'), parseFloat('+1'), parseFloat(''), parseFloat('1e1000'), parseFloat('-0'), 1 / parseFloat('-0'), parseFloat('  5')].join()
//// parseInt
[parseInt('42px'), parseInt('  -17'), parseInt('0x1f'), parseInt('0x1f', 16), parseInt('0x1f', 10), parseInt('101', 2), parseInt('z', 36), parseInt('9', 8), parseInt('1', 1), parseInt('1', 37), parseInt(''), parseInt('12', 0), parseInt('12', undefined), parseInt('12', NaN), parseInt('  +5'), parseInt('-0'), 1 / parseInt('-0'), parseInt(0.0000005), parseInt(1e21), parseInt('123456789012345678901234567890')].join()
//// parseInt radix conversion
[parseInt('11', '2'), parseInt('11', 2.9), parseInt('11', 4294967298), parseInt('11', -4294967294), parseInt('11', {valueOf: function () { return 3 }})].join()
//// same function objects
[Number.parseFloat === parseFloat, Number.parseInt === parseInt, parseInt.length, parseFloat.length, isNaN.length].join()
//// toString radix
[(255).toString(16), (255).toString(2), (-255).toString(36), (0.5).toString(2), (35).toString(36), (1e21).toString(16), (123.456).toString(8), (0).toString(2), (-0).toString(2), NaN.toString(2), Infinity.toString(16), (0.1).toString(3)].join('|')
//// toString radix errors
var r = []; [1, 37, 0, Infinity].forEach(function (n) { try { (5).toString(n) } catch (e) { r.push(e.name) } }); r.join()
//// toString radix default
[(10).toString(), (10).toString(undefined), (1.5).toString(10), (1e21).toString(), (1e-7).toString(), (-0).toString()].join()
//// toFixed
[(1.005).toFixed(2), (0.5).toFixed(0), (1.5).toFixed(0), (2.5).toFixed(0), (-1.5).toFixed(0), (123.456).toFixed(1), (0.000001).toFixed(7), (0).toFixed(2), (-0).toFixed(2), (-0.0000001).toFixed(2), (1e21).toFixed(2), (123456789012345680000).toFixed(2), (0.1).toFixed(20), NaN.toFixed(2), (10.235).toFixed(2), (1.45).toFixed(1), (8.345).toFixed(2), (12345.6789).toFixed(), (0.3).toFixed(100).length].join('|')
//// toFixed errors
var r = []; [-1, 101, Infinity, NaN].forEach(function (n) { try { r.push((1).toFixed(n)) } catch (e) { r.push(e.name) } }); r.join()
//// toExponential
[(123.456).toExponential(2), (0).toExponential(2), (0).toExponential(), (123.456).toExponential(), (9.99).toExponential(1), (-1e-7).toExponential(0), (1e21).toExponential(3), (5e-324).toExponential(), (1.7976931348623157e308).toExponential(5), NaN.toExponential(2), Infinity.toExponential(200), (255).toExponential(0), (25).toExponential(0), (1).toExponential(100).length].join('|')
//// toExponential errors
var r = []; [-1, 101].forEach(function (n) { try { (1).toExponential(n) } catch (e) { r.push(e.name) } }); try { NaN.toExponential(1000) ; r.push('nan ok') } catch (e) { r.push(e.name) } r.join()
//// toPrecision
[(123.456).toPrecision(4), (0.000123).toPrecision(2), (1e-7).toPrecision(3), (123456).toPrecision(2), (0).toPrecision(3), (99.99).toPrecision(3), (1e21).toPrecision(3), (25).toPrecision(1), (123.456).toPrecision(), (123.456).toPrecision(undefined), (-5.5).toPrecision(1), (0.00001).toPrecision(1), (1000000).toPrecision(7), (1000000).toPrecision(6), NaN.toPrecision(5), (1).toPrecision(100).length].join('|')
//// toPrecision errors
var r = []; [0, 101, -1].forEach(function (n) { try { (1).toPrecision(n) } catch (e) { r.push(e.name) } }); r.join()
//// this checks
var r = []; ['toFixed', 'toString', 'valueOf', 'toExponential', 'toPrecision', 'toLocaleString'].forEach(function (m) { try { Number.prototype[m].call('1') } catch (e) { r.push(e.name) } try { Number.prototype[m].call({}) } catch (e) { r.push(e.name) } }); r.join()
//// toLocaleString
[(1234.5).toLocaleString(), (5).toLocaleString(), (-0).toLocaleString()].join('|')
//// Boolean
[Boolean(), Boolean(0), Boolean(''), Boolean('0'), Boolean([]), Boolean({}), Boolean(null), Boolean(NaN), Boolean(Symbol()), typeof new Boolean(false), new Boolean(false) ? 'truthy' : 'falsy', new Boolean(true).valueOf(), new Boolean(0).toString()].join()
//// Boolean prototype
var d = Object.getOwnPropertyDescriptor(Boolean.prototype, 'toString'); [Boolean.prototype.valueOf(), Boolean.prototype.toString(), true.toString(), false.valueOf(), d.enumerable, Object.prototype.toString.call(Boolean.prototype), Object.prototype.toString.call(new Boolean(1))].join()
//// Boolean this checks
var r = []; try { Boolean.prototype.toString.call(1) } catch (e) { r.push(e.name) } try { Boolean.prototype.valueOf.call({}) } catch (e) { r.push(e.name) } r.push(Boolean.prototype.toString.call(new Boolean(true))); r.join()
//// primitive wrappers on primitives
[(5).toFixed(1), 'x'.length, true.toString(), (1.5).toString(), typeof (5).valueOf(), (5).constructor === Number, true.constructor === Boolean, (5).hasOwnProperty('x')].join()
//// number key conversions
var o = {}; o[1.5] = 'a'; o[1e21] = 'b'; o[-0] = 'c'; o[0.1 + 0.2] = 'd'; Object.keys(o).join('|')
//// arithmetic string conversions
[1e21 + '', 1e-7 + '', 123456789012345680000 + '', 0.000001 + '', -1e-7 + '', 100 + '', 1.7976931348623157e308 + '', 5e-324 + ''].join('|')
//// property descriptors
var d = Object.getOwnPropertyDescriptor(Number.prototype, 'toFixed'); [d.writable, d.enumerable, d.configurable, Number.prototype.toFixed.length, Number.prototype.toString.length, Number.length, Number.name, Boolean.length].join()
//// sort with numbers
[10, 9, 1, 100, 5].sort().join() + '|' + [10, 9, 1, 100, 5].sort(function (a, b) { return a - b }).join()
//// texts of numbers halfway between two shortest ones
[2**-25,3*2**-25,5*2**-24,0.5,1.5,2.5,1048576.5,4503599627370497.5,4503599627370496.5,2251799813685248.25,1125899906842624.125,7*2**-25,-(2**-25),281474976710656.03125,2**-25*(2**52+1)].map(String).join()
