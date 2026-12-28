//! A session with a host that is not there: what scripts and the host see of each other, what is counted, and
//! what a host may do from inside a function that a script called. The texts of values are compared with the
//! shipped module elsewhere (`examples/hostrun.rs` drives both with the same commands).

use fabric_engine::budget::{Gate, Question};
use fabric_engine::session::{Kind, Options, Sessions, State, MAX_JOBS};
use fabric_engine::vm::host::Host;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// What the host was asked for.
#[derive(Clone, Debug, PartialEq)]
enum Ask {
    Call(u32, String, String),
    Sync(String, String),
    Print(String),
    Now,
    Interrupt,
}

type Act = dyn Fn(&Sessions, u32, &Ask);

struct Fake {
    id: u32,
    world: Weak<World>,
}

thread_local! {
    /// The world of the test, for the gate.
    static WORLD: RefCell<Weak<World>> = RefCell::default();
}

fn should_stop(q: &Question) -> bool {
    let Some(world) = WORLD.with_borrow(Weak::upgrade) else {
        return false;
    };
    world.sessions.should_stop(q, || {
        world.asked(q.id, Ask::Interrupt);
        world.stop.get()
    })
}

struct World {
    sessions: Sessions,
    log: RefCell<Vec<String>>,
    /// Runs inside every host function.
    act: RefCell<Rc<Act>>,
    stop: Cell<bool>,
    now: Cell<f64>,
}

impl World {
    fn asked(&self, id: u32, ask: Ask) {
        let line = match &ask {
            Ask::Call(id, reference, args) => format!("call {id} {reference} {args}"),
            Ask::Sync(op, arg) => format!("sync {op} {arg}"),
            Ask::Print(line) => format!("print {line}"),
            Ask::Now | Ask::Interrupt => String::new(),
        };
        if !line.is_empty() {
            self.log.borrow_mut().push(line);
        }
        let act = self.act.borrow().clone();
        act(&self.sessions, id, &ask);
    }
}

impl Fake {
    fn asked(&self, ask: Ask) {
        if let Some(world) = self.world.upgrade() {
            world.asked(self.id, ask);
        }
    }
}

impl Host for Fake {
    fn call(&mut self, promise: u32, reference: &str, args_json: &str) {
        self.asked(Ask::Call(promise, reference.to_string(), args_json.to_string()));
    }

    fn sync(&mut self, op: &str, arg: &str, out: &mut [u8]) -> i32 {
        if op == "grow" {
            // More than there is room for, and then a claim to have written it all.
            out.fill(b'g');
            return if out.is_empty() { 3 } else { 10 };
        }
        if op == "sorry" {
            return if out.is_empty() { 3 } else { -1 };
        }
        if op == "none" {
            return -5;
        }
        let answer = match op.strip_prefix("big:") {
            Some(n) => "x".repeat(n.parse().expect("a number")),
            None => format!("ok:{op}"),
        };
        if out.is_empty() {
            return answer.len() as i32;
        }
        self.asked(Ask::Sync(op.to_string(), arg.to_string()));
        out.copy_from_slice(answer.as_bytes());
        answer.len() as i32
    }

    fn print(&mut self, line: &str) {
        self.asked(Ask::Print(line.to_string()));
    }

    fn now_us(&mut self) -> f64 {
        self.asked(Ask::Now);
        self.world.upgrade().map_or(0.0, |w| w.now.get())
    }
}

/// A host that does nothing.
struct Mute;

impl Host for Mute {
    fn call(&mut self, _: u32, _: &str, _: &str) {}
    fn sync(&mut self, _: &str, _: &str, _: &mut [u8]) -> i32 {
        0
    }
    fn print(&mut self, _: &str) {}
    fn now_us(&mut self) -> f64 {
        0.0
    }
}

/// How many limits are left out for one that is tried: a debug build is slow.
const SPARSE: usize = if cfg!(debug_assertions) { 5 } else { 1 };
const PLENTY: (u64, u64) = (u64::MAX, 64 << 20);

