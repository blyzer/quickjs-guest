//! Object statics, property descriptors, and Function.prototype.

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;

fn run(src: &str) -> Outcome {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || Vm::run(&src, Limits::default()).outcome)
        .unwrap()
        .join()
        .unwrap()
}

fn ok(src: &str) -> String {
    match run(src) {
        Outcome::Ok { value } => value,
        other => panic!("{src:?}: {other:?}"),
    }
}

fn err(src: &str) -> String {
    match run(src) {
        Outcome::Error { name, .. } => name,
        Outcome::SyntaxError { .. } => "SyntaxError".into(),
        Outcome::Unsupported { what } => format!("Unsupported: {what}"),
        other => panic!("{src:?}: {other:?}"),
    }
}

#[test]
fn define_property_and_descriptors() {
    assert_eq!(ok("var o = {}; Object.defineProperty(o, 'x', {value: 1}); o.x"), "1");
    // Defaults are false.
    assert_eq!(
        ok("var o = {}; Object.defineProperty(o, 'x', {value: 1}); var d = Object.getOwnPropertyDescriptor(o, 'x'); [d.value, d.writable, d.enumerable, d.configurable]"),
        "[1,false,false,false]"
    );
    assert_eq!(
        ok("var o = {}; Object.defineProperty(o, 'x', {value: 1}); o.x = 2; o.x"),
        "1"
    );
    assert_eq!(
        ok("var o = {}; Object.defineProperty(o, 'x', {value: 1}); Object.keys(o).length"),
        "0"
    );
    assert_eq!(
        ok("var o = {}; Object.defineProperty(o, 'x', {value: 1, enumerable: true}); Object.keys(o)"),
        "[\"x\"]"
    );
    // A non-configurable property cannot be redefined, except to the same thing.
    assert_eq!(
        err("var o = {}; Object.defineProperty(o, 'x', {value: 1}); Object.defineProperty(o, 'x', {value: 2})"),
        "TypeError"
    );
    assert_eq!(
        ok("var o = {}; Object.defineProperty(o, 'x', {value: 1}); Object.defineProperty(o, 'x', {value: 1}); o.x"),
        "1"
    );
    assert_eq!(err("var o = {}; Object.defineProperty(o, 'x', {value: 1}); Object.defineProperty(o, 'x', {configurable: true})"), "TypeError");
    assert_eq!(ok("var o = {}; Object.defineProperty(o, 'x', {value: 1, configurable: true}); Object.defineProperty(o, 'x', {value: 2}); o.x"), "2");
    // Accessors.
    assert_eq!(
        ok("var o = {}; Object.defineProperty(o, 'x', {get: function () { return 7; }, configurable: true}); o.x"),
        "7"
    );
    assert_eq!(
        ok("var o = {v: 0}; Object.defineProperty(o, 'x', {set: function (n) { this.v = n; }}); o.x = 5; o.v"),
        "5"
    );
    assert_eq!(
        ok("var o = {}; Object.defineProperty(o, 'x', {get: function () { return 1; }, configurable: true}); Object.defineProperty(o, 'x', {value: 9}); var d = Object.getOwnPropertyDescriptor(o, 'x'); [d.value, d.writable, typeof d.get]"),
        "[9,false,\"undefined\"]"
    );
    assert_eq!(err("Object.defineProperty({}, 'x', {get: 1})"), "TypeError");
    assert_eq!(
        err("Object.defineProperty({}, 'x', {get: function () {}, value: 1})"),
        "TypeError"
    );
    assert_eq!(err("Object.defineProperty(1, 'x', {})"), "TypeError");
    assert_eq!(err("Object.defineProperty({}, 'x', 1)"), "TypeError");
    // A non-extensible object takes no new properties.
    assert_eq!(
        err("var o = Object.preventExtensions({}); Object.defineProperty(o, 'x', {value: 1})"),
        "TypeError"
    );
}

