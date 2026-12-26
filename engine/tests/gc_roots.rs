//! Values that native code holds while script runs must be roots. A missing one shows only when a collection
//! falls into that call, so most of these programs run with `Heap::stress_gc`, which collects wherever a
//! collection may run. The whole corpus and test262 run the same way with `tools/stress-gc.mjs` and
//! `t262 --stress-gc`.

mod stack;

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
        ("String(new BigInt64Array([42n, 43n]).find(function () { [1]; return true }))", "\"42\""),
        ("String(new BigInt64Array([42n, 43n]).filter(function () { [1]; return true }))", "\"42,43\""),
        ("var P = new Proxy(new Function(), { get(t, p) { return p === 'prototype' ? { p: [1] } : t[p] } }); Reflect.construct(TypeError, ['a'], P).p", "[1]"),
        ("function C(f) { f(v => { C.v = v }, () => 0) } C.resolve = v => v; Promise.all.call(C, [{ then(f) { C.f = f } }, { then(f) { f(2) } }]); C.f([1]); C.v", "[[1],2]"),
        ("parseInt({ toString() { return '' + 77 } }, { valueOf() { [1]; return 8 } })", "63"),
        ("Error.prototype.toString.call({ get name() { return 'N' + [1] }, get message() { return 'm' + [1] } })", "\"N1: m1\""),
        ("[3, 1, 2].map(x => ({ toString() { return 's' + x } })).sort().join()", "\"s1,s2,s3\""),
    ]);
}

#[test]
fn a_typed_array_keeps_the_values_it_is_made_from() {
    let g = "function* g() { yield 1n; yield 2n; yield 3n } function* n() { yield 1.5; yield { valueOf() { [1]; return 2.5 } }; yield { valueOf() { return 3 } } }";
    for (src, value) in [
        ("new BigInt64Array(g())", "1,2,3"),
        ("BigInt64Array.from(g())", "1,2,3"),
        ("BigUint64Array.from(g(), x => x + 1n)", "2,3,4"),
        (
            "BigInt64Array.of(1n + 1n, { valueOf() { [1]; return 5n } }, 3n * 2n)",
            "2,5,6",
        ),
        (
            "BigInt64Array.from({ length: 2, get 0() { [1]; return 4n }, get 1() { return 5n } }, x => x * 2n)",
            "8,10",
        ),
        ("new Float64Array(n())", "1.5,2.5,3"),
        ("Float32Array.from(n())", "1.5,2.5,3"),
        (
            "Float32Array.from([1, 2].values(), x => ({ valueOf() { [1]; return x * 2 } }))",
            "2,4",
        ),
        (
            "Float64Array.of({ valueOf() { [1]; return 5 } }, { valueOf() { [1]; return 6 } })",
            "5,6",
        ),
        (
            "new Float64Array({ length: 2, get 0() { return { valueOf() { [1]; return 4 } } }, get 1() { return 5 } })",
            "4,5",
        ),
    ] {
        check(&[(&format!("{g} String({src})"), &format!("\"{value}\""))]);
    }
}

#[test]
fn an_error_is_kept_while_its_message_is_made_and_read() {
    let m = "{ toString() { [1]; return 'm' + [1] } }";
    let c = "{ get cause() { [1]; return 'c' + [1] } }";
    for name in [
        "Error",
        "EvalError",
        "RangeError",
        "ReferenceError",
        "SyntaxError",
        "TypeError",
        "URIError",
    ] {
        for new in ["", "new "] {
            check(&[(
                &format!("var e = {new}{name}({m}, {c}); e.message + e.name"),
                &format!("\"m1{name}\""),
            )]);
        }
    }
    for new in ["", "new "] {
        let g = "function* g() { yield 'a' + [1]; [1]; yield 'b' + [2] }";
        check(&[(
            &format!("{g} var e = {new}AggregateError(g(), {m}, {c}); e.message + e.cause + e.errors"),
            "\"m1c1a1,b2\"",
        )]);
    }
}

