//! A host that is asked now and then whether a program has to stop (`budget::Gate`) changes nothing about a program it
//! lets go on, wherever the questions fall: not the outcome, the fuel, the peak, the collections or the heap. One that
//! says stop ends the program soon, and the machine still works afterwards.
//!
//! The programs of the corpus are too many for every run: some are taken, and all of them with GATE_ALL=1 (in a
//! release build: about ten minutes). GATE_FILES takes only the files whose name contains it.

use fabric_engine::budget::{Budget, Gate, Question, Room, Trap};
use fabric_engine::lang::{Limits, Outcome, Report};
use fabric_engine::vm::steps::{Program, Step};
use fabric_engine::vm::{Vm, Watch};
use std::cell::Cell;

thread_local! {
    static ASKED: Cell<u64> = const { Cell::new(0) };
    static STOP_AT: Cell<u64> = const { Cell::new(u64::MAX) };
    /// The fuel at the last question, and the most between two.
    static LAST: Cell<u64> = const { Cell::new(0) };
    static GAP: Cell<u64> = const { Cell::new(0) };
}

fn should_stop(q: &Question) -> bool {
    assert_eq!(q.id, 7);
    ASKED.set(ASKED.get() + 1);
    GAP.set(GAP.get().max(q.fuel_used.saturating_sub(LAST.get())));
    LAST.set(q.fuel_used);
    ASKED.get() >= STOP_AT.get()
}

/// A gate that says stop from the `stop_at`th question on.
fn gate(every: u64, stop_at: u64) -> Option<Gate> {
    ASKED.set(0);
    LAST.set(0);
    GAP.set(0);
    STOP_AT.set(stop_at);
    Some(Gate {
        should_stop,
        id: 7,
        every,
    })
}

thread_local! {
    /// How often a host was asked for memory, and how often only whether little is left: that is what a look does.
    static NEEDS: Cell<u64> = const { Cell::new(0) };
    static LOOKS: Cell<u64> = const { Cell::new(0) };
    /// The answer, and the questions for which it is that there is none: from the first on, and so many.
    static ROOM: Cell<Room> = const { Cell::new(Room::Plenty) };
    static NONE_AT: Cell<(u64, u64)> = const { Cell::new((u64::MAX, 0)) };
}

fn room_for(bytes: usize) -> Room {
    NEEDS.set(NEEDS.get() + 1);
    LOOKS.set(LOOKS.get() + u64::from(bytes == 0));
    let (from, n) = NONE_AT.get();
    if NEEDS.get().checked_sub(from).is_some_and(|k| k < n) {
        Room::None
    } else {
        ROOM.get()
    }
}

/// The memory of a host: how much there is, and when there is none.
fn memory(room: Room, none_at: (u64, u64)) -> Option<fabric_engine::budget::RoomFor> {
    NEEDS.set(0);
    LOOKS.set(0);
    ROOM.set(room);
    NONE_AT.set(none_at);
    Some(room_for)
}

/// Deep recursion takes much of the native stack in a debug build.
fn on_a_big_stack(test: fn()) {
    let thread = std::thread::Builder::new().stack_size(64 << 20).spawn(test);
    thread.unwrap().join().unwrap();
}

const NEVER: u64 = u64::MAX;

fn all() -> bool {
    std::env::var_os("GATE_ALL").is_some()
}

/// Every `every`th program of the corpus, or all of them.
fn cases(every: usize) -> Vec<(String, String)> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/corpus");
    let only = std::env::var("GATE_FILES").unwrap_or_default();
    let mut out = Vec::new();
    for dir in ["", "/determinism", "/modules"] {
        let mut files: Vec<_> = std::fs::read_dir(format!("{root}{dir}"))
            .unwrap()
            .map(|f| f.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "js") && p.to_string_lossy().contains(&only))
            .collect();
        files.sort();
        for path in files {
            let text = std::fs::read_to_string(&path).unwrap();
            let file = path.file_name().unwrap().to_string_lossy().into_owned();
            for part in text.split("\n//// ").skip(usize::from(!text.starts_with("//// "))) {
                let (name, code) = part.trim_start_matches("//// ").split_once('\n').unwrap_or((part, ""));
                out.push((format!("{file}: {name}"), code.to_string()));
            }
        }
    }
    assert!(!out.is_empty());
    let step = if all() || !only.is_empty() { 1 } else { every };
    out.into_iter().step_by(step).collect()
}

