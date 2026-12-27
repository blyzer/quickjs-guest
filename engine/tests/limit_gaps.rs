//! A memory limit that works stays enough when it is raised, for built-in functions that make much in one call. Each program has
//! something large and many small objects die before the call, which no collection has seen yet.

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;

fn works(src: &str, memory: u64) -> bool {
    let src = src.to_string();
    let run = move || Vm::run(&src, Limits { fuel: u64::MAX, memory }).outcome;
    let outcome = std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
    matches!(outcome, Outcome::Ok { .. })
}

fn works_above_the_lowest(programs: &[(&str, &str)]) {
    for (before, call) in programs {
        let src = format!(
            "const kept = []; for (let i = 0; i < 700; i++) kept.push({{i}}); {before}; let big = new ArrayBuffer(12000); \
             for (let i = 0; i < 700; i++) ({{i}}); big = null; {call}; 0"
        );
        check(&src);
    }
}

/// The lowest limit that works, or one of them.
fn lowest(src: &str) -> u64 {
    let (mut low, mut high) = (0, 4 << 20);
    while high - low > 64 {
        let memory = (low + high) / 2;
        *(if works(src, memory) { &mut high } else { &mut low }) = memory;
    }
    high
}

/// Every limit from the lowest that works up to 36 KB above it works as well.
fn check(src: &str) {
    let high = lowest(src);
    let works = |memory| works(src, memory);
    // The search can end above limits that fail, with some that work below them.
    let limits = (0..=48).map(|i| (high + i * 1500).saturating_sub(36_000));
    let failing: Vec<u64> = limits.skip_while(|&m| !works(m)).filter(|&m| !works(m)).collect();
    assert!(failing.is_empty(), "{src}\n{high}: {failing:?} fail");
}

#[test]
fn arrays() {
    works_above_the_lowest(&[
        ("let s=new Array(1000).fill(1)", "s.forEach(Object)"),
        ("let s=new Array(1000).fill(1), f=Object.bind(null,1)", "s.reduce(f)"),
        ("let s=new BigInt64Array(1000).fill(77n)", "[].includes.call(s,1)"),
        ("let s=new BigInt64Array(1000)", "[].fill.call(s,true)"),
        ("let s=new Array(500).fill(1), f=Object", "Array.from.call(f,s)"),
        ("let s={length:0}, a=new Array(500).fill(1)", "[].push.apply(s,a)"),
    ]);
}

#[test]
fn typed_arrays() {
    works_above_the_lowest(&[
        (
            "let s=new Float64Array(1000).fill(1.5), f=Object.bind(null,1)",
            "s.reduce(f)",
        ),
        ("let s=new Float64Array(1000).fill(1.5)", "s.join()"),
        ("let s=new BigInt64Array(1000).fill(7n)", "s.indexOf(8n)"),
        (
            "let s=new Array(1000).fill(true), b=new BigInt64Array(1000); for (let i = 0; i < 2000; i++) [i]",
            "b.set(s)",
        ),
        (
            "let s=new Array(1000).fill(true); for (let i = 0; i < 2000; i++) [i]",
            "BigInt64Array.from(s)",
        ),
        ("let s=new BigInt64Array(64).fill(7n)", "s.sort(Object.is)"),
        (
            "let s=new Array(1000).fill(1); for (let i = 0; i < 600; i++) [i]",
            "Float64Array.from(s,Object)",
        ),
    ]);
}

#[test]
fn iterators() {
    works_above_the_lowest(&[
        (
            "let s=new Array(400).fill(1); for (let i = 0; i < 1800; i++) [i]",
            "s.values().drop(399).next()",
        ),
        ("let s=new Array(400).fill(1)", "s.values().windows(400).next()"),
        (
            "let s=new Array(1000).fill(1), z=new Array(15).fill(s); for (let i = 0; i < 2400; i++) [i]",
            "Iterator.zip(z).take(200).toArray()",
        ),
        (
            "let s={}, a=[1]; for(let i=0;i<400;i++)s['k'+i]=a; let z=Iterator.zipKeyed(s)",
            "z.next()",
        ),
        ("let s=new Array(1000).fill(1)", "s.values().join('')"),
        (
            "let s=new Set; for(let i=0;i<1500;i++)s.add(i); let t=new Set",
            "s.forEach(t.add,t)",
        ),
        (
            "let s=new Array(120).fill(1); for (let i = 0; i < 2100; i++) [i]",
            "Promise.all(s)",
        ),
        ("let s=new Array(600).fill(1)", "new AggregateError(s)"),
    ]);
}

#[test]
fn texts() {
    works_above_the_lowest(&[
        ("let s=[]; for(let i=0;i<700;i++)s.push(i+.5)", "''.concat(...s)"),
        ("let s=2n**80000n", "String(s)"),
        ("let s=new Array(8000).fill(65)", "String.fromCharCode.apply(null,s)"),
        (
            "let s=[]; for(let i=0;i<900;i++)s.push(i+.5); for (let i = 0; i < 1200; i++) [i]",
            "JSON.stringify({},s)",
        ),
        ("let s='['+'1.5,'.repeat(240)+'0]'", "JSON.parse(s,Object)"),
        (
            "let r=new RegExp('(a)'.repeat(130),'d'), s='a'.repeat(130); for (let i = 0; i < 2400; i++) [i]",
            "r.exec(s)",
        ),
        (
            "let r='', s='a'.repeat(100); for(let i=0;i<100;i++)r+='(?<a'+i+'>a)'; r=new RegExp(r)",
            "r.exec(s)",
        ),
        (
            "let r=/(?<y>b)/, s='$<y>'.repeat(3000); for (let i = 0; i < 1200; i++) [i]",
            "'abc'.replace(r,s)",
        ),
    ]);
}

