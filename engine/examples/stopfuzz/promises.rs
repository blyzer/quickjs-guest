//! Random programs of promises. Each keeps the promises it makes. After a stop somewhere, whatever still waits for the
//! program that was stopped has to be told: once everything that the host could still settle is settled, every promise is.
use super::core::*;
use fabric_engine::lang::Outcome;
use fabric_engine::vm::steps::{Program, Step};

/// `D()` waits for one of `open`, which `SETTLE` calls. `P` shows its promises as soon as they are there.
const SETUP: &str = "var kept = [], open = [], log = [], gens = [];
    class P extends Promise { constructor(f) { super(f); kept.push(this) } }
    const D = () => new Promise(f => { open.push(f) }), keep = p => { kept.push(p); return p };
    async function* count(n) { try { for (let i = 0; i < n; i++) { if (i % 2) await i; yield i } } finally { await 0 } }
    const thenable = p => ({ then(a, b) { return p.then(a, b) } }); 0";
const CHECK: &str = "kept.forEach((p, i) => { log[i] = 0; p.then(() => log[i]++, () => log[i]++) }); 0";
/// How many it settled. That can lead to more that are open.
const SETTLE: &str = "open.splice(0).map(f => f(0)).length";
const RESULT: &str = "log.map((n, i) => n === 1 ? '' : i + ' told ' + n).filter(x => x).join()";

const MODULES: &str = "//@@ module w.js\nawait D(); await 1; export let a = 1;
//@@ module b.js\nimport { a } from './w.js'; export let b = a + 1;
//@@ module t.js\nimport './w.js'; await 0; throw new Error('t');\n//@@ module s.js\nexport default 1;\n";

fn pick<'a>(r: &mut Rng, from: &[&'a str]) -> &'a str {
    from[r.below(from.len() as u64) as usize]
}

/// An expression that gives a promise.
fn promise(r: &mut Rng, depth: u64) -> String {
    let class = pick(r, &["Promise", "Promise", "Promise", "P"]);
    if depth == 0 {
        return match r.below(7) {
            0 | 1 => "D()".into(),
            2 => format!("{class}.reject(1)"),
            3 => "count(3).next()".into(),
            _ => format!("{class}.resolve({})", r.below(9)),
        };
    }
    let d = depth - 1;
    let text = match r.below(16) {
        0 | 1 => format!("{}.then({})", promise(r, d), callback(r, d)),
        2 => format!("{}.then({}, {})", promise(r, d), callback(r, d), callback(r, d)),
        3 => format!("{}.catch({})", promise(r, d), callback(r, d)),
        4 => format!("{}.finally({})", promise(r, d), callback(r, d)),
        5 | 6 => {
            let how = pick(r, &["all", "allSettled", "any", "race"]);
            let list: Vec<String> = (0..1 + r.below(3)).map(|_| promise(r, d)).collect();
            format!("{class}.{how}([{}])", list.join(", "))
        }
        7 | 8 => format!("(async () => {{ {} }})()", body(r, d)),
        9 => format!("{class}.resolve(thenable({}))", promise(r, d)),
        10 => format!(
            "(async () => {{ for await (const x of (async function* () {{ yield* count({}); {} }})()) {{ {} }} }})()",
            r.below(4),
            body(r, d),
            body(r, d)
        ),
        11 => format!("Array.fromAsync([{}, {}])", promise(r, d), promise(r, d)),
        12 => format!("{class}.try({})", callback(r, d)),
        13 => format!("new {class}(f => f({}))", promise(r, d)),
        14 => format!("import('./{}.js')", pick(r, &["w", "b", "t", "s", "none"])),
        _ => {
            let calls: Vec<String> = (0..1 + r.below(4))
                .map(|_| match r.below(4) {
                    0 => format!("keep(g.return({}))", promise(r, 0)),
                    1 => "keep(g.throw(0))".into(),
                    _ => "keep(g.next())".into(),
                })
                .collect();
            format!(
                "(() => {{ const g = (async function* () {{ {}; yield 1; {} }})(); gens.push(g); return {} }})()",
                body(r, d),
                body(r, d),
                calls.join(", ")
            )
        }
    };
    if r.below(3) == 0 {
        format!("keep({text})")
    } else {
        text
    }
}

fn callback(r: &mut Rng, depth: u64) -> String {
    match r.below(6) {
        0 => "x => x".into(),
        1 => "() => { throw 0 }".into(),
        2 => format!("async x => {{ {} }}", body(r, depth)),
        3 => "x => eval('let y = [1, 2].map(z => z + 1); y.length')".into(),
        4 => "0".into(),
        _ => format!("x => {}", promise(r, depth)),
    }
}

