//// header note
// The interpreter stores to an existing element, and push and pop on a plain dense array, without
// building a key or walking the prototype chain. Every case here is one the shortcut must NOT
// take, or must take with the same visible result as the general algorithm.
//// element store keeps length and neighbours
var a = [1, 2, 3]; a[1] = 9; a[3] = 4; [a.join(), a.length]
//// store into a hole goes through the chain setter
var log = []; Object.defineProperty(Array.prototype, '1', {set: function (v) { log.push(v); }, configurable: true}); var a = [0, , 2]; a[1] = 7; var r = [log.join(), a.hasOwnProperty('1')]; delete Array.prototype[1]; r
//// push sees a setter on the prototype
var log = []; Object.defineProperty(Array.prototype, '2', {set: function (v) { log.push(v); }, configurable: true}); var a = [0, 1]; a.push(5); var r = [log.join(), a.length, a.hasOwnProperty('2')]; delete Array.prototype[2]; r
//// push with a read-only prototype element
Object.defineProperty(Array.prototype, '1', {value: 'p', writable: false, configurable: true}); var a = [0]; var r; try { a.push(5); r = 'no throw'; } catch (e) { r = e.name; } r += ',' + a.length; delete Array.prototype[1]; r
//// push on a frozen array
var a = Object.freeze([1]); var r; try { a.push(2); r = 'no throw'; } catch (e) { r = e.name; } [r, a.length]
//// push on a sealed array
var a = Object.seal([1]); var r; try { a.push(2); r = 'no throw'; } catch (e) { r = e.name; } [r, a.length]
//// push on a non-extensible array
var a = Object.preventExtensions([1]); var r; try { a.push(2); r = 'no throw'; } catch (e) { r = e.name; } [r, a.length]
//// push with a read-only length
var a = [1, 2]; Object.defineProperty(a, 'length', {writable: false}); var r; try { a.push(3); r = 'no throw'; } catch (e) { r = e.name; } [r, a.length]
//// pop with a read-only length
var a = [1, 2]; Object.defineProperty(a, 'length', {writable: false}); var r; try { a.pop(); r = 'no throw'; } catch (e) { r = e.name; } [r, a.length]
//// pop on a frozen array
var a = Object.freeze([1, 2]); var r; try { a.pop(); r = 'no throw'; } catch (e) { r = e.name; } [r, a.length]
//// pop a hole at the end
var a = [1, 2]; a.length = 4; [a.pop(), a.length, a.pop(), a.length]
//// push many and pop all
var a = []; for (var i = 0; i < 20; i++) a.push(i, i * 2); var s = 0; while (a.length) s += a.pop(); s
//// push returns the new length
var a = [1]; [a.push(2), a.push(3, 4), a.push()]
//// pop on empty
var a = []; [a.pop(), a.length]
//// push on a sparse array
var a = []; a[1000000] = 1; a.push(2); [a.length, a[1000001]]
//// push on an array with an index-named property on a plain object around
var o = {}; o[3] = 'x'; var a = [0, 1, 2]; a.push(3); [a.join(), o[3]]
//// push when a plain object has an index key and the prototype has a setter
var o = {}; o[0] = 1; var log = []; Object.defineProperty(Array.prototype, '1', {set: function (v) { log.push(v); }, configurable: true}); var a = [0]; a.push(5); var r = [log.join(), a.length]; delete Array.prototype[1]; r
//// push on an array whose prototype was replaced
var p = {}; Object.defineProperty(p, '1', {set: function (v) { this.hit = v; }}); var a = [0]; Object.setPrototypeOf(a, p); a.push(8); [a.hit, a.length]
//// push on a subclass-like array with a getter-only index above
var p = Object.create(Array.prototype); Object.defineProperty(p, '1', {get: function () { return 1; }}); var a = [0]; Object.setPrototypeOf(a, p); var r; try { a.push(8); r = 'no throw'; } catch (e) { r = e.name; } [r, a.length]
//// store over an element of a frozen array
var a = Object.freeze([1, 2]); a[0] = 9; a[0]
//// store over an element of a frozen array in strict code
'use strict'; var a = Object.freeze([1, 2]); var r; try { a[0] = 9; r = 'no throw'; } catch (e) { r = e.name; } [r, a[0]]
//// store to a getter-only element
var a = [1, 2]; Object.defineProperty(a, '0', {get: function () { return 'g'; }}); a[0] = 9; a[0]
//// store a number key given as a float
var a = [1, 2, 3]; a[1.5] = 'x'; a['1'] = 'y'; [a.join(), a[1.5], a.length]
//// store a negative key
var a = [1]; a[-1] = 'n'; [a.length, a[-1]]
//// store with a string index
var a = [1, 2]; a['0'] = 'z'; a.join()
//// store to an element of arguments-like object
var o = {0: 1, length: 1}; o[0] = 5; o[0]
//// holes stay holes
var a = [1, , 3]; a[0] = 9; [a.hasOwnProperty(1), a.length]
