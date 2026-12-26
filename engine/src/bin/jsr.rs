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

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::steps::Program;
use fabric_engine::vm::Vm;
use std::io::Read;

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
    let report = Vm::run_program(program, limits, stress);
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
