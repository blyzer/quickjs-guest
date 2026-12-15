//! `Symbol`: identity, keys, conversions, the registry, and garbage collection of symbol atoms.

use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;

fn run_with(src: &str, limits: Limits) -> Report {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || Vm::run(&src, limits))
        .unwrap()
        .join()
        .unwrap()
}

fn ok(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Ok { value } => value,
        other => panic!("{src:?}: {other:?}"),
    }
}

fn err(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Error { name, .. } => name,
        Outcome::SyntaxError { .. } => "SyntaxError".into(),
        Outcome::Unsupported { what } => format!("Unsupported: {what}"),
        other => panic!("{src:?}: {other:?}"),
    }
}

#[test]
fn a_symbol_is_not_the_string_of_its_description() {
    // The description "0" and "length" must never turn a symbol key into an index or a name.
    assert_eq!(
        ok("var o = {}; var s = Symbol('0'); var l = Symbol('length'); o[s] = 1; o[l] = 2; o['0'] = 3; o.length = 4; [o[s], o[l], o['0'], o.length]"),
        "[1,2,3,4]"
    );
    assert_eq!(
        ok("var a = []; var s = Symbol('0'); a[s] = 1; [a.length, a[0], a[s], Object.getOwnPropertySymbols(a).length]"),
        "[0,null,1,1]"
    );
    assert_eq!(ok("var s = Symbol('x'); var o = {}; o[s] = 1; 'x' in o"), "false");
}

#[test]
fn symbol_keys_order_after_string_keys() {
    assert_eq!(
        ok("var a = Symbol('a'); var o = {}; o[a] = 1; o.z = 2; o[1] = 3; Object.getOwnPropertyNames(o).join()"),
        "\"1,z\""
    );
    assert_eq!(
        ok("var a = Symbol('a'); var b = Symbol('b'); var o = {}; o[b] = 1; o[a] = 2; var s = Object.getOwnPropertySymbols(o); [s[0] === b, s[1] === a]"),
        "[true,true]"
    );
}

#[test]
fn symbols_cannot_be_converted_implicitly() {
    for src in [
        "Symbol() + ''",
        "'' + Symbol()",
        "Symbol() * 2",
        "+Symbol()",
        "Symbol() < 1",
        "Symbol() | 0",
    ] {
        assert_eq!(err(src), "TypeError", "{src}");
    }
    assert_eq!(ok("var s = Symbol(); !!s && !(!s)"), "true");
    assert_eq!(ok("typeof Symbol()"), "\"symbol\"");
}

#[test]
fn symbol_is_callable_but_not_constructible() {
    assert_eq!(err("new Symbol()"), "TypeError");
    assert_eq!(err("new Symbol('x')"), "TypeError");
    assert_eq!(ok("Symbol.length"), "0");
    assert_eq!(ok("Symbol.name"), "\"Symbol\"");
    assert_eq!(ok("Symbol.prototype.constructor === Symbol"), "true");
}

