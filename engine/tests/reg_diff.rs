//! The spike's differential test: every program runs on the stack machine, the
//! fused stack machine and the register machine, and must produce the same
//! outcome. The fuel relationship is checked too.
//!
//!   cargo test --release --features spike --test reg_diff -- --nocapture
//!
//! Programs: `bench/programs`, `bench/programs-fn`, every file in `corpus/`,
//! `tests/spike-cases.js`, and the generated operator matrix that
//! `tools/diff.mjs --matrix` adds (together 8,180 cases from the first and last).
//!
//! The fuel relationship (see `vm/reg/run.rs`): both the fused and the register
//! machine charge one unit per instruction they dispatch and the same
//! allocation fuel, so on a program that does not trap, `fuel(mode) <=
//! fuel(stack)`. The test also prints the totals and how many functions lowered.
#![cfg(feature = "spike")]

use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::reg::{set_mode, take_lower_stats, Mode};
use fabric_engine::vm::run;
use std::path::Path;

struct Case {
    name: String,
    code: String,
    /// Run with a small fuel or memory limit, to compare traps.
    limited: bool,
}

fn read_cases(path: &Path) -> Vec<Case> {
    let text = std::fs::read_to_string(path).expect("read cases");
    let mut out = Vec::new();
    let mut name: Option<String> = None;
    let mut lines: Vec<&str> = Vec::new();
    let mut flush = |name: &mut Option<String>, lines: &mut Vec<&str>| {
        if let Some(n) = name.take() {
            out.push(Case {
                name: n,
                code: lines.join("\n").trim_end().to_string(),
                limited: false,
            });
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
    out
}

fn read_dir(dir: &Path) -> Vec<Case> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .expect("dir")
        .flatten()
        .map(|e| e.path())
        .collect();
    files.sort();
    files
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "js"))
        .map(|p| Case {
            name: p.file_name().unwrap().to_string_lossy().into_owned(),
            code: std::fs::read_to_string(&p).unwrap(),
            limited: false,
        })
        .collect()
}

fn matrix() -> Vec<Case> {
    let operands = [
        "0",
        "-0",
        "1",
        "-1",
        "1.5",
        "0.1",
        "1e21",
        "'0'",
        "'1'",
        "''",
        "' '",
        "'a'",
        "'1.5'",
        "'0x10'",
        "'1e3'",
        "'Infinity'",
        "null",
        "undefined",
        "true",
        "false",
        "(0/0)",
        "(1/0)",
        "({})",
    ];
    let ops = [
        "+", "-", "*", "/", "%", "<", ">", "<=", ">=", "==", "!=", "===", "!==", "&&", "||",
    ];
    let mut out = Vec::new();
    let mut add = |name: String, code: String| {
        out.push(Case {
            name,
            code,
            limited: false,
        })
    };
    for a in operands {
        for b in operands {
            for op in ops {
                add(format!("{a} {op} {b}"), format!("{a} {op} {b}"));
            }
        }
    }
    for a in operands {
        for op in ["!", "-", "+", "typeof "] {
            add(format!("{op}{a}"), format!("{op}{a}"));
        }
    }
    for a in operands {
        add(format!("String key {a}"), format!("var o = {{}}; o[{a}] = 1; o"));
    }
    // The same operators on locals and on both operand orders, in a function, so
    // the register machine's fused branches and constant operands are exercised.
    for a in operands {
        for b in operands {
            for op in ["+", "-", "*", "%", "<", ">", "<=", ">=", "===", "!=="] {
                add(
                    format!("fn {a} {op} {b}"),
                    format!("function f(x, y) {{ var r = x {op} y; var k = x {op} 3; if (x {op} y) r = [r, 1].length; return typeof r + ':' + r + ':' + k; }} f({a}, {b})"),
                );
            }
        }
    }
    out
}

fn outcome_key(r: &Report) -> String {
    match &r.outcome {
        Outcome::Ok { value } => format!("ok:{value}"),
        Outcome::Error { name, message } => format!("error:{name}:{message}"),
        Outcome::SyntaxError { message } => format!("syntax:{message}"),
        Outcome::Unsupported { what } => format!("unsupported:{what}"),
        Outcome::Trap(t) => format!("trap:{}", t.name()),
        Outcome::Pending => "pending".into(),
    }
}

fn limits(c: &Case) -> Limits {
    if c.limited || c.name.contains("is a trap") {
        Limits {
            fuel: 3_000_000,
            memory: 64 * 1024 * 1024,
        }
    } else {
        Limits {
            fuel: u64::MAX,
            memory: 512 * 1024 * 1024,
        }
    }
}

