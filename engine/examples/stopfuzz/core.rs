//! What `stopfuzz` and `tests/stops.rs` do with a program: stop it in one of many ways, go on with the machine, and look
//! for what is left.
use fabric_engine::budget::{Budget, Gate, Question, Room};
use fabric_engine::lang::Outcome;
use fabric_engine::vm::steps::{Program, Step};
use fabric_engine::vm::Vm;
use std::cell::Cell;
use std::collections::BTreeMap;

/// What is run after a stop: it has to give what it gives on a new machine.
pub const PROBES: &[&str] = &[
    "1 + 1",
    "(function () { let n = 0; function d() { n++; d() } try { d() } catch (e) { return e.name + n } })()",
    "(function () { let n = 0; function d() { n++; [1].map(d) } try { d() } catch (e) { return e.name + n } })()",
    "(function () { let p = {}; for (let i = 0; i < 1000; i++) p = new Proxy(p, {}); try { return p.x } catch (e) { return e.name } })()",
    "(function () { function* g() { try { yield 1; yield* [2, 3] } finally { yield 4 } } return [...g()].join() })()",
    "(function () { function* g(n) { if (n) yield* g(n - 1); yield n } let s = 0; for (const x of g(50)) s += x; return s })()",
    "(function () { class A { constructor() { this.t = new.target.name } } class B extends A { #p = 5; get p() { return this.#p } } const b = new B; return b.t + b.p })()",
    "(function () { function F() { return new.target === undefined } return F() })()",
    "(function () { return Reflect.construct(Array, [3], Map) instanceof Map })()",
    "var probeLog = []; (async () => { for await (const x of (async function* () { yield 1; await 0; yield 2 })()) probeLog.push(x); probeLog.push('end') })(); 0",
    "probeLog.join()",
    "var probeAll = []; Promise.allSettled([1, Promise.reject(2), new Promise(r => r(3))]).then(v => probeAll.push(JSON.stringify(v))); Promise.any([Promise.reject(1)]).catch(e => probeAll.push(e.name)); 0",
    "probeAll.join()",
    "JSON.stringify({ a: [1, { b: 'x' }], c: null }, null, 1)",
    "JSON.stringify(JSON.parse('{\"a\":[1,2,{\"b\":\"\\\\u0041\"}],\"d\":1e3}', (k, v) => typeof v === 'number' ? v + 1 : v))",
    "'a1b22c333'.replace(/([a-z])(\\d+)/g, (m, a, b) => b + a) + /(?<y>\\d{4})/.exec('in 1999').groups.y",
    "[5, 3, 9, 1, 7].sort((a, b) => a - b).join() + [...'hello'].toSorted().join('')",
    "(function () { const m = new Map([[1, 2], ['a', 'b']]); m.delete(1); m.set({}, 3); return m.size + [...m.values()].join() })()",
    "(function () { const t = new Uint8Array([3, 1, 2]); t.sort(); return t.join() + new Float64Array(2).length + new DataView(t.buffer).getUint16(0) })()",
    "(function () { const w = new WeakMap, k = {}; w.set(k, 1); return w.get(k) + String(new WeakRef(k).deref() === k) })()",
    "(function () { return [1, 2, 3, 4].values().map(x => x * 2).filter(x => x > 2).take(2).toArray().join() })()",
    "(function () { var a = 1; return eval('var b = a + 1; b') + new Function('x', 'return x * 2')(4) })()",
    "(function () { const t = (s, ...v) => s.raw.join('|') + v.join(); return t`a${1}b${2}` })()",
    "(2n ** 100n).toString() + new Date(0).toISOString() + (0.1 + 0.2)",
    "(function () { const { a, ...r } = { a: 1, b: 2, c: 3 }; const [x, , ...y] = [1, 2, 3, 4]; return a + JSON.stringify(r) + x + y })()",
    "(function () { l: for (let i = 0; i < 3; i++) { try { continue l } finally { if (i == 1) break l } } return 'ok' })()",
    "(function () { using r = { [Symbol.dispose]() { probeLog.push('d') } }; return probeLog.length })()",
    "(function () { const s = new DisposableStack; s.defer(() => probeAll.push('z')); s.dispose(); return s.disposed + probeAll.at(-1) })()",
    "var probeFrom; Array.fromAsync([1, Promise.resolve(2)]).then(v => probeFrom = v.join()); 0",
    "probeFrom",
    "Symbol.for('probe') === Symbol.for('probe') && Symbol.keyFor(Symbol.for('probe'))",
    "'x'.repeat(5000).split('').length + encodeURIComponent('\\u00e9')",
    "eval('(function () { let ' + Array.from({ length: 300 }, (_, i) => 'v' + i + ' = ' + i).join() + '; return v299 })()')",
    "null.x",
    "throw new TypeError('t')",
    "Object.keys({ b: 1, a: 2, 1: 3 }).join() + Object.entries([7]).join()",
    "(function () { const o = { toString() { return 'k' } }; return ({ k: 1 })[o] + `${o}` })()",
];