impl World {
    fn new() -> Rc<World> {
        let world = Rc::new(World {
            sessions: Sessions::default(),
            log: RefCell::default(),
            act: RefCell::new(Rc::new(|_, _, _| {})),
            stop: Cell::new(false),
            now: Cell::new(0.0),
        });
        WORLD.set(Rc::downgrade(&world));
        world
    }

    fn session(self: &Rc<World>, (fuel, memory): (u64, u64), stress: bool) -> u32 {
        let world = Rc::downgrade(self);
        let options = Options {
            fuel,
            memory,
            gate: Some(Gate {
                should_stop,
                id: 0,
                every: Gate::EVERY,
            }),
            stress_gc: stress,
            ..Options::default()
        };
        self.sessions.open(|id| Box::new(Fake { id, world }), options)
    }

    fn check(&self, id: u32) {
        let checked = self.sessions.look(id, |s| s.check());
        checked.expect("a session").expect("counted");
    }

    fn act(&self, act: impl Fn(&Sessions, u32, &Ask) + 'static) {
        *self.act.borrow_mut() = Rc::new(act);
    }

    fn told(&self, id: u32) -> String {
        self.sessions.result(id, |kind, text| {
            format!("{}{}", ["", "= ", "! "][kind as usize], String::from_utf8_lossy(text))
        })
    }

    /// Run a program, and poll it once if it waits.
    fn run(&self, id: u32, source: &str) -> String {
        if self.sessions.eval(id, source.as_bytes(), b"t.js") == State::Pending {
            self.sessions.poll(id);
        }
        self.check(id);
        self.told(id)
    }

    fn poll(&self, id: u32) -> String {
        let state = self.sessions.poll(id);
        self.check(id);
        format!("{} {}", state as i32, self.told(id))
    }

    fn settle(&self, id: u32, promise: u32, kind: i32, payload: &str) {
        assert!(self.sessions.settle(id, promise, kind, payload.as_bytes(), b""));
        self.check(id);
    }

    fn take_log(&self) -> Vec<String> {
        self.log.take()
    }
}

/// Debug builds take far more of the stack than the engine counts.
fn on_big_stack(f: impl FnOnce() + Send + 'static) {
    let t = std::thread::Builder::new().stack_size(256 << 20).spawn(f);
    if let Err(e) = t.expect("a thread").join() {
        std::panic::resume_unwind(e);
    }
}

/// Run `f` with and without a collection at every step.
fn both(f: impl Fn(Rc<World>, u32) + Send + 'static) {
    on_big_stack(move || {
        for stress in [false, true] {
            let w = World::new();
            let id = w.session(PLENTY, stress);
            assert_eq!(id, 1);
            f(w, id);
        }
    });
}

mod stops;

#[test]
fn the_host_is_called_with_text() {
    both(|w, id| {
        assert_eq!(w.run(id, "hostSync('op', 5) + '/' + hostSync()"), "= \"ok:op/ok:\"");
        assert_eq!(w.run(id, "print('a', 1, {b: [2]}, undefined, null, 3n, () => 1)"), "");
        assert_eq!(
            w.run(id, "hostCall('r', {a: 1}); hostCall('r'); hostCall(null, undefined); 1"),
            "= 1"
        );
        assert_eq!(
            w.take_log(),
            [
                "sync op 5",
                "sync  ",
                "print a 1 {\"b\":[2]} undefined null 3 () => 1",
                "call 0 r {\"a\":1}",
                "call 1 r {}",
                "call 2 null {}",
            ]
        );
    });
}

#[test]
fn an_answer_of_another_length_than_promised() {
    both(|w, id| {
        assert_eq!(w.run(id, "hostSync('grow')"), "= \"ggg\"");
        assert_eq!(w.run(id, "hostSync('sorry')"), "= \"\"");
        assert_eq!(w.run(id, "hostSync('none')"), "= \"\"");
        assert_eq!(w.run(id, "hostSync('big:100000').length"), "= 100000");
    });
}