#[test]
fn a_wrapped_primitive_is_kept_while_a_key_is_converted() {
    check(&[
        ("Object.hasOwn('abc', { toString() { [1]; return '' + [1] } })", "true"),
        ("Object.hasOwn(7, { toString() { [1]; return '' + [1] } })", "false"),
        (
            "Object.getOwnPropertyDescriptor('abc', { toString() { [1]; return '' + [1] } }).value",
            "\"b\"",
        ),
    ]);
}

#[test]
fn a_thrown_value_is_kept_while_it_is_described() {
    let get = |k: &str| format!("{k}: {{ get() {{ [1]; return {{ toString() {{ [1]; return '{k}' + [1] }} }} }} }}");
    let error = format!(
        "throw Object.defineProperties(new Error('x'), {{ {}, {} }})",
        get("name"),
        get("message")
    );
    for (src, text) in [
        (error.as_str(), r#"Error { name: "name1", message: "message1" }"#),
        (
            "throw { toString() { [1]; return {} }, valueOf() { [1]; return 'v' + [1] } }",
            r#"Error { name: "Uncaught", message: "v1" }"#,
        ),
    ] {
        for stress in [false, true] {
            assert_eq!(eval(src, stress), text, "stress {stress}: {src}");
        }
    }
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

#[test]
fn a_thrown_value_is_kept_while_the_queued_jobs_run() {
    let job = "Promise.resolve().then(() => { [1]; [2] }); ";
    let busy = "Promise.resolve().then(() => { for (var i = 0; i < 100000; i++) [i, { i }] }); ";
    for (job, stress) in [(job, true), (busy, false)] {
        for (thrown, text) in [
            ("new Error('a' + 1)", r#"Error { name: "Error", message: "a1" }"#),
            ("'a' + 1", r#"Error { name: "Uncaught", message: "a1" }"#),
        ] {
            assert_eq!(
                eval(&format!("{job}throw {thrown}"), stress),
                text,
                "stress {stress}: {thrown}"
            );
        }
    }
}

/// Programs that QuickJS cannot check, or not the same way. The others of their kind are in
/// `corpus/temporaries.js`.
#[test]
fn a_native_keeps_what_it_goes_on_with() {
    let burn = "var burn = () => { for (let i = 0; i < 9; i++) ({ i }) }; ";
    let programs = [
        // The iterator ends while the length is read, and forgets the array.
        (
            "let n = 0, it = [].values.call({ length: { valueOf() { if (n++) return 0; it.next(); burn(); return 3 } }, 0: { a: 1 } }); \
             JSON.stringify([it.next(), it.next()])",
            r#""[{\"value\":{\"a\":1},\"done\":false},{\"done\":true}]""#,
        ),
        // The value of the program is written out, and getters make more of it.
        (
            "({ get a() { return { get b() { return { get x() { burn(); return 1 } } }, get c() { return 2 } } } })",
            r#"{"a":{"b":{"x":1},"c":2}}"#,
        ),
        (
            "[{ get a() { return [{ get b() { return [{ get x() { burn(); return 1 } }] } }, { c: 1 }] } }]",
            r#"[{"a":[{"b":[{"x":1}]},{"c":1}]}]"#,
        ),
        // A global that a prototype of the global object takes.
        (
            "'use strict'; var got; Object.setPrototypeOf(globalThis, new Proxy({}, { has(t, k) { burn(); return k in t || k === 'zz' }, \
             set(t, k, v) { burn(); got = v.x; return true } })); zz = { x: 1 }; got",
            "1",
        ),
    ];
    let programs: Vec<(String, &str)> = programs.iter().map(|(p, v)| (burn.to_string() + p, *v)).collect();
    check(&programs.iter().map(|(p, v)| (p.as_str(), *v)).collect::<Vec<_>>());
}

/// Natives and operators with hostile operands: whatever is read runs script, and gives something fresh. The
/// results do not matter here. A handle that went stale panics, as it did with these seeds; in a release
/// build the program can be run for many more: `sed s/SEED/7/ tests/hostile.js | jsr --stress-gc -`.
#[test]
fn hostile_operands_leave_no_stale_handle() {
    let src = include_str!("hostile.js");
    for seed in [1, 5, 12] {
        let got = eval(&src.replace("SEED", &seed.to_string()), true);
        assert_eq!(got, "\"done\"", "seed {seed}");
    }
}

#[test]
fn a_native_that_makes_names_keeps_what_it_goes_on_with() {
    check(&[
        ("var { ['a' + 1]: x, ['b' + 1]: y, ['c' + 1]: z, ...r } = { a1: [1], b1: [2], c1: [3], d1: [4] }; [x, y, z, r]", "[[1],[2],[3],{\"d1\":[4]}]"),
        ("({ ['k' + 1]: [1] })['k' + 1]", "[1]"),
        ("new Float64Array(2)['' + 1] = '4' + '2'", "\"42\""),
        ("var m = /(?<ab>x)(?<cd>y)?/d.exec('ax' + 'y'); [m.groups.ab, m.groups.cd, m.indices.groups.cd, m.input]", "[\"x\",\"y\",[2,3],\"axy\"]"),
        ("new Proxy({}, { get(t, k) { return [k, [1]] } })['q'.repeat(300) + 1][0].length", "301"),
        ("JSON.stringify({ ['a' + 1]: { ['b' + 1]: ['c' + 1, new String('d' + 1)] } })", "\"{\\\"a1\\\":{\\\"b1\\\":[\\\"c1\\\",\\\"d1\\\"]}}\""),
        ("new Map([['a' + 1, [1]], ['b' + 1, [2]]]).get('b' + 1)", "[2]"),
        ("Object.groupBy(['a' + 1, 'b' + 1], k => k + 'z').b1z", "[\"b1\"]"),
        ("[...['x' + 1, 'y' + 1].values().map(v => v + 1)].join('-' + 1)", "\"x11-1y11\""),
        ("['x' + 1, 'y' + 1].values().join('-' + 1)", "\"x1-1y1\""),
        ("Function({ toString() { return 'a' + 1 } }, 'return a' + 1)([5])", "[5]"),
        ("({ get ['e' + 1]() { return [6] } }).e1", "[6]"),
    ]);
}

#[test]
fn the_wrapper_of_a_string_is_kept_while_its_properties_are_listed() {
    let rope =
        "function R() { let s = 'x'.repeat(40); for (let i = 0; i < 30; i++) s += 'b'.repeat(40) + i; return s } ";
    let with = |src: &str| format!("{rope}{src}");
    let (values, entries, descriptors) = (
        with("Object.values(R()).length"),
        with("Object.entries(R()).length"),
        with("Object.keys(Object.getOwnPropertyDescriptors(R())).length"),
    );
    check(&[(&values, "1290"), (&entries, "1290"), (&descriptors, "1291")]);
    // Without the stress mode the same collection falls into the call when the memory is nearly used up.
    let rope = "let s = ''; for (let i = 0; i < 10; i++) s += 'b'.repeat(2000); let g = 0; for (let i = 0; i < 3000; i++) g = { i }; ";
    for f in ["values", "entries", "getOwnPropertyDescriptors"] {
        let src = format!("{rope}Object.keys(Object.{f}(s)).length");
        // It ends one way or the other; a stale handle would panic.
        let works = |memory| {
            let limits = Limits {
                fuel: 100_000_000,
                memory,
            };
            let r = stack::on_test_stack(|| Vm::run(&src, limits));
            !matches!(r.outcome, Outcome::Trap(_))
        };
        let first = (500_000..16_000_000).step_by(20_000).find(|&m| works(m)).unwrap();
        for memory in (first - 40_000..first + 40_000).step_by(4000) {
            works(memory);
        }
    }
}

#[test]
fn the_value_of_a_refused_element_write_is_kept() {
    // The write finds a character of the String object, which is read-only; its text is made flat for that look.
    let base =
        "let S = () => Object('abcdefghijklmnopqrst' + ('uvwxyzABCDEFGHIJKLMN' + 0)), o = Object.create(S()), v; ";
    let with = |src: &str| format!("{base}{src}");
    let programs = [
        (with("v = (o[3] = { a: 1 }); v.a"), "1"),
        (with("v = (o['3'] = { a: 1 }); v.a"), "1"),
        (with("v = (o[3n] = { a: 1 }); v.a"), "1"),
        (with("v = (o[{ toString: () => '3' }] = { a: 1 }); v.a"), "1"),
        (with("v = (S()[3] = { a: 1 }); v.a"), "1"),
        (
            with("o[3] = o[4] = 'q'.repeat(40) + 1"),
            "\"qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq1\"",
        ),
        (with("(o[3] = 5n ** 90n) === 5n ** 90n"), "true"),
        (with("(o[3] = Symbol('s' + 1)).description"), "\"s1\""),
        (with("(x => x.a)(Object.setPrototypeOf([], S())[3] = { a: 1 })"), "1"),
    ];
    check(&programs.iter().map(|(p, v)| (p.as_str(), *v)).collect::<Vec<_>>());
}

#[test]
fn a_template_object_is_kept_while_its_pieces_are_frozen() {
    check(&[
        ("var t = x => x; eval('t`' + 'a${0}'.repeat(300) + '`').length", "301"),
        (
            "var t = x => x.raw.length + x[1] + x.raw[1]; t`a\\n${1}b\\t${2}`",
            "\"3b\\tb\\\\t\"",
        ),
    ]);
}

#[test]
fn what_the_engine_uses_outlives_the_globals_that_led_to_it() {
    // Every global is deleted, and so is every way back to a prototype. Then garbage is collected, and what has no
    // prototype of its own (primitives, literals, errors the engine throws) looks for one.
    let gone = "const sy = Symbol.iterator, sd = Symbol('d'), keys = Reflect.ownKeys(globalThis), del = Reflect.deleteProperty; \
        const g = globalThis; for (const k of keys) { try { del(g, k) } catch {} } \
        for (let i = 0; i < 300; i++) 'x'.repeat(40000); const err = f => { try { f() } catch (e) { return e.name } }; ";
    let with = |src: &str| format!("{gone}{src}");
    let programs = [
        (with("sy.toString()"), "\"Symbol(Symbol.iterator)\""),
        (with("sd.description + sd.nothing"), "\"dundefined\""),
        (
            with("(5).toFixed(1) + true.toString() + 'a'.toUpperCase() + (7n).toString()"),
            "\"5.0trueA7\"",
        ),
        (
            with("[3, 1, 2].sort().join() + [...'ab'].length + [...[1, 2].entries()].length"),
            "\"1,2,322\"",
        ),
        (
            with("/a(b)/.exec('ab')[1] + 'ab'.replace(/b/g, 'c') + [...'aa'.matchAll(/a/g)].length"),
            "\"bac2\"",
        ),
        (
            with("(function () { return arguments.length + [...arguments].length })(1, 2)"),
            "4",
        ),
        (with("[...(function* () { yield 1; yield 2 })()].join()"), "\"1,2\""),
        (
            with("err(() => null.x) + err(() => nope) + err(() => 'a'.repeat(-1))"),
            "\"TypeErrorReferenceErrorRangeError\"",
        ),
        (
            with("typeof (async () => 1)().then + typeof (async function* () {})().next"),
            "\"functionfunction\"",
        ),
    ];
    check(&programs.iter().map(|(p, v)| (p.as_str(), *v)).collect::<Vec<_>>());
}