fn run(src: &str, limits: Limits, watch: Watch) -> Report {
    Vm::run_watched(Program::parse(src).unwrap_or_default(), limits, false, &watch)
}

fn watch(gate: Option<Gate>) -> Watch {
    Watch {
        gate,
        ..Watch::default()
    }
}

fn same(name: &str, a: &Report, b: &Report, what: &str) -> bool {
    let key = |r: &Report| (r.fuel_used, r.mem_peak, r.collections, r.fingerprint, r.turns);
    if key(a) == key(b) && a.outcome == b.outcome {
        return true;
    }
    println!(
        "DIFF {name} {what}\n  {:?} {:?}\n  {:?} {:?}",
        key(a),
        a.outcome,
        key(b),
        b.outcome
    );
    false
}

const LIMITS: Limits = Limits {
    fuel: 500_000_000,
    memory: 64 << 20,
};

/// The most fuel of a program that is run again and again.
fn small() -> u64 {
    if all() {
        2_000_000
    } else {
        100_000
    }
}

#[test]
fn a_host_that_lets_go_on_changes_nothing() {
    on_a_big_stack(going_on);
}

fn going_on() {
    let (mut runs, mut bad, mut asked, mut looks) = (0u64, 0, 0u64, 0u64);
    for (name, src) in cases(29) {
        let free = run(&src, LIMITS, Watch::default());
        for every in [0, 1, 7, 100, 10_000] {
            if every < 7 && free.fuel_used > 25 * small() {
                continue;
            }
            let gated = run(&src, LIMITS, watch(gate(every, NEVER)));
            asked += ASKED.get();
            runs += 1;
            bad += u32::from(!same(&name, &free, &gated, &format!("every {every}")));
        }
        // With a host that has its own memory, and enough of it.
        let host = Watch {
            gate: gate(50, NEVER),
            room_for: memory(Room::Plenty, (NEVER, 0)),
            ..Watch::default()
        };
        let looked = run(&src, LIMITS, host);
        looks += LOOKS.get();
        runs += 1;
        bad += u32::from(!same(&name, &free, &looked, "with real memory"));
        // And under limits that end the program, where the slow ways charge step by step.
        let f = free.fuel_used;
        if f > small() {
            continue;
        }
        let mut limits: Vec<Limits> = (1..8)
            .map(|k| Limits {
                fuel: f * k / 8 + k,
                ..LIMITS
            })
            .collect();
        limits.extend((1..4).map(|k| Limits {
            fuel: f - k.min(f),
            ..LIMITS
        }));
        limits.extend([1, 500, 4000, 20_000].map(|m| Limits {
            memory: free.mem_peak - m,
            ..LIMITS
        }));
        for limits in limits {
            let free = run(&src, limits, Watch::default());
            for (every, room_for) in [(0, None), (3, memory(Room::Plenty, (NEVER, 0)))] {
                let gate = gate(every, NEVER);
                let gated = run(
                    &src,
                    limits,
                    Watch {
                        gate,
                        room_for,
                        ..Watch::default()
                    },
                );
                runs += 1;
                bad += u32::from(!same(&name, &free, &gated, &format!("{limits:?} every {every}")));
            }
        }
    }
    println!("{runs} gated runs, asked {asked} times, {looks} looks, {bad} differ");
    assert!(looks > 0);
    assert_eq!(bad, 0);
}