#[test]
fn a_pending_program_waits_for_the_host() {
    both(|w, id| {
        assert_eq!(
            w.run(id, "(async () => (await hostCall('a')).x + (await hostCall('b')))()"),
            ""
        );
        assert_eq!(w.poll(id), "0 ");
        w.settle(id, 0, 1, "{\"x\": 1}");
        assert_eq!(w.poll(id), "0 ");
        w.settle(id, 7, 1, "0");
        w.settle(id, 0, 1, "0");
        w.settle(id, 1, 1, "2");
        assert_eq!(w.poll(id), "1 = 3");
        assert_eq!(w.poll(id), "1 = 3");
        // The numbers go on, over programs and failures.
        w.run(id, "hostCall('c').catch(e => e.message)");
        w.settle(id, 2, 2, "no");
        assert_eq!(w.poll(id), "1 = \"no\"");
        assert_eq!(w.take_log(), ["call 0 a {}", "call 1 b {}", "call 2 c {}"]);
    });
}

#[test]
fn jobs_run_after_a_program_and_not_before_a_poll() {
    both(|w, id| {
        assert_eq!(
            w.run(id, "var l = []; Promise.resolve().then(() => l.push(1)); l.push(0); l"),
            "= [0]"
        );
        assert_eq!(w.run(id, "l"), "= [0,1]");
        assert_eq!(
            w.sessions
                .eval(id, b"Promise.resolve().then(() => l.push(2)); Promise.resolve(l)", b""),
            State::Pending
        );
        // Not polled: the next program sees what was before the jobs.
        assert_eq!(w.run(id, "l"), "= [0,1]");
        assert_eq!(w.run(id, "l"), "= [0,1,2]");
        // The error of a job is nobody's, and a program that fails runs its jobs.
        assert_eq!(w.run(id, "Promise.resolve().then(() => { throw 1 }); 5"), "= 5");
        assert_eq!(w.run(id, "Promise.resolve().then(() => l.push(3)); throw 'x'"), "! x");
        assert_eq!(w.run(id, "l"), "= [0,1,2,3]");
        assert_eq!(w.sessions.eval_now(id, b"Promise.resolve(1)", b""), State::Ok);
        assert_eq!(w.told(id), "= {}");
    });
}

#[test]
fn there_is_an_end_to_jobs() {
    on_big_stack(|| {
        for (jobs, want) in [
            (MAX_JOBS - 1, "= 1"),
            (MAX_JOBS, "! interrupted"),
            (MAX_JOBS + 9, "! interrupted"),
        ] {
            let w = World::new();
            let id = w.session(PLENTY, false);
            let source = format!(
                "var n = 0; function more() {{ if (++n < {jobs}) Promise.resolve().then(more) }}
                 Promise.resolve().then(more); 1"
            );
            assert_eq!(w.run(id, &source), want);
            assert_eq!(w.run(id, "2"), "= 2");
        }
    });
}

#[test]
fn a_host_that_says_stop_is_obeyed_between_jobs() {
    both(|w, id| {
        w.act(|_, _, _| {});
        w.stop.set(true);
        assert_eq!(
            w.run(id, "Promise.resolve().then(() => print('no')); 1"),
            "! interrupted"
        );
        w.stop.set(false);
        assert_eq!(w.run(id, "2"), "= 2");
        assert!(w.take_log().is_empty());
    });
}

