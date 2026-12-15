//! What a caller can observe of the cost model must not move when the interpreter gets faster:
//! the outcome, the fuel spent, the peak memory, the number of collections and the heap
//! fingerprint, under any fuel or memory limit. This runs programs under many fuel limits (every
//! limit near the exact cost and a spread of the rest, with collections and out-of-memory among
//! them) and compares a digest of those at the end of each run with digests recorded from the
//! engine as it was (`tests/golden/fuel-exact.txt`). An optimization that charges fuel in
//! advance, skips a lookup, or moves the collector's check changes a digest if it changes where a
//! trap lands or when a collection runs.
//!
//! Paying fuel in chunks of 256 instructions was tried against this test and passed it: the
//! digests did not move. It cut native instructions retired by 2.9% but gave no wall-time gain on
//! wasm32 (and `sieve` ran about 6% slower), so it was not kept; see docs/vs-quickjs.md.
//!
//! To record the digests again (only when the cost model is changed on purpose):
//!   UPDATE_GOLDEN=1 cargo test --release --test fuel_exact

use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::run;

struct Case {
    name: &'static str,
    src: &'static str,
    memory: u64,
}

const BIG: u64 = 1 << 30;

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "arithmetic loop",
            src: "var s = 0; for (var i = 0; i < 60; i++) { s += i * 2; } s",
            memory: BIG,
        },
        Case {
            name: "property reads and writes",
            src: "var o = {x: 1, y: 2}; var t = 0; for (var i = 0; i < 40; i++) { o.x = o.x + i; t += o.y; o.y++; } t + o.x",
            memory: BIG,
        },
        Case {
            name: "method on a prototype",
            src: "function P() { this.n = 0; } P.prototype.inc = function () { this.n++; }; var p = new P(); for (var i = 0; i < 30; i++) p.inc(); p.n",
            memory: BIG,
        },
        Case {
            name: "recursion",
            src: "function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); } fib(9)",
            memory: BIG,
        },
        Case {
            name: "exceptions",
            src: "var c = 0; for (var i = 0; i < 25; i++) { try { if (i % 3 == 0) throw new Error('e' + i); c++; } catch (e) { c += 2; } } c",
            memory: BIG,
        },
        Case {
            name: "allocation and collection",
            src: "var keep = []; for (var i = 0; i < 3000; i++) { var o = {a: i, b: 's' + i, c: [i, i]}; if (i % 500 == 0) keep.push(o); } keep.length",
            memory: 400_000,
        },
        Case {
            name: "out of memory",
            src: "var a = []; for (;;) { a.push({k: a.length}); }",
            memory: 700_000,
        },
        Case {
            name: "string building",
            src: "var s = ''; for (var i = 0; i < 300; i++) { s += i; } s.length",
            memory: 500_000,
        },
        Case {
            name: "shapes change under a cached site",
            src: "function f(o) { return o.x; } var a = {x: 1}, b = {y: 0, x: 2}, t = 0; for (var i = 0; i < 40; i++) { t += f(i % 2 ? a : b); if (i == 20) { delete a.x; a.x = 9; } a.x = a.x + 1; } t",
            memory: BIG,
        },
    ]
}

fn fnv(h: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *h ^= *b as u64;
        *h = h.wrapping_mul(0x100000001b3);
    }
}

fn digest_of(r: &Report, h: &mut u64) {
    let outcome = match &r.outcome {
        Outcome::Ok { value } => format!("ok {value}"),
        other => format!("{other:?}"),
    };
    fnv(h, outcome.as_bytes());
    fnv(h, &r.fuel_used.to_le_bytes());
    fnv(h, &r.mem_peak.to_le_bytes());
    fnv(h, &r.collections.to_le_bytes());
    fnv(h, &r.fingerprint.to_le_bytes());
}

/// Limits to try for a program that costs `total` fuel: every one up to 300, every one within 300
/// of the total, and about 150 spread across the rest.
fn limits_for(total: u64) -> Vec<u64> {
    let mut v: Vec<u64> = (0..=total.min(300)).collect();
    let step = (total / 150).max(1);
    let mut l = 300;
    while l < total {
        v.push(l);
        l += step;
    }
    v.extend(total.saturating_sub(300)..=total + 2);
    v.sort_unstable();
    v.dedup();
    v
}

fn scan(c: &Case) -> (u64, usize, u64) {
    let full = run(
        c.src,
        Limits {
            fuel: u64::MAX,
            memory: c.memory,
        },
    );
    let mut h = 0xcbf29ce484222325u64;
    digest_of(&full, &mut h);
    let total = full.fuel_used;
    let limits = limits_for(total);
    for &l in &limits {
        let r = run(
            c.src,
            Limits {
                fuel: l,
                memory: c.memory,
            },
        );
        fnv(&mut h, &l.to_le_bytes());
        digest_of(&r, &mut h);
    }
    (h, limits.len(), total)
}

#[test]
fn fuel_memory_and_collections_are_exactly_what_per_instruction_charging_gave() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/fuel-exact.txt");
    let mut lines = Vec::new();
    for c in cases() {
        let (h, n, total) = scan(&c);
        lines.push(format!("{}\t{:016x}\t{}\t{}", c.name, h, n, total));
    }
    let now = lines.join("\n") + "\n";
    if std::env::var("UPDATE_GOLDEN").is_ok() {
        std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden")).unwrap();
        std::fs::write(path, &now).unwrap();
        return;
    }
    let want = std::fs::read_to_string(path).expect("tests/golden/fuel-exact.txt");
    if now != want {
        let mut msg = String::from("a program's behaviour under fuel limits changed:\n");
        for (a, b) in want.lines().zip(now.lines()) {
            if a != b {
                msg += &format!("  recorded {a}\n  now      {b}\n");
            }
        }
        panic!("{msg}");
    }
}
