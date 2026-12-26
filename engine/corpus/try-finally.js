//// jumps of many kinds through nested finally
var out = []; function f(k) { a: for (var i = 0; i < 3; i++) { b: { try { try { if (k == 0) break b; if (k == 1) break a; if (k == 2) continue a; if (k == 3) return 'r'; if (k == 4) throw 't'; if (k == 5) continue; } finally { out.push('i' + i); if (k == 6) break b; if (k == 7) continue a; } } finally { out.push('o' + i); } out.push('e'); } out.push('b'); } return 'end'; }
for (var k = 0; k < 8; k++) { try { out.push(f(k)); } catch (e) { out.push(e); } out.push('|'); } out.join()
//// the same place from inside and from outside a finally, in either order
var out = []; function g(k) { a: { b: { try { if (k == 0) break a; try { if (k == 1) break b; if (k == 2) break a; } finally { out.push(1); } if (k == 3) break b; } finally { out.push(2); } out.push('in'); } out.push('b'); } out.push('a'); }
for (var k = 0; k < 5; k++) { g(k); out.push('|'); } out.join()
//// iterators are closed between two finally, for many jumps to one place
var out = []; function it(n) { return { [Symbol.iterator]() { return { next: () => ({ value: 1, done: false }), return: () => (out.push('c' + n), {}) }; } }; }
function h(k) { a: for (var x of it(1)) { try { for (var y of it(2)) { try { if (k == 0) break a; if (k == 1) break a; if (k == 2) return 'r'; if (k == 3) return 's'; break; } finally { out.push('f'); } } } finally { out.push('g'); } break; } return 'e'; }
for (var k = 0; k < 5; k++) out.push(h(k), '|'); out.join()
//// jumps through finally in a generator that is closed
var out = []; function* g() { for (var i = 0; i < 3; i++) { try { try { yield i; if (i == 1) continue; yield 'x'; } finally { out.push('i'); } } finally { out.push('o'); } } }
for (var v of g()) { out.push(v); if (v === 2) break; } out.join()
//// a star before a property that is not a method
var r = []; for (var t of ['({*x: 1})', '({*get: 1})', '({*[0]: 1})', 'var a; ({*x: a} = {})', '({*x(){}})']) { try { Function(t); r.push(1); } catch (e) { r.push(e.name); } } r.join()
//// let as a name before in and instanceof
var r = []; for (var t of ['var let = 1; if (0) let in {}', 'while (0) let instanceof Object', 'L: let in {}', 'if (0) let x', 'if (0) let [a] = 1']) { try { Function(t); r.push(1); } catch (e) { r.push(e.name); } } r.join()
//// a call that returns from open try blocks leaves none of them to its caller
var out = []; function f(k) { try { try { try { if (k == 0) return 'a'; if (k == 1) throw 'b'; if (k == 2) return g(); } finally { if (k == 3) return 'd'; } } finally { if (k == 4) return 'e'; } } catch (e) { return 'c' + e; } finally { out.push('f'); } return 'z'; }
function g() { try { return 'g'; } finally { try { return 'h'; } finally {} } }
function h(k) { out.push(f(k)); throw 't' + k; }
for (var k = 0; k < 6; k++) { try { try { h(k); } finally { out.push('o'); } } catch (e) { out.push(e); } } out.join()
//// a constructor and a callback that return from open try blocks
var out = []; class A { constructor(k) { try { if (k) return; } finally { out.push('A'); } } } class B extends A { constructor(k) { try { if (k == 2) return 1; super(k); try { return; } finally { out.push('B'); } } finally { out.push('C'); } } }
for (var k = 0; k < 3; k++) { try { new B(k); [1].forEach(() => { try { return; } finally { out.push('D'); } }); throw 'x'; } catch (e) { out.push(e === 'x' ? e : e.name); } } out.join()
//// generators that stop in open try blocks and go on inside others
var out = []; function* g(n) { try { try { yield n; if (n % 2) throw 'g' + n; yield n + 10; } finally { out.push('i' + n); } } catch (e) { out.push(e); yield 'c'; } finally { out.push('o' + n); } }
var a = [0, 1, 2, 3].map(g); a.forEach(x => x.next());
function r(i) { try { if (i < 4) { try { out.push(a[i].next().value); r(i + 1); } finally { try { out.push(a[i].return('r').value); } finally { out.push('f'); } } } else throw 'end'; } finally { out.push(i); } }
try { r(0); } catch (e) { out.push(e); } try { out.push([...a[0]].length); throw 1; } catch (e) { out.push('last'); } out.join()
//// async functions that wait in open try blocks
var out = []; async function w(n) { try { try { await n; if (n % 2) throw 'w' + n; return n; } finally { await 0; out.push('i' + n); } } catch (e) { out.push(e); } finally { out.push('o' + n); } }
Promise.all([0, 1, 2, 3].map(w)).then(v => { try { out.push(v.join('-')); throw 1; } catch (e) { out.push('end'); } console.log(out.join()); }); try { throw 'x'; } catch (e) { out.push(e); } 1