/// Programs that do what they can to be in the way of the natives.
const HOSTILE: &[&str] = &[
    "hostCall({toString() { hostCall('in'); return 'out' + 'er' }}, {toJSON() { hostCall('json'); return ['v' + 1] }}); 1",
    "print({toJSON() { print('in' + 1); return {a: 'o' + 'ut'} }}, 'x' + 1, {toJSON() { throw 1 }, toString() { return 's' + 2 }})",
    "hostSync({toString() { return hostSync('a' + 1) }}, {toString() { return hostSync('b' + 2) }})",
    "hostCall(new Proxy({}, {get(t, k) { return k == 'toString' ? () => 'p' + 1 : undefined }}), new Proxy({a: 1}, {ownKeys() { print('k'); return ['a', 'b'] }, getOwnPropertyDescriptor() { return {value: 2, enumerable: true, configurable: true} }, get(t, k) { return 'g' + String(k) }})); 1",
    "var c = {}; c.c = c; try { hostCall('a' + 1, c) } catch (e) { e.message.length > 5 }",
    "delete globalThis.Promise; hostCall('p') instanceof Object",
    "Object.prototype.then = function (f) { f('then' + 1) }; hostCall('t')",
    "delete Object.prototype.then; var RE = Error; Error = function (m) { return {m: m + '!', s: hostSync('e' + 1)} }; try { hostCall('a', 1n) } catch (e) { e }",
    "Error = class { constructor() { throw 8 } }; try { hostCall('a', 1n) } catch (e) { [e instanceof RE, e.message] }",
    "Error = 5; try { hostCall('a', 1n) } catch (e) { e instanceof RE }",
    "Object.defineProperty(globalThis, 'Error', {get() { hostCall('get' + 1); return RE }, configurable: true}); try { hostCall('a', 1n) } catch (e) { e instanceof RE }",
    "throw {get stack() { print('s'); return 'st' + 1 }, toString() { print('t'); return 'text' + 2 }}",
    "throw {get stack() { throw 1 }, toString() { throw 2 }}",
    "({toJSON() { hostCall('result'); return {r: 'e' + 's'} }})",
    "Object.defineProperty(RE.prototype, 'stack', {get() { return hostSync('st' + 1) }}); null.x",
    "var P = hostCall('x').constructor; P.prototype.then = function () { throw 'no then' }; hostCall('y')",
    "Object.defineProperty(P.prototype, 'constructor', {get() { throw 'no constructor' }}); hostCall('y')",
    "print.call(null, ...Array(50).fill('ab' + 1)); hostSync.apply(hostCall, ['q' + 1, 'w' + 1])",
    "print('\\ud800' + 'x', '\\u{1f600}', 'caf\\u00e9'); hostSync('\\udc00')",
];

/// Settle every promise as it is made, each in another way.
fn answer_at_once(w: &World) {
    w.act(|s, id, ask| {
        if let Ask::Call(promise, ..) = ask {
            let (kind, payload) = [
                (1, "{\"a\":[\"x\",{}]}"),
                (2, "sorry"),
                (3, "with a cause"),
                (1, "{"),
                (0, ""),
                (9, ""),
            ][*promise as usize % 6];
            assert!(s.settle(id, *promise, kind, payload.as_bytes(), b"{\"code\":[1]}"));
        }
    });
}

/// Run all of `HOSTILE` in one session, with an answer to every call, and give everything that was seen.
/// `full` bytes are taken by two programs before: what the first leaves, and what later ones get beyond that.
fn hostile(limits: (u64, u64), full: [u64; 2], stress: bool, at_once: bool) -> Vec<String> {
    let w = World::new();
    let id = w.session(limits, stress);
    if id == 0 {
        return Vec::new();
    }
    if at_once {
        answer_at_once(&w);
    }
    let fill = |n| w.run(id, &format!("(globalThis.full ??= []).push(new ArrayBuffer({n})); 1"));
    let mut out = full.map(fill).to_vec();
    let mut settled = 0;
    for source in HOSTILE {
        out.push(w.run(id, source));
        let waiting = |w: &World| w.sessions.look(id, |s| s.vm().pending_host_calls()).expect("a session");
        // Without fuel nothing is settled.
        let first = settled;
        for promise in first..first + 9 {
            if waiting(&w) == 0 {
                break;
            }
            settled = promise + 1;
            let kind = promise as i32 % 5;
            assert!(w
                .sessions
                .settle(id, promise, kind, b"{\"a\":[\"x\",{}]}", b"{\"code\":[1]}"));
            w.check(id);
            out.push(w.poll(id));
        }
        out.append(&mut w.take_log());
    }
    out
}

