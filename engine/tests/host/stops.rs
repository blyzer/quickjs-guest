//! What ends a program and what is left of it: the host's stop, limits, answers that come late or from inside of
//! something, sessions inside of others.

use super::*;
use fabric_engine::budget::Room;
use fabric_engine::session::{Session, GRACE};

const LATE: &str = "var log = [], p = hostCall('x'); p.then(() => log.push('went on'), e => log.push(e.name));";

/// Run `src` and stop it at the first question.
fn stopped(w: &World, id: u32, src: &str) -> State {
    w.stop.set(true);
    let state = w.sessions.eval(id, src.as_bytes(), b"");
    w.stop.set(false);
    w.check(id);
    state
}

#[test]
fn a_host_that_stops_a_program_is_told_at_once() {
    both(|w, id| {
        for src in [
            "for (;;) {}",
            "var r = hostCall('x'); new Promise(() => { for (;;) {} }); r",
            "try { for (;;) {} } catch { } finally { print('no') }",
        ] {
            assert_eq!(stopped(&w, id, src), State::Err);
            assert_eq!(w.told(id), "! interrupted");
            assert_eq!(w.poll(id), "2 ! interrupted");
            assert_eq!(w.run(id, "1 + 1"), "= 2");
        }
        assert_eq!(w.take_log(), ["call 0 x {}"]);
    });
}

#[test]
fn a_result_outlasts_a_stop_and_is_given_back_once() {
    both(|w, id| {
        // The error of the program that failed stays, though its jobs were stopped.
        let long = "x".repeat(1000);
        let src = format!("Promise.resolve().then(() => {{ for (;;) {{}} }}); throw '{long}'");
        for _ in 0..3 {
            w.act(|_, _, _| {});
            assert_eq!(stopped(&w, id, &src), State::Err);
            assert_eq!(w.told(id), format!("! {long}"));
            assert_eq!(w.run(id, "1 + 1"), "= 2");
        }
        // The same for what follows an answer between two programs.
        w.sessions.set_turns(id, Some(20_000));
        assert_eq!(
            w.run(
                id,
                "var o = {get then() { for (;;) {} }}; hostCall('a').then(() => o); 'kept'"
            ),
            "= \"kept\""
        );
        w.settle(id, 0, 0, "");
        assert_eq!(w.told(id), "= \"kept\"");
        // Its jobs run with the next program, and are part of it.
        assert_eq!(w.run(id, "2"), "! instruction budget exceeded");
        assert_eq!(w.run(id, "3"), "= 3");
    });
}

#[test]
fn an_answer_to_a_stopped_program_is_too_late() {
    both(|w, id| {
        for (at, src) in [
            format!("{LATE} for (;;) {{}}"),
            format!("{LATE} p.then(() => {{ for (;;) {{}} }}); for (;;) {{}}"),
        ]
        .iter()
        .enumerate()
        {
            stopped(&w, id, src);
            w.settle(id, at as u32, 1, "1");
            assert_eq!(w.told(id), "! interrupted");
            // What waited is told by nobody: no code of the stopped program runs in the next one.
            assert_eq!(w.run(id, "1 + 1"), "= 2");
            assert_eq!(w.run(id, "log"), "= []");
            // The promise says what became of it.
            assert_eq!(w.run(id, "p.catch(e => e.name)"), "= \"RangeError\"");
        }
        // One of a program that ended can be answered, whatever became of a later one.
        assert_eq!(w.run(id, &format!("{LATE} 0")), "= 0");
        stopped(&w, id, "hostCall('y'); for (;;) {}");
        w.settle(id, 2, 1, "1");
        w.settle(id, 3, 1, "1");
        w.run(id, "0");
        assert_eq!(w.run(id, "log"), "= [\"went on\"]");
        // And one of a program that threw.
        assert_eq!(w.run(id, &format!("{LATE} throw 'e'")), "! e");
        w.settle(id, 4, 1, "1");
        w.run(id, "0");
        assert_eq!(w.run(id, "log"), "= [\"went on\"]");
    });
}

