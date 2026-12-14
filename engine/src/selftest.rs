//! Workloads whose results must be identical on every platform. The unit tests
//! pin them to golden values, and the wasm32 probe (`probe/`) runs the same code
//! so native and wasm32 can be compared byte for byte.

use crate::budget::Budget;
use crate::heap::Heap;
use crate::lang::{run, Limits, Outcome};
use crate::value::Value;

/// A scripted allocation, mutation and collection sequence; returns the heap
/// fingerprint.
pub fn heap_workload() -> u64 {
    let mut h = Heap::new(Budget::new(u64::MAX, 1 << 30));
    let root = h.new_object(None).expect("object");
    let id = h.add_root(Value::Object(root));
    let mut prev = root;
    for i in 0..500u32 {
        let o = h.new_object(Some(prev)).expect("object");
        let name = h.intern(&format!("n{}", i % 37)).expect("atom");
        let s = h.new_str_from(&format!("s{i}")).expect("string");
        h.set(o, name, Value::String(s)).expect("set");
        let depth = h.intern("depth").expect("atom");
        h.set(o, depth, Value::Number(i as f64)).expect("set");
        if i % 5 == 0 {
            prev = o;
            let k = h.intern(&format!("link{i}")).expect("atom");
            h.set(root, k, Value::Object(o)).expect("set");
        }
        if i % 97 == 96 {
            h.collect(&[], &[]);
        }
    }
    h.collect(&[], &[]);
    h.verify().expect("consistent heap");
    let fp = h.fingerprint();
    h.remove_root(id);
    fp
}

/// The program [`lang_workload`] runs: shapes, dictionaries, strings, ropes and
/// several collections.
pub const LANG_PROGRAM: &str = "var o = {}; var i = 0; var s = '';
while (i < 2000) {
  o['k' + (i % 150)] = i;
  o = {n: o, v: i, t: 'x' + i};
  s = s + 'abcdefghij';
  if (i % 100 === 0) { o = {}; }
  i = i + 1;
}
s.length + i";

/// Fuel used, peak memory and heap fingerprint of [`LANG_PROGRAM`]; the result
/// value is checked, so a wrong answer cannot hide behind equal counters.
pub fn lang_workload() -> (u64, u64, u64) {
    let r = run(
        LANG_PROGRAM,
        Limits {
            fuel: u64::MAX,
            memory: 8 * 1024 * 1024,
        },
    );
    match &r.outcome {
        Outcome::Ok { value } => assert_eq!(value, "22000"),
        other => panic!("{other:?}"),
    }
    assert!(r.collections > 0, "the workload must exercise the collector");
    (r.fuel_used, r.mem_peak, r.fingerprint)
}
