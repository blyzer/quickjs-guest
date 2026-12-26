use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;

fn main() {
    let limits = Limits {
        fuel: u64::MAX,
        memory: 1 << 30,
    };
    bench_engines::main(|steps| match Vm::run_steps(steps, limits).outcome {
        Outcome::Ok { value } => value.trim_matches('"').to_string(),
        other => format!("{other:?}").replace('"', "'"),
    });
}
