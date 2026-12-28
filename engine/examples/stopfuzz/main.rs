//! Stop programs at many points in many ways, go on with the machine (`Vm::recover`), and check that nothing is left.
//!
//! `cargo run --release --example stopfuzz -- DIR ROUNDS CUTS [ONLY [SHARD/SHARDS]]`
//! runs each program of DIR (a corpus) and CUTS random cuts of it, each stopped in about ROUNDS places in every way of
//! `core::Stop`: by its fuel, its memory, the host, and for want of real memory. After every stop the machine has to be at rest
//! (`Vm::check_at_rest`), and a set of probes has to give what it gives on a new machine, except those that the whole
//! program changes as well. Two of the ways need a build with debug assertions.
//! `stopfuzz --promises N SEED` makes N random programs of promises, stops each somewhere, and checks that every promise
//! is told exactly once. SEED is that of the first, and STOPFUZZ_SHOW prints them.
//! `stopfuzz --series FILE N` runs one program N times on one machine, each stopped, and prints what is in use.
mod core;
mod promises;

use core::*;
use fabric_engine::vm::steps::Program;

fn series(file: &str, n: u64) {
    const MEMORY: u64 = 64 << 20;
    let p = Program::parse(&std::fs::read_to_string(file).expect("read")).expect("a program");
    let mut vm = machine(&p, MEMORY).expect("a machine");
    let (mut rng, mut t) = (Rng(7), Tally::default());
    for i in 0..=n {
        if i.is_multiple_of((n / 8).max(1)) {
            let rss = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
            let rss: u64 = rss.split(' ').nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
            let used = vm.heap.budget.total_used();
            println!(
                "{i}: {used} bytes counted, {:?} not, {} KB resident",
                vm.uncounted_storage(),
                rss * 4
            );
        }
        for s in &p.steps {
            let scale = 1 << (8 + rng.below(14));
            let stop = match i % 4 {
                0 => Stop::Fuel(1 + rng.below(scale)),
                1 => Stop::Memory(rng.below(1 << 20)),
                2 => Stop::Host {
                    every: 100,
                    at: 1 + rng.below(scale / 100 + 1),
                },
                _ => Stop::Real {
                    after: rng.below(scale / 100 + 1),
                    times: 1 + rng.below(3),
                },
            };
            stop_step(&mut vm, s, stop, i % 8 > 3, file, "series", &mut t);
        }
        vm.recover();
        vm.check_at_rest().expect("at rest");
    }
    t.print();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut t = Tally::default();
    match args[0].as_str() {
        "--series" => return series(&args[1], args[2].parse().expect("a number")),
        "--promises" => {
            let (n, seed): (u64, u64) = (args[1].parse().expect("a number"), args[2].parse().expect("a number"));
            for i in 0..n {
                promises::one(seed + i, &mut t);
            }
        }
        _ => files(&args, &mut t),
    }
    t.print();
    std::process::exit(i32::from(!t.faults.is_empty()));
}

fn files(args: &[String], t: &mut Tally) {
    let (rounds, cuts): (u64, u64) = (args[1].parse().unwrap(), args[2].parse().unwrap());
    let (shard, shards): (u64, u64) = args
        .get(4)
        .and_then(|s| s.split_once('/'))
        .map_or((0, 1), |(a, b)| (a.parse().unwrap(), b.parse().unwrap()));
    let fresh = fresh();
    let mut files: Vec<_> = std::fs::read_dir(&args[0])
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    for f in files {
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        if f.is_dir() || args.get(3).is_some_and(|o| !name.contains(o.as_str())) {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap();
        for (i, case) in cases(&text).iter().enumerate() {
            if i as u64 % shards != shard {
                continue;
            }
            let Ok(p) = Program::parse(case) else { continue };
            let name = format!("{name}:{i}");
            let mut rng = Rng::named(&name);
            let mut runs = vec![(name.clone(), p.clone())];
            runs.extend((0..cuts).map(|i| (format!("{name}#{i}"), cut(&p, &mut rng))));
            for (name, p) in runs {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    fuzz(&p, &name, rounds, &fresh, &mut rng, t)
                }));
                if r.is_err() {
                    t.fault("a panic".into(), name);
                }
            }
        }
    }
}
