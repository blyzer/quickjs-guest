//// constants
[Math.PI, Math.E, Math.LN2, Math.LN10, Math.LOG2E, Math.LOG10E, Math.SQRT2, Math.SQRT1_2].join()
//// constant descriptors
var d = Object.getOwnPropertyDescriptor(Math, 'PI'); [d.writable, d.enumerable, d.configurable, Object.prototype.toString.call(Math), typeof Math, Math.name === undefined].join()
//// abs sign
[Math.abs(-5), Math.abs(-0), 1 / Math.abs(-0), Math.abs('-3'), Math.abs(null), Math.abs(), Math.abs(-Infinity), Math.sign(-3), Math.sign(0), 1 / Math.sign(-0), Math.sign(NaN), Math.sign(4), Math.sign('x')].join()
//// rounding
[Math.floor(1.5), Math.floor(-1.5), Math.ceil(1.2), Math.ceil(-1.2), 1 / Math.ceil(-0.5), Math.trunc(-1.9), Math.trunc(1.9), 1 / Math.trunc(-0.1), Math.round(0.5), Math.round(-0.5), 1 / Math.round(-0.4), Math.round(1.5), Math.round(2.5), Math.round(-1.5), Math.round(0.49999999999999994), Math.round(4503599627370495.5), Math.round(-4503599627370495.5), Math.round(Infinity), Math.round(NaN), Math.round(1e300)].join()
//// min max
[Math.max(), Math.min(), Math.max(1, 3, 2), Math.min(1, 3, 2), Math.max(1, NaN), Math.min(NaN, 1), 1 / Math.max(-0, 0), 1 / Math.max(0, -0), 1 / Math.min(0, -0), 1 / Math.min(-0, 0), Math.max('5', 3), Math.max(1, undefined), Math.max([2], [3]), Math.max(-Infinity, -Infinity)].join()
//// min max coerces all
var log = []; var a = {valueOf: function () { log.push('a'); return NaN }}; var b = {valueOf: function () { log.push('b'); return 1 }}; Math.max(a, b); log.join()
//// sqrt cbrt hypot
[Math.sqrt(16), Math.sqrt(2), Math.sqrt(-1), Math.sqrt(-0), Math.cbrt(27), Math.cbrt(-8), Math.cbrt(2), Math.hypot(3, 4), Math.hypot(), Math.hypot(5), Math.hypot(-3), Math.hypot(1, 2, 2), Math.hypot(NaN, Infinity), Math.hypot(NaN, 1), Math.hypot(1e200, 1e200), Math.hypot(0, -0)].join()
//// pow
[Math.pow(2, 10), Math.pow(2, 0.5), Math.pow(2, -1), Math.pow(0, 0), Math.pow(NaN, 0), Math.pow(1, Infinity), Math.pow(-1, Infinity), Math.pow(2, NaN), Math.pow(-8, 1 / 3), Math.pow(0, -1), Math.pow(-0, -1), Math.pow(-0, -2), Math.pow(10, 308), Math.pow(10, 309), Math.pow(2, -1074), Math.pow(2, -1075), 2 ** 10, 2 ** -2, (-2) ** 3, 0 ** 0, NaN ** 0, 1 ** Infinity].join()
//// pow exact
[3 ** 20, 7 ** 15, 10 ** 15, 10 ** 22, 10 ** 23, 5 ** -3, 1.1 ** 2, 0.1 ** 3, 2 ** 0.5 * 2 ** 0.5].join()
//// exp log
[Math.exp(0), Math.exp(1).toPrecision(15), Math.exp(-Infinity), Math.exp(Infinity), Math.exp(710), Math.expm1(0), 1 / Math.expm1(-0), Math.expm1(1e-10).toPrecision(10), Math.log(1), Math.log(0), Math.log(-1), Math.log(Math.E).toPrecision(10), Math.log10(1000).toPrecision(10), Math.log10(0.001).toPrecision(10), Math.log2(8), Math.log2(1024), Math.log2(0.5), Math.log1p(0), Math.log1p(-1), Math.log1p(1e-10).toPrecision(10), Math.log2(3).toPrecision(12)].join()
//// trig exact points
[Math.sin(0), 1 / Math.sin(-0), Math.cos(0), Math.tan(0), Math.sin(Infinity), Math.cos(NaN), Math.atan(0), Math.atan(Infinity).toPrecision(12), Math.asin(1).toPrecision(12), Math.asin(2), Math.acos(1), Math.acos(-1).toPrecision(12), Math.acos(2), Math.atan2(0, -0).toPrecision(12), Math.atan2(-0, -0).toPrecision(12), Math.atan2(0, 0), Math.atan2(1, 1).toPrecision(12), Math.atan2(1, 0).toPrecision(12)].join()
//// trig values to 10 digits
[Math.sin(1), Math.cos(1), Math.tan(1), Math.sin(100), Math.cos(100), Math.sin(1e10), Math.atan(1), Math.asin(0.5), Math.acos(0.5), Math.atan2(3, 4)].map(function (x) { return x.toPrecision(10) }).join()
//// hyperbolic
[Math.sinh(0), 1 / Math.sinh(-0), Math.cosh(0), Math.tanh(0), Math.tanh(Infinity), Math.tanh(-Infinity), Math.sinh(1).toPrecision(10), Math.cosh(1).toPrecision(10), Math.tanh(0.5).toPrecision(10), Math.asinh(0), Math.asinh(1).toPrecision(10), Math.acosh(1), Math.acosh(0.5), Math.acosh(2).toPrecision(10), Math.atanh(0), Math.atanh(1), Math.atanh(-1), Math.atanh(2), Math.atanh(0.5).toPrecision(10), Math.asinh(1e308).toPrecision(10), Math.acosh(1e308).toPrecision(10), Math.atanh(-0.9999999999999999).toPrecision(10)].join()
//// clz32 imul fround
[Math.clz32(0), Math.clz32(1), Math.clz32(-1), Math.clz32(0.5), Math.clz32(4294967296), Math.clz32(NaN), Math.imul(2, 4), Math.imul(-1, 8), Math.imul(0xffffffff, 5), Math.imul(2147483647, 2147483647), Math.imul(65536, 65536), Math.imul(3), Math.fround(5.5), Math.fround(5.05), Math.fround(1e40), Math.fround(NaN), 1 / Math.fround(-0), Math.fround(16777217)].join()
//// random properties
var ok = true; var seen = {}; var i = 0; while (i < 2000) { var r = Math.random(); if (!(r >= 0 && r < 1) || typeof r !== 'number') ok = false; seen[r] = 1; i = i + 1; } [ok, Object.keys(seen).length > 1990].join()
//// coercion
var order = []; var v = function (n) { return {valueOf: function () { order.push(n); return n }} }; Math.atan2(v(1), v(2)); Math.pow(v(3), v(4)); Math.imul(v(5), v(6)); order.join()
//// symbols throw
var r; try { Math.abs(Symbol()) } catch (e) { r = e.name } r
//// function properties
var d = Object.getOwnPropertyDescriptor(Math, 'floor'); [d.writable, d.enumerable, d.configurable, Math.floor.length, Math.max.length, Math.hypot.length, Math.atan2.length, Math.random.length, Math.floor.name].join()
//// math in expressions
var s = 0; var i = 1; while (i <= 100) { s = s + Math.sqrt(i) * Math.sin(i) / Math.log(i + 1); i = i + 1 } s.toPrecision(10)
//// exponent operator rules
[(-8) ** (1 / 3), 2 ** 3 ** 2, (2 ** 3) ** 2, (-2) ** 2, 4 ** 0.5, 0.5 ** -1, (-0) ** 3, 1 / (-0) ** 3].join()