/// Keeps what every built-in object is, for `RESTORE`: a program that is cut off while it has changed one of them for
/// a moment leaves it so, as it should, but the probes are not about that.
const SAVE: &str = "var restoreBuiltins = (() => {
    const { ownKeys, getOwnPropertyDescriptor: get, defineProperty: set, deleteProperty: del, apply,
        getPrototypeOf, setPrototypeOf } = Reflect;
    const seen = new Set(), all = [];
    const visit = (o) => {
        if (o === null || (typeof o !== 'object' && typeof o !== 'function') || seen.has(o)) return;
        seen.add(o);
        const keys = ownKeys(o), ds = [];
        for (let i = 0; i < keys.length; i++) {
            const d = get(o, keys[i]);
            ds.push({ __proto__: null, ...d });
            visit(d.value); visit(d.get); visit(d.set);
        }
        const has = { __proto__: null };
        for (let i = 0; i < keys.length; i++) has[keys[i]] = 1;
        all.push([o, keys, ds, has, getPrototypeOf(o)]);
        visit(getPrototypeOf(o));
    };
    visit(globalThis);
    visit(getPrototypeOf(function* () {})); visit(getPrototypeOf(async function () {}));
    visit(getPrototypeOf(async function* () {})); visit(getPrototypeOf([].values()));
    visit(getPrototypeOf([].values().map(String))); visit(getPrototypeOf(new Map().values()));
    visit(getPrototypeOf(new Set().values())); visit(getPrototypeOf('a'.matchAll(/a/g)));
    visit(getPrototypeOf(''[Symbol.iterator]())); visit(getPrototypeOf(Iterator.from({ next() {} })));
    return () => {
        for (let i = 0; i < all.length; i++) {
            const o = all[i][0], keys = all[i][1], ds = all[i][2], has = all[i][3];
            const now = ownKeys(o);
            for (let j = 0; j < now.length; j++) if (!has[now[j]] && o !== globalThis) del(o, now[j]);
            for (let j = 0; j < keys.length; j++) set(o, keys[j], ds[j]);
            setPrototypeOf(o, all[i][4]);
        }
    };
})(); 0";
const RESTORE: &str = "restoreBuiltins(); 0";

pub struct Rng(pub u64);
impl Rng {
    pub fn named(name: &str) -> Rng {
        Rng(name
            .bytes()
            .fold(0x9e37_79b9, |h: u64, b| h.wrapping_mul(31) + u64::from(b)))
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

pub const LARGE: u64 = 256 << 20;
pub const ENOUGH: u64 = 200_000_000;
const PROBE_FUEL: u64 = 20_000_000;

/// What ends a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stop {
    /// So much fuel.
    Fuel(u64),
    /// So many bytes more than are in use.
    Memory(u64),
    /// The host says so at the question of this number. It is asked every so much fuel.
    Host { every: u64, at: u64 },
    /// The machine has no memory at the question of this number, and so many after it.
    Room { at: u64, times: u64 },
    /// The request of this number to count bytes is refused, and so many after it. Only in builds with debug assertions.
    Counted { after: u64, times: u64 },
    /// The same for storage.
    Real { after: u64, times: u64 },
}

impl Stop {
    fn kind(self) -> &'static str {
        match self {
            Stop::Fuel(_) => "fuel",
            Stop::Memory(_) => "memory",
            Stop::Host { .. } => "host",
            Stop::Room { .. } => "no room",
            Stop::Counted { .. } => "bytes refused",
            Stop::Real { .. } => "storage refused",
        }
    }
}

