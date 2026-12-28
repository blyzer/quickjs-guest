import { add, programs, S } from "../define.mjs";
import { bytesOf } from "../guest.mjs";

// hostCall
programs("hostCall arguments", "the first argument is String(it), the second JSON; {} when absent or not JSON; more are ignored", [
  ["none", "hostCall(); 0"],
  ["one", "hostCall('a.b'); 0"],
  ["two", "hostCall('r', { x: [1, 'é'] }); 0"],
  ["three", "hostCall('r', 1, 2); 0"],
  ["undefined", "hostCall('r', undefined); 0"],
  ["null", "hostCall('r', null); 0"],
  ["string", "hostCall('r', 's'); 0"],
  ["NaN", "hostCall('r', NaN); 0"],
  ["function", "hostCall('r', function () {}); 0"],
  ["symbol", "hostCall('r', Symbol('s')); 0"],
  ["toJSON", "hostCall('r', { toJSON() { return [1] } }); 0"],
  ["lone surrogate", S`hostCall('r', "\ud800"); 0`],
  ["reference undefined", "hostCall(undefined); 0"],
  ["reference object", "hostCall({ toString() { return 'obj' } }); 0"],
  ["reference with NUL", S`hostCall("a\0b"); 0`],
  ["reference emoji", "hostCall('😀'); 0"],
]);
programs("hostCall throws", "arguments that JSON.stringify throws for: hostCall throws at once, the host is not called; e is a plain Error", [
  ["BigInt", "try { hostCall('r', 1n) } catch (e) { [e.name, e.constructor === Error, e.message.split('\\n')[0]] }"],
  ["cyclic", "var c = {}; c.c = c; try { hostCall('r', c) } catch (e) { [e.name, e.message.split('\\n')[0]] }"],
  ["getter throws", "try { hostCall('r', { get a() { throw new RangeError('own words') } }) } catch (e) { [e.name, e.message.split('\\n')[0]] }"],
  ["getter throws a string", "try { hostCall('r', { get a() { throw 'text' } }) } catch (e) { [e.name, e.message] }"],
  ["getter throws undefined", "try { hostCall('r', { get a() { throw undefined } }) } catch (e) { [e.name, e.message] }"],
]);
add("hostCall/order of effects", "the reference is read before the arguments, both before the host is called; ids count from 0 per session, in call order", (t) => {
  const g = t.guest();
  g.run("hostCall({ toString() { hostCall('inner'); print('ref'); return 'outer' } }, { get a() { print('arg'); return 1 } }); hostCall('next'); 0");
  g.eval("hostCall('later program'); 0");
});
add("hostCall/order against jobs", "hostCall reaches the host at once; its continuation is a job", (t) => {
  const g = t.guest();
  g.eval("Promise.resolve().then(function () { print('job') }); var p = hostCall('a'); p.then(function (v) { print('answer', v) }); print('sync'); p");
  g.settle(0, 1, "1");
  g.poll();
  g.poll();
});
add("hostCall/the result is a promise", "an ordinary Promise of the session, whatever the script did to the global Promise", (t) => {
  const g = t.guest();
  g.eval("var P = Promise; var p = hostCall('a'); [p instanceof Promise, Object.getPrototypeOf(p) === Promise.prototype, typeof p.then, Object.keys(p).length]");
  g.eval("Promise = null; hostCall('b') instanceof P");
});
add("hostCall/as the value", "a program that ends in hostCall is pending", (t) => {
  const g = t.guest();
  g.eval("hostCall('a')");
  g.poll();
  g.settle(0, 1, '{"r":[1]}');
  g.poll();
});
add("hostCall/many at once", "answers in any order; continuations run in the order of the answers", (t) => {
  const g = t.guest();
  g.eval("var log = []; Promise.all([1, 2, 3].map(function (i) { return hostCall('c' + i).then(function (v) { log.push(i); return v }) })).then(function (v) { return [log, v] })");
  g.settle(2, 1, "30");
  g.settle(0, 1, "10");
  g.settle(1, 1, "20");
  g.poll();
});

