//! The real test262 harness files, when a checkout is available (TEST262=<path>).

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;

fn harness() -> Option<String> {
    let root = std::env::var("TEST262").ok()?;
    let mut s = String::new();
    for f in ["assert.js", "sta.js"] {
        s.push_str(&std::fs::read_to_string(format!("{root}/harness/{f}")).ok()?);
        s.push('\n');
    }
    Some(s)
}

fn run(src: String) -> Outcome {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || Vm::run(&src, Limits::default()).outcome)
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn assert_and_sta_load() {
    let Some(h) = harness() else { return };
    let o = run(format!("{h}\n1"));
    assert_eq!(o, Outcome::Ok { value: "1".into() }, "{o:?}");
}

#[test]
fn assert_passes_and_fails_correctly() {
    let Some(h) = harness() else { return };
    let o = run(format!(
        "{h}\nassert.sameValue(1, 1); assert(true); assert.notSameValue(1, 2); 7"
    ));
    assert_eq!(o, Outcome::Ok { value: "7".into() }, "{o:?}");
    let o = run(format!("{h}\nassert.sameValue(1, 2);"));
    assert!(matches!(&o, Outcome::Error { .. }), "{o:?}");
    let o = run(format!("{h}\nassert.throws(TypeError, function () {{ null.x; }}); 3"));
    assert_eq!(o, Outcome::Ok { value: "3".into() }, "{o:?}");
    let o = run(format!("{h}\nassert.compareArray([1, 2], [1, 2]); 4"));
    assert_eq!(o, Outcome::Ok { value: "4".into() }, "{o:?}");
}