#[test]
fn registered_symbols_are_shared_and_survive_collections() {
    let src = "var a = Symbol.for('shared'); var junk = []; var i = 0; \
               while (i < 6000) { junk.push([i, {a: i}]); if (i % 5 == 0) junk = []; i = i + 1; } \
               [Symbol.for('shared') === a, Symbol.keyFor(a)]";
    let r = run_with(src, Limits::default());
    assert!(r.collections > 0, "the test must trigger collections");
    match r.outcome {
        Outcome::Ok { value } => assert_eq!(value, "[true,\"shared\"]"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn symbol_keys_survive_collections_and_keep_their_meaning() {
    let src = "var keys = []; var o = {}; var i = 0; \
               while (i < 40) { var k = Symbol('k' + i); keys.push(k); o[k] = i; i = i + 1; } \
               var junk = []; var j = 0; \
               while (j < 8000) { junk.push({x: [j]}); if (j % 3 == 0) junk = []; j = j + 1; } \
               var sum = 0; var ok = true; i = 0; \
               while (i < 40) { sum = sum + o[keys[i]]; if (keys[i].description !== 'k' + i) ok = false; i = i + 1; } \
               [sum, ok, Object.getOwnPropertySymbols(o).length]";
    let r = run_with(src, Limits::default());
    assert!(r.collections > 0);
    match r.outcome {
        Outcome::Ok { value } => assert_eq!(value, "[780,true,40]"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn unreferenced_symbols_are_freed_and_their_ids_reused() {
    // A million fresh symbols must not exhaust a small memory budget: they are collected.
    let limits = Limits {
        fuel: 400_000_000,
        memory: 4 * 1024 * 1024,
    };
    let r = run_with(
        "var i = 0; var last; while (i < 200000) { last = Symbol('s' + i); i = i + 1; } last.description",
        limits,
    );
    match r.outcome {
        Outcome::Ok { value } => assert_eq!(value, "\"s199999\""),
        other => panic!("{other:?}"),
    }
    assert!(r.collections > 0);
}

#[test]
fn a_reused_atom_id_never_aliases_a_live_symbol() {
    // Free many symbols, then create new ones and a key string: each must stay distinct.
    let src = "var i = 0; while (i < 3000) { Symbol('t' + i); i = i + 1; } \
               var a = Symbol('t1'); var b = Symbol('t1'); var o = {}; o[a] = 'a'; o[b] = 'b'; o.t1 = 'str'; \
               [o[a], o[b], o.t1, a === b, Object.getOwnPropertySymbols(o).length]";
    assert_eq!(ok(src), "[\"a\",\"b\",\"str\",false,2]");
}

#[test]
fn well_known_symbols_are_stable_and_read_only() {
    assert_eq!(
        ok("var d = Object.getOwnPropertyDescriptor(Symbol, 'species'); [d.writable, d.enumerable, d.configurable]"),
        "[false,false,false]"
    );
    assert_eq!(
        ok("var s = Symbol.iterator; Symbol.iterator = 1; Symbol.iterator === s"),
        "true"
    );
    assert_eq!(ok("Symbol.for('iterator') === Symbol.iterator"), "false");
    assert_eq!(ok("Symbol.keyFor(Symbol.iterator) === undefined"), "true");
}

#[test]
fn this_value_checks() {
    for src in [
        "Symbol.prototype.toString.call('x')",
        "Symbol.prototype.valueOf.call({})",
        "Object.getOwnPropertyDescriptor(Symbol.prototype, 'description').get.call(1)",
    ] {
        assert_eq!(err(src), "TypeError", "{src}");
    }
    assert_eq!(
        ok("var s = Symbol('w'); Symbol.prototype.toString.call(Object(s))"),
        "\"Symbol(w)\""
    );
}

#[test]
fn to_primitive_precedes_the_ordinary_conversion() {
    assert_eq!(
        ok("var log = []; var o = {valueOf: function () { log.push('v'); return 1 }, toString: function () { log.push('s'); return 'x' }}; \
            o[Symbol.toPrimitive] = function (h) { log.push(h); return 7 }; [o + 1, o * 2, '' + o, log.join('')]"),
        "[8,14,\"7\",\"defaultnumberdefault\"]"
    );
    assert_eq!(err("var o = {}; o[Symbol.toPrimitive] = 5; o + 1"), "TypeError");
    assert_eq!(
        err("var o = {}; o[Symbol.toPrimitive] = function () { return {} }; o + 1"),
        "TypeError"
    );
}

#[test]
fn has_instance_can_be_overridden_and_defaults_to_the_ordinary_check() {
    assert_eq!(
        ok("function F() {} var o = Object.create(F.prototype); [o instanceof F, F[Symbol.hasInstance](o), F[Symbol.hasInstance](1)]"),
        "[true,true,false]"
    );
    assert_eq!(
        ok("function F() {} Object.defineProperty(F, Symbol.hasInstance, {value: function () { return true }}); 5 instanceof F"),
        "true"
    );
    assert_eq!(
        err("var o = {}; o[Symbol.hasInstance] = 1; 1 instanceof o"),
        "TypeError"
    );
    assert_eq!(err("1 instanceof {}"), "TypeError");
}

#[test]
fn fingerprints_are_deterministic_with_symbols() {
    let src = "var o = {}; var i = 0; while (i < 50) { o[Symbol('d' + i)] = i; i = i + 1; } Object.getOwnPropertySymbols(o).length";
    let a = run_with(src, Limits::default());
    let b = run_with(src, Limits::default());
    assert_eq!(a.fingerprint, b.fingerprint);
    assert_eq!(a.fuel_used, b.fuel_used);
    assert_eq!(a.mem_peak, b.mem_peak);
}
