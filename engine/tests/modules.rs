//! Modules: what the comparison with Node (`tools/diff-modules.mjs`, `corpus/modules`) cannot say. The host's
//! map, the text of errors, cost, long graphs, and the places where V8 leaves the specification.

use fabric_engine::budget::{Budget, Trap};
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::module::{module_requests, ModuleConfig, ModuleConfigError, ModuleEntry, ModuleKind};
use fabric_engine::vm::steps::Program;
use fabric_engine::vm::Vm;

const LIMITS: Limits = Limits {
    fuel: 500_000_000,
    memory: 64 << 20,
};

fn report(program: Program, limits: Limits, stress: bool) -> Report {
    let run = move || Vm::run_program(program, limits, stress);
    let t = std::thread::Builder::new().stack_size(64 << 20).spawn(run).unwrap();
    t.join().expect("no panic")
}

fn text(outcome: Outcome) -> String {
    match outcome {
        Outcome::Ok { value } => value,
        Outcome::Error { name, message } => format!("{name}: {message}"),
        Outcome::SyntaxError { message } => format!("early {message}"),
        other => format!("{other:?}"),
    }
}

/// The result of a program in the text form of `vm::steps`, the same with a collection everywhere.
fn run(program: &str) -> String {
    let program = Program::parse(program).unwrap();
    let plain = text(report(program.clone(), LIMITS, false).outcome);
    let limits = Limits {
        fuel: u64::MAX,
        ..LIMITS
    };
    assert_eq!(text(report(program, limits, true).outcome), plain, "under stress");
    plain
}

fn entry(key: impl Into<String>, source: impl Into<String>) -> ModuleEntry {
    ModuleEntry {
        key: key.into(),
        source: source.into(),
        ..ModuleEntry::default()
    }
}

fn config(entries: Vec<ModuleEntry>) -> ModuleConfig {
    ModuleConfig {
        entries,
        ..ModuleConfig::default()
    }
}

/// Modules `m0` … that run in the order `source` makes them ask for each other.
fn graph(n: usize, source: impl Fn(usize) -> String, check: &str) -> Program {
    let mut p = Program::parse(&format!("var count = 0;\n//@@ run m0\n//@@\n{check}")).unwrap();
    p.modules = config((0..n).map(|i| entry(format!("m{i}"), source(i))).collect());
    p
}

#[test]
fn errors_name_what_the_script_wrote() {
    for (program, message) in [
        ("//@@ module a/m\nimport './x.js'\n//@@ run a/m", "TypeError: Cannot find module './x.js'"),
        ("//@@ module a/m\nimport '../../x'\n//@@ run a/m", "TypeError: Cannot find module '../../x'"),
        ("//@@ run nothing", "TypeError: Cannot find module 'nothing'"),
        (
            "//@@ module secret/key\nexport {}\n//@@ alias lib secret/key\n//@@ module m\nimport { x } from 'lib'\n//@@ run m",
            "early The requested module 'lib' does not provide an export named 'x'",
        ),
        (
            "//@@ module a\nexport * from 'b'; export * from 'c'\n//@@ module b\nexport let x\n//@@ module c\nexport let x\n//@@ module m\nimport { x } from 'a'\n//@@ run m",
            "early The requested module 'a' contains conflicting star exports for name 'x'",
        ),
        ("//@@ module m\nexport { x }\n//@@ run m", "early Export 'x' is not defined in module"),
        (
            "//@@ module m\nimport { x } from 'm'; x; export let x2 = 1; export { x2 as x }\n//@@ run m",
            "ReferenceError: x is not initialized",
        ),
        (
            "//@@ module m\nimport * as n from 'm'; n.x; export let x\n//@@ run m",
            "ReferenceError: x is not initialized",
        ),
        (
            "//@@ module m\nimport { x } from 'm'; x = 1; export { x as y }; let z; export { z as x }\n//@@ run m",
            "TypeError: Assignment to constant variable",
        ),
        ("//@@ module m\nimport 'm' with { kind: 'x' }\n//@@ run m", "early Import attribute 'kind' is not supported"),
    ] {
        let got = run(program);
        assert!(got.starts_with(message), "{program}\n  {got}");
    }
}

#[test]
fn a_namespace_follows_the_specification_where_v8_does_not() {
    let program = "var log = [];
//@@ module a
export const a = 1; export { a as '10', a as '9', a as '' };
//@@ module m
import * as ns from 'a'; const o = Object.create(ns);
log.push(Reflect.ownKeys(ns).slice(0, 4).join('|'), Reflect.set(o, 'a', 1), Reflect.set(o, 'zz', 1), Reflect.set(ns, 'q', 1, {}));
const h = Object.create({ set q(v) { log.push('setter') } }); Object.setPrototypeOf(h, ns); try { h.q = 1 } catch (e) { log.push(e.name) }
for (const k in ns) log.push(k);
//@@ run m
//@@
log.join()";
    assert_eq!(run(program), "\"|10|9|a,false,false,false,TypeError,,10,9,a\"");
}