/// Run the scripts of a program on a machine that stays, as a host does.
fn scripts(vm: &mut Vm, program: &Program) -> Outcome {
    let mut outcome = Outcome::Pending;
    for step in &program.steps {
        if let Step::Script(s) = step {
            outcome = vm.run_source(s);
            if !matches!(outcome, Outcome::Ok { .. }) {
                break;
            }
        }
    }
    outcome
}

#[test]
fn a_host_that_says_stop_is_obeyed_and_the_machine_works_on() {
    on_a_big_stack(stopping);
}

fn stopping() {
    let (mut runs, mut bad) = (0u64, 0);
    let mut check = |ok: bool, what: String| {
        bad += u32::from(!ok);
        if !ok {
            println!("{what}");
        }
    };
    let places = if all() { 12 } else { 3 };
    for (name, src) in cases(13) {
        let every = 5;
        let free = run(&src, LIMITS, watch(gate(every, NEVER)));
        let asked = ASKED.get();
        if asked == 0 || free.fuel_used > 20 * small() {
            continue;
        }
        let program = Program::parse(&src).unwrap_or_default();
        let has_modules = !program.steps.iter().all(|s| matches!(s, Step::Script(_)));
        for at in (1..=asked).step_by((asked / places).max(1) as usize) {
            runs += 1;
            let stopped = |outcome: &Outcome| *outcome == Outcome::Trap(Trap::Interrupted) && ASKED.get() == at;
            if has_modules {
                let r = run(&src, LIMITS, watch(gate(every, at)));
                check(
                    stopped(&r.outcome),
                    format!("NOT STOPPED {name} at {at}: {:?}", r.outcome),
                );
                continue;
            }
            let mut vm = Vm::new(Budget::new(u64::MAX, LIMITS.memory)).unwrap();
            vm.set_gate(gate(every, at));
            let outcome = scripts(&mut vm, &program);
            // The making of the machine is not asked about, so there may be a question less than above.
            let ended = ASKED.get() < at || stopped(&outcome);
            check(
                ended,
                format!("NOT STOPPED {name} at {at}, asked {}: {outcome:?}", ASKED.get()),
            );
            let heap = vm.heap.verify();
            check(heap.is_ok(), format!("HEAP {name} at {at}: {heap:?}"));
            STOP_AT.set(NEVER);
            vm.heap.budget.begin(100_000_000, NEVER);
            let next = vm.run_source("var zz = 0; for (var qq = 0; qq < 9; qq++) zz += [qq].length; zz");
            check(
                !matches!(next, Outcome::Trap(_)),
                format!("AFTER {name} at {at}: {next:?}"),
            );
        }
    }
    println!("{runs} stopped runs, {bad} bad");
    assert_eq!(bad, 0);
}

fn value(n: u32) -> Outcome {
    Outcome::Ok { value: n.to_string() }
}