#[test]
fn an_answer_inside_a_program_that_is_then_stopped() {
    both(|w, id| {
        // `p` and the global have what the host gave them, or not, but nothing is half done.
        w.act(|s, id, ask| {
            if let Ask::Print(_) = ask {
                assert!(s.settle(id, 0, 1, b"1", b""));
                assert!(s.set_f64(id, b"given", 1.0));
                assert!(s.settle(id, 1, 1, b"1", b""));
            }
        });
        assert_eq!(
            w.run(id, "var log = []; hostCall('old').then(() => log.push('old')); 0"),
            "= 0"
        );
        let src = "var q = hostCall('new'); q.then(() => log.push('new')); Object.defineProperty(globalThis, 'given',
            {set() { for (;;) {} }, configurable: true}); print('')";
        stopped(&w, id, src);
        assert_eq!(w.told(id), "! interrupted");
        assert_eq!(w.run(id, "delete globalThis.given; 0"), "= 0");
        assert_eq!(w.run(id, "[log, typeof given]"), "= [[],\"undefined\"]");
        // The first was settled before the stop, and its job went with the others.
        assert_eq!(w.sessions.look(id, |s| s.vm().pending_host_calls()), Some(0));
    });
}

#[test]
fn a_session_freed_at_a_question_ends_without_a_limit() {
    for src in [
        "for (;;) {}",
        "(async () => { for (;;) await 1 })()",
        "/(a+)+b/.test('a'.repeat(99))",
    ] {
        both(move |w, id| {
            w.sessions.set_turns(id, None);
            let left = Rc::new(Cell::new(5));
            let l = left.clone();
            w.act(move |s, id, ask| {
                if *ask == Ask::Interrupt {
                    l.set(l.get() - 1);
                    if l.get() == 0 {
                        s.free(id);
                    }
                }
            });
            let mut state = w.sessions.eval(id, src.as_bytes(), b"");
            for _ in 0..9 {
                if state == State::Pending {
                    state = w.sessions.poll(id);
                }
            }
            // It was not asked again.
            assert_eq!((state, left.get()), (State::Err, 0));
            assert!(w.sessions.look(id, |_| ()).is_none());
            assert_eq!(w.sessions.used(), 0);
        });
    }
}

#[test]
fn a_session_inside_a_question_begins_where_the_stack_is() {
    on_big_stack(|| {
        let w = World::new();
        let (a, b) = (w.session(PLENTY, false), w.session(PLENTY, false));
        const DEEP: &str = "var n = 0; function deep() { n++; [1].map(deep) } try { deep() } catch (e) {} n";
        let inner = Rc::new(Cell::new(u32::MAX));
        let seen = inner.clone();
        w.act(move |s, id, ask| {
            if id == a && *ask == Ask::Interrupt {
                s.eval(b, DEEP.as_bytes(), b"");
                let n: u32 = s.result(b, |_, t| String::from_utf8_lossy(t).parse().expect("a number"));
                seen.set(n.min(seen.get()));
            }
        });
        // The first calls the host at the top: what counts is how deep it is at the question.
        let nested = |depth: u32| -> u32 {
            let src = format!(
                "hostSync('x'); function down(k) {{ if (k) [1].map(() => down(k - 1)); else for (var i = 0; i < 9000; i++); }}
                 down({depth}); 1"
            );
            assert_eq!(w.run(a, &src), "= 1");
            inner.replace(u32::MAX)
        };
        let depths = [100, 110, 118].map(nested);
        assert!(depths[0] > depths[1] && depths[1] > depths[2], "{depths:?}");
        // In a compilation as well, which knows of the stack from the budget.
        assert_eq!(w.run(b, "0"), "= 0");
        let big = "x;".repeat(9000);
        let src = format!(
            "function down(k) {{ return k ? [1].map(() => down(k - 1))[0] : eval('var x = 1;{big}') }} down(100); 1"
        );
        assert_eq!(w.run(a, &src), "= 1");
        assert!((1..=depths[0]).contains(&inner.get()), "{} of {depths:?}", inner.get());
    });
}