// qg_settle
const WAIT = "hostCall('w').then(function (v) { return ['ok', typeof v, v] }, function (e) { return ['no', e.name, e.message.split('\\n')[0], 'cause' in e, e.cause, e instanceof Error, Object.getOwnPropertyDescriptor(e, 'cause')] })";
const settles = (group, note, list) => {
  for (const [label, ...args] of list) {
    add(`${group}/${label}`, note, (t) => {
      const g = t.guest();
      g.raw.eval(WAIT);
      g.take();
      g.settle(0, ...args);
      g.poll();
    });
  }
};
settles("settle", "0 undefined, 1 JSON value, 2 Error(message), 3 Error with cause from JSON; answer 0", [
  ["kind 0", 0],
  ["kind 0 ignores the payload", 0, "5"],
  ["kind 1 object", 1, '{"a":[1,"\\u00e9"]}'],
  ["kind 1 with a then key", 1, '{"then":1}'],
  ["kind 1 with __proto__", 1, '{"__proto__":{"x":1}}'],
  ["kind 1 spaces", 1, " 1 "],
  ["kind 2", 2, "went wrong"],
  ["kind 2 empty", 2, null],
  ["kind 2 ignores the extra", 2, "m", '{"a":1}'],
  ["kind 2 bad UTF-8", 2, [0x61, 0xff, 0x62]],
  ["kind 2 NUL", 2, "a\0b"],
  ["kind 3", 3, "went wrong", '{"code":7}'],
  ["kind 3 null cause", 3, "m", "null"],
  ["kind 4", 4, "m"],
  ["kind -1", -1, "m"],
]);
settles("settle, bad JSON", "kind 1 rejects with an Error that tells of the SyntaxError; kind 3 drops the cause; settle still gives 0", [
  ["kind 1 text", 1, "{oops"],
  ["kind 1 empty", 1, null],
  ["kind 1 trailing", 1, "1 2"],
  ["kind 1 NUL", 1, "1\0"],
  ["kind 1 not strict JSON", 1, "{'a':1}"],
  ["kind 1 comma", 1, "[1,]"],
  ["kind 1 bad UTF-8", 1, [0x22, 0xff, 0x22]],
  ["kind 1 lone surrogate escape", 1, '"\\ud800"'],
  ["kind 3 bad cause", 3, "m", "{oops"],
  ["kind 3 no cause", 3, "m", null],
]);
add("settle/error text of kind 2", "Error: and the message; the Error settle made has no stack", (t) => {
  const g = t.guest();
  g.eval("(async function f() { await hostCall('w') })()", { file: "f.js" });
  g.settle(0, 2, "refused");
  g.poll();
});
add("settle/second time and unknown id", "both give 0 and do nothing", (t) => {
  const g = t.guest();
  g.eval("hostCall('w')");
  g.settle(5, 1, "9");
  g.settle(0xffffffff, 1, "9");
  g.settle(0, 1, "1");
  g.settle(0, 1, "2");
  g.settle(0, 2, "late");
  g.poll();
});
add("settle/continuations wait for a poll", "qg_settle runs no jobs", (t) => {
  const g = t.guest();
  g.eval("hostCall('w').then(function () { print('continued') })");
  g.settle(0, 0);
  g.poll();
});
add("settle/before the first poll", "a settle needs no poll before it", (t) => {
  const g = t.guest();
  g.eval("(async function () { return [await hostCall('a'), 2] })()");
  g.settle(0, 1, "1");
  g.poll();
});
add("settle/after the program ended", "its jobs stay queued: qg_poll of an ended program runs nothing, the next program's end does", (t) => {
  const g = t.guest();
  g.eval("hostCall('w').then(function (v) { print('continued', v) }); 'ended'");
  g.settle(0, 1, "4");
  g.poll();
  g.eval("print('next'); 'next'");
});
add("settle/of an earlier program", "ids stay valid across programs, until answered or the session is freed", (t) => {
  const g = t.guest();
  g.eval("var got = 'none'; hostCall('w').then(function (v) { got = v }); 0");
  g.eval("got");
  g.settle(0, 1, '"yes"');
  g.eval("got");
  g.eval("got");
});
add("settle/of a program that threw", "its host calls can still be answered", (t) => {
  const g = t.guest();
  g.eval("var log = []; hostCall('w').then(function (v) { log.push(v) }); throw 'own'");
  g.settle(0, 1, "5");
  g.eval("1 + 1");
  g.eval("log");
});
// What a stopped program wanted to do with an answer is not the next program's to do.
for (const [label, then] of [["", ""], [", a continuation that never ends", "for (;;) {}"]]) {
  add(`settle/after a step limit${label}`, "gives 0 and does nothing; the next program is not touched", (t) => {
    const g = t.guest({ steps: 50000 });
    g.eval(`var log = []; hostCall('w').then(function () { log.push('went on'); ${then} }); for (;;) {}`);
    g.settle(0, 1, "1");
    g.eval("1 + 1");
    g.eval("log");
    g.eval("log");
  });
}
add("settle/after a step limit in a job of a waiting program", "gives 0 and does nothing", (t) => {
  const g = t.guest({ steps: 50000 });
  g.eval("var log = []; (async function () { await hostCall('w'); log.push('went on') })(); (async function () { await 1; for (;;) {} })()");
  g.poll();
  g.settle(0);
  g.poll();
  g.eval("1 + 1");
  g.eval("log");
});
add("settle/a limit met inside it", "a getter runs while the value is taken over; the ended program keeps its result, and the next one runs", (t) => {
  const g = t.guest({ steps: 50000 });
  g.eval("Object.defineProperty(Object.prototype, 'then', { configurable: true, get() { for (;;) {} } }); hostCall('w'); 'x'.repeat(1000).length");
  g.settle(0, 1, "{}");
  g.poll();
  g.eval("delete Object.prototype.then");
  g.eval("1 + 1");
});

