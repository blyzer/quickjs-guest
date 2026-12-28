//! Going on with a machine after a stop: `Vm::recover`. `examples/stopfuzz.rs` does this at random and for the corpus.
use fabric_engine::budget::{Budget, Gate, Question, Room, RoomFor, Trap};
use fabric_engine::lang::Outcome;
use fabric_engine::vm::steps::Program;
use fabric_engine::vm::Vm;
use std::cell::Cell;

const MEMORY: u64 = 64 << 20;
const FUEL: u64 = 100_000_000;

fn machine() -> Vm {
    let mut vm = Vm::new(Budget::new(u64::MAX, MEMORY)).expect("a realm");
    vm.keep_going();
    vm
}

fn text(o: &Outcome) -> String {
    match o {
        Outcome::Ok { value } => value.clone(),
        o => format!("{o:?}"),
    }
}

fn run(vm: &mut Vm, src: &str) -> String {
    vm.heap.budget.begin(FUEL, u64::MAX);
    text(&vm.run_source(src))
}

/// Run `src` with `fuel` and recover. Whether it was stopped.
fn stop(vm: &mut Vm, src: &str, fuel: u64) -> bool {
    vm.heap.budget.begin(fuel, u64::MAX);
    let o = vm.run_source(src);
    let stopped = matches!(o, Outcome::Trap(_) | Outcome::Unsupported { .. });
    if stopped {
        vm.recover();
        if matches!(o, Outcome::Trap(Trap::OutOfFuel)) {
            assert_eq!(
                vm.heap.budget.charge(1),
                Err(Trap::OutOfFuel),
                "until the next one begins"
            );
        }
    }
    vm.check_at_rest()
        .unwrap_or_else(|e| panic!("{src} with {fuel}: {o:?}: {e}"));
    stopped
}

/// A machine for the run with `fuel`: a new one takes long to make, so each does for some runs.
fn some_machine(vm: &mut Option<Vm>, fuel: u64) -> &mut Vm {
    if fuel.is_multiple_of(50) {
        *vm = None;
    }
    vm.get_or_insert_with(machine)
}

/// Every fuel, or some for a program that compiles much before it runs.
fn fuels(src: &str) -> impl Iterator<Item = u64> {
    (0..).step_by(if src.contains("fromAsync") { 23 } else { 1 })
}

/// Stop `src` after `setup` with every fuel until it ends by itself, and look at what `after` says each time.
fn everywhere(setup: &str, src: &str, after: &str, expect: impl Fn(&str) -> bool) {
    let (mut stops, mut kept) = (0, None);
    for fuel in fuels(src) {
        let vm = some_machine(&mut kept, fuel);
        run(vm, setup);
        let stopped = stop(vm, src, fuel);
        run(vm, "0");
        let got = run(vm, after);
        assert!(expect(&got), "{src} with {fuel}: {got}");
        vm.recover();
        vm.check_at_rest().expect("at rest");
        if !stopped {
            break;
        }
        stops += 1;
    }
    assert!(stops > 20, "{stops}");
}

#[test]
fn globals_stay_and_jobs_go() {
    let mut vm = machine();
    let src = "var a = 1; Promise.resolve().then(() => { a = 2 }); for (;;) a = 1";
    assert!(stop(&mut vm, src, 10_000));
    assert_eq!(run(&mut vm, "a"), "1");
    assert_eq!(run(&mut vm, "a"), "1");
    // Without a stop they run.
    assert!(run(&mut vm, "Promise.resolve().then(() => { a = 3 }); null.x").contains("TypeError"));
    assert_eq!(run(&mut vm, "a"), "3");
}

#[test]
fn a_loop_of_jobs_is_cut() {
    let mut vm = machine();
    let src = "var n = 0, done = 0; (function f() { n++; Promise.resolve().then(f) })(); Promise.resolve().then(() => done++)";
    assert!(stop(&mut vm, src, 50_000));
    assert_eq!(run(&mut vm, "n > 100 && done === 1"), "true");
    assert_eq!(run(&mut vm, "var m = n; 0"), "0");
    assert_eq!(run(&mut vm, "m === n"), "true");
}