#[test]
fn the_host_is_asked_once_for_a_job_and_once_more_after_a_stop() {
    on_big_stack(|| {
        let w = World::new();
        let asked = Rc::new(Cell::new(0));
        let n = asked.clone();
        w.act(move |_, _, ask| n.set(n.get() + u32::from(*ask == Ask::Interrupt)));
        // Not before there is a session to ask about.
        let id = w.session(PLENTY, false);
        assert_eq!(asked.replace(0), 0);
        for (src, jobs) in [("1", 0), ("for (var i = 0; i < 9; i++) queueMicrotask(() => 1); 1", 9)] {
            assert_eq!(w.run(id, src), "= 1");
            // And once to see that there is none left.
            assert_eq!(asked.replace(0), jobs + 1, "{src}");
        }
        w.stop.set(true);
        for eval in [Sessions::eval, Sessions::eval_now] {
            assert_eq!(eval(&w.sessions, id, b"for (;;) {}", b""), State::Err);
            assert_eq!(asked.replace(0), 2);
        }
        w.stop.set(false);
        w.sessions.set_turns(id, Some(20_000));
        assert_eq!(
            w.sessions
                .eval_now(id, b"for (;;) new Promise(() => { for (;;) {} })", b""),
            State::Err
        );
        assert!(asked.get() >= 5, "asked {} times", asked.get());
    });
}

type IsIt = fn(&Ask) -> bool;

#[test]
fn values_come_in_the_order_of_the_host() {
    both(|w, id| {
        let kinds: [(&str, IsIt); 5] = [
            ("print(1); [given.a, now]", |a| matches!(a, Ask::Print(_))),
            ("hostSync('s'); [given.a, now]", |a| matches!(a, Ask::Sync(..))),
            ("hostCall('c'); [given.a, now]", |a| matches!(a, Ask::Call(..))),
            // At these two they wait for the next function of the host.
            ("Date.now(); hostCall('c'); [given.a, now]", |a| *a == Ask::Now),
            ("for (var i = 0; i < 2000; i++); hostCall('c'); [given.a, now]", |a| {
                *a == Ask::Interrupt
            }),
        ];
        for (src, is_it) in kinds {
            w.act(|_, _, _| {});
            w.run(id, "delete globalThis.given; delete globalThis.now; 0");
            let done = Cell::new(false);
            w.act(move |s, id, ask| {
                if is_it(ask) && !done.replace(true) {
                    assert!(s.set_json(id, b"given", b"{\"a\":0}"));
                    assert!(s.set_json(id, b"given", b"{\"a\":[1,2]}"));
                    assert!(!s.set_json(id, b"given", b"{\"a\":}"));
                    assert!(!s.set_json(id, b"gi\0ven", b"3"));
                    assert!(s.set_f64(id, b"now", 1.0));
                    assert!(s.set_f64(id, b"now", 2.5));
                }
            });
            assert_eq!(w.run(id, src), "= [[1,2],2.5]", "{src}");
        }
        // A setter sees which promises were settled before it.
        w.act(|s, id, ask| {
            if let Ask::Print(_) = ask {
                for promise in 0..4 {
                    s.settle(id, promise, 0, b"", b"");
                    assert!(s.set_f64(id, b"after", promise.into()));
                }
            }
        });
        let first = w.sessions.look(id, |s| s.vm().pending_host_calls()).expect("a session");
        let src = "var log = []; Object.defineProperty(globalThis, 'after', {set(v) { log.push(v); queueMicrotask(() => log.push('job ' + v)); }});
            print(''); log";
        assert!(first > 0);
        assert_eq!(w.run(id, src), "= [0,1,2,3]");
        assert_eq!(w.run(id, "log.slice(4)"), "= [\"job 0\",\"job 1\",\"job 2\",\"job 3\"]");
    });
}

