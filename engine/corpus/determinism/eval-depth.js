//// header note
// eval at the limits of the native stack, compared between native and wasm32. A text is nested as deeply
// as is accepted at that place: the case looks for that depth, so it follows the numbers in src/stack.rs,
// and tries it and one more. Not compared with QuickJS, which has other limits.
//// eval-depth: every shape of text at several depths of eval
var g = eval, r = function (s, n) { return s.repeat(n); };
var shapes = [n => r('(', n) + '1' + r(')', n), n => r('[', n) + r(']', n), n => r('{', n) + r('}', n), n => r('x=>', n) + '1', n => r('- ', n) + '1', n => '1' + r('+1', n), n => r('(function(){', n) + r('})()', n), n => r('if(1)', n) + '1', n => r('1?', n) + '1' + r(':1', n), n => r('class A{x=', n) + '1' + r('}', n), n => r('{function f(){}', n) + r('}', n), n => r('(a=', n) + '1' + r(')=>1', n), n => r('eval(', n) + '1' + r(')', n)];
function attempt(direct, text) { var x; try { direct ? eval(text) : g(text); return 'ok'; } catch (e) { return e.name; } }
function limit(direct, shape) { var lo = 0, hi = 2048; while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(direct, shape(m)) === 'ok') lo = m; else hi = m; } return lo + attempt(direct, shape(lo)) + attempt(direct, shape(lo + 1)); }
var out = []; function down(n) { if (n % 39 === 0) out.push(n + ': ' + shapes.map((s, i) => limit(i % 2, s) + ' ' + limit(1 - i % 2, s)).join('; ')); if (n % 2) g('down(' + (n + 1) + ')'); else eval('down(' + (n + 1) + ')'); }
var end; try { down(0); } catch (e) { end = e.name; } end + ' ' + out.join(' | ')
//// eval-depth: the deepest text at every depth, through callbacks and evals
var g = eval, n = 0, bad = 0, last = 2048, seen = []; function text(k) { return '('.repeat(k) + '1' + ')'.repeat(k); }
function go(k) { try { n % 2 ? g(text(k)) : eval(text(k)); return true; } catch (e) { if (e.name !== 'RangeError') bad++; return false; } }
function down() { n++; var lo = 0, hi = last + 1; while (hi - lo > 1) { var m = (lo + hi) >> 1; if (go(m)) lo = m; else hi = m; } last = lo; seen.push(lo); [1].forEach(function () { [2, 1].sort(function () { eval('down()'); return 0; }); }); }
var end; try { down(); } catch (e) { end = e.name; } [end, n, bad, seen].join()
//// eval-depth: direct recursion in a function
var n = 0; function f(s) { n++; eval(s); } var r; try { f('f(s)'); } catch (e) { r = e.name; } [r, n].join()
//// eval-depth: direct recursion of a text
var s = 'n++; eval(s)', n = 0, r; try { eval(s); } catch (e) { r = e.name; } [r, n].join()
//// eval-depth: direct recursion with a let around each
var n = 0, r; function f() { n++; let x = n; { let y = x; eval('{ let z = y; (() => f())() }'); } } try { f(); } catch (e) { r = e.name; } [r, n].join()
//// eval-depth: direct recursion through a constructor and a getter
var n = 0, r; class A { get g() { n++; return eval('new A().g'); } } try { new A().g; } catch (e) { r = e.name; } [r, n].join()
//// eval-depth: direct recursion in an array callback
var n = 0, r; function f() { n++; [1].map(() => eval('f()')); } try { f(); } catch (e) { r = e.name; } [r, n].join()
//// eval-depth: deep text at the deepest call
var n = 0, r = []; function f() { n++; try { eval('f()'); } catch (e) { r.push(e.name); try { eval('['.repeat(200) + ']'.repeat(200)); } catch (e) { r.push(e.name); } } } f(); [r.slice(0, 4), n].join()
//// eval-depth: a chain of evals that each keep their scope
var s = 'let x = n++; eval(s)', n = 0, r; (function () { try { eval(s); } catch (e) { r = e.name; } })(); [r, n].join()
//// eval: which of many names an error is about
var r = []; for (var n of [1, 7, 14, 28, 56, 112, 224, 448]) { var ns = []; for (var i = 0; i < n; i++) ns.push('n' + (2000 + i * 7).toString(36)); try { new Function('t', 'let ' + ns + '; { eval(t) }')('var ' + ns.slice().reverse()); } catch (e) { r.push(e.message); } try { new Function('t', 'let ' + ns + '; { eval(t) }')(ns.map(n => 'function ' + n + '() {}').join(' ')); } catch (e) { r.push(e.message); } } r.join()