#[test]
fn properties() {
    works_above_the_lowest(&[
        ("let s={}; for(let i=0;i<300;i++)s['k'+i]=i", "Object.assign({},s)"),
        ("let s={}; for(let i=0;i<300;i++)s['k'+i]=i", "({...s})"),
        (
            "let s=new Map; for(let i=0;i<300;i++)s.set('k'+i,i); for (let i = 0; i < 2100; i++) [i]",
            "Object.fromEntries(s)",
        ),
        (
            "let s=[]; for(let i=0;i<600;i++)s.push('k'+i); let p=new Proxy({},{ownKeys(){return s}})",
            "Reflect.ownKeys(p)",
        ),
        (
            "let s=[]; for(let i=0;i<60;i++)s.push(10n**252n+BigInt(i)); for (let i = 0; i < 2100; i++) [i]",
            "Object.groupBy(s,String)",
        ),
    ]);
}

#[test]
fn others() {
    // No garbage waits here that would be a reason to collect.
    check(
        "let live=[];for(let i=0;i<500;i++)live.push({i});let a=[];for(let i=0;i<40;i++)a.push(i);let B=new ArrayBuffer(40000); \
         Array.from([1]);B=null;Object.defineProperty(a,0,{enumerable:false});a.length",
    );
    check(
        "var a=[];for(var i=0;i<4200;i++)a.push(i+0.5);var k=[];for(var i=0;i<500;i++)k.push({i});var d=new Uint8Array(10000); \
         for(var i=0;i<2000;i++)({x:i,y:[i]});d=0;String.raw({raw:a});0",
    );
}

#[test]
fn long_values() {
    // The room for the source text a reviver gets has to be found even when little was taken since the last collection.
    check(
        "const kept=[];for(let i=0;i<700;i++)kept.push({i});let s='[1,1'+'0'.repeat(40000)+']';let big=new ArrayBuffer(20000); \
         JSON.parse(s,(k,v)=>{if(v===1){for(let i=0;i<6;i++)new ArrayBuffer(4000);big=null;}return v});0",
    );
}

#[test]
fn a_match_with_names_does_not_collect_every_time() {
    let src = "var live=[];for(var i=0;i<2000;i++)live.push({i});var s='a';for(var i=0;i<62;i++)s+='(?<n'+i+'>x)?'; \
               var r=new RegExp(s),c=0;for(var i=0;i<1000;i++){c+=r.exec('a').length}c";
    let limit = lowest(src) + 40_000;
    let collections = Vm::run(
        src,
        Limits {
            fuel: u64::MAX,
            memory: limit,
        },
    )
    .collections;
    assert!(collections < 500, "{collections}");
}

#[test]
fn matches_of_many_groups() {
    // The pairs of the `d` flag, the names, and the arguments of a replacement function: each takes many KB.
    let limits = |src: &str, up: u64, step: usize| {
        let low = lowest(src);
        let failing: Vec<u64> = (0..up).step_by(step).filter(|&more| !works(src, low + more)).collect();
        assert!(failing.is_empty(), "{src}\n{low}: {failing:?} fail");
    };
    limits(
        "var r=new RegExp('^'+'(?=(.*))'.repeat(500),'d'),t='\\u4e00'.repeat(100),c=0;for(var i=0;i<12;i++){c+=r.exec(t).length}c",
        90_000,
        2000,
    );
    limits(
        "var s='';for(var i=0;i<600;i++)s+='(?<n'+i+'>b)?';var r=new RegExp(s,'d');s=null;var B=new ArrayBuffer(1000000), \
         t='b'.repeat(600),c=0;for(var i=0;i<12;i++)c+=r.exec(t).length;c",
        80_000,
        1000,
    );
    limits(
        "var s='';for(var i=0;i<500;i++)s+='(?<n'+i+'>b)?';var r=new RegExp(s+'c','g');s=null; \
         var B=new ArrayBuffer(1000000),t=('b'.repeat(500)+'c').repeat(4),c=0; \
         for(var i=0;i<12;i++)c+=t.replace(r,function(a){return arguments.length+'q'}).length;c",
        70_000,
        1000,
    );
}

#[test]
fn long_names_of_zip_keyed() {
    let src = "const kept=[];for(let i=0;i<700;i++)kept.push({i}); \
               const o={};for(let i=0;i<10;i++)o['k'+i+'w'.repeat(2500)]=[1,2,3]; \
               for(let j=0;j<16;j++)Iterator.zipKeyed(o);0";
    check(src);
}

#[test]
fn disposal() {
    works_above_the_lowest(&[
        (
            "let s=new DisposableStack; for (let i = 0; i < 400; i++) s.defer(Object)",
            "s.dispose()",
        ),
        (
            "let s=new DisposableStack, f=Object.bind(null,1); for (let i = 0; i < 400; i++) s.defer(f)",
            "s.dispose()",
        ),
        (
            "let s=new DisposableStack, f=() => { throw 1 }; for (let i = 0; i < 400; i++) s.defer(f)",
            "try { s.dispose() } catch {}",
        ),
        (
            "let s=new DisposableStack",
            "for (let i = 0; i < 700; i++) s.adopt(i,Object)",
        ),
        ("let f=null", "for (let i = 0; i < 700; i++) { using x = f, y = f; }"),
        (
            "let r={[Symbol.dispose]() {}}",
            "for (let i = 0; i < 300; i++) { using x = r, y = r; }",
        ),
        (
            "let s=new AsyncDisposableStack; for (let i = 0; i < 300; i++) s.defer(Object)",
            "s.disposeAsync()",
        ),
        (
            "let r={[Symbol.dispose]() {}}",
            "(async () => { for (let i = 0; i < 200; i++) { await using x = r, y = null; } })()",
        ),
    ]);
}