// hostSync
const syncs = (group, note, list) => {
  for (const [label, src, onSync] of list) add(`${group}/${label}`, note, (t) => t.guest({ onSync }).run(src));
};
syncs("hostSync", "a size query with capacity 0 and pointer 0, then one write; both arguments are String(it), absent is empty", [
  ["none", "hostSync()"],
  ["one", "hostSync('op')"],
  ["two", "hostSync('op', 'arg')"],
  ["three", "hostSync('op', 'arg', 'x')"],
  ["not strings", "hostSync(1, { a: 1 })"],
  ["undefined", "hostSync(undefined, undefined)"],
  ["null", "hostSync('op', null)"],
  ["order", "hostSync({ toString() { print('op'); return 'o' } }, { toString() { print('arg'); return 'a' } })"],
  ["NUL", S`hostSync("a\0b", "c\0d")`],
  ["UTF-8", "hostSync('é😀', 'ü')"],
  ["result type", "typeof hostSync('x')"],
]);
const text = (first, second) => (_g, cap) => (cap === 0 ? first : typeof second === "number" ? second : bytesOf(second));
syncs("hostSync answer", "size <= 0 gives '' with no second call; the second answer is cut to the first, negative gives ''", [
  ["size 0", "hostSync('x')", text(0, 0)],
  ["size -1", "hostSync('x')", text(-1, 0)],
  ["second shorter", "hostSync('x')", text(5, bytesOf("abc"))],
  ["second zero", "hostSync('x')", text(5, 0)],
  ["second negative", "hostSync('x')", text(5, -1)],
  ["second longer is cut", "hostSync('x')", text(3, bytesOf("abcdef"))],
  ["bytes not written are NUL", "hostSync('x')", text(3, 3)],
  ["NUL", "hostSync('x').length", text(3, bytesOf("a\0b"))],
  ["emoji", "var s = hostSync('x'); [s, s.length]", text(4, bytesOf("😀"))],
  ["byte order mark is kept", "hostSync('x').charCodeAt(0)", text(4, bytesOf("\ufeffa"))],
  ["100,000 bytes", "hostSync('x').length", text(100000, bytesOf("y".repeat(100000)))],
]);
add("hostSync/answer over the heap cap", "status 2 with 'out of memory', which cannot be caught; the session goes on", (t) => {
  const g = t.guest({ heap: 2 << 20, onSync: (_g, cap, op) => (op === "big" ? (cap === 0 ? 4 << 20 : new Uint8Array(4 << 20).fill(120)) : undefined) });
  g.eval("var r; try { r = hostSync('big').length } catch (e) { r = String(e) } r");
  g.eval("hostSync('small')");
});

