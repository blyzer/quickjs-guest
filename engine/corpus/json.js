//// header note
// JSON.parse and JSON.stringify. Every case is compared with QuickJS: the value, or the name of
// the error. Cases the engine's own bounded nesting would change (very deep input) are left to
// tests/collections.rs.
//// parse: scalars
[JSON.parse('null'), JSON.parse('true'), JSON.parse('false'), JSON.parse('0'), JSON.parse('-1.5e3'), JSON.parse('"x"'), JSON.parse(' \t\n\r 7 ')]
//// parse: negative zero keeps its sign
1 / JSON.parse('-0')
//// parse: numbers
[JSON.parse('1E2'), JSON.parse('1e+2'), JSON.parse('1e-2'), JSON.parse('0.1'), JSON.parse('123456789012345678901234567890'), JSON.parse('1e400'), JSON.parse('5e-324'), JSON.parse('-0.0') === 0]
//// parse: array and object
var o = JSON.parse('{"a":[1,[2,[3]]],"b":{"c":{"d":null}}}'); [o.a[1][1][0], o.b.c.d, Object.keys(o).join()]
//// parse: empty containers
[JSON.parse('[]').length, Object.keys(JSON.parse('{}')).length, JSON.parse(' [ ] ').length, JSON.parse('{ }') instanceof Object]
//// parse: string escapes
JSON.parse('"\\" \\\\ \\/ \\b \\f \\n \\r \\t \\u0041 \\u00e9 \\ud83d\\ude00"').split('').map(function (c) { return c.charCodeAt(0); }).join()
//// parse: escapes in keys
var o = JSON.parse('{"a\\nb":1,"\\u0063":2}'); [o['a\nb'], o.c]
//// parse: duplicate keys keep the first position and the last value
var o = JSON.parse('{"a":1,"b":2,"a":3}'); [Object.keys(o).join(), o.a]
//// parse: __proto__ is an own data property
var o = JSON.parse('{"__proto__":{"x":1}}'); [Object.getPrototypeOf(o) === Object.prototype, Object.keys(o).join(), o.x, typeof o.__proto__]
//// parse: integer keys come out in numeric order
Object.keys(JSON.parse('{"b":1,"2":2,"a":3,"1":4}')).join()
//// parse: toString coerces its argument
[JSON.parse(1), JSON.parse(true), JSON.parse(null), JSON.parse({toString: function () { return '[1]'; }}).length]
//// parse: the arrays and objects are ordinary
var a = JSON.parse('[1,2]'); var o = JSON.parse('{"k":1}'); [Array.isArray(a), a.constructor === Array, Object.getPrototypeOf(o) === Object.prototype, Object.getOwnPropertyDescriptor(o, 'k').writable]
//// parse error: empty
var r; try { JSON.parse(''); } catch (e) { r = e.name; } r
//// parse error: trailing comma in an array
var r; try { JSON.parse('[1,]'); } catch (e) { r = e.name; } r
//// parse error: trailing comma in an object
var r; try { JSON.parse('{"a":1,}'); } catch (e) { r = e.name; } r
//// parse error: single quotes
var r; try { JSON.parse("{'a':1}"); } catch (e) { r = e.name; } r
//// parse error: unquoted key
var r; try { JSON.parse('{a:1}'); } catch (e) { r = e.name; } r
//// parse error: leading zero
var r; try { JSON.parse('01'); } catch (e) { r = e.name; } r
//// parse error: plus sign
var r; try { JSON.parse('+1'); } catch (e) { r = e.name; } r
//// parse error: bare decimal point
var r; try { JSON.parse('1.'); } catch (e) { r = e.name; } r
//// parse error: leading decimal point
var r; try { JSON.parse('.5'); } catch (e) { r = e.name; } r
//// parse error: exponent without digits
var r; try { JSON.parse('1e'); } catch (e) { r = e.name; } r
//// parse error: hex
var r; try { JSON.parse('0x10'); } catch (e) { r = e.name; } r
//// parse error: NaN and Infinity
var r = []; ['NaN', 'Infinity', '-Infinity', 'undefined'].forEach(function (t) { try { JSON.parse(t); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// parse error: raw control character in a string
var r; try { JSON.parse('"a\nb"'); } catch (e) { r = e.name; } r
//// parse error: raw tab in a string
var r; try { JSON.parse('"a\tb"'); } catch (e) { r = e.name; } r
//// parse error: bad escape
var r; try { JSON.parse('"\\x41"'); } catch (e) { r = e.name; } r
//// parse error: short unicode escape
var r; try { JSON.parse('"\\u12"'); } catch (e) { r = e.name; } r
//// parse error: unterminated string
var r; try { JSON.parse('"abc'); } catch (e) { r = e.name; } r
//// parse error: trailing garbage
var r; try { JSON.parse('1 2'); } catch (e) { r = e.name; } r
//// parse error: unterminated array and object
var r = []; ['[1', '{"a":1', '{"a"', '{"a":', '[', '{'].forEach(function (t) { try { JSON.parse(t); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// parse error: literal prefixes
var r = []; ['tru', 'nul', 'fals', 'truee'].forEach(function (t) { try { JSON.parse(t); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// parse error: other whitespace is not whitespace
var r = []; [' 1', '1 ', '\f1', '\v1'].forEach(function (t) { try { JSON.parse(t); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// parse error: comments
var r = []; ['/* */1', '1 // x'].forEach(function (t) { try { JSON.parse(t); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// parse error: the error is a SyntaxError instance
try { JSON.parse('{'); } catch (e) { [e instanceof SyntaxError, e instanceof Error] }
//// parse: lone surrogates in the text are kept
var s = JSON.parse('"\ud800"'); [s.length, s.charCodeAt(0)]
//// parse: unicode in the text and in keys
var o = JSON.parse('{"é":"日本"}'); [o['é'], o['é'].length]
//// reviver: called bottom up with the holder as this
var log = []; JSON.parse('{"a":[1,2],"b":{"c":3}}', function (k, v) { log.push(k + ':' + (typeof v === 'object' ? 'obj' : v)); return v; }); log.join()
//// reviver: this is the holder
var ok = []; JSON.parse('{"a":1,"b":[2]}', function (k, v) { ok.push(k === '' ? this[''] === v : this[k] === v); return v; }); ok.join()
//// reviver: transforms values
JSON.stringify(JSON.parse('{"a":1,"b":[1,2,3],"c":"x"}', function (k, v) { return typeof v === 'number' ? v * 10 : v; }))
//// reviver: undefined deletes
JSON.stringify(JSON.parse('{"a":1,"b":2,"c":[1,2,3]}', function (k, v) { return k === 'b' || k === '1' ? undefined : v; }))
//// reviver: the root key is the empty string
var seen; JSON.parse('5', function (k, v) { seen = [k, v]; return v; }); seen
//// reviver: returning a new value for the root
JSON.parse('[1,2]', function (k, v) { return k === '' ? 'root' : v; })
//// reviver: a reviver that throws
var r; try { JSON.parse('[1]', function () { throw new RangeError('x'); }); } catch (e) { r = e.name; } r
//// reviver: not callable is ignored
JSON.stringify(JSON.parse('[1,{"a":2}]', {}))
//// reviver: sees mutations made by earlier calls
JSON.stringify(JSON.parse('{"a":1,"b":2}', function (k, v) { if (k === 'a') { this.b = 99; } return v; }))
//// reviver: deleting a later sibling
JSON.stringify(JSON.parse('{"a":1,"b":2}', function (k, v) { if (k === 'a') { delete this.b; } return v; }))
//// reviver: array holes from deletion
var a = JSON.parse('[1,2,3]', function (k, v) { return k === '1' ? undefined : v; }); [a.length, 1 in a, JSON.stringify(a)]
//// reviver: allocation in the reviver while parsing a larger value
var o = JSON.parse(JSON.stringify(Array.apply(null, Array(200)).map(function (_, i) { return {i: i, s: 'v' + i}; })), function (k, v) { if (typeof v === 'object' && v !== null && !Array.isArray(v)) { return {i: v.i, s: v.s, extra: [v.i, v.i]}; } return v; }); [o.length, o[199].extra[1], o[0].s]
//// stringify: scalars
[JSON.stringify(null), JSON.stringify(true), JSON.stringify(false), JSON.stringify(0), JSON.stringify(-0), JSON.stringify(1.5), JSON.stringify('x'), JSON.stringify(1e21), JSON.stringify(1e-7)]
//// stringify: undefined results
[JSON.stringify(undefined), JSON.stringify(function () {}), JSON.stringify(Symbol('s')), typeof JSON.stringify()]
//// stringify: non-finite numbers
[JSON.stringify(NaN), JSON.stringify(Infinity), JSON.stringify(-Infinity), JSON.stringify([NaN, Infinity])]
//// stringify: strings and escapes
JSON.stringify('a"b\\c\n\r\t\b\f\u0000\u001f\u007f  ')
//// stringify: well-formed surrogates
[JSON.stringify('\ud800'), JSON.stringify('\udc00'), JSON.stringify('😀'), JSON.stringify('\udc00\ud800'), JSON.stringify('a\ud800b')]
//// stringify: object
JSON.stringify({a: 1, b: 'x', c: [1, 2], d: {e: null}})
//// stringify: key order puts integer keys first
JSON.stringify({b: 1, 2: 2, a: 3, 1: 4})
//// stringify: omitted members
JSON.stringify({a: undefined, b: function () {}, c: Symbol('s'), d: 1})
//// stringify: array members that cannot be serialized become null
JSON.stringify([undefined, function () {}, Symbol('s'), 1])
//// stringify: sparse arrays
JSON.stringify([1, , 3])
//// stringify: array with extra properties
var a = [1, 2]; a.extra = 3; JSON.stringify(a)
//// stringify: only own enumerable string keys
var p = {inherited: 1}; var o = Object.create(p); o.own = 2; Object.defineProperty(o, 'hidden', {value: 3, enumerable: false}); o[Symbol('s')] = 4; JSON.stringify(o)
//// stringify: getters are read
JSON.stringify({get a() { return 5; }, b: 1})
//// stringify: nested empty containers
JSON.stringify({a: [], b: {}, c: [[]], d: [{}]})
//// stringify: primitive wrappers are unwrapped
JSON.stringify([new Number(3), new String('s'), new Boolean(false), Object(1)])
//// stringify: wrappers go through valueOf and toString
var n = new Number(1); n.valueOf = function () { return 42; }; var s = new String('a'); s.toString = function () { return 'b'; }; JSON.stringify([n, s])
//// stringify: Symbol wrappers and functions
JSON.stringify([Object(Symbol('s')), {f: function () {}}])
//// stringify: toJSON
JSON.stringify({a: {toJSON: function () { return 'T'; }}, b: 2})
//// stringify: toJSON receives the key
var keys = []; JSON.stringify({a: {toJSON: function (k) { keys.push(k); return 1; }}, b: [{toJSON: function (k) { keys.push(k); return 2; }}]}); keys.join()
//// stringify: toJSON on the root gets the empty string
var k; JSON.stringify({toJSON: function (key) { k = key; return 1; }}); [k, typeof k]
//// stringify: toJSON returning undefined omits the member
JSON.stringify({a: {toJSON: function () { return undefined; }}, b: 1})
//// stringify: toJSON returning an object is serialized
JSON.stringify({toJSON: function () { return {x: 1}; }})
//// stringify: toJSON that is not a function is ignored
JSON.stringify({toJSON: 5, a: 1})
//// stringify: toJSON on the prototype
function C() { this.v = 1; } C.prototype.toJSON = function () { return 'C' + this.v; }; JSON.stringify([new C(), {c: new C()}])
//// stringify: toJSON that throws
var r; try { JSON.stringify({toJSON: function () { throw new TypeError('t'); }}); } catch (e) { r = e.name; } r
//// stringify: toJSON on a primitive wrapper is applied first
var n = new Number(1); n.toJSON = function () { return 'x'; }; JSON.stringify(n)
//// stringify: a replacer function
JSON.stringify({a: 1, b: [1, 2], c: 'x'}, function (k, v) { return typeof v === 'number' ? v + 1 : v; })
//// stringify: the replacer sees the holder and the root key
var log = []; JSON.stringify({a: 1}, function (k, v) { log.push(JSON.stringify(k) + ':' + (this === undefined)); return v; }); log.join()
//// stringify: a replacer can drop members
JSON.stringify({a: 1, b: 2, c: 3}, function (k, v) { return k === 'b' ? undefined : v; })
//// stringify: a replacer can replace the root
JSON.stringify({a: 1}, function (k, v) { return k === '' ? [v.a] : v; })
//// stringify: the replacer runs after toJSON
JSON.stringify({a: {toJSON: function () { return 1; }}}, function (k, v) { return typeof v === 'number' ? v + 100 : v; })
//// stringify: a replacer array selects and orders
JSON.stringify({a: 1, b: 2, c: {a: 3, b: 4, d: 5}}, ['c', 'a'])
//// stringify: a replacer array applies at every level and to arrays' objects
JSON.stringify([{a: 1, b: 2}, {b: 3, c: 4}], ['b'])
//// stringify: a replacer array with duplicates and numbers
JSON.stringify({1: 'x', a: 'y', 2: 'z'}, ['a', 1, 'a', new String('2'), new Number(1), {}, null, true])
//// stringify: a replacer array with missing names
JSON.stringify({a: 1}, ['a', 'zz'])
//// stringify: an empty replacer array
JSON.stringify({a: 1, b: [1]}, [])
//// stringify: a non-function non-array replacer is ignored
JSON.stringify({a: 1}, {})
//// stringify: indentation by number
JSON.stringify({a: [1, {b: 2}], c: {}}, null, 2)
//// stringify: indentation by string
JSON.stringify({a: [1, 2]}, null, '--')
//// stringify: indentation is capped at ten
[JSON.stringify([1], null, 20).length, JSON.stringify([1], null, 'abcdefghijklmnop').length, JSON.stringify([1], null, 10).length]
//// stringify: indentation edge values
[JSON.stringify([1], null, 0), JSON.stringify([1], null, -3), JSON.stringify([1], null, 0.9), JSON.stringify([1], null, 1.9), JSON.stringify([1], null, ''), JSON.stringify([1], null, NaN), JSON.stringify([1], null, true), JSON.stringify([1], null, {}), JSON.stringify([1], null, [])]
//// stringify: indentation from wrapper objects
[JSON.stringify([1], null, new Number(1)), JSON.stringify([1], null, new String('\t'))]
//// stringify: empty containers ignore indentation
JSON.stringify({a: [], b: {}}, null, 4)
//// stringify: indentation with a replacer array
JSON.stringify({a: 1, b: {a: 2, c: 3}}, ['a', 'b'], ' ')
//// stringify: circular object
var o = {}; o.self = o; var r; try { JSON.stringify(o); } catch (e) { r = e.name; } r
//// stringify: circular array
var a = []; a.push(a); var r; try { JSON.stringify(a); } catch (e) { r = e.name; } r
//// stringify: circular through toJSON
var o = {}; o.child = {toJSON: function () { return o; }}; var r; try { JSON.stringify(o); } catch (e) { r = e.name; } r
//// stringify: a shared (not circular) object is fine
var s = {v: 1}; JSON.stringify({a: s, b: s, c: [s, s]})
//// stringify: after a circular error the stack is clean
var o = {}; o.o = o; try { JSON.stringify(o); } catch (e) {} JSON.stringify({a: 1})
//// stringify: a property list is not retained between calls
JSON.stringify({a: 1, b: 2}, ['a']); JSON.stringify({a: 1, b: 2})
//// stringify: parse and stringify round trip
var src = '{"a":[1,2,{"b":[true,false,null,"s\\n"]}],"c":{"d":-1.5e-7,"e":""},"f":[]}'; JSON.stringify(JSON.parse(src)) === JSON.stringify(JSON.parse(JSON.stringify(JSON.parse(src))))
//// stringify: numbers round trip
var xs = [0, -0, 1, -1, 0.1, 1e21, 1e-7, 123456789.123, 5e-324, 1.7976931348623157e308]; JSON.stringify(xs.map(function (x) { return JSON.parse(JSON.stringify(x)); }))
//// stringify: a long array of objects
var a = []; for (var i = 0; i < 300; i++) a.push({i: i, s: 'item' + i, n: [i, i + 1]}); var t = JSON.stringify(a); [t.length, JSON.parse(t)[299].s, t.slice(0, 40)]
//// stringify: a deep but allowed nesting
var o = {}; var cur = o; for (var i = 0; i < 100; i++) { cur.n = {}; cur = cur.n; } var t = JSON.stringify(o); [t.length, JSON.parse(t).n.n.n !== undefined]
//// stringify: string keys with special characters
JSON.stringify({'a"b': 1, 'c\nd': 2, ' ': 3, '': 4})
//// stringify: the global and its tag
[typeof JSON, Object.prototype.toString.call(JSON), JSON.parse.length, JSON.stringify.length, JSON.parse.name, JSON.stringify.name]
//// stringify: JSON is not a function or constructor
var r = []; try { JSON(); } catch (e) { r.push(e.name); } try { new JSON(); } catch (e) { r.push(e.name); } r.join()
//// stringify: JSON properties are not enumerable
Object.keys(JSON).length + ',' + ['parse', 'stringify'].every(function (k) { return Object.getOwnPropertyNames(JSON).indexOf(k) >= 0; })
//// reviver: a non-configurable property is not overwritten and not an error
var o = JSON.parse('{"a":1,"b":2}', function (k, v) { if (k === 'a') { Object.defineProperty(this, 'b', {configurable: false}); } if (k === 'b') return 22; return v; }); [o.a, o.b]
//// reviver: the same for an array element
var a = JSON.parse('[1,2]', function (k, v) { if (k === '0') { Object.defineProperty(this, '1', {configurable: false}); } if (k === '1') return 22; return v; }); [a[0], a[1]]
//// reviver: a frozen holder keeps its values
var o = JSON.parse('{"a":1,"b":2}', function (k, v) { if (k === 'a') { Object.freeze(this); } if (k === 'b') return 22; return v; }); [o.a, o.b]
//// reviver: a non-extensible holder drops added values but keeps existing ones
var o = JSON.parse('{"a":1}', function (k, v) { if (k === 'a') { Object.preventExtensions(this); return 5; } return v; }); [o.a]
