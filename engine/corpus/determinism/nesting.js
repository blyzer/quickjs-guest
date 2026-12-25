// Nesting of every kind at the depth where it stops being accepted, compared between native and wasm32.
// Each case looks for the deepest text that is accepted, so it tries that depth, one under it and one over
// it, and shows the three outcomes. The same is done from inside other recursion, which leaves less room.
// The limits are the engine's own (src/stack.rs), so this file is not compared with another engine.

//// expressions from the top level
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  paren: n=>r('(',n)+'1'+r(')',n),
  array: n=>r('[',n)+r(']',n),
  object: n=>'x='+r('{a:',n)+'1'+r('}',n),
  unary: n=>r('!',n)+'1',
  typeof: n=>r('typeof ',n)+'1',
  newx: n=>r('new ',n)+'Object',
  call: n=>r('f(',n)+'1'+r(')',n),
  index: n=>r('a[',n)+'1'+r(']',n),
  cond: n=>r('1?1:',n)+'1',
  condmid: n=>r('1?',n)+'1'+r(':1',n),
  assign: n=>r('a=',n)+'1',
  opassign: n=>r('a+=',n)+'1',
  pow: n=>r('1**',n)+'1',
  binparen: n=>r('1+(',n)+'1'+r(')',n),
  nullish: n=>r('(1??',n)+'1'+r(')',n),
  comma: n=>r('(1,',n)+'1'+r(')',n),
  logic: n=>r('(1&&',n)+'1'+r(')',n),
  tmpl: n=>r('`${',n)+'1'+r('}`',n),
  tagged: n=>r('f`${',n)+'1'+r('}`',n),
  optional: n=>r('a?.[',n)+'1'+r(']',n),
  spread: n=>r('[...',n)+'[]'+r(']',n),
  await: n=>'(async function(){'+r('await ',n)+'1})'
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
all()

//// expressions from 60 calls inside sort
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  paren: n=>r('(',n)+'1'+r(')',n),
  array: n=>r('[',n)+r(']',n),
  object: n=>'x='+r('{a:',n)+'1'+r('}',n),
  unary: n=>r('!',n)+'1',
  typeof: n=>r('typeof ',n)+'1',
  newx: n=>r('new ',n)+'Object',
  call: n=>r('f(',n)+'1'+r(')',n),
  index: n=>r('a[',n)+'1'+r(']',n),
  cond: n=>r('1?1:',n)+'1',
  condmid: n=>r('1?',n)+'1'+r(':1',n),
  assign: n=>r('a=',n)+'1',
  opassign: n=>r('a+=',n)+'1',
  pow: n=>r('1**',n)+'1',
  binparen: n=>r('1+(',n)+'1'+r(')',n),
  nullish: n=>r('(1??',n)+'1'+r(')',n),
  comma: n=>r('(1,',n)+'1'+r(')',n),
  logic: n=>r('(1&&',n)+'1'+r(')',n),
  tmpl: n=>r('`${',n)+'1'+r('}`',n),
  tagged: n=>r('f`${',n)+'1'+r('}`',n),
  optional: n=>r('a?.[',n)+'1'+r(']',n),
  spread: n=>r('[...',n)+'[]'+r(']',n),
  await: n=>'(async function(){'+r('await ',n)+'1})'
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
function g(n) { var v; if (n === 0) return all(); [2, 1].sort(function () { v = g(n - 1); return 0; }); return v; } g(59)

//// expressions from 119 calls inside iterators
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  paren: n=>r('(',n)+'1'+r(')',n),
  array: n=>r('[',n)+r(']',n),
  object: n=>'x='+r('{a:',n)+'1'+r('}',n),
  unary: n=>r('!',n)+'1',
  typeof: n=>r('typeof ',n)+'1',
  newx: n=>r('new ',n)+'Object',
  call: n=>r('f(',n)+'1'+r(')',n),
  index: n=>r('a[',n)+'1'+r(']',n),
  cond: n=>r('1?1:',n)+'1',
  condmid: n=>r('1?',n)+'1'+r(':1',n),
  assign: n=>r('a=',n)+'1',
  opassign: n=>r('a+=',n)+'1',
  pow: n=>r('1**',n)+'1',
  binparen: n=>r('1+(',n)+'1'+r(')',n),
  nullish: n=>r('(1??',n)+'1'+r(')',n),
  comma: n=>r('(1,',n)+'1'+r(')',n),
  logic: n=>r('(1&&',n)+'1'+r(')',n),
  tmpl: n=>r('`${',n)+'1'+r('}`',n),
  tagged: n=>r('f`${',n)+'1'+r('}`',n),
  optional: n=>r('a?.[',n)+'1'+r(']',n),
  spread: n=>r('[...',n)+'[]'+r(']',n),
  await: n=>'(async function(){'+r('await ',n)+'1})'
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
function g(n) { if (n === 0) return all(); var v, o = {}; o[Symbol.iterator] = function () { return { next: function () { v = g(n - 1); return { done: true }; } }; }; [...o]; return v; } g(118)

