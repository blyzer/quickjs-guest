import { add, programs, S } from "../define.mjs";

programs("result", "the result is the completion value as JSON.stringify gives it; kind undefined and no text when it gives undefined", [
  ["nothing", ""],
  ["undefined", "undefined"],
  ["null", "null"],
  ["true", "true"],
  ["number", "1.5"],
  ["negative zero", "-0"],
  ["large number", "1e21"],
  ["NaN", "NaN"],
  ["Infinity", "-1/0"],
  ["string", S`"a\"\\\n\u0001\u007fé\u2028😀"`],
  ["empty string", "''"],
  ["function", "(function f() {})"],
  ["function declaration", "function f() {}"],
  ["symbol", "Symbol('x')"],
  ["class", "class A {}; A"],
  ["array of what JSON drops", "[undefined, function () {}, Symbol('s'), NaN, , 1]"],
  ["object with what JSON drops", "({ a: undefined, b: function () {}, c: Symbol('s'), d: NaN, e: 1, [Symbol('k')]: 2 })"],
  ["key order", "({ b: 1, 2: 0, a: 2, 1: 0, ['é']: 3 })"],
  ["Date", "new Date(0)"],
  ["invalid Date", "new Date(NaN)"],
  ["RegExp", "/x/g"],
  ["Map", "new Map([[1, 2]])"],
  ["Error object", "new Error('m')"],
  ["wrappers", "[new Number(3), new String('s'), new Boolean(false), Object(Symbol('q'))]"],
  ["typed array", "new Uint8Array([1, 2])"],
  ["Proxy of an array", "new Proxy([1, 2], {})"],
  ["toJSON", "({ toJSON(k) { return ['key', k] } })"],
  ["toJSON undefined", "({ toJSON() {} })"],
  ["toJSON on a prototype", "BigInt.prototype.toJSON = function () { return 'big ' + this }; [5n]"],
  ["toJSON is not asked of a number", "Number.prototype.toJSON = function () { return 'n' }; 5"],
  ["getter", "({ get a() { return 7 } })"],
  ["replaced JSON.stringify is not used", "JSON.stringify = function () { return 'mine' }; ({ a: 1 })"],
  ["statement value", "if (true) { 5 }"],
  ["loop value", "for (var i = 0; i < 3; i++) i * 2"],
  ["let gives nothing", "let a = 1"],
  ["var after a value", "6; var b = 2"],
  ["try value", "try { 1 } finally { 2 }"],
  ["this is the global object", "this === globalThis"],
  ["sloppy mode", "(function () { return this === globalThis })()"],
  ["lone surrogate", S`"a\ud800b"`],
  ["lone surrogate key", S`({ "\udc00": "\ud83d" })`],
  ["surrogate pair in halves", S`"\ud83d" + "\ude00"`],
  ["NUL", S`"a\0b"`],
  ["jobs run after the value is taken", "var o = { a: 1 }; Promise.resolve().then(function () { o.a = 2 }); o"],
]);
programs("result fails", "a value that JSON.stringify throws for makes the program fail with that error; no kind of its own", [
  ["BigInt", "10n"],
  ["BigInt inside", "({ a: [1n] })"],
  ["cyclic", "var c = {}; c.c = c; c"],
  ["cyclic array", "var c = []; c.push({ c }); c"],
  ["toJSON throws", "({ toJSON() { throw new RangeError('own words') } })"],
  ["getter throws a string", "({ get a() { throw 'bad' } })"],
  ["revoked Proxy", "var r = Proxy.revocable({}, {}); r.revoke(); r.proxy"],
]);
programs("promise", "a promise as value is pending until polled, then its value or reason is the result", [
  ["resolved", "Promise.resolve({ a: 1 })"],
  ["resolved with nothing", "Promise.resolve()"],
  ["resolved with a function", "Promise.resolve(function () {})"],
  ["async function call", "(async function () { await null; return 'late' })()"],
  ["async function itself", "(async function () {})"],
  ["never settled", "new Promise(function () {})"],
  ["of a promise", "Promise.resolve(Promise.resolve(3))"],
  ["resolved with a thenable", "new Promise(function (r) { r({ then(f) { f(8) } }) })"],
  ["subclass", "class P extends Promise {}; P.resolve(4)"],
  ["array of promises", "[Promise.resolve(1)]"],
  ["thenable is not a promise", "({ then(f) { f(5) } })"],
  ["thenable with data", "({ then(f) { f(5) }, a: 1 })"],
  ["Proxy of a promise", "new Proxy(Promise.resolve(1), {})"],
  ["value is read after all jobs", "var o = { a: 1 }; var p = Promise.resolve(o); p.then(function () { return 1 }).then(function () { o.a = 2 }); p"],
  ["generator", "(function* () { yield 1 })()"],
  ["replaced then is not called", "var p = Promise.resolve(1); p.then = function () { print('mine') }; p"],
  ["unhandled rejection of another promise is silent", "Promise.reject(new Error('lost')); 5"],
]);
programs("promise rejects", "the reason becomes the text as for a thrown value", [
  ["Error", "(async function () { throw new Error('boom') })()"],
  ["string", "Promise.reject('plain')"],
  ["empty string", "Promise.reject('')"],
  ["undefined", "Promise.reject()"],
  ["null", "Promise.reject(null)"],
  ["object", "Promise.reject({ code: 5 })"],
  ["value that is not JSON", "Promise.resolve(1n)"],
]);

