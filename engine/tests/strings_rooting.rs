//! Values a built-in holds while a conversion or a callback collects: each program of
//! `corpus/strings-rooting.js` runs without a stale handle. What they return is compared with
//! QuickJS by `tools/diff.mjs`; the ones that went wrong before are pinned here too.

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;

const CASES: &str = include_str!("../corpus/strings-rooting.js");

fn run(name: &str, src: &str) -> String {
    let r = Vm::run(src, Limits::default());
    assert!(r.collections > 0, "{name}: nothing was collected");
    match r.outcome {
        Outcome::Ok { value } => value,
        other => panic!("{name}: {other:?}"),
    }
}

#[test]
fn a_collection_in_user_code_frees_nothing_a_built_in_still_holds() {
    let mut results = Vec::new();
    for case in CASES.split("//// ").skip(1) {
        let (name, src) = case.split_once('\n').expect("a name, then a program");
        results.push((name, run(name, src)));
    }
    assert!(results.len() >= 30);
    for (start, want) in [
        ("concat: each", "\"ax1x2x3\""),
        ("normalize:", "\"ab1\""),
        ("padEnd: the length", "\"ab1\""),
        ("padStart: an empty", "\"ab1\""),
        ("repeat: a count", "\"ab1\""),
        ("replace: the pattern", "\"ab1\""),
        ("replaceAll: the replacement", "\"ab1\""),
        ("replaceAll: the replacer drops", "\"4ababb4ababb\""),
        ("RegExp: the flags", "\"a1gi\""),
        ("filter:", "5"),
        ("find:", "5"),
        ("findLast:", "5"),
        ("Array.from:", "2"),
    ] {
        let (_, got) = results
            .iter()
            .find(|(n, _)| n.starts_with(start))
            .unwrap_or_else(|| panic!("no case {start}"));
        assert_eq!(got, want, "{start}");
    }
}