#[test]
fn a_failure_is_kept_and_a_missing_module_is_not() {
    let mut vm = Vm::new(Budget::new(LIMITS.fuel, LIMITS.memory)).unwrap();
    vm.set_modules(config(vec![
        entry(
            "throws",
            "globalThis.n = (globalThis.n ?? 0) + 1; throw globalThis.e = new Error('no')",
        ),
        entry("a", "import 'throws'"),
        entry("b", "import 'later'; globalThis.b = 1"),
        entry("bad", "let let"),
    ]))
    .unwrap();
    for _ in 0..2 {
        assert_eq!(text(vm.run_module("throws")), "Error: no");
        assert_eq!(text(vm.run_module("a")), "Error: no");
        assert_eq!(text(vm.run_module("b")), "TypeError: Cannot find module 'later'");
        assert!(text(vm.run_module("bad")).starts_with("early "));
    }
    assert_eq!(text(vm.run_source("n")), "1");
    // The host can still add what was missing, but not change what was used.
    vm.set_modules(config(vec![entry("later", "")])).unwrap();
    assert_eq!(text(vm.run_module("b")), "");
    assert_eq!(text(vm.run_source("b")), "1");
    let again = vm.set_modules(config(vec![entry("later", "1")]));
    assert_eq!(again, Err(ModuleConfigError::Duplicate("later".into())));
}

#[test]
fn the_map_has_limits() {
    let mut vm = Vm::new(Budget::new(LIMITS.fuel, LIMITS.memory)).unwrap();
    let big = config(vec![entry("big", " ".repeat((1 << 20) + 1))]);
    assert_eq!(vm.set_modules(big), Err(ModuleConfigError::TooLarge("big".into())));
    let twice = config(vec![entry("a", ""), entry("a", "")]);
    assert_eq!(vm.set_modules(twice), Err(ModuleConfigError::Duplicate("a".into())));
    let many = |n: usize| config((0..n).map(|i| entry(format!("{i}"), "")).collect());
    assert_eq!(vm.set_modules(many(1001)), Err(ModuleConfigError::TooMany));
    assert_eq!(vm.set_modules(many(1000)), Ok(()));
    // The same names again are no more modules.
    assert_eq!(vm.set_modules(many(1000)), Ok(()));
    assert_eq!(
        vm.set_modules(config(vec![entry("x", "")])),
        Err(ModuleConfigError::TooMany)
    );
}

#[test]
fn requests_are_listed_for_the_host() {
    let got = module_requests("import a from 'x'; export * from './y'; import 'x'; import('z')").unwrap();
    assert_eq!(got, ["x", "./y"]);
    assert!(module_requests("import from").is_err());
}

#[test]
fn a_chain_and_a_cycle_of_every_module_there_can_be() {
    let n = 1000;
    let chain = |i: usize| match i + 1 {
        j if j < n => format!("import {{ v as w }} from 'm{j}'; export {{ v }} from 'm{j}'; count += w"),
        _ => "export const v = 1; count += v".into(),
    };
    let ring = |i: usize| {
        format!(
            "import * as w from 'm{}'; export const v = 1; count++; export {{ w }}",
            (i + 1) % n
        )
    };
    let stars = |i: usize| format!("export * from 'm{}'; export const v{i} = {i}; count++", (i + 1) % n);
    let all = "import * as all from 'm0'";
    let programs = [
        (graph(n, chain, "count"), "1000"),
        (graph(n, ring, "count"), "1000"),
        (graph(n, stars, "count"), "1000"),
    ];
    for (p, value) in programs {
        assert_eq!(text(report(p, LIMITS, false).outcome), value);
    }
    let last = |i: usize| match i {
        0 => format!("{all}1; count = Object.keys(all).length"),
        _ => stars(i),
    };
    let last = move |i: usize| last(i).replace("from 'm0'1", "from 'm1'").replace("'m0'", "'m1'");
    assert_eq!(text(report(graph(n, last, "count"), LIMITS, false).outcome), "999");
}