thread_local! {
    static QUESTIONS: Cell<u64> = const { Cell::new(0) };
    static STOP_AT: Cell<u64> = const { Cell::new(u64::MAX) };
    static NEEDS: Cell<u64> = const { Cell::new(0) };
    static NONE_AT: Cell<(u64, u64)> = const { Cell::new((u64::MAX, 0)) };
}

fn should_stop(_: &Question) -> bool {
    QUESTIONS.set(QUESTIONS.get() + 1);
    assert!(QUESTIONS.get() <= STOP_AT.get(), "asked again after a stop");
    QUESTIONS.get() == STOP_AT.get()
}

fn room_for(_: usize) -> Room {
    NEEDS.set(NEEDS.get() + 1);
    let (from, n) = NONE_AT.get();
    match NEEDS.get().checked_sub(from) {
        Some(k) if k < n => Room::None,
        _ => Room::Plenty,
    }
}

/// Let `stop` happen from now on. Fuel and the limit are the caller's to set.
fn arm(vm: &mut Vm, stop: Stop) {
    QUESTIONS.set(0);
    NEEDS.set(0);
    match stop {
        Stop::Fuel(_) | Stop::Memory(_) => {}
        Stop::Host { every, at } => {
            STOP_AT.set(at);
            vm.set_gate(Some(Gate {
                should_stop,
                id: 1,
                every,
            }));
        }
        Stop::Room { at, times } => NONE_AT.set((at, times)),
        #[cfg(debug_assertions)]
        Stop::Counted { after, times } => fabric_engine::budget::refuse::counted_after(after, times),
        #[cfg(debug_assertions)]
        Stop::Real { after, times } => fabric_engine::budget::refuse::real_after(after, times),
        #[cfg(not(debug_assertions))]
        _ => {}
    }
}

/// Take `arm` back.
fn disarm(vm: &mut Vm) {
    vm.set_gate(None);
    calm();
}

fn calm() {
    STOP_AT.set(u64::MAX);
    NONE_AT.set((u64::MAX, 0));
    #[cfg(debug_assertions)]
    {
        fabric_engine::budget::refuse::counted_after(0, 0);
        fabric_engine::budget::refuse::real_after(0, 0);
    }
}

/// Requests to count bytes, and for storage, since `calm`.
fn asked() -> (u64, u64) {
    #[cfg(debug_assertions)]
    return fabric_engine::budget::refuse::asked();
    #[cfg(not(debug_assertions))]
    (0, 0)
}

pub fn machine(p: &Program, memory: u64) -> Option<Vm> {
    calm();
    let mut vm = Vm::new(Budget::with_memory(u64::MAX, memory, room_for)).ok()?;
    vm.keep_going();
    vm.set_modules(p.modules.clone()).ok()?;
    match vm.run_source(SAVE) {
        Outcome::Ok { .. } => {}
        o => panic!("{o:?}"),
    }
    // Without garbage that a program could use up first.
    vm.recover();
    Some(vm)
}

pub fn step(vm: &mut Vm, s: &Step) -> Outcome {
    match s {
        Step::Script(s) => vm.run_source(s),
        Step::Module(k) => vm.run_module(k),
    }
}

pub fn stopped(o: &Outcome) -> bool {
    matches!(o, Outcome::Trap(_) | Outcome::Unsupported { .. })
}

/// The next program may take `memory` bytes in all and spend `fuel`.
pub fn begin(vm: &mut Vm, memory: u64, fuel: u64) {
    vm.start_program(memory, 0, false);
    vm.heap.budget.begin(fuel, u64::MAX);
}

pub fn probe(vm: &mut Vm) -> Vec<String> {
    let run = |p: &&str| {
        begin(vm, LARGE, PROBE_FUEL);
        let o = vm.run_source(p);
        if stopped(&o) {
            vm.recover();
        }
        format!("{o:?}")
    };
    std::iter::once(&RESTORE).chain(PROBES).map(run).collect()
}

/// What a new machine says to the probes.
pub fn fresh() -> Vec<String> {
    probe(&mut machine(&Program::default(), LARGE).expect("a machine"))
}

#[derive(Default)]
pub struct Tally {
    /// Runs, stops, stops before anything ran (in the compiler), and stops that cut jobs, for each kind of stop.
    pub kinds: BTreeMap<String, [u64; 4]>,
    pub jobs_cut: u64,
    pub faults: BTreeMap<String, (u64, String)>,
    /// What there was for `recover` to do.
    pub left: BTreeMap<String, u64>,
}

