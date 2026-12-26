//! Run one file on the shipped VM path and print the outcome and the deterministic counters.
//! The small binary callgrind profiles; it uses no spike feature, so the profile is of the
//! code that ships.  `cargo run --release --example runfile -- FILE`
use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;

fn main() {
    let path = std::env::args().nth(1).expect("usage: runfile FILE");
    let src = std::fs::read_to_string(&path).expect("read");
    // A line `//@@` splits the program into steps, each with its jobs run before the next.
    let steps: Vec<&str> = src.split("\n//@@\n").collect();
    let r = Vm::run_steps(
        &steps,
        Limits {
            fuel: u64::MAX,
            memory: 1 << 30,
        },
    );
    match &r.outcome {
        Outcome::Ok { value, .. } => println!("result {value:?}"),
        other => println!("outcome {other:?}"),
    }
    println!("fuel {} mem_peak {}", r.fuel_used, r.mem_peak);
}