#[test]
fn a_generator_that_was_cut_off_is_done() {
    let setup = "function* g() { for (let i = 0; i < 9; i++) yield i; return 'r' } var it = g(); it.next(); 0";
    let after = "var r = it.next(), s = it.next(); [r.value, r.done, s.value, s.done].join()";
    everywhere(setup, "for (const x of it); 0", after, |got| {
        let done = got == "\",true,,true\"" || got == "\"r,true,,true\"";
        // One that rests at a yield goes on there.
        done || got.ends_with(",false\"") || got.ends_with(",r,true\"") || got == "\"8,false,r,true\""
    });
    // Its frame is large enough to cost something when it is put back.
    let names: Vec<String> = (0..70).map(|i| format!("v{i} = {i}")).collect();
    let setup = format!(
        "function* g() {{ let {}; for (;;) yield () => v0 }} var it = g(); it.next(); 0",
        names.join(", ")
    );
    everywhere(
        &setup,
        "it.next(); it.next(); 0",
        "it.next(); it.next().done + ''",
        |got| got == "\"true\"" || got == "\"false\"",
    );
    let setup = "function* g() { for (;;) yield* [1, 2] } var it = g(); it.next(); 0";
    everywhere(
        setup,
        "it.next(); it.next(); it.return(5); 0",
        "it.next(); it.next().done + ''",
        |got| got == "\"true\"" || got == "\"false\"",
    );
}

/// What waits for a program that was stopped is told, whenever that was, and exactly once.
#[test]
fn promises_of_a_stopped_program_are_rejected() {
    let setup = "var log = [], p = 0; function told(x) { x.then(v => log.push('ok'), e => log.push(e.name)) } 0";
    let one = |got: &str| got == "\"ok\"" || got == "\"RangeError\"" || got == "\"none\"";
    for src in [
        "p = (async () => { for (let i = 0; i < 3; i++) await i })(); 0",
        "p = (async () => { await (async () => { await 1; await 2 })() })(); 0",
        "p = Promise.resolve(1).then(x => x + 1).then(x => x + 1).finally(() => 0); 0",
        "p = Promise.all([1, Promise.resolve(2), (async () => { await 3 })()]); 0",
        "p = Promise.allSettled([1, Promise.reject(2), (async () => { await 3 })()]); 0",
        "p = Promise.any([Promise.reject(1), (async () => { await 3 })()]); 0",
        "p = Promise.race([(async () => { await 3 })()]); 0",
        "p = Promise.resolve({ then(f) { f(1) } }); 0",
        "p = new Promise(f => f({ then(f) { f(1) } })); 0",
        "p = (async () => { for await (const x of (async function* () { yield 1; await 2; yield 3 })()); })(); 0",
        "p = Array.fromAsync([1, Promise.resolve(2)]); 0",
        "p = (async () => { await using x = { async [Symbol.asyncDispose]() { await 1 } }; await 2 })(); 0",
        "p = (async function* () { yield 1 })().next(); 0",
    ] {
        let after = "log.length === 1 ? log[0] : 'not once: ' + log";
        let mut kept = None;
        for fuel in fuels(src) {
            let vm = some_machine(&mut kept, fuel);
            run(vm, setup);
            let stopped = stop(vm, src, fuel);
            // Told by a program that comes later.
            run(vm, "p ? told(p) : log.push('none'); 0");
            let got = run(vm, after);
            assert!(one(&got), "{src} with {fuel}: {got}");
            if !stopped {
                assert_eq!(got, "\"ok\"", "{src}");
                break;
            }
        }
    }
}