#[test]
fn descriptors_of_existing_properties() {
    assert_eq!(
        ok("var d = Object.getOwnPropertyDescriptor({a: 1}, 'a'); [d.value, d.writable, d.enumerable, d.configurable]"),
        "[1,true,true,true]"
    );
    assert_eq!(ok("Object.getOwnPropertyDescriptor({}, 'a')"), "");
    assert_eq!(
        ok("var d = Object.getOwnPropertyDescriptor(function f(a, b) {}, 'length'); [d.value, d.writable, d.enumerable, d.configurable]"),
        "[2,false,false,true]"
    );
    assert_eq!(
        ok("var d = Object.getOwnPropertyDescriptor([1, 2], 'length'); [d.value, d.writable, d.configurable]"),
        "[2,true,false]"
    );
    assert_eq!(
        ok("var d = Object.getOwnPropertyDescriptor('abc', '1'); [d.value, d.writable, d.enumerable]"),
        "[\"b\",false,true]"
    );
    // An undefined array element renders as null.
    assert_eq!(
        ok("var d = Object.getOwnPropertyDescriptor({get x() { return 1; }}, 'x'); [typeof d.get, d.set, d.enumerable]"),
        "[\"function\",null,true]"
    );
}

#[test]
fn keys_values_entries_and_names() {
    assert_eq!(ok("Object.keys({b: 1, a: 2, 1: 3, 0: 4})"), "[\"0\",\"1\",\"b\",\"a\"]");
    assert_eq!(ok("Object.keys('ab')"), "[\"0\",\"1\"]");
    assert_eq!(ok("Object.values({a: 1, b: 2})"), "[1,2]");
    assert_eq!(ok("Object.entries({a: 1, b: 2})"), "[[\"a\",1],[\"b\",2]]");
    assert_eq!(ok("Object.getOwnPropertyNames({a: 1}).length"), "1");
    assert_eq!(ok("Object.getOwnPropertyNames([1, 2])"), "[\"0\",\"1\",\"length\"]");
    assert_eq!(
        ok("Object.getOwnPropertyNames(function f(a) {})"),
        "[\"length\",\"name\",\"prototype\"]"
    );
    assert_eq!(err("Object.keys(null)"), "TypeError");
    assert_eq!(ok("Object.keys(1).length"), "0");
    assert_eq!(ok("Object.getOwnPropertySymbols({a: 1}).length"), "0");
    assert_eq!(
        ok("var o = {a: 1}; Object.defineProperty(o, 'h', {value: 2}); Object.getOwnPropertyNames(o)"),
        "[\"a\",\"h\"]"
    );
}

#[test]
fn create_and_prototypes() {
    assert_eq!(ok("var p = {z: 3}; var o = Object.create(p); o.z"), "3");
    assert_eq!(ok("Object.getPrototypeOf(Object.create(null))"), "null");
    assert_eq!(
        ok("var o = Object.create(null, {x: {value: 5, enumerable: true}}); o.x"),
        "5"
    );
    assert_eq!(err("Object.create(1)"), "TypeError");
    assert_eq!(ok("var a = {}, b = {k: 1}; Object.setPrototypeOf(a, b); a.k"), "1");
    assert_eq!(
        err("var a = {}, b = Object.create(a); Object.setPrototypeOf(a, b)"),
        "TypeError"
    );
    assert_eq!(
        err("Object.setPrototypeOf(Object.preventExtensions({}), {})"),
        "TypeError"
    );
    assert_eq!(ok("var o = {}; o.__proto__ === Object.prototype"), "true");
    assert_eq!(ok("var o = {}; o.__proto__ = {q: 2}; o.q"), "2");
    assert_eq!(ok("Object.prototype.isPrototypeOf({})"), "true");
}