#[test]
fn values_for_a_program_that_waits() {
    on_big_stack(|| {
        let w = World::new();
        let id = w.session(PLENTY, false);
        w.sessions.set_turns(id, Some(20_000));
        let src = "var n = 0; Object.defineProperty(globalThis, 'slow', {set(v) { for (var i = 0; i < v; i++) n++ }});
            hostCall('x').then(() => [n, typeof bad])";
        assert_eq!(w.run(id, src), "");
        assert!(!w.sessions.set_json(id, b"bad", b"{"));
        assert!(!w.sessions.set_json(id, b"b\0ad", b"1"));
        assert!(!w.sessions.set_f64(id, b"b\0ad", 1.0));
        assert_eq!((w.poll(id), w.told(id)), ("0 ".into(), "".into()));
        assert!(w.sessions.set_f64(id, b"slow", 9_000.0));
        w.settle(id, 0, 0, "");
        assert_eq!(w.poll(id), "1 = [9000,\"undefined\"]");
        // They count for the program, and can end it.
        assert_eq!(w.run(id, "hostCall('x')"), "");
        assert!(w.sessions.set_f64(id, b"slow", 9_000.0));
        assert!(w.sessions.set_f64(id, b"slow", 9_000.0));
        assert!(!w.sessions.set_f64(id, b"slow", 9_000.0));
        w.check(id);
        assert_eq!(w.told(id), "! instruction budget exceeded");
        w.settle(id, 1, 0, "");
        assert_eq!(w.run(id, "1"), "= 1");
        // Between two programs each has its own count.
        for _ in 0..4 {
            assert!(w.sessions.set_f64(id, b"slow", 9_000.0));
        }
        assert!(!w.sessions.set_f64(id, b"slow", 90_000.0));
        assert_eq!(w.run(id, "1"), "= 1");
        w.check(id);
    });
}

#[test]
fn what_starts_the_count_again() {
    on_big_stack(|| {
        let w = World::new();
        let id = w.session(PLENTY, false);
        w.sessions.set_turns(id, Some(100_000));
        let part = "for (var i = 0; i < 60000; i++);";
        // An answer from outside does.
        let src =
            format!("(async () => {{ for (var k = 0; k < 4; k++) {{ {part} await hostCall('x') }} return 'done' }})()");
        assert_eq!(w.run(id, &src), "");
        for promise in 0..4 {
            w.settle(id, promise, 0, "");
            w.poll(id);
        }
        assert_eq!(w.told(id), "= \"done\"");
        // One to a promise that nobody waits for, a poll, and a value do not.
        assert_eq!(
            w.run(id, &format!("{part} hostCall('x').then(() => 1); hostCall('y')")),
            ""
        );
        w.settle(id, 0, 0, "");
        w.sessions.set_f64(id, b"v", 1.0);
        w.poll(id);
        assert_eq!(w.sessions.look(id, |s| s.vm().heap.budget.turns() > 60_000), Some(true));
        // Another limit holds at once, also for the program that asks for it.
        w.act(|s, id, ask| {
            if let Ask::Print(_) = ask {
                assert!(s.set_turns(id, Some(200_000)));
            }
        });
        assert_eq!(w.run(id, &format!("print(''); {part} {part} 1")), "= 1");
        assert_eq!(w.run(id, &format!("{part} {part} 1")), "= 1");
        w.act(|s, id, ask| {
            if let Ask::Print(_) = ask {
                assert!(s.set_turns(id, Some(1_000)));
            }
        });
        assert_eq!(
            w.run(id, &format!("print(''); {part} 1")),
            "! instruction budget exceeded"
        );
        assert!(w.sessions.set_turns(id, None));
        assert_eq!(w.run(id, &format!("{part} {part} {part} {part} 1")), "= 1");
        assert!(!w.sessions.set_turns(77, None));
    });
}