/// Whatever ended a program, `begin` starts the next one afresh: on the same machine, again and again.
#[test]
fn begin_starts_a_program_after_any_end() {
    let work = "(function () { var n = 0; for (var i = 0; i < 9000; i++) n += [i].length; return n })()";
    let mut vm = Vm::new(Budget::new(NEVER, LIMITS.memory)).unwrap();
    let (spent, turns) = {
        let before = vm.heap.budget.fuel_used();
        vm.heap.budget.begin(NEVER, NEVER);
        assert_eq!(vm.run_source(work), value(9000));
        (vm.heap.budget.fuel_used() - before, vm.heap.budget.turns())
    };
    assert!((9000..9100).contains(&turns), "{turns}");
    let mut last = 0;
    for round in 0..40 {
        let used = vm.heap.budget.fuel_used();
        assert!(used > last, "the fuel only rises");
        last = used;
        let (src, fuel, turns, stop_at, end) = match round % 6 {
            0 => ("for (;;) {}", NEVER, NEVER, 1 + round, Trap::Interrupted),
            1 => ("for (;;) {}", NEVER, 20_000, NEVER, Trap::OutOfFuel),
            2 => ("for (;;) {}", 20_000, NEVER, NEVER, Trap::OutOfFuel),
            // No script can catch it, and nothing of the program runs after it.
            3 => (
                "for (;;) try { for (;;) {} } catch (e) { for (;;) {} } finally { continue }",
                NEVER,
                NEVER,
                2,
                Trap::Interrupted,
            ),
            4 => (
                "[3, 1, 2].sort(() => { for (;;) {} })",
                NEVER,
                NEVER,
                1,
                Trap::Interrupted,
            ),
            _ => ("eval('for (;;) {}')", NEVER, 7000, NEVER, Trap::OutOfFuel),
        };
        vm.set_gate(gate(Gate::EVERY, stop_at));
        vm.heap.budget.begin(fuel, turns);
        assert_eq!(vm.run_source(src), Outcome::Trap(end), "{src}");
        let asked = ASKED.get();
        // Before `begin` nothing goes on, and nobody is asked for that.
        assert_eq!(vm.run_source("1"), Outcome::Trap(end));
        assert_eq!(vm.heap.budget.poll(), Err(end));
        assert_eq!(ASKED.get(), asked);
        // Enough for this program, and for nothing of the one before.
        vm.set_gate(gate(Gate::EVERY, NEVER));
        vm.heap.budget.begin(spent + 1000, 9100);
        assert_eq!(vm.run_source(work), value(9000), "after {src}");
        assert!(ASKED.get() >= spent / Gate::EVERY - 1);
    }
}

#[test]
fn a_machine_is_asked_about_only_once_it_exists() {
    ASKED.set(0);
    let mut vm = Vm::new(Budget::new(NEVER, LIMITS.memory)).unwrap();
    assert!(vm.heap.budget.fuel_used() > 0);
    vm.set_gate(gate(1, NEVER));
    vm.heap.budget.begin(NEVER, NEVER);
    assert_eq!(ASKED.get(), 0);
    LAST.set(vm.heap.budget.fuel_used());
    assert_eq!(vm.run_source("1"), value(1));
    assert!(ASKED.get() > 0);
    // The first question came right after the first fuel of the program, not for what the machine had cost.
    assert!(GAP.get() < 200, "{}", GAP.get());
}

/// The host is asked about a turn limit that is passed as well, but the answer does not change the end.
#[test]
fn a_limit_on_turns_goes_before_what_the_host_says() {
    let limited = |turns, stop_at| {
        let gate = gate(Gate::EVERY, stop_at);
        let r = run(
            "for (;;) {}",
            LIMITS,
            Watch {
                gate,
                turns,
                ..Watch::default()
            },
        );
        (r.outcome, ASKED.get())
    };
    let (end, asked) = limited(50_000, NEVER);
    assert_eq!(end, Outcome::Trap(Trap::OutOfFuel));
    // At the question that finds the limit passed the host says stop, too.
    assert_eq!(limited(50_000, asked), (end, asked));
    assert_eq!(
        limited(50_000, asked - 1),
        (Outcome::Trap(Trap::Interrupted), asked - 1)
    );
}

/// A compilation takes no turns, and is asked about like a program.
#[test]
fn a_long_text_is_compiled_under_a_gate() {
    let long = format!("var a = 1; {} a", "a = a + 1; ".repeat(20_000));
    let r = run(
        &long,
        LIMITS,
        Watch {
            turns: 10,
            ..Watch::default()
        },
    );
    assert_eq!(r.outcome, value(20_001));
    // `if (0)` keeps it from running, so all the questions are about the compiler.
    let r = run(&format!("if (0) {{ {long} }} 1"), LIMITS, watch(gate(1000, NEVER)));
    let asked = ASKED.get();
    assert_eq!(r.outcome, value(1));
    assert!(asked > 100, "{asked}");
    for at in [1, asked / 3, asked - 1] {
        let r = run(&format!("if (0) {{ {long} }} 1"), LIMITS, watch(gate(1000, at)));
        assert_eq!((r.outcome, ASKED.get()), (Outcome::Trap(Trap::Interrupted), at));
    }
}

