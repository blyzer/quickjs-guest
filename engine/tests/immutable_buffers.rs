//! An immutable `ArrayBuffer`: nothing writes its bytes, resizes it or takes it away. QuickJS has no
//! such buffer, so these have no differential case.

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

/// `u` is over the immutable buffer `b`, which holds 1, 2, 3, 4.
const SETUP: &str = "var b = new Uint8Array([1, 2, 3, 4]).buffer.transferToImmutable(), \
    u = new Uint8Array(b), n = new Int32Array(b), d = new DataView(b); \
    function refused(f) { try { f() } catch (e) { return e.constructor.name } return 'accepted' } ";

#[test]
fn every_way_of_writing_is_refused_and_the_bytes_stay() {
    for write in [
        "u.fill(9)",
        "u.reverse()",
        "u.sort()",
        "u.copyWithin(0, 1)",
        "u.set([9])",
        "u.set(new Uint8Array([9]))",
        "u.setFromHex('09')",
        "u.setFromBase64('CQ==')",
        "d.setUint8(0, 9)",
        "d.setInt32(0, 9)",
        "Array.prototype.fill.call(u, 9)",
        "Array.prototype.push.call(u, 9)",
        "(function () { 'use strict'; u[0] = 9 })()",
        "(function () { 'use strict'; n[0] = 9 })()",
        "Object.defineProperty(u, 0, { value: 9 })",
        "b.transfer()",
        "b.transferToFixedLength()",
        "b.transferToImmutable()",
        "b.resize(1)",
        "var m = new Uint8Array(2); m.constructor = { [Symbol.species]: function () { return u } }; m.map(x => 9)",
        "var m = new Uint8Array(2); m.constructor = { [Symbol.species]: function () { return u } }; m.filter(x => true)",
        "var m = new Uint8Array(2); m.constructor = { [Symbol.species]: function () { return u } }; m.slice()",
        "Uint8Array.from.call(function () { return u }, [9])",
        "Uint8Array.of.call(function () { return u }, 9)",
        "var a = new ArrayBuffer(2); a.constructor = { [Symbol.species]: function () { return b } }; a.slice()",
    ] {
        let src = format!("{SETUP} refused(function () {{ {write} }}) + ':' + u.join() + ':' + b.byteLength");
        assert_eq!(text(&src), "TypeError:1,2,3,4:4", "{write}");
    }
}

#[test]
fn a_refused_write_runs_no_conversion() {
    for write in [
        "u.fill(x)",
        "u.set([x])",
        "u.copyWithin(x, x)",
        "d.setUint8(x, x)",
        "u[0] = x",
        "Reflect.set(u, 0, x)",
    ] {
        let src = format!(
            "{SETUP} var calls = 0, x = {{ valueOf: function () {{ calls++; return 0 }} }}; \
             refused(function () {{ {write} }}); calls + ':' + u.join()"
        );
        assert_eq!(text(&src), "0:1,2,3,4", "{write}");
    }
}

#[test]
fn reading_and_copying_still_work() {
    for (src, want) in [
        ("b.immutable + ':' + new ArrayBuffer(1).immutable", "true:false"),
        ("u.slice(1).join() + ':' + u.slice(1).buffer.immutable", "2,3,4:false"),
        ("u.map(x => x * 2).join()", "2,4,6,8"),
        ("u.toSorted((p, q) => q - p).join()", "4,3,2,1"),
        (
            "u.subarray(1, 3).join() + ':' + u.subarray(1).buffer.immutable",
            "2,3:true",
        ),
        ("new Uint8Array(u).fill(0).join() + u.join()", "0,0,0,01,2,3,4"),
        (
            "var c = b.slice(0, 2); new Uint8Array(c).join() + ':' + c.immutable",
            "1,2:false",
        ),
        (
            "var s = b.sliceToImmutable(-2); new Uint8Array(s).join() + ':' + s.immutable + ':' + b.byteLength",
            "3,4:true:4",
        ),
        (
            "var p = Object.getOwnPropertyDescriptor(u, 0); [p.value, p.writable, p.enumerable, p.configurable].join()",
            "1,false,true,false",
        ),
        ("Object.freeze(u) === u && Object.isFrozen(u)", "true"),
        // Not only when `freeze` did it: the elements are frozen as they are.
        ("Object.isFrozen(u) + '|' + Object.isSealed(u)", "false|false"),
        ("Object.preventExtensions(u); Object.isFrozen(u) + '|' + Object.isSealed(u)", "true|true"),
        ("Object.preventExtensions(u).x === undefined && !Object.isFrozen(Object.preventExtensions(new Uint8Array(2)))", "true"),
        ("var v = new Uint8Array(new ArrayBuffer(8e6).transferToImmutable()); Object.isFrozen(Object.preventExtensions(v))", "true"),
        (
            "Reflect.set(u, 0, 9) + ':' + Reflect.defineProperty(u, 0, { value: 1 })",
            "false:true",
        ),
        ("u[0] = 9; u[0]", "1"),
    ] {
        assert_eq!(text(&format!("{SETUP}{src}")), want, "{src}");
    }
}

#[test]
fn a_resizable_buffer_becomes_a_fixed_one() {
    let src = "var a = new ArrayBuffer(2, { maxByteLength: 8 }), b = a.transferToImmutable(5); \
               [a.detached, b.byteLength, b.maxByteLength, b.resizable, b.immutable].join()";
    assert_eq!(text(src), "true,5,5,false,true");
}
