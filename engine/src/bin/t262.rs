//! `t262`: run a test262 checkout against the engine and report.
//!
//!   t262 [options] <test262-root> [substring-filter ...]
//!
//!   --dir D            test directory under <root>/test (repeatable; default: language, built-ins, annexB)
//!   --jobs N           worker threads (default: all cores)
//!   --fuel N           fuel per test, the deterministic timeout (default 20000000; the generated
//!                      property-escape tests, which build a string of every code point, get more)
//!   --save FILE        write per-test results (TSV: status<TAB>path)
//!   --passing-only     with --save, write only the passing tests (the ratchet needs no more)
//!   --baseline FILE    compare with a saved run; exit 1 if any test that passed no longer does
//!   --skip-feature F   skip tests that list feature F (repeatable)
//!   --no-default-skips do not skip the permanently out-of-scope features
//!   --parse-only       only parse each test (harness included): measures the syntax layer
//!   --verbose          print every failure with its message
//!
//! A test is one of:
//!   pass         the engine did what the test expects
//!   fail         it ran and did the wrong thing, or hit a resource limit
//!   unsupported  it uses something the engine does not implement yet (the
//!                fall-through rate: this is the number M1..M4 drive to zero)
//!   skip         out of scope (features that are skipped on purpose)
//!   crash        the engine panicked