#[test]
fn an_async_generator_that_was_cut_off_answers() {
    let setup = "var log = []; async function* g() { yield 1; await 2; yield 3 } var it = g(); 0";
    let after = "log.length = 0; it.next().then(r => log.push(r.done), e => log.push(e.name)); 0";
    let mut kept = None;
    for fuel in 0.. {
        let vm = some_machine(&mut kept, fuel);
        run(vm, setup);
        let stopped = stop(vm, "it.next(); it.next(); it.next(); it.return(1); it.next(); 0", fuel);
        run(vm, after);
        let got = run(vm, "log.join()");
        assert!(["\"true\"", "\"false\""].contains(&got.as_str()), "{fuel}: {got}");
        if !stopped {
            break;
        }
    }
}

#[test]
fn things_that_were_busy_are_free() {
    // An iterator helper.
    let mut vm = machine();
    run(
        &mut vm,
        "var cut = true; var it = [1, 2, 3].values().map(x => { while (cut); return x }); 0",
    );
    assert!(stop(&mut vm, "it.next()", 5000));
    assert!(!run(&mut vm, "cut = false; JSON.stringify(it.next())").contains("TypeError"));
    // A proxy, a sort, a replacement, a revived text: each calls a script that does not end.
    for src in [
        "new Proxy({}, { get() { for (;;); } }).x",
        "a.sort(() => { for (;;); })",
        "t.sort(() => { for (;;); })",
        "'abc'.replace(re, () => { for (;;); })",
        "JSON.parse('[1,2]', () => { for (;;); })",
        "JSON.stringify({ toJSON() { for (;;); } })",
        "m.forEach(() => { for (;;); })",
        "new class extends Array { constructor() { for (;;); } }",
        "Reflect.construct(function () { for (;;); }, [], Map)",
        "[...{ [Symbol.iterator]() { for (;;); } }]",
        "eval('for (;;);')",
        "`${{ toString() { for (;;); } }}`",
        "st.dispose()",
    ] {
        let mut vm = machine();
        let setup = "var a = [3, 1, 2], t = new Uint8Array([3, 1, 2]), m = new Map([[1, 2]]), re = /b/g;
            var st = new DisposableStack; st.defer(() => { for (;;); }); 0";
        assert_eq!(run(&mut vm, setup), "0");
        assert!(stop(&mut vm, src, 20_000), "{src}");
        let after = "a.join() + t.join() + m.size + 'abc'.replace(re, 'x') + st.disposed";
        assert_eq!(
            run(&mut vm, after),
            "\"3,1,23,1,21axctrue\"".replace("true", if src == "st.dispose()" { "true" } else { "false" }),
            "{src}"
        );
    }
}

#[test]
fn memory_comes_back() {
    let mut vm = machine();
    for _ in 0..3 {
        vm.heap.budget.begin(FUEL, u64::MAX);
        let o = vm.run_source("(() => { let a = []; for (;;) a.push('x'.repeat(100000) + a.length) })()");
        assert!(matches!(o, Outcome::Trap(Trap::OutOfMemory)), "{o:?}");
        vm.recover();
        vm.check_at_rest().unwrap();
        assert!(vm.heap.budget.total_used() < 2 << 20, "{}", vm.heap.budget.total_used());
    }
    // What a global holds stays. It can leave no room for any other program, until the host gives some.
    vm.heap.budget.begin(FUEL, u64::MAX);
    let o = vm.run_source("var a = []; for (;;) a.push('x'.repeat(100) + a.length)");
    assert!(matches!(o, Outcome::Trap(Trap::OutOfMemory)), "{o:?}");
    vm.recover();
    vm.check_at_rest().unwrap();
    assert_eq!(run(&mut vm, "a = 0"), "Trap(OutOfMemory)");
    vm.recover();
    vm.start_program(MEMORY + (1 << 20), 0, false);
    assert_eq!(run(&mut vm, "a = 0"), "0");
    vm.recover();
    vm.start_program(MEMORY, 0, false);
    assert_eq!(run(&mut vm, "'x'.repeat(1000000).length"), "1000000");
}