// print
programs("print", "one line per call: strings as they are, undefined, else JSON, else String(value); joined by one space", [
  ["none", "print()"],
  ["strings", "print('a', '', 'b\\n')"],
  ["empty", "print('')"],
  ["numbers", "print(1, -0, 1.5, 1e21)"],
  ["NaN and Infinity are null", "print(NaN, 1 / 0)"],
  ["undefined and null", "print(undefined, null, true)"],
  ["BigInt", "print(10n)"],
  ["function", "print(function f(a) { return a })"],
  ["builtin function", "print(Math.max)"],
  ["object", "print({ a: [1, 'x'], b: undefined })"],
  ["nested string", "print(['q\"'])"],
  ["toJSON", "print({ toJSON() { return 'j' } })"],
  ["toJSON undefined", "print({ toJSON() {}, toString() { return 's' } })"],
  ["Date", "print(new Date(0))"],
  ["wrapper", "print(new String('w'))"],
  ["Map", "print(new Map([[1, 2]]))"],
  ["promise", "print(Promise.resolve(1))"],
  ["cyclic", "var c = {}; c.c = c; print(c)"],
  ["array holding BigInt", "print([1n, 2])"],
  ["toJSON throws", "print({ toJSON() { throw 1 }, toString() { return 'fallback' } })"],
  ["NUL", S`print("a\0b")`],
  ["emoji", "print('😀é')"],
  ["order", "print({ toJSON() { print('inner'); return 1 } }, 2)"],
  ["returns undefined", "typeof print('x')"],
  ["in a job", "Promise.resolve().then(function () { print('job') }); print('sync')"],
]);

// The host functions as objects, and what else a script finds
programs("host functions", "writable, enumerable and configurable properties of the global object", [
  ["descriptors", "['hostCall', 'hostSync', 'print'].map(function (n) { var d = Object.getOwnPropertyDescriptor(globalThis, n); return [n, d.writable, d.enumerable, d.configurable, typeof d.value] })"],
  ["enumerable globals", "Object.keys(globalThis)"],
  ["name and length", "[hostCall, hostSync, print].map(function (f) { return [f.name, f.length] })"],
  ["shape", "[hostCall, hostSync, print].map(function (f) { return [Object.getPrototypeOf(f) === Function.prototype, 'prototype' in f, Object.getOwnPropertyNames(f).sort().join()] })"],
  ["delete", "var kept = print; var d = delete globalThis.print; kept('kept'); [d, typeof print]"],
  ["replace", "var h = hostSync; hostSync = function (x) { return 'mine ' + h(x) }; hostSync('a')"],
  ["var of the same name keeps it", "var print; typeof print"],
  ["let of the same name", "let print = 5; print"],
  ["const of the same name", "const hostCall = 6; hostCall"],
  ["this is not used", "[hostSync.call(null, 'a'), hostSync.apply(5, ['b']), hostSync.bind({}, 'c')()]"],
  ["not a constructor", "[hostCall, hostSync, print].map(function (f) { try { new f('x'); return 'made' } catch (e) { return e.name } })"],
  ["the same each time", "globalThis.print === print"],
]);
programs("globals", "the names a script finds", [
  ["not provided", "['console', 'setTimeout', 'setInterval', 'fetch', 'require', 'process', 'module', 'std', 'os', 'scriptArgs', 'TextEncoder', 'URL', 'WebAssembly', 'structuredClone', 'crypto', 'window', 'self', 'gc'].filter(function (n) { return n in globalThis })"],
  ["beyond the language", "['DOMException', 'InternalError', 'SharedArrayBuffer'].filter(function (n) { return n in globalThis }).concat('captureStackTrace' in Error ? 'Error.captureStackTrace' : [])"],
  ["descriptors", "['queueMicrotask', 'performance', 'atob', 'btoa'].map(function (n) { var d = Object.getOwnPropertyDescriptor(globalThis, n); return [n, d.writable, d.enumerable, d.configurable, typeof d.value] })"],
  ["name and length", "[queueMicrotask, performance.now, atob, btoa].map(function (f) { return [f.name, f.length] })"],
  ["queueMicrotask", "queueMicrotask(function () { print('one') }); Promise.resolve().then(function () { print('two') }); print('sync'); 1"],
  ["queueMicrotask of no function", "try { queueMicrotask(1) } catch (e) { e.name }"],
  ["btoa and atob", S`[btoa("a\xffb"), atob("Yf9i").charCodeAt(1), btoa(""), atob(" Y Q == ")]`],
  ["btoa and atob refuse", S`[["btoa", "\u0100"], ["atob", "*"]].map(function (c) { try { globalThis[c[0]](c[1]) } catch (e) { return [e.name, e instanceof Error] } })`],
]);
programs("environment", "UTC, the host's clock, and no module loader", [
  ["Date.now", "Date.now()"],
  ["time zone", "[new Date().getTimezoneOffset(), new Date(2020, 0, 1).toISOString(), String(new Date(0))]"],
  ["dynamic import rejects", "import('x').then(function () { return 'loaded' }, function (e) { return ['rejected', e.name] })"],
  ["eval and Function work", "[eval('1 + 1'), new Function('a', 'return a * 2')(4)]"],
]);
add("environment/clock", "Date and performance.now ask the host each time, in the middle of a program too", (t) => {
  const g = t.guest();
  g.eval("var from = performance.now(); [Date.now(), +new Date(), new Date().toISOString(), Date()]");
  g.now += 5e6;
  g.eval("[Date.now(), performance.now() - from]");
  const h = t.guest({ onClock: (h) => (h.now += 1000) });
  h.eval("var from = Date.now(); while (Date.now() - from < 50) {} 'moved'");
  h.eval("from = +new Date(); while (new Date() - from < 50) {} 'moved'");
  h.eval("from = performance.now(); while (performance.now() - from < 50) {} 'moved'");
});
add("environment/Math.random", "other numbers in each session and at another time; the same ones when both are equal", (t) => {
  const first = (g, s) => {
    g.raw.eval("Math.random()", { s });
    return g.text(s);
  };
  const g = t.guest();
  const one = first(g, g.s);
  t.line("another session", one !== first(g, g.wasm.qg_session_new(8 << 20)), "-", "", "");
  const later = t.guest({ onClock: () => 1_800_000_000_000_000 });
  t.line("another time", one !== first(later, later.s), "-", "", "");
  const same = t.guest();
  t.line("the same again", one === first(same, same.s), "-", "", "");
});

