//! Run one file on the bytecode VM, in a chosen mode, and print the numbers the
//! spike compares. The small binary callgrind profiles.
//!
//!   cargo run --release --features spike,spike_count --example vmrun -- --mode reg FILE
//!   vmrun [--mode stack|fused|reg] [--json] [--dump] [--fuel N] [--reps N] FILE
//!
//! `--reps N` runs the program N times in one process and prints the best wall
//! time; callgrind runs use the default of 1.

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::reg::{self, set_mode, Mode};
use fabric_engine::vm::run;
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let (mut json, mut dump, mut reps) = (false, false, 1usize);
    let mut hist = false;
    let mut cases = false;
    let mut fuel = u64::MAX;
    let mut path = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--mode" => match args.next().as_deref() {
                Some("stack") => set_mode(Mode::Stack),
                Some("fused") => set_mode(Mode::Fused),
                Some("reg") => set_mode(Mode::Reg),
                _ => {
                    eprintln!("vmrun: --mode stack|fused|reg");
                    std::process::exit(64);
                }
            },
            "--json" => json = true,
            "--dump" => dump = true,
            "--hist" => hist = true,
            "--cases" => cases = true,
            "--fuel" => fuel = args.next().and_then(|v| v.parse().ok()).unwrap_or(fuel),
            "--reps" => reps = args.next().and_then(|v| v.parse().ok()).unwrap_or(1),
            p => path = Some(p.to_string()),
        }
    }
    let src = std::fs::read_to_string(path.expect("a file")).expect("read");
    if cases {
        run_cases(&src, fuel);
        return;
    }
    if dump {
        print!("{}", reg::dump(&src));
        return;
    }
    let mut best = f64::MAX;
    let mut last = None;
    for _ in 0..reps {
        let t = Instant::now();
        let r = run(
            &src,
            Limits {
                fuel,
                memory: 512 * 1024 * 1024,
            },
        );
        best = best.min(t.elapsed().as_secs_f64() * 1000.0);
        last = Some(r);
    }
    let r = last.unwrap();
    let (status, text) = match &r.outcome {
        Outcome::Ok { value } => ("ok", value.clone()),
        Outcome::Error { name, message } => ("error", format!("{name}: {message}")),
        Outcome::SyntaxError { message } => ("error", format!("SyntaxError: {message}")),
        Outcome::Unsupported { what } => ("unsupported", what.clone()),
        Outcome::Trap(t) => ("trap", t.name().to_string()),
    };
    if hist {
        let (a, b) = reg::last_hist();
        for (title, rows) in [("stack ops", a), ("register ops", b)] {
            println!("{title}:");
            for (n, c) in rows.iter().take(14) {
                println!("  {n:<16} {c:>12}");
            }
        }
        return;
    }
    let disp = if cfg!(feature = "spike_count") {
        reg::last_dispatches()
    } else {
        0
    };
    if json {
        println!(
            "{{\"status\":\"{status}\",\"text\":{text:?},\"fuel\":{},\"memPeak\":{},\"collections\":{},\"dispatches\":{disp},\"ms\":{best:.3}}}",
            r.fuel_used, r.mem_peak, r.collections
        );
    } else {
        println!(
            "{status}: {text}  fuel {}  dispatches {disp}  best {best:.1} ms",
            r.fuel_used
        );
    }
}

/// `--cases FILE`: run every program of a `//// name` case file, one JSON line each.
/// What `tools/regdet.mjs` compares with the wasm32 build.
fn run_cases(text: &str, fuel: u64) {
    let mut name: Option<String> = None;
    let mut lines: Vec<&str> = Vec::new();
    let flush = |name: &mut Option<String>, lines: &mut Vec<&str>| {
        if let Some(n) = name.take() {
            let code = lines.join("\n");
            // The cases that end in a limit get a small fuel budget, as in tests/reg_diff.rs.
            let fuel = if n.contains("is a trap") { 3_000_000 } else { fuel };
            let r = run(
                code.trim_end(),
                Limits {
                    fuel,
                    memory: 64 * 1024 * 1024,
                },
            );
            let (status, text) = match &r.outcome {
                Outcome::Ok { value } => (0, value.clone()),
                Outcome::Error { name, message } => (1, format!("{name}: {message}")),
                Outcome::SyntaxError { message } => (1, format!("SyntaxError: {message}")),
                Outcome::Unsupported { what } => (2, what.clone()),
                Outcome::Trap(t) => (3, t.name().to_string()),
            };
            println!(
                "{{\"name\":{n:?},\"status\":{status},\"text\":{text:?},\"fuel\":{},\"memPeak\":{},\"collections\":{}}}",
                r.fuel_used, r.mem_peak, r.collections
            );
        }
        lines.clear();
    };
    for line in text.lines() {
        if let Some(n) = line.strip_prefix("//// ") {
            flush(&mut name, &mut lines);
            name = Some(n.to_string());
        } else {
            lines.push(line);
        }
    }
    flush(&mut name, &mut lines);
}
