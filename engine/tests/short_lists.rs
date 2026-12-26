//! Lists that were long and are short do not keep the memory of the long ones. What an allocator sees does not
//! show it: a block that is cut off at its end leaves a gap that the next long list does not fit in, so the
//! memory of the process grows though little of it is in use.
#![cfg(target_os = "linux")]

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;

const LIMIT: u64 = 3_000_000;

/// The most memory this process has had, in bytes.
fn most() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("the status of the process");
    let line = status.lines().find(|l| l.starts_with("VmHWM:")).expect("a line for it");
    let kb: u64 = line.split_whitespace().nth(1).unwrap().parse().unwrap();
    kb * 1024
}

/// One test, as the figure is that of the whole process. Every program fills the memory it may count.
#[test]
fn what_lists_were_does_not_stay() {
    let before = most();
    for each in [
        "var s = [], t = []; for (var j = 0; j < 1000; j++) { s.push(j); t.push(j) } s.length = t.length = 3; k.push(s, t)",
        "var s = []; for (var j = 0; j < 257; j++) s.push(j); while (s.length > 3) s.pop(); k.push(s)",
        "var s = []; for (var j = 0; j < 257; j++) s.push(j); s.splice(3); k.push(s)",
        "var o = {}; for (var j = 0; j < 257; j++) o[j * 5] = j; for (var j = 0; j < 257; j++) delete o[j * 5]; k.push(o)",
        "var m = new Map; for (var j = 0; j < 257; j++) m.set(j, j); for (var j = 0; j < 254; j++) m.delete(j);
         for (var j = 0; j < 300; j++) { m.set(1000, 1); m.delete(1000) } k.push(m)",
        "var b = new ArrayBuffer(5000, { maxByteLength: 5000 }); b.resize(8); k.push(b)",
        "var g = (async function* () { for (var i = 0; i < 297; i++) yield 1; await new Promise(() => 0) })();
         for (var j = 0; j < 300; j++) g.next(); k.push(g); for (j = 0; j < 950; j++) await 0",
    ] {
        let limits = Limits {
            fuel: 1 << 40,
            memory: LIMIT,
        };
        let r = Vm::run(&format!("var k = []; (async () => {{ for (;;) {{ {each} }} }})()"), limits);
        assert!(matches!(r.outcome, Outcome::Trap(_)), "{each}: {:?}", r.outcome);
        let took = most() - before;
        assert!(took < 4 * LIMIT, "{each}: {took} bytes under a limit of {LIMIT}");
    }
}
