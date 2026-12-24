//! The grammar of modules: what is accepted, what is a SyntaxError, and the tables made of the imports
//! and exports.

use fabric_engine::budget::{Budget, Meter};
use fabric_engine::syntax::ast::{ExportEntry, ImportName, ModuleText};
use fabric_engine::syntax::{parse_module, parse_script, ErrKind};
use std::rc::Rc;

fn parse(src: &str) -> Result<ModuleText, String> {
    parse_module(Rc::new(src.chars().collect()), &Meter::unlimited()).map_err(|e| {
        assert_eq!(e.kind, ErrKind::Syntax, "{src}");
        e.msg
    })
}

fn name(n: &ImportName) -> &str {
    match n {
        ImportName::Name(n) => n,
        ImportName::Namespace => "*",
    }
}

/// The tables as text: `imported:local<request` and `exported=local`, `exported=name<request`, `*<request`.
fn tables(src: &str) -> String {
    let m = parse(src).unwrap_or_else(|e| panic!("{src}: {e}"));
    let specifier = |r: u32| m.requests[r as usize].specifier.to_rust_string();
    let mut out: Vec<String> = Vec::new();
    for i in &m.imports {
        out.push(format!("{}:{}<{}", name(&i.name), i.local, specifier(i.request)));
    }
    for e in &m.exports {
        out.push(match e {
            ExportEntry::Local { name, local } => format!("{name}={local}"),
            ExportEntry::Indirect { name: n, request, from } => format!("{n}={}<{}", name(from), specifier(*request)),
            ExportEntry::Star { request } => format!("*<{}", specifier(*request)),
        });
    }
    out.join(" ")
}

#[test]
fn imports_become_a_table() {
    let t = tables("import a from 'x'; import * as n from 'y'; import {b, c as d, default as e, 's t' as f} from 'z'");
    assert_eq!(t, "default:a<x *:n<y b:b<z c:d<z default:e<z s t:f<z");
    assert_eq!(
        tables("import a, {b} from 'x'; import c, * as d from 'x'"),
        "default:a<x b:b<x default:c<x *:d<x"
    );
    assert_eq!(
        tables("import from from 'x'; import {} from 'y'; import 'z'"),
        "default:from<x"
    );
    assert_eq!(tables("import {as as as, from} from 'x'"), "as:as<x from:from<x");
    assert_eq!(parse("import 'a'\nimport {} from 'b'").unwrap().requests.len(), 2);
}

#[test]
fn exports_become_a_table() {
    assert_eq!(
        tables("export var a, {b, c: [d]} = {}; export let e; export const f = 1"),
        "a=a b=b d=d e=e f=f"
    );
    assert_eq!(
        tables("export function f() {} export async function* g() {} export class C {}"),
        "f=f g=g C=C"
    );
    assert_eq!(
        tables("var a; export {a, a as b, a as 'c d', a as default, a as if}"),
        "a=a b=a c d=a default=a if=a"
    );
    assert_eq!(
        tables("export * from 'x'; export * as n from 'x'; export * as 'q' from 'x'"),
        "*<x n=*<x q=*<x"
    );
    assert_eq!(
        tables("export {a, if as b, 'c' as 'd', default} from 'x'"),
        "a=a<x b=if<x d=c<x default=default<x"
    );
}

#[test]
fn a_default_export_has_a_hidden_name_unless_it_declares_one() {
    assert_eq!(tables("export default 1 + 1"), "default=*default*");
    assert_eq!(tables("export default class {}"), "default=*default*");
    assert_eq!(tables("export default class C {}"), "default=C");
    assert_eq!(tables("export default function f() {}"), "default=f");
    assert_eq!(tables("export default async () => 1"), "default=*default*");
    assert_eq!(tables("export default async\nfunction f() {}"), "default=*default*");
    let m = parse("export default async function* () {} ;").unwrap();
    let f = m.default_fn.expect("kept apart");
    assert!(f.is_async && f.generator && f.name.is_none());
    // The text is that of the function, without `export default`.
    assert_eq!((f.start, f.end), (15, 36));
}

#[test]
fn an_export_of_an_import_is_an_export_of_the_other_module() {
    assert_eq!(tables("export {a as b}; import {c as a} from 'x'"), "c:a<x b=c<x");
    assert_eq!(tables("import a from 'x'; export {a}"), "default:a<x a=default<x");
    // A namespace is a value of its own.
    assert_eq!(tables("import * as n from 'x'; export {n}"), "*:n<x n=n");
}

#[test]
fn attributes_are_kept() {
    let m = parse("import a from 'x' with {type: 'json', 'b c': 'd',}; export * from 'y' with {}").unwrap();
    let text = |r: usize| -> Vec<String> {
        let pair = |(k, v): &(_, _)| -> String {
            let (k, v): (&fabric_engine::chars::Chars, &fabric_engine::chars::Chars) = (k, v);
            format!("{}={}", k.to_rust_string(), v.to_rust_string())
        };
        m.requests[r].attributes.iter().map(pair).collect()
    };
    assert_eq!(text(0), ["type=json", "b c=d"]);
    assert!(text(1).is_empty());
}