/// Nothing of a module runs before `import()` has given its promise, and each step is one job, as the
/// specification counts them.
#[test]
fn jobs_around_an_import_are_in_the_order_of_the_specification() {
    let program = "var log = [];
//@@ module a
log.push('a'); export {};
//@@ module b
import 'a'; log.push('b'); Promise.resolve().then(() => log.push('job of b'));
//@@
let p = Promise.resolve(); for (let i = 0; i < 5; i++) p = p.then(() => log.push(i));
import('b').then(() => log.push('b here')); import('a').then(() => log.push('a here'));
import('none').catch(() => log.push('none')); log.push('sync');
//@@
log.join()";
    assert_eq!(run(program), "\"sync,0,a,b,none,1,job of b,2,b here,a here,3,4\"");
}

/// Two `export *` in every module: the paths double with each, the work must not.
#[test]
fn a_ladder_of_diamonds_is_cheap() {
    let source = |i: usize| match i {
        0 => "import { v } from 'm1'; import * as n from 'm1'; count = v + Object.keys(n).length".to_string(),
        199 => "export const v = 1".to_string(),
        i => format!("export * from 'm{0}'; export * from 'm{0}'", i + 1),
    };
    let r = report(graph(200, source, "count"), LIMITS, false);
    assert_eq!(text(r.outcome), "2");
    assert!(r.fuel_used < 1_000_000, "{}", r.fuel_used);
}

#[test]
fn a_graph_is_paid_for() {
    // Many names through many stars: each import looks through all of them.
    let source = |i: usize| match i {
        0 => format!(
            "import {{ {} }} from 'm1'",
            (0..5000).map(|k| format!("v{k}")).collect::<Vec<_>>().join(",")
        ),
        1 => (2..900).map(|k| format!("export * from 'm{k}';")).collect(),
        899 => (0..5000).map(|k| format!("export let v{k} = 0;")).collect(),
        _ => "export {}".into(),
    };
    let start = std::time::Instant::now();
    let r = report(graph(900, source, "count"), LIMITS, false);
    let (outcome, fuel) = (text(r.outcome), r.fuel_used);
    assert_eq!(outcome, "0");
    assert!(fuel > 4_000_000, "{fuel} fuel in {:?}", start.elapsed());

    let few = Limits { fuel: 60_000, ..LIMITS };
    let chain = |i: usize| format!("import 'm{}'; count++", (i + 1) % 500);
    let r = report(graph(500, chain, "count"), few, false);
    assert!(matches!(r.outcome, Outcome::Trap(_)), "{:?}", r.outcome);

    // Sources and records are the machine's memory once they are loaded.
    let small = Limits {
        memory: 8 << 20,
        ..LIMITS
    };
    let wide = |i: usize| match i {
        0 => (1..200).map(|k| format!("import 'm{k}';")).collect(),
        _ => format!("/*{}*/", "x".repeat(200_000)),
    };
    let r = report(graph(200, wide, "count"), small, false);
    assert!(matches!(r.outcome, Outcome::Trap(_)), "{:?}", r.outcome);
}

#[test]
fn a_cycle_that_throws_fails_whole() {
    let program = "var log = [];
//@@ module a
import 'b'; log.push('a');
//@@ module b
import 'c'; import 'a'; log.push('b'); throw 'b failed';
//@@ module c
log.push('c');
//@@ module m
import 'c'; log.push('m');
//@@ run m
//@@
log.join()";
    assert_eq!(run(program), "\"c,m\"");
    let mut vm = Vm::new(Budget::new(LIMITS.fuel, LIMITS.memory)).unwrap();
    vm.set_modules(Program::parse(program).unwrap().modules).unwrap();
    vm.run_source("var log = []");
    for key in ["a", "b", "a", "c", "m"] {
        vm.run_module(key);
    }
    assert_eq!(text(vm.run_source("log.join()")), "\"c,b,m\"");
}

#[test]
fn a_host_can_turn_import_calls_off() {
    let mut p = Program::parse(
        "var log = [];
//@@ module a
export {};
//@@ module m
import 'a'; import('a').then(() => log.push('no'), (e) => log.push(e.message));
//@@ run m
//@@
import('a').then(() => log.push('no'), (e) => log.push(e.name)); import('none').catch((e) => log.push(e.message));
//@@
log.join()",
    )
    .unwrap();
    p.modules.dynamic_import = false;
    let message = "import() is not allowed here";
    assert_eq!(
        text(report(p, LIMITS, false).outcome),
        format!("\"{message},TypeError,{message}\"")
    );
}

#[test]
fn a_module_sees_only_the_url_the_host_wrote() {
    let program = "var log = [];
//@@ module a https://example.org/a
log.push(import.meta.url, Reflect.ownKeys(import.meta).length, Object.getPrototypeOf(import.meta));
//@@ module b
import 'a'; log.push(import.meta.url, Reflect.ownKeys(import.meta).length);
//@@ run b
//@@
log.join()";
    assert_eq!(run(program), "\"https://example.org/a,1,,,0\"");
}

