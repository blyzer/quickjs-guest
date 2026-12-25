//! Assigning a property to a primitive goes through its prototype.

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;

fn value(r: Outcome) -> String {
    match r {
        Outcome::Ok { value } => value.trim_matches('"').to_string(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_strings_own_characters_hide_a_setter_on_the_prototype() {
    // QuickJS calls the setter for `"a"[0]` too.
    let src = r#"var n = 0; Object.defineProperty(String.prototype, "0", { set: function () { n++ } });
        "a"[0] = 1; ""[0] = 2; n"#;
    assert_eq!(value(Vm::run(src, Limits::default()).outcome), "1");
}

#[test]
fn the_receiver_and_value_survive_a_collection_in_the_trap() {
    let src = r#"var got = [];
        Object.setPrototypeOf(String.prototype, new Proxy({}, {
            set: function (t, k, v, r) { var junk = []; for (var i = 0; i < 50; i++) junk.push({ i: "" + i });
                got.push(k, v.a, typeof r, "" + r); return true }
        }));
        var suffix = "!"; ("re" + suffix)["ke" + suffix] = { a: "va" + suffix }; got.join()"#;
    let r = Vm::run_steps_with(&[src], Limits::default(), true);
    assert_eq!(value(r.outcome), "ke!,va!,string,re!");
}
