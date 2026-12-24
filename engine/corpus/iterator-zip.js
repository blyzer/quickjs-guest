//// header note
// Iterator.concat, Iterator.zip and Iterator.zipKeyed, compared with QuickJS: argument checks and the
// order of reads, every mode, padding, the order and effect of closing, fresh results, and the states
// of a helper.
//// concat: shape
[Iterator.concat.length, Iterator.concat.name, typeof Iterator.concat, Object.prototype.toString.call(Iterator.concat([])), Iterator.zip.length, Iterator.zipKeyed.length, Iterator.zip.name].join()
//// concat: basic
[Iterator.concat([1, 2], [3], [], [4, 5]).toArray().join(), Iterator.concat().toArray().length, Iterator.concat([1]).toArray().join(), Iterator.concat('ab'.split(''), new Set([9])).toArray().join()].join(';')
//// concat: arguments must be iterable objects
var r = []; [undefined, null, 1, 's', true, Symbol(), {}, {[Symbol.iterator]: 1}, {[Symbol.iterator]: null}, new String('x')].forEach(function (a) { try { r.push(Iterator.concat(a).toArray().join('')); } catch (e) { r.push(e.name); } }); r.join()
//// concat: items are checked in order, iterators opened lazily
var l = []; function mk(n) { return {get [Symbol.iterator]() { l.push('get' + n); return function () { l.push('open' + n); return [n].values(); }; }}; } var it = Iterator.concat(mk(1), mk(2)); l.push('made'); it.next(); l.push('a'); it.next(); l.push('b'); it.next(); l.join()
//// concat: an argument that is not iterable stops the checking
var l = []; try { Iterator.concat({get [Symbol.iterator]() { l.push('one'); return function () { return [].values(); }; }}, 5, {get [Symbol.iterator]() { l.push('three'); return function () {}; }}); } catch (e) { l.push(e.name); } l.join()
//// concat: return closes only the open iterator
var l = []; function mk(n) { return {[Symbol.iterator]() { return {next() { return {done: false, value: n}; }, return() { l.push('ret' + n); return {}; }}; }}; } var it = Iterator.concat(mk(1), mk(2)); it.return(); l.push('r0'); var it2 = Iterator.concat(mk(1), mk(2)); it2.next(); it2.return(); it2.return(); l.join()
//// concat: no return after exhaustion
var l = []; var it = Iterator.concat({[Symbol.iterator]() { return {next() { return {done: true}; }, return() { l.push('ret'); return {}; }}; }}); it.next(); it.return(); l.join()
//// concat: next errors do not close, and the helper is finished
var l = []; var it = Iterator.concat({[Symbol.iterator]() { return {next() { throw new Error('nx'); }, return() { l.push('ret'); return {}; }}; }}); try { it.next(); } catch (e) { l.push(e.message); } l.push(JSON.stringify(it.next())); l.join()
//// concat: a result that is not an object
var r = []; [1, null, 'x', undefined].forEach(function (v) { var it = Iterator.concat({[Symbol.iterator]() { return {next() { return v; }}; }}); try { it.next(); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// concat: results are fresh
var o = {done: false, value: 1}; var it = Iterator.concat({[Symbol.iterator]() { return {next() { return o; }}; }}); var a = it.next(); [a === o, a.value, a.done].join()
//// concat: value is not read once done
var l = []; var it = Iterator.concat({[Symbol.iterator]() { return {next() { return {get done() { l.push('done'); return true; }, get value() { l.push('value'); return 1; }}; }}; }}); it.next(); l.join()
//// concat: running helper is re-entrant error
var l = []; var it; it = Iterator.concat({[Symbol.iterator]() { return {next() { try { it.next(); } catch (e) { l.push(e.name); } return {done: true}; }}; }}); it.next(); l.join()
//// zip: shape of a result
var z = Iterator.zip([[1, 2], [3, 4]]); [Object.prototype.toString.call(z), z instanceof Iterator, JSON.stringify(z.next()), JSON.stringify(z.next()), JSON.stringify(z.next())].join()
//// zip: modes
[Iterator.zip([[1, 2, 3], [4, 5]]).toArray().join('|'), Iterator.zip([[1, 2, 3], [4, 5]], {mode: 'shortest'}).toArray().join('|'), Iterator.zip([[1, 2, 3], [4, 5]], {mode: 'longest'}).toArray().join('|'), Iterator.zip([[1, 2], [4, 5]], {mode: 'strict'}).toArray().join('|')].join(';')
//// zip: padding
[Iterator.zip([[1, 2, 3], [4], []], {mode: 'longest', padding: ['a', 'b', 'c']}).toArray().map(function (x) { return x.join(); }).join('|'), Iterator.zip([[1, 2], [4]], {mode: 'longest', padding: ['a']}).toArray().map(function (x) { return x.join(); }).join('|'), Iterator.zip([[1], [2, 3]], {mode: 'longest', padding: []}).toArray().map(function (x) { return String(x[0]) + ':' + String(x[1]); }).join('|')].join(';')
//// zip: strict mismatch
var r = []; [[[1, 2], [3]], [[1], [2, 3]], [[1], [2], [3, 4]]].forEach(function (p) { var l = []; function mk(a, n) { var i = 0; return {next() { return i < a.length ? {done: false, value: a[i++]} : {done: true}; }, return() { l.push('ret' + n); return {}; }}; } var z = Iterator.zip(p.map(function (a, n) { return mk(a, n); }), {mode: 'strict'}); try { z.toArray(); r.push('ok'); } catch (e) { r.push(e.name + ':' + l.join('/')); } }); r.join()
//// zip: zero iterables
[Iterator.zip([]).toArray().length, Iterator.zip([], {mode: 'longest'}).toArray().length, Iterator.zip([], {mode: 'strict'}).toArray().length, JSON.stringify(Iterator.zip([]).next())].join()
//// zip: options checks
var r = []; [undefined, null, 1, 's', {}, {mode: 'bad'}, {mode: 1}, {mode: null}, {mode: undefined}, {mode: new String('longest')}, {mode: 'LONGEST'}].forEach(function (o) { try { Iterator.zip([[1]], o); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// zip: padding checks
var r = []; [undefined, null, false, '', Symbol(), 123, [], Object('s'), {}].forEach(function (p) { try { Iterator.zip([], {mode: 'longest', padding: p}); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// zip: padding read only for longest
var l = []; var o = {get mode() { l.push('mode'); return 'shortest'; }, get padding() { l.push('padding'); return 5; }}; Iterator.zip([], o); l.join()
//// zip: argument checks
var r = []; [undefined, null, 1, 's', true, Symbol(), {}, Object.create(null)].forEach(function (a) { try { Iterator.zip(a); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// zip: elements must be objects, not strings
var r = []; [undefined, null, 1, 's', true, Symbol(), {}, [], new String('x')].forEach(function (a) { try { Iterator.zip([a]); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// zip: an element error closes what was opened, last first, then the iterables iterator
var l = []; function mk(n) { return {next() { return {done: true}; }, return() { l.push('ret' + n); return {}; }}; } var src = [mk(1), mk(2), 5]; var i = 0; var iterables = {[Symbol.iterator]() { return this; }, next() { return i < src.length ? {done: false, value: src[i++]} : {done: true}; }, return() { l.push('retsrc'); return {}; }}; try { Iterator.zip(iterables); } catch (e) { l.push(e.name); } l.join()
//// zip: a next error from the iterables iterator closes what was opened but not the iterator
var l = []; function mk(n) { return {next() { return {done: true}; }, return() { l.push('ret' + n); return {}; }}; } var i = 0; var iterables = {[Symbol.iterator]() { return this; }, next() { if (i++ < 2) return {done: false, value: mk(i)}; throw new Error('src'); }, return() { l.push('retsrc'); return {}; }}; try { Iterator.zip(iterables); } catch (e) { l.push(e.message); } l.join()
//// zip: shortest closes the others when one finishes
var l = []; function mk(n, c) { var i = 0; return {next() { return i++ < c ? {done: false, value: n} : {done: true}; }, return() { l.push('ret' + n); return {}; }}; } var z = Iterator.zip([mk('a', 3), mk('b', 1), mk('c', 3)]); z.next(); z.next(); l.push(JSON.stringify(z.next())); l.join()
//// zip: longest keeps going and does not close finished ones
var l = []; function mk(n, c) { var i = 0; return {next() { l.push('n' + n); return i++ < c ? {done: false, value: n} : {done: true}; }, return() { l.push('ret' + n); return {}; }}; } var z = Iterator.zip([mk('a', 1), mk('b', 2)], {mode: 'longest'}); var o = []; for (var x of z) o.push(x.join()); [o.join('|'), l.join()].join(';')
//// zip: a step error closes the others, not itself
var l = []; function mk(n) { return {next() { if (n === 'b') throw new Error('step'); return {done: false, value: n}; }, return() { l.push('ret' + n); return {}; }}; } var z = Iterator.zip([mk('a'), mk('b'), mk('c')]); try { z.next(); } catch (e) { l.push(e.message); } l.join()
//// zip: return closes everything, last first
var l = []; function mk(n) { return {next() { return {done: false, value: n}; }, return() { l.push('ret' + n); return {}; }}; } var z = Iterator.zip([mk(1), mk(2), mk(3)]); z.next(); z.return(); z.return(); l.join()
//// zip: return before the first next closes everything
var l = []; function mk(n) { return {next() { throw new Error('no'); }, return() { l.push('ret' + n); return {}; }}; } var z = Iterator.zip([mk(1), mk(2)]); z.return(); l.push(JSON.stringify(z.next())); l.join()
//// zip: a throwing return reports the first error and still closes the rest
var l = []; function mk(n) { return {next() { return {done: false, value: n}; }, return() { l.push('ret' + n); throw new Error('e' + n); }}; } var z = Iterator.zip([mk(1), mk(2), mk(3)]); z.next(); try { z.return(); } catch (e) { l.push(e.message); } l.join()
//// zip: results are fresh arrays
var z = Iterator.zip([[1, 2], [3, 4]]); var a = z.next().value, b = z.next().value; [a === b, Array.isArray(a), Object.getPrototypeOf(a) === Array.prototype].join()
//// zip: an iterator that is also an iterable is used as an iterator source
var l = []; var it = {[Symbol.iterator]() { l.push('iter'); return [1, 2].values(); }, next() { l.push('next'); return {done: true}; }}; Iterator.zip([it]).toArray(); l.join()
//// zip: an object with only next is an iterator
var i = 0; var o = {next() { return i < 2 ? {done: false, value: i++} : {done: true}; }}; Iterator.zip([o]).toArray().join('|')
//// zip: padding from an iterable closes it when not exhausted
var l = []; var pad = {[Symbol.iterator]() { return {next() { return {done: false, value: 'p'}; }, return() { l.push('padret'); return {}; }}; }}; var r = Iterator.zip([[1], [2, 3]], {mode: 'longest', padding: pad}).toArray(); l.push(r.map(function (x) { return x.join(); }).join('|')); l.join()
//// zip: padding that is not iterable
var r = []; try { Iterator.zip([[1]], {mode: 'longest', padding: {}}); r.push('ok'); } catch (e) { r.push(e.name); } try { Iterator.zip([[1]], {mode: 'longest', padding: {[Symbol.iterator]() { throw new Error('pi'); }}}); } catch (e) { r.push(e.message); } r.join()
//// zipKeyed: basic
var z = Iterator.zipKeyed({a: [1, 2], b: [3, 4]}); var r = z.toArray(); [r.length, JSON.stringify(r[0]), JSON.stringify(r[1]), Object.getPrototypeOf(r[0]) === null].join()
//// zipKeyed: modes and padding
[JSON.stringify(Iterator.zipKeyed({a: [1, 2, 3], b: [4]}).toArray()), JSON.stringify(Iterator.zipKeyed({a: [1, 2, 3], b: [4]}, {mode: 'longest'}).toArray()), JSON.stringify(Iterator.zipKeyed({a: [1, 2, 3], b: [4]}, {mode: 'longest', padding: {b: 'z', a: 'y'}}).toArray()), JSON.stringify(Iterator.zipKeyed({a: [1], b: [2]}, {mode: 'strict'}).toArray())].join(';')
//// zipKeyed: key order, symbols, enumerability and undefined values
var s = Symbol('s'); var o = {b: [1], a: [2], 1: [3], [s]: [4], skip: undefined}; Object.defineProperty(o, 'hidden', {value: [5], enumerable: false}); var r = Iterator.zipKeyed(o).toArray()[0]; [Reflect.ownKeys(r).map(String).join(), r[s], r[1], r.a].join()
//// zipKeyed: inherited properties are ignored
var o = Object.create({inh: [1]}); o.own = [2]; Reflect.ownKeys(Iterator.zipKeyed(o).toArray()[0]).join()
//// zipKeyed: results have ordinary data properties
var r = Iterator.zipKeyed({a: [1]}).next().value; var d = Object.getOwnPropertyDescriptor(r, 'a'); [d.writable, d.enumerable, d.configurable, d.value].join()
//// zipKeyed: results are fresh
var z = Iterator.zipKeyed({a: [1, 2]}); var a = z.next().value, b = z.next().value; [a === b].join()
//// zipKeyed: element errors close what was opened
var l = []; function mk(n) { return {next() { return {done: true}; }, return() { l.push('ret' + n); return {}; }}; } try { Iterator.zipKeyed({a: mk('a'), b: mk('b'), c: 5}); } catch (e) { l.push(e.name); } l.join()
//// zipKeyed: a getter that throws closes what was opened
var l = []; function mk(n) { return {next() { return {done: true}; }, return() { l.push('ret' + n); return {}; }}; } var o = {a: mk('a'), get b() { throw new Error('getter'); }}; try { Iterator.zipKeyed(o); } catch (e) { l.push(e.message); } l.join()
//// zipKeyed: argument checks
var r = []; [undefined, null, 1, 's', {}, [], Object.create(null)].forEach(function (a) { try { Iterator.zipKeyed(a); r.push('ok'); } catch (e) { r.push(e.name); } }); r.join()
//// zipKeyed: padding read per key in order
var l = []; var pad = new Proxy({}, {get(t, k) { l.push(String(k)); return 'p'; }}); var r = Iterator.zipKeyed({x: [], y: [1]}, {mode: 'longest', padding: pad}).toArray(); l.push(JSON.stringify(r)); l.join()
//// zip: collection between steps keeps the buffers alive
var big = []; for (var i = 0; i < 300; i++) big.push({n: i, pad: 'x'.repeat(40)}); var out = 0; for (var t of Iterator.zip([big.values(), big.values().map(function (x) { return x.n; })])) { var junk = []; for (var j = 0; j < 30; j++) junk.push({j: j}); if (t[0].n === t[1]) out++; } out
