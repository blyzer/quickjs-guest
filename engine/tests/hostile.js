// Calls random built-ins and operators with operands that run script wherever they are touched: getters,
// proxies with traps that come from getters, bound functions, iterators and conversions, each of which gives
// something that nothing else holds. tests/gc_roots.rs runs this with a collection at every instruction and
// puts a number for SEED. What the calls return or throw does not matter.
var state = SEED;
function rnd(n) {
  state = (state * 1103515245 + 12345) % 2147483648;
  return Math.floor(state / 65536) % n;
}
var burn = () => { for (let i = 0; i < 4; i++) ({ i }) };
var traps = ['get', 'set', 'has', 'deleteProperty', 'defineProperty', 'getOwnPropertyDescriptor', 'ownKeys',
  'getPrototypeOf', 'setPrototypeOf', 'apply', 'construct', 'isExtensible', 'preventExtensions'];

function plain() {
  switch (rnd(12)) {
    case 0: return 's' + rnd(9);
    case 1: return { v: rnd(9) };
    case 2: return [{ a: 1 }, 'x' + rnd(5), rnd(4)];
    case 3: return undefined;
    case 4: return null;
    case 5: return -1;
    case 6: return rnd(3) + 0.5;
    case 7: return Symbol.iterator;
    case 8: return function () { burn(); return hostile(1) };
    case 9: return BigInt(rnd(5));
    default: return rnd(5);
  }
}

// An object whose properties are getters that give what the functions in `names` make.
function getters(names) {
  let o = {};
  for (let k in names) Object.defineProperty(o, k, { get() { burn(); return names[k]() }, configurable: true });
  return o;
}

function handler() {
  let h = {};
  for (let t of traps) {
    let kind = rnd(3);
    if (kind == 1) Object.defineProperty(h, t, { get() { burn(); return undefined } });
    if (kind == 2) Object.defineProperty(h, t, { get() {
      burn();
      return (...a) => {
        burn();
        if (rnd(5) == 0) throw { e: hostile(1) };
        let r = Reflect[t](...a);
        burn();
        return r;
      };
    } });
  }
  return h;
}

function hostile(d) {
  if (d <= 0 || rnd(4) == 0) return plain();
  let next = () => hostile(d - 1);
  switch (rnd(12)) {
    case 0: return { valueOf() { burn(); return rnd(4) }, toString() { burn(); return 't' + rnd(5) } };
    case 1: return getters({ length: next, 0: next, 1: () => ({ q: next() }), constructor: next });
    case 2: return new Proxy(object(d - 1), handler());
    case 3: return new Proxy(function () { burn(); return object(d - 1) }, handler());
    case 4: return { *[Symbol.iterator]() { burn(); yield next(); burn(); yield ['k' + rnd(4), next()]; burn(); return {} } };
    case 5: return (function () { burn(); return next() }).bind(next(), plain());
    case 6: {
      let f = function () { burn(); return rnd(2) ? object(d - 1) : undefined };
      return Object.defineProperty(f.bind(), 'prototype', { get() { burn(); return { p: 1 } } });
    }
    case 7: {
      let n = 0;
      let step = () => getters({ done: () => n++ > 2, value: next });
      let it = () => getters({ next: () => () => { burn(); return step() }, return: () => () => { burn(); return {} } });
      return Object.defineProperty({}, Symbol.iterator, { get() { burn(); return () => { burn(); return it() } } });
    }
    case 8: {
      let g = (function* () { burn(); yield 1; burn(); yield { a: 1 } })();
      return { toString: g.next.bind(g), valueOf() { burn(); return 7 } };
    }
    case 9: return new Uint8Array(rnd(4) + 1);
    case 10: {
      let a = [next(), { z: 1 }];
      return Object.defineProperty(a, 1, { get() { burn(); a.length = 0; return { y: 1 } }, configurable: true });
    }
    default: {
      let o = getters({
        value: next, index: next, groups: next, done: () => rnd(2), flags: () => 'g', size: () => 2, raw: () => ['a', 'b'],
        writable: () => true, enumerable: () => true, configurable: () => true, get: () => undefined, set: () => undefined,
        then: () => rnd(2) ? undefined : f => { burn(); f(1) },
        exec: () => () => { burn(); return rnd(2) ? null : object(1) },
        has: () => () => { burn(); return true },
        keys: () => () => { burn(); return [{ a: 1 }].values() },
      });
      return Object.defineProperty(o, 'lastIndex', { get() { burn(); return rnd(3) }, set() { burn() } });
    }
  }
}

function object(d) {
  for (let i = 0; i < 9; i++) {
    let h = hostile(d);
    if (Object(h) === h) return h;
  }
  return { a: { b: 1 } };
}

