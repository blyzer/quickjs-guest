//! `with` where the engine follows the specification and QuickJS does not; `corpus/with.js` has what
//! they agree on.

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

#[test]
fn a_proxy_is_asked_again_before_it_is_read_or_written() {
    let setup = "var log = []; var p = new Proxy({ a: 1 }, { \
        has(t, k) { log.push('has:' + String(k)); return k in t }, \
        get(t, k) { log.push('get:' + String(k)); return t[k] }, \
        set(t, k, v) { log.push('set:' + String(k)); t[k] = v; return true } }); ";
    let found = "has:a,get:Symbol(Symbol.unscopables)";
    for (stmt, after) in [
        ("a", "has:a,get:a"),
        ("a = 2", "has:a,set:a"),
        ("a += 1", "has:a,get:a,has:a,set:a"),
        ("a++", "has:a,get:a,has:a,set:a"),
    ] {
        let src = format!("{setup} with (p) {{ {stmt} }} log.join()");
        assert_eq!(text(&src), format!("{found},{after}"), "{stmt}");
    }
}

#[test]
fn an_optional_call_takes_the_object_as_this() {
    assert_eq!(
        text("var o = { v: 'o', f() { return this.v } }; var r; with (o) { r = f?.() } r"),
        "o"
    );
}