/// What scripts/properties asks of `qg_set_step_limit`: no program ends before its limit, one that goes 20,000 turns
/// past it does, and the host is asked at least once for every 10,000 and once more.
/// Wherever the host says stop, in a compilation too, it is not asked again.
#[test]
fn a_stop_is_the_last_question() {
    let src = "class C { get a() { return 'one' } 'two'() { return 'three' } static 4() { return `five${this}` } }
        for (var i = 0; i < 3; i++) eval('(function () { return { six: \"seven\" }.six })()') + new C().a";
    let ends = |every: u64, stop_at: u64| {
        let mut vm = Vm::new(Budget::unlimited()).unwrap();
        vm.set_gate(gate(every, stop_at));
        (vm.run_source(src), ASKED.get())
    };
    // Whether two parts of the machine come to ask one after the other depends on the distance.
    for every in 1..10 {
        let (free, asked) = ends(every, NEVER);
        assert!(matches!(free, Outcome::Ok { .. }) && asked > 100, "{free:?}, {asked}");
        for at in (1..=asked).step_by(if every == 5 { 1 } else { 5 }) {
            let stop = Outcome::Trap(Trap::Interrupted);
            assert_eq!(ends(every, at), (stop, at), "every {every}");
        }
    }
}

#[test]
fn a_limit_on_turns_is_met_near_where_it_is_set() {
    on_a_big_stack(turn_limits);
}

fn turn_limits() {
    let limits = Limits { fuel: NEVER, ..LIMITS };
    let turned = |src: &str, turns: u64, gate: Option<Gate>| {
        run(
            src,
            limits,
            Watch {
                gate,
                turns,
                ..Watch::default()
            },
        )
        .outcome
    };
    let turns = |n: u64| format!("var i = {n}; while (--i > 0) {{}}; 1");
    for steps in (10_000..=400_000).step_by(if all() { 10_000 } else { 97_500 }) {
        for by in [0, 1, 777, 9_999] {
            for gated in [true, false] {
                let h = || gated.then(|| gate(Gate::EVERY, NEVER)).flatten();
                assert_eq!(turned(&turns(steps - by), steps, h()), value(1));
                assert_eq!(
                    turned(&turns(steps + 20_000 + by), steps, h()),
                    Outcome::Trap(Trap::OutOfFuel)
                );
            }
        }
    }
    let forever = [
        "for (;;) {}",
        "while (true) { Math.abs(1) }",
        "for (;;) { [1].map((x) => x) }",
        "do {} while (true)",
        "function f() { f() } for (;;) { try { f() } catch (e) {} }",
        "for (;;) new Promise(function () { for (;;) {} })",
        "for (;;) (async function () { for (;;) {} })()",
        "Promise.resolve().then(function more() { Promise.resolve().then(more); for (;;) {} }); 1",
        "function again() { Promise.resolve().then(again) } again(); 1",
        "async function f() { for (;;) await 1 } f(); 1",
        "function* g() { for (;;) yield 1 } for (let x of g()) ; 1",
        "var o = { get x() { return this.x } }; for (;;) try { o.x } catch (e) {}",
        "JSON.stringify({ toJSON() { for (;;) {} } })",
        "[1, 2].forEach(function () { for (;;) {} })",
        "/(a+)+b/.test('a'.repeat(60))",
        "/(?:a|a)*b/.test('a'.repeat(60))",
        "/(?=(a+))*(?:a*)*b/.test('a'.repeat(60))",
        "label: for (;;) { switch (1) { case 1: continue label } }",
        "for (var i = 0; ; i++) if (i % 3) continue; else ;",
        "Array.from({ [Symbol.iterator]() { return { next() { return { done: false } } } } })",
        "[3, 2, 1].sort(() => { for (;;) {} })",
    ];
    for src in forever {
        for steps in [10_000, 60_000, 400_000] {
            if steps > 60_000 && !all() {
                continue;
            }
            assert_eq!(
                turned(src, steps, gate(Gate::EVERY, NEVER)),
                Outcome::Trap(Trap::OutOfFuel),
                "{src}"
            );
            let asked = ASKED.get();
            assert!(asked >= steps / 10_000 + 2, "{src}: {steps} turns, asked {asked}");
            assert_eq!(
                turned(src, NEVER, gate(Gate::EVERY, 40)),
                Outcome::Trap(Trap::Interrupted),
                "{src}"
            );
        }
    }
}