// qg_set_json, qg_set_f64
const HOW = "(function () { var d = Object.getOwnPropertyDescriptor(globalThis, 'v'); return d ? [d.value, d.writable, d.enumerable, d.configurable] : null })()";
add("set/new name", "an ordinary enumerable global property; scripts may write, delete and shadow it", (t) => {
  const g = t.guest();
  g.json("v", '{"a":[1,null,"\\u00e9"]}');
  g.eval(HOW);
  g.f64("v", 1.5);
  g.eval(HOW);
  g.eval("v = 2; delete globalThis.v");
  g.json("v", "3");
  g.eval("let v = 4; v");
  g.eval("[v, globalThis.v]");
});
add("set/numbers", "set_f64 keeps NaN, infinities and -0", (t) => {
  const g = t.guest();
  g.f64("a", NaN); g.f64("b", -Infinity); g.f64("c", -0); g.f64("d", 7);
  g.eval("[String(a), String(b), 1 / c === -Infinity, d, Object.is(d, 7)]");
});
add("set/let of the same name", "the let stays, as for an assignment to globalThis.v; the property appears behind it", (t) => {
  const g = t.guest();
  g.eval("let v = 'let'; 0");
  g.json("v", '"host"');
  g.f64("v", 9);
  g.eval("[v, globalThis.v]");
});
add("set/var and function of the same name", "are overwritten", (t) => {
  const g = t.guest();
  g.eval("var v = 1; function f() {}");
  g.json("v", "2"); g.json("f", "3");
  g.eval("[v, f]");
});
add("set/names", "any text is a name; the empty one too", (t) => {
  const g = t.guest();
  for (const name of ["", "a.b", "a b", "0", "é😀"]) g.json(name, "1");
  g.eval("[globalThis[''], globalThis['a.b'], globalThis['a b'], globalThis[0], globalThis['é😀']]");
});
add("set/name with a NUL", "refused with -1; after qg_set_json the result says why", (t) => {
  const g = t.guest();
  g.eval("5");
  g.f64("a\0b", 1);
  g.json("a\0b", "1");
  g.poll();
  g.eval("6");
});
add("set/bad JSON", "refused with -1 and the SyntaxError as the result; the name keeps its value", (t) => {
  const g = t.guest();
  g.json("v", "1");
  for (const bad of ["{oops", "", "1 2", "[1,]", "'x'", "NaN", "undefined"]) g.json("v", bad);
  g.poll();
  g.eval("v");
});
add("set/while a program waits", "allowed; the program sees the value when it goes on", (t) => {
  const g = t.guest();
  g.eval("(async function () { await hostCall('w'); return v })()");
  g.json("v", "[7]");
  g.f64("u", 1);
  g.settle(0, 0);
  g.poll();
});
add("set/null pointers", "an empty name, and empty JSON, which is an error", (t) => {
  const g = t.guest();
  t.line("f64", g.wasm.qg_set_f64(g.s, 0, 0, 3), g.kind(), g.text(), g.take());
  g.eval("globalThis['']");
  g.json(null, null);
});