#[test]
fn integrity_levels() {
    assert_eq!(
        ok("var o = Object.freeze({a: 1}); o.a = 2; o.b = 3; delete o.a; o.a + ':' + ('b' in o)"),
        "\"1:false\""
    );
    assert_eq!(
        err("'use strict'; var o = Object.freeze({a: 1}); o.a = 2;"),
        "TypeError"
    );
    assert_eq!(ok("Object.isFrozen(Object.freeze({a: 1}))"), "true");
    assert_eq!(ok("Object.isFrozen({a: 1})"), "false");
    assert_eq!(ok("Object.isFrozen(Object.preventExtensions({}))"), "true");
    assert_eq!(ok("Object.isFrozen(1)"), "true");
    assert_eq!(ok("var o = Object.seal({a: 1}); o.a = 2; delete o.a; o.a"), "2");
    assert_eq!(ok("Object.isSealed(Object.seal({a: 1}))"), "true");
    assert_eq!(ok("Object.isSealed(Object.freeze({a: 1}))"), "true");
    assert_eq!(ok("Object.isFrozen(Object.seal({a: 1}))"), "false");
    assert_eq!(ok("Object.isExtensible({})"), "true");
    assert_eq!(ok("Object.isExtensible(Object.preventExtensions({}))"), "false");
    assert_eq!(ok("Object.isExtensible(1)"), "false");
    assert_eq!(ok("var o = Object.freeze({get x() { return 4; }}); o.x"), "4");
    assert_eq!(
        ok("var a = Object.freeze([1, 2]); a[0] = 9; a.push === undefined; [a[0], Object.isFrozen(a)].join()"),
        "\"1,true\""
    );
    assert_eq!(ok("var a = []; Object.defineProperty(a, '0', {value: 1, writable: true, enumerable: true, configurable: true}); a[0]"), "1");
}

#[test]
fn assign_is_hasown_and_friends() {
    assert_eq!(
        ok("var t = {a: 1}; Object.assign(t, {b: 2}, null, {a: 3}); t.a + ':' + t.b"),
        "\"3:2\""
    );
    assert_eq!(ok("Object.assign({}, 'ab')[1]"), "\"b\"");
    assert_eq!(err("Object.assign(null, {})"), "TypeError");
    assert_eq!(ok("Object.is(NaN, NaN)"), "true");
    assert_eq!(ok("Object.is(0, -0)"), "false");
    assert_eq!(ok("Object.is(-0, -0)"), "true");
    assert_eq!(ok("Object.is('a', 'a')"), "true");
    assert_eq!(ok("Object.is({}, {})"), "false");
    assert_eq!(
        ok("Object.hasOwn({a: 1}, 'a') && !Object.hasOwn({}, 'toString')"),
        "true"
    );
    assert_eq!(ok("({a: 1}).propertyIsEnumerable('a')"), "true");
    assert_eq!(
        ok("var o = {}; Object.defineProperty(o, 'h', {value: 1}); o.propertyIsEnumerable('h')"),
        "false"
    );
    assert_eq!(ok("Object.fromEntries([['a', 1], ['b', 2]]).b"), "2");
    assert_eq!(ok("({}).toLocaleString()"), "\"[object Object]\"");
    assert_eq!(
        ok("var g = Object.getOwnPropertyDescriptors({a: 1, get b() { return 2; }}); [g.a.value, typeof g.b.get]"),
        "[1,\"function\"]"
    );
}

