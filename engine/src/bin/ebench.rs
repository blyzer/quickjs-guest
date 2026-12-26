//! `ebench`: benchmarks for the engine's substrate and for whole programs.
//!
//!   ebench [--json] [--reps N] [--programs DIR]
//!
//! Every row has two kinds of number. `fuel` and `memPeak` are deterministic:
//! they are the same on every machine and every run, and a change to them means
//! the engine's cost model or behaviour changed. `ms` is wall time, best of
//! `--reps`, and only means something compared on one machine.

use fabric_engine::budget::Budget;
use fabric_engine::heap::Heap;
use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::value::Value;
use fabric_engine::vm::Vm;
use std::time::Instant;

struct Row {
    name: String,
    ops: u64,
    ms: f64,
    fuel: u64,
    mem_peak: u64,
    note: String,
}

fn best<F: FnMut() -> (u64, u64, u64)>(reps: usize, mut f: F) -> (f64, u64, u64, u64) {
    let mut ms = f64::MAX;
    let mut last = (0, 0, 0);
    for _ in 0..reps.max(1) {
        let t = Instant::now();
        last = f();
        ms = ms.min(t.elapsed().as_secs_f64() * 1000.0);
    }
    (ms, last.0, last.1, last.2)
}

fn micro(reps: usize) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut add = |name: &str, ops: u64, note: &str, f: &mut dyn FnMut() -> (u64, u64, u64)| {
        let (ms, ops_done, fuel, peak) = best(reps, f);
        rows.push(Row {
            name: name.into(),
            ops: if ops_done > 0 { ops_done } else { ops },
            ms,
            fuel,
            mem_peak: peak,
            note: note.into(),
        });
    };
    add(
        "alloc-objects",
        200_000,
        "objects with two properties, collected every 50k",
        &mut || {
            let mut h = Heap::new(Budget::unlimited());
            let (a, b) = (h.intern("a").unwrap(), h.intern("b").unwrap());
            for i in 0..200_000u32 {
                let o = h.new_object(None).unwrap();
                h.set(o, a, Value::Number(i as f64)).unwrap();
                h.set(o, b, Value::Null).unwrap();
                if i % 50_000 == 49_999 {
                    h.collect(&[], &[]);
                }
            }
            (0, h.budget.fuel_used(), h.budget.mem_peak())
        },
    );
    add(
        "intern-atoms",
        200_000,
        "100k distinct names, then 100k lookups",
        &mut || {
            let mut h = Heap::new(Budget::unlimited());
            let names: Vec<String> = (0..100_000).map(|i| format!("property{i}")).collect();
            for n in &names {
                h.intern(n).unwrap();
            }
            for n in &names {
                h.intern(n).unwrap();
            }
            (0, h.budget.fuel_used(), h.budget.mem_peak())
        },
    );
    add(
        "concat-flatten",
        100_000,
        "100k appends of 32 chars, then one flatten",
        &mut || {
            let mut h = Heap::new(Budget::unlimited());
            let piece = h.new_str_from("0123456789abcdef0123456789abcdef").unwrap();
            let mut s = piece;
            for _ in 0..100_000 {
                s = h.concat(s, piece).unwrap();
            }
            let n = h.flat(s).unwrap().len() as u64;
            assert_eq!(n, 32 * 100_001);
            (0, h.budget.fuel_used(), h.budget.mem_peak())
        },
    );
    add(
        "shape-transitions",
        100_000,
        "100k objects sharing one 6-key shape",
        &mut || {
            let mut h = Heap::new(Budget::unlimited());
            let keys: Vec<_> = (0..6).map(|i| h.intern(&format!("k{i}")).unwrap()).collect();
            for i in 0..100_000u32 {
                let o = h.new_object(None).unwrap();
                for k in &keys {
                    h.set(o, *k, Value::Number(i as f64)).unwrap();
                }
                if i % 20_000 == 19_999 {
                    h.collect(&[], &[]);
                }
            }
            assert!(h.shape_len() < 100);
            (0, h.budget.fuel_used(), h.budget.mem_peak())
        },
    );
    add("dict-build", 100_000, "5 objects with 20k keys each", &mut || {
        let mut h = Heap::new(Budget::unlimited());
        let keys: Vec<_> = (0..20_000).map(|i| h.intern(&format!("key{i}")).unwrap()).collect();
        for _ in 0..5 {
            let o = h.new_object(None).unwrap();
            for (i, k) in keys.iter().enumerate() {
                h.set(o, *k, Value::Number(i as f64)).unwrap();
            }
        }
        (0, h.budget.fuel_used(), h.budget.mem_peak())
    });
    add(
        "gc-live-100k",
        20,
        "20 full collections with 100k live linked objects",
        &mut || {
            let mut h = Heap::new(Budget::unlimited());
            let next = h.intern("next").unwrap();
            let mut head = h.new_object(None).unwrap();
            for _ in 0..100_000 {
                let o = h.new_object(None).unwrap();
                h.set(o, next, Value::Object(head)).unwrap();
                head = o;
            }
            let id = h.add_root(Value::Object(head));
            for _ in 0..20 {
                h.collect(&[], &[]);
            }
            h.remove_root(id);
            (0, h.budget.fuel_used(), h.budget.mem_peak())
        },
    );
    rows
}