#[test]
fn scripts_import_relative_to_the_key_the_host_gives_them() {
    let mut p = Program::parse("var v;\n//@@ module app/x/a\nexport default 'a'\n//@@\nimport('./x/a').then((n) => { v = n.default })\n//@@\nv").unwrap();
    p.modules.script_key = Some("app/main".into());
    assert_eq!(text(report(p, LIMITS, false).outcome), "\"a\"");
}

#[test]
fn a_long_chain_of_modules_that_wait() {
    let n = 1000;
    let chain = |i: usize| match i + 1 {
        j if j < n => format!("import 'm{j}'; count++; {}", if i % 2 == 0 { "await 0" } else { "" }),
        _ => "await 0; count++".into(),
    };
    assert_eq!(text(report(graph(n, chain, "count"), LIMITS, false).outcome), "1000");
    let fails = |i: usize| match i + 1 {
        j if j < n => format!("import 'm{j}'; count++"),
        _ => "await 0; throw 'last'".into(),
    };
    let r = report(graph(n, fails, "count"), LIMITS, false);
    assert_eq!(text(r.outcome), "Uncaught: last");
}

#[test]
fn a_loop_of_imports_is_stopped() {
    let limits = Limits {
        fuel: 3_000_000,
        ..LIMITS
    };
    for body in [
        "(async () => { for (;;) await import('a') })()",
        "(async () => { for (;;) await import('none').catch(() => {}) })()",
        "for (;;) import('a')",
        "(async () => { for (;;) await import('bad').catch(() => {}) })()",
    ] {
        let p = Program::parse(&format!(
            "//@@ module a\nexport {{}}\n//@@ module bad\nlet let\n//@@\n{body}"
        ));
        let r = report(p.unwrap(), limits, false);
        assert!(matches!(r.outcome, Outcome::Trap(_)), "{body}: {:?}", r.outcome);
    }
}

#[test]
fn a_deeply_nested_module_is_an_error_the_script_can_catch() {
    let mut p = Program::parse("var v;\n//@@\nimport('deep').catch((e) => { v = e.name })\n//@@\nv").unwrap();
    p.modules = config(vec![entry("deep", "(".repeat(100_000))]);
    assert_eq!(text(report(p, LIMITS, false).outcome), "\"RangeError\"");
}

/// An import from the bottom of a recursion has no stack left to parse with. That is the importer's
/// problem: the module is there for the next one.
#[test]
fn an_import_without_stack_does_not_spoil_the_module() {
    let mut p = Program::parse(
        "var log = [];
//@@
const how = (e) => { const k = e instanceof Error ? e.name : 'ok'; if (!log.includes(k)) log.push(k) };
// Every level goes through a native callback, which takes stack. The deepest one asks first.
const down = () => { try { [1].forEach(down) } catch (e) { } import('nested').then(how, how) };
down();
//@@
import('nested').then((m) => log.push(m.default));
//@@
log.join()",
    )
    .unwrap();
    let nested = format!("export default {}7{}", "(".repeat(200), ")".repeat(200));
    p.modules = config(vec![entry("nested", nested)]);
    assert_eq!(text(report(p, LIMITS, false).outcome), "\"RangeError,ok,7\"");
}

/// What a program spends more when its marker `N` is 40 than when it is 0.
fn fuel_of_40(program: &str) -> u64 {
    let fuel = |n: &str| {
        let r = report(Program::parse(&program.replace("N", n)).unwrap(), LIMITS, false);
        assert!(matches!(r.outcome, Outcome::Ok { .. }), "{:?}", r.outcome);
        r.fuel_used
    };
    fuel("40") - fuel("0")
}

/// An `import()` pays for the texts it reads, copies and quotes, each time.
#[test]
fn a_failing_import_pays_for_its_texts() {
    let units = 100_000;
    let imports = |modules: &str, import: &str| {
        format!(
            "{modules}
//@@
const s = './' + '/'.repeat({units}), u = '\\u4e00'.repeat({units}), key = {{ [u]: 'x' }};
(async () => {{ for (let i = 0; i < N; i++) try {{ await {import} }} catch {{ }} }})()"
        )
    };
    let name = "k".repeat(units);
    let quoted = format!("//@@ module a\nexport {{}}\n//@@ module m\nimport 'a' with {{ '{name}': 'x' }}");
    let missing = format!("//@@ module a\nexport {{}}\n//@@ module m\nimport {{ {name} as v }} from 'a'");
    for (modules, import) in [
        ("", "import(s)"),
        ("", "import('./' + u)"),
        ("", "import('x', { with: { type: u } })"),
        ("", "import('x', { with: key })"),
        (&quoted, "import('m')"),
        (&missing, "import('m')"),
    ] {
        let fuel = fuel_of_40(&imports(modules, import));
        assert!(fuel >= 40 * units as u64 / 4, "{import}: {fuel}");
    }
}

