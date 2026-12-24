//! Values that native code holds while script runs must be roots. A missing one shows only when a collection
//! falls into that call, so most of these programs run with `Heap::stress_gc`, which collects wherever a
//! collection may run. The whole corpus and test262 run the same way with `tools/stress-gc.mjs` and
//! `t262 --stress-gc`.

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;

fn eval(src: &str, stress: bool) -> String {
    let src = src.to_string();
    let limits = Limits {
        fuel: u64::MAX,
        memory: 256 << 20,
    };
    let run = move || Vm::run_steps_with(&[&src], limits, stress);
    let t = std::thread::Builder::new().stack_size(64 << 20).spawn(run).unwrap();
    match t.join() {
        Ok(r) => match r.outcome {
            Outcome::Ok { value } => value,
            other => format!("{other:?}"),
        },
        Err(_) => "panicked".into(),
    }
}

/// Run each program as usual and with a collection at every instruction; both must give the value.
fn check(programs: &[(&str, &str)]) {
    let mut wrong = Vec::new();
    for (src, value) in programs {
        for stress in [false, true] {
            let got = eval(src, stress);
            if got != *value {
                wrong.push(format!("{src}\n  stress {stress}: {got}\n  expected    : {value}"));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn an_operator_keeps_its_operands_while_a_key_is_converted() {
    check(&[
        ("var o = {}; o[{ toString() { return 'z' + 1 } }] = [1, 2]; o.z1", "[1,2]"),
        ("({ a: 1 })[{ toString() { return 'zz' } }] = [1, 2, 3]", "[1,2,3]"),
        ("({ a: 1 })[{ toString() { return 'z' + 1 } }] = { valueOf() { return 1 } }; 1", "1"),
        ("delete ({ a: 1 })[{ toString() { return 'zz' } }]", "true"),
        ("({ a: [1] })[{ toString() { return 'a' } }] += [1]", "\"11\""),
        ("({ a: 1 })[{ toString() { return 'a' } }]++", "1"),
        ("++({ a: 41 })[{ toString() { return 'a' } }]", "42"),
        ("({ a: 1 })[{ toString() { return 'a' } }] &&= [2]", "[2]"),
        ("({ a: 1 })[{ toString() { return 'z' + 1 } }] ??= [2]", "[2]"),
        ("({ a: 0 })[{ toString() { return 'a' } }] ||= [2]", "[2]"),
        ("new Uint8Array(3)[{ toString() { return '' + 1 } }] = { valueOf() { return [7][0] } }; 1", "1"),
        ("var o = {}; for (o[{ toString() { return 'x' } }] of [[1], [2]]); o.x", "[2]"),
        ("var o = {}; [o[{ toString() { return 'x' + 1 } }]] = [[3]]; o.x1", "[3]"),
        ("class P { get v() { return [1] } } class C extends P { t() { return super[{ toString() { return 'v' } }] } } new C().t()", "[1]"),
    ]);
}

#[test]
fn an_assignment_keeps_its_value_while_a_setter_runs() {
    check(&[
        ("var o = { set x(v) { v = 0; [1] } }; var r = (o.x = [1, 2]); r", "[1,2]"),
        ("var o = { set x(v) { v = 0; [1] } }; var r = (o['x'] = [1, 2]); r", "[1,2]"),
        ("var o = { set x(v) { v = 0; [1] } }; var r = (o[{ toString() { return 'x' } }] = [1, 2]); r", "[1,2]"),
        ("var o = { get x() { return [2] }, set x(v) { v = 0; [1] } }; var r = (o.x += [3]); r", "\"23\""),
        ("class A { set #p(v) { v = 0; [1] } t() { return this.#p = [7, 8] } } new A().t()", "[7,8]"),
        ("var r = (new Proxy({}, { set(t, k, v) { t = k = v = 0; [1]; return true } }).x = [1]); r", "[1]"),
        ("var r = (Object.create(new Proxy({}, { set(t, k, v) { t = k = v = 0; [1]; return true } }))['q' + 1] = [1]); r", "[1]"),
    ]);
}

#[test]
fn a_descriptor_keeps_its_values_and_its_key() {
    check(&[
        ("Object.defineProperty({}, 'a' + 1, { get value() { return [1] }, get writable() { return [1] } }).a1", "[1]"),
        ("Object.defineProperty({}, 'a' + 1, { get get() { return () => [1] }, get set() { return () => 0 } }).a1", "[1]"),
        ("var o = {}; Reflect.defineProperty(o, { toString() { return 'a' + 1 } }, { get value() { return [1] }, get writable() { return [1] } }); o.a1", "[1]"),
    ]);
}

#[test]
fn a_key_never_turns_into_another_name() {
    // The key exists only in the native call. Its atom's place was reused, and the property got the name of
    // a property the getter made.
    let src = "var z = {}, q = 1; function junk() { var k = []; for (var i = 0; i < 30000; i++) k.push({ i: i, s: 'v' + i }); for (var i = 0; i < 400; i++) z['other' + i] = 1 }
        var d = { get value() { junk(); return 5 }, enumerable: true }, o = {};
        Object.defineProperty(o, 'secret' + q, d); Reflect.defineProperty(o, 'hidden' + q, d); Object.keys(o).join()";
    assert_eq!(eval(src, false), "\"secret1,hidden1\"");
}

#[test]
fn natives_keep_what_they_read_while_later_reads_run_script() {
    check(&[
        ("({ ...new Proxy({}, { ownKeys() { return ['a' + 1, 'b' + 1] }, getOwnPropertyDescriptor(t, k) { return { value: [k], enumerable: true, configurable: true } }, get(t, k) { return [k, 1] } }) }).b1", "[\"b1\",1]"),
        ("Object.assign({ set 0(v) { [v] }, set 1(v) { [v] } }, 'abc')[2]", "\"c\""),
        ("new AggregateError({ *[Symbol.iterator]() { yield [1]; yield [2] } }).errors", "[[1],[2]]"),
        ("new Float64Array({ *[Symbol.iterator]() { yield { valueOf() { return 7 } }; yield 8 } }).join()", "\"7,8\""),
        ("Array.prototype.map.call('ab', x => [x])", "[[\"a\"],[\"b\"]]"),
        ("Object.create({}, { a: { get value() { return [1] } }, ['b' + 1]: { get get() { return () => [7] } } }).b1", "[7]"),
        ("JSON.stringify({ get a() { return { toJSON(k) { return [k + 1] } } }, get b() { return [2] } })", "\"{\\\"a\\\":[\\\"a1\\\"],\\\"b\\\":[2]}\""),
        ("Object.fromEntries([{ get 0() { return { toString() { [1]; return 'a' + 1 } } }, get 1() { [1]; return [2] } }]).a1", "[2]"),
        ("parseInt({ toString() { return '' + 77 } }, { valueOf() { [1]; return 8 } })", "63"),
        ("Error.prototype.toString.call({ get name() { return 'N' + [1] }, get message() { return 'm' + [1] } })", "\"N1: m1\""),
        ("[3, 1, 2].map(x => ({ toString() { return 's' + x } })).sort().join()", "\"s1,s2,s3\""),
    ]);
}

#[test]
fn an_ordinary_collection_in_a_key_conversion_loses_nothing() {
    let junk = "var junk = function () { var k = []; for (var i = 0; i < 30000; i++) k.push({ i: i, s: 'v' + i }); return k.length }; var key = { toString() { junk(); return 'a' } }; ";
    for (src, value) in [
        ("({ a: 1 })[key] = [1, 2, 3]", "[1,2,3]"),
        ("delete ({ a: 1 })[key]", "true"),
        ("({ a: 1 })[key] += [1]", "\"11\""),
        ("({ a: 1 })[key]++", "1"),
        ("({ a: 1 })[key] &&= [1]", "[1]"),
        ("var r = ({ set a(v) { v = 0; junk() } }.a = [4]); r", "[4]"),
    ] {
        assert_eq!(eval(&format!("{junk}{src}"), false), value, "{src}");
    }
}
