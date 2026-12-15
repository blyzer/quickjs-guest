//! `Date`: what the differential corpus cannot show. The clock is a field of the machine, the
//! zone is UTC, and a run repeats exactly.

use fabric_engine::lang::{Limits, Outcome};
use fabric_engine::vm::Vm;

fn ok(src: &str) -> String {
    let src = src.to_string();
    let r = std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || Vm::run(&src, Limits::default()))
        .unwrap()
        .join()
        .unwrap();
    match r.outcome {
        Outcome::Ok { value } => value,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_clock_starts_at_the_epoch_and_never_reads_the_host() {
    assert_eq!(ok("Date.now()"), "0");
    assert_eq!(ok("new Date().getTime()"), "0");
    assert_eq!(ok("new Date().toISOString()"), "\"1970-01-01T00:00:00.000Z\"");
    assert_eq!(
        ok("var a = Date.now(); var s = 0; for (var i = 0; i < 1000; i++) s += i; Date.now() - a"),
        "0"
    );
}

#[test]
fn the_zone_is_utc() {
    assert_eq!(ok("new Date(0).getTimezoneOffset()"), "0");
    assert_eq!(
        ok("var d = new Date(1e12); d.getHours() === d.getUTCHours() && d.getDate() === d.getUTCDate()"),
        "true"
    );
}

#[test]
fn a_run_repeats_exactly() {
    let src = "var d = new Date(2020, 5, 15, 12); d.setMonth(11, 31); d.toString() + Date.parse('Jan 5 2001 10:00 PM')";
    assert_eq!(ok(src), ok(src));
}

#[test]
fn parsing_is_stricter_than_quickjs_where_the_text_names_no_day() {
    // QuickJS reads these as Mar 1 and as 2000-01-01; here they are not dates.
    assert_eq!(ok("Date.parse('2020-02-30')"), "null");
    assert_eq!(ok("Date.parse('2021-02-29')"), "null");
    assert_eq!(ok("Date.parse('2020-00-01')"), "null");
    assert_eq!(ok("Date.parse('Feb 30 2020')"), "null");
}

#[test]
fn a_date_costs_a_fixed_amount_of_memory() {
    let peak = |n: u32| {
        let src = format!("var a = []; for (var i = 0; i < {n}; i++) a.push(new Date(i)); a.length");
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(move || Vm::run(&src, Limits::default()))
            .unwrap()
            .join()
            .unwrap()
            .mem_peak
    };
    let (a, b, c) = (peak(100), peak(200), peak(300));
    assert!(b > a);
    assert_eq!(b - a, c - b, "growth is linear, so each Date is charged the same");
}
