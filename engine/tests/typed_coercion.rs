//! `TypedArraySetElement` converts the value first and checks the index after, so a `valueOf` that
//! resizes the buffer decides whether the store happens. `corpus/typed-coercion.js` has the cases QuickJS
//! agrees with; here are the ones where it checks the index too early, and the collections.

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;

fn text(src: &str) -> String {
    let src = src.to_string();
    let r = std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || Vm::run(&src, Limits::default()))
        .unwrap()
        .join()
        .unwrap();
    match r.outcome {
        Outcome::Ok { value } => value.trim_matches('"').to_string(),
        other => panic!("{other:?}"),
    }
}

const SETUP: &str = "var b = new ArrayBuffer(0, { maxByteLength: 8 }), t = new Uint8Array(b); \
    function v(n, x) { return { valueOf: function () { b.resize(n); return x } } } ";

#[test]
fn an_index_that_becomes_valid_during_the_conversion_is_stored() {
    for (src, want) in [
        ("t[0] = v(1, 100); t.join()", "100"),
        ("t['1'] = v(2, 5); t.join()", "0,5"),
        ("Reflect.set(t, 1, v(4, 5)) + ':' + t.join()", "true:0,5,0,0"),
        (
            "Reflect.set(Object.create(t), 0, v(2, 5), t) + ':' + t.join()",
            "true:5,0",
        ),
        (
            "Uint8Array.of.call(function () { b.resize(2); return t }, v(0, 1), v(4, 2)); t.join()",
            "0,2,0,0",
        ),
    ] {
        assert_eq!(text(&format!("{SETUP}{src}")), want, "{src}");
    }
}

#[test]
fn an_index_that_stops_being_valid_is_not_stored() {
    for (src, want) in [
        ("b.resize(4); t[3] = v(2, 9); b.resize(4); t.join()", "0,0,0,0"),
        ("b.resize(4); Reflect.set(t, 3, v(2, 9)) + ':' + t.length", "true:2"),
        // `[[DefineOwnProperty]]` also checks the index before the conversion.
        (
            "Reflect.defineProperty(t, 0, { value: v(4, 9) }) + ':' + t.length",
            "false:0",
        ),
    ] {
        assert_eq!(text(&format!("{SETUP}{src}")), want, "{src}");
    }
}

#[test]
fn the_array_the_value_and_the_key_survive_a_collection_in_the_conversion() {
    // Nothing but the running assignment holds them. This used to panic on a stale handle.
    let src = "var junk = function () { var k = []; for (var i = 0; i < 30000; i++) k.push({ i: i, s: 'v' + i }); return k.length }; \
        var val = function () { return { valueOf: function () { junk(); return {} }, toString: function () { junk(); return '7' } } }; \
        new Float64Array(1)[0] = val(); \
        new Float64Array(1)['50000000' + '0000'] = val(); \
        [Reflect.set(new Float64Array(1), '60000000' + '0000', val()), Reflect.defineProperty(new Float64Array(1), 0, { value: val() })].join()";
    assert_eq!(text(src), "true,true");
}