//// expressions from 100 generators
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  paren: n=>r('(',n)+'1'+r(')',n),
  array: n=>r('[',n)+r(']',n),
  object: n=>'x='+r('{a:',n)+'1'+r('}',n),
  unary: n=>r('!',n)+'1',
  typeof: n=>r('typeof ',n)+'1',
  newx: n=>r('new ',n)+'Object',
  call: n=>r('f(',n)+'1'+r(')',n),
  index: n=>r('a[',n)+'1'+r(']',n),
  cond: n=>r('1?1:',n)+'1',
  condmid: n=>r('1?',n)+'1'+r(':1',n),
  assign: n=>r('a=',n)+'1',
  opassign: n=>r('a+=',n)+'1',
  pow: n=>r('1**',n)+'1',
  binparen: n=>r('1+(',n)+'1'+r(')',n),
  nullish: n=>r('(1??',n)+'1'+r(')',n),
  comma: n=>r('(1,',n)+'1'+r(')',n),
  logic: n=>r('(1&&',n)+'1'+r(')',n),
  tmpl: n=>r('`${',n)+'1'+r('}`',n),
  tagged: n=>r('f`${',n)+'1'+r('}`',n),
  optional: n=>r('a?.[',n)+'1'+r(']',n),
  spread: n=>r('[...',n)+'[]'+r(']',n),
  await: n=>'(async function(){'+r('await ',n)+'1})'
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
function g(n) { return n === 0 ? all() : (function* () { yield g(n - 1); })().next().value; } g(99)

