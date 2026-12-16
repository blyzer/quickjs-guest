//! Private names and static blocks: error text, resource accounting, and the places the engine
//! follows the specification where QuickJS does not.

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

fn message(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::Error { message, .. } => message,
        other => panic!("{src:?}: {other:?}"),
    }
}

fn syntax_error(src: &str) -> String {
    match run_with(src, Limits::default()).outcome {
        Outcome::SyntaxError { message, .. } => message,
        other => panic!("{src:?}: {other:?}"),
    }
}

#[test]
fn reading_a_private_member_an_object_lacks_names_the_member() {
    assert_eq!(
        message("class A { #x = 1; static g(o) { return o.#x; } } A.g({})"),
        "Cannot read private member #x from an object whose class did not declare it"
    );
    assert_eq!(
        message("class A { #x = 1; static s(o) { o.#x = 2; } } A.s({})"),
        "Cannot write private member #x to an object whose class did not declare it"
    );
}

#[test]
fn a_private_name_cannot_be_added_twice_to_one_object() {
    assert_eq!(
        message(
            "class B { constructor(o) { return o; } } class A extends B { #x = 1; } var o = {}; new A(o); new A(o)"
        ),
        "Cannot initialize #x twice on the same object"
    );
}

#[test]
fn a_private_member_cannot_be_added_to_a_non_extensible_object() {
    // The current specification (PrivateFieldAdd) and QuickJS agree; the older text allowed it.
    assert_eq!(
        message("class B { constructor(o) { return o; } } class A extends B { #x = 1; } new A(Object.preventExtensions({}))"),
        "Cannot define private member #x, object is not extensible"
    );
    assert_eq!(
        message("class B { constructor(o) { return o; } } class A extends B { #m() {} } new A(Object.freeze({}))"),
        "Cannot define private member #m, object is not extensible"
    );
}

#[test]
fn freezing_an_object_does_not_freeze_its_private_fields() {
    assert_eq!(
        ok("class A { #x = 1; inc() { return ++this.#x; } } var a = new A(); Object.freeze(a); a.inc(); a.inc()"),
        "3"
    );
}

#[test]
fn private_accessors_and_methods_report_what_is_missing() {
    assert_eq!(
        message("class A { get #p() { return 1; } t() { this.#p = 2; } } new A().t()"),
        "'#p' was defined without a setter"
    );
    assert_eq!(
        message("class A { set #p(v) {} t() { return this.#p; } } new A().t()"),
        "'#p' was defined without a getter"
    );
    assert_eq!(
        message("class A { #m() {} t() { this.#m = 1; } } new A().t()"),
        "Private method '#m' is not writable"
    );
}

#[test]
fn a_private_name_is_not_a_key_a_script_can_list_or_reach() {
    // A private field is stored as a symbol-keyed slot; nothing that lists keys may show it.
    let src = "class A { #x = 1; y = 2; } var a = new A(); \
               [Object.keys(a).length, Object.getOwnPropertyNames(a).length, \
                Object.getOwnPropertySymbols(a).length, Reflect.ownKeys(a).length, \
                Object.keys(Object.getOwnPropertyDescriptors(a)).length, \
                JSON.stringify(a), Object.entries({ ...a }).length].join()";
    assert_eq!(text(src), "1,1,0,1,1,{\"y\":2},1");
}

#[test]
fn each_class_evaluation_makes_its_own_private_names() {
    assert_eq!(
        text("function mk() { return class { #x = 1; static get(o) { return o.#x; } }; } \
            var A = mk(), B = mk(); var r = A.get(new A()); try { A.get(new B()); } catch (e) { r += e.constructor.name; } r"),
        "1TypeError"
    );
}

#[test]
fn private_names_of_a_class_the_script_only_names_in_a_dead_branch_still_resolve() {
    // A reference may come before the declaration; the whole body is checked at its end.
    assert_eq!(ok("class A { f(o) { return o.#x; } #x = 9; } new A().f(new A())"), "9");
}

#[test]
fn early_errors_for_private_names() {
    for src in [
        "class A { f() { return this.#y; } }",
        "function f(o) { return o.#x; }",
        "class A { #x; #x; }",
        "class A { #x; #x() {} }",
        "class A { get #x() {} get #x() {} }",
        "class A { static get #x() {} set #x(v) {} }",
        "class A { #constructor; }",
        "class A { #x; f() { delete this.#x; } }",
        "class A { #x; f() { delete (this.#x); } }",
        "class A { #x; } class B extends A { f() { super.#x; } }",
        "class A { # x; }",
        "class A { #x; f() { return #x; } }",
        "class A { #x; f(o) { return #x + o; } }",
        "class A { #x; f(o) { return 1 + #x in o; } }",
        "class A { #x; #y; f(o) { return #x in #y in o; } }",
        "class A extends (class { f(o) { return o.#x; } }) { #x; }",
    ] {
        syntax_error(src);
    }
}

#[test]
fn a_private_name_ends_with_the_brand_check_pattern() {
    assert_eq!(
        text("class A { #b; static is(o) { return #b in o; } } A.is(new A()) + ',' + A.is({}) + ',' + A.is(Object.create(new A()))"),
        "true,false,false"
    );
}

#[test]
fn static_blocks_run_in_order_with_static_fields() {
    assert_eq!(
        text("var log = []; class A { static a = log.push('a'); static { log.push('b'); } static c = log.push('c'); static { log.push('d'); } } log.join()"),
        "a,b,c,d"
    );
}

#[test]
fn a_static_block_has_this_as_the_class_and_its_own_var_scope() {
    assert_eq!(
        text("var v = 'outer'; class A { static { var v = 'inner'; this.got = v; } } A.got + ',' + v"),
        "inner,outer"
    );
    assert_eq!(ok("class A { static { this.same = this === A; } } A.same"), "true");
}

#[test]
fn new_target_is_undefined_in_a_static_block_and_arrows_in_it() {
    assert_eq!(
        text("class A { static { this.a = new.target; this.b = (() => new.target)(); } } String(A.a) + String(A.b)"),
        "undefinedundefined"
    );
}

#[test]
fn static_block_early_errors() {
    for src in [
        "class A { static { return; } }",
        "class A { static { await 1; } }",
        "class A { static { var await; } }",
        "class A { static { arguments; } }",
        "class A { static { let x; var x; } }",
        "class A { static { yield 1; } }",
        "class A { static { super(); } }",
    ] {
        syntax_error(src);
    }
}

#[test]
fn private_members_are_charged_against_the_memory_limit() {
    let src = "class A { #a = 1; #b = 2; #c = 3; } var keep = []; for (var i = 0; i < 200000; i++) keep.push(new A()); keep.length";
    let r = run_with(
        src,
        Limits {
            memory: 4 << 20,
            ..Limits::default()
        },
    );
    assert!(matches!(r.outcome, Outcome::Trap(Trap::OutOfMemory)), "{:?}", r.outcome);
}
