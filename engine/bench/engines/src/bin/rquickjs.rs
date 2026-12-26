use rquickjs::context::EvalOptions;
use rquickjs::{CatchResultExt, Coerced, Context, Runtime};

fn main() {
    bench_engines::main(|steps| {
        let runtime = Runtime::new().expect("a runtime");
        let context = Context::full(&runtime).expect("a context");
        let mut last = String::new();
        for step in steps {
            // Sloppy, as the other drivers.
            let mut options = EvalOptions::default();
            options.strict = false;
            last = context.with(|ctx| {
                let value = ctx.eval_with_options::<Coerced<String>, _>(*step, options);
                value.catch(&ctx).map_or_else(|e| e.to_string(), |s| s.0)
            });
            let _ = context.with(|ctx| ctx.drain_jobs());
        }
        last
    });
}
