//! The test262 runner against the committed sample: its classification, its
//! saved results, and the baseline ratchet.

use std::path::PathBuf;
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_t262")
}

fn sample() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("test262-sample")
}

fn tmp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("fabric-t262-{}-{name}", std::process::id()))
}

#[test]
fn classifies_the_sample_the_way_the_baseline_says() {
    let out = tmp("results.tsv");
    let run = Command::new(bin())
        .args(["--jobs", "3", "--save"])
        .arg(&out)
        .arg(sample())
        .output()
        .expect("run t262");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let got = std::fs::read_to_string(&out).unwrap();
    let want = std::fs::read_to_string(sample().join("baseline.tsv")).unwrap();
    let body = |s: &str| s.lines().filter(|l| !l.starts_with('#')).collect::<Vec<_>>().join("\n");
    assert_eq!(
        body(&got),
        body(&want),
        "results drifted from test262-sample/baseline.tsv"
    );
    let _ = std::fs::remove_file(out);
}

#[test]
fn the_baseline_ratchet_fails_on_a_regression_and_not_on_a_gain() {
    // Claim a test passed that really fails: running against it is a regression.
    let claimed = tmp("claimed.tsv");
    let want = std::fs::read_to_string(sample().join("baseline.tsv")).unwrap();
    let doctored = want.replace(
        "fail\tlanguage/fail-wrong-result.js",
        "pass\tlanguage/fail-wrong-result.js",
    );
    assert_ne!(doctored, want);
    std::fs::write(&claimed, doctored).unwrap();
    let run = Command::new(bin())
        .arg("--baseline")
        .arg(&claimed)
        .arg(sample())
        .output()
        .expect("run t262");
    assert_eq!(run.status.code(), Some(1), "{}", String::from_utf8_lossy(&run.stdout));
    assert!(String::from_utf8_lossy(&run.stdout).contains("REGRESSION language/fail-wrong-result.js"));
    // The committed baseline: no regression, exit 0.
    let ok = Command::new(bin())
        .arg("--baseline")
        .arg(sample().join("baseline.tsv"))
        .arg(sample())
        .output()
        .expect("run t262");
    assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stdout));
    // A baseline that says everything failed: only gains.
    let low = tmp("low.tsv");
    std::fs::write(&low, want.replace("pass\t", "fail\t")).unwrap();
    let gain = Command::new(bin())
        .arg("--baseline")
        .arg(&low)
        .arg(sample())
        .output()
        .expect("run t262");
    assert!(gain.status.success());
    assert!(String::from_utf8_lossy(&gain.stdout).contains("newly passing"));
    let _ = std::fs::remove_file(claimed);
    let _ = std::fs::remove_file(low);
}

#[test]
fn filters_and_missing_roots_are_reported() {
    let run = Command::new(bin())
        .arg(sample())
        .arg("pass-loop")
        .output()
        .expect("run t262");
    let text = String::from_utf8_lossy(&run.stdout);
    assert!(text.contains("1 tests under"), "{text}");
    let none = Command::new(bin())
        .arg(sample())
        .arg("no-such-test-anywhere")
        .output()
        .expect("run t262");
    assert_eq!(none.status.code(), Some(64));
    let missing = Command::new(bin())
        .arg("/definitely/not/a/checkout")
        .output()
        .expect("run t262");
    assert_eq!(missing.status.code(), Some(64));
    // A directory that a checkout lacks is no directory whose tests all pass.
    let no_dir = Command::new(bin())
        .args(["--dir", "language", "--dir", "nowhere"])
        .arg(sample())
        .output()
        .expect("run t262");
    assert_eq!(no_dir.status.code(), Some(64));
}