#[test]
fn await_is_an_operator_at_the_top_only() {
    for src in [
        "await 1",
        "for await (const x of []);",
        "{ await 1 }",
        "export default await 1",
        "class C extends (await 1) {}",
        "class C { [await 1]() {} }",
    ] {
        assert!(parse(src).unwrap().has_await, "{src}");
    }
    for src in [
        "async function f() { await 1 }",
        "async () => await 1",
        "async () => { for await (x of y); }",
    ] {
        assert!(!parse(src).unwrap().has_await, "{src}");
    }
    for src in [
        "function f() { await 1 }",
        "() => await 1",
        "() => { await 1 }",
        "(a = await 1) => 1",
        "var await",
        "await: 1",
        "function await() {}",
        "(function await() {})",
        "class await {}",
        "(await) => 1",
        "await => 1",
        "({await})",
        "class C { static { await 1 } }",
        "class C { x = await 1 }",
        "import await from 'x'",
        "import {await} from 'x'",
        "export {await}",
    ] {
        assert!(parse(src).is_err(), "{src}");
    }
    assert!(parse("({await: 1}).await; import {await as a} from 'x'").is_ok());
}

#[test]
fn what_is_not_a_module() {
    for src in [
        "import a, b from 'x'",
        "import a",
        "import {a}",
        "import {if} from 'x'",
        "import {default} from 'x'",
        "import {'a'} from 'x'",
        "import {'\\uD800' as a} from 'x'",
        "import {eval} from 'x'",
        "import {a as arguments} from 'x'",
        "import {let} from 'x'",
        "import * from 'x'",
        "import {a, a} from 'x'",
        "import a from 'x'; import {a} from 'y'",
        "import a from 'x' import b from 'y'",
        "import a fr\\u006fm 'x'",
        "import a from 'x' with {b: 1}",
        "import a from 'x' with {b: 'c', 'b': 'd'}",
        "import a from 'x' assert {b: 'c'}",
        "{ import 'x' }",
        "{ export {} }",
        "function f() { export default 1 }",
        "if (1) import 'x'",
        "export a",
        "export 1",
        "export {'a'}",
        "export {'a' as b}",
        "export {if}",
        "export {a as '\\uDC00'} from 'x'",
        "export * as a, b from 'x'",
        "export *",
        "export var a; export {a}",
        "export default 1; export default 2",
        "export default 1, 2",
        "export default var a",
        "export default const a = 1",
        "export async () => 1",
        "export var a, a as b",
        "export {a} from 'x'; export {b as a} from 'y'",
        "with (a) {}",
        "<!-- a comment in a script",
        "a\n--> a comment in a script",
        "010",
        "'\\07'",
        "import '\\07'",
        "return",
        "yield = 1",
        "new.target",
        "super.x",
        "import.met\\u0061",
        "import.metal",
        "import.meta = 1",
        "import.meta++",
        "({a: import.meta} = {})",
    ] {
        assert!(parse(src).is_err(), "{src}");
    }
    assert!(parse("import.meta.url; new import.meta.C; import\n.meta; a--\n> b").is_ok());
}

#[test]
fn scripts_have_import_calls_and_nothing_else() {
    for src in [
        "import('x')",
        "import('x', {with: {}}, )",
        "import('x',).then(f)",
        "new (import('x'))",
        "x = {import: 1, export: 2}; x.import; x.export",
        "var await; await: 1",
        "async () => await import('x')",
        "import((...a) => 1)",
    ] {
        assert!(parse_script(src, false).is_ok(), "{src}");
    }
    for src in [
        "import 'x'",
        "import a from 'x'",
        "export var a",
        "import.meta",
        "import()",
        "import(...a)",
        "import(1, 2, 3)",
        "import('x') = 1",
        "import('x')++",
        "new import('x')",
        "new import('x').y",
        "import.defer('x')",
        "imp\\u006frt('x')",
        "import",
        "typeof import",
    ] {
        assert_eq!(parse_script(src, false).unwrap_err().kind, ErrKind::Syntax, "{src}");
    }
}

/// A module is paid for as a script is: a budget too small for it stops the parser in the middle.
#[test]
fn a_module_is_metered() {
    let many: String = (0..20_000)
        .map(|i| format!("import a{i} from 'x'; export {{a{i}}};\n"))
        .collect();
    let source: Rc<Vec<char>> = Rc::new(many.chars().collect());
    let stop = |fuel: u64, memory: u64| {
        let e = parse_module(source.clone(), &Budget::new(fuel, memory).open_meter()).unwrap_err();
        assert!(matches!(e.kind, ErrKind::Stopped(_)), "{e:?}");
    };
    stop(1 << 30, 4 << 20);
    stop(100_000, 1 << 30);
    assert!(parse_module(source.clone(), &Budget::new(1 << 30, 1 << 30).open_meter()).is_ok());
}