#[test]
fn many_stops_leave_nothing() {
    let mut vm = machine();
    let src = "(async () => { for await (const x of (async function* () { for (;;) yield [Symbol.for('s'), new Map([[{}, 1]])] })()); })();
        Array.fromAsync([1]); import('./none.js'); new WeakRef({}); [3, 2, 1].map(x => { return `${x}` + 1n + /a/.exec('a') })";
    let mut seen = None;
    for i in 0..1000_u64 {
        stop(&mut vm, src, i * 7919 % 30_000);
        if i == 500 {
            vm.recover();
            seen = Some((vm.heap.budget.total_used(), vm.uncounted_storage()));
        }
    }
    vm.recover();
    assert_eq!(seen, Some((vm.heap.budget.total_used(), vm.uncounted_storage())));
}

/// A program that does not compile has run nothing: it takes nothing from others.
#[test]
fn a_text_that_is_not_compiled_stops_nothing() {
    let mut vm = machine();
    run(
        &mut vm,
        "var f, log = []; var p = new Promise(r => { f = r }); p.then(() => log.push(1)); 0",
    );
    vm.heap.budget.begin(1, u64::MAX);
    assert!(matches!(vm.run_source("f(1)"), Outcome::Trap(Trap::OutOfFuel)));
    vm.recover();
    run(&mut vm, "f(1)");
    assert_eq!(run(&mut vm, "log.join()"), "\"1\"");
}

/// Keys that collide move a collection to an ordered index, entry by entry. Cut off there, it lists what it has.
#[test]
fn a_set_that_was_cut_off_has_what_it_lists() {
    let setup = "var M = (1n << 64n) - 1n; var inv = a => { var x = 1n; for (var i = 0; i < 7; i++) x = x * (2n - a * x) & M; return x & M };
        var i1 = inv(0xff51afd7ed558ccdn), i2 = inv(0xc4ceb9fe1a85ec53n), xs = x => x ^ (x >> 33n);
        var un = y => { var x = xs(y); x = x * i2 & M; x = xs(x); x = x * i1 & M; return xs(x) };
        var u = new BigUint64Array(1), f = new Float64Array(u.buffer), keys = [];
        for (var k = 1n; keys.length < 200; k++) { u[0] = (un(k << 32n) & M) ^ 0x9e3779b97f4a7c15n; if (Number.isFinite(f[0])) keys.push(f[0]) }
        var s = new Set, it = s.values(); s.add(keys[0]); it.next(); 0";
    let mut vm = machine();
    vm.heap.budget.begin(u64::MAX, u64::MAX);
    assert_eq!(text(&vm.run_source(setup)), "0");
    let mut stops = 0;
    for fuel in (0..).step_by(7) {
        let stopped = stop(&mut vm, "s.clear(); for (const k of keys) s.add(k); 0", fuel);
        let after =
            "[...s].every(k => s.has(k)) && s.size === [...s].length && (keys.forEach(k => s.add(k)), s.size === 200)";
        assert_eq!(run(&mut vm, after), "true", "{fuel}");
        if !stopped {
            break;
        }
        stops += 1;
    }
    assert!(stops > 100, "{stops}");
}

/// Every waiting promise is told, however its program made it.
#[test]
fn all_that_wait_are_told() {
    let setup = "var log = 0, q = [], f = 0; var P = class extends Promise {}; 0";
    for src in [
        "var p0 = new Promise(r => { f = r }); for (let i = 0; i < 9; i++) q.push(p0.then(x => x)); f(1); 0",
        "var p0 = new P(r => { f = r }); for (let i = 0; i < 9; i++) q.push(p0.then(x => x)); f(1); 0",
        "q.push(P.resolve(1).then(x => x).then(x => x)); 0",
        "q.push(P.all([P.resolve(1).then(x => x)])); q.push(P.allSettled([P.reject(1)])); q.push(P.any([P.reject(1), 2])); 0",
    ] {
        let mut kept = None;
        for fuel in 0.. {
            let vm = some_machine(&mut kept, fuel);
            run(vm, setup);
            let stopped = stop(vm, src, fuel);
            run(vm, "if (f) f(1); for (const p of q) p.then(() => log++, () => log++); 0");
            assert_eq!(run(vm, "log === q.length"), "true", "{src} with {fuel}");
            if !stopped {
                break;
            }
        }
    }
}