#[test]
fn hostile_programs_see_no_difference_from_collections() {
    on_big_stack(|| {
        for at_once in [false, true] {
            let plain = hostile(PLENTY, [0; 2], false, at_once);
            assert!(plain.len() > HOSTILE.len() + 30, "{plain:#?}");
            assert_eq!(
                plain,
                hostile(PLENTY, [0; 2], true, at_once),
                "answers at once: {at_once}"
            );
        }
    });
}

#[test]
fn limits_inside_every_host_function() {
    // A limit may end each program anywhere. Nothing may be left uncounted, and nothing may panic.
    on_big_stack(|| {
        for at_once in [false, true] {
            let whole = hostile(PLENTY, [0; 2], false, at_once);
            // With more and more room, from what the first program just fits in.
            let met = |seen: &[String], what: &str| usize::from(seen.iter().skip(2).any(|l| l.starts_with(what)));
            let at = |full| hostile((u64::MAX, 700_000), full, false, at_once);
            let most = |of: &dyn Fn(u64) -> bool| {
                (0..10)
                    .rev()
                    .fold(0, |n, k| if of(n + (1000 << k)) { n + (1000 << k) } else { n })
            };
            let first = most(&|n| at([n, 0])[0] == "= 1");
            let second = most(&|n| at([first, n])[1] == "= 1");
            let mut ended = 0;
            for n in (0..=second).rev().step_by(211 * SPARSE) {
                let seen = at([first, n]);
                if seen == whole {
                    break;
                }
                ended += met(&seen, "! InternalError: out of memory");
            }
            assert!(
                ended * SPARSE > 50,
                "{ended} limits were met with {first} and {second} bytes taken"
            );
            let mut ended = 0;
            for fuel in (0..).step_by(37 * SPARSE) {
                let seen = hostile((fuel, 64 << 20), [0; 2], false, at_once);
                if seen == whole {
                    break;
                }
                ended += met(&seen, "! instruction budget exceeded");
            }
            assert!(ended * SPARSE > 50, "{ended} ends of the fuel");
        }
    });
}

/// One program for each thing that takes memory, each with a host that answers.
const HUNGRY: &[(&str, &str)] = &[
    ("reference", "hostCall('r'.repeat(20000)); 1"),
    ("wide reference", "hostCall('\\u4e2d'.repeat(9000)); 1"),
    ("arguments", "hostCall('r', {a: 'r'.repeat(20000)}); 1"),
    ("many calls", "for (var i = 0; i < 300; i++) hostCall('r'); 1"),
    (
        "garbage and calls",
        "for (var i = 0; i < 300; i++) hostCall('r' + i, {a: [i, 'x'.repeat(200)]}); 1",
    ),
    ("answer", "hostSync('big:30000').length"),
    ("many answers", "for (var i = 0; i < 40; i++) hostSync('big:4000'); 1"),
    ("line", "print('p'.repeat(9000), {a: 'q'.repeat(9000)}, 'p'); 1"),
    ("result", "({a: 'q'.repeat(20000)})"),
    ("error", "throw new Error('q'.repeat(20000))"),
    (
        "error of arguments",
        "try { hostCall('a', {toJSON() { throw 'q'.repeat(20000) }}) } catch (e) { e.message.length }",
    ),
];