#[test]
fn bind() {
    assert_eq!(
        ok("function f(a, b) { return this.k + a + b; } var g = f.bind({k: 1}, 10); g(100)"),
        "111"
    );
    assert_eq!(ok("function f(a, b, c) {} f.bind(null, 1).length"), "2");
    assert_eq!(ok("function f(a, b, c) {} f.bind(null, 1, 2, 3, 4).length"), "0");
    assert_eq!(ok("function foo() {} foo.bind().name"), "\"bound foo\"");
    assert_eq!(ok("function foo() {} foo.bind().bind().name"), "\"bound bound foo\"");
    assert_eq!(
        ok("function C(x) { this.x = x; } var B = C.bind(null, 7); new B().x"),
        "7"
    );
    assert_eq!(ok("function C() {} var B = C.bind(null); new B() instanceof C"), "true");
    assert_eq!(ok("function C() {} var B = C.bind(null); new C() instanceof B"), "true");
    assert_eq!(ok("function f() { 'use strict'; return this; } f.bind(5)()"), "5");
    assert_eq!(ok("function f() { return typeof this; } f.bind(5)()"), "\"object\"");
    assert_eq!(ok("typeof Function.prototype.bind"), "\"function\"");
    assert_eq!(err("Function.prototype.bind.call({})"), "TypeError");
    assert_eq!(
        ok("var f = function () { return 1; }; Object.getPrototypeOf(f.bind()) === Function.prototype"),
        "true"
    );
    assert_eq!(
        ok("function f() { return this.v; } var o = {v: 3}; var g = f.bind(o); g.call({v: 9}) + g.apply({v: 8})"),
        "6"
    );
    assert_eq!(
        ok("function f(a) { return a; } var g = f.bind(null, 'x'); g.bind(null, 'y')()"),
        "\"x\""
    );
}

#[test]
fn function_to_string() {
    assert_eq!(
        ok("function f(a, b) { return a + b; } f.toString()"),
        "\"function f(a, b) { return a + b; }\""
    );
    assert_eq!(
        ok("var f = function () { return 1; }; f.toString()"),
        "\"function () { return 1; }\""
    );
    assert_eq!(
        ok("Object.prototype.hasOwnProperty.toString()"),
        "\"function hasOwnProperty() { [native code] }\""
    );
    assert_eq!(
        ok("function f() {} f.bind().toString()"),
        "\"function () { [native code] }\""
    );
    assert_eq!(err("Function.prototype.toString.call({})"), "TypeError");
    assert_eq!(
        ok("Function.prototype.length + ':' + Function.prototype.name"),
        "\"0:\""
    );
    assert_eq!(
        ok("({m: function () { return 1; }}).m.toString()"),
        "\"function () { return 1; }\""
    );
}

#[test]
fn define_properties_validates_everything_before_defining_anything() {
    // The specification collects every descriptor first; QuickJS defines as it goes.
    assert_eq!(
        ok("var o = {}; try { Object.defineProperties(o, {a: {value: 1}, b: {get: 1}}); } catch (e) {} 'a' in o"),
        "false"
    );
}

#[test]
fn native_and_bound_function_text_matches_the_native_function_grammar() {
    assert_eq!(
        ok("Object.prototype.hasOwnProperty.toString()"),
        "\"function hasOwnProperty() { [native code] }\""
    );
    // A bound function's name has a space in it, which the grammar does not allow in the text.
    assert_eq!(
        ok("function f() {} f.bind().toString()"),
        "\"function () { [native code] }\""
    );
}

#[test]
fn a_very_long_chain_of_bound_functions_costs_no_native_stack() {
    // Each layer used to recurse on the native stack; a chain this long overflowed it.
    // Run on a small stack so a regression fails here instead of passing on a big one.
    let src = "function f() { return 7; } var i = 0;
         while (i < 20000) { f = f.bind(); Object.defineProperty(f, 'name', {value: 'x'}); i = i + 1; }
         f()";
    let out = std::thread::Builder::new()
        .stack_size(4 << 20)
        .spawn(move || Vm::run(src, Limits::default()).outcome)
        .unwrap()
        .join()
        .unwrap();
    assert!(matches!(out, Outcome::Ok { ref value } if value == "7"), "{out:?}");
}