#[test]
fn a_full_memory_leaves_room_to_let_go() {
    on_big_stack(|| {
        for src in [
            "var keep = []; for (;;) keep.push('x' + keep.length)",
            "var keep = {}; for (var i = 0;; i++) keep['k' + i] = i",
            "var keep = []; for (;;) keep.push(hostCall('x'))",
            "var keep = 'x'; for (;;) keep = keep + keep + '1'",
            "var keep = new Map; for (var i = 0;; i++) keep.set({}, [i])",
        ] {
            let w = World::new();
            let id = w.session((u64::MAX, 4 << 20), false);
            let told = w.run(id, src);
            assert!(told.starts_with("! InternalError: "), "{src}: {told}");
            assert_eq!(w.run(id, "1 + 1"), "= 2", "{src}");
            assert_eq!(w.run(id, "keep = 0"), "= 0", "{src}");
            // All of it is there again.
            let again = w.run(id, src);
            assert_eq!(again, told, "{src}");
            assert_eq!(w.run(id, "keep = 0"), "= 0", "{src}");
        }
        // Values and answers between two programs have the same share.
        let w = World::new();
        let id = w.session((u64::MAX, 4 << 20), false);
        w.run(id, "var old = hostCall('x'); 0");
        w.run(id, "var keep = []; for (;;) keep.push('x' + keep.length)");
        assert!(w.sessions.set_json(
            id,
            b"small",
            format!("\"{}\"", "s".repeat(GRACE as usize / 8)).as_bytes()
        ));
        w.settle(id, 0, 1, "[1,2,3]");
        assert_eq!(w.run(id, "keep = 0; old"), "= [1,2,3]");
        assert_eq!(w.run(id, "small.length"), "= 4096");
    });
}

#[test]
fn the_words_of_a_limit() {
    on_big_stack(|| {
        let w = World::new();
        let id = w.session((u64::MAX, 600 << 20), false);
        w.sessions.set_turns(id, Some(300_000));
        for (src, want) in [
            ("(function f() { f() })()", "! RangeError: stack overflow"),
            (
                "try { (function f() { f() })() } catch (e) { [e.name, e.message] }",
                "= [\"RangeError\",\"stack overflow\"]",
            ),
            (
                "({toJSON: function f() { return f() }})",
                "! RangeError: stack overflow",
            ),
            ("for (;;) {}", "! instruction budget exceeded"),
            (
                "var s = 'x'.repeat(1 << 28); s + s + s + s + s",
                "! InternalError: string too long",
            ),
            (
                "s = 0; Promise.resolve().then(() => { var a = []; for (;;) a.push(new Array(1e6).fill(1)) }); 1",
                "! InternalError: out of memory",
            ),
            ("1", "= 1"),
        ] {
            let told = w.run(id, src);
            assert_eq!(told.lines().next(), Some(want), "{src}");
        }
        let deep = format!("{}1{}", "(".repeat(100_000), ")".repeat(100_000));
        assert!(
            w.run(id, &deep).starts_with("! RangeError: stack overflow"),
            "{}",
            w.told(id)
        );
        assert_eq!(w.run(id, "1"), "= 1");
    });
}

#[test]
fn a_clock_that_the_host_moves() {
    both(|w, id| {
        w.act(|_, _, _| {});
        w.now.set(1e15);
        assert_eq!(
            w.run(id, "[Date.now(), +new Date()]"),
            "= [1000000000000,1000000000000]"
        );
        // A host may let go of the session here too, and script cannot go on.
        w.act(|s, id, ask| {
            if *ask == Ask::Now {
                s.free(id);
            }
        });
        let src = "try { Date.now() } finally { print('no') }";
        assert_eq!(w.sessions.eval(id, src.as_bytes(), b""), State::Err);
        assert!(w.take_log().is_empty());
        assert_eq!(w.sessions.used(), 0);
        w.act(|_, _, _| {});
        // Sessions differ in their random numbers, and are the same again at the same time.
        let first = |id| w.run(id, "Math.random()");
        let (a, b) = (w.session(PLENTY, false), w.session(PLENTY, false));
        let (x, y) = (first(a), first(b));
        assert_ne!(x, y);
        w.sessions.free(a);
        assert_eq!(first(w.session(PLENTY, false)), x);
    });
}