/// What is told late or counted late, stopped at each point: `stop` checks that nothing is left.
#[test]
fn nothing_is_left_at_any_point() {
    for (setup, src) in [
        ("var w = []; 0", "for (let i = 0; i < 9; i++) w.push(new WeakRef({})); w[0].deref(); 0"),
        ("var st = new DisposableStack; st.defer(() => { st.disposed }); 0", "st.dispose(); 0"),
        ("0", "{ const a = new DisposableStack; a.use({ [Symbol.dispose]() {} }); const b = a.move(); b.dispose() } 0"),
        ("0", "var as = new AsyncDisposableStack; as.defer(() => 1); as.move().disposeAsync(); 0"),
        ("var reg = new FinalizationRegistry(() => 0), t = {}; for (let i = 0; i < 9; i++) reg.register({}, i, t); 0", "reg.unregister(t); 0"),
        ("0", "Array.fromAsync([1]); 0"),
        ("var st = new DisposableStack; 0", "st.use({ get [Symbol.dispose]() { return () => 0 } }); 0"),
        ("var st = new DisposableStack; 0", "st.use({ get [Symbol.dispose]() { st = st.move(); return () => 0 } }); 0"),
        ("0", "Symbol.for('a'); Symbol.for('b'); 0"),
        ("0", "({ __proto__: null, get a() { return 1 } }).a; new (class { #a = 1; b() { return this.#a } }).b(); 0"),
    ] {
        everywhere(setup, src, "0", |got| got == "0");
    }
    // The helpers of `Array.fromAsync` are made when it is first used. One machine, stopped in the middle of that.
    let mut vm = machine();
    let before = vm.uncounted_storage()[3];
    for fuel in (0..40_000).step_by(41) {
        if !stop(&mut vm, "Array.fromAsync([1]); 0", fuel) {
            break;
        }
    }
    let made = vm.uncounted_storage()[3] - before;
    assert!(made < 20, "{made}");
}

/// Bytes outside the heap are counted before the thing that holds them is made.
#[test]
fn a_full_heap_keeps_no_bytes_for_what_is_not_there() {
    let mut vm = machine();
    for i in 0..400 {
        let used = vm.heap.budget.total_used();
        vm.start_program(used + 40_000 + i * 97, 0, false);
        let src = "(() => { for (let i = 0; ; i++) Symbol.for('a' + i) })()";
        assert!(stop(&mut vm, src, FUEL));
        vm.start_program(MEMORY, 0, false);
        vm = if i % 20 == 0 { machine() } else { vm };
    }
}

#[test]
fn callbacks_that_were_due_are_dropped() {
    let mut vm = machine();
    run(
        &mut vm,
        "var log = []; var r = new FinalizationRegistry(x => log.push(x)); 0",
    );
    let src = "(() => { for (let i = 0; i < 50; i++) r.register({}, i) })(); for (;;) [{}]";
    assert!(stop(&mut vm, src, 1_000_000));
    assert_eq!(run(&mut vm, "log.length"), "0");
    assert_eq!(run(&mut vm, "log.length"), "0");
    // It still works.
    run(&mut vm, "r.register({}, 'x'); 0");
    vm.recover();
    run(&mut vm, "0");
    assert_eq!(run(&mut vm, "log.join()"), "\"x\"");
}

// ---- the host's side ----------------------------------------------------------------------------------

const GRACE: u64 = 32 * 1024;

