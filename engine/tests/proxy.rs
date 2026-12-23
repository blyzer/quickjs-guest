//! Proxies: the places the engine follows the specification where QuickJS does not, the
//! resource limits (fuel, memory, nesting), and what a trap that revokes its own proxy leaves.

use fabric_engine::budget::Trap;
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

/// The text of a string result (the report shows strings JSON-quoted).
fn text(src: &str) -> String {
    let v = ok(src);
    let inner = v
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .expect("a string result");
    inner.replace("\\\"", "\"").replace("\\\\", "\\")
}

#[test]
fn for_in_asks_the_keys_then_each_descriptor_then_the_prototype() {
    // The reference enumeration in the specification. QuickJS asks for the prototype first.
    let src = "var log = []; \
        var p = new Proxy({a: 1, b: 2}, { \
            ownKeys: function (t) { log.push('ownKeys'); return Reflect.ownKeys(t); }, \
            getOwnPropertyDescriptor: function (t, k) { log.push('gopd ' + k); return Reflect.getOwnPropertyDescriptor(t, k); }, \
            getPrototypeOf: function (t) { log.push('getProto'); return null; } }); \
        for (var k in p) {} log.join(',')";
    assert_eq!(text(src), "ownKeys,gopd a,gopd b,getProto");
}

#[test]
fn a_forwarded_define_with_only_value_and_writable_is_accepted() {
    // After the trap the target's property is non-configurable and writable, and the request
    // asked for nothing that contradicts that. QuickJS throws "inconsistent defineProperty".
    let src =
        "var p = new Proxy({}, { defineProperty: function (t, k, d) { return Reflect.defineProperty(t, k, d); } }); \
        Object.defineProperty(p, 'x', {value: 1, writable: true}); p.x";
    assert_eq!(ok(src), "1");
}

#[test]
fn a_proxy_has_no_prototype_of_its_own() {
    assert_eq!(
        ok("Object.getPrototypeOf(new Proxy({}, {})) === Object.prototype"),
        "true"
    );
    assert_eq!(
        ok("var p = new Proxy(Object.create(null), {}); Object.getPrototypeOf(p) === null"),
        "true"
    );
    // Constructing through `Reflect.construct` with another new target does not give the
    // proxy the new target's prototype: the Proxy constructor ignores it.
    assert_eq!(
        ok("function N() {} N.prototype = Array.prototype; \
            var p = Reflect.construct(Proxy, [{}, {}], N); Object.getPrototypeOf(p) === Object.prototype"),
        "true"
    );
}

#[test]
fn a_proxy_chain_is_cut_off_at_a_fixed_depth() {
    let chain = |n: u32| {
        format!(
            "var p = {{a: 1}}; for (var i = 0; i < {n}; i++) p = new Proxy(p, {{}}); \
             try {{ String(p.a) }} catch (e) {{ e.name }}"
        )
    };
    assert_eq!(text(&chain(399)), "1");
    assert_eq!(text(&chain(401)), "RangeError");
    // A chain far past the limit is an error too, not a crash of the native stack.
    assert_eq!(text(&chain(20_000)), "RangeError");
}

#[test]
fn proxies_are_charged_against_the_memory_limit() {
    let limits = Limits {
        memory: 2 << 20,
        ..Limits::default()
    };
    let r = run_with("var keep = []; for (;;) keep.push(new Proxy({}, {}));", limits);
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}

