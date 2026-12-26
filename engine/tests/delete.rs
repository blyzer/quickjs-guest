//! Deleting from large objects: the keys that are left, their order, the accounting, and that the
//! work is in proportion to the fuel, whatever the size of the object.

use fabric_engine::atom::Atom;
use fabric_engine::budget::Budget;
use fabric_engine::heap::Heap;
use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::shape::PropFlags;
use fabric_engine::value::Value;
use fabric_engine::vm::Vm;

fn check(h: &Heap) {
    h.verify().expect("heap is consistent");
    assert_eq!(h.recount(), h.budget.mem_used(), "accounting matches the cells");
}

fn names(h: &mut Heap, prefix: &str, n: usize) -> Vec<Atom> {
    (0..n).map(|i| h.intern(&format!("{prefix}{i}")).unwrap()).collect()
}

/// The keys moved by `work` on an object with these `n` keys, and the calls it made.
fn moved(n: usize, work: impl Fn(&mut Heap, fabric_engine::arena::Handle<fabric_engine::value::Obj>, &[Atom])) -> u64 {
    let mut h = Heap::new(Budget::unlimited());
    let o = h.new_object(None).unwrap();
    let keys = names(&mut h, "k", n);
    for k in &keys {
        h.set(o, *k, Value::Null).unwrap();
    }
    let before = h.stats.keys_moved;
    work(&mut h, o, &keys);
    check(&h);
    h.stats.keys_moved - before
}

#[test]
fn deleting_moves_a_bounded_number_of_keys_per_call() {
    for n in [1000, 5000, 20_000] {
        let each = n as u64;
        let front = moved(n, |h, o, ks| ks.iter().for_each(|k| assert!(h.delete(o, *k).unwrap())));
        let back = moved(n, |h, o, ks| {
            ks.iter().rev().for_each(|k| assert!(h.delete(o, *k).unwrap()))
        });
        let random = moved(n, |h, o, ks| {
            (0..n).for_each(|i| assert!(h.delete(o, ks[i * 7919 % n]).unwrap()))
        });
        let one = moved(n, |h, o, ks| {
            for _ in 0..n {
                h.delete(o, ks[5]).unwrap();
                h.set(o, ks[5], Value::Null).unwrap();
            }
        });
        let turn = moved(n, |h, o, ks| {
            for k in ks {
                h.delete(o, *k).unwrap();
                h.set(o, *k, Value::Null).unwrap();
            }
        });
        for (what, got) in [
            ("front", front),
            ("back", back),
            ("random", random),
            ("one key", one),
            ("in turn", turn),
        ] {
            assert!(got <= 6 * each, "{what} of {n}: {got} keys moved");
        }
    }
}

#[test]
fn adding_and_deleting_at_any_size_does_not_compact_every_time() {
    // Every size around the ones where the index grows.
    for n in (9..40).chain(60..70).chain(120..135).chain(250..262).chain(1020..1030) {
        let pairs = 4000;
        let got = moved(n, |h, o, ks| {
            for i in 0..pairs {
                h.delete(o, ks[i % n]).unwrap();
                h.set(o, ks[i % n], Value::Null).unwrap();
            }
        });
        // At 9 keys each deletion goes back to a plain list of 8, which is a constant.
        assert!(got <= 10 * pairs as u64, "{n} keys: {got} moved for {pairs} pairs");
    }
}

#[test]
fn a_large_object_matches_a_plain_list_under_random_edits() {
    for seed in 1..=6u64 {
        let mut h = Heap::new(Budget::unlimited());
        let o = h.new_object(None).unwrap();
        let atoms = names(&mut h, "n", 300);
        for a in &atoms {
            h.add_root(Value::Symbol(*a));
        }
        let mut model: Vec<(Atom, f64, PropFlags)> = Vec::new();
        let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        for step in 0..6000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            // Mostly adding, then mostly deleting, in turns, so the object grows and empties.
            let deleting = (x >> 32) % 10 < if step / 500 % 2 == 0 { 3 } else { 8 };
            let a = atoms[(x % 300) as usize];
            let at = model.iter().position(|m| m.0 == a);
            if deleting {
                assert!(h.delete(o, a).unwrap());
                if let Some(at) = at {
                    model.remove(at);
                }
            } else {
                let flags = PropFlags(if x >> 40 & 3 == 0 { 4 } else { 7 });
                h.define(o, a, Value::Number(step as f64), flags).unwrap();
                match at {
                    Some(at) => model[at] = (a, step as f64, flags),
                    None => model.push((a, step as f64, flags)),
                }
            }
            if step % 97 == 0 {
                h.collect(&[Value::Object(o)], &atoms);
            }
            if step % 13 == 0 {
                check(&h);
                let want: Vec<Atom> = model.iter().map(|m| m.0).collect();
                assert_eq!(h.own_keys(o).unwrap(), want);
                assert_eq!(h.has_no_own(o), model.is_empty());
                for a in &atoms {
                    let got = h.get_own(o, *a).map(|(v, f)| match v {
                        Value::Number(n) => (n, f),
                        other => panic!("{other:?}"),
                    });
                    assert_eq!(got, model.iter().find(|m| m.0 == *a).map(|m| (m.1, m.2)));
                }
            }
        }
    }
}