thread_local! {
    static ASKED: Cell<u64> = const { Cell::new(0) };
    static STOP_AT: Cell<u64> = const { Cell::new(u64::MAX) };
    static ROOM: Cell<Room> = const { Cell::new(Room::Plenty) };
}

fn should_stop(_: &Question) -> bool {
    ASKED.set(ASKED.get() + 1);
    assert!(ASKED.get() <= STOP_AT.get(), "asked after it said stop");
    ASKED.get() == STOP_AT.get()
}

/// A machine whose host is asked after every `every` fuel, and says stop at question number `at`.
fn gated(every: u64) -> Vm {
    let mut vm = machine();
    STOP_AT.set(u64::MAX);
    vm.set_gate(Some(Gate {
        should_stop,
        id: 1,
        every,
    }));
    vm
}

fn stop_at(vm: &mut Vm, at: u64, run: impl FnOnce(&mut Vm) -> Outcome) -> Outcome {
    vm.heap.budget.begin(FUEL, u64::MAX);
    ASKED.set(0);
    STOP_AT.set(at);
    let o = run(vm);
    if matches!(o, Outcome::Trap(_)) {
        // This asks nobody: `should_stop` would not have it.
        vm.recover();
        assert_eq!(o, Outcome::Trap(Trap::Interrupted));
        assert_eq!(
            vm.heap.budget.poll(),
            Err(Trap::Interrupted),
            "until the next one begins"
        );
    }
    STOP_AT.set(u64::MAX);
    vm.check_at_rest()
        .unwrap_or_else(|e| panic!("question {at}: {o:?}: {e}"));
    o
}

/// In the compiler, in what it runs, in natives, and in jobs.
#[test]
fn a_host_can_stop_a_program_at_any_question() {
    let src = "p = (async () => { for (let i = 0; i < 3; i++) await eval('let x = [3, 1, 2]; x.sort().length') })(); 0";
    for every in [1, 40] {
        let mut stops = 0;
        for at in 1.. {
            let mut vm = gated(every);
            run(&mut vm, "var log = [], p; 0");
            let o = stop_at(&mut vm, at, |vm| vm.run_source(src));
            run(&mut vm, "p?.then(() => log.push('ok'), e => log.push(e.message)); 0");
            let got = run(&mut vm, "log.join()");
            if matches!(o, Outcome::Ok { .. }) {
                assert_eq!(got, "\"ok\"");
                break;
            }
            let told = ["\"\"", "\"ok\"", "\"The program was stopped before this was done\""];
            assert!(told.contains(&got.as_str()), "{at}: {got}");
            stops += 1;
        }
        assert!(stops > 30, "{stops}");
    }
}

#[test]
fn a_host_can_stop_a_module_at_any_question() {
    let program = Program::parse(
        "//@@ module w.js\nawait 1; export let a = [2, 1].sort();\n//@@ module b.js\nimport { a } from './w.js'; export let b = a + 1;
//@@ module main.js\nimport { b } from './b.js'; globalThis.got = b; await import('./w.js');",
    )
    .unwrap();
    let mut stops = 0;
    for at in 1.. {
        let mut vm = gated(20);
        vm.set_modules(program.modules.clone()).unwrap();
        run(&mut vm, "var log = []; 0");
        let o = stop_at(&mut vm, at, |vm| vm.run_module("main.js"));
        // Whoever asks for it again is told something, at once or after it has run now.
        run(
            &mut vm,
            "import('./b.js').then(m => log.push(m.b), e => log.push(e.name)); 0",
        );
        let got = run(&mut vm, "log.join()");
        assert!(got == "\"1,21\"" || got == "\"RangeError\"", "{at}: {got}");
        if matches!(o, Outcome::Ok { .. }) {
            assert_eq!(got, "\"1,21\"");
            break;
        }
        stops += 1;
    }
    assert!(stops > 30, "{stops}");
}