// Errors
programs("error text", "String(value) first; for an Error a newline and the stack follow", [
  ["string", "throw 'plain text'"],
  ["empty string", "throw ''"],
  ["number", "throw 42"],
  ["undefined", "throw undefined"],
  ["null", "throw null"],
  ["object", "throw { a: 1 }"],
  ["array", "throw [1, [2, 3]]"],
  ["BigInt", "throw 7n"],
  ["symbol", "throw Symbol('s')"],
  ["function", "throw function f() { }"],
  ["object with toString", "throw { toString() { return 'mine' } }"],
  ["object with toString that throws", "throw { toString() { throw new Error('inner') } }"],
  ["object without a prototype", "throw Object.create(null)"],
  ["object with a stack", "throw { toString() { return 'text' }, stack: 'my stack' }"],
  ["stack that has the text", "throw { toString() { return 'text' }, stack: 'text: my stack' }"],
  ["stack with an empty text", "throw { toString() { return '' }, stack: 'only stack' }"],
  ["stack that is no string", "throw { toString() { return 'text' }, stack: 5 }"],
  ["stack getter that throws", "throw { toString() { return 'text' }, get stack() { throw 1 } }"],
  ["text that ends in a newline", "throw { toString() { return 'text\\n' }, stack: 'my stack' }"],
  ["NUL", S`throw "x\0z"`],
]);
add("error text/place", "the text of an uncaught error names the file and the line", (t) => {
  const g = t.guest();
  for (const [label, src, place] of [
    ["thrown", "function deep() {\n  throw new Error('m')\n}\ndeep()", "f.js:2"],
    ["thrown by the engine", "\n\nnull.x", "f.js:3"],
    ["syntax", "var a = 1;\nvar b = ;\n", "f.js:2"],
  ]) {
    const status = g.raw.eval(src, { file: "f.js" });
    t.line(label, status, g.kind(), `${place}: ${g.text().includes(place)}`, "");
  }
});
add("syntax error/nothing runs", "a program with a syntax error has no effect at all", (t) => {
  const g = t.guest();
  g.eval("print('ran'); var made = 1; 1 +");
  g.eval("typeof made");
});

// Source and names
programs("source", "source is UTF-8 of the given length; a lone surrogate in WTF-8 bytes", [
  ["byte order mark", "\ufeff7"],
  ["hashbang", "#!/usr/bin/env x\n8"],
  ["HTML comment", "<!-- x\n9"],
  ["non-ASCII name", "var ñandú = 1; ñandú"],
  ["emoji in a string", "'😀'.length"],
  ["NUL in a string", "'a\0b'.length"],
  ["NUL in a comment", "/* \0 */ 5"],
  ["CRLF", "1\r\n+ 2"],
]);
add("source/null pointer", "pointer 0 with any length is an empty program", (t) => {
  const g = t.guest();
  g.log("eval(0, 0)", g.wasm.qg_eval(g.s, 0, 0, 0, 0));
  g.log("eval(0, 10)", g.wasm.qg_eval(g.s, 0, 10, 0, 10));
});
add("source/bytes after the length are not read", "no terminator is needed", (t) => {
  const g = t.guest();
  g.bytes("1 + 23456", (p) => g.log("eval, 5 bytes", g.wasm.qg_eval(g.s, p, 5, 0, 0)));
});
