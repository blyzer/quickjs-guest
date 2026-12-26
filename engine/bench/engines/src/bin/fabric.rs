use fabric_engine::budget::Budget;
use fabric_engine::lang::Outcome;
use fabric_engine::vm::Vm;

fn main() {
    bench_engines::main(|steps| {
        // More fuel than any program uses. Not `Vm::run_steps`: its report includes a hash of the whole heap.
        let mut vm = Vm::new(Budget::new(u64::MAX, 1 << 30)).expect("a machine");
        let mut last = Outcome::Ok { value: String::new() };
        for step in steps {
            last = vm.run_source(step);
        }
        match last {
            Outcome::Ok { value } => value.trim_matches('"').to_string(),
            other => format!("{other:?}").replace('"', "'"),
        }
    });
}