use fabric_engine::budget::Meter;
use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::syntax::{parse_module, parse_script, ErrKind};
use fabric_engine::vm::module::{join, module_requests, ModuleConfig, ModuleEntry, ModuleKind};
use fabric_engine::vm::steps::{Program, Step};
use fabric_engine::vm::Vm;
use std::collections::BTreeMap;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Features that are out of scope for this engine, by design (see
/// docs/engine-plan.md): they need a host, threads, or a locale database.
const DEFAULT_SKIP_FEATURES: &[&str] = &[
    "Atomics",
    "SharedArrayBuffer",
    "ShadowRealm",
    "Temporal",
    "IsHTMLDDA",
    "cross-realm",
    "Intl",
    "host-gc-required",
    "set-methods",
    "decorators",
    "source-phase-imports",
    "import-defer",
    // Importing data as text or bytes: only JSON can be imported here, on purpose.
    "import-text",
    "import-bytes",
    "tail-call-optimization",
    // Explicit resource management (`using`): not yet stable across engines.
    "explicit-resource-management",
    // The legacy own `caller` and `arguments` properties of sloppy functions (Annex B-like host
    // behaviour). Here they are the spec's throwing accessors on `Function.prototype`, so a read
    // of `f.caller` is a TypeError, which these tests do not expect.
    "caller",
];

#[derive(Default, Debug)]
struct Meta {
    includes: Vec<String>,
    flags: Vec<String>,
    features: Vec<String>,
    negative: Option<(String, String)>,
}

impl Meta {
    fn is_module(&self) -> bool {
        self.flags.iter().any(|f| f == "module")
    }
}

fn list_items(value: &str) -> Vec<String> {
    value
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_meta(src: &str) -> Meta {
    let mut m = Meta::default();
    let Some(start) = src.find("/*---") else { return m };
    let Some(len) = src[start..].find("---*/") else {
        return m;
    };
    let body = &src[start + 5..start + len];
    let mut key = String::new();
    let mut phase = String::new();
    let mut ty = String::new();
    // One test ends its lines with a lone CR.
    for line in body.split(['\n', '\r']) {
        if line.trim().is_empty() {
            continue;
        }
        let indented = line.starts_with(' ') || line.starts_with('\t');
        let t = line.trim();
        if !indented {
            let (k, v) = t.split_once(':').unwrap_or((t, ""));
            key = k.trim().to_string();
            let target = match key.as_str() {
                "includes" => Some(&mut m.includes),
                "flags" => Some(&mut m.flags),
                "features" => Some(&mut m.features),
                _ => None,
            };
            if let Some(list) = target {
                if v.trim().starts_with('[') {
                    list.extend(list_items(v));
                }
            }
        } else if let Some(item) = t.strip_prefix("- ") {
            let item = item.trim().trim_matches(|c| c == '"' || c == '\'').to_string();
            match key.as_str() {
                "includes" => m.includes.push(item),
                "flags" => m.flags.push(item),
                "features" => m.features.push(item),
                _ => {}
            }
        } else if key == "negative" {
            if let Some((k, v)) = t.split_once(':') {
                match k.trim() {
                    "phase" => phase = v.trim().to_string(),
                    "type" => ty = v.trim().to_string(),
                    _ => {}
                }
            }
        }
    }
    if key == "negative" || !phase.is_empty() || !ty.is_empty() {
        m.negative = Some((phase, ty));
    }
    m
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Status {
    Pass,
    Fail,
    Unsupported,
    Skip,
    Crash,
}

impl Status {
    fn name(self) -> &'static str {
        match self {
            Status::Pass => "pass",
            Status::Fail => "fail",
            Status::Unsupported => "unsupported",
            Status::Skip => "skip",
            Status::Crash => "crash",
        }
    }
    fn parse(s: &str) -> Option<Status> {
        Some(match s {
            "pass" => Status::Pass,
            "fail" => Status::Fail,
            "unsupported" => Status::Unsupported,
            "skip" => Status::Skip,
            "crash" => Status::Crash,
            _ => return None,
        })
    }
    /// Which of two variant results is reported (the worse one).
    fn worse(self, other: Status) -> Status {
        fn rank(s: Status) -> u8 {
            match s {
                Status::Pass => 0,
                Status::Skip => 1,
                Status::Unsupported => 2,
                Status::Fail => 3,
                Status::Crash => 4,
            }
        }
        if rank(other) > rank(self) {
            other
        } else {
            self
        }
    }
}

struct Verdict {
    status: Status,
    /// Why, for fail and unsupported: grouped in the report.
    reason: String,
}

struct Config {
    root: PathBuf,
    dirs: Vec<String>,
    jobs: usize,
    fuel: u64,
    skip_features: Vec<String>,
    verbose: bool,
    parse_only: bool,
    stress: bool,
}

fn read_harness(root: &Path, name: &str) -> String {
    fs::read_to_string(root.join("harness").join(name)).unwrap_or_default()
}

/// Parse-only verdict: a negative parse/early test must be rejected, anything
/// else must be accepted.
fn judge_parse(source: &str, meta: &Meta, _strict: bool) -> Verdict {
    let expects_syntax_error = matches!(
        &meta.negative,
        Some((phase, ty)) if ty == "SyntaxError" && (phase == "parse" || phase == "early")
    );
    let parsed = catch_unwind(AssertUnwindSafe(|| {
        if meta.is_module() {
            let text = Rc::new(source.chars().collect());
            parse_module(text, &Meter::unlimited()).map(|m| m.program.has_regex)
        } else {
            parse_script(source, false).map(|p| p.has_regex)
        }
    }));
    let pass = || Verdict {
        status: Status::Pass,
        reason: String::new(),
    };
    match parsed {
        Err(_) => Verdict {
            status: Status::Crash,
            reason: "parser panicked".into(),
        },
        // A regular expression literal's body is the regexp engine's to check.
        Ok(Ok(true)) if expects_syntax_error => Verdict {
            status: Status::Unsupported,
            reason: "regular expression validation".into(),
        },
        Ok(Ok(_)) if expects_syntax_error => Verdict {
            status: Status::Fail,
            reason: "expected a SyntaxError, but it parsed".into(),
        },
        Ok(Ok(_)) => pass(),
        Ok(Err(e)) => match e.kind {
            ErrKind::Syntax if expects_syntax_error => pass(),
            ErrKind::Syntax => Verdict {
                status: Status::Fail,
                reason: format!("SyntaxError: {}", e.msg),
            },
            ErrKind::TooDeep | ErrKind::Stopped(_) => Verdict {
                status: Status::Fail,
                reason: "nesting too deep".into(),
            },
        },
    }
}

/// The part of `$262` this runner offers, in script.
const HOST_262: &str =
    "var $262 = { global: globalThis, evalScript: evalScript, detachArrayBuffer: function (b) { if (!b.detached) b.transfer(); } };\
     delete globalThis.evalScript;";

fn judge(
    cfg: &Config,
    (fuel, memory): (u64, u64),
    src: &str,
    meta: &Meta,
    strict: bool,
    harness: &str,
    modules: &ModuleConfig,
) -> Verdict {
    // Raw tests are run byte for byte: a hashbang must be the first characters.
    let mut source = String::new();
    if strict {
        source.push_str("\"use strict\";\n");
    }
    if !harness.is_empty() {
        source.push_str(harness);
        source.push('\n');
    }
    let mut program = Program {
        modules: modules.clone(),
        steps: Vec::new(),
        eval_script: true,
    };
    if meta.is_module() {
        // The harness is a script that runs first.
        if cfg.parse_only {
            return judge_parse(src, meta, strict);
        }
        program.steps.push(Step::Script(source));
        program.steps.push(Step::Module(modules.entries[0].key.clone()));
    } else {
        source.push_str(src);
        if cfg.parse_only {
            return judge_parse(&source, meta, strict);
        }
        program.steps.push(Step::Script(source));
    }
    let limits = Limits { fuel, memory };
    let is_async = meta.flags.iter().any(|f| f == "async");
    let outcome = match catch_unwind(AssertUnwindSafe(|| {
        if is_async {
            program.steps.push(Step::Script("__out".into()));
        }
        Vm::run_program(program, limits, cfg.stress)
    })) {
        Ok(r) => r.outcome,
        Err(_) => {
            return Verdict {
                status: Status::Crash,
                reason: "engine panicked".into(),
            }
        }
    };
    let expect = meta.negative.as_ref();
    match (expect, outcome) {
        (_, Outcome::Unsupported { what }) => Verdict {
            status: Status::Unsupported,
            reason: what,
        },
        (Some((phase, ty)), Outcome::SyntaxError { message }) => {
            if (phase == "parse" || phase == "early" || phase == "resolution") && ty == "SyntaxError" {
                Verdict {
                    status: Status::Pass,
                    reason: String::new(),
                }
            } else {
                Verdict {
                    status: Status::Fail,
                    reason: format!("expected {ty} at {phase}, got SyntaxError: {message}"),
                }
            }
        }
        (Some((phase, ty)), Outcome::Error { name, message }) => {
            // The harness's own `Test262Error` is not an Error: it is reported by its text.
            let own = name == "Uncaught" && ty == "Test262Error" && message.starts_with("Test262Error");
            if phase == "runtime" && (*ty == name || own) {
                Verdict {
                    status: Status::Pass,
                    reason: String::new(),
                }
            } else {
                Verdict {
                    status: Status::Fail,
                    reason: format!("expected {ty} at {phase}, got {name}: {message}"),
                }
            }
        }
        (Some((phase, ty)), Outcome::Ok { .. }) => Verdict {
            status: Status::Fail,
            reason: format!("expected {ty} at {phase}, but it ran to completion"),
        },
        (None, Outcome::Ok { value }) if is_async => {
            if value.contains("Test262:AsyncTestFailure") {
                Verdict {
                    status: Status::Fail,
                    reason: value.trim_matches('"').to_string(),
                }
            } else if value.contains("Test262:AsyncTestComplete") {
                Verdict {
                    status: Status::Pass,
                    reason: String::new(),
                }
            } else {
                Verdict {
                    status: Status::Fail,
                    reason: "the test never reported (no $DONE call)".into(),
                }
            }
        }
        (None, Outcome::Ok { .. }) => Verdict {
            status: Status::Pass,
            reason: String::new(),
        },
        (None, Outcome::Error { name, message }) => Verdict {
            status: Status::Fail,
            reason: format!("threw {name}: {message}"),
        },
        (None, Outcome::SyntaxError { message }) => Verdict {
            status: Status::Fail,
            reason: format!("SyntaxError: {message}"),
        },
        (_, Outcome::Pending) => Verdict {
            status: Status::Fail,
            reason: "the module still waits".into(),
        },
        (_, Outcome::Trap(t)) => Verdict {
            status: Status::Fail,
            reason: format!("resource limit: {}", t.name()),
        },
    }
}

/// The generated Unicode property tests build a string of every code point in JavaScript before
/// they match it: a fixed workload of tens of millions of steps that belongs to the suite and
/// says nothing about the engine, so they get a larger budget than the other tests. They still
/// run to completion and still fail on a wrong answer.
const PROPERTY_ESCAPE_FUEL: u64 = 4_000_000_000;

/// The generated `CharacterClassEscapes` tests also test every code point, and match a greedy
/// `+` over the whole 1.1-million-character string, which keeps a backtrack entry per character.
const CLASS_ESCAPE_MEMORY: u64 = 256 * 1024 * 1024;

/// Whether a test builds a string of every code point (see `PROPERTY_ESCAPE_FUEL`).
fn builds_every_code_point(path: &Path) -> bool {
    let p = path.to_string_lossy();
    p.contains("/property-escapes/generated/") || p.contains("/RegExp/CharacterClassEscapes/")
}

fn fuel_for(cfg: &Config, path: &Path) -> u64 {
    // Every unit may be a collection: only the limit asked for keeps such a run short.
    if cfg.stress {
        return cfg.fuel;
    }
    // `RegExp-leading-escape-BMP.js` and its twin make a regular expression with `eval` for each of 65,536 units.
    if builds_every_code_point(path) || path.to_string_lossy().ends_with("-escape-BMP.js") {
        cfg.fuel.max(PROPERTY_ESCAPE_FUEL)
    } else {
        cfg.fuel
    }
}

fn memory_for(path: &Path) -> u64 {
    if builds_every_code_point(path) {
        CLASS_ESCAPE_MEMORY
    } else {
        64 * 1024 * 1024
    }
}

/// The modules a test can import: itself first, the fixtures next to it, and every file reached from
/// those by static imports. A key is a path below the root.
fn modules_for(root: &Path, path: &Path, src: &str) -> ModuleConfig {
    let key = path.strip_prefix(root).unwrap_or(path).to_string_lossy().into_owned();
    let mut entries = vec![ModuleEntry {
        key: key.clone(),
        source: src.to_string(),
        ..ModuleEntry::default()
    }];
    if src.contains("import") {
        // What a dynamic import may name: the files the test comes with.
        let dir = path.parent().unwrap_or(root);
        for f in fs::read_dir(dir).into_iter().flatten().flatten() {
            let file = f.path();
            let name = file.to_string_lossy().into_owned();
            let kind = match () {
                _ if name.ends_with("_FIXTURE.js") => ModuleKind::JavaScript,
                _ if name.ends_with("_FIXTURE.json") => ModuleKind::Json,
                _ => continue,
            };
            if let Ok(source) = fs::read_to_string(&file) {
                entries.push(ModuleEntry {
                    key: file.strip_prefix(root).unwrap_or(&file).to_string_lossy().into_owned(),
                    source,
                    kind,
                    url: None,
                });
            }
        }
        entries[1..].sort_by(|a, b| a.key.cmp(&b.key));
    }
    let mut at = 0;
    while at < entries.len() {
        for request in module_requests(&entries[at].source).unwrap_or_default() {
            let Some(key) = join(&entries[at].key, &request) else {
                continue;
            };
            if entries.iter().all(|e| e.key != key) {
                if let Ok(source) = fs::read_to_string(root.join(&key)) {
                    entries.push(ModuleEntry {
                        key,
                        source,
                        ..ModuleEntry::default()
                    });
                }
            }
        }
        at += 1;
    }
    ModuleConfig {
        entries,
        script_key: Some(key),
        ..ModuleConfig::default()
    }
}

fn run_test(cfg: &Config, path: &Path) -> Verdict {
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            return Verdict {
                status: Status::Crash,
                reason: format!("unreadable: {e}"),
            }
        }
    };
    let meta = parse_meta(&src);
    if let Some(f) = meta.features.iter().find(|f| cfg.skip_features.contains(f)) {
        return Verdict {
            status: Status::Skip,
            reason: format!("feature {f}"),
        };
    }
    let modules = modules_for(&cfg.root, path, &src);
    let raw = meta.flags.iter().any(|f| f == "raw");
    let mut harness = String::new();
    if !raw {
        for name in ["assert.js", "sta.js"] {
            harness.push_str(&read_harness(&cfg.root, name));
            harness.push('\n');
        }
        // The host object the harness asks for. Detaching a buffer is what `transfer` does to the
        // one it takes from, so no host hook is needed.
        harness.push_str(HOST_262);
        harness.push('\n');
        if meta.flags.iter().any(|f| f == "async") {
            // An async test reports through `print`; collect what it prints and read it after
            // the jobs have run.
            harness.push_str("var __out = \"\"; function print(m) { __out += String(m) + \"\\n\"; }\n");
            harness.push_str(&read_harness(&cfg.root, "doneprintHandle.js"));
            harness.push('\n');
        } else {
            harness.push_str("function print() {}\n");
        }
        for inc in &meta.includes {
            harness.push_str(&read_harness(&cfg.root, inc));
            harness.push('\n');
        }
    }
    let only_strict = meta.flags.iter().any(|f| f == "onlyStrict");
    let no_strict = meta.flags.iter().any(|f| f == "noStrict") || raw;
    let variants: &[bool] = if meta.is_module() {
        &[false]
    } else if only_strict {
        &[true]
    } else if no_strict {
        &[false]
    } else {
        &[false, true]
    };
    let mut result: Option<Verdict> = None;
    for &strict in variants {
        let v = judge(
            cfg,
            (fuel_for(cfg, path), memory_for(path)),
            &src,
            &meta,
            strict,
            &harness,
            &modules,
        );
        result = Some(match result {
            None => v,
            Some(prev) => {
                if v.status.worse(prev.status) == prev.status {
                    prev
                } else {
                    v
                }
            }
        });
    }
    result.expect("at least one variant")
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|x| x == "js") && !p.to_string_lossy().ends_with("_FIXTURE.js") {
            out.push(p);
        }
    }
}