#[test]
fn there_is_an_end_to_sessions_inside_of_sessions() {
    on_big_stack(|| {
        let w = World::new();
        const N: u32 = 230;
        for id in 1..=N {
            assert_eq!(w.session(PLENTY, false), id);
            assert_eq!(w.run(id, "hostCall('waits')"), "");
        }
        // Each runs the next one, until one is told that it is too deep.
        let last = Rc::new(Cell::new(0));
        let l = last.clone();
        w.act(move |s, id, ask| {
            if matches!(ask, Ask::Print(_)) {
                let next = id + 1;
                let waits = s.settle(next, 7, 0, b"", b"");
                assert_eq!(s.poll(next), State::Pending);
                let state = s.eval(next, b"print('')", b"");
                assert_eq!(waits, state == State::Ok);
                if !waits {
                    l.set(next);
                    s.result(next, |_, t| assert_eq!(t, b"RangeError: stack overflow"));
                }
            }
        });
        assert_eq!(w.run(1, "print('')"), "");
        // The first is told while the program of the one above can still go on.
        assert!((150..N).contains(&last.get()), "{} inside of one another", last.get());
        w.act(|_, _, _| {});
        for id in 1..=N {
            assert_eq!(w.run(id, "1"), "= 1");
        }
        // The same for sessions that are made while others are made.
        let (made, was_refused) = (Rc::new(Cell::new(0)), Cell::new(false));
        let m = made.clone();
        w.act(move |_, _, ask| {
            if *ask == Ask::Now && !was_refused.get() {
                let world = WORLD.with_borrow(Weak::upgrade).expect("the world");
                match world.session(PLENTY, false) {
                    0 => was_refused.set(true),
                    _ => m.set(m.get() + 1),
                }
            }
        });
        assert!(w.session(PLENTY, false) > N);
        assert!((10..60).contains(&made.get()), "{} made", made.get());
    });
}

#[test]
fn sessions_are_made_inside_of_everything() {
    both(|w, id| {
        w.act(move |s, now, ask| {
            // Three deep, and each lets go of its own.
            if now < 4 && *ask != Ask::Now {
                let world = WORLD.with_borrow(Weak::upgrade).expect("the world");
                let inner = world.session(PLENTY, false);
                assert_eq!(inner, now + 1);
                assert_eq!(
                    s.eval(inner, b"print('in'); hostSync('b') + hostCall('c')", b""),
                    State::Ok
                );
                s.result(inner, |_, t| assert_eq!(t, b"\"ok:b[object Promise]\""));
                s.free(inner);
                s.free(inner);
            }
        });
        assert_eq!(
            w.run(id, "print('out'); hostSync('b') + hostCall('c')"),
            "= \"ok:b[object Promise]\""
        );
        w.act(|_, _, _| {});
        assert_eq!(w.run(id, "1"), "= 1");
    });
}

#[test]
fn lost_answers_and_lost_microtasks() {
    both(|w, id| {
        // The function that would have run was the only one to settle a promise.
        stopped(
            &w,
            id,
            "var log = [], q = new Promise(r => queueMicrotask(r)); (async () => { await q })(); for (;;) {}",
        );
        assert_eq!(w.run(id, "q.catch(e => e.name)"), "= \"RangeError\"");
    });
}

/// Memory that is refused anywhere, the limit's or the machine's own, once or for a while: the session goes on, and
/// nothing is lost that was counted.
#[cfg(debug_assertions)]
#[test]
fn memory_is_refused_anywhere() {
    use fabric_engine::budget::refuse;
    on_big_stack(|| {
        for at_once in [false, true] {
            refuse::real_after(0, 0);
            let before = refuse::asked();
            hostile(PLENTY, [0; 2], false, at_once);
            let after = refuse::asked();
            let asked = [after.0 - before.0, after.1 - before.1];
            for (total, plan) in [
                (asked[0], refuse::counted_after as fn(u64, u64)),
                (asked[1], refuse::real_after),
            ] {
                for (k, n) in (1..total).step_by((total / 60).max(1) as usize).enumerate() {
                    let w = World::new();
                    let id = w.session(PLENTY, false);
                    if at_once {
                        answer_at_once(&w);
                    }
                    plan(n, [1, 40][k % 2]);
                    for source in HOSTILE {
                        w.run(id, source);
                        w.settle(id, k as u32 % 16, 1, "[1,{}]");
                        w.sessions.set_json(id, b"v", b"{\"a\":[1]}");
                        w.check(id);
                    }
                    plan(0, 0);
                    w.act(|_, _, _| {});
                    w.run(id, "delete Promise.prototype.then; 0");
                    assert_eq!(w.run(id, "1 + 1"), "= 2", "refused at {n}");
                }
            }
        }
    });
}