#[test]
fn stack_fused_and_register_agree() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut cases = Vec::new();
    cases.extend(read_dir(&root.join("bench/programs")));
    cases.extend(read_dir(&root.join("bench/programs-fn")));
    let mut corpus: Vec<_> = std::fs::read_dir(root.join("corpus"))
        .expect("corpus")
        .flatten()
        .map(|e| e.path())
        .collect();
    corpus.sort();
    for f in corpus.iter().filter(|p| p.extension().is_some_and(|e| e == "js")) {
        cases.extend(read_cases(f));
    }
    cases.extend(read_cases(&root.join("tests/spike-cases.js")));
    cases.extend(matrix());
    let total = cases.len();

    let (mut agree, mut unsupported, mut trapped) = (0usize, 0usize, 0usize);
    let (mut fuel_stack, mut fuel_fused, mut fuel_reg) = (0u64, 0u64, 0u64);
    let mut failures: Vec<String> = Vec::new();
    take_lower_stats();
    let mut reg_stats = None;
    let mut fused_fewer = 0usize;
    let (mut mem_differs, mut gc_differs, mut worst_mem) = (0usize, 0usize, 1.0f64);

    for c in &cases {
        let lim = limits(c);
        set_mode(Mode::Stack);
        let a = run(&c.code, Limits { ..lim });
        set_mode(Mode::Fused);
        let b = run(&c.code, Limits { ..lim });
        set_mode(Mode::Reg);
        take_lower_stats();
        let r = run(&c.code, Limits { ..lim });
        let st = take_lower_stats();
        let reg_again = {
            set_mode(Mode::Reg);
            run(&c.code, Limits { ..lim })
        };
        take_lower_stats();
        let acc: &mut Option<fabric_engine::vm::reg::LowerStats> = &mut reg_stats;
        match acc {
            Some(t) => {
                t.lowered += st.lowered;
                for (k, v) in st.unsupported {
                    *t.unsupported.entry(k).or_insert(0) += v;
                }
            }
            None => *acc = Some(st),
        }

        let (ka, kb, kr) = (outcome_key(&a), outcome_key(&b), outcome_key(&r));
        if ka != kb || ka != kr {
            failures.push(format!(
                "{}: outcome differs\n  stack {ka}\n  fused {kb}\n  reg   {kr}",
                c.name
            ));
            continue;
        }
        if r.fuel_used != reg_again.fuel_used || outcome_key(&reg_again) != kr || r.mem_peak != reg_again.mem_peak {
            failures.push(format!("{}: register mode is not repeatable", c.name));
            continue;
        }
        if ka.starts_with("unsupported") {
            unsupported += 1;
            continue;
        }
        if ka.starts_with("trap") {
            trapped += 1; // the same trap everywhere; fuel at the trap point differs by design
            agree += 1;
            continue;
        }
        if b.fuel_used > a.fuel_used || r.fuel_used > a.fuel_used {
            failures.push(format!(
                "{}: fuel stack {} fused {} reg {}: a mode used more than the stack machine",
                c.name, a.fuel_used, b.fuel_used, r.fuel_used
            ));
            continue;
        }
        if r.mem_peak != a.mem_peak {
            mem_differs += 1;
            worst_mem = worst_mem.max(r.mem_peak as f64 / a.mem_peak.max(1) as f64);
        }
        if r.collections != a.collections {
            gc_differs += 1;
        }
        if b.fuel_used < a.fuel_used {
            fused_fewer += 1;
        }
        fuel_stack += a.fuel_used;
        fuel_fused += b.fuel_used;
        fuel_reg += r.fuel_used;
        agree += 1;
    }

    let stats = reg_stats.unwrap();
    println!(
        "{total} programs: {agree} agree ({trapped} the same trap), {unsupported} unsupported by both, {} differ",
        failures.len()
    );
    println!("fuel on programs that finish: stack {fuel_stack}, fused {fuel_fused}, register {fuel_reg} (fused fewer on {fused_fewer})");
    println!(
        "peak memory differs on {mem_differs} programs (registers keep dead temporaries rooted), worst ratio {worst_mem:.3}; collection count differs on {gc_differs}"
    );
    println!(
        "functions lowered to registers: {}; not lowered: {:?}",
        stats.lowered, stats.unsupported
    );
    for f in failures.iter().take(20) {
        println!("FAIL {f}");
    }
    assert!(failures.is_empty(), "{} programs differ", failures.len());
}