fn load_results(path: &str) -> BTreeMap<String, Status> {
    let mut m = BTreeMap::new();
    for line in fs::read_to_string(path).unwrap_or_default().lines() {
        if line.starts_with('#') {
            continue;
        }
        if let Some((s, p)) = line.split_once('\t') {
            if let Some(st) = Status::parse(s) {
                m.insert(p.to_string(), st);
            }
        }
    }
    m
}

/// The report row for a test: its first two directories.
fn group(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    let dirs = &parts[..parts.len() - 1];
    if dirs.is_empty() {
        return "(root)".into();
    }
    dirs.iter().take(2).copied().collect::<Vec<_>>().join("/")
}

fn pct(n: usize, d: usize) -> String {
    if d == 0 {
        "n/a".into()
    } else {
        format!("{:.2}%", 100.0 * n as f64 / d as f64)
    }
}

fn top(map: &BTreeMap<String, usize>, n: usize) -> Vec<(&String, &usize)> {
    let mut v: Vec<_> = map.iter().collect();
    v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    v.truncate(n);
    v
}

fn main() {
    let mut args = std::env::args().skip(1).peekable();
    let mut root: Option<PathBuf> = None;
    let mut dirs: Vec<String> = Vec::new();
    let mut filters: Vec<String> = Vec::new();
    let mut jobs = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut fuel = 20_000_000u64;
    let mut save: Option<String> = None;
    let mut baseline: Option<String> = None;
    let mut skip_features: Vec<String> = DEFAULT_SKIP_FEATURES.iter().map(|s| s.to_string()).collect();
    let mut verbose = false;
    let mut parse_only = false;
    let mut passing_only = false;
    let mut stress = false;
    let mut shard = (0usize, 1usize);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--dir" => dirs.extend(args.next()),
            #[cfg(feature = "spike")]
            "--mode" => {
                use fabric_engine::vm::reg::{set_mode, Mode};
                match args.next().as_deref() {
                    Some("stack") => set_mode(Mode::Stack),
                    Some("fused") => set_mode(Mode::Fused),
                    Some("reg") => set_mode(Mode::Reg),
                    _ => {
                        eprintln!("t262: --mode stack|fused|reg");
                        std::process::exit(64);
                    }
                }
            }
            "--jobs" => jobs = args.next().and_then(|v| v.parse().ok()).unwrap_or(jobs),
            "--fuel" => fuel = args.next().and_then(|v| v.parse().ok()).unwrap_or(fuel),
            "--save" => save = args.next(),
            "--baseline" => baseline = args.next(),
            "--skip-feature" => skip_features.extend(args.next()),
            "--no-default-skips" => skip_features.clear(),
            "--verbose" => verbose = true,
            "--parse-only" => parse_only = true,
            "--passing-only" => passing_only = true,
            // Collect wherever a collection may run: no result may change but the time and fuel.
            "--stress-gc" => stress = true,
            // `--shard 2/8`: every eighth file, starting with the third.
            "--shard" => {
                let v = args.next().unwrap_or_default();
                match v.split_once('/').map(|(i, n)| (i.parse(), n.parse())) {
                    Some((Ok(i), Ok(n))) if i < n => shard = (i, n),
                    _ => {
                        eprintln!("t262: --shard I/N, with I from 0 to N - 1");
                        std::process::exit(64);
                    }
                }
            }
            "-h" | "--help" => {
                eprintln!("usage: t262 [--dir D] [--jobs N] [--fuel N] [--save F] [--baseline F] [--parse-only] [--verbose] <test262-root> [filter...]");
                return;
            }
            _ if root.is_none() => root = Some(PathBuf::from(a)),
            _ => filters.push(a),
        }
    }
    let Some(root) = root else {
        eprintln!("t262: need the path to a test262 checkout (git clone https://github.com/tc39/test262)");
        std::process::exit(64);
    };
    if dirs.is_empty() {
        dirs = vec!["language".into(), "built-ins".into(), "annexB".into()];
    }
    let mut files = Vec::new();
    for d in &dirs {
        let dir = root.join("test").join(d);
        if !dir.is_dir() {
            eprintln!(
                "t262: no directory {} (in a sparse checkout: git sparse-checkout add test/{d})",
                dir.display()
            );
            std::process::exit(64);
        }
        collect(&dir, &mut files);
    }
    if !filters.is_empty() {
        files.retain(|f| filters.iter().any(|s| f.to_string_lossy().contains(s.as_str())));
    }
    if shard.1 > 1 {
        let mut i = 0;
        files.retain(|_| {
            i += 1;
            (i - 1) % shard.1 == shard.0
        });
    }
    if files.is_empty() {
        eprintln!("t262: no tests found under {} (dirs: {:?})", root.display(), dirs);
        std::process::exit(64);
    }
    let cfg = Config {
        root: root.clone(),
        dirs,
        jobs,
        fuel,
        skip_features,
        verbose,
        parse_only,
        stress,
    };

    std::panic::set_hook(Box::new(|_| {}));
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, Verdict)>> = Mutex::new(Vec::with_capacity(files.len()));
    std::thread::scope(|s| {
        for _ in 0..cfg.jobs.max(1) {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn_scoped(s, || loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= files.len() {
                        break;
                    }
                    let v = run_test(&cfg, &files[i]);
                    results.lock().expect("lock").push((i, v));
                })
                .expect("spawn");
        }
    });
    let mut results = results.into_inner().expect("lock");
    results.sort_by_key(|(i, _)| *i);

    let test_root = root.join("test");
    let rel = |p: &Path| {
        p.strip_prefix(&test_root)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/")
    };
    let mut status_of: BTreeMap<String, Status> = BTreeMap::new();
    let mut per_group: BTreeMap<String, [usize; 5]> = BTreeMap::new();
    let mut fail_reasons: BTreeMap<String, usize> = BTreeMap::new();
    let mut unsupported_reasons: BTreeMap<String, usize> = BTreeMap::new();
    let mut totals = [0usize; 5];
    let idx = |s: Status| match s {
        Status::Pass => 0,
        Status::Fail => 1,
        Status::Unsupported => 2,
        Status::Skip => 3,
        Status::Crash => 4,
    };
    for (i, v) in &results {
        let path = rel(&files[*i]);
        totals[idx(v.status)] += 1;
        per_group.entry(group(&path)).or_insert([0; 5])[idx(v.status)] += 1;
        match v.status {
            Status::Fail | Status::Crash => {
                *fail_reasons.entry(v.reason.chars().take(90).collect()).or_default() += 1;
                if cfg.verbose {
                    println!("FAIL {path}: {}", v.reason);
                }
            }
            Status::Unsupported => {
                *unsupported_reasons.entry(v.reason.clone()).or_default() += 1;
            }
            _ => {}
        }
        status_of.insert(path, v.status);
    }
    let total = results.len();
    let eligible = total - totals[3];
    println!(
        "test262: {} tests under {} ({})",
        total,
        root.display(),
        cfg.dirs.join(", ")
    );
    println!();
    println!(
        "{:<28} {:>7} {:>7} {:>11} {:>7} {:>6}",
        "group", "pass", "fail", "unsupported", "skip", "crash"
    );
    for (g, c) in &per_group {
        println!("{:<28} {:>7} {:>7} {:>11} {:>7} {:>6}", g, c[0], c[1], c[2], c[3], c[4]);
    }
    println!(
        "{:<28} {:>7} {:>7} {:>11} {:>7} {:>6}",
        "TOTAL", totals[0], totals[1], totals[2], totals[3], totals[4]
    );
    println!();
    println!("eligible (not skipped): {eligible}");
    println!("pass rate:              {} of eligible", pct(totals[0], eligible));
    println!(
        "unsupported rate:       {} of eligible   (the fall-through rate)",
        pct(totals[2], eligible)
    );
    println!(
        "wrong-result rate:      {} of eligible   (fail + crash)",
        pct(totals[1] + totals[4], eligible)
    );
    if !unsupported_reasons.is_empty() {
        println!();
        println!("most common unsupported constructs:");
        for (r, n) in top(&unsupported_reasons, 12) {
            println!("  {n:>7}  {r}");
        }
    }
    if !fail_reasons.is_empty() {
        println!();
        println!("most common failures:");
        for (r, n) in top(&fail_reasons, 12) {
            println!("  {n:>7}  {r}");
        }
    }
    if let Some(path) = &save {
        let rev = std::process::Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["rev-parse", "--show-toplevel", "HEAD"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| {
                // `--show-toplevel` and `HEAD` print two lines. The revision counts only when
                // the checkout is the test262 tree itself, not a directory inside some other
                // repository (the sample tests live inside this one).
                let text = String::from_utf8_lossy(&o.stdout).to_string();
                let mut lines = text.lines();
                let top = lines.next()?;
                let head = lines.next()?;
                let same = std::fs::canonicalize(top).ok()? == std::fs::canonicalize(&root).ok()?;
                same.then(|| head.to_string())
            })
            .unwrap_or_else(|| "unknown".into());
        let mut out = format!(
            "# t262 results; test262 revision {rev}; fuel {} ({} and 256 MB of memory for property-escapes/generated and RegExp/CharacterClassEscapes, the fuel for *-escape-BMP.js too); dirs {}\n",
            cfg.fuel,
            PROPERTY_ESCAPE_FUEL,
            cfg.dirs.join(",")
        );
        for (p, s) in &status_of {
            if passing_only && *s != Status::Pass {
                continue;
            }
            out.push_str(&format!("{}\t{}\n", s.name(), p));
        }
        fs::write(path, out).expect("write results");
        println!();
        println!("saved {} results to {path}", status_of.len());
    }
    if let Some(path) = &baseline {
        let old = load_results(path);
        let mut regressions = Vec::new();
        let mut gains = 0usize;
        for (p, s) in &status_of {
            match (old.get(p), s) {
                (Some(Status::Pass), now) if *now != Status::Pass => regressions.push((p.clone(), *now)),
                (Some(before), Status::Pass) if *before != Status::Pass => gains += 1,
                (None, Status::Pass) => gains += 1,
                _ => {}
            }
        }
        println!();
        println!(
            "against baseline {path}: {gains} newly passing, {} regressions",
            regressions.len()
        );
        for (p, s) in regressions.iter().take(50) {
            println!("  REGRESSION {p}: pass -> {}", s.name());
        }
        if !regressions.is_empty() {
            std::process::exit(1);
        }
    }
}