#[test]
fn what_is_not_counted_is_asked_about() {
    use fabric_engine::budget::Budget;
    use fabric_engine::vm::Vm;
    thread_local! {
        static ASKED: RefCell<Vec<usize>> = RefCell::default();
    }
    fn room_for(bytes: usize) -> Room {
        ASKED.with_borrow_mut(|asked| asked.push(bytes));
        Room::Plenty
    }
    let mut vm = Vm::new(Budget::with_memory(u64::MAX, 64 << 20, room_for)).expect("a machine");
    vm.run_source("var o = {}; for (var i = 0; i < 20000; i++) o['k' + i] = i");
    ASKED.take();
    vm.run_source("Object.getOwnPropertyNames(o).length");
    let asked = ASKED.take();
    // The names with their flags, and then the same as keys.
    let names = asked.iter().position(|&n| n == 20_000 * 8);
    let keys = asked.iter().position(|&n| n == 20_001 * 12);
    assert!(names.is_some() && names < keys, "{asked:?}");
    // The window of an iterator.
    vm.run_source("var it = Array(9000).fill(1).values().windows(5000); it.next().value.length");
    assert!(ASKED.take().contains(&(5_000 * 16)));
    // The tables of characters, and the list of all emoji.
    vm.run_source("/\\p{L}/u");
    assert!(ASKED.take().iter().any(|&n| n >= 150_000));
    vm.run_source("/[\\p{Basic_Emoji}]/v");
    assert!(ASKED.take().iter().any(|&n| n >= 600_000));
}

/// A host that uses up the memory of the machine from inside of what it is called for, as one does that runs other
/// sessions there. Whatever a machine was told before that is not true any more.
#[test]
fn memory_that_the_host_takes_away() {
    thread_local! {
        /// The largest block that there is, whether a question takes it, and the last block that was asked about.
        static LEFT: Cell<usize> = const { Cell::new(usize::MAX) };
        static TAKES: Cell<bool> = const { Cell::new(false) };
        static LAST: Cell<usize> = const { Cell::new(0) };
    }
    fn room_for(bytes: usize) -> Room {
        LAST.set(bytes);
        // Where nothing is left there is no answer but no.
        if bytes < LEFT.get() {
            Room::Plenty
        } else {
            Room::None
        }
    }
    struct Taker;
    impl Host for Taker {
        fn call(&mut self, _: u32, _: &str, _: &str) {
            LEFT.set(0);
        }
        fn sync(&mut self, _: &str, _: &str, _: &mut [u8]) -> i32 {
            0
        }
        fn print(&mut self, _: &str) {}
        fn now_us(&mut self) -> f64 {
            0.0
        }
    }
    fn take(q: &Question) -> bool {
        if TAKES.get() && LAST.get() >= 300_000 {
            LEFT.set(300_000);
            q.used_memory.set(true);
        }
        false
    }
    let gate = Gate {
        should_stop: take,
        id: 0,
        every: Gate::EVERY,
    };
    let options = Options {
        memory: 64 << 20,
        gate: Some(gate),
        room_for: Some(room_for),
        ..Options::default()
    };
    let mut s = Session::new(Box::new(Taker), options).expect("a session");
    // The text is asked about, then paid for, which takes a question, and then made.
    let text = b"'ab'.repeat(200000).length";
    let run = |s: &mut Session, source: &[u8]| {
        s.eval(source, b"");
        String::from_utf8_lossy(s.result()).into_owned()
    };
    assert_eq!(run(&mut s, text), "400000");
    TAKES.set(true);
    assert_eq!(run(&mut s, text), "InternalError: out of memory");
    TAKES.set(false);
    assert_eq!(run(&mut s, b"'ab'.repeat(20000).length"), "40000");
    // And nothing at all is left after a host function.
    assert_eq!(
        run(&mut s, b"try { hostCall('x') } catch {} 1"),
        "InternalError: out of memory"
    );
    LEFT.set(usize::MAX);
    assert_eq!(run(&mut s, text), "400000");
    s.check().expect("in order");
}