#[test]
fn import_attributes_are_paid_for_by_the_attribute() {
    let program = "//@@
const o = {}; for (let i = 0; i < 2000; i++) o['k' + i] = 'v';
(async () => { for (let i = 0; i < N; i++) try { await import('x', { with: o }) } catch { } })()";
    let fuel = fuel_of_40(program);
    assert!(fuel >= 2 * 40 * 2000, "{fuel}");
}

/// A module that cannot be linked is looked at again by each `import()`.
#[test]
fn a_failing_link_is_paid_for_each_time() {
    let names: Vec<String> = (0..20_000).map(|i| format!("v as e{i}")).collect();
    let program = format!(
        "//@@ module a
export {{}}
//@@ module m
import {{ q }} from 'a'; let v; export {{ {} }};
//@@
(async () => {{ for (let i = 0; i < N; i++) try {{ await import('m') }} catch {{ }} }})()",
        names.join(",")
    );
    let fuel = fuel_of_40(&program);
    // The first import compiles the module, which costs more than all the others.
    let once = report(Program::parse(&program.replace("N", "1")).unwrap(), LIMITS, false).fuel_used;
    let none = report(Program::parse(&program.replace("N", "0")).unwrap(), LIMITS, false).fuel_used;
    let again = fuel - (once - none);
    assert!(again >= 39 * 20_000 / 4, "{again}");
}

/// Names that differ only at their end are read in full by the sort of every namespace that has them.
#[test]
fn a_namespace_pays_for_the_length_of_its_names() {
    let length = 1000;
    let names: Vec<String> = (0..99)
        .map(|i| format!("v as {}{:02}", "x".repeat(length), i * 37 % 99))
        .collect();
    let fuel = |stars: usize| {
        let source = |i: usize| match i {
            0 => (0..stars)
                .map(|k| format!("import * as n{k} from 'm{}';", k + 2))
                .collect(),
            1 => format!("let v; export {{ {} }}", names.join(",")),
            _ => "export * from 'm1'".to_string(),
        };
        let r = report(graph(102, source, "count"), LIMITS, false);
        assert_eq!(text(r.outcome), "0");
        r.fuel_used
    };
    let one_more = (fuel(100) - fuel(1)) / 99;
    assert!(one_more >= (99 * length * 6 / 16) as u64, "{one_more}");
}

/// Reading a name in its dead zone quotes it, through a namespace or an import.
#[test]
fn a_dead_zone_error_pays_for_the_name() {
    let name = "k".repeat(100_000);
    for (import, read) in [
        ("* as ns".to_string(), format!("ns.{name}")),
        (format!("{{ {name} as z{name} }}"), format!("z{name}")),
    ] {
        let program = format!(
            "//@@ module m
import {import} from 'm'; for (let i = 0; i < N; i++) try {{ {read} }} catch {{ }} export let {name};
//@@ run m"
        );
        let fuel = fuel_of_40(&program);
        assert!(fuel >= 40 * 100_000 / 4, "{fuel}");
    }
}