#[test]
fn bound_chain_keeps_this_and_argument_order() {
    assert_eq!(
        ok("function f() { return this.k + ':' + [].slice === undefined; }
            function g(a, b, c) { return this.k + a + b + c; }
            var h = g.bind({k: 'k'}, 'a').bind({k: 'ignored'}, 'b').bind(null, 'c'); h()"),
        "\"kabc\""
    );
}

#[test]
fn the_object_prototype_has_an_immutable_prototype() {
    assert_eq!(
        err("Object.setPrototypeOf(Object.prototype, Object.create(null))"),
        "TypeError"
    );
    assert_eq!(err("Object.prototype.__proto__ = Object.create(null)"), "TypeError");
    // Setting it to what it already is succeeds, and other objects stay mutable.
    assert_eq!(
        ok("Object.setPrototypeOf(Object.prototype, null) === Object.prototype"),
        "true"
    );
    assert_eq!(
        ok("var o = {}; Object.setPrototypeOf(o, null); Object.getPrototypeOf(o)"),
        "null"
    );
}

#[test]
fn getters_that_delete_keys_cannot_resurrect_other_names() {
    // Property names built at run time are collected and their ids reused. A getter that
    // deletes keys and allocates enough to collect must not make a stale name resolve to a
    // different one that was added afterwards.
    let src = "var from = {}; var names = ['dyn' + 1, 'dyn' + 2, 'dyn' + 3];
        Object.defineProperty(from, 'a', {enumerable: true, get: function () {
            var i = 0; while (i < 3) { delete from[names[i]]; i = i + 1; }
            var junk = []; var j = 0; while (j < 20000) { junk[j] = {x: j}; j = j + 1; }
            var m = 0; while (m < 3) { from['fresh' + m] = m; m = m + 1; }
            return 1; }});
        var k = 0; while (k < 3) { from[names[k]] = k; k = k + 1; }
        var out = ''; var es = Object.entries(from);
        var q = 0; while (q < es.length) { out = out + es[q][0] + ';'; q = q + 1; }
        out";
    assert_eq!(ok(src), "\"a;\"");
}

#[test]
fn source_text_and_code_count_against_the_memory_limit() {
    let src = format!("var s = '{}'; s.length", "x".repeat(2000));
    let small = Limits {
        memory: 4096,
        ..Limits::default()
    };
    let out = Vm::run(&src, small).outcome;
    assert_eq!(out, Outcome::Trap(fabric_engine::budget::Trap::OutOfMemory), "{out:?}");
    assert!(matches!(Vm::run(&src, Limits::default()).outcome, Outcome::Ok { .. }));
}

#[test]
fn a_huge_array_length_costs_nothing_until_elements_exist() {
    // A length of 2^32 - 1 must not materialize four billion holes: past the realm's own
    // footprint (which grows with every built-in), a few KiB are enough.
    let base = Vm::run("0", Limits::default()).mem_peak;
    let limits = Limits {
        memory: base + 16 * 1024,
        ..Limits::default()
    };
    let out = Vm::run(
        "var a = new Array(4294967295); a[4294967294] = 1; a.length = 4294967295; a.length",
        limits,
    )
    .outcome;
    assert!(
        matches!(out, Outcome::Ok { ref value } if value == "4294967295"),
        "{out:?}"
    );
}

#[test]
fn array_elements_with_attributes_move_out_of_the_dense_part() {
    // Every index below the dense length lives in the dense part and every other one in the
    // properties; defining attributes in the middle must keep the neighbours reachable.
    assert_eq!(
        ok(
            "var a = [0,1,2,3,4,5]; Object.defineProperty(a, 2, {writable: false}); a[2] = 'x'; a[4] = 'y';
            [a.join(), a.length, Object.keys(a).join(), a.indexOf('y'), 3 in a]"
        ),
        "[\"0,1,2,3,y,5\",6,\"0,1,2,3,4,5\",4,true]"
    );
}

#[test]
fn an_array_like_index_beyond_the_index_keys_is_a_name() {
    // Indexes only reach 2^32 - 2: past that a generic method goes by the name of the element.
    let find = "Array.prototype.indexOf.call(o, 1, 4294967295)";
    assert_eq!(ok(&format!("var o = {{length: 4294967297}}; {find}")), "-1");
    for i in ["4294967295", "4294967296"] {
        assert_eq!(ok(&format!("var o = {{length: 4294967297, {i}: 1}}; {find}")), i);
    }
}
