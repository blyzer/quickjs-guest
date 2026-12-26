//! What compiling a text that a script made really costs, next to what is counted for it. A counting
//! allocator measures the first; the second is the reported peak. The engine itself has no unsafe code:
//! the allocator lives in this test binary only.

mod stack;

use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::Vm;
use stack::on_test_stack;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

/// What an allocator adds to each block, about.
const HEADER: usize = 16;

thread_local! {
    static LIVE: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

fn add(n: usize) {
    let _ = LIVE.try_with(|l| {
        l.set(l.get() + n + HEADER);
        let _ = PEAK.try_with(|p| p.set(p.get().max(l.get())));
    });
}

fn remove(n: usize) {
    let _ = LIVE.try_with(|l| l.set(l.get().saturating_sub(n + HEADER)));
}

// SAFETY: every call goes to the system allocator unchanged; the counters are plain thread-local cells
// that never allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        add(l.size());
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        remove(l.size());
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        // The old and the new block both exist while the contents move.
        add(new);
        let q = System.realloc(p, l, new);
        remove(l.size());
        q
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn value(r: &Report) -> String {
    match &r.outcome {
        Outcome::Ok { value, .. } => value.clone(),
        other => format!("{other:?}"),
    }
}

/// Run `source` and measure: the report, and the most bytes that were allocated at once.
fn run(source: &str, fuel: u64, memory: u64) -> (Report, u64) {
    // The counters are the thread's own.
    on_test_stack(|| {
        let before = LIVE.get();
        PEAK.set(before);
        let r = Vm::run(source, Limits { fuel, memory });
        (r, (PEAK.get() - before) as u64)
    })
}

/// Texts that make the most of one kind of token, about `n` characters each.
const MIXES: &[(&str, &str)] = &[
    ("numbers", r#"'1;'.repeat(n/2)"#),
    ("empty statements", r#"';'.repeat(n)"#),
    ("one-letter names", r#"'a;'.repeat(n/2)"#),
    ("bang", r#"'!!!!a;'.repeat(n/6)"#),
    ("optional chains", r#"'a?.b?.c?.d;'.repeat(n/12)"#),
    ("member chain", r#"'a.b.c.d;'.repeat(n/8)"#),
    ("calls", r#"'f();'.repeat(n/4)"#),
    ("sums", r#"'a+b+c;'.repeat(n/6)"#),
    ("array holes", r#"('[' + ','.repeat(5000) + '];').repeat(n / 5003)"#),
    ("short arrays", r#"'[1];'.repeat(n/4)"#),
    ("nested arrays", r#"'[[[[[[1]]]]]];'.repeat(n/14)"#),
    ("empty arrays", r#"('[' + '[],'.repeat(5000) + '];').repeat(n / 15003)"#),
    ("object literals", r#"'({a:1});'.repeat(n/8)"#),
    ("shorthand objects", r#"'({a,b,c});'.repeat(n/10)"#),
    ("one object", r#"('({' + 'a,'.repeat(5000) + '});').repeat(n / 10005)"#),
    ("arrows", r#"'a=>1;'.repeat(n/5)"#),
    ("arrow chains", r#"'a=>a=>a=>a=>a=>1;'.repeat(n/17)"#),
    ("functions", r#"'!function(){};'.repeat(n/14)"#),
    (
        "parameters",
        r#"'!function('+Array.from({length:n/8},(_, i)=>'p'+(i+1000000)).join()+'){}'"#,
    ),
    ("class fields", r#"'(class{'+'a;'.repeat(n/2)+'})'"#),
    ("class methods", r#"'(class{'+'a(){}'.repeat(n/5)+'})'"#),
    ("empty classes", r#"'(class{});'.repeat(n/10)"#),
    ("static blocks", r#"'(class{'+'static{}'.repeat(n/8)+'})'"#),
    (
        "private methods",
        r#"'(class{'+Array.from({length:n/12},(_, i)=>'#p'+(i+1000000)+'(){}').join('')+'})'"#,
    ),
    ("var list", r#"'var a'+',a'.repeat(n/2)"#),
    (
        "distinct vars",
        r#"'var a'+Array.from({length:n/9},(_, i)=>',b'+(i+1000000)).join('')"#,
    ),
    (
        "distinct globals",
        r#"Array.from({length:n/9},(_, i)=>'b'+(i+1000000)+';').join('')"#,
    ),
    (
        "let list",
        r#"'let a'+Array.from({length:n/9},(_, i)=>',b'+(i+1000000)).join('')"#,
    ),
    ("empty ifs", r#"'if(a);'.repeat(n/6)"#),
    ("loops", r#"'for(;;);'.repeat(n/8)"#),
    ("for-of", r#"'for(a of b);'.repeat(n/12)"#),
    ("cases", r#"'switch(1){'+'case 1:'.repeat(n/7)+'}'"#),
    ("tries", r#"'try{}finally{}'.repeat(n/14)"#),
    ("patterns", r#"'[a,b]=c;'.repeat(n/8)"#),
    ("object patterns", r#"'({a,b}=c);'.repeat(n/10)"#),
    ("one long string", r#"'"'+'x'.repeat(n)+'"'"#),
    ("one long wide string", r#"'"'+'\u4e00'.repeat(n)+'"'"#),
    ("one long escaped string", r#"'"'+'\\n'.repeat(n/2)+'"'"#),
    ("short strings", r#"'"a";'.repeat(n/4)"#),
    (
        "distinct strings",
        r#"Array.from({length:n/11},(_, i)=>'"'+(i+1000000)+'";').join('')"#,
    ),
    ("string keys", r#"'({"abcdef":1,"ghijkl":2});'.repeat(n / 27)"#),
    ("one long template", r#"'`'+'x'.repeat(n)+'`'"#),
    ("wide template", r#"'`'+'\u4e00'.repeat(n)+'`'"#),
    ("empty templates", r#"'``;'.repeat(n/3)"#),
    ("substitutions", r#"'`'+'${1}'.repeat(n/4)+'`'"#),
    ("tagged templates", r#"'a``;'.repeat(n/4)"#),
    ("one long name", r#"'x'.repeat(n)"#),
    ("one long wide name", r#"'\u4e00'.repeat(n)"#),
    ("one long number", r#"'1'.repeat(n)"#),
    ("one comment", r#"'/*'+'x'.repeat(n)+'*/'"#),
    ("line comments", r#"'//\n'.repeat(n/3)"#),
    ("spaces", r#"' '.repeat(n)"#),
    ("regexps", r#"'/a/;'.repeat(n/4)"#),
    ("one long regexp", r#"'/'+'a'.repeat(n)+'/'"#),
    (
        "parentheses",
        r#"('('.repeat(300)+'1'+')'.repeat(300)+';').repeat(n/602)"#,
    ),
    ("blocks", r#"'{}'.repeat(n/2)"#),
    ("let blocks", r#"'{let a}'.repeat(n/7)"#),
    ("labels", r#"'a:;'.repeat(n/3)"#),
    // Scopes in scopes, with names that every one of them has to look at.
    (
        "vars in let blocks",
        r#"'{let y;'.repeat(50)+'var a'+Array.from({length:n/9},(_, i)=>',b'+(i+1000000)).join('')+'}'.repeat(50)"#,
    ),
    (
        "vars in catch blocks",
        r#"'try{}catch([z]){let y;'.repeat(50)+'var a'+Array.from({length:n/9},(_, i)=>',b'+(i+1000000)).join('')+'}'.repeat(50)"#,
    ),
    (
        "vars in switches",
        r#"'switch(1){case 1:let y;'.repeat(50)+'var a'+Array.from({length:n/9},(_, i)=>',b'+(i+1000000)).join('')+'}'.repeat(50)"#,
    ),
    (
        "vars in for heads",
        r#"'for(let y;0;){'.repeat(50)+'var a'+Array.from({length:n/9},(_, i)=>',b'+(i+1000000)).join('')+'}'.repeat(50)"#,
    ),
    (
        "names in functions",
        r#"'function f(){'.repeat(50)+'0'+Array.from({length:n/9},(_, i)=>',b'+(i+1000000)).join('')+'}'.repeat(50)"#,
    ),
    (
        "names in let blocks",
        r#"'{let y;'.repeat(50)+'0'+Array.from({length:n/9},(_, i)=>',b'+(i+1000000)).join('')+'}'.repeat(50)"#,
    ),
    (
        "captured names in let blocks",
        r#"'{let y;'.repeat(50)+'()=>{0'+Array.from({length:n/9},(_, i)=>',b'+(i+1000000)).join('')+'}'+'}'.repeat(50)"#,
    ),
    (
        "captured names in for heads",
        r#"'for(let y;0;){'.repeat(50)+'()=>{0'+Array.from({length:n/9},(_, i)=>',b'+(i+1000000)).join('')+'}'+'}'.repeat(50)"#,
    ),
    (
        "captured names in catch blocks",
        r#"'try{}catch([z]){'.repeat(50)+'()=>{0'+Array.from({length:n/9},(_, i)=>',b'+(i+1000000)).join('')+'}'+'}'.repeat(50)"#,
    ),
    (
        "names in classes",
        r#"'class A{static{'.repeat(50)+'0'+Array.from({length:n/9},(_, i)=>',b'+(i+1000000)).join('')+'}}'.repeat(50)"#,
    ),
    (
        "names in for-of heads",
        r#"'for(let y of (()=>{'.repeat(50)+'0'+Array.from({length:n/9},(_, i)=>',b'+(i+1000000)).join('')+'})()){}'.repeat(50)"#,
    ),
];

/// What the lists of the heap may have grown by since the run that is compared with. It is the same for a text of
/// any length.
const FIXED: u64 = 16 * 1024;

/// Every mix, accepted and refused at its last character: compiling a text allocates no more than is
/// counted for it. What building the text alone allocates beyond its count is left out: that is the
/// account of the heap, not of the compiler.
#[test]
fn the_memory_counted_for_a_text_covers_what_it_takes() {
    let n = 300_000;
    let mut bad = Vec::new();
    for (name, text) in MIXES {
        let (built, built_real) = run(&format!("var n = {n}, s = {text}; s.length"), u64::MAX, 1 << 32);
        let base = built_real.saturating_sub(built.mem_peak);
        for (how, end, want) in [("accepted", "", "ok"), ("refused", " + '}'", "SyntaxError")] {
            let src = format!("var n = {n}, s = {text}{end}; try {{ Function(s); 'ok' }} catch (e) {{ e.name }}");
            let (r, real) = run(&src, u64::MAX, 1 << 32);
            let counted = r.mem_peak;
            let ratio = real as f64 / counted as f64;
            println!("{name:24} {how:9} real {real:>10} counted {counted:>10} ratio {ratio:.2}");
            assert_eq!(value(&r), format!("{want:?}"), "{name}");
            if real > counted + base + FIXED {
                bad.push(format!(
                    "{name} ({how}): {real} bytes allocated, {counted} counted, {base} allowed"
                ));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Data texts, with what reads them: `s` is the text, about `n` characters.
const DATA: &[(&str, &str, &str)] = &[
    ("revived numbers", r#"'['+'1,'.repeat(n/2)+'1]'"#, "JSON.parse(s, f)"),
    ("revived arrays", r#"'['+'[],'.repeat(n/3)+'[]]'"#, "JSON.parse(s, f)"),
    (
        "revived small objects",
        r#"'['+'{"a":1},'.repeat(n/8)+'1]'"#,
        "JSON.parse(s, f)",
    ),
    (
        "revived repeated name",
        r#"'{'+'"a":1,'.repeat(n/6)+'"a":1}'"#,
        "JSON.parse(s, f)",
    ),
    (
        "revived names",
        r#"'{'+Array.from({length:n/12},(_, i)=>'"p'+(i+1000000)+'":1').join()+'}'"#,
        "JSON.parse(s, f)",
    ),
    ("raw JSON", r#"'"'+'x'.repeat(n)+'"'"#, "JSON.rawJSON(s)"),
    ("base64 in", r#"'AAAA'.repeat(n/4)"#, "Uint8Array.fromBase64(s)"),
    ("hex in", r#"'00'.repeat(n/2)"#, "Uint8Array.fromHex(s)"),
    ("base64 out", r#"new Uint8Array(n)"#, "s.toBase64()"),
    ("hex out", r#"new Uint8Array(n)"#, "s.toHex()"),
];

/// The same for the built-ins that read or write a text of data.
#[test]
fn the_memory_counted_for_data_covers_what_it_takes() {
    let n = 300_000;
    let mut bad = Vec::new();
    for (name, text, read) in DATA {
        // The reviver keeps everything and stops at once, so that the records are the peak.
        let pre = format!("var n = {n}, f = function () {{ throw 1; }}, s = {text}; ");
        // What the text, or the values without the reviver, take beyond their count is the heap's account.
        let plain = if read.contains("JSON.parse") {
            "JSON.parse(s)"
        } else {
            "s"
        };
        let (built, built_real) = run(&format!("{pre} {plain}; 1"), u64::MAX, 1 << 32);
        let base = built_real.saturating_sub(built.mem_peak);
        let (r, real) = run(
            &format!("{pre} try {{ {read}; }} catch (e) {{ if (e !== 1) throw e; }} 'ok'"),
            u64::MAX,
            1 << 32,
        );
        let counted = r.mem_peak;
        println!("{name:24} real {real:>10} counted {counted:>10} allowed {base}");
        assert_eq!(value(&r), "\"ok\"", "{name}");
        if real > counted + base + FIXED {
            bad.push(format!(
                "{name}: {real} bytes allocated, {counted} counted, {base} allowed"
            ));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Texts that `import()` holds or copies stay within the limit, whatever becomes of the import.
#[test]
fn an_import_call_holds_no_more_text_than_is_counted() {
    let memory = 32 << 20;
    let mut bad = Vec::new();
    for (name, source) in [
        (
            "one text in many attributes",
            "const s = '\\u4e00'.repeat(1e6), o = {}; for (let i = 0; i < 100; i++) o['k' + i] = s; import('x', { with: o }).catch(() => {}); 1",
        ),
        (
            "a specifier only the call has",
            "let d = 0; const go = () => { if (d++ < 100) import({ toString() { return ('\\u4e00' + d).repeat(1e6) } }, { get with() { go() } }).catch(() => {}) }; go(); 1",
        ),
        ("a specifier of many parts", "import('./' + '/'.repeat(1.7e6)).catch(() => {}); 1"),
    ] {
        let (r, real) = run(source, 1 << 32, memory);
        println!("{name:32} real {real:>10} counted {:>10} {:?}", r.mem_peak, r.outcome);
        if real > memory + memory / 4 {
            bad.push(format!("{name}: {real} bytes allocated, {} counted", r.mem_peak));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
