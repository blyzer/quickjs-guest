//// header note
// Date: construction, the calendar arithmetic, getters and setters, the string forms and parsing,
// compared with QuickJS. The local zone is UTC on both sides. Nothing here reads the clock.
//// date: the constructor
[typeof Date, Date.length, Date.name, Date.prototype.constructor === Date, Object.prototype.toString.call(new Date(0)), Object.prototype.toString.call(Date.prototype), typeof Date()]
//// date: from a number
[new Date(0).getTime(), new Date(86400000).getTime(), new Date(-1).getTime(), new Date(1e81).getTime(), new Date(8.64e15).getTime(), new Date(8.64e15 + 1).getTime(), new Date(NaN).getTime(), new Date(1.9).getTime(), new Date(-1.9).getTime()]
//// date: from components
[new Date(2020, 0, 15).getTime(), new Date(2020, 0, 15, 10, 20, 30, 456).getTime(), new Date(2020, 11).getTime(), new Date(99, 0).getFullYear(), new Date(100, 0).getFullYear(), new Date(0, 0).getFullYear(), new Date(-1, 0).getFullYear(), new Date(2020, 12, 1).getMonth(), new Date(2020, 0, 0).getDate(), new Date(2020, 0, 32).getMonth()]
//// date: from components, invalid and odd
[new Date(NaN, 0).getTime(), new Date(2020, NaN).getTime(), new Date(2020, Infinity).getTime(), new Date(275760, 8, 13).getTime(), new Date(275760, 8, 14).getTime(), new Date(2020, 0, 1, 24).getTime(), new Date(2020, 0, 1, 0, 0, 0, 1e3).getTime()]
//// date: from a string and from another Date
[new Date('2020-01-15T10:20:30.456Z').getTime(), new Date(new Date(12345)).getTime(), new Date('garbage').getTime(), new Date('').getTime(), new Date(undefined).getTime(), new Date(null).getTime(), new Date(true).getTime(), new Date([]).getTime(), new Date({valueOf: function () { return 7; }}).getTime()]
//// date: from an object with toString and valueOf
var order = []; var o = {valueOf: function () { order.push('v'); return 5; }, toString: function () { order.push('s'); return '2020-01-01'; }}; [new Date(o).getTime(), order.join()]
//// date: as a function it ignores its arguments
[typeof Date(0), Date(0) === Date(1), Date(0).length > 20, Date(0).slice(-9)]
//// date: Date.UTC
[Date.UTC(2020, 0, 15), Date.UTC(2020), Date.UTC(2020, 0, 15, 10, 20, 30, 456), Date.UTC(99, 0), Date.UTC(100, 0), Date.UTC(), Date.UTC(NaN), Date.UTC(2020, 12), Date.UTC(1970, 0, 1, 0, 0, 0, -1), Date.UTC.length]
//// date: Date.UTC coerces in order
var order = []; function c(n, v) { return {valueOf: function () { order.push(n); return v; }}; } Date.UTC(c('y', 2020), c('m', 1), c('d', 2), c('h', 3), c('mi', 4), c('s', 5), c('ms', 6)); order.join()
//// date: getters
var d = new Date(Date.UTC(2020, 1, 29, 13, 45, 59, 123)); [d.getFullYear(), d.getMonth(), d.getDate(), d.getDay(), d.getHours(), d.getMinutes(), d.getSeconds(), d.getMilliseconds(), d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate(), d.getUTCDay(), d.getUTCHours(), d.getUTCMinutes(), d.getUTCSeconds(), d.getUTCMilliseconds(), d.getTimezoneOffset(), d.getYear(), d.valueOf(), d.getTime()]
//// date: getters before the epoch
var d = new Date(-1); [d.getFullYear(), d.getMonth(), d.getDate(), d.getDay(), d.getHours(), d.getMinutes(), d.getSeconds(), d.getMilliseconds()]
//// date: getters at extreme years
[new Date(-62198755200000).getFullYear(), new Date(-62167219200000).getFullYear(), new Date(-8.64e15).getFullYear(), new Date(8.64e15).getFullYear(), new Date(-8.64e15).getDay(), new Date(8.64e15).getDay(), new Date(-62198755200000).getDay()]
//// date: getters on an invalid date
var d = new Date(NaN); [d.getFullYear(), d.getMonth(), d.getDate(), d.getDay(), d.getHours(), d.getMinutes(), d.getSeconds(), d.getMilliseconds(), d.getTimezoneOffset(), d.getYear(), d.getTime(), d.valueOf()].map(String).join()
//// date: leap years
[new Date(Date.UTC(1900, 1, 29)).getMonth(), new Date(Date.UTC(2000, 1, 29)).getMonth(), new Date(Date.UTC(2100, 1, 29)).getMonth(), new Date(Date.UTC(2024, 1, 29)).getDate(), new Date(Date.UTC(2023, 1, 29)).getDate()]
//// date: getters on a wrong receiver
var r = []; ['getTime', 'getFullYear', 'getHours', 'valueOf', 'toISOString', 'toString', 'setTime', 'getYear'].forEach(function (n) { [{}, 1, undefined, null, 'x', Date.prototype].forEach(function (t) { try { Date.prototype[n].call(t, 0); r.push('ok'); } catch (e) { r.push(e.name); } }); }); r.join()
//// date: setTime
var d = new Date(0); [d.setTime(1000), d.getTime(), d.setTime(NaN), d.getTime(), d.setTime(8.64e15 + 1), d.setTime(), d.setTime('5'), d.getTime(), Date.prototype.setTime.length]
//// date: setMilliseconds
var d = new Date(Date.UTC(2020, 0, 1, 1, 2, 3, 4)); [d.setMilliseconds(500), d.getTime(), d.setMilliseconds(1500), d.getSeconds(), d.setMilliseconds(), d.getTime()]
//// date: setSeconds, setMinutes, setHours
var d = new Date(Date.UTC(2020, 0, 1, 1, 2, 3, 4)); [d.setSeconds(30), d.setSeconds(30, 5), d.setMinutes(10), d.setMinutes(10, 20), d.setMinutes(10, 20, 30), d.setHours(23), d.setHours(23, 59), d.setHours(23, 59, 59), d.setHours(23, 59, 59, 999), d.setHours(24), d.getDate()]
//// date: setDate, setMonth, setFullYear
var d = new Date(Date.UTC(2020, 0, 31)); [d.setDate(15), d.setDate(0), d.setDate(32), d.setMonth(1), d.setMonth(13, 5), d.setFullYear(2021), d.setFullYear(2021, 5), d.setFullYear(2021, 5, 15), d.getTime()]
//// date: setters on an invalid date
var d = new Date(NaN); [d.setMilliseconds(1), d.setSeconds(1), d.setMinutes(1), d.setHours(1), d.setDate(1), d.setMonth(1), d.setFullYear(2020), d.getTime(), new Date(NaN).setFullYear(2020, 1, 2)]
//// date: setters with a NaN argument
var d = new Date(0); [d.setHours(NaN), d.getTime(), new Date(0).setDate(NaN), new Date(0).setMonth(0, NaN), new Date(0).setFullYear(NaN)]
//// date: setters coerce the arguments in order, even when invalid
var order = []; function c(n, v) { return {valueOf: function () { order.push(n); return v; }}; } var d = new Date(NaN); d.setHours(c('h', 1), c('m', 2), c('s', 3), c('ms', 4)); d.setFullYear(c('y', 2020), c('mo', 1), c('d', 2)); order.join()
//// date: setters read the time before they coerce
var d = new Date(0); var r = d.setMinutes({valueOf: function () { d.setTime(86400000 * 5); return 7; }}); [r, d.getTime()]
//// date: lengths of the setters and getters
['setMilliseconds', 'setUTCMilliseconds', 'setSeconds', 'setUTCSeconds', 'setMinutes', 'setUTCMinutes', 'setHours', 'setUTCHours', 'setDate', 'setUTCDate', 'setMonth', 'setUTCMonth', 'setFullYear', 'setUTCFullYear', 'setYear', 'setTime', 'getTime', 'toJSON', 'toISOString', 'toString', 'toLocaleString', 'toLocaleDateString', 'toLocaleTimeString', 'toUTCString', 'toDateString', 'toTimeString'].map(function (n) { return n + ':' + Date.prototype[n].length + ':' + Date.prototype[n].name; }).join()
//// date: UTC setters equal local setters
var a = new Date(0), b = new Date(0); [a.setHours(5, 6, 7, 8) === b.setUTCHours(5, 6, 7, 8), a.setMonth(3, 4) === b.setUTCMonth(3, 4), a.setFullYear(1999) === b.setUTCFullYear(1999), a.setDate(9) === b.setUTCDate(9)]
//// date: getYear and setYear
var d = new Date(Date.UTC(2020, 5, 6)); [d.getYear(), d.setYear(99), d.getFullYear(), d.setYear(2000), d.getFullYear(), d.setYear(NaN), d.getTime(), new Date(NaN).setYear(95), new Date(NaN).getFullYear()]
//// date: toString forms
var d = new Date(Date.UTC(2020, 0, 15, 10, 20, 30, 456)); [d.toString(), d.toDateString(), d.toTimeString(), d.toUTCString(), d.toGMTString(), d.toISOString(), d.toJSON()]
//// date: toGMTString is toUTCString
[Date.prototype.toGMTString === Date.prototype.toUTCString, Date.prototype.toGMTString.name]
//// date: string forms at the epoch and before
[new Date(0).toString(), new Date(-1).toString(), new Date(-1).toISOString(), new Date(-1).toUTCString(), new Date(0).toLocaleString(), new Date(0).toLocaleDateString(), new Date(0).toLocaleTimeString()]
//// date: string forms with a short or negative year
[new Date(Date.UTC(5, 0, 1)).toString().length, new Date(-62198755200000).toString(), new Date(-62198755200000).toISOString(), new Date(-62198755200000).toUTCString(), new Date(-62167219200000).toISOString(), new Date(-62167219200001).toISOString()]
//// date: string forms at the limits
[new Date(8.64e15).toISOString(), new Date(-8.64e15).toISOString(), new Date(8.64e15).toString(), new Date(-8.64e15).toString(), new Date(8.64e15).toUTCString(), new Date(-8.64e15).toUTCString()]
//// date: string forms of years beyond 9999
[new Date(Date.UTC(10000, 0, 1)).toISOString(), new Date(Date.UTC(12345, 5, 6)).toString(), new Date(Date.UTC(99999, 0, 1)).toUTCString()]
//// date: the 12-hour clock
[0, 1, 11, 12, 13, 23].map(function (h) { return new Date(Date.UTC(2020, 0, 1, h, 5, 6)).toLocaleTimeString(); }).join()
//// date: string forms of an invalid date
var d = new Date(NaN); var r = [d.toString(), d.toDateString(), d.toTimeString(), d.toUTCString(), d.toLocaleString(), d.toLocaleDateString(), d.toLocaleTimeString(), d.toJSON(), String(d)]; try { d.toISOString(); } catch (e) { r.push(e.name); } r.join()
//// date: toJSON is generic
var r = [new Date(0).toJSON(), Date.prototype.toJSON.call({toISOString: function () { return 'x'; }}), Date.prototype.toJSON.call({valueOf: function () { return Infinity; }, toISOString: function () { return 'x'; }}), Date.prototype.toJSON.call({valueOf: function () { return 1; }, toISOString: function () { return 'y'; }}), JSON.stringify({d: new Date(0)}), JSON.stringify(new Date(NaN))]; try { Date.prototype.toJSON.call({}); } catch (e) { r.push(e.name); } try { Date.prototype.toJSON.call(undefined); } catch (e) { r.push(e.name); } r.join()
//// date: conversion to a primitive
var d = new Date(0); [d + 1, d - 1, d * 1, +d, `${d}`, d == d.toString(), d == 0, d < 1, String(d), Number(d), d + '' === d.toString(), JSON.stringify(d + 0)]
//// date: Symbol.toPrimitive
var f = Date.prototype[Symbol.toPrimitive]; var d = new Date(0); var desc = Object.getOwnPropertyDescriptor(Date.prototype, Symbol.toPrimitive); [f.name, f.length, desc.writable, desc.enumerable, desc.configurable, f.call(d, 'number'), f.call(d, 'string'), f.call(d, 'default'), f.call({toString: function () { return 's'; }, valueOf: function () { return 3; }}, 'number'), f.call({toString: function () { return 's'; }, valueOf: function () { return 3; }}, 'default')]
//// date: Symbol.toPrimitive errors
var f = Date.prototype[Symbol.toPrimitive]; var r = []; [[0, 'number'], [{}, 'bad'], [{}, undefined], [{}, 1], [undefined, 'number'], ['x', 'number']].forEach(function (a) { try { f.call(a[0], a[1]); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// date: toPrimitive falls back to the other method
var d = new Date(0); d.toString = undefined; var r = [d + 1]; d.valueOf = function () { return {}; }; try { d + 1; } catch (e) { r.push(e.name); } r
//// date: Date.parse of ISO strings
['2020-01-15T10:20:30.456Z', '2020-01-15T10:20:30Z', '2020-01-15T10:20Z', '2020-01-15', '2020-01', '2020', '2020-01-15T10:20:30.456+02:00', '2020-01-15T10:20:30.456-0530', '2020-01-15T10:20:30', '2020-01-15 10:20:30', '+002020-01-15T00:00:00Z', '-000001-01-01T00:00:00Z', '-000000-01-01T00:00:00Z', '2020-01-15T24:00:00Z', '2020-01-15T24:00:01Z', '2020-01-15T10:20:30.5Z', '2020-01-15T10:20:30.123456Z', '0099-01-01T00:00:00Z', '275760-09-13T00:00:00Z', '+275760-09-13T00:00:00Z', '+275760-09-13T00:00:00.001Z', '-271821-04-20T00:00:00Z', '-271821-04-19T23:59:59Z'].map(function (s) { return Date.parse(s); })
//// date: Date.parse of invalid ISO strings
['2020-13-01', '2020-01-32', '2020-01-15T25:00:00Z', '2020-01-15T10:60:00Z', '2020-01-15T10:20:60Z', '2020-01-15T10:20:30+25:00', '2020-01-15T10:20:30+02:60', '2020-01-15T', '2020-01-15T10', '20-01-15', ' ', 'T10:20'].map(function (s) { return Date.parse(s); })
//// date: Date.parse of other formats
['Jan 15 2020', 'Jan 15, 2020', 'January 15, 2020 10:00:00 PM', 'Jan 15 2020 10:00', '15 Jan 2020', '15 January 2020 10:20:30', '1/15/2020', '01/15/2020 10:20:30', '2020/01/15', 'Wed Jan 15 2020', 'Wed, 15 Jan 2020 10:20:30 GMT', 'Wed Jan 15 2020 10:20:30 GMT+0000', 'Wed Jan 15 2020 10:20:30 GMT+0200', 'Wed Jan 15 2020 10:20:30 GMT-0530', 'Jan 15 2020 10:20:30 UTC', 'Jan 15 2020 10:20:30 Z', 'Jan 15 2020 12:00 AM', 'Jan 15 2020 12:00 PM', 'Jan 15 2020 1:00 PM', 'Jan 15 2020 13:00 PM', 'Jan 15 2020 0:00 AM', 'Jan 15', '1/2', '1/2/3', '12/31/99', 'Sep 5 99', 'Sep 5 49', 'Sep 5 50', 'jan 15 2020', 'JAN 15 2020', 'Janx 15 2020'].map(function (s) { return Date.parse(s); })
//// date: Date.parse rejects what it does not know
['garbage', 'Jan', 'Jan 15', '15', 'foo 15 2020', 'Jan 15 2020 25:00', 'Jan 15 2020 10:60', 'Jan 15 2020 12:00 XM', 'Xyz 15 2020', '13/1/2020', 'Jan 2020', 'Jan 15 2020 10', 'Jan 15 2020 10:20:30:40', '2020'].map(function (s) { return Date.parse(s); })
//// date: Date.parse round-trips the string forms
[0, 1, 951782400000, 1579083630456, -1, -62198755200000, -62167219200000, 253402300799999, 8.64e15, -8.64e15, 1e12].map(function (t) { var d = new Date(t); return [Date.parse(d.toISOString()) === t, Date.parse(d.toString()) === Math.floor(t / 1000) * 1000, Date.parse(d.toUTCString()) === Math.floor(t / 1000) * 1000].join(); }).join(';')
//// date: Date.parse coerces its argument
[Date.parse({toString: function () { return '2020-01-01'; }}), Date.parse(), Date.parse(null), Date.parse(2020), Date.parse.length, Date.parse(new Date(0)) ]
//// date: Date.now and instances
[typeof Date.now(), Date.now.length, Date.now() === Date.now(), typeof new Date().getTime(), new Date() instanceof Date, isNaN(new Date())]
//// date: instances and the prototype
var d = new Date(0); var r = [d instanceof Date, Object.getPrototypeOf(d) === Date.prototype, Object.keys(d).length, JSON.stringify(Object.getOwnPropertyNames(d)), Date.prototype.toString.call(d) === d.toString(), Object.getPrototypeOf(Date.prototype) === Object.prototype, Object.getOwnPropertyNames(Date.prototype).length]; try { Date.prototype.getTime(); } catch (e) { r.push(e.name); } r.join()
//// date: the property lists
Object.getOwnPropertyNames(Date).sort().join() + '|' + Object.getOwnPropertyNames(Date.prototype).sort().join()
//// date: property attributes
var a = Object.getOwnPropertyDescriptor(Date, 'prototype'); var b = Object.getOwnPropertyDescriptor(Date.prototype, 'getTime'); var c = Object.getOwnPropertyDescriptor(Date, 'now'); [a.writable, a.enumerable, a.configurable, b.writable, b.enumerable, b.configurable, c.writable, c.enumerable, c.configurable]
//// date: subclassing
class D extends Date { year() { return this.getFullYear(); } } var d = new D(Date.UTC(2020, 0, 1)); [d.year(), d instanceof Date, d instanceof D, d.toISOString(), Object.prototype.toString.call(d), D.UTC(1970, 0, 2), new D(d).getTime(), typeof D.now()]
//// date: constructed through Reflect with a new target
function F() {} F.prototype = Object.create(Date.prototype); var d = Reflect.construct(Date, [5], F); [d.getTime(), Object.getPrototypeOf(d) === F.prototype, d instanceof Date, Date.prototype.getTime.call(d)]
//// date: time values compare and subtract
var a = new Date(5), b = new Date(7); [b - a, a < b, a > b, a <= a, a == new Date(5), a.getTime() === new Date(5).getTime(), Math.max(a, b), isNaN(new Date(NaN) - a)]
//// date: sorting dates
[new Date(3), new Date(1), new Date(2)].sort(function (a, b) { return a - b; }).map(Number).join()
//// date: calendar boundaries
[Date.UTC(1969, 11, 31, 23, 59, 59, 999), Date.UTC(1970, 0, 1), Date.UTC(2038, 0, 19, 3, 14, 8), Date.UTC(1600, 1, 29), Date.UTC(1, 0, 1), Date.UTC(-1, 0, 1), Date.UTC(0, 0, 1), Date.UTC(2400, 1, 29), Date.UTC(1e9), Date.UTC(-271821, 3, 20), Date.UTC(275760, 8, 13), Date.UTC(275760, 8, 13, 0, 0, 0, 1)]
//// date: month and date overflow
[new Date(Date.UTC(2020, 14, 1)).toISOString(), new Date(Date.UTC(2020, -1, 1)).toISOString(), new Date(Date.UTC(2020, 0, 366)).toISOString(), new Date(Date.UTC(2020, 0, -1)).toISOString(), new Date(Date.UTC(2020, 0, 1, -1)).toISOString(), new Date(Date.UTC(2020, 0, 1, 0, 61)).toISOString(), new Date(Date.UTC(2020, 0, 1, 0, 0, 61)).toISOString(), new Date(Date.UTC(2020, 24)).toISOString(), new Date(Date.UTC(2020, -13)).toISOString()]
//// date: fractional arguments truncate
[Date.UTC(2020.9, 0.9, 1.9, 1.9, 1.9, 1.9, 1.9), Date.UTC(-0.5), Date.UTC(2020, 0, 1, 0, 0, 0, -0.5), Date.UTC('2020', '1', '2'), Date.UTC(2020, undefined), Date.UTC(2020, null), Date.UTC(2020, 0, undefined)]
//// date: negative zero
[Object.is(new Date(-0).getTime(), 0), Object.is(Date.UTC(1970, 0, 1, 0, 0, 0, -0), 0), Object.is(new Date(-0.5).getTime(), 0), Object.is(new Date(0).setTime(-0), 0)]
//// date: year zero to 99
[new Date(Date.UTC(0, 0, 1)).getUTCFullYear(), new Date(0, 0, 1).getFullYear(), new Date(99, 0, 1).getFullYear(), new Date(-1, 0, 1).getFullYear(), new Date(Date.UTC(-1, 0, 1)).getUTCFullYear(), new Date(Date.UTC(100, 0, 1)).getUTCFullYear(), new Date(2020, 0).setFullYear(50), new Date(2020, 0).setFullYear(50) === Date.UTC(50, 0) + 0]
//// date: valueOf and getTime share a value
var d = new Date(12345); [d.valueOf() === d.getTime(), Date.prototype.valueOf === Date.prototype.getTime]
//// date: used as a key and in a Map
var m = new Map(); var d = new Date(5); m.set(d, 'a'); [m.get(d), m.get(new Date(5)), String(d.getTime()), ({[d.getTime()]: 1})[5]]
//// date: JSON round trip
var s = JSON.stringify({a: new Date(Date.UTC(2020, 0, 15, 10, 20, 30, 456)), b: [new Date(0)]}); [s, new Date(JSON.parse(s).a).getTime(), JSON.stringify(new Date(0), function (k, v) { return typeof v; })]
//// date: with Array and Object helpers
[Object.prototype.toString.call(new Date(0)), Array.prototype.concat.call([], new Date(0)).length, Object.keys(new Date(0)).length, typeof Object(new Date(0)).getTime, JSON.stringify(Object.assign({}, new Date(0)))]