/// A program that threw has its jobs run first. When one of them is stopped, the program was.
#[test]
fn a_program_that_threw_can_be_stopped_in_its_jobs() {
    let mut vm = machine();
    let src = "var n = 0, late = Promise.resolve().then(() => { for (;;) n = 1 }); null.x";
    vm.heap.budget.begin(20_000, u64::MAX);
    assert_eq!(vm.run_source(src), Outcome::Trap(Trap::OutOfFuel));
    vm.recover();
    vm.check_at_rest().unwrap();
    assert_eq!(run(&mut vm, "n"), "1");
    run(&mut vm, "late.catch(e => { n = e.name }); 0");
    assert_eq!(run(&mut vm, "n"), "\"RangeError\"");
    // The text of what was thrown is made by the program as well.
    for src in [
        "var e = new Error; Object.defineProperty(e, 'name', { get() { for (;;); } }); throw e",
        "throw { toString() { for (;;); } }",
        "throw { toString() { return 'ä'.normalize() } }",
    ] {
        assert!(stop(&mut vm, src, 20_000), "{src}");
        assert_eq!(run(&mut vm, "n"), "\"RangeError\"");
    }
}

/// What the host holds for longer than a program is its own to give back.
#[test]
fn bytes_of_the_host_outlast_a_stop() {
    let mut vm = machine();
    vm.hold_for_host(100_000).unwrap();
    for src in [
        "for (;;);",
        "Promise.resolve().then(() => { for (;;); }); null.x",
        "'ab'.repeat(1e9)",
    ] {
        vm.start_program(MEMORY, GRACE, false);
        let before = vm.heap.budget.ext_used();
        assert!(stop(&mut vm, src, 50_000) || src.starts_with('\''));
        assert_eq!((vm.host_bytes(), vm.heap.budget.ext_used()), (100_000, before));
        vm.hold_for_host(50_000).unwrap();
        vm.release_for_host(50_000);
    }
    vm.release_for_host(100_000);
    assert_eq!((vm.host_bytes(), vm.heap.budget.ext_used()), (0, 0));
    vm.check_at_rest().unwrap();
    // The limit counts them.
    let left = MEMORY - vm.heap.budget.total_used();
    assert_eq!(vm.hold_for_host(left + 1), Err(Trap::OutOfMemory));
    assert_eq!((vm.host_bytes(), vm.heap.budget.ext_used()), (0, 0));
    vm.hold_for_host(left).unwrap();
    assert!(run(&mut vm, "[]").contains("OutOfMemory"));
    vm.recover();
    vm.release_for_host(left);
    assert_eq!(run(&mut vm, "1"), "1");
}

/// What waits for something that a later program or the host settles is not the business of a stop.
#[test]
fn a_promise_of_an_earlier_program_can_be_settled_after_a_stop() {
    let mut vm = machine();
    let src = "var f, log = [], p = new Promise(r => { f = r }); p.then(x => log.push(x)); (async () => log.push(await p + 1))(); 0";
    run(&mut vm, src);
    assert!(stop(&mut vm, "p.then(x => log.push(x + 2)); for (;;);", 5_000));
    // Between two programs, as a host does that has an answer.
    vm.start_program(MEMORY, GRACE, false);
    assert!(stop(&mut vm, "for (;;);", 100));
    run(&mut vm, "f(1); 0");
    assert_eq!(run(&mut vm, "log.join()"), "\"1,2,3\"");
}