#[test]
fn a_limit_that_is_enough_stays_so() {
    on_big_stack(|| {
        for (name, source) in HUNGRY {
            for at_once in [false, true] {
                let run = |memory: u64| -> Option<String> {
                    let w = World::new();
                    let id = w.session((u64::MAX, memory), false);
                    if at_once {
                        w.act(|s, id, ask| {
                            if let Ask::Call(promise, ..) = ask {
                                s.settle(id, *promise, 1, format!("\"{}\"", "s".repeat(500)).as_bytes(), b"");
                            }
                        });
                    }
                    if id == 0 {
                        return None;
                    }
                    let told = w.run(id, source);
                    // The session goes on after a limit, whatever it was.
                    if told == "! InternalError: out of memory" {
                        // Once the promises are settled, which are kept for the host.
                        for promise in 0..300 {
                            w.settle(id, promise, 0, "");
                        }
                        assert_eq!(w.run(id, "1 + 1"), "= 2", "{name} with {memory} bytes, then");
                        return None;
                    }
                    Some(told)
                };
                let want = run(64 << 20).expect("with plenty");
                let (mut low, mut high) = (200_000u64, 8 << 20);
                assert_eq!(run(high).as_ref(), Some(&want));
                while high - low > 64 {
                    let mid = (low + high) / 2;
                    match run(mid) {
                        Some(_) => high = mid,
                        None => low = mid,
                    }
                }
                for step in 0..150 / SPARSE as u64 {
                    let memory = high + step * 331;
                    assert_eq!(
                        run(memory).as_ref(),
                        Some(&want),
                        "{name} ({at_once}): {high} is enough, {memory} is not"
                    );
                }
            }
        }
    });
}

#[test]
fn a_million_calls_meet_a_limit() {
    on_big_stack(|| {
        // Each promise that waits is counted.
        let w = World::new();
        let id = w.session((u64::MAX, 8 << 20), false);
        assert_eq!(w.run(id, "for (;;) hostCall('x')"), "! InternalError: out of memory");
        let calls = w.log.borrow().len() as u64;
        let each = (8 << 20) / calls;
        assert!((200..320).contains(&each), "{calls} calls of {each} bytes");
        assert_eq!(w.run(id, "1 + 1"), "= 2");
        // And with an answer to each, the loops and calls: they do not count again for an answer from inside.
        let w = World::new();
        w.act(|s, id, ask| {
            if let Ask::Call(promise, ..) = ask {
                s.settle(id, *promise, 0, b"", b"");
            }
        });
        let id = w.session((u64::MAX, 8 << 20), false);
        assert!(w.sessions.set_turns(id, Some(20_000)));
        for source in [
            "for (;;) hostCall('x')",
            "(async () => { for (;;) await hostCall('x') })()",
        ] {
            w.log.take();
            assert_eq!(w.run(id, source), "! instruction budget exceeded");
            // The gate compares now and then, so there are a few more.
            let calls = w.log.borrow().len();
            assert!((4_000..20_500).contains(&calls), "{calls} calls: {source}");
        }
    });
}

#[test]
fn what_the_host_settles_inside_a_function_waits_for_its_return() {
    both(|w, id| {
        // A promise of the call itself, one of an earlier call, from every function that the host has.
        w.act(|s, id, ask| match ask {
            Ask::Call(promise, reference, _) if reference == "now" => {
                assert!(s.settle(id, *promise, 1, b"\"now\"", b""));
                assert!(s.settle(id, *promise, 1, b"\"twice\"", b""));
            }
            Ask::Sync(op, _) if op == "s" => assert!(s.settle(id, 1, 1, b"\"sync\"", b"")),
            Ask::Print(_) => assert!(s.settle(id, 2, 2, b"printed", b"")),
            Ask::Interrupt => assert!(s.settle(id, 3, 3, b"asked", b"5")),
            _ => {}
        });
        let source = "var l = [];
            hostCall('now').then(v => l.push(v));
            var a = hostCall('a').then(v => l.push(v));
            var b = hostCall('b').catch(e => l.push(e.message));
            var c = hostCall('c').catch(e => l.push(e.message, e.cause));
            print(''); hostSync('s'); l.push('end');
            Promise.all([a, b, c]).then(() => l)";
        assert_eq!(
            w.run(id, source),
            "= [\"end\",\"now\",\"printed\",\"sync\",\"asked\",5]"
        );
    });
}