fn programs(dir: &str, reps: usize) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.sort();
    for p in files.into_iter().filter(|p| p.extension().is_some_and(|e| e == "js")) {
        let src = std::fs::read_to_string(&p).expect("read program");
        let name = p.file_stem().unwrap().to_string_lossy().to_string();
        // A line `//@@` splits a program into steps, as the other runners read it.
        let steps: Vec<&str> = src.split("\n//@@\n").collect();
        let mut note = String::new();
        let mut ms = f64::MAX;
        let mut fuel = 0;
        let mut peak = 0;
        let mut ran = true;
        for _ in 0..reps.max(1) {
            let t = Instant::now();
            let r = Vm::run_steps(
                &steps,
                Limits {
                    fuel: u64::MAX,
                    memory: 512 * 1024 * 1024,
                },
            );
            let el = t.elapsed().as_secs_f64() * 1000.0;
            match &r.outcome {
                Outcome::Ok { value } => note = format!("result {value}"),
                Outcome::Pending => note = "pending".into(),
                Outcome::Unsupported { what } => {
                    note = format!("unsupported: {what}");
                    ran = false;
                }
                other => {
                    note = format!("{other:?}");
                    ran = false;
                }
            }
            ms = ms.min(el);
            fuel = r.fuel_used;
            peak = r.mem_peak;
            if !ran {
                break;
            }
        }
        rows.push(Row {
            name: format!("program/{name}"),
            ops: 1,
            ms: if ran { ms } else { f64::NAN },
            fuel,
            mem_peak: peak,
            note,
        });
    }
    rows
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut json = false;
    let mut reps = 5usize;
    let mut dir = String::from("bench/programs");
    while let Some(a) = args.next() {
        match a.as_str() {
            "--json" => json = true,
            "--reps" => reps = args.next().and_then(|v| v.parse().ok()).unwrap_or(reps),
            "--programs" => dir = args.next().unwrap_or(dir),
            #[cfg(feature = "spike")]
            "--mode" => {
                use fabric_engine::vm::reg::{set_mode, Mode};
                match args.next().as_deref() {
                    Some("stack") => set_mode(Mode::Stack),
                    Some("fused") => set_mode(Mode::Fused),
                    Some("reg") => set_mode(Mode::Reg),
                    _ => {
                        eprintln!("ebench: --mode stack|fused|reg");
                        std::process::exit(64);
                    }
                }
            }
            other => {
                eprintln!("ebench: unknown argument {other}");
                std::process::exit(64);
            }
        }
    }
    let mut rows = micro(reps);
    rows.extend(programs(&dir, reps));
    if json {
        let items: Vec<String> = rows
            .iter()
            .map(|r| {
                let ms = if r.ms.is_nan() {
                    "null".to_string()
                } else {
                    format!("{:.3}", r.ms)
                };
                format!(
                    "{{\"name\":\"{}\",\"ops\":{},\"ms\":{},\"fuel\":{},\"memPeak\":{},\"note\":\"{}\"}}",
                    r.name,
                    r.ops,
                    ms,
                    r.fuel,
                    r.mem_peak,
                    r.note.replace('\\', "\\\\").replace('"', "\\\"")
                )
            })
            .collect();
        println!("[{}]", items.join(",\n "));
        return;
    }
    println!(
        "{:<28} {:>9} {:>10} {:>12} {:>12}  note",
        "benchmark", "ops", "ms", "fuel", "memPeak"
    );
    for r in &rows {
        let ms = if r.ms.is_nan() {
            "-".to_string()
        } else {
            format!("{:.1}", r.ms)
        };
        println!(
            "{:<28} {:>9} {:>10} {:>12} {:>12}  {}",
            r.name, r.ops, ms, r.fuel, r.mem_peak, r.note
        );
    }
}