/// Globals can fill the memory. The next program gets a little more, so that it can let go of them.
#[test]
fn a_program_can_let_go_of_what_filled_the_heap() {
    for (fill, free) in [
        (
            "var keep = []; for (;;) keep.push('x'.repeat(100) + keep.length)",
            "keep = 0",
        ),
        ("var keep = []; for (;;) keep.push({})", "keep.length = 0"),
        (
            "var keep = new Map; for (let i = 0; ; i++) keep.set(i, [i])",
            "keep.clear(); 0",
        ),
        (
            "var keep = [], p = new Promise(() => 0); for (;;) keep.push(p.then(() => 0))",
            "keep = p = 0",
        ),
    ] {
        for is_forgotten in [false, true] {
            let mut vm = machine();
            vm.start_program(8 << 20, GRACE, false);
            vm.heap.budget.begin(FUEL, u64::MAX);
            assert_eq!(vm.run_source(fill), Outcome::Trap(Trap::OutOfMemory));
            // `start_program` does it for a host that has forgotten to.
            if !is_forgotten {
                vm.recover();
            }
            vm.start_program(8 << 20, GRACE, !is_forgotten);
            assert!(!vm.needs_recovery());
            vm.check_at_rest().unwrap();
            assert_eq!(run(&mut vm, free), "0", "{fill}");
            vm.start_program(8 << 20, GRACE, true);
            assert_eq!(run(&mut vm, "'x'.repeat(1000000).length"), "1000000", "{fill}");
        }
    }
}

/// The host has no memory left, also while the machine recovers.
#[test]
fn a_machine_recovers_without_memory() {
    let room_for: RoomFor = |_| ROOM.get();
    let mut vm = Vm::new(Budget::with_memory(u64::MAX, MEMORY, room_for)).unwrap();
    vm.keep_going();
    let src = "var log = []; var q = (async () => { await 1; for (let a = []; ; ) a.push([1, 2, 3]) })(); 0";
    vm.heap.budget.begin(FUEL, u64::MAX);
    // It is gone once the program runs.
    ROOM.set(Room::Low);
    assert_eq!(run(&mut vm, "0"), "0");
    ROOM.set(Room::None);
    let o = vm.run_source(src);
    assert_eq!(o, Outcome::Trap(Trap::OutOfMemory));
    vm.recover();
    vm.recover();
    ROOM.set(Room::Plenty);
    vm.start_program(MEMORY, GRACE, true);
    vm.check_at_rest().unwrap();
    run(
        &mut vm,
        "typeof q === 'object' ? q.catch(e => log.push(e.name)) : log = ['RangeError']; 0",
    );
    assert_eq!(run(&mut vm, "log.join()"), "\"RangeError\"");
}

/// A job for which there is no storage is lost like any other.
#[cfg(debug_assertions)]
#[test]
fn a_job_that_finds_no_storage_is_told() {
    use fabric_engine::budget::refuse;
    let setup =
        "var log = 0, q = [], f = 0; var P = class extends Promise { constructor(f) { super(f); q.push(this) } }; 0";
    for src in [
        "var p0 = new Promise(r => { f = r }); for (let i = 0; i < 9; i++) q.push(p0.then(x => x)); f(1); 0",
        "q.push((async () => { for (let i = 0; i < 9; i++) await i })()); 0",
        "P.resolve(1).then(x => x); P.all([1, P.resolve(2)]); 0",
        "var s = new P(r => { f = r }); for (let i = 0; i < 5; i++) s.then(x => x); 0",
        "q.push((async () => { for await (const x of (async function* () { yield 1; yield 2 })()); })()); 0",
    ] {
        let (mut stops, mut kept) = (0, None);
        for n in 0.. {
            let vm = some_machine(&mut kept, n);
            run(vm, setup);
            vm.heap.budget.begin(FUEL, u64::MAX);
            refuse::real_after(n, 1);
            let o = vm.run_source(src);
            let asked = refuse::asked().1;
            refuse::real_after(0, 0);
            if matches!(o, Outcome::Trap(_)) {
                stops += 1;
                vm.recover();
            }
            vm.check_at_rest().unwrap_or_else(|e| panic!("{src} without {n}: {e}"));
            // (`then` makes more of the subclass.)
            run(
                vm,
                "if (f) f(1); var all = [...q]; for (const p of all) p.then(() => log++, () => log++); 0",
            );
            assert_eq!(run(vm, "log === all.length"), "true", "{src} without {n}");
            if asked <= n {
                break;
            }
        }
        assert!(stops > 5, "{src}: {stops}");
    }
}