#[test]
fn a_shape_with_many_children_finds_each_and_forgets_the_dead() {
    let mut h = Heap::new(Budget::unlimited());
    let keys = names(&mut h, "only", 200);
    for a in &keys {
        h.add_root(Value::Symbol(*a));
    }
    let one = |h: &mut Heap, k: Atom, flags: PropFlags| {
        let o = h.new_object(None).unwrap();
        h.define(o, k, Value::Null, flags).unwrap();
        o
    };
    let first: Vec<_> = keys.iter().map(|k| one(&mut h, *k, PropFlags::DEFAULT)).collect();
    let kept: Vec<Value> = first.iter().step_by(3).map(|o| Value::Object(*o)).collect();
    for round in 0..2 {
        for (i, k) in keys.iter().enumerate().filter(|(i, _)| round == 0 || i % 3 == 0) {
            let (same, other) = (one(&mut h, *k, PropFlags::DEFAULT), one(&mut h, *k, PropFlags(0)));
            assert_eq!(h.shape_of(same), h.shape_of(first[i]));
            assert_ne!(h.shape_of(other), h.shape_of(first[i]));
        }
        h.collect(&kept, &keys);
        check(&h);
        assert_eq!(h.shape_len() as usize, 1 + kept.len());
    }
}

#[test]
fn a_deleted_key_keeps_nothing_alive() {
    let mut h = Heap::new(Budget::unlimited());
    let o = h.new_object(None).unwrap();
    for k in names(&mut h, "k", 100) {
        h.set(o, k, Value::Null).unwrap();
    }
    h.collect(&[Value::Object(o)], &[]);
    let (objects, atoms, used) = (h.object_len(), h.atoms.len(), h.budget.mem_used());
    let gone = h.intern("gone").unwrap();
    let held = h.new_object(None).unwrap();
    h.set(o, gone, Value::Object(held)).unwrap();
    assert!(h.delete(o, gone).unwrap());
    h.collect(&[Value::Object(o)], &[]);
    check(&h);
    // The deleted key itself counts until the keys are packed: 8 bytes, 16 in the index and a slot of 16.
    assert_eq!(
        (h.object_len(), h.atoms.len(), h.budget.mem_used()),
        (objects, atoms, used + 40)
    );
}

fn fuel(src: &str) -> u64 {
    let r = Vm::run(src, Limits::default());
    assert!(matches!(r.outcome, Outcome::Ok { .. }), "{src}: {:?}", r.outcome);
    r.fuel_used
}

#[test]
fn repeated_work_on_a_long_list_of_elements_or_prototypes_is_charged() {
    // `n` times the size costs at least n/16 more fuel for each call.
    for (make, call) in [
        (
            "var o = []; for (var i = 0; i < N; i++) o.push(i); Object.preventExtensions(o);",
            "Object.isFrozen(o)",
        ),
        (
            "var o = Object.preventExtensions(new Uint8Array(N));",
            "Object.isFrozen(o)",
        ),
        (
            "var o = Object.preventExtensions(new String('x'.repeat(N)));",
            "Object.isSealed(o)",
        ),
        (
            "var p = {}; for (var i = 0; i < N; i++) p = Object.create(p);",
            "Object.setPrototypeOf({}, p)",
        ),
    ] {
        let cost = |n: usize| {
            let make = make.replace('N', &n.to_string());
            let run = |times: u32| fuel(&format!("{make} for (var j = 0; j < {times}; j++) {call}; 0"));
            run(20) - run(10)
        };
        let (short, long) = (cost(16), cost(8016));
        assert!(long >= short + 10 * 8000 / 16, "{call}: {short} {long}");
    }
}

#[test]
fn cutting_a_sparse_array_removes_every_element_past_the_end() {
    // Not in the corpus: QuickJS leaves some of them (`879,885,...` here) in the array.
    let src = "var a = []; a[1000000] = 'end'; for (var i = 0; i < 300; i++) a[i * 3] = i; \
        for (var i = 0; i < 300; i += 2) delete a[i * 3]; a.length = 100; Object.keys(a).slice(-3).join() + ':' + a.length";
    match Vm::run(src, Limits::default()).outcome {
        Outcome::Ok { value } => assert_eq!(value, "\"87,93,99:100\""),
        other => panic!("{other:?}"),
    }
}