/// As in `tests/limits_grow.rs`: garbage is out of the way before a module is refused for want of room.
#[test]
fn a_limit_that_modules_fit_in_is_enough_when_raised() {
    let junk = "function junk(k) { let a = []; for (let i = 0; i < k; i++) a.push({ x: i }); return a.length }";
    let names: String = (0..2000).map(|i| format!("export let v{i} = {i};")).collect();
    let calls: String = (0..2000).map(|i| format!("export function f{i}() {{}}")).collect();
    let list: Vec<String> = (0..2000).map(|i| format!("v{i}")).collect();
    let modules = [
        ("text", format!("/*{}*/ export default 1", "x".repeat(100_000))),
        ("names", names),
        ("calls", calls),
        (
            "many",
            format!("import {{ {} }} from 'names'; export default v1999", list.join(",")),
        ),
    ];
    let programs = [
        "import('text').then((m) => { out = m.default })",
        "import('names').then((m) => { junk(4000); out = Object.keys(m).length })",
        "import('calls').then((m) => { out = typeof m.f1999 })",
        "import('many').then((m) => { out = m.default })",
        "import('data', { with: { type: 'json' } }).then((m) => { out = m.default.length })",
        "import('texts', { with: { type: 'json' } }).then((m) => { out = Object.keys(m.default).length })",
        "import('q'.repeat(100000)).catch((e) => { out = e.message.length })",
        "import('text', { with: { ['q'.repeat(50000)]: '' } }).catch((e) => { out = e.message.length })",
    ];
    let step = if cfg!(debug_assertions) { 6 } else { 1 };
    for src in programs {
        let run = |memory: u64| {
            let mut p = Program::parse(&format!("{junk} var out; junk(9000); {src}\n//@@\nout")).unwrap();
            let mut entries: Vec<_> = modules.iter().map(|(k, s)| entry(k.to_string(), s.clone())).collect();
            let texts: Vec<String> = (0..1500).map(|i| format!("\"name{i}\":\"{i} {i}\"")).collect();
            for (key, source) in [
                ("data", format!("[{}1]", "1,".repeat(20_000))),
                ("texts", format!("{{{}}}", texts.join(","))),
            ] {
                entries.push(ModuleEntry {
                    kind: ModuleKind::Json,
                    ..entry(key, source)
                });
            }
            p.modules = config(entries);
            report(p, Limits { memory, ..LIMITS }, false).outcome
        };
        let expected = text(run(1 << 28));
        assert!(!expected.contains("undefined"), "{src}: {expected}");
        let works = |memory: u64| match run(memory) {
            Outcome::Trap(_) => false,
            other => text(other) == expected,
        };
        let mut first = 500_000;
        while !works(first) {
            first += first * step / 33;
            assert!(first < 1 << 26, "{src}");
        }
        let bad: Vec<u64> = (1..36)
            .step_by(step as usize)
            .map(|i| first + first * i / 60)
            .filter(|&m| !works(m))
            .collect();
        assert!(bad.is_empty(), "{src}: works at {first}, not at {bad:?}");
    }
}

/// A machine for a host that goes on with it after a limit.
fn machine(memory: u64, entries: &[(String, String)]) -> Vm {
    let mut vm = Vm::new(Budget::new(500_000_000, memory)).unwrap();
    let entries = entries.iter().map(|(k, s)| entry(k.as_str(), s.as_str())).collect();
    vm.set_modules(config(entries)).unwrap();
    vm
}

#[test]
fn a_link_that_a_limit_ended_is_done_again_from_the_start() {
    let n = 60;
    let entries: Vec<(String, String)> = (0..n)
        .map(|i| {
            let functions: String = (0..40).map(|k| format!("export function f{k}() {{ return {i} }}")).collect();
            let next = (i + 1) % n;
            let source = format!(
                "import {{ v as next, f0 as g }} from 'm{next}'; export const v = {i}; checks.push(() => next + g()); {functions}"
            );
            (format!("m{i}"), source)
        })
        .collect();
    let mut again = 0;
    for memory in (3_000_000..5_000_000).step_by(if cfg!(debug_assertions) { 79_999 } else { 3_999 }) {
        let mut vm = machine(memory, &entries);
        let junk = "var checks = [], junk = []; for (let i = 0; i < 20000; i++) junk.push([i]); 1";
        if text(vm.run_source(junk)) != "1" {
            continue;
        }
        let first = vm.run_source("import('m0'); 0");
        vm.run_source("junk = null");
        let Outcome::Ok { .. } = vm.run_module("m0") else {
            continue;
        };
        let check = "let sum = 0; for (const c of checks) sum += c(); checks.length + ' ' + sum";
        match vm.run_source(check) {
            Outcome::Trap(_) => continue,
            other => assert_eq!(text(other), "\"60 3540\"", "{memory}"),
        }
        again += u32::from(matches!(first, Outcome::Trap(_)));
    }
    assert!(
        again > if cfg!(debug_assertions) { 0 } else { 20 },
        "a limit struck too seldom: {again}"
    );
}

#[test]
fn a_module_that_a_limit_ended_fails_for_good() {
    const HOG: &str = "{ const a = []; for (;;) a.push([a.length]); } export const v = 1";
    const STOPPED: &str = "RangeError: A module was stopped before it was done";
    let entries = [
        ("hog", format!("globalThis.runs = (globalThis.runs ?? 0) + 1; {HOG}")),
        ("user", "import { v } from 'hog'; globalThis.used = v".into()),
        ("later", format!("await 0; {HOG}")),
        ("later user", "import { v } from 'later'; globalThis.used = v".into()),
        ("fine", "export const v = 'fine'".into()),
    ]
    .map(|(k, s)| (k.to_string(), s));
    let mut vm = machine(4 << 20, &entries);
    for key in ["hog", "later"] {
        let waits =
            format!("var told; import('{key} user'.replace('hog ', '')).catch((e) => {{ told = String(e) }}); 0");
        assert!(matches!(vm.run_source(&waits), Outcome::Trap(_)), "{key}");
        for again in [
            key.to_string(),
            format!("{key} user").replace("hog ", ""),
            key.to_string(),
        ] {
            assert_eq!(text(vm.run_module(&again)), STOPPED, "{again}");
        }
        if key == "later" {
            // This `import()` was already waiting for the module; the other one was cut off with it.
            assert_eq!(text(vm.run_source("told")), format!("\"{STOPPED}\""));
        }
        let ask = format!("import('{key}').catch((e) => {{ told = 'again ' + e }}); 0");
        assert_eq!(text(vm.run_source(&ask)), "0");
        assert_eq!(text(vm.run_source("told")), format!("\"again {STOPPED}\""), "{key}");
    }
    assert_eq!(text(vm.run_source("runs + typeof used")), "\"1undefined\"");
    assert_eq!(
        text(vm.run_source("import('fine').then((m) => { told = m.v }); 0")),
        "0"
    );
    assert_eq!(text(vm.run_source("told")), "\"fine\"");
}

