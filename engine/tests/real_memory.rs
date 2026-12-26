//! What the memory model counts against what the machine really holds, for many of each kind of value. The prices
//! are fixed numbers, so nothing else would notice a type that outgrows its price.
//!
//! An allocator that adds up its live blocks measures what is held, each block for what the allocator of
//! glibc takes for it. Lists and arenas double when they are full, which the model does not count, so more
//! than the counted bytes is held just after that, and the bound leaves room for it.

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static LIVE: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

fn block(bytes: usize) -> usize {
    ((bytes + 23) & !15).max(32)
}

fn taken(bytes: usize) {
    let _ = LIVE.try_with(|live| {
        live.set(live.get() + block(bytes));
        let _ = PEAK.try_with(|peak| peak.set(peak.get().max(live.get())));
    });
}

fn given_back(bytes: usize) {
    let _ = LIVE.try_with(|live| live.set(live.get().saturating_sub(block(bytes))));
}

// SAFETY: every call goes to the system's allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        taken(layout.size());
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        given_back(layout.size());
        System.dealloc(at, layout)
    }
    unsafe fn realloc(&self, at: *mut u8, layout: Layout, bytes: usize) -> *mut u8 {
        let new = System.realloc(at, layout, bytes);
        given_back(layout.size());
        taken(bytes);
        new
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The peaks of a run: counted bytes, held bytes.
fn peaks(source: &str) -> (u64, u64) {
    LIVE.set(0);
    PEAK.set(0);
    let r = Vm::run(
        source,
        Limits {
            fuel: 1 << 40,
            memory: 1 << 32,
        },
    );
    assert!(matches!(r.outcome, Outcome::Ok { .. }), "{source}: {:?}", r.outcome);
    (r.mem_peak, PEAK.get() as u64)
}

/// How many there are of a kind: just before and just after the arenas double, and between.
const COUNTS: [u64; 3] = [16_000, 17_000, 24_000];

/// `@N` values of each kind. All of them stay alive.
const KINDS: &[(&str, &str)] = &[
    ("empty object", r"var a=[];for(var i=0;i<@N;i++)a.push({}); 1"),
    ("object 1 prop", r"var a=[];for(var i=0;i<@N;i++)a.push({x:i}); 1"),
    ("object 2 props", r"var a=[];for(var i=0;i<@N;i++)a.push({x:i,y:i}); 1"),
    (
        "object 5 props",
        r"var a=[];for(var i=0;i<@N;i++)a.push({a:i,b:i,c:i,d:i,e:i}); 1",
    ),
    (
        "object 5 props added",
        r"var a=[];for(var i=0;i<@N;i++){var o={};o.a=o.b=o.c=o.d=o.e=i;a.push(o)}1",
    ),
    ("empty array", r"var a=[];for(var i=0;i<@N;i++)a.push([]); 1"),
    ("array of 1", r"var a=[];for(var i=0;i<@N;i++)a.push([i]); 1"),
    (
        "array of 1 pushed",
        r"var a=[];for(var i=0;i<@N;i++){var b=[];b.push(i);a.push(b)}1",
    ),
    (
        "array of 5 pushed",
        r"var a=[];for(var i=0;i<@N;i++){var b=[];b.push(1,2,3,4);b.push(i);a.push(b)}1",
    ),
    ("number in array", r"var a=[];for(var i=0;i<@N;i++)a.push(i); 1"),
    ("closure", r"var a=[];for(var i=0;i<@N;i++)a.push(()=>1); 1"),
    ("function", r"var a=[];for(var i=0;i<@N;i++)a.push(function(){}); 1"),
    ("closure with let", r"var a=[];for(let i=0;i<@N;i++)a.push(()=>i); 1"),
    ("short string", r"var a=[];for(var i=0;i<@N;i++)a.push('s'+i); 1"),
    (
        "one-char string wide",
        r"var a=[];for(var i=0;i<@N;i++)a.push(String.fromCharCode(1000+i%60000)); 1",
    ),
    (
        "string 40",
        r"var a=[];for(var i=0;i<@N;i++)a.push('0123456789012345678901234567890123'+i); 1",
    ),
    ("rope", r"var a=[],s='x'.repeat(40);for(var i=0;i<@N;i++)a.push(s+s); 1"),
    (
        "slice",
        r"var a=[],s='x'.repeat(4000);for(var i=0;i<@N;i++)a.push(s.slice(0,30)); 1",
    ),
    ("bigint", r"var a=[];for(var i=0;i<@N;i++)a.push(BigInt(i)); 1"),
    (
        "bigint 128",
        r"var a=[];for(var i=0;i<@N;i++)a.push(BigInt(i)+(1n<<127n)); 1",
    ),
    ("symbol", r"var a=[];for(var i=0;i<@N;i++)a.push(Symbol()); 1"),
    (
        "symbol described",
        r"var a=[];for(var i=0;i<@N;i++)a.push(Symbol('abc')); 1",
    ),
    ("Symbol.for", r"for(var i=0;i<@N;i++)Symbol.for('k'+i); 1"),
    ("new key in object", r"var o={};for(var i=0;i<@N;i++)o['k'+i]=1; 1"),
    (
        "own-key objects",
        r"var a=[];for(var i=0;i<@N;i++)a.push({['k'+i]:1}); 1",
    ),
    ("sparse index", r"var o={};for(var i=0;i<@N;i++)o[i*7+5000000]=1; 1"),
    ("Map number", r"var m=new Map;for(var i=0;i<@N;i++)m.set(i,i); 1"),
    ("Set number", r"var m=new Set;for(var i=0;i<@N;i++)m.add(i); 1"),
    ("Set string", r"var m=new Set;for(var i=0;i<@N;i++)m.add('k'+i); 1"),
    ("Set object", r"var m=new Set;for(var i=0;i<@N;i++)m.add({}); 1"),
    ("Set bigint", r"var m=new Set;for(var i=0;i<@N;i++)m.add(BigInt(i)); 1"),
    (
        "WeakMap",
        r"var a=[],m=new WeakMap;for(var i=0;i<@N;i++){var o={};a.push(o);m.set(o,1)}1",
    ),
    (
        "WeakSet",
        r"var a=[],m=new WeakSet;for(var i=0;i<@N;i++){var o={};a.push(o);m.add(o)}1",
    ),
    ("empty Map", r"var a=[];for(var i=0;i<@N;i++)a.push(new Map); 1"),
    ("Map of 1", r"var a=[];for(var i=0;i<@N;i++)a.push(new Map([[1,2]])); 1"),
    ("Set of 1", r"var a=[];for(var i=0;i<@N;i++)a.push(new Set([1])); 1"),
    (
        "WeakRef",
        r"var a=[],o={};for(var i=0;i<@N;i++)a.push(new WeakRef(o)); 1",
    ),
    (
        "FinalizationRegistry",
        r"var a=[];for(var i=0;i<@N;i++)a.push(new FinalizationRegistry(()=>1)); 1",
    ),
    (
        "registered",
        r"var a=[],r=new FinalizationRegistry(()=>1);for(var i=0;i<@N;i++){var o={};a.push(o);r.register(o,1)}1",
    ),
    (
        "registered same",
        r"var o={},r=new FinalizationRegistry(()=>1);for(var i=0;i<@N;i++)r.register(o,1); 1",
    ),
    (
        "promise",
        r"var a=[];for(var i=0;i<@N;i++)a.push(new Promise(()=>1)); 1",
    ),
    (
        "Promise.resolve",
        r"var a=[];for(var i=0;i<@N;i++)a.push(Promise.resolve(1)); 1",
    ),
    (
        "pending then",
        r"var a=[],p=new Promise(()=>1);for(var i=0;i<@N;i++)p.then(()=>1); 1",
    ),
    (
        "then each",
        r"var a=[];for(var i=0;i<@N;i++){var p=new Promise(()=>1);p.then(()=>1);a.push(p)}1",
    ),
    (
        "queued job",
        r"var p=Promise.resolve();for(var i=0;i<@N;i++)p.then(()=>1); 1",
    ),
    (
        "withResolvers",
        r"var a=[];for(var i=0;i<@N;i++)a.push(Promise.withResolvers()); 1",
    ),
    (
        "generator unstarted",
        r"function*g(){yield 1}var a=[];for(var i=0;i<@N;i++)a.push(g()); 1",
    ),
    (
        "generator started",
        r"function*g(){yield 1}var a=[];for(var i=0;i<@N;i++){var x=g();x.next();a.push(x)}1",
    ),
    (
        "async generator",
        r"async function*g(){yield 1}var a=[];for(var i=0;i<@N;i++)a.push(g()); 1",
    ),
    (
        "async generator queued",
        r"async function*g(){await new Promise(()=>1)}var a=[];for(var i=0;i<@N;i++){var x=g();x.next();x.next();a.push(x)}1",
    ),
    (
        "async function waiting",
        r"var p=new Promise(()=>1);async function f(){await p}for(var i=0;i<@N;i++)f(); 1",
    ),
    (
        "array iterator",
        r"var a=[],b=[1];for(var i=0;i<@N;i++)a.push(b.values()); 1",
    ),
    (
        "map iterator",
        r"var a=[],b=new Map;for(var i=0;i<@N;i++)a.push(b.values()); 1",
    ),
    (
        "string iterator",
        r"var a=[];for(var i=0;i<@N;i++)a.push('ab'[Symbol.iterator]()); 1",
    ),
    (
        "iterator helper",
        r"var a=[];for(var i=0;i<@N;i++)a.push([1].values().map(x=>x)); 1",
    ),
    (
        "matchAll",
        r"var a=[];for(var i=0;i<@N;i++)a.push('ab'.matchAll(/a/g)); 1",
    ),
    ("regexp literal", r"var a=[];for(var i=0;i<@N;i++)a.push(/a+b/); 1"),
    (
        "RegExp constructed",
        r"var a=[];for(var i=0;i<@N;i++)a.push(new RegExp('a+b')); 1",
    ),
    (
        "RegExp groups",
        r"var a=[];for(var i=0;i<@N;i++)a.push(new RegExp('(?<n>a)(b)[c-f]*')); 1",
    ),
    (
        "exec result",
        r"var a=[];for(var i=0;i<@N;i++)a.push(/a(b)/.exec('ab')); 1",
    ),
    ("Date", r"var a=[];for(var i=0;i<@N;i++)a.push(new Date(i)); 1"),
    ("Error", r"var a=[];for(var i=0;i<@N;i++)a.push(new Error('x')); 1"),
    (
        "Proxy",
        r"var a=[],t={};for(var i=0;i<@N;i++)a.push(new Proxy(t,{})); 1",
    ),
    (
        "Proxy same handler",
        r"var a=[],t={};for(var i=0;i<@N;i++)a.push(new Proxy(t,t)); 1",
    ),
    (
        "bound",
        r"var a=[];function f(){}for(var i=0;i<@N;i++)a.push(f.bind()); 1",
    ),
    (
        "bound args",
        r"var a=[];function f(){}for(var i=0;i<@N;i++)a.push(f.bind(1,2,3)); 1",
    ),
    (
        "arguments",
        r"function f(){return arguments}var a=[];for(var i=0;i<@N;i++)a.push(f()); 1",
    ),
    (
        "arguments mapped",
        r"function f(x,y){return arguments}var a=[];for(var i=0;i<@N;i++)a.push(f(1,2)); 1",
    ),
    (
        "accessor",
        r"var a=[];for(var i=0;i<@N;i++)a.push({get x(){return 1}}); 1",
    ),
    (
        "ArrayBuffer 0",
        r"var a=[];for(var i=0;i<@N;i++)a.push(new ArrayBuffer(0)); 1",
    ),
    (
        "ArrayBuffer 8",
        r"var a=[];for(var i=0;i<@N;i++)a.push(new ArrayBuffer(8)); 1",
    ),
    (
        "Uint8Array 1",
        r"var a=[];for(var i=0;i<@N;i++)a.push(new Uint8Array(1)); 1",
    ),
    (
        "view of one buffer",
        r"var a=[],b=new ArrayBuffer(8);for(var i=0;i<@N;i++)a.push(new Uint8Array(b)); 1",
    ),
    (
        "DataView",
        r"var a=[],b=new ArrayBuffer(8);for(var i=0;i<@N;i++)a.push(new DataView(b)); 1",
    ),
    (
        "Number object",
        r"var a=[];for(var i=0;i<@N;i++)a.push(new Number(1)); 1",
    ),
    (
        "String object",
        r"var a=[];for(var i=0;i<@N;i++)a.push(new String('a')); 1",
    ),
    (
        "Symbol object",
        r"var a=[];for(var i=0;i<@N;i++)a.push(Object(Symbol.iterator)); 1",
    ),
    (
        "class instance",
        r"class A{#x=1;y=2}var a=[];for(var i=0;i<@N;i++)a.push(new A); 1",
    ),
    ("class", r"var a=[];for(var i=0;i<@N;i++)a.push(class{m(){}}); 1"),
    (
        "large object, half deleted",
        r"var a=[];for(var i=0;i<(@N/100);i++){var o={};for(var j=0;j<129;j++)o[j*5]=j;for(var j=0;j<64;j++)delete o[j*5];a.push(o)}1",
    ),
    (
        "large object, few left",
        r"var a=[];for(var i=0;i<(@N/100);i++){var o={};for(var j=0;j<129;j++)o[j*5]=j;for(var j=0;j<119;j++)delete o[j*5];a.push(o)}1",
    ),
    (
        "deleted key object",
        r"var a=[];for(var i=0;i<@N;i++){var o={x:1,y:2};delete o.x;a.push(o)}1",
    ),
    (
        "null proto",
        r"var a=[];for(var i=0;i<@N;i++)a.push(Object.create(null)); 1",
    ),
    (
        "own proto each",
        r"var a=[];for(var i=0;i<@N;i++)a.push(Object.create({})); 1",
    ),
    (
        "frozen",
        r"var a=[];for(var i=0;i<@N;i++)a.push(Object.freeze({x:1})); 1",
    ),
    ("rawJSON", r"var a=[];for(var i=0;i<@N;i++)a.push(JSON.rawJSON('1')); 1"),
    ("JSON.parse objects", r#"JSON.parse('['+'{"a":1},'.repeat(@N)+'1]'); 1"#),
    (
        "module-like closures env",
        r"function f(x){return {g(){return x},s(v){x=v}}}var a=[];for(var i=0;i<@N;i++)a.push(f(i)); 1",
    ),
    (
        "template object",
        r"var a=[];function t(s){return s}for(var i=0;i<(@N/100);i++)a.push(Function('t','return t`a${1}b`')(t)); 1",
    ),
    (
        "Function()",
        r"var a=[];for(var i=0;i<(@N/100);i++)a.push(Function('return '+i)); 1",
    ),
];

/// The most that may be held for each counted byte. A list that has just doubled holds twice its items, and on
/// top of that come the old and the new storage while the items move.
const MOST: f64 = 2.1;
/// The least: a price far above what is held would take memory from programs for nothing.
const LEAST: f64 = 0.8;

#[test]
#[cfg_attr(
    not(target_pointer_width = "64"),
    ignore = "the prices are for 64-bit targets, where values are largest"
)]
fn every_kind_of_value_counts_for_about_what_it_takes() {
    let measure = |kinds: &[(&str, &str)]| {
        let mut wrong = Vec::new();
        for (name, source) in kinds {
            let none = peaks(&source.replace("@N", "0"));
            for n in COUNTS {
                let some = peaks(&source.replace("@N", &n.to_string()));
                let counted = (some.0 - none.0) as f64 / n as f64;
                let held = some.1.saturating_sub(none.1) as f64 / n as f64;
                let ratio = held / counted;
                if std::env::var_os("SHOW").is_some() {
                    println!("{name:<28} {n:>6} counted {counted:>7.1} held {held:>7.1} {ratio:>5.2}");
                }
                if !(LEAST..=MOST).contains(&ratio) {
                    wrong.push(format!("{name}, {n}: {held:.0} bytes held, {counted:.0} counted"));
                }
            }
        }
        wrong
    };
    // Each thread has its own sums.
    let wrong: Vec<String> = std::thread::scope(|s| {
        let parts: Vec<_> = KINDS
            .chunks(KINDS.len().div_ceil(4))
            .map(|part| {
                std::thread::Builder::new()
                    .stack_size(64 << 20)
                    .spawn_scoped(s, move || measure(part))
                    .expect("a thread")
            })
            .collect();
        parts.into_iter().flat_map(|t| t.join().expect("measured")).collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