impl Tally {
    pub fn fault(&mut self, what: String, at: String) {
        let e = self.faults.entry(what).or_insert((0, at));
        e.0 += 1;
    }

    pub fn print(&self) {
        for (kind, [runs, stops, early, in_jobs]) in &self.kinds {
            println!("{kind}: {runs} runs, {stops} stops, {early} of them in the compiler, {in_jobs} with jobs cut");
        }
        println!("{} jobs cut", self.jobs_cut);
        for (what, n) in &self.left {
            println!("after {n} stops:{}{what}", if what.starts_with(' ') { "" } else { " " });
        }
        for (what, (n, first)) in &self.faults {
            println!("{n} x {what}\n    {first}");
        }
    }
}

/// Without the numbers, so that the same fault is one.
fn plain(s: &str) -> String {
    s.chars().filter(|c| !c.is_ascii_digit()).collect()
}

/// Run `s` until `stop` ends it, and go on with the machine. What stops it for want of real memory can do so in `recover`
/// as well, if `hard`: whatever is refused there, the machine is at rest after it.
pub fn stop_step(vm: &mut Vm, s: &Step, stop: Stop, hard: bool, at: &str, kind: &str, t: &mut Tally) -> Outcome {
    let memory = match stop {
        Stop::Memory(bytes) => vm.heap.budget.total_used().saturating_add(bytes).min(LARGE),
        _ => LARGE,
    };
    begin(vm, memory, if let Stop::Fuel(n) = stop { n } else { ENOUGH });
    arm(vm, stop);
    let o = step(vm, s);
    if !hard {
        disarm(vm);
    }
    let count = t.kinds.entry(kind.to_string()).or_default();
    count[0] += 1;
    if stopped(&o) {
        let cut = vm.jobs_cut() as u64;
        count[1] += 1;
        count[2] += u64::from(!vm.needs_recovery());
        count[3] += u64::from(cut > 0);
        t.jobs_cut += cut;
        for what in vm.left_over() {
            *t.left.entry(plain(&what)).or_default() += 1;
        }
        vm.recover();
    }
    disarm(vm);
    if hard {
        // The collection may have found no memory. Then what is garbage waits for the next program.
        vm.start_program(LARGE, 0, true);
    }
    if let Err(e) = vm.check_at_rest() {
        t.fault(plain(&e), format!("{at}: {o:?}: {e}"));
    }
    o
}

/// The step `n` of a program is stopped, with a collection at every point where one may come if `stress`.
pub fn stopped_run(p: &Program, name: &str, (n, stop): (usize, Stop), mode: u64, usual: &[String], t: &mut Tally) {
    let Some(mut vm) = machine(p, LARGE) else { return };
    let (hard, stress) = (mode & 1 != 0, mode & 2 != 0);
    let at = format!("{name} step {n} {stop:?} mode {mode}");
    let kind = format!("{}{}", stop.kind(), if stress { ", collecting" } else { "" });
    for (i, s) in p.steps.iter().enumerate() {
        if i == n {
            if stress {
                vm.heap.stress_gc();
            }
            stop_step(&mut vm, s, stop, hard, &at, &kind, t);
        } else {
            begin(&mut vm, LARGE, ENOUGH);
            if stopped(&step(&mut vm, s)) {
                vm.recover();
            }
            if let Err(e) = vm.check_at_rest() {
                t.fault(plain(&e), format!("{at}: step {i}: {e}"));
            }
        }
        if stress && i == n {
            // The probes and the other steps would take too long.
            begin(&mut vm, LARGE, ENOUGH);
            let got = format!("{:?}", vm.run_source(PROBES[0]));
            if got != "Ok { value: \"2\" }" {
                t.fault("collecting".into(), format!("{at}: {got}"));
            }
            return;
        }
    }
    for (i, got) in probe(&mut vm).into_iter().enumerate() {
        if !usual[i].is_empty() && got != usual[i] {
            t.fault(format!("{name} probe {i}"), format!("{at}: {got}, not {}", usual[i]));
        }
    }
    if let Err(e) = vm.check_at_rest() {
        t.fault("after the probes".into(), format!("{at}: {e}"));
    }
}

