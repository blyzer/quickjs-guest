//! Heap, collector, atoms, strings, shapes and accounting.

use fabric_engine::budget::{Budget, Trap};
use fabric_engine::chars::{Chars, Units};
use fabric_engine::heap::{Heap, SetResult, DICT_THRESHOLD};
use fabric_engine::shape::PropFlags;
use fabric_engine::value::Value;

fn heap() -> Heap {
    Heap::new(Budget::unlimited())
}

fn check(h: &Heap) {
    h.verify().expect("heap is consistent");
    assert_eq!(h.recount(), h.budget.mem_used(), "accounting matches the cells");
}

#[test]
fn collector_frees_unreachable_and_keeps_reachable() {
    let mut h = heap();
    let keep = h.new_object(None).unwrap();
    let k = h.intern("k").unwrap();
    let s = h.new_str_from("kept string").unwrap();
    h.set(keep, k, Value::String(s)).unwrap();
    let inner = h.new_object(None).unwrap();
    let j = h.intern("j").unwrap();
    h.set(keep, j, Value::Object(inner)).unwrap();
    for i in 0..100 {
        let o = h.new_object(None).unwrap();
        let a = h.intern(&format!("garbage{i}")).unwrap();
        h.set(o, a, Value::Number(i as f64)).unwrap();
        h.new_str_from("garbage text that is not referenced").unwrap();
    }
    let before = h.budget.mem_used();
    h.collect(&[Value::Object(keep)], &[]);
    check(&h);
    assert!(h.budget.mem_used() < before);
    assert_eq!(h.object_len(), 2);
    assert_eq!(h.string_len(), 1);
    match h.get_own(keep, k).unwrap().0 {
        Value::String(t) => assert_eq!(h.to_rust_string(t).unwrap(), "kept string"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn cycles_are_collected() {
    let mut h = heap();
    let a = h.new_object(None).unwrap();
    let b = h.new_object(None).unwrap();
    let n = h.intern("n").unwrap();
    h.set(a, n, Value::Object(b)).unwrap();
    h.set(b, n, Value::Object(a)).unwrap();
    h.collect(&[], &[]);
    check(&h);
    assert_eq!(h.object_len(), 0);
}

#[test]
fn persistent_roots_survive() {
    let mut h = heap();
    let o = h.new_object(None).unwrap();
    let id = h.add_root(Value::Object(o));
    h.collect(&[], &[]);
    assert_eq!(h.object_len(), 1);
    h.remove_root(id);
    h.collect(&[], &[]);
    assert_eq!(h.object_len(), 0);
    check(&h);
}

#[test]
fn stale_handles_are_detected_not_aliased() {
    let mut h = heap();
    let old = h.new_object(None).unwrap();
    h.collect(&[], &[]);
    let fresh = h.new_object(None).unwrap();
    assert_eq!(old.index(), fresh.index(), "the slot was reused");
    assert_ne!(old, fresh, "but the generation differs");
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| h.proto_of(old)));
    assert!(
        r.is_err(),
        "using a stale handle panics instead of reading the new object"
    );
}

#[test]
fn atoms_are_interned_and_collected() {
    let mut h = heap();
    let a = h.intern("name").unwrap();
    let b = h.intern("name").unwrap();
    assert_eq!(a, b);
    let c = h.intern("other").unwrap();
    assert_ne!(a, c);
    let perm = h.intern_permanent("always").unwrap();
    let held = h.new_object(None).unwrap();
    h.set(held, a, Value::Null).unwrap();
    h.collect(&[Value::Object(held)], &[]);
    check(&h);
    assert!(h.atoms.is_live(a), "named by a live shape");
    assert!(h.atoms.is_live(perm), "permanent");
    assert!(!h.atoms.is_live(c), "nothing names it");
    // An atom can be kept alive explicitly across a collection.
    let d = h.intern("pinned").unwrap();
    h.collect(&[], &[d]);
    assert!(h.atoms.is_live(d));
}

#[test]
fn latin1_and_utf16_are_canonical() {
    assert!(matches!(Chars::from_text("abc").view(), Units::Latin1(_)));
    assert!(matches!(Chars::from_text("caf\u{e9}").view(), Units::Latin1(_)));
    assert!(matches!(Chars::from_text("\u{20ac}").view(), Units::Utf16(_)));
    assert_eq!(Chars::from_units(&[0x61, 0x62]), Chars::from_text("ab"));
    let mut h = heap();
    let a = h.intern("\u{e9}").unwrap();
    let b = h.intern_chars(&Chars::from_units(&[0xe9])).unwrap();
    assert_eq!(a, b);
}

#[test]
fn ropes_flatten_without_recursion_and_account_exactly() {
    let mut h = heap();
    let piece = h.new_str_from("0123456789abcdef0123456789abcdef").unwrap();
    let mut s = piece;
    for _ in 0..50_000 {
        s = h.concat(s, piece).unwrap();
    }
    assert_eq!(h.str_len(s), 32 * 50_001);
    let flat = h.flat(s).unwrap();
    assert_eq!(flat.len(), 32 * 50_001);
    assert_eq!(flat.unit(32), b'0' as u16);
    h.collect(&[Value::String(s)], &[]);
    check(&h);
    assert_eq!(
        h.string_len(),
        1,
        "only the flattened result; the pieces it was built from are garbage"
    );
}

#[test]
fn ropes_widen_when_a_leaf_is_utf16() {
    let mut h = heap();
    let a = h.new_str_from("0123456789abcdef0123456789abcdef").unwrap();
    let b = h.new_str_from("\u{20ac}\u{20ac}").unwrap();
    let s = h.concat(a, b).unwrap();
    let flat = h.flat(s).unwrap();
    assert!(matches!(flat.view(), Units::Utf16(_)));
    assert_eq!(flat.len(), 34);
    assert_eq!(flat.unit(32), 0x20ac);
    check(&h);
}

#[test]
fn shapes_are_shared_and_transitions_are_weak() {
    let mut h = heap();
    let (x, y) = (h.intern("x").unwrap(), h.intern("y").unwrap());
    let a = h.new_object(None).unwrap();
    let b = h.new_object(None).unwrap();
    for o in [a, b] {
        h.set(o, x, Value::Number(1.0)).unwrap();
        h.set(o, y, Value::Number(2.0)).unwrap();
    }
    assert_eq!(
        h.shape_of(a),
        h.shape_of(b),
        "same keys in the same order share a shape"
    );
    let z = h.intern("z").unwrap();
    let c = h.new_object(None).unwrap();
    h.set(c, y, Value::Number(1.0)).unwrap();
    h.set(c, x, Value::Number(1.0)).unwrap();
    assert_ne!(h.shape_of(a), h.shape_of(c), "a different order is a different shape");
    h.set(c, z, Value::Null).unwrap();
    let shapes_with_all = h.shape_len();
    h.collect(&[Value::Object(a), Value::Object(b)], &[]);
    check(&h);
    assert!(h.shape_len() < shapes_with_all, "c's shapes were freed");
    // The shared transition still works after pruning.
    let d = h.new_object(None).unwrap();
    h.set(d, x, Value::Number(1.0)).unwrap();
    h.set(d, y, Value::Number(1.0)).unwrap();
    assert_eq!(h.shape_of(a), h.shape_of(d));
}

#[test]
fn many_properties_move_to_a_private_indexed_shape() {
    let mut h = heap();
    let o = h.new_object(None).unwrap();
    let mut atoms = Vec::new();
    for i in 0..(DICT_THRESHOLD * 4) {
        let a = h.intern(&format!("key{i}")).unwrap();
        atoms.push(a);
        h.set(o, a, Value::Number(i as f64)).unwrap();
    }
    for (i, a) in atoms.iter().enumerate() {
        assert!(matches!(h.get_own(o, *a), Some((Value::Number(n), _)) if n == i as f64));
    }
    assert!(!h.shape(h.shape_of(o)).shared);
    check(&h);
    // Building it did not create a shape per key.
    assert!(h.shape_len() < DICT_THRESHOLD as u32 + 5, "{}", h.shape_len());
}

#[test]
fn delete_keeps_order_and_isolates_the_object() {
    let mut h = heap();
    let (a, b, c) = (h.intern("a").unwrap(), h.intern("b").unwrap(), h.intern("c").unwrap());
    let o = h.new_object(None).unwrap();
    let p = h.new_object(None).unwrap();
    for obj in [o, p] {
        for (k, v) in [(a, 1.0), (b, 2.0), (c, 3.0)] {
            h.set(obj, k, Value::Number(v)).unwrap();
        }
    }
    assert!(h.delete(o, b).unwrap());
    assert_eq!(h.own_keys(o).unwrap(), vec![a, c]);
    assert_eq!(h.own_keys(p).unwrap(), vec![a, b, c], "the other object is untouched");
    assert!(matches!(h.get_own(o, c), Some((Value::Number(n), _)) if n == 3.0));
    assert!(h.get_own(o, b).is_none());
    check(&h);
}

#[test]
fn own_keys_put_array_indices_first() {
    let mut h = heap();
    let o = h.new_object(None).unwrap();
    for k in ["b", "10", "a", "2", "1", "x1", "4294967295"] {
        let a = h.intern(k).unwrap();
        h.set(o, a, Value::Null).unwrap();
    }
    let keys: Vec<String> = h
        .own_keys(o)
        .unwrap()
        .iter()
        .map(|a| h.atom_chars(*a).to_rust_string())
        .collect();
    assert_eq!(keys, ["1", "2", "10", "b", "a", "x1", "4294967295"]);
}

#[test]
fn flags_are_enforced() {
    let mut h = heap();
    let o = h.new_object(None).unwrap();
    let ro = h.intern("ro").unwrap();
    h.define(o, ro, Value::Number(1.0), PropFlags(PropFlags::ENUMERABLE))
        .unwrap();
    assert_eq!(h.set(o, ro, Value::Number(2.0)).unwrap(), SetResult::ReadOnly);
    assert!(matches!(h.get_own(o, ro), Some((Value::Number(n), _)) if n == 1.0));
    assert!(!h.delete(o, ro).unwrap(), "not configurable");
    // A read-only property on the prototype blocks assignment on the child.
    let child = h.new_object(Some(o)).unwrap();
    assert_eq!(h.set(child, ro, Value::Number(3.0)).unwrap(), SetResult::ReadOnly);
    check(&h);
}

#[test]
fn memory_limit_is_exact_and_fails_cleanly() {
    let mut h = Heap::new(Budget::new(u64::MAX, 4096));
    let mut made = 0;
    loop {
        match h.new_object(None) {
            Ok(_) => made += 1,
            Err(t) => {
                assert_eq!(t, Trap::OutOfMemory);
                break;
            }
        }
    }
    assert!(made > 10);
    check(&h);
    assert!(h.budget.mem_used() <= 4096);
    h.collect(&[], &[]);
    assert!(h.new_object(None).is_ok(), "collecting frees room");
}

#[test]
fn fuel_limit_stops_allocation() {
    let mut h = Heap::new(Budget::new(50, u64::MAX));
    let mut r = Ok(());
    for _ in 0..100 {
        r = h.new_object(None).map(|_| ());
        if r.is_err() {
            break;
        }
    }
    assert_eq!(r, Err(Trap::OutOfFuel));
}

#[test]
fn a_long_list_of_roots_is_paid_for_at_every_collection() {
    // Native code can hold the same names or values many times over, next to a tiny heap.
    let mut h = heap();
    let a = h.intern("name").unwrap();
    let mut cost = |roots: usize, atoms: usize| {
        let before = h.budget.fuel_used();
        h.collect(&vec![Value::Null; roots], &vec![a; atoms]);
        h.budget.fuel_used() - before
    };
    assert_eq!((cost(0, 0), cost(2000, 2000)), (0, 0));
    for (roots, atoms) in [(1 << 20, 0), (0, 1 << 20), (1 << 19, 1 << 19)] {
        assert!(cost(roots, atoms) >= 1 << 15, "{roots} {atoms}");
    }
}

#[test]
fn accounting_stays_exact_through_a_churn() {
    let mut h = heap();
    let root = h.new_object(None).unwrap();
    let id = h.add_root(Value::Object(root));
    for round in 0..20 {
        for i in 0..200 {
            let o = h.new_object(Some(root)).unwrap();
            let a = h.intern(&format!("p{}", (i * 7 + round) % 40)).unwrap();
            let s = h
                .new_str_from(&format!("value-{round}-{i}-padding-padding-padding-padding"))
                .unwrap();
            h.set(o, a, Value::String(s)).unwrap();
            if i % 10 == 0 {
                let k = h.intern(&format!("keep{round}_{i}")).unwrap();
                h.set(root, k, Value::Object(o)).unwrap();
            }
            if i % 25 == 0 {
                let k = k_of(&mut h, round, i);
                h.delete(root, k).unwrap();
            }
        }
        h.collect(&[], &[]);
        check(&h);
    }
    h.remove_root(id);
}

fn k_of(h: &mut Heap, round: i32, i: i32) -> fabric_engine::atom::Atom {
    h.intern(&format!("keep{round}_{}", i - i % 10)).unwrap()
}

#[test]
fn the_fingerprint_is_deterministic() {
    let a = fabric_engine::selftest::heap_workload();
    let b = fabric_engine::selftest::heap_workload();
    assert_eq!(a, b);
    // Golden: if this changes, the cost model or the collector changed. Update it
    // deliberately, and check the wasm32 build still agrees (see docs).
    assert_eq!(a, GOLDEN, "fingerprint is {a:#018x}");
}

const GOLDEN: u64 = 0x9a730b6e2ed82b51;

/// The language-level workload: counters and fingerprint pinned.
#[test]
fn the_language_workload_is_pinned() {
    let a = fabric_engine::selftest::lang_workload();
    let b = fabric_engine::selftest::lang_workload();
    assert_eq!(a, b);
    assert_eq!(a, LANG_GOLDEN, "(fuel, peak, fingerprint) = {:#x?}", a);
}

const LANG_GOLDEN: (u64, u64, u64) = (0x20090, 0x100036, 0xed62_14f7_d062_cd75);

#[test]
fn environments_arrays_and_accessors_are_traced_and_accounted() {
    use fabric_engine::value::{Class, GenState};
    let mut h = heap();
    let inner = h.new_object(None).unwrap();
    let outer_env = h.new_env(None, 2).unwrap();
    let env = h.new_env(Some(outer_env), 3).unwrap();
    assert!(h.env_get(env, 1).is_empty(), "a new binding is uninitialized");
    h.env_set(env, 1, Value::Object(inner));
    h.env_set(outer_env, 0, Value::Number(7.0));
    let arr = h.new_object_of(None, Class::array(Vec::new())).unwrap();
    h.array_set(arr, 3, Value::Number(1.0)).unwrap();
    assert_eq!(h.array_len(arr), 4);
    assert!(
        h.array_get(arr, 0).is_empty(),
        "elements below the written index are holes"
    );
    let getter = h.new_object(None).unwrap();
    let target = h.new_object(None).unwrap();
    let g = h.intern("g").unwrap();
    h.define_accessor(target, g, Some(getter), None, PropFlags(PropFlags::CONFIGURABLE))
        .unwrap();
    let f = h
        .new_object_of(
            None,
            Class::Generator(Box::new(GenState {
                env: Some(env),
                ..GenState::running()
            })),
        )
        .unwrap();
    check(&h);
    // Only the frame of a generator and the accessor holder are roots: the scope chain, the
    // object in it, and the getter must all survive.
    h.collect(&[Value::Object(f), Value::Object(target)], &[]);
    check(&h);
    assert_eq!(
        h.object_len(),
        7,
        "f, env, outer_env, inner, target, the accessor pair, getter"
    );
    assert!(!h.env_get(env, 1).is_empty());
    assert!(matches!(h.env_get(outer_env, 0), Value::Number(n) if n == 7.0));
    let (get, set) = h.accessor_of(target, g).unwrap();
    assert!(get.is_some() && set.is_none());
    // An unreachable array is freed with its elements.
    h.collect(&[Value::Object(target)], &[]);
    check(&h);
    assert_eq!(h.object_len(), 3, "target, pair and getter remain");
}

#[test]
fn array_growth_is_charged_and_shrinking_refunds() {
    use fabric_engine::value::{Class, BLOCK};
    let mut h = Heap::new(Budget::new(10_000_000, 4096));
    let arr = h.new_object_of(None, Class::array(Vec::new())).unwrap();
    let before = h.budget.mem_used();
    h.array_resize(arr, 100).unwrap();
    assert_eq!(h.budget.mem_used(), before + BLOCK + 100 * 16);
    check(&h);
    h.array_resize(arr, 10).unwrap();
    assert_eq!(h.budget.mem_used(), before + BLOCK + 10 * 16);
    check(&h);
    assert_eq!(
        h.array_resize(arr, 1_000_000),
        Err(Trap::OutOfMemory),
        "growth past the limit traps"
    );
}