#[test]
fn a_getter_that_calls_again_while_a_promise_is_settled() {
    both(|w, id| {
        w.act(|s, id, ask| {
            if let Ask::Call(promise, ..) = ask {
                assert!(s.settle(id, *promise, 1, b"{}", b""));
            }
        });
        // Every answer is asked for its `then`, which calls the host again, until the calls are too deep.
        let source = "var n = 0;
            Object.defineProperty(Object.prototype, 'then', {get() { n++; hostCall('deeper'); }, configurable: true});
            var p = hostCall('first'); delete Object.prototype.then; n > 20";
        assert_eq!(w.run(id, source), "= true");
        assert_eq!(w.run(id, "p"), "= {}");
    });
}

#[test]
fn a_running_session_refuses_programs() {
    both(|w, id| {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let told = seen.clone();
        w.act(move |s, id, ask| {
            if matches!(ask, Ask::Now | Ask::Interrupt) {
                return;
            }
            let mut told = told.borrow_mut();
            s.result(id, |kind, text| told.push((kind, text.len())));
            assert_eq!(s.eval(id, b"globalThis.broken = 1", b""), State::Err);
            assert_eq!(s.eval_now(id, b"globalThis.broken = 1", b""), State::Err);
            assert_eq!(s.poll(id), State::Err);
            // That leaves no trace, not even an error.
            s.result(id, |kind, text| told.push((kind, text.len())));
        });
        assert_eq!(
            w.run(id, "print('a'); hostSync('b'); hostCall('c'); typeof broken"),
            "= \"undefined\""
        );
        assert_eq!(*seen.borrow(), [(Kind::Undefined, 0); 6]);
    });
}

#[test]
fn another_session_runs_inside_a_host_function() {
    both(|w, id| {
        let other = w.session(PLENTY, false);
        w.act(move |s, id, ask| {
            if let Ask::Sync(op, _) = ask {
                if id != other {
                    assert!(s.set_json(other, b"given", format!("\"{op}\"").as_bytes()));
                    // Back into the first one from there: refused, for it runs.
                    s.eval(other, b"var got = given + hostSync('inner'); got", b"");
                }
            } else if let Ask::Print(_) = ask {
                s.free(other);
            }
        });
        assert_eq!(w.run(id, "hostSync('outer')"), "= \"ok:outer\"");
        assert_eq!(w.told(other), "= \"outerok:inner\"");
        assert_eq!(w.run(id, "print('')"), "");
        assert_eq!(w.told(other), "! ");
        // The number is free again.
        assert_eq!(w.session(PLENTY, false), other);
    });
}

#[test]
fn sessions_share_one_native_stack() {
    on_big_stack(|| {
        let w = World::new();
        let (a, b) = (w.session(PLENTY, false), w.session(PLENTY, false));
        const DEEP: &str = "var n = 0; function deep() { n++; [1].map(deep) } try { deep() } catch (e) {} n";
        let depth = |w: &World, id| -> u32 { w.run(id, DEEP)[2..].parse().expect("a number") };
        let alone = depth(&w, b);
        let inner = Rc::new(Cell::new(0));
        let seen = inner.clone();
        w.act(move |s, id, ask| {
            if id == a && matches!(ask, Ask::Print(_)) {
                s.eval(b, DEEP.as_bytes(), b"");
                seen.set(s.result(b, |_, t| String::from_utf8_lossy(t).parse().expect("a number")));
            }
        });
        // The deeper the first one is, the less is left for the second.
        w.run(a, "print('')");
        assert_eq!(inner.get(), alone);
        let mut last = alone;
        for depth in [90, 100, 110] {
            w.run(
                a,
                &format!("function down(k) {{ if (k) [1].map(() => down(k - 1)); else print('') }} down({depth}); 1"),
            );
            assert!(inner.get() < last, "{} inside of {depth}, {last} before", inner.get());
            last = inner.get();
        }
        // And all of it is there again afterwards.
        assert_eq!(depth(&w, b), alone);
    });
}