/// In 10,000 instructions the gate is asked twice, and there are five looks at the memory: neither takes the place of the
/// other, and nothing makes more of them.
#[test]
fn questions_and_looks_come_as_often_as_they_say() {
    let mut vm = Vm::new(Budget::with_memory(
        NEVER,
        LIMITS.memory,
        memory(Room::Plenty, (NEVER, 0)).unwrap(),
    ))
    .unwrap();
    // The first is about the memory of the program itself, the second collects and makes nothing that stays.
    for work in ["i = i + 1 | 0", "s = [i]; i++"] {
        let src = |n: u32| format!("(function () {{ var i = 0, s; while (i < {n}) {{ {work} }} return i }})()");
        // What a program costs beside its loop.
        let mut cost = |n: u32| {
            vm.set_gate(gate(Gate::EVERY, NEVER));
            memory(Room::Plenty, (NEVER, 0));
            vm.heap.budget.begin(NEVER, NEVER);
            let (fuel, collections) = (vm.heap.budget.fuel_used(), vm.heap.stats.collections);
            assert_eq!(vm.run_source(&src(n)), value(n));
            let fuel = vm.heap.budget.fuel_used() - fuel;
            (fuel, ASKED.get(), LOOKS.get(), vm.heap.stats.collections - collections)
        };
        let (few, many) = (cost(1), cost(200_000));
        let fuel = many.0 - few.0;
        let (asked, looks) = (many.1 - few.1, many.2 - few.2);
        assert!(fuel > 400_000, "{fuel}");
        assert!(
            asked.abs_diff(fuel / 5_000) <= 1 + fuel / 100_000,
            "{work}: asked {asked} times in {fuel}"
        );
        // What the heap takes between two collections is looked at as well, every 32 KB of it.
        let of_growth = u64::from(many.3) * 40;
        let due = fuel / 2_000;
        assert!(
            looks + 1 + due / 20 >= due && looks <= due + 1 + of_growth,
            "{work}: {looks} looks in {fuel}, {} collections",
            many.3
        );
    }
}

/// Where little memory is left a program collects sooner, and still does the same.
#[test]
fn little_memory_changes_the_cost_and_nothing_else() {
    on_a_big_stack(|| {
        let (mut runs, mut collections) = (0, 0);
        for (name, src) in cases(41) {
            let free = run(&src, LIMITS, Watch::default());
            if free.fuel_used > 25 * small() {
                continue;
            }
            let room_for = memory(Room::Low, (NEVER, 0));
            let low = run(
                &src,
                LIMITS,
                Watch {
                    room_for,
                    ..Watch::default()
                },
            );
            runs += 1;
            collections += low.collections - free.collections;
            // A registry or a weak reference shows when a collection was.
            if !["WeakRef", "FinalizationRegistry"].iter().any(|w| src.contains(w)) {
                assert_eq!((free.outcome, free.turns), (low.outcome, low.turns), "{name}");
            }
        }
        println!("{runs} runs, {collections} collections more");
        assert!(collections > 0);
    });
}