#[test]
fn who_waits_for_a_module_that_was_cut_off_is_told() {
    let entries = [
        (
            "slow",
            "await new Promise((r) => { go = r }); log.push('slow done'); export const v = 1",
        ),
        (
            "user",
            "import { v } from 'slow'; log.push('user done'); export default v",
        ),
        ("top", "import 'user'; log.push('top done')"),
    ]
    .map(|(k, s)| (k.to_string(), s.to_string()));
    let ask = "var go, log = [], errors = [];
        for (const k of ['slow', 'user', 'top']) import(k).then(() => log.push(k), (e) => { log.push('no ' + k); errors.push(e) });
        0";
    let end = "log.join() + '|' + errors.every((e) => e === errors[0]) + '|' + errors[0]";
    let told = "\"no slow,no user,no top|true|RangeError: A module was stopped before it was done\"";
    // Something else meets the memory limit, in a script or in a job, or something unsupported in a job.
    for (stop, trap) in [
        ("'x'.repeat(5000000).length", true),
        ("Promise.resolve().then(() => 'x'.repeat(5000000)); 1", true),
        ("Promise.resolve().then(() => 'x'.repeat(5000000)); throw 1", true),
        ("Promise.resolve().then(() => 'e\\u0301'.normalize()); 1", false),
        ("Promise.resolve().then(() => 'e\\u0301'.normalize()); throw 1", false),
    ] {
        let mut vm = machine(4 << 20, &entries);
        assert_eq!(text(vm.run_source(ask)), "0");
        match vm.run_source(stop) {
            Outcome::Trap(_) if trap => {}
            Outcome::Unsupported { .. } if !trap => {}
            other => panic!("{stop}: {other:?}"),
        }
        // No one has to ask for a module again, and any run will do.
        vm.run_source("0");
        assert_eq!(text(vm.run_source(end)), told, "{stop}");
        // What it was waiting for can still come. It is done for all that.
        vm.run_source("log = []; go(); 0");
        assert_eq!(text(vm.run_source("log.join()")), "\"slow done\"", "{stop}");
        assert_eq!(
            text(vm.run_module("top")),
            "RangeError: A module was stopped before it was done",
            "{stop}"
        );
    }
}

#[test]
fn an_import_whose_own_job_was_stopped_is_told() {
    let entries = [
        ("hog", "const a = []; for (;;) a.push([a.length])"),
        ("needs", "import 'hog'; log.push('needs ran')"),
        ("wait", "await new Promise((r) => { go = r }); log.push('waited')"),
    ]
    .map(|(k, s)| (k.to_string(), s.to_string()));
    let mut vm = machine(4 << 20, &entries);
    let ask = "var go, log = [];
        const ask = (n, k) => import(k).then(() => log.push(n), (e) => log.push(n + ' ' + e.name));
        ask('a', 'hog'); ask('b', 'hog'); ask('c', 'needs'); 0";
    let ended = vm.run_source(ask);
    assert!(matches!(ended, Outcome::Trap(_)), "{ended:?}");
    // The jobs that were left ask for the module again, and it does not run twice.
    vm.run_source("0");
    let log = text(vm.run_source("log.sort().join()"));
    assert_eq!(log, "\"a RangeError,b RangeError,c RangeError\"");
}

#[test]
fn a_text_that_is_too_large_to_compile_stops_no_module() {
    let wait = ("wait", "await new Promise((r) => { go = r }); log.push('waited')");
    let large = ("large", &*format!("0;{}", "f(1);".repeat(50000)));
    let entries = [wait, large].map(|(k, s)| (k.to_string(), s.to_string()));
    for as_module in [false, true] {
        let mut vm = machine(8 << 20, &entries);
        vm.run_source("var go, log = []; import('wait').then(() => log.push('told'), (e) => log.push(e.name)); 0");
        let ended = match as_module {
            true => vm.run_module("large"),
            false => vm.run_source(&entries[1].1),
        };
        assert!(matches!(ended, Outcome::Trap(_)), "{ended:?}");
        vm.run_source("go(); 0");
        assert_eq!(text(vm.run_source("log.join()")), "\"waited,told\"", "{as_module}");
    }
}

