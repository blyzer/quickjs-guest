//! Classes: the behaviour the differential corpus cannot show (limits, resource accounting, error
//! text) and the places the engine follows the specification where QuickJS does not.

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

fn err(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Error { name, .. } => name,
        Outcome::SyntaxError { .. } => "SyntaxError".to_string(),
        Outcome::Unsupported { what } => format!("Unsupported: {what}"),
        other => panic!("{src:?}: {other:?}"),
    }
}

fn message(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Error { message, .. } => message,
        other => panic!("{src:?}: {other:?}"),
    }
}

#[test]
fn a_class_cannot_be_called() {
    assert_eq!(err("class A {} A()"), "TypeError");
    assert_eq!(
        message("class Foo {} Foo()"),
        "Class constructor Foo cannot be invoked without 'new'"
    );
    // Through call, apply and a bound function too.
    assert_eq!(err("class A {} A.call({})"), "TypeError");
    assert_eq!(err("class A {} A.apply(null, [])"), "TypeError");
    assert_eq!(
        ok("class A { constructor(x) { this.x = x; } } new (A.bind(null, 3))().x"),
        "3"
    );
}

#[test]
fn this_before_super_is_a_reference_error() {
    let src = "class A {} class B extends A { constructor() { this.x = 1; super(); } } new B()";
    assert_eq!(err(src), "ReferenceError");
    assert_eq!(
        err("class A {} class B extends A { constructor() { } } new B()"),
        "ReferenceError"
    );
    assert_eq!(
        err("class A {} class B extends A { constructor() { super(); super(); } } new B()"),
        "ReferenceError"
    );
    // The check is made in the caller: a `try` inside the constructor does not see it.
    let src = "class A {} class B extends A { constructor() { try { return 1; } catch (e) { return {}; } } } \
               var r; try { new B(); } catch (e) { r = e.name; } r";
    assert_eq!(ok(src), "\"TypeError\"");
}

#[test]
fn the_class_binding_is_constant_inside_and_in_its_dead_zone_while_defined() {
    assert_eq!(
        ok("class A { static f() { try { A = 1; } catch (e) { return e.name; } } } A.f()"),
        "\"TypeError\""
    );
    assert_eq!(err("class A extends A {}"), "ReferenceError");
    assert_eq!(err("var x = class B { [B] = 1 }; new x()"), "ReferenceError");
    // The outer binding is a plain `let`: it can be reassigned.
    assert_eq!(ok("class A {} A = 5; A"), "5");
}

#[test]
fn methods_and_accessors_are_not_constructors_and_have_no_prototype() {
    assert_eq!(err("class A { m() {} } new (new A().m)()"), "TypeError");
    assert_eq!(ok("class A { m() {} } new A().m.hasOwnProperty('prototype')"), "false");
    assert_eq!(ok("class A { static s() {} } A.s.hasOwnProperty('prototype')"), "false");
    assert_eq!(
        ok("class A { get g() { return 1; } } Object.getOwnPropertyDescriptor(A.prototype, 'g').get.hasOwnProperty('prototype')"),
        "false"
    );
}

#[test]
fn a_class_prototype_is_not_writable() {
    assert_eq!(ok("class A {} A.prototype = 1; typeof A.prototype"), "\"object\"");
    assert_eq!(
        ok("class A {} var d = Object.getOwnPropertyDescriptor(A, 'prototype'); [d.writable, d.enumerable, d.configurable].join()"),
        "\"false,false,false\""
    );
}

#[test]
fn a_chain_of_derived_classes_is_a_limit_not_a_crash() {
    // `super()` runs the parent through the native stack, so a very deep chain ends in a RangeError
    // instead of overflowing it.
    let src = "var C = class {}; for (var i = 0; i < 3000; i++) { C = class extends C {}; } \
               var r; try { new C(); r = 'ok'; } catch (e) { r = e.name; } r";
    let r = ok(src);
    assert!(r == "\"ok\"" || r == "\"RangeError\"", "{r}");
    // A modest chain runs.
    let src = "var C = class { constructor() { this.d = 0; } }; \
               for (var i = 0; i < 100; i++) { C = class extends C { constructor() { super(); this.d++; } }; } new C().d";
    assert_eq!(ok(src), "100");
}

#[test]
fn super_call_arguments_and_spread_keep_their_order() {
    let src = "var log = []; function a(n) { log.push(n); return n; } \
               class A { constructor(...r) { this.r = r; } } \
               class B extends A { constructor() { super(a(1), ...[a(2), a(3)], a(4)); } } \
               new B().r.join() + '/' + log.join()";
    assert_eq!(ok(src), "\"1,2,3,4/1,2,3,4\"");
}

#[test]
fn a_default_derived_constructor_does_not_observe_the_array_iterator() {
    let src = "Array.prototype[Symbol.iterator] = function () { throw new Error('observed'); }; \
               class A { constructor(a, b) { this.v = a + b; } } class B extends A {} new B(1, 2).v";
    assert_eq!(ok(src), "3");
}

#[test]
fn a_field_is_defined_not_assigned() {
    // A setter on the prototype chain does not run, and a read-only property is shadowed.
    let src = "class P { set x(v) { throw new Error('setter'); } } class A extends P { x = 1; } new A().x";
    assert_eq!(ok(src), "1");
    let src = "var base = Object.freeze({ y: 1 }); class A { y = 2; } \
               var o = new A(); Object.setPrototypeOf(A.prototype, base); o.y";
    assert_eq!(ok(src), "2");
}