/// Some whole lines of a program, from one of its scripts.
pub fn cut(p: &Program, rng: &mut Rng) -> Program {
    let mut out = p.clone();
    let n = rng.below(out.steps.len() as u64) as usize;
    if let Some(Step::Script(s)) = out.steps.get_mut(n) {
        let lines: Vec<&str> = s.lines().collect();
        let from = rng.below(lines.len() as u64) as usize;
        let len = 1 + rng.below((lines.len() - from) as u64) as usize;
        *s = lines[from..from + len].join("\n");
    }
    out
}

/// What a step takes when nothing stops it.
struct Takes {
    fuel: u64,
    memory: u64,
    /// Requests that can be refused, see `Stop`.
    needs: u64,
    counted: u64,
    real: u64,
}

/// Stop a program in `rounds` places in each of the ways.
pub fn fuzz(p: &Program, name: &str, rounds: u64, fresh: &[String], rng: &mut Rng, t: &mut Tally) {
    // The whole program, and what it changes for the probes.
    let Some(mut vm) = machine(p, LARGE) else { return };
    let (mut takes, mut any) = (Vec::new(), false);
    for s in &p.steps {
        begin(&mut vm, LARGE, ENOUGH);
        calm();
        NEEDS.set(0);
        let (peak, fuel, before) = (
            vm.heap.budget.mem_peak(),
            vm.heap.budget.fuel_used(),
            vm.heap.budget.total_used(),
        );
        let o = step(&mut vm, s);
        any |= !matches!(o, Outcome::SyntaxError { .. });
        let (counted, real) = asked();
        let b = &vm.heap.budget;
        // The peak is that of all steps so far.
        let top = if b.mem_peak() > peak {
            b.mem_peak()
        } else {
            b.total_used()
        };
        takes.push(Takes {
            fuel: (b.fuel_used() - fuel).min(ENOUGH),
            memory: top.saturating_sub(before),
            needs: NEEDS.get(),
            counted,
            real,
        });
        if stopped(&o) {
            vm.recover();
        }
        calm();
        if let Err(e) = vm.check_at_rest() {
            t.fault("whole program".into(), format!("{name}: {o:?}: {e}"));
        }
    }
    if !any {
        return;
    }
    let after = probe(&mut vm);
    let usual: Vec<String> = fresh
        .iter()
        .zip(after)
        .map(|(f, a)| if *f == a { a } else { String::new() })
        .collect();
    for i in 0..rounds {
        let n = rng.below(takes.len() as u64) as usize;
        let Takes {
            fuel,
            memory,
            needs,
            counted,
            real,
        } = takes[n];
        let mut some = |all: u64| {
            // Something short is stopped everywhere.
            if all <= rounds {
                return i % (all + 1);
            }
            match rng.below(3) {
                0 => rng.below(all),
                // The jobs are at the end.
                1 => all - rng.below(all / 8 + 1),
                _ => all - rng.below(all) / (1 + rng.below(64)),
            }
        };
        let mut stops = vec![Stop::Fuel(some(fuel)), Stop::Memory(some(memory))];
        let every = [1, 7, 100, 1000, Gate::EVERY][(i % 5) as usize];
        stops.push(Stop::Host {
            every,
            // Most charges are more than one, and each asks once at most.
            at: 1 + some(fuel / (2 * every + 6)),
        });
        let times = [1, 3, u64::MAX][(i % 3) as usize];
        stops.push(Stop::Room {
            at: 1 + some(needs),
            times,
        });
        if cfg!(debug_assertions) {
            stops.push(Stop::Counted {
                after: some(counted),
                times,
            });
            stops.push(Stop::Real {
                after: some(real),
                times,
            });
        }
        for (k, stop) in stops.into_iter().enumerate() {
            let hard = u64::from(rng.below(2) == 0);
            stopped_run(p, name, (n, stop), hard, &usual, t);
            // That takes long, so not for all.
            if fuel < 30_000 && (i + k as u64).is_multiple_of(4) {
                stopped_run(p, name, (n, stop), hard | 2, &usual, t);
            }
        }
    }
}

/// The programs of a file, which are apart by lines of `//// name`.
pub fn cases(text: &str) -> Vec<String> {
    let mut cases = vec![String::new()];
    for line in text.lines() {
        if line.starts_with("//// ") {
            cases.push(String::new());
        }
        let case = cases.last_mut().unwrap();
        case.push_str(line);
        case.push('\n');
    }
    cases.retain(|c| !c.trim().is_empty());
    cases
}
