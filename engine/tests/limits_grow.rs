//! A memory limit that a program works under is large enough, and so is every higher one: before native code
//! refuses to flatten a rope, to copy a text or to make a large buffer, the garbage is out of the way. How much
//! of it waits depends on the limit, so without that a program would work at one limit and fail at a higher one.

mod stack;

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;
use stack::on_test_stack;

const JUNK: &str = "function junk(k) { let a = []; for (let i = 0; i < k; i++) a.push({ x: i }); return a.length } ";
/// A text of 600,000 units in 150 pieces, with garbage between them.
const ROPE: &str = "let s = ''; for (let i = 0; i < 150; i++) { junk(400); s += 'p'.repeat(4000) } ";

/// What is counted is the same in a debug build, which is slow: it tries some of the programs and limits, a release build all.
const DEBUG: bool = cfg!(debug_assertions);

/// Find the lowest limit (in steps of 3%) that `src` works under, and see that it works up to 1.6 times
/// that, in steps smaller than the gaps there were.
fn works_from_there_on(before: &str, programs: &[&str]) {
    let mut wrong = Vec::new();
    let step = if DEBUG { 5 } else { 1 };
    for src in programs.iter().step_by(if DEBUG { 3 } else { 1 }) {
        let whole = format!("{JUNK}{before}{src}");
        let works = |memory: u64| {
            let r = on_test_stack(|| Vm::run(&whole, Limits { fuel: 1 << 40, memory }));
            !matches!(r.outcome, Outcome::Trap(_))
        };
        let mut first = 400_000;
        while !works(first) {
            first += first * step as u64 / 33;
            assert!(first < 1 << 26, "{src}");
        }
        let bad: Vec<u64> = (1..36)
            .step_by(step)
            .map(|i| first + first * i / 60)
            .filter(|&m| !works(m))
            .collect();
        if !bad.is_empty() {
            wrong.push(format!("{src}: works at {first}, not at {bad:?}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn a_rope_is_made_flat_at_every_higher_limit() {
    works_from_there_on(
        ROPE,
        &[
            "s",
            "s[5]",
            "new Map([[s,1]]).size",
            "/zz/.test(s)",
            "s.charCodeAt(5)",
            "let n=0;for(const c of s)n++;n",
            r#"let t=s.slice(0,-1)+"p";s===t"#,
            r#"let t="p"+"p".repeat(700);s<t"#,
            "Symbol(s).description.length",
            "encodeURIComponent(s).length",
            "s.slice(1).length",
            "s.toUpperCase().length",
            "s.split('z').length",
            "Number(s)",
            "let o={};o[s]=1;Object.keys(o)[0].length",
            "s in {}",
            "JSON.stringify(s).length",
            "JSON.stringify([1],null,s).length",
            "Object.values(s.slice(0,9000)+'q').length",
            "Object.entries(s.slice(0,4000)+'q').length",
            "Object.keys(Object.getOwnPropertyDescriptors(s.slice(0,2000)+'q')).length",
            "try{JSON.parse(s)}catch(e){1}",
        ],
    );
}

#[test]
fn a_rope_is_copied_at_every_higher_limit() {
    works_from_there_on(
        ROPE,
        &[
            "RegExp.escape(s).length",
            "s.match(/p{50}/g).length",
            "s.indexOf('q')",
            "[s,s].join('').length",
            "throw s",
            "throw new Error(s)",
            "Function('/*'+s+'*/return 1')()",
            "eval('/*'+s+'*/1')",
            "(0,eval)('/*'+s+'*/1')",
            r#"let q="'"+s.slice(0,20000)+"'",n=0;for(let k=0;k<5;k++){junk(4000);n+=eval(q).length+(0,eval)(q).length}n"#,
            "parseFloat(s)",
            "new Date(s).getTime()",
            "try{BigInt(s)}catch(e){1}",
            "let o={[s](){}};Object.values(o)[0].name.length",
            "let o={[s](){}};Object.values(o)[0].bind().name.length",
            "s.normalize('NFD').length",
            "'x'.padStart(1200000,s).length",
            r#"JSON.rawJSON('"'+s+'"').rawJSON.length"#,
            "escape(s).length",
            "let q=new Proxy({},{get(t,k){return k.length}});q[s]",
        ],
    );
}

#[test]
fn a_text_from_scripted_pieces_fits_at_every_higher_limit() {
    works_from_there_on("", &[
        r#"let a=[];for(let i=0;i<200;i++)a.push({toString(){junk(500);return "p".repeat(2000)}});let o={};o[a.join("-")]=1;Object.keys(o)[0].length"#,
        r#"let a=[];for(let i=0;i<30;i++)a.push({toString(){junk(500);return "p"+i+"/*"+"p".repeat(4000)+"*/"}});a.push("1");Function(...a).length"#,
        r#"function*g(){for(let i=0;i<400;i++){junk(1000);yield "p".repeat(500)}}g().join("--").length"#,
        "let o=[];for(let i=0;i<300;i++)o.push({toJSON(){junk(500);return 'p'.repeat(2000)}});JSON.stringify(o).length",
        "let o=[];for(let i=0;i<300;i++)o.push({get a(){junk(500);return 'p'.repeat(2000)}});o",
    ]);
}

#[test]
fn a_large_result_fits_at_every_higher_limit() {
    works_from_there_on("", &[
        "let n=0;for(let i=0;i<30;i++){junk(1500);n+=new Uint8Array(600000).length}n",
        "let n=0;for(let i=0;i<30;i++){junk(1500);n+=new ArrayBuffer(600000).byteLength}n",
        "let u=new Uint8Array(200000),n=0;for(let i=0;i<30;i++){junk(1500);n+=u.toHex().length}n",
        "let u=new Uint8Array(300000),n=0;for(let i=0;i<30;i++){junk(1500);n+=u.toBase64().length}n",
        "let u='ab'.repeat(300000),n=0;for(let i=0;i<30;i++){junk(1500);n+=Uint8Array.fromHex(u).length}n",
        "let u=new Uint8Array(20000),n=0;for(let i=0;i<30;i++){junk(1500);n+=u.toSorted((a,b)=>0).length}n",
        "let n=0;for(let j=0;j<20;j++){let d={};for(let i=0;i<300;i++)d['k'+i]={get value(){return {a:i}},configurable:true,enumerable:true};junk(2000);n+=Object.keys(Object.defineProperties({},d)).length}n",
        "let o={};for(let i=0;i<5000;i++)o['k'+i]=i;let n=0;for(let j=0;j<20;j++){junk(3000);n+=Object.keys(o).length}n",
        "let o=[];for(let i=0;i<60000;i++)o.push(i);let n=0;for(let j=0;j<10;j++){junk(3000);n+=JSON.stringify(o).length}n",
        "let n=0;for(let i=0;i<20;i++){junk(1500);n+=new RegExp('(?:a|b)'.repeat(3000)+i).source.length}n",
        "let a=[];for(let i=0;i<20000;i++)a.push(i%7);let n=0;for(let i=0;i<10;i++){junk(1500);n+=a.toSorted((x,y)=>x-y).length}n",
    ]);
}

#[test]
fn a_copy_of_an_array_fits_at_every_higher_limit() {
    works_from_there_on(
        "const A=new Array(9000).fill(1);let r=0;const f=function(){return arguments.length},g=(...a)=>a.length;\
         const each=(h)=>{for(let i=0;i<30;i++){junk(300);r+=h()}return r};",
        &[
            "each(()=>A.toReversed().length)",
            "each(()=>A.with(3,4).length)",
            "each(()=>A.toSpliced(3,1,4,5).length)",
            "each(()=>A.slice(1).length)",
            "each(()=>A.concat(A).length)",
            "each(()=>[A,A].flat().length)",
            "each(()=>f.apply(null,A))",
            "each(()=>Reflect.apply(g,null,A))",
            "each(()=>new Array(4000).length)",
            "each(()=>[1,2].concat().unshift(...A))",
            "each(()=>A.toSpliced(0,2,...A).length)",
            "each(()=>{const q=A.slice(0,4000);q.splice(0,0,...A);return q.length})",
            "each(()=>{const q=A.slice(0,4000);q.unshift(...A);return q.length})",
            "each(()=>Array.from({length:9000}).length)",
            "each(()=>A.map(Number).length+A.filter(Boolean).length)",
            "each(()=>Array.of(...A).length)",
            "each(()=>[].push(...A))",
            "each(()=>[].concat(...A).length)",
            "each(()=>new Array(9000).fill(2).length)",
            "each(()=>A.slice(0,4000).map(String).length)",
            "const B=A.slice(0,63);each(()=>{let z=0;for(let j=0;j<63;j++)z+=f.apply(null,B);return z})",
            "each(()=>{const [,...r]=A;return r.length})",
            "each(()=>A.toSorted((a,b)=>b-a).length)",
            "each(()=>A.slice(0,3000).sort().length)",
            "each(()=>A.slice(0,3000).join().length)",
            "const T=new Uint8Array(9000);each(()=>[].slice.call(T).length)",
            "const M=new Map(A.slice(0,4000).entries());each(()=>[...M].length+Array.from(M).length)",
            "let s='q'.repeat(3000);each(()=>[...s].length+Array.from(s).length)",
            "let s='1'.repeat(3000);each(()=>Uint8Array.from(s).length)",
        ],
    );
}

#[test]
fn the_names_of_a_for_in_fit_at_every_higher_limit() {
    works_from_there_on(
        "const o={};for(let i=0;i<40;i++)o['n'.repeat(3000)+i]=i;",
        &[
            "let n=0;for(let i=0;i<20;i++){junk(300);for(const k in o)n+=k.length}n",
            "const a=new Array(3000).fill(0);let n=0;for(let i=0;i<20;i++)for(const k in a)n+=k.length;n",
        ],
    );
}

#[test]
fn the_matches_of_a_regexp_fit_at_every_higher_limit() {
    works_from_there_on(
        "const s='ab-'.repeat(2500);let n=0;",
        &[
            "for(let i=0;i<20;i++)n+=s.match(/b/g).length;n",
            "for(let i=0;i<20;i++)n+=s.split(/b/).length;n",
            "for(let i=0;i<20;i++)n+=[...s.matchAll(/b/g)].length;n",
            "for(let i=0;i<20;i++)n+=s.replace(/b/g,String).length;n",
            "let r=new RegExp('a'+'()'.repeat(20000));for(let i=0;i<20;i++){junk(3000);n+=r.exec(s).length}n",
            "let r=new RegExp('^a'+'(?:c?d){0,9}'.repeat(20000));for(let i=0;i<20;i++){junk(3000);n+=r.test(s)}n",
        ],
    );
}

#[test]
fn the_handlers_of_open_try_blocks_fit_at_every_higher_limit() {
    works_from_there_on(
        "const f=Function('f','n','if(n>0){'+'try{'.repeat(200)+'return f(f,n-1)'+'}finally{}'.repeat(200)+'}');",
        &["for(let i=0;i<5;i++){junk(9000);f(f,300)}1"],
    );
}

/// What a generator saved goes back on the stacks when it is resumed: its handlers, and its variables.
#[test]
fn a_generator_goes_on_at_every_higher_limit() {
    works_from_there_on(
        "const deep=Function('f','n','k','if(n>0){'+'try{'.repeat(400)+'return f(f,n-1,k)'+'}finally{}'.repeat(400)+'}else return k()'), \
         wide=(f,n,k,...a)=>n>0?f(f,n-1,k,...a):k(), many=new Array(400).fill(0), \
         g=Function('return function*(){'+'try{'.repeat(400)+'yield 1;yield 2'+'}finally{}'.repeat(400)+'}')()(), \
         h=Function('return function*(){let '+many.map((_,i)=>'v'+i+'='+i).join()+';yield 1;yield v399}')()(); g.next(); h.next(); ",
        &[
            "deep(deep,10,()=>{junk(20000);return g.next().value})",
            "deep(deep,20,()=>{junk(20000);for(const v of g)return v})",
            "wide(wide,40,()=>{junk(20000);return h.next().value},...many)",
        ],
    );
}

/// The other way: what a generator or an async function saves when it is made and when it stops. Its frame is
/// large, and the limits where garbage would be in the way are few, so they are looked for closely.
#[test]
fn a_generator_stops_at_every_higher_limit() {
    let mut wrong = Vec::new();
    let (step, every) = if DEBUG { (25_000, 3) } else { (4000, 1) };
    for (head, does, run) in [
        ("function*", "yield i", "for (const x of make());"),
        ("function*", "yield* [i]", "for (const x of make());"),
        ("async function", "await i", "make();"),
        (
            "async function*",
            "yield i",
            "(async () => { for await (const x of make()); })();",
        ),
    ]
    .into_iter()
    .step_by(every)
    {
        let src = format!(
            "{JUNK} let vars = 'let ' + new Array(15000).fill(0).map((_, i) => 'v' + i).join() + ';';
            const make = Function('junk', 'return {head}(){{' + vars + 'for (let i = 0; i < 60; i++) {{ junk(100 + i * 17); {does} }} }}')(junk);
            vars = 0; const keep = new ArrayBuffer(12e6); {run} 1"
        );
        let works = |memory: &u64| {
            let r = on_test_stack(|| {
                Vm::run(
                    &src,
                    Limits {
                        fuel: 1 << 40,
                        memory: *memory,
                    },
                )
            });
            matches!(r.outcome, Outcome::Ok { .. })
        };
        let first = (13_000_000..16_000_000).step_by(step).find(works).unwrap();
        let bad: Vec<u64> = (first..first + 400_000)
            .step_by(step)
            .filter(|memory| !works(memory))
            .collect();
        if !bad.is_empty() {
            wrong.push(format!("{head} with {does}: not at {bad:?}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// With a heap that leaves little room, calls that need little or nothing do not each collect all of it.
#[test]
fn small_calls_near_the_limit_do_not_collect_every_time() {
    let mut wrong = Vec::new();
    let kept = if DEBUG { 4000 } else { 20_000 };
    let spares: &[u64] = if DEBUG {
        &[20_000]
    } else {
        &[14_000, 20_000, 28_000, 80_000]
    };
    for call in [
        "new Array(5000)",
        "a.fill(1)",
        "a.slice()",
        "a.concat(a)",
        "a.splice(0, 1, 1)",
        "[...a]",
        "Object.values(o)",
        "f(...a)",
        "c.concat(1)",
        "c.filter(Boolean)",
        "('a' + r).slice(1)",
    ] {
        let src = format!(
            "const k = []; for (let i = 0; i < {kept}; i++) k.push({{ i }}); const a = [1, 2, 3], c = new Array(130).fill(0), o = {{ a, b: 1 }}, f = (...r) => r;
            let r = 0; for (let i = 0; i < 3000; i++) r += {call}.length; r"
        );
        let run = |memory| on_test_stack(|| Vm::run(&src, Limits { fuel: 1 << 40, memory }));
        // The lowest limit that works, to 500 bytes.
        let (mut low, mut memory) = (100_000, 16 << 20);
        while memory - low > 500 {
            let middle = (low + memory) / 2;
            if matches!(run(middle).outcome, Outcome::Trap(_)) {
                low = middle;
            } else {
                memory = middle;
            }
        }
        for &spare in spares {
            // What `c` is copied to takes 2 KB: it has to fit several times.
            if call.starts_with("c.") && spare < 20_000 {
                continue;
            }
            let n = run(memory + spare).collections;
            if n > 1500 {
                wrong.push(format!("{call}: {n} collections with {spare} bytes to spare"));
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn json_is_read_at_every_higher_limit() {
    works_from_there_on(
        "let text = JSON.stringify('q'.repeat(200000)), many = {}; for (let i = 0; i < 1500; i++) many['k' + i] = 'v' + i; \
         many = JSON.stringify(many); junk(6000); ",
        &[
            "JSON.parse(text).length",
            "Object.keys(JSON.parse(many)).length",
            "Object.keys(JSON.parse(many, (k, v) => v)).length",
            "let n = 0; for (let k = 0; k < 5; k++) { junk(500); n += Object.keys(JSON.parse(many, (k, v) => v)).length } n",
            "Object.keys(JSON.rawJSON(text)).length",
        ],
    );
}

/// A call that makes the stack of values grow takes much at once.
#[test]
fn the_stack_grows_at_every_higher_limit() {
    works_from_there_on(
        "function drop(k) { for (let i = 0; i < k; i++) ({ x: i }); }
         function f(n, a, b, c, d) { let e = n, g = a, h = b, i = c, j = d, k = 1, l = 2, m = 3, o = 4, p = 5, q = 6, r = 7, s = 8, t = 9, u = 10; \
             return n > 0 ? f(n - 1, a, b, c, d) + 1 : 0; } \
         const keep = new ArrayBuffer(4e6);",
        &[
            "drop(12000);f(900)",
            "drop(14000);f(900)",
            "drop(17000);f(900)",
            "const g=f.bind(0,900,...new Array(20000).fill(0));drop(12000);g()",
        ],
    );
}

/// What is asked for is not always taken: garbage in its place must not hide what is needed next.
#[test]
fn a_large_scope_fits_after_room_that_was_not_taken() {
    works_from_there_on(
        "const V = Array.from({ length: 2000 }, (_, i) => 'v' + i), F = Function('let ' + V.join() + ';return () => [' + V.join() + ']');
         const L = Function('let n = 0; for (let ' + V.map((v) => v + ' = 0').join() + '; v0 < 3; v0++) n += (() => [' + V.join() + '])().length; return n');
         const t = '1'.repeat(100000), keep = new ArrayBuffer(4e6);",
        &[
            "let s = 0; for (let i = 0; i < 30; i++) { s += parseFloat(t) > 0 ? 1 : 0; for (let j = 0; j < i % 25; j++) s += F() ? 1 : 0 } s",
            "let s = 0; for (let i = 0; i < 9; i++) { s += Number(t) > 0 ? 1 : 0; for (let j = 0; j < i % 5; j++) s += L() } s",
        ],
    );
}

/// A frame that nearly fills the room is saved again and again. That does not collect all of the heap each time.
#[test]
fn a_large_generator_near_the_limit_does_not_collect_at_every_yield() {
    let (kept, yields) = if DEBUG { (4000, 200) } else { (20_000, 1500) };
    let src = format!(
        "const g = Function('return function*(){{ let ' + new Array(600).fill(0).map((_, i) => 'v' + i).join() + '; for (let i = 0; i < {yields}; i++) yield i }}')();
        const k = []; for (let i = 0; i < {kept}; i++) k.push({{ i }}); let s = 0; for (const x of g()) s += x; s"
    );
    let run = |memory| on_test_stack(|| Vm::run(&src, Limits { fuel: 1 << 40, memory }));
    let (mut low, mut memory) = (100_000, 16 << 20);
    while memory - low > 100 {
        let middle = (low + memory) / 2;
        match run(middle).outcome {
            Outcome::Ok { .. } => memory = middle,
            _ => low = middle,
        }
    }
    let counts: Vec<u32> = [2000, 4000, 8000, 16_000, 24_000]
        .into_iter()
        .map(|spare| run(memory + spare).collections)
        .collect();
    let most = [3, 5, 9, 15, 20].map(|n| 15 + yields / n);
    assert!(
        counts.iter().zip(&most).all(|(n, most)| n <= most),
        "{counts:?}, and not {most:?}"
    );
}

/// The result of an operator on large BigInts fits however much garbage waits: the lowest limit that works does not
/// depend on that.
#[test]
fn a_large_bigint_needs_the_same_limit_beside_garbage() {
    let results = [
        "b * 3n",
        "b + 1n",
        "b - 1n",
        "b / 3n",
        "d % (b - 1n)",
        "(b >> 120000n) ** 2n",
        "b << 9n",
        "b >> 9n",
        "b | 1n",
        "b ^ 1n",
        "d & b",
        "-d",
        "~d",
        "(() => { let c = b; c++; return c })()",
        "(() => { let c = b; return --c })()",
        "BigInt.asIntN(300000, b)",
        "BigInt.asUintN(300000, d)",
    ];
    for result in results {
        let lowest = |turns: u32, garbage: u32| {
            let src = format!(
                "const b = 1n << 240000n, d = -b; let n = 0;
                 for (let i = 0; i < {turns}; i++) {{ for (let j = 0; j < {garbage}; j++) n += [j].length; n += ({result}) > 0n ? 1 : 0 }} n"
            );
            let works = |memory| {
                let run = on_test_stack(|| Vm::run(&src, Limits { fuel: 1 << 40, memory }));
                matches!(run.outcome, Outcome::Ok { .. })
            };
            let (mut low, mut high) = (100_000, 4 << 20);
            assert!(works(high), "{result}");
            while high - low > 200 {
                let middle = (low + high) / 2;
                match works(middle) {
                    true => high = middle,
                    false => low = middle,
                }
            }
            high
        };
        let (none, much) = (lowest(1, 0), lowest(6, 400));
        assert!(much < none + 1000, "{result}: {none} without garbage, {much} beside it");
    }
}

/// Garbage does not take the place of a frame that is given back while the generator runs.
#[test]
fn a_large_value_fits_beside_a_running_generator() {
    let turn = "for (let i = 0; i < 6; i++) { for (let j = 0; j < [640, 169, 593, 454, 595, 151][i]; j++) s += [j].length; s += b * 3n > 0n ? 1 : 0;";
    let start = "let V = 'let ' + Array.from({ length: 4000 }, (_, i) => 'v' + i).join() + ';', s = 0; const b = 1n << 230400n;";
    for (made, run) in [
        (
            format!("function* f() {{' + V + '{turn} yield 0 }} }}"),
            "new Set(f()).size",
        ),
        (format!("async function f() {{' + V + '{turn} await 0 }} }}"), "f(); 1"),
    ] {
        let src = format!("{start} const f = (0, eval)('({made})'); V = 0; const keep = new ArrayBuffer(4e6); {run}");
        let works = |memory| {
            let run = on_test_stack(|| Vm::run(&src, Limits { fuel: 1 << 40, memory }));
            matches!(run.outcome, Outcome::Ok { .. })
        };
        let (mut low, mut high) = (4 << 20, 8 << 20);
        assert!(works(high), "{run}");
        while high - low > 100 {
            let middle = (low + high) / 2;
            match works(middle) {
                true => high = middle,
                false => low = middle,
            }
        }
        let step = if DEBUG { 2000 } else { 500 };
        let wrong: Vec<u64> = (1..64_000 / step)
            .map(|i| high + i * step)
            .filter(|&m| !works(m))
            .collect();
        assert!(wrong.is_empty(), "{run}: works at {high}, not at {wrong:?}");
    }
}

/// Dropped values leave free places in the heap, how many depends on the limit, and they take no room from what
/// comes next.
#[test]
fn places_that_garbage_left_do_not_take_the_room() {
    works_from_there_on(
        "",
        &[
            "let k=[];for(let i=0;i<20000;i++){k.push({i});for(let j=0;j<3;j++)({j})}new Uint8Array(2e6).length",
            "let k=[];for(let i=0;i<40000;i++){let s='a'+i+'bcdefghijkl';if(i%50==0)k.push(s)}new Uint8Array(2e6).length",
            "let k=[];for(let i=0;i<150;i++){junk(400);k.push({i})}'p'.padStart(1500000,'q').length",
            "let q=[];for(let i=0;i<20000;i++)q.push({i});let s=0;for(const x of q)s+=x.i;q=null;let l={s};('p'.repeat(6e5)+l.s).length",
            "let k=[],q=[];for(let i=0;i<14000;i++)q.push({i});k.push(q[0]);q=[];for(let i=0;i<5000;i++)q.push('s'+i);k.push(q.at(-1));q=0;'p'.repeat(5e5).length",
        ],
    );
}

/// What is charged in one go does not depend on the garbage: the names that are dropped but not yet swept when code is
/// loaded, the reactions of a promise that is settled, the properties that `freeze` makes of elements. Jobs that run
/// no script collect as well.
#[test]
fn single_charges_leave_no_gap_above_a_limit_that_works() {
    // With a limit each that is enough, and was not when the garbage counted.
    let programs = [
        ("let o = {}; for (let i = 0; i < 9000; i++) o['k' + i] = i; o = null; junk(1550); new Function('return 1')(); let a = []; for (let i = 0; i < 8500; i++) a.push([i]); a.length", 2_300_000),
        ("let o = {}; for (let i = 0; i < 9000; i++) o['k' + i] = i; o = null; junk(1550); (0, eval)('var newname = 1; newname'); let a = []; for (let i = 0; i < 8500; i++) a.push([i]); a.length", 2_300_000),
        ("let r, n = 0, s, g = () => { n++ }, p = new Promise(f => r = f); for (let i = 0; i < 4000; i++) p.then(g); for (let i = 0; i < 3000; i++) s = [i]; r(1)", 2_380_000),
        ("let a = []; for (let i = 0; i < 3000; i++) a.push(i); junk(4000); Object.freeze(a).length", 1_500_000),
        ("let a = []; for (let i = 0; i < 3000; i++) a.push(i); junk(4000); Object.seal(a).length", 1_500_000),
        ("let s = 'x'.repeat(4000); junk(4000); Object.freeze(Object(s)).length", 1_500_000),
        ("let a = [], n = 0; for (let i = 0; i < 3000; i++) a.push(i); for (let i = 0; i < 24; i++) { junk(150 + i * 37); n += a.values().drop(5).take(2000).toArray().length } n", 1_900_000),
        ("let a = new Array(20000).fill(0); junk(4000); a.values().toArray().length", 3_000_000),
        ("let a = []; for (let i = 0; i < 3000; i++) a.push(i); junk(4000); Object.freeze(new Proxy(a, {})).length", 1_600_000),
        ("let a = []; for (let i = 0; i < 3000; i++) a.push(i); junk(4000); Object.defineProperties(a, { 0: { writable: false } }).length", 1_500_000),
        ("let a = []; for (let i = 0; i < 3000; i++) a.push(i); junk(4000); Object.defineProperty(a, 0, { writable: false }).length", 1_500_000),
        ("let r, p = new Promise(f => r = f); for (let i = 0; i < 2500; i++) p.finally(() => 0); r(1)", 4_900_000),
    ];
    works_from_there_on("", &programs.map(|(src, _)| src));
    for (src, memory) in programs {
        let r = on_test_stack(|| Vm::run(&format!("{JUNK}{src}"), Limits { fuel: 1 << 40, memory }));
        assert!(!matches!(r.outcome, Outcome::Trap(_)), "{src}: not at {memory}");
    }
}

/// Code with a text of its own that is long: the text is copied each time it is evaluated.
#[test]
fn long_texts_in_code_work_at_every_higher_limit() {
    let live = "var k = []; for (let i = 0; i < 6000; i++) k.push([i]); var s; ";
    let x = "x".repeat(40_000);
    let texts = [
        format!("s = '{x}'"),
        format!("s = function {x}() {{}}"),
        format!("s = class {x} {{}}"),
        format!("s = /{}/", &x[..4000]),
        "s = new Function('g', 'return g`' + 'x'.repeat(20000) + '`')(s => s.raw[0].length)".to_string(),
        "new Function('/*' + 'x'.repeat(20000) + '*/ return z' + q)".to_string(),
        "(0, eval)('var o = {' + 'x'.repeat(20000) + q + ': 1}')".to_string(),
    ];
    let programs: Vec<String> = texts
        .iter()
        .map(|t| format!("for (let q = 0; q < 40; q++) {{ junk(100 + q * 13); {t} }} 0"))
        .collect();
    works_from_there_on(live, &programs.iter().map(String::as_str).collect::<Vec<_>>());
}