// Where the functions are, and a fitting `this` for them.
var proto = Object.getPrototypeOf;
var array = () => {
  let a = [{ a: 1 }, { b: 2 }, { c: 3 }];
  if (rnd(2)) a.constructor = {
    get [Symbol.species]() { burn(); return rnd(2) ? undefined : function () { burn(); return object(2) } },
  };
  return a;
};
var iterator = () => [
  () => [{ a: 1 }, { b: 1 }].values(),
  () => [].values.call(object(2)),
  () => Iterator.from(object(2)),
  () => [{ a: 1 }].values().map(() => { burn(); return object(1) }),
  () => (function* () { burn(); yield { a: 1 }; burn(); yield hostile(1) })(),
][rnd(5)]();
var owners = [
  [Object, () => Object], [Object.prototype, () => object(2)], [Function.prototype, () => object(2)],
  [Array, () => rnd(2) ? Array : object(2)], [Array.prototype, array], [Array.prototype, () => object(2)],
  [proto([].values()), iterator], [Iterator, () => Iterator], [Iterator.prototype, iterator],
  [proto([].values().map(x => x)), iterator], [proto(proto(function* () { }())), iterator],
  [String, () => String], [String.prototype, () => 'xabyab'], [RegExp.prototype, () => /(a)(?<n>b)?/g],
  [RegExp.prototype, () => object(2)], [Map.prototype, () => new Map([[{ a: 1 }, { b: 1 }]])],
  [Map, () => Map], [Set.prototype, () => new Set([{ a: 1 }, 2])], [WeakMap.prototype, () => new WeakMap([[burn, 1]])],
  [Promise, () => rnd(2) ? Promise : object(2)], [Promise.prototype, () => Promise.resolve({ a: 1 })],
  [proto(Uint8Array), () => Uint8Array], [proto(Uint8Array.prototype), () => new Uint8Array([3, 1, 2])],
  [DataView.prototype, () => new DataView(new ArrayBuffer(16))], [ArrayBuffer.prototype, () => new ArrayBuffer(8)],
  [Reflect, () => Reflect], [JSON, () => JSON], [Math, () => Math], [Number.prototype, () => 5], [Date.prototype, () => new Date(5)],
  [globalThis, () => globalThis],
];
function builtin() {
  let [owner, self] = owners[rnd(owners.length)];
  let keys = Reflect.ownKeys(owner);
  let key = keys[rnd(keys.length)];
  let d = Object.getOwnPropertyDescriptor(owner, key);
  let f = d.value ?? d.get;
  if (typeof f != 'function' || /freeze|seal|preventExt/.test(String(key))) return;
  let args = [];
  for (let i = rnd(5); i > 0; i--) args.push(hostile(2));
  if (rnd(4) == 0) {
    let target = hostile(2);
    return Reflect.construct(f, args, typeof target == 'function' ? target : f);
  }
  return Reflect.apply(f, self(), args);
}

var operators = [
  () => { array().length = hostile(2) },
  () => { object(2)[hostile(2)] = hostile(1) },
  () => { object(2)[hostile(2)] += hostile(2) },
  () => { object(2)[hostile(2)]++ },
  () => hostile(2) in object(2),
  () => object(2) instanceof object(2),
  () => delete object(2)[hostile(2)],
  () => object(2)?.[hostile(2)]?.(hostile(1), ...object(1)),
  () => new (object(2))(object(1), ...object(1)),
  () => [...object(2), { a: 1 }, ...object(2)],
  () => ({ a: { z: 1 }, ...object(2), b: 1, [hostile(1)]: { x: 1 } }),
  () => { let [a, { b }, ...c] = object(2); return c },
  () => { let { a, length, [hostile(1)]: q, ...r } = object(2); return r },
  () => { let o = object(2); ({ a: o[hostile(1)], b: o.z = hostile(1) } = object(2)) },
  () => { let o = object(2); [o[hostile(1)], ...o.w] = object(2) },
  () => { for (let k in object(2)) burn() },
  () => { for (let k of object(2)) burn() },
  () => `${hostile(2)}${hostile(2)}`,
  () => hostile(2) + hostile(2),
  () => hostile(2) < hostile(2),
  () => hostile(2) == hostile(2),
  () => String.raw(object(2), hostile(2), hostile(2)),
  () => {
    class A { constructor() { return object(2) } }
    class B extends A { f = { x: 1 }; #p = { y: 1 };[hostile(1)] = { q: 1 }; static p(o) { return #p in o && o.#p } }
    return B.p(new B);
  },
  () => { class X extends object(2) { static s = { v: 1 }; static { burn() } } return new X },
  () => ({ __proto__: object(2), m() { burn(); super.q = hostile(1); return super[hostile(1)] } }).m(),
  () => { let i = (function* () { burn(); return yield* object(2) })(); i.next(); i.next(object(1)); i.throw(hostile(1)) },
  () => { (async () => { burn(); await object(2); for await (let x of object(2)) burn() })().then(burn, burn) },
  () => { (function (a, b) { arguments[hostile(1)] = object(1); burn(); return [a, b, arguments.length] })(object(1), 2) },
];

for (let n = 0; n < 40; n++) {
  try {
    let r = rnd(3) ? builtin() : operators[rnd(operators.length)]();
    burn();
    if (Object(r) === r) {
      for (let i = 0; i < 3 && typeof r.next == 'function'; i++) r.next(hostile(1));
      String(r);
      Object.values(r).map(v => typeof v == 'object' && v ? Object.keys(v) : v);
    }
  } catch { }
}
'done'
