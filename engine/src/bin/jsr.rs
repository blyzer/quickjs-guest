//! `jsr`: run one script and print the outcome.
//!
//!   jsr -e '1 + 2'          run source from the command line
//!   jsr file.js             run a file
//!   jsr FILE              where lines `//@@ ...` give modules and more steps: see `vm::steps`
//!   jsr --json ...          print one JSON object (what the differential runner reads)
//!   jsr --fuel N --memory B set the limits
//!   jsr --stress-gc ...     collect wherever a collection may run (finds values held without a root)
//!
//! Exit status is 0 for a value, 1 for a thrown error or syntax error, 2 for
//! unsupported, 3 for a resource trap.

use fabric_engine::budget::Gate;
use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::steps::Program;
use fabric_engine::vm::{Vm, Watch};
use std::io::Read;

/// `--gate`: a host that counts how often it is asked, how much fuel and time went by in between, and says
/// stop from the `--stop-at`th time on.
mod host {
    use fabric_engine::budget::Question;
    use std::cell::RefCell;
    use std::time::Instant;

    pub struct Seen {
        pub asked: u64,
        pub stop_at: u64,
        pub fuel: u64,
        pub at: Instant,
        /// The largest fuel between two questions, and the longest time with the fuel spent in it.
        pub gap: u64,
        pub slowest: (u128, u64),
    }
    thread_local! {
        pub static SEEN: RefCell<Seen> = RefCell::new(Seen {
            asked: 0, stop_at: u64::MAX, fuel: 0, at: Instant::now(), gap: 0, slowest: (0, 0),
        });
    }
    pub fn should_stop(q: &Question) -> bool {
        SEEN.with(|s| {
            let s = &mut *s.borrow_mut();
            let (now, spent) = (Instant::now(), q.fuel_used.saturating_sub(s.fuel));
            s.asked += 1;
            s.gap = s.gap.max(spent);
            s.slowest = s.slowest.max((now.duration_since(s.at).as_nanos(), spent));
            s.fuel = q.fuel_used;
            s.at = now;
            s.asked >= s.stop_at
        })
    }
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut source: Option<String> = None;
    let mut json = false;
    let mut stress = false;
    let mut gate: Option<u64> = None;
    let mut turns = u64::MAX;
    let mut limits = Limits::default();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--selftest" => {
                // The numbers tools/determinism.mjs compares with the wasm32 build.
                let h = fabric_engine::selftest::heap_workload();
                let (fuel, peak, fp) = fabric_engine::selftest::lang_workload();
                println!(
                    "{{\"heapFingerprint\":\"{h:016x}\",\"langFuel\":{fuel},\"langPeak\":{peak},\"langFingerprint\":\"{fp:016x}\"}}"
                );
                return;
            }
            "-e" => source = args.next(),
            "--json" => json = true,
            "--stress-gc" => stress = true,
            "--gate" => gate = args.next().and_then(|v| v.parse().ok()),
            "--turns" => turns = args.next().and_then(|v| v.parse().ok()).expect("a number"),
            "--stop-at" => {
                let n = args.next().and_then(|v| v.parse().ok()).expect("a number");
                host::SEEN.with(|s| s.borrow_mut().stop_at = n);
            }
            "--fuel" => limits.fuel = args.next().and_then(|v| v.parse().ok()).unwrap_or(limits.fuel),
            "--memory" => limits.memory = args.next().and_then(|v| v.parse().ok()).unwrap_or(limits.memory),
            "-" => {
                let mut s = String::new();
                std::io::stdin().read_to_string(&mut s).expect("stdin");
                source = Some(s);
            }
            path => match std::fs::read_to_string(path) {
                Ok(s) => source = Some(s),
                Err(e) => {
                    eprintln!("jsr: {path}: {e}");
                    std::process::exit(64);
                }
            },
        }
    }
    let Some(source) = source else {
        eprintln!("usage: jsr [--json] [--fuel N] [--memory BYTES] (-e SOURCE | FILE | -)");
        std::process::exit(64);
    };
    // Lines `//@@` split the program into steps run one after another on one machine.
    let program = match Program::parse(&source) {
        Ok(p) => p,
        Err(line) => {
            eprintln!("jsr: not a step: {line}");
            std::process::exit(64);
        }
    };
    let gate = gate.map(|every| Gate {
        should_stop: host::should_stop,
        id: 0,
        every,
    });
    host::SEEN.with(|s| s.borrow_mut().at = std::time::Instant::now());
    let report = Vm::run_watched(
        program,
        limits,
        stress,
        &Watch {
            gate,
            turns,
            room_for: None,
        },
    );
    if gate.is_some() {
        let after = report.fuel_used;
        host::SEEN.with(|s| {
            let s = s.borrow();
            eprintln!(
                "{{\"asked\":{},\"gap\":{},\"after\":{},\"slowestNs\":{},\"slowestFuel\":{},\"turns\":{},\"fingerprint\":\"{:x}\"}}",
                s.asked, s.gap, after.saturating_sub(s.fuel), s.slowest.0, s.slowest.1, report.turns, report.fingerprint
            );
        });
    }
    let (status, code) = match &report.outcome {
        Outcome::Ok { .. } => ("ok", 0),
        Outcome::Error { .. } | Outcome::SyntaxError { .. } => ("error", 1),
        Outcome::Unsupported { .. } => ("unsupported", 2),
        Outcome::Trap(_) => ("trap", 3),
        Outcome::Pending => ("pending", 4),
    };
    if json {
        let detail = match &report.outcome {
            Outcome::Ok { value } => format!("\"value\":{}", json_str(value)),
            Outcome::Error { name, message } => {
                format!("\"name\":{},\"message\":{}", json_str(name), json_str(message))
            }
            Outcome::SyntaxError { message } => format!("\"name\":\"SyntaxError\",\"message\":{}", json_str(message)),
            Outcome::Unsupported { what } => format!("\"what\":{}", json_str(what)),
            Outcome::Trap(t) => format!("\"trap\":{}", json_str(t.name())),
            Outcome::Pending => "\"what\":\"await\"".to_string(),
        };
        println!(
            "{{\"status\":\"{}\",{},\"fuel\":{},\"memPeak\":{},\"collections\":{}}}",
            status, detail, report.fuel_used, report.mem_peak, report.collections
        );
    } else {
        match &report.outcome {
            Outcome::Ok { value } => println!("{value}"),
            Outcome::Error { name, message } => println!("{name}: {message}"),
            Outcome::SyntaxError { message } => println!("SyntaxError: {message}"),
            Outcome::Unsupported { what } => println!("unsupported: {what}"),
            Outcome::Trap(t) => println!("trap: {}", t.name()),
            Outcome::Pending => println!("pending: the module still waits"),
        }
    }
    std::process::exit(code);
}