#[test]
fn a_script_gets_the_memory_that_the_one_before_left() {
    let mut vm = machine(4 << 20, &[]);
    let hog = vm.run_source("{ const a = []; for (;;) a.push([a.length]); }");
    assert!(matches!(hog, Outcome::Trap(_)), "{hog:?}");
    assert_eq!(text(vm.run_source("1 + 1")), "2");
}

#[test]
fn adding_modules_later_loosens_nothing() {
    let mut vm = Vm::new(Budget::new(500_000_000, 64 << 20)).unwrap();
    let ask = "var told; import('./x').then((m) => { told = m.default }, (e) => { told = e.message }); 0";
    let mut first = config(vec![entry("app/x", "export default 'x'")]);
    first.script_key = Some("app/main".into());
    vm.set_modules(first).unwrap();
    vm.set_modules(config(vec![entry("y", "")])).unwrap();
    vm.run_source(ask);
    assert_eq!(text(vm.run_source("told")), "\"x\"");
    let mut closed = config(Vec::new());
    closed.dynamic_import = false;
    vm.set_modules(closed).unwrap();
    vm.set_modules(config(vec![entry("z", "")])).unwrap();
    vm.run_source(ask);
    assert_eq!(text(vm.run_source("told")), "\"import() is not allowed here\"");
}

/// `a` gives each of its names another one in a ring of `export *` that leads back to it: looking for the first
/// goes through every name in every module, and what that keeps counts as memory while it runs.
#[test]
fn looking_for_an_export_counts_what_it_keeps() {
    let (names, ring) = (2000, 60);
    let renamed: Vec<String> = (0..names).map(|i| format!("x{} as x{i}", i + 1)).collect();
    let mut p = Program::parse(
        "//@@ module m\nimport { x0 } from 'a'\n//@@\nvar told; import('m').catch((e) => { told = e.name })\n//@@\ntold",
    )
    .unwrap();
    let a = format!("export {{ {} }} from 'b0'", renamed.join(","));
    p.modules.entries.push(entry("a", a));
    for i in 0..ring {
        let next = if i + 1 == ring {
            "a".to_string()
        } else {
            format!("b{}", i + 1)
        };
        p.modules
            .entries
            .push(entry(format!("b{i}"), format!("export * from '{next}'")));
    }
    let limits = |memory| Limits { memory, ..LIMITS };
    let enough = report(p.clone(), limits(64 << 20), false);
    assert_eq!(text(enough.outcome), "\"SyntaxError\"");
    assert!(enough.mem_peak > names * ring * 64, "{}", enough.mem_peak);
    let little = report(p, limits(4 << 20), false);
    assert!(
        matches!(little.outcome, Outcome::Trap(Trap::OutOfMemory)),
        "{:?}",
        little.outcome
    );
}

/// The host turns `import()` off after a run was stopped: what was called before does not start its module either.
#[test]
fn an_import_that_has_not_started_its_module_heeds_the_host() {
    let mut vm = Vm::new(Budget::new(2_000_000_000, 8 << 20)).unwrap();
    vm.set_modules(config(vec![entry("a", "log.push('ran')")])).unwrap();
    let ended = vm.run_source(
        "var log = []; Promise.resolve().then(() => 'x'.repeat(50000000));
         import('a').then(() => log.push('in'), (e) => log.push(e.name + ': ' + e.message)); 0",
    );
    assert!(matches!(ended, Outcome::Trap(_)), "{ended:?}");
    let mut closed = config(Vec::new());
    closed.dynamic_import = false;
    vm.set_modules(closed).unwrap();
    vm.run_source("0");
    assert_eq!(
        text(vm.run_source("log.join()")),
        "\"TypeError: import() is not allowed here\""
    );
    assert!(matches!(vm.run_module("a"), Outcome::Ok { .. }));
}

#[test]
fn a_specifier_with_half_a_character_names_nothing() {
    let program = "var log = [];
//@@ module \u{fffd}.js
export default 1
//@@
for (const s of ['\\ud800.js', '\\udfff.js', '\\ufffd.js'])
  import(s).then((m) => log.push(m.default), (e) => log.push(e.name));
//@@
log.sort().join()";
    assert_eq!(run(program), "\"1,TypeError,TypeError\"");
}