#[test]
fn a_trap_that_never_returns_runs_out_of_fuel() {
    let limits = Limits {
        fuel: 200_000,
        ..Limits::default()
    };
    let r = run_with(
        "var p = new Proxy({}, { get: function () { for (;;) {} } }); p.x;",
        limits,
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn a_trap_that_revokes_its_proxy_leaves_the_checks_running_on_the_target() {
    // The invariant check reads the target after the trap returned, and the proxy is revoked by
    // then: the target must still be alive and the check must still run.
    let src = "var t = {}; Object.defineProperty(t, 'x', {value: 1}); \
        var r = Proxy.revocable(t, { get: function () { r.revoke(); return 2; } }); \
        try { r.proxy.x; 'no' } catch (e) { e.name }";
    assert_eq!(text(src), "TypeError");
}

#[test]
fn a_target_only_the_revoked_proxy_reached_survives_the_trap_that_revoked_it() {
    // Nothing but the proxy refers to the target or the handler. The trap revokes the proxy and
    // allocates until the collector runs; the proxy code still reads the target afterwards.
    let src = "var junk = function () { var a = []; for (var i = 0; i < 400; i++) a.push({i: i, s: 'v' + i}); return a.length; }; \
        var r = Proxy.revocable(Object.defineProperty({}, 'x', {value: 1}), { get: function () { r.revoke(); junk(); junk(); return 2; } }); \
        var out = []; for (var i = 0; i < 20; i++) { r = Proxy.revocable(Object.defineProperty({}, 'x', {value: 1}), { get: function () { r.revoke(); junk(); return 2; } }); \
            try { r.proxy.x; out.push('no'); } catch (e) { out.push(e.name); } } out.join()";
    assert_eq!(text(src), vec!["TypeError"; 20].join(","));
}

#[test]
fn a_descriptor_a_trap_returned_survives_the_target_traps_that_run_after_it() {
    // The outer trap returns a fresh descriptor object that nothing else refers to. Before the
    // proxy code reads it, it asks the target (itself a proxy, whose traps allocate) for the
    // target's own descriptor and extensibility.
    let src = "var junk = function () { var a = []; for (var i = 0; i < 400; i++) a.push({i: i, s: 'v' + i}); return a.length; }; \
        var inner = new Proxy({}, { \
            getOwnPropertyDescriptor: function (t, k) { junk(); return undefined; }, \
            isExtensible: function (t) { junk(); return true; } }); \
        var outer = new Proxy(inner, { getOwnPropertyDescriptor: function (t, k) { return {value: 7, writable: true, enumerable: true, configurable: true}; } }); \
        var out = []; for (var i = 0; i < 20; i++) { var d = Object.getOwnPropertyDescriptor(outer, 'k' + i); out.push(d.value); } out.join()";
    assert_eq!(text(src), vec!["7"; 20].join(","));
}

#[test]
fn collections_during_traps_do_not_lose_what_the_checks_hold() {
    // Every trap allocates enough to start collections while the descriptor, the keys and the
    // trap results are held by the proxy code.
    let src = "var junk = function () { var a = []; for (var i = 0; i < 300; i++) a.push({i: i, s: 'v' + i}); return a.length; }; \
        var p = new Proxy({a: 1, b: 2, c: 3}, { \
            ownKeys: function (t) { junk(); return ['a', 'b', 'c']; }, \
            getOwnPropertyDescriptor: function (t, k) { junk(); return Reflect.getOwnPropertyDescriptor(t, k); }, \
            get: function (t, k, r) { junk(); return Reflect.get(t, k, r); }, \
            has: function (t, k) { junk(); return Reflect.has(t, k); }, \
            defineProperty: function (t, k, d) { junk(); return Reflect.defineProperty(t, k, d); } }); \
        var s = 0; for (var i = 0; i < 40; i++) { var o = Object.assign({}, p); s += o.a + o.b + o.c; \
            Object.defineProperty(p, 'k' + i, {value: i, configurable: true}); s += ('b' in p) ? 1 : 0; } s";
    assert_eq!(ok(src), "280");
}

#[test]
fn private_names_live_on_the_proxy_itself() {
    let src = "class Base { constructor(o) { return o; } } \
        class Tag extends Base { #x = 1; static has(o) { return #x in o; } static read(o) { return o.#x; } } \
        var t = {}; var p = new Proxy(t, {}); new Tag(p); \
        var r = [Tag.has(p), Tag.has(t), Tag.read(p)]; try { Tag.read(t); } catch (e) { r.push(e.name); } r.join()";
    assert_eq!(text(src), "true,false,1,TypeError");
}

#[test]
fn a_proxy_is_callable_when_its_target_is_and_stays_so_after_revocation() {
    let src = "var r = Proxy.revocable(function () {}, {}); var before = typeof r.proxy; r.revoke(); \
        var out = [before, typeof r.proxy]; try { r.proxy(); } catch (e) { out.push(e.name); } out.join()";
    assert_eq!(text(src), "function,function,TypeError");
    assert_eq!(ok("typeof new Proxy({}, {})"), "\"object\"");
}

#[test]
fn the_proxy_constructor_needs_new_and_has_no_prototype() {
    assert_eq!(ok("Object.prototype.hasOwnProperty.call(Proxy, 'prototype')"), "false");
    assert_eq!(text("try { Proxy({}, {}); } catch (e) { e.name }"), "TypeError");
    assert_eq!(ok("Proxy.length"), "2");
}