#[test]
fn field_initializers_run_with_the_instance_as_this_and_see_earlier_fields() {
    assert_eq!(
        ok("class A { a = 1; b = this.a + 1; c = () => this.b + 1; } var o = new A(); o.c()"),
        "3"
    );
    assert_eq!(ok("class A { static a = 2; static b = A.a * 3; } A.b"), "6");
    // Each instance gets its own copy of an object-valued initializer.
    assert_eq!(ok("class A { l = []; } new A().l !== new A().l"), "true");
}

#[test]
fn a_field_initializer_may_not_name_arguments() {
    assert_eq!(err("class A { x = arguments; }"), "SyntaxError");
    assert_eq!(err("class A { x = () => arguments; }"), "SyntaxError");
    // A function inside has its own `arguments`.
    assert_eq!(
        ok("class A { x = function () { return arguments.length; }; } new A().x(1, 2)"),
        "2"
    );
}

#[test]
fn computed_field_keys_are_evaluated_once_at_definition() {
    let src = "var n = 0; class A { [n++] = 'f'; } var a = new A(), b = new A(); [n, Object.keys(a).join(), Object.keys(b).join()].join()";
    assert_eq!(ok(src), "\"1,0,0\"");
}

#[test]
fn super_in_an_arrow_names_this_in_its_errors() {
    let src = "class A {} class B extends A { constructor() { var f = () => super(); this.x = 1; } } new B()";
    assert_eq!(
        (err(src), message(src)),
        ("ReferenceError".into(), "this is not initialized".into())
    );
    let src = "class A {} class B extends A { constructor() { var f = () => super(); f(); f(); } } new B()";
    assert_eq!(message(src), "Super constructor may only be called once");
    let src = "class A {} class B extends A { constructor() { var f = () => super(); } } new B()";
    assert!(
        message(src).starts_with("Must call super constructor"),
        "{}",
        message(src)
    );
}

#[test]
fn super_in_an_arrow_survives_collections() {
    // The parent, its arguments, the new object and the constructor's scope are only on the operand
    // stack or in the scope while the parent and the field initializers allocate and collect.
    let src = "class A { constructor(a, b) { this.pad = new Array(200).fill(a); this.b = b; } } \
               class B extends A { f = [this.b.length, new Array(200).fill(1).length]; \
                 constructor(i) { let s = (x) => super({ i: x }, 'b' + x); s(i); (() => { this.i = this.pad[199].i; })(); } } \
               var keep = [], sum = 0; for (var i = 0; i < 2000; i++) { var o = new B(i); sum += o.i + o.f[1]; if (i % 400 == 0) keep.push(o); } \
               [sum, keep.map(o => o.pad[0].i + o.b + (o instanceof B)).join()].join()";
    let limits = Limits {
        memory: 1_500_000,
        ..Limits::default()
    };
    let r = run_with(src, limits);
    assert!(r.collections > 3, "{} collections", r.collections);
    let Outcome::Ok { value } = r.outcome else {
        panic!("{:?}", r.outcome)
    };
    assert_eq!(
        value,
        "\"2399000,0b0true,400b400true,800b800true,1200b1200true,1600b1600true\""
    );
}

#[test]
fn a_constructor_without_a_super_arrow_keeps_its_code() {
    // Only a `super(...)` in an arrow moves `this` to the scope: an arrow that just reads `this`
    // leaves the constructor's own accesses on the frame.
    use fabric_engine::syntax::parse_script;
    use fabric_engine::vm::{code::Op, compile::compile_program};
    let mut heap = fabric_engine::heap::Heap::new(fabric_engine::budget::Budget::unlimited());
    let mut ops = |src: &str| -> Vec<Op> {
        let m = compile_program(&mut heap, &parse_script(src, false).unwrap()).unwrap();
        m.codes.into_iter().find(|c| c.class_kind == 2).unwrap().ops
    };
    let plain = ops("class B extends Object { constructor() { super(); this.f = () => this; } }");
    assert!(
        plain.contains(&Op::SuperPrep) && plain.contains(&Op::ThisChecked),
        "{plain:?}"
    );
    let cell = ops("class B extends Object { constructor() { (() => super())(); this.f = 1; } }");
    assert!(
        !cell.contains(&Op::SuperPrep) && !cell.contains(&Op::ThisChecked),
        "{cell:?}"
    );
}

#[test]
fn a_built_in_parent_gives_the_instance_the_new_targets_prototype() {
    assert_eq!(
        ok("class A extends Array {} var a = new A(); Object.getPrototypeOf(a) === A.prototype"),
        "true"
    );
    assert_eq!(
        ok("class N extends Number {} class M extends N {} var m = new M(3); [m instanceof M, m instanceof N, m instanceof Number, m + 1].join()"),
        "\"true,true,true,4\""
    );
    assert_eq!(ok("class S extends String {} new S('ab').length"), "2");
}

#[test]
fn class_creation_stays_within_the_budget() {
    // A class costs fuel like any code, so a loop that makes classes runs out of it.
    let limits = Limits {
        fuel: 20_000,
        ..Limits::default()
    };
    let r = run_with("for (;;) { var c = class { m() {} }; }", limits);
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfFuel)), "{:?}", r.outcome);
}

#[test]
fn collection_keeps_the_class_machinery_alive() {
    // Allocation-heavy field initializers and computed keys, with a collection between instances.
    let src =
        "class A { f = [1, 2, 3].map(x => x * 2); static g = [4, 5].map(x => x + 1); ['k' + 1]() { return 1; } } \
               var keep = []; for (var i = 0; i < 400; i++) { var a = new A(); if (i % 100 == 0) keep.push(a); } \
               keep.map(a => a.f.join('') + a.k1()).join('/') + A.g.join()";
    assert_eq!(ok(src), "\"2461/2461/2461/24615,6\"");
}