//// statements from the top level
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  block: n=>r('{',n)+r('}',n),
  if: n=>r('if(1)',n)+';',
  ifelse: n=>r('if(1);else ',n)+';',
  while: n=>r('while(0)',n)+';',
  dowhile: n=>r('do ',n)+';'+r('while(0);',n),
  for: n=>r('for(;0;)',n)+';',
  forof: n=>r('for(a of [])',n)+';',
  forin: n=>r('for(let a in {})',n)+';',
  label: n=>Array.from({length:n},(_, i)=>'l'+i+':').join('')+';',
  try: n=>r('try{',n)+r('}catch(e){}',n),
  catch: n=>r('try{}catch(e){',n)+r('}',n),
  finally: n=>r('try{}finally{',n)+r('}',n),
  switch: n=>r('switch(1){case 1:',n)+r('}',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
all()

//// statements from 60 calls inside sort
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  block: n=>r('{',n)+r('}',n),
  if: n=>r('if(1)',n)+';',
  ifelse: n=>r('if(1);else ',n)+';',
  while: n=>r('while(0)',n)+';',
  dowhile: n=>r('do ',n)+';'+r('while(0);',n),
  for: n=>r('for(;0;)',n)+';',
  forof: n=>r('for(a of [])',n)+';',
  forin: n=>r('for(let a in {})',n)+';',
  label: n=>Array.from({length:n},(_, i)=>'l'+i+':').join('')+';',
  try: n=>r('try{',n)+r('}catch(e){}',n),
  catch: n=>r('try{}catch(e){',n)+r('}',n),
  finally: n=>r('try{}finally{',n)+r('}',n),
  switch: n=>r('switch(1){case 1:',n)+r('}',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
function g(n) { var v; if (n === 0) return all(); [2, 1].sort(function () { v = g(n - 1); return 0; }); return v; } g(59)

//// statements from 119 calls inside iterators
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  block: n=>r('{',n)+r('}',n),
  if: n=>r('if(1)',n)+';',
  ifelse: n=>r('if(1);else ',n)+';',
  while: n=>r('while(0)',n)+';',
  dowhile: n=>r('do ',n)+';'+r('while(0);',n),
  for: n=>r('for(;0;)',n)+';',
  forof: n=>r('for(a of [])',n)+';',
  forin: n=>r('for(let a in {})',n)+';',
  label: n=>Array.from({length:n},(_, i)=>'l'+i+':').join('')+';',
  try: n=>r('try{',n)+r('}catch(e){}',n),
  catch: n=>r('try{}catch(e){',n)+r('}',n),
  finally: n=>r('try{}finally{',n)+r('}',n),
  switch: n=>r('switch(1){case 1:',n)+r('}',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
function g(n) { if (n === 0) return all(); var v, o = {}; o[Symbol.iterator] = function () { return { next: function () { v = g(n - 1); return { done: true }; } }; }; [...o]; return v; } g(118)

//// statements from 100 generators
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  block: n=>r('{',n)+r('}',n),
  if: n=>r('if(1)',n)+';',
  ifelse: n=>r('if(1);else ',n)+';',
  while: n=>r('while(0)',n)+';',
  dowhile: n=>r('do ',n)+';'+r('while(0);',n),
  for: n=>r('for(;0;)',n)+';',
  forof: n=>r('for(a of [])',n)+';',
  forin: n=>r('for(let a in {})',n)+';',
  label: n=>Array.from({length:n},(_, i)=>'l'+i+':').join('')+';',
  try: n=>r('try{',n)+r('}catch(e){}',n),
  catch: n=>r('try{}catch(e){',n)+r('}',n),
  finally: n=>r('try{}finally{',n)+r('}',n),
  switch: n=>r('switch(1){case 1:',n)+r('}',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
function g(n) { return n === 0 ? all() : (function* () { yield g(n - 1); })().next().value; } g(99)

//// functions from the top level
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  func: n=>r('(function(){',n)+r('})',n),
  funcdecl: n=>r('function f(){',n)+r('}',n),
  arrow: n=>r('a=>',n)+'1',
  arrowblock: n=>r('()=>{',n)+r('}',n),
  classfield: n=>r('class A{x=',n)+'1'+r('}',n),
  classexpr: n=>'x='+r('class{[',n)+'1'+r(']=1}',n),
  classext: n=>r('(class extends ',n)+'Object'+r('{})',n),
  method: n=>r('({a(){',n)+r('}})',n),
  clsmethod: n=>r('class A{a(){',n)+r('}}',n),
  staticblk: n=>r('class A{static{',n)+r('}}',n),
  param: n=>r('(a=',n)+'1'+r(')=>1',n),
  paramfn: n=>r('(function(a=',n)+'1'+r('){})',n),
  generator: n=>r('(function*(){yield ',n)+'1'+r('})',n),
  async: n=>r('(async()=>{await ',n)+'1'+r('})',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
all()

//// functions from 60 calls inside sort
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  func: n=>r('(function(){',n)+r('})',n),
  funcdecl: n=>r('function f(){',n)+r('}',n),
  arrow: n=>r('a=>',n)+'1',
  arrowblock: n=>r('()=>{',n)+r('}',n),
  classfield: n=>r('class A{x=',n)+'1'+r('}',n),
  classexpr: n=>'x='+r('class{[',n)+'1'+r(']=1}',n),
  classext: n=>r('(class extends ',n)+'Object'+r('{})',n),
  method: n=>r('({a(){',n)+r('}})',n),
  clsmethod: n=>r('class A{a(){',n)+r('}}',n),
  staticblk: n=>r('class A{static{',n)+r('}}',n),
  param: n=>r('(a=',n)+'1'+r(')=>1',n),
  paramfn: n=>r('(function(a=',n)+'1'+r('){})',n),
  generator: n=>r('(function*(){yield ',n)+'1'+r('})',n),
  async: n=>r('(async()=>{await ',n)+'1'+r('})',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
function g(n) { var v; if (n === 0) return all(); [2, 1].sort(function () { v = g(n - 1); return 0; }); return v; } g(59)

//// functions from 119 calls inside iterators
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  func: n=>r('(function(){',n)+r('})',n),
  funcdecl: n=>r('function f(){',n)+r('}',n),
  arrow: n=>r('a=>',n)+'1',
  arrowblock: n=>r('()=>{',n)+r('}',n),
  classfield: n=>r('class A{x=',n)+'1'+r('}',n),
  classexpr: n=>'x='+r('class{[',n)+'1'+r(']=1}',n),
  classext: n=>r('(class extends ',n)+'Object'+r('{})',n),
  method: n=>r('({a(){',n)+r('}})',n),
  clsmethod: n=>r('class A{a(){',n)+r('}}',n),
  staticblk: n=>r('class A{static{',n)+r('}}',n),
  param: n=>r('(a=',n)+'1'+r(')=>1',n),
  paramfn: n=>r('(function(a=',n)+'1'+r('){})',n),
  generator: n=>r('(function*(){yield ',n)+'1'+r('})',n),
  async: n=>r('(async()=>{await ',n)+'1'+r('})',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
function g(n) { if (n === 0) return all(); var v, o = {}; o[Symbol.iterator] = function () { return { next: function () { v = g(n - 1); return { done: true }; } }; }; [...o]; return v; } g(118)

//// functions from 100 generators
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  func: n=>r('(function(){',n)+r('})',n),
  funcdecl: n=>r('function f(){',n)+r('}',n),
  arrow: n=>r('a=>',n)+'1',
  arrowblock: n=>r('()=>{',n)+r('}',n),
  classfield: n=>r('class A{x=',n)+'1'+r('}',n),
  classexpr: n=>'x='+r('class{[',n)+'1'+r(']=1}',n),
  classext: n=>r('(class extends ',n)+'Object'+r('{})',n),
  method: n=>r('({a(){',n)+r('}})',n),
  clsmethod: n=>r('class A{a(){',n)+r('}}',n),
  staticblk: n=>r('class A{static{',n)+r('}}',n),
  param: n=>r('(a=',n)+'1'+r(')=>1',n),
  paramfn: n=>r('(function(a=',n)+'1'+r('){})',n),
  generator: n=>r('(function*(){yield ',n)+'1'+r('})',n),
  async: n=>r('(async()=>{await ',n)+'1'+r('})',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
function g(n) { return n === 0 ? all() : (function* () { yield g(n - 1); })().next().value; } g(99)

//// patterns and chains from the top level
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  arrpat: n=>'var '+r('[',n)+'a'+r(']',n)+'=1',
  objpat: n=>'var '+r('{a:',n)+'a'+r('}',n)+'=1',
  patdef: n=>'var '+r('[a=function(){var ',n)+'b'+r('}]=1',n),
  asspat: n=>r('[',n)+'a'+r(']',n)+'=1',
  assobj: n=>'('+r('{a:',n)+'a'+r('}',n)+'=1)',
  dot: n=>'a'+r('.b',n),
  chain: n=>'f'+r('()',n),
  plus: n=>'1'+r('+1',n),
  andor: n=>'1'+r('&&1',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
all()

//// patterns and chains from 60 calls inside sort
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  arrpat: n=>'var '+r('[',n)+'a'+r(']',n)+'=1',
  objpat: n=>'var '+r('{a:',n)+'a'+r('}',n)+'=1',
  patdef: n=>'var '+r('[a=function(){var ',n)+'b'+r('}]=1',n),
  asspat: n=>r('[',n)+'a'+r(']',n)+'=1',
  assobj: n=>'('+r('{a:',n)+'a'+r('}',n)+'=1)',
  dot: n=>'a'+r('.b',n),
  chain: n=>'f'+r('()',n),
  plus: n=>'1'+r('+1',n),
  andor: n=>'1'+r('&&1',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
function g(n) { var v; if (n === 0) return all(); [2, 1].sort(function () { v = g(n - 1); return 0; }); return v; } g(59)

//// patterns and chains from 119 calls inside iterators
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  arrpat: n=>'var '+r('[',n)+'a'+r(']',n)+'=1',
  objpat: n=>'var '+r('{a:',n)+'a'+r('}',n)+'=1',
  patdef: n=>'var '+r('[a=function(){var ',n)+'b'+r('}]=1',n),
  asspat: n=>r('[',n)+'a'+r(']',n)+'=1',
  assobj: n=>'('+r('{a:',n)+'a'+r('}',n)+'=1)',
  dot: n=>'a'+r('.b',n),
  chain: n=>'f'+r('()',n),
  plus: n=>'1'+r('+1',n),
  andor: n=>'1'+r('&&1',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
function g(n) { if (n === 0) return all(); var v, o = {}; o[Symbol.iterator] = function () { return { next: function () { v = g(n - 1); return { done: true }; } }; }; [...o]; return v; } g(118)

//// patterns and chains from 100 generators
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  arrpat: n=>'var '+r('[',n)+'a'+r(']',n)+'=1',
  objpat: n=>'var '+r('{a:',n)+'a'+r('}',n)+'=1',
  patdef: n=>'var '+r('[a=function(){var ',n)+'b'+r('}]=1',n),
  asspat: n=>r('[',n)+'a'+r(']',n)+'=1',
  assobj: n=>'('+r('{a:',n)+'a'+r('}',n)+'=1)',
  dot: n=>'a'+r('.b',n),
  chain: n=>'f'+r('()',n),
  plus: n=>'1'+r('+1',n),
  andor: n=>'1'+r('&&1',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
function g(n) { return n === 0 ? all() : (function* () { yield g(n - 1); })().next().value; } g(99)

//// computed keys from the top level
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  objkey: n=>'x='+r('{[',n)+'1'+r(']:1}',n),
  objmethod: n=>'x='+r('{[',n)+'1'+r('](){}}',n),
  objkeycond: n=>'x='+r('{[1?1:',n)+'1'+r(']:1}',n),
  arrobjkey: n=>'x='+r('[{[',n)+'1'+r(']:1}]',n),
  tmplobjkey: n=>'x='+r('`${{[',n)+'1'+r(']:1}}`',n),
  patkey: n=>'var '+r('{[function(){var ',n)+'b'+r('}]:a}=1',n),
  asspatkey: n=>r('({[',n)+'1'+r(']:a}=1)',n),
  objclasskey: n=>'x='+r('{[class{[',n)+'1'+r(']=1}]:1}',n),
  parkey: n=>'x='+r('function({[',n)+'1'+r(']:a}){}',n),
  agenparkey: n=>'x='+r('async function*({[',n)+'1'+r(']:a}){}',n),
  newparkey: n=>'x='+r('new function({[',n)+'1'+r(']:a}){}',n),
  binparkey: n=>'x='+r('1+function({[',n)+'1'+r(']:a}){}',n),
  parenparkey: n=>'x='+r('(function({[',n)+'1'+r(']:a}){})',n),
  restparkey: n=>'x='+r('(function(...{[',n)+'1'+r(']:a}){})',n),
  defparkey: n=>'x='+r('(function({[',n)+'1'+r(']:a}={}){})',n),
  pardefkey: n=>'x='+r('(function({a={[',n)+'1'+r(']:1}}){})',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
all()

//// computed keys from 60 calls inside sort
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  objkey: n=>'x='+r('{[',n)+'1'+r(']:1}',n),
  objmethod: n=>'x='+r('{[',n)+'1'+r('](){}}',n),
  objkeycond: n=>'x='+r('{[1?1:',n)+'1'+r(']:1}',n),
  arrobjkey: n=>'x='+r('[{[',n)+'1'+r(']:1}]',n),
  tmplobjkey: n=>'x='+r('`${{[',n)+'1'+r(']:1}}`',n),
  patkey: n=>'var '+r('{[function(){var ',n)+'b'+r('}]:a}=1',n),
  asspatkey: n=>r('({[',n)+'1'+r(']:a}=1)',n),
  objclasskey: n=>'x='+r('{[class{[',n)+'1'+r(']=1}]:1}',n),
  parkey: n=>'x='+r('function({[',n)+'1'+r(']:a}){}',n),
  agenparkey: n=>'x='+r('async function*({[',n)+'1'+r(']:a}){}',n),
  newparkey: n=>'x='+r('new function({[',n)+'1'+r(']:a}){}',n),
  binparkey: n=>'x='+r('1+function({[',n)+'1'+r(']:a}){}',n),
  parenparkey: n=>'x='+r('(function({[',n)+'1'+r(']:a}){})',n),
  restparkey: n=>'x='+r('(function(...{[',n)+'1'+r(']:a}){})',n),
  defparkey: n=>'x='+r('(function({[',n)+'1'+r(']:a}={}){})',n),
  pardefkey: n=>'x='+r('(function({a={[',n)+'1'+r(']:1}}){})',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
function g(n) { var v; if (n === 0) return all(); [2, 1].sort(function () { v = g(n - 1); return 0; }); return v; } g(59)

//// computed keys from 119 calls inside iterators
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  objkey: n=>'x='+r('{[',n)+'1'+r(']:1}',n),
  objmethod: n=>'x='+r('{[',n)+'1'+r('](){}}',n),
  objkeycond: n=>'x='+r('{[1?1:',n)+'1'+r(']:1}',n),
  arrobjkey: n=>'x='+r('[{[',n)+'1'+r(']:1}]',n),
  tmplobjkey: n=>'x='+r('`${{[',n)+'1'+r(']:1}}`',n),
  patkey: n=>'var '+r('{[function(){var ',n)+'b'+r('}]:a}=1',n),
  asspatkey: n=>r('({[',n)+'1'+r(']:a}=1)',n),
  objclasskey: n=>'x='+r('{[class{[',n)+'1'+r(']=1}]:1}',n),
  parkey: n=>'x='+r('function({[',n)+'1'+r(']:a}){}',n),
  agenparkey: n=>'x='+r('async function*({[',n)+'1'+r(']:a}){}',n),
  newparkey: n=>'x='+r('new function({[',n)+'1'+r(']:a}){}',n),
  binparkey: n=>'x='+r('1+function({[',n)+'1'+r(']:a}){}',n),
  parenparkey: n=>'x='+r('(function({[',n)+'1'+r(']:a}){})',n),
  restparkey: n=>'x='+r('(function(...{[',n)+'1'+r(']:a}){})',n),
  defparkey: n=>'x='+r('(function({[',n)+'1'+r(']:a}={}){})',n),
  pardefkey: n=>'x='+r('(function({a={[',n)+'1'+r(']:1}}){})',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
function g(n) { if (n === 0) return all(); var v, o = {}; o[Symbol.iterator] = function () { return { next: function () { v = g(n - 1); return { done: true }; } }; }; [...o]; return v; } g(118)

//// computed keys from 100 generators
var r = function (s, n) { return s.repeat(n); };
var shapes = {
  objkey: n=>'x='+r('{[',n)+'1'+r(']:1}',n),
  objmethod: n=>'x='+r('{[',n)+'1'+r('](){}}',n),
  objkeycond: n=>'x='+r('{[1?1:',n)+'1'+r(']:1}',n),
  arrobjkey: n=>'x='+r('[{[',n)+'1'+r(']:1}]',n),
  tmplobjkey: n=>'x='+r('`${{[',n)+'1'+r(']:1}}`',n),
  patkey: n=>'var '+r('{[function(){var ',n)+'b'+r('}]:a}=1',n),
  asspatkey: n=>r('({[',n)+'1'+r(']:a}=1)',n),
  objclasskey: n=>'x='+r('{[class{[',n)+'1'+r(']=1}]:1}',n),
  parkey: n=>'x='+r('function({[',n)+'1'+r(']:a}){}',n),
  agenparkey: n=>'x='+r('async function*({[',n)+'1'+r(']:a}){}',n),
  newparkey: n=>'x='+r('new function({[',n)+'1'+r(']:a}){}',n),
  binparkey: n=>'x='+r('1+function({[',n)+'1'+r(']:a}){}',n),
  parenparkey: n=>'x='+r('(function({[',n)+'1'+r(']:a}){})',n),
  restparkey: n=>'x='+r('(function(...{[',n)+'1'+r(']:a}){})',n),
  defparkey: n=>'x='+r('(function({[',n)+'1'+r(']:a}={}){})',n),
  pardefkey: n=>'x='+r('(function({a={[',n)+'1'+r(']:1}}){})',n)
};
function attempt(text) {
  try { Function(text); return 'ok'; } catch (e) { return e.name === 'RangeError' ? 'deep' : e.name + ': ' + e.message; }
}
function limit(shape) {
  var lo = 1, hi = 4096;
  while (hi - lo > 1) { var m = (lo + hi) >> 1; if (attempt(shape(m)) === 'ok') lo = m; else hi = m; }
  return lo + ' ' + attempt(shape(lo - 1)) + ' ' + attempt(shape(lo)) + ' ' + attempt(shape(lo + 1));
}
function all() { return Object.keys(shapes).map(function (k) { return k + ' ' + limit(shapes[k]); }).join('; '); }
function g(n) { return n === 0 ? all() : (function* () { yield g(n - 1); })().next().value; } g(99)

//// a call of a bound function counts
var deepest = 0;
function d(n) { deepest = n; return d.bind(null, n + 1)(); }
try { d(0); } catch (e) { deepest + ' ' + e.name + ': ' + e.message; }

//// native calls of different kinds
var out = [];
function count(f) { var n = 0; try { (function go() { n++; f(go); })(); } catch (e) { out.push(n + ' ' + e.name); } }
count(function (go) { [1].map(go); });
count(function (go) { new Proxy({}, { get: go }).x; });
count(function (go) { new Proxy(go, {})(); });
count(function (go) { String({ toString: go }); });
count(function (go) { JSON.stringify({ toJSON: go }); });
count(function (go) { JSON.parse('[1]', go); });
count(function (go) { 'a'.replace(/a/, go); });
count(function (go) { Function('f', 'f()')(go); });
count(function (go) { Function('f', '[1].map(f)')(go); });
out.join('; ')

//// recursion of different kinds stacked on each other
var out = [];
function count(f) { var n = 0; try { (function go() { n++; f(go); })(); } catch (e) { out.push(n + ' ' + e.name); } }
function nest(v, n) { for (var i = 0; i < n; i++) v = [v]; return v; }
function proxies(v, n) { for (var i = 0; i < n; i++) v = new Proxy(v, {}); return v; }
count(function (go) { JSON.stringify(nest({ toJSON: go }, 500)); });
count(function (go) { proxies({ get x() { return go(); } }, 390).x; });
count(function (go) { proxies({ set x(v) { go(); } }, 190).x = 1; });
count(function (go) { JSON.parse('['.repeat(500) + ']'.repeat(500), go); });
count(function (go) { nest(new Proxy([], { get: function (t, k) { if (k === 'length') go(); return t[k]; } }), 99).flat(Infinity); });
count(function (go) { nest({ toJSON: function () { return proxies({ get x() { return go(); } }, 200).x; } }, 1).map(function (o) { return JSON.stringify(nest(o, 200)); }); });
out.join('; ')

//// patterns and JSON from inside other recursion
var out = [];
function limit(f) { var lo = 0, hi = 2048; while (hi - lo > 1) { var m = (lo + hi) >> 1; try { f(m); lo = m; } catch (e) { hi = m; } } return lo; }
function all() {
  return [
    function (n) { RegExp('('.repeat(n) + 'a' + ')'.repeat(n)).test('a'); },
    function (n) { RegExp('(?='.repeat(n) + 'a' + ')'.repeat(n)).test('a'); },
    function (n) { RegExp('['.repeat(n) + 'a' + ']'.repeat(n), 'v').test('a'); },
    function (n) { Function('/' + '(?:'.repeat(n) + 'a' + ')'.repeat(n) + '/'); },
    function (n) { Function('('.repeat(80) + '/' + '(?:'.repeat(n) + 'a' + ')'.repeat(n) + '/' + ')'.repeat(80)); },
    function (n) { JSON.parse('['.repeat(n) + ']'.repeat(n)); },
    function (n) { JSON.parse('{"a":'.repeat(n) + '1' + '}'.repeat(n)); },
    function (n) { JSON.stringify(JSON.parse('['.repeat(n) + ']'.repeat(n))); }
  ].map(limit).join(' ');
}
function g(n) { if (n === 0) { out.push(all()); return; } [1].forEach(function () { g(n - 1); }); }
g(0); g(60); g(100); g(119);
out.join('; ')

//// the script itself: paren 309
(((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((1)))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))

//// the script itself: paren 310
((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((1))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))

//// the script itself: paren 311
(((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((((1)))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))

//// the script itself: call 330
f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(1))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))

//// the script itself: call 331
f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(1)))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))

//// the script itself: call 332
f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(f(1))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))))

//// the script itself: func 107
(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})

//// the script itself: func 108
(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})

//// the script itself: func 109
(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){(function(){})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})})

//// the script itself: block 607
{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}

//// the script itself: block 608
{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}

//// the script itself: block 609
{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}

//// the script itself: try 455
try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}

//// the script itself: try 456
try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}

//// the script itself: try 457
try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{try{}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}}catch(e){}

//// the script itself: classexpr 219
x=class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[1]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}

//// the script itself: classexpr 220
x=class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[1]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}

//// the script itself: classexpr 221
x=class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[class{[1]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}]=1}

//// the script itself: assobj 258
({a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:a}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}=1)

//// the script itself: assobj 259
({a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:a}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}=1)

//// the script itself: assobj 260
({a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:{a:a}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}=1)

//// the script itself: paramfn 123
(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=1){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})

//// the script itself: paramfn 124
(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=1){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})

//// the script itself: paramfn 125
(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=(function(a=1){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})){})

//// the script itself: parkey 156
x=function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[1]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}

//// the script itself: parkey 157
x=function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[1]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}

//// the script itself: parkey 158
x=function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[function({[1]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}]:a}){}