#[test]
fn a_session_that_is_freed_while_it_runs_ends_there() {
    for ask_kind in 0..5 {
        both(move |w, id| {
            w.act(move |s, id, ask| {
                let now = match ask {
                    Ask::Call(..) => ask_kind == 0,
                    Ask::Sync(..) => ask_kind == 1,
                    Ask::Print(..) => ask_kind == 2,
                    Ask::Interrupt => ask_kind >= 3,
                    Ask::Now => ask_kind < 0,
                };
                if now {
                    s.free(id);
                    s.free(id);
                    // It is gone at once, and its number is not given away yet.
                    assert!(!s.settle(id, 0, 0, b"", b""));
                    assert_eq!(s.eval(id, b"1", b""), State::Err);
                    assert_eq!(s.result(id, |kind, text| (kind, text.len())), (Kind::Text, 0));
                    let other = s.open(|_| Box::new(Mute), Options::default());
                    assert!(other > 0 && other != id);
                    s.free(other);
                }
            });
            let source =
                "try { hostCall('a'); hostSync('a'); print('a') } catch (e) { print('caught') } finally { print('on') }
                Promise.resolve().then(() => print('job')); ";
            let source = format!("{source}{}", if ask_kind == 3 { "Promise.resolve(1)" } else { "1" });
            let state = w.sessions.eval(id, source.as_bytes(), b"");
            if state == State::Pending {
                assert_eq!(w.sessions.poll(id), State::Err);
            }
            let lines = w.take_log();
            assert!(
                !lines.iter().any(|l| l == "print caught" || l == "print job"),
                "{lines:?}"
            );
            assert_eq!(w.sessions.result(id, |kind, text| (kind, text.len())), (Kind::Text, 0));
            w.act(|_, _, _| {});
            assert_eq!(w.session(PLENTY, false), id);
            assert_eq!(w.run(id, "typeof l"), "= \"undefined\"");
        });
    }
}

#[test]
fn an_answer_too_large_for_the_memory_rejects_its_promise() {
    on_big_stack(|| {
        let w = World::new();
        let id = w.session((u64::MAX, 1 << 20), false);
        w.act(|s, id, ask| {
            if let Ask::Call(promise, ..) = ask {
                assert!(s.settle(id, *promise, 1, format!("\"{}\"", "x".repeat(2 << 20)).as_bytes(), b""));
            }
        });
        assert_eq!(
            w.run(id, "hostCall('a').catch(e => e.message)"),
            "= \"the answer of the host does not fit in memory\""
        );
        // From outside of a program it is a limit like any other.
        w.act(|_, _, _| {});
        assert_eq!(w.run(id, "hostCall('a').catch(e => e.message)"), "");
        w.settle(id, 1, 1, &format!("\"{}\"", "x".repeat(2 << 20)));
        assert_eq!(w.poll(id), "2 ! InternalError: out of memory");
        assert_eq!(w.run(id, "1"), "= 1");
    });
}

#[test]
fn globals_of_the_host() {
    both(|w, id| {
        assert!(w.sessions.set_json(id, b"g", b"{\"a\":[1,{\"b\":\"\\u00e9\"}]}"));
        assert!(w.sessions.set_f64(id, b"f", 1.5));
        assert_eq!(w.run(id, "[g.a[1].b, f]"), "= [\"\u{e9}\",1.5]");
        assert!(!w.sessions.set_json(id, b"g", b"{"));
        assert!(w.told(id).starts_with("! SyntaxError: "));
        assert!(!w.sessions.set_json(id, b"g\0h", b"1"));
        assert_eq!(w.told(id), "! global name is not a C string");
        w.run(
            id,
            "var hits = 0; Object.defineProperty(globalThis, 'st', {set(v) { hits += v; throw 1 }})",
        );
        assert!(w.sessions.set_f64(id, b"st", 2.0));
        assert_eq!(w.run(id, "hits"), "= 2");
        w.check(id);
    });
}

#[test]
fn a_session_that_does_not_fit_is_not_made() {
    let w = World::new();
    assert_eq!(w.session((u64::MAX, 4096), false), 0);
    assert_eq!(w.session(PLENTY, false), 1);
    assert_eq!(w.sessions.eval(0, b"1", b""), State::Err);
    assert_eq!(w.sessions.eval(9, b"1", b""), State::Err);
    w.sessions.free(9);
}