/// Where there is none the program ends with `OutOfMemory`, or never needed it, and the next one is all right.
#[test]
fn no_memory_ends_the_program_and_not_the_machine() {
    on_a_big_stack(|| {
        let (mut runs, mut ended) = (0u32, 0u32);
        let places = if all() { 24 } else { 5 };
        for (name, src) in cases(37) {
            let program = Program::parse(&src).unwrap_or_default();
            if !program.steps.iter().all(|s| matches!(s, Step::Script(_))) {
                continue;
            }
            let run_with = |none_at: (u64, u64)| {
                let enough = memory(Room::Plenty, (NEVER, 0)).unwrap();
                let mut vm = Vm::new(Budget::with_memory(NEVER, LIMITS.memory, enough)).unwrap();
                memory(Room::Plenty, none_at);
                vm.heap.budget.begin(20 * small(), NEVER);
                let outcome = scripts(&mut vm, &program);
                (vm, outcome, NEEDS.get())
            };
            let (_, free, needs) = run_with((NEVER, 0));
            for at in (1..=needs).step_by((needs / places).max(1) as usize) {
                for n in [1, NEVER] {
                    let (mut vm, outcome, _) = run_with((at, n));
                    runs += 1;
                    let short = outcome == Outcome::Trap(Trap::OutOfMemory);
                    ended += u32::from(short);
                    if n == 1 {
                        // A retry may have found some, at the price of a collection.
                        let same = std::mem::discriminant(&outcome) == std::mem::discriminant(&free);
                        assert!(short || same, "{name} at {at}: {outcome:?}, not {free:?}");
                    }
                    vm.heap.verify().unwrap_or_else(|e| panic!("{name} at {at}: {e}"));
                    memory(Room::Plenty, (NEVER, 0));
                    vm.set_gate(gate(1, NEVER));
                    vm.start_program(LIMITS.memory, 32 << 10, true);
                    assert_eq!(ASKED.get(), 0, "what comes between two programs is not asked about");
                    vm.heap.budget.begin(NEVER, NEVER);
                    let next = vm.run_source("var zz = 0; for (var qq = 0; qq < 9; qq++) zz += [qq].length; zz");
                    assert!(!matches!(next, Outcome::Trap(_)), "after {name} at {at}: {next:?}");
                }
            }
        }
        println!("{runs} runs, {ended} ended for want of memory");
        assert!(ended > runs / 20);
    });
}

/// Globals can fill all the memory there is. The next program can still let go of them, with or without a gate, a
/// host's own memory or a limit on turns, and then there is room again.
#[test]
fn a_program_can_let_go_of_what_fills_the_memory() {
    const LIMIT: u64 = 2 << 20;
    const GRACE: u64 = 32 << 10;
    for hosted in [false, true] {
        let room_for = memory(Room::Plenty, (NEVER, 0)).unwrap();
        let mut vm = Vm::new(if hosted {
            Budget::with_memory(NEVER, LIMIT, room_for)
        } else {
            Budget::new(NEVER, LIMIT)
        })
        .unwrap();
        if hosted {
            vm.set_gate(gate(1000, NEVER));
        }
        let mut next = |src: &str, is_short: bool| {
            vm.start_program(LIMIT - GRACE, GRACE, is_short);
            vm.heap.budget.begin(20 * small(), NEVER);
            let outcome = vm.run_source(src);
            assert!(vm.heap.budget.total_used() <= LIMIT);
            outcome
        };
        let full = Outcome::Trap(Trap::OutOfMemory);
        for round in 0..3 {
            let fill = "var keep = []; for (;;) keep.push([keep.length])";
            assert_eq!(next(fill, round > 0), full, "{hosted}");
            // Small programs that let go of nothing live in the grace, one after the other.
            for _ in 0..20 {
                assert_eq!(
                    next("var s = keep.length > 0; [s, 1].length", true),
                    value(2),
                    "{hosted}"
                );
            }
            assert_eq!(next("keep = 0", true), value(0), "{hosted}, {round}");
            let work = "(function () { var a = []; while (a.length < 3000) a.push([a.length]); return a.length })()";
            assert_eq!(next(work, false), value(3000), "{hosted}, {round}");
        }
    }
}