/// Statements of an async function.
fn body(r: &mut Rng, depth: u64) -> String {
    let d = depth.saturating_sub(1);
    let list: Vec<String> = (0..1 + r.below(3))
        .map(|_| match r.below(8) {
            0 => format!("try {{ await {} }} catch {{ {} }}", promise(r, d), "await 0"),
            1 => format!(
                "try {{ await {} }} finally {{ await {} }}",
                promise(r, d),
                promise(r, 0)
            ),
            2 => "{ await using u = { async [Symbol.asyncDispose]() { await 0 } }; await 0 }".into(),
            3 => format!("keep({})", promise(r, d)),
            4 => "for (let i = 0; i < 3; i++) await i".into(),
            5 => "if (kept.length > 5) return 1".into(),
            _ => format!("await {}", promise(r, d)),
        })
        .collect();
    format!("{{ {} }}", list.join("; "))
}

fn script(r: &mut Rng) -> String {
    let list: Vec<String> = (0..1 + r.below(4))
        .map(|_| {
            let depth = 1 + r.below(3);
            format!("keep({});", promise(r, depth))
        })
        .collect();
    format!("{} 0", list.join("\n"))
}

/// Make the program number `seed`, and stop it somewhere in each of the ways.
pub fn one(seed: u64, t: &mut Tally) {
    let mut r = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    for _ in 0..4 {
        r.next();
    }
    // One program ends by itself, and the next is stopped. Then there may be another that is stopped.
    let scripts: Vec<String> = (0..3).map(|_| script(&mut r)).collect();
    if std::env::var_os("STOPFUZZ_SHOW").is_some() {
        println!("{}", scripts.join("\n//@@\n"));
    }
    let Ok(p) = Program::parse(MODULES) else {
        unreachable!("modules")
    };
    let p = Program {
        steps: scripts.into_iter().map(Step::Script).collect(),
        ..p
    };
    let whole = run(&p, seed, None, &mut r, t);
    for i in 0..10 {
        run(&p, seed, Some((i, whole)), &mut r, t);
    }
}

/// Below `n`, and rather near it: a program is compiled before it runs.
fn late(r: &mut Rng, n: u64) -> u64 {
    n.saturating_sub(1 + r.below(n) * r.below(4) / 3)
}

/// Fuel, and requests of the three kinds.
type Takes = [u64; 2];

fn run(p: &Program, seed: u64, how: Option<(u64, Takes)>, r: &mut Rng, t: &mut Tally) -> Takes {
    let mut vm = machine(p, LARGE).expect("a machine");
    begin(&mut vm, LARGE, ENOUGH);
    assert!(matches!(vm.run_source(SETUP), Outcome::Ok { .. }));
    let mut takes = [0; 2];
    let mut at = format!("seed {seed}");
    for (i, s) in p.steps.iter().enumerate() {
        let stop = match how {
            Some((k, [fuel, needs])) if i == 1 || (i == 2 && r.below(2) == 0) => {
                let times = [1, 2, u64::MAX][r.below(3) as usize];
                match k % 5 {
                    0 | 1 => Stop::Fuel(late(r, fuel)),
                    2 => Stop::Host {
                        every: 1 + r.below(50),
                        at: 1 + late(r, fuel / 25),
                    },
                    3 if cfg!(debug_assertions) => Stop::Counted {
                        after: late(r, needs),
                        times,
                    },
                    4 if cfg!(debug_assertions) => Stop::Real {
                        after: r.below(needs / 4),
                        times,
                    },
                    _ => Stop::Memory(r.below(100_000)),
                }
            }
            _ => Stop::Fuel(ENOUGH),
        };
        if how.is_some() && i > 0 {
            at.push_str(&format!(" {stop:?}"));
        }
        let before = vm.heap.budget.fuel_used();
        let hard = r.below(2) == 0;
        let o = stop_step(&mut vm, s, stop, hard, &at, "promises", t);
        if i == 1 {
            takes[0] = vm.heap.budget.fuel_used() - before;
            takes[1] = takes[0] / 20;
        }
        if how.is_none() && !matches!(o, Outcome::Ok { .. }) {
            t.fault("a program of promises".into(), format!("{at}: {o:?}"));
        }
    }
    let mut say = |src: &str| {
        begin(&mut vm, LARGE, ENOUGH);
        match vm.run_source(src) {
            Outcome::Ok { value } => value,
            o => format!("{o:?}"),
        }
    };
    say(CHECK);
    for _ in 0..50 {
        if say(SETTLE) == "0" {
            break;
        }
    }
    let got = say(RESULT);
    if got != "\"\"" {
        t.fault("a promise is not told once".into(), format!("{at}: {got}"));
    }
    if let Err(e) = vm.check_at_rest() {
        t.fault("after the promises".into(), format!("{at}: {e}"));
    }
    takes
}
