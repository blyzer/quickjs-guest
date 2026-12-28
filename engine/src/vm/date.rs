//! `Date`: time values, the calendar arithmetic of the spec, `Date.parse`, and the string forms.
//!
//! The local time zone is UTC, with no offset and no daylight saving, so `getHours` and
//! `getUTCHours` agree and a run gives the same answer on every host. The clock is a field of
//! the machine (`vm::clock`): it stands still at 0, or the time of `Vm::set_now`, so a run is
//! reproducible, unless a host answers for it.

use super::clock::Clock;
use super::ops::Hint;
use super::realm::HIDDEN;
use super::{Argv, Key, NativeFn, Vm, R};
use crate::arena::Handle;
use crate::budget::Budget;
use crate::shape::PropFlags;
use crate::value::{Class, Str, Value};

const MS_PER_DAY: f64 = 86_400_000.0;
/// Largest magnitude of a time value, in milliseconds.
const MAX_TIME: f64 = 8.64e15;
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

// ---- calendar arithmetic ---------------------------------------------------------

fn day(t: f64) -> f64 {
    (t / MS_PER_DAY).floor()
}

fn time_within_day(t: f64) -> f64 {
    t.rem_euclid(MS_PER_DAY)
}

/// Days since 1970-01-01 of a proleptic Gregorian date; `m` is 1 to 12.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Year, month (1 to 12) and day of month of a day number.
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        2 => 28 + is_leap(y) as i64,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The calendar fields of a finite time value.
struct Fields {
    year: i64,
    /// 0 to 11.
    month: i64,
    date: i64,
    hour: i64,
    min: i64,
    sec: i64,
    ms: i64,
    /// 0 is Sunday.
    weekday: i64,
}

fn fields(t: f64) -> Fields {
    let d = day(t);
    let (year, m, date) = civil_from_days(d as i64);
    let w = time_within_day(t) as i64;
    Fields {
        year,
        month: m - 1,
        date,
        hour: w / 3_600_000,
        min: w / 60_000 % 60,
        sec: w / 1000 % 60,
        ms: w % 1000,
        weekday: (d as i64 + 4).rem_euclid(7),
    }
}

fn to_int(x: f64) -> f64 {
    x.trunc() + 0.0
}

/// `MakeTime`.
fn make_time(h: f64, m: f64, s: f64, ms: f64) -> f64 {
    if !(h.is_finite() && m.is_finite() && s.is_finite() && ms.is_finite()) {
        return f64::NAN;
    }
    to_int(h) * 3_600_000.0 + to_int(m) * 60_000.0 + to_int(s) * 1000.0 + to_int(ms)
}

/// `MakeDay`: the day number of a year, month (from 0, may be out of range) and date.
fn make_day(year: f64, month: f64, date: f64) -> f64 {
    if !(year.is_finite() && month.is_finite() && date.is_finite()) {
        return f64::NAN;
    }
    let (y, m, dt) = (to_int(year), to_int(month), to_int(date));
    let ym = y + (m / 12.0).floor();
    // Far outside the range of a time value: no day can bring it back.
    if !ym.is_finite() || ym.abs() > 400_000.0 {
        return f64::NAN;
    }
    let mn = m.rem_euclid(12.0) as i64;
    days_from_civil(ym as i64, mn + 1, 1) as f64 + dt - 1.0
}

/// `MakeDate`.
fn make_date(day: f64, time: f64) -> f64 {
    if !(day.is_finite() && time.is_finite()) {
        return f64::NAN;
    }
    let tv = day * MS_PER_DAY + time;
    if tv.is_finite() {
        tv
    } else {
        f64::NAN
    }
}

/// `TimeClip`.
fn time_clip(t: f64) -> f64 {
    if !t.is_finite() || t.abs() > MAX_TIME {
        f64::NAN
    } else {
        to_int(t)
    }
}

// ---- strings ---------------------------------------------------------------------

fn year_string(y: i64) -> String {
    if y < 0 {
        format!("-{:04}", -y)
    } else {
        format!("{y:04}")
    }
}

fn date_string(f: &Fields) -> String {
    format!(
        "{} {} {:02} {}",
        DAYS[f.weekday as usize],
        MONTHS[f.month as usize],
        f.date,
        year_string(f.year)
    )
}

fn time_string(f: &Fields) -> String {
    format!("{:02}:{:02}:{:02} GMT+0000", f.hour, f.min, f.sec)
}

fn utc_string(f: &Fields) -> String {
    format!(
        "{}, {:02} {} {} {:02}:{:02}:{:02} GMT",
        DAYS[f.weekday as usize],
        f.date,
        MONTHS[f.month as usize],
        year_string(f.year),
        f.hour,
        f.min,
        f.sec
    )
}

fn iso_string(f: &Fields) -> String {
    let year = if (0..=9999).contains(&f.year) {
        format!("{:04}", f.year)
    } else if f.year < 0 {
        format!("-{:06}", -f.year)
    } else {
        format!("+{:06}", f.year)
    };
    format!(
        "{year}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        f.month + 1,
        f.date,
        f.hour,
        f.min,
        f.sec,
        f.ms
    )
}

fn locale_date(f: &Fields) -> String {
    format!("{:02}/{:02}/{}", f.month + 1, f.date, year_string(f.year))
}

fn locale_time(f: &Fields) -> String {
    let h12 = if f.hour % 12 == 0 { 12 } else { f.hour % 12 };
    format!(
        "{:02}:{:02}:{:02} {}",
        h12,
        f.min,
        f.sec,
        if f.hour < 12 { "AM" } else { "PM" }
    )
}

// ---- parsing ---------------------------------------------------------------------

/// A run of ASCII digits at `i`: its value and its length.
fn digits(b: &[u8], i: usize) -> Option<(f64, usize)> {
    let n = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    if n == 0 {
        return None;
    }
    let mut v = 0f64;
    for &c in &b[i..i + n] {
        v = v * 10.0 + f64::from(c - b'0');
    }
    Some((v, n))
}

/// `exactly` digits at `i`; a longer or shorter run is not this field.
fn fixed(b: &[u8], i: usize, exactly: usize) -> Option<f64> {
    match digits(b, i) {
        Some((v, n)) if n == exactly => Some(v),
        _ => None,
    }
}

/// The date-time string format of the spec (with a space allowed for `T`). `None` if the text
/// is not of that shape, so another format may be tried; `Some(NaN)` if it is but names no time.
fn parse_iso(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let mut i;
    let (year, neg) = match b.first()? {
        b'+' | b'-' => {
            let neg = b[0] == b'-';
            let y = fixed(b, 1, 6)?;
            i = 7;
            (y, neg)
        }
        _ => {
            let y = fixed(b, 0, 4)?;
            i = 4;
            (y, false)
        }
    };
    if neg && year == 0.0 {
        return Some(f64::NAN);
    }
    let year = if neg { -year } else { year };
    let (mut month, mut date) = (1.0, 1.0);
    if b.get(i) == Some(&b'-') {
        month = fixed(b, i + 1, 2)?;
        i += 3;
        if b.get(i) == Some(&b'-') {
            date = fixed(b, i + 1, 2)?;
            i += 3;
        }
    }
    let (mut h, mut mi, mut sec, mut ms) = (0.0, 0.0, 0.0, 0.0);
    let mut offset = 0.0;
    if i < b.len() {
        if !matches!(b[i], b'T' | b't' | b' ') {
            return None;
        }
        h = fixed(b, i + 1, 2)?;
        if b.get(i + 3) != Some(&b':') {
            return None;
        }
        mi = fixed(b, i + 4, 2)?;
        i += 6;
        if b.get(i) == Some(&b':') {
            sec = fixed(b, i + 1, 2)?;
            i += 3;
            if b.get(i) == Some(&b'.') {
                let (_, n) = digits(b, i + 1)?;
                // Only the first three digits count.
                let mut frac = 0.0;
                for (k, &c) in b[i + 1..i + 1 + n.min(3)].iter().enumerate() {
                    frac += f64::from(c - b'0') * [100.0, 10.0, 1.0][k];
                }
                ms = frac;
                i += 1 + n;
            }
        }
        match b.get(i) {
            None => {}
            Some(b'Z' | b'z') => i += 1,
            Some(&c @ (b'+' | b'-')) => {
                let (n, len) = digits(b, i + 1)?;
                let (oh, om) = if len == 4 {
                    i += 5;
                    ((n / 100.0).floor(), n % 100.0)
                } else if len == 2 && b.get(i + 3) == Some(&b':') {
                    let om = fixed(b, i + 4, 2)?;
                    i += 6;
                    (n, om)
                } else {
                    return None;
                };
                if oh > 23.0 || om > 59.0 {
                    return Some(f64::NAN);
                }
                offset = (oh * 60.0 + om) * if c == b'-' { -1.0 } else { 1.0 };
            }
            Some(_) => return None,
        }
        if i != b.len() {
            return None;
        }
    }
    Some(build(year, month, date, h, mi, sec, ms, offset))
}

/// A time value from parsed fields, or NaN if any is out of range.
#[allow(clippy::too_many_arguments)]
fn build(year: f64, month: f64, date: f64, h: f64, mi: f64, sec: f64, ms: f64, offset_min: f64) -> f64 {
    if !(1.0..=12.0).contains(&month) || year.abs() > 400_000.0 {
        return f64::NAN;
    }
    if date < 1.0 || date > days_in_month(year as i64, month as i64) as f64 {
        return f64::NAN;
    }
    let end_of_day = h == 24.0 && mi == 0.0 && sec == 0.0 && ms == 0.0;
    if !(h < 24.0 || end_of_day) || mi > 59.0 || sec > 59.0 {
        return f64::NAN;
    }
    let d = make_day(year, month - 1.0, date);
    time_clip(make_date(d, make_time(h, mi, sec, ms)) - offset_min * 60_000.0)
}

/// The older, looser forms: `Jan 15 2020 10:00`, `15 Jan 2020`, `1/15/2020`, `2020/01/15`, and
/// what `toString` and `toUTCString` print. A word it does not know is an error, not a guess.
fn parse_legacy(s: &str) -> f64 {
    const NAN: f64 = f64::NAN;
    let b = s.as_bytes();
    let (mut year, mut month, mut date) = (None::<f64>, None::<f64>, None::<f64>);
    let mut time: Option<(f64, f64, f64, f64)> = None;
    let mut pm: Option<bool> = None;
    let mut offset = 0.0;
    let mut zone_word = false;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b' ' || c == b',' || c == b'\t' {
            i += 1;
        } else if c == b'(' {
            let Some(close) = b[i..].iter().position(|&x| x == b')') else {
                return NAN;
            };
            i += close + 1;
        } else if c.is_ascii_alphabetic() {
            let n = b[i..].iter().take_while(|x| x.is_ascii_alphabetic()).count();
            let w = s[i..i + n].to_ascii_lowercase();
            i += n;
            let starts = |names: &[&str]| {
                names
                    .iter()
                    .position(|m| w.len() >= 3 && m.eq_ignore_ascii_case(&w[..3]))
            };
            if matches!(w.as_str(), "gmt" | "utc" | "ut" | "z") {
                zone_word = true;
            } else if w == "am" || w == "pm" {
                pm = Some(w == "pm");
            } else if let Some(k) = starts(&MONTHS) {
                if month.is_some() {
                    return NAN;
                }
                month = Some(k as f64 + 1.0);
            } else if starts(&DAYS).is_some() {
                // The weekday is read and ignored.
            } else {
                return NAN;
            }
        } else if c.is_ascii_digit() {
            let Some((n, len)) = digits(b, i) else { return NAN };
            i += len;
            match b.get(i) {
                Some(b':') => {
                    if time.is_some() {
                        return NAN;
                    }
                    let Some((mi, l2)) = digits(b, i + 1) else { return NAN };
                    i += 1 + l2;
                    let (mut sec, mut ms) = (0.0, 0.0);
                    if b.get(i) == Some(&b':') {
                        let Some((sv, l3)) = digits(b, i + 1) else { return NAN };
                        sec = sv;
                        i += 1 + l3;
                        if b.get(i) == Some(&b'.') {
                            let Some((_, nf)) = digits(b, i + 1) else { return NAN };
                            for (k, &d) in b[i + 1..i + 1 + nf.min(3)].iter().enumerate() {
                                ms += f64::from(d - b'0') * [100.0, 10.0, 1.0][k];
                            }
                            i += 1 + nf;
                        }
                    }
                    time = Some((n, mi, sec, ms));
                }
                Some(b'/') => {
                    let Some((b2, l2)) = digits(b, i + 1) else { return NAN };
                    let mut j = i + 1 + l2;
                    let mut third = None;
                    if b.get(j) == Some(&b'/') {
                        let Some((c3, l3)) = digits(b, j + 1) else { return NAN };
                        third = Some((c3, l3));
                        j += 1 + l3;
                    }
                    if year.is_some() || month.is_some() || date.is_some() {
                        return NAN;
                    }
                    if len >= 3 {
                        year = Some(n);
                        month = Some(b2);
                        date = Some(third.map_or(1.0, |t| t.0));
                    } else {
                        month = Some(n);
                        date = Some(b2);
                        year = third.map(|(y, yl)| two_digit_year(y, yl));
                    }
                    i = j;
                }
                _ => {
                    if len >= 3 || n > 31.0 {
                        if year.is_some() {
                            return NAN;
                        }
                        year = Some(two_digit_year(n, len));
                    } else if date.is_none() {
                        date = Some(n);
                    } else if year.is_none() {
                        year = Some(two_digit_year(n, len));
                    } else {
                        return NAN;
                    }
                }
            }
        } else if c == b'+' || c == b'-' {
            let Some((n, len)) = digits(b, i + 1) else { return NAN };
            let sign = if c == b'-' { -1.0 } else { 1.0 };
            let mut j = i + 1 + len;
            if time.is_some() || zone_word {
                let minutes = if b.get(j) == Some(&b':') {
                    let Some((m2, l2)) = digits(b, j + 1) else { return NAN };
                    j += 1 + l2;
                    n * 60.0 + m2
                } else if len <= 2 {
                    n * 60.0
                } else {
                    (n / 100.0).floor() * 60.0 + n % 100.0
                };
                offset = sign * minutes;
                zone_word = false;
            } else if year.is_none() && month.is_some() && date.is_some() {
                year = Some(sign * n);
            } else {
                return NAN;
            }
            i = j;
        } else {
            return NAN;
        }
    }
    let Some(month) = month else { return NAN };
    // A month and a year name the first of it.
    let date = match (date, year) {
        (Some(d), _) => d,
        (None, Some(_)) => 1.0,
        (None, None) => return NAN,
    };
    // With no year, 2001: what the engines this one is compared with do.
    let year = year.unwrap_or(2001.0);
    let (mut h, mi, sec, ms) = time.unwrap_or((0.0, 0.0, 0.0, 0.0));
    if let Some(is_pm) = pm {
        if !(0.0..=12.0).contains(&h) {
            return NAN;
        }
        h = h % 12.0 + if is_pm { 12.0 } else { 0.0 };
    }
    build(year, month, date, h, mi, sec, ms, offset)
}

fn two_digit_year(y: f64, len: usize) -> f64 {
    if len > 2 {
        y
    } else if y < 50.0 {
        2000.0 + y
    } else if y < 100.0 {
        1900.0 + y
    } else {
        y
    }
}

fn parse_date(s: &str) -> f64 {
    let s = s.trim();
    match parse_iso(s) {
        Some(v) => v,
        None => parse_legacy(s),
    }
}

/// `parse_date` of a string of the script's, paid for.
fn date_of_text(vm: &mut Vm, s: Handle<Str>) -> R<f64> {
    let len = u64::from(vm.heap.str_len(s));
    vm.heap.budget.charge(2 * Budget::read_fuel(len))?;
    // In UTF-8, and a word of it in lower case.
    let text = vm.flat_in_room(s)?;
    vm.room_beside(Value::String(s), 4 * len);
    vm.heap.budget.check_fits(4 * len)?;
    let s = text.to_rust_string();
    Ok(parse_date(&s))
}

// ---- the object ------------------------------------------------------------------

/// The time value of `this`, which must be a Date.
fn this_time(vm: &mut Vm, this: Value) -> R<f64> {
    if let Value::Object(o) = this {
        if let Class::Date(t) = vm.heap.class(o) {
            return Ok(*t);
        }
    }
    Err(vm.type_error("this is not a Date object"))
}

fn set_this_time(vm: &mut Vm, this: Value, t: f64) {
    if let Value::Object(o) = this {
        vm.heap.set_class(o, Class::Date(t));
    }
}

impl Vm {
    /// Have the clock stand still at this time, in milliseconds since the epoch.
    pub fn set_now(&mut self, ms: f64) {
        // NaN, for a time no `Date` can hold, becomes 0.
        self.clock = Clock::Fixed(time_clip(ms) as i64);
    }

    pub(super) fn install_date(&mut self) -> R<()> {
        let proto = self.realm.date_proto;
        let ctor = self.constructor("Date", 7, date_ctor, proto)?;
        self.mark_lazy(ctor);
        self.method(ctor, "now", 0, date_now)?;
        self.method(ctor, "parse", 1, date_parse)?;
        self.method(ctor, "UTC", 7, date_utc)?;
        for (name, len, f) in [
            ("getDate", 0, get_date as NativeFn),
            ("getDay", 0, get_day),
            ("getFullYear", 0, get_full_year),
            ("getHours", 0, get_hours),
            ("getMilliseconds", 0, get_ms),
            ("getMinutes", 0, get_minutes),
            ("getMonth", 0, get_month),
            ("getSeconds", 0, get_seconds),
            ("getTime", 0, get_time),
            ("getTimezoneOffset", 0, get_tz_offset),
            ("getUTCDate", 0, get_date),
            ("getUTCDay", 0, get_day),
            ("getUTCFullYear", 0, get_full_year),
            ("getUTCHours", 0, get_hours),
            ("getUTCMilliseconds", 0, get_ms),
            ("getUTCMinutes", 0, get_minutes),
            ("getUTCMonth", 0, get_month),
            ("getUTCSeconds", 0, get_seconds),
            ("getYear", 0, get_year),
            ("valueOf", 0, get_time),
            ("setDate", 1, set_date),
            ("setFullYear", 3, set_full_year),
            ("setHours", 4, set_hours),
            ("setMilliseconds", 1, set_ms),
            ("setMinutes", 3, set_minutes),
            ("setMonth", 2, set_month),
            ("setSeconds", 2, set_seconds),
            ("setTime", 1, set_time),
            ("setUTCDate", 1, set_date),
            ("setUTCFullYear", 3, set_full_year),
            ("setUTCHours", 4, set_hours),
            ("setUTCMilliseconds", 1, set_ms),
            ("setUTCMinutes", 3, set_minutes),
            ("setUTCMonth", 2, set_month),
            ("setUTCSeconds", 2, set_seconds),
            ("setYear", 1, set_year),
            ("toDateString", 0, to_date_string),
            ("toISOString", 0, to_iso_string),
            ("toJSON", 1, to_json),
            ("toLocaleDateString", 0, to_locale_date_string),
            ("toLocaleString", 0, to_locale_string),
            ("toLocaleTimeString", 0, to_locale_time_string),
            ("toString", 0, to_string),
            ("toTimeString", 0, to_time_string),
        ] {
            self.method(proto, name, len, f)?;
        }
        // `toGMTString` is the very function `toUTCString` is.
        let utc = self.method(proto, "toUTCString", 0, to_utc_string)?;
        let gmt = self.heap.intern_permanent("toGMTString")?;
        self.heap.define(proto, gmt, Value::Object(utc), HIDDEN)?;
        let tp = self.native("[Symbol.toPrimitive]", 1, date_to_primitive, false)?;
        self.heap.define(
            proto,
            self.realm.sym.to_primitive,
            Value::Object(tp),
            PropFlags(PropFlags::CONFIGURABLE),
        )?;
        Ok(())
    }

    fn date_string_value(&mut self, s: String) -> R<Value> {
        self.new_str(&s)
    }
}

/// `Date(...)` and `new Date(...)`.
fn date_ctor(vm: &mut Vm, this: Value, args: Argv, construct: bool) -> R<Value> {
    let nt = vm.take_new_target(construct);
    if !construct {
        let t = vm.now_ms()?;
        let f = fields(t);
        return vm.date_string_value(format!("{} {}", date_string(&f), time_string(&f)));
    }
    let tv = match args.len {
        0 => vm.now_ms()?,
        1 => {
            let v = vm.arg(args, 0);
            let existing = match v {
                Value::Object(o) => match vm.heap.class(o) {
                    Class::Date(t) => Some(*t),
                    _ => None,
                },
                _ => None,
            };
            match existing {
                Some(t) => t,
                None => {
                    let p = vm.to_primitive(v, Hint::Default)?;
                    match p {
                        Value::String(s) => date_of_text(vm, s)?,
                        _ => time_clip(vm.to_number(p)?),
                    }
                }
            }
        }
        _ => {
            let n = components(vm, args)?;
            time_clip(n)
        }
    };
    if let Value::Object(o) = this {
        vm.proto_from_nt_for(o, nt, vm.realm.date_proto)?;
    }
    set_this_time(vm, this, tv);
    Ok(this)
}

/// The time value `new Date(y, m, ...)` and `Date.UTC(y, m, ...)` name.
fn components(vm: &mut Vm, args: Argv) -> R<f64> {
    let mut v = [f64::NAN, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
    for (i, slot) in v.iter_mut().enumerate().take(args.len.min(7)) {
        *slot = vm.to_number(vm.arg(args, i))?;
    }
    if args.len == 0 {
        v[0] = f64::NAN;
    }
    let y = v[0];
    let yi = to_integer_of(y);
    let year = if !y.is_nan() && (0.0..=99.0).contains(&yi) {
        1900.0 + yi
    } else {
        y
    };
    Ok(make_date(make_day(year, v[1], v[2]), make_time(v[3], v[4], v[5], v[6])))
}

fn to_integer_of(n: f64) -> f64 {
    if n.is_nan() {
        0.0
    } else {
        to_int(n)
    }
}

fn date_now(vm: &mut Vm, _: Value, _: Argv, _: bool) -> R<Value> {
    Ok(Value::Number(vm.now_ms()?))
}

fn date_parse(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    let s = vm.to_string(vm.arg(args, 0))?;
    Ok(Value::Number(date_of_text(vm, s)?))
}

fn date_utc(vm: &mut Vm, _: Value, args: Argv, _: bool) -> R<Value> {
    Ok(Value::Number(time_clip(components(vm, args)?)))
}

macro_rules! getter {
    ($name:ident, |$f:ident| $e:expr) => {
        fn $name(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
            let t = this_time(vm, this)?;
            if t.is_nan() {
                return Ok(Value::Number(f64::NAN));
            }
            let $f = fields(t);
            Ok(Value::Number($e as f64))
        }
    };
}

getter!(get_date, |f| f.date);
getter!(get_day, |f| f.weekday);
getter!(get_full_year, |f| f.year);
getter!(get_hours, |f| f.hour);
getter!(get_ms, |f| f.ms);
getter!(get_minutes, |f| f.min);
getter!(get_month, |f| f.month);
getter!(get_seconds, |f| f.sec);
getter!(get_year, |f| f.year - 1900);

fn get_time(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    Ok(Value::Number(this_time(vm, this)?))
}

fn get_tz_offset(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let t = this_time(vm, this)?;
    Ok(Value::Number(if t.is_nan() { f64::NAN } else { 0.0 }))
}

/// A setter of the time of day, starting at component `first` (0 hours to 3 milliseconds).
fn set_time_part(vm: &mut Vm, this: Value, args: Argv, first: usize) -> R<Value> {
    let t = this_time(vm, this)?;
    let mut given = [None; 4];
    for i in 0..(4 - first) {
        if i == 0 || i < args.len {
            given[first + i] = Some(vm.to_number(vm.arg(args, i))?);
        }
    }
    if t.is_nan() {
        return Ok(Value::Number(f64::NAN));
    }
    let f = fields(t);
    let cur = [f.hour, f.min, f.sec, f.ms];
    let p: [f64; 4] = std::array::from_fn(|k| given[k].unwrap_or(cur[k] as f64));
    let u = time_clip(make_date(day(t), make_time(p[0], p[1], p[2], p[3])));
    set_this_time(vm, this, u);
    Ok(Value::Number(u))
}

fn set_hours(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    set_time_part(vm, this, args, 0)
}
fn set_minutes(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    set_time_part(vm, this, args, 1)
}
fn set_seconds(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    set_time_part(vm, this, args, 2)
}
fn set_ms(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    set_time_part(vm, this, args, 3)
}

/// A setter of the calendar date, starting at component `first` (0 year, 1 month, 2 date).
fn set_date_part(vm: &mut Vm, this: Value, args: Argv, first: usize) -> R<Value> {
    let mut t = this_time(vm, this)?;
    let mut given = [None; 3];
    for i in 0..(3 - first) {
        if i == 0 || i < args.len {
            given[first + i] = Some(vm.to_number(vm.arg(args, i))?);
        }
    }
    if t.is_nan() {
        if first != 0 {
            return Ok(Value::Number(f64::NAN));
        }
        t = 0.0;
    }
    let f = fields(t);
    let cur = [f.year, f.month, f.date];
    let p: [f64; 3] = std::array::from_fn(|k| given[k].unwrap_or(cur[k] as f64));
    let u = time_clip(make_date(make_day(p[0], p[1], p[2]), time_within_day(t)));
    set_this_time(vm, this, u);
    Ok(Value::Number(u))
}

fn set_full_year(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    set_date_part(vm, this, args, 0)
}
fn set_month(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    set_date_part(vm, this, args, 1)
}
fn set_date(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    set_date_part(vm, this, args, 2)
}

fn set_time(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    this_time(vm, this)?;
    let n = vm.to_number(vm.arg(args, 0))?;
    let u = time_clip(n);
    set_this_time(vm, this, u);
    Ok(Value::Number(u))
}

fn set_year(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let mut t = this_time(vm, this)?;
    let y = vm.to_number(vm.arg(args, 0))?;
    if t.is_nan() {
        t = 0.0;
    }
    if y.is_nan() {
        set_this_time(vm, this, f64::NAN);
        return Ok(Value::Number(f64::NAN));
    }
    let yi = to_int(y);
    let year = if (0.0..=99.0).contains(&yi) { 1900.0 + yi } else { y };
    let f = fields(t);
    let u = time_clip(make_date(
        make_day(year, f.month as f64, f.date as f64),
        time_within_day(t),
    ));
    set_this_time(vm, this, u);
    Ok(Value::Number(u))
}

/// A string form of `this`, or `Invalid Date`.
fn render(vm: &mut Vm, this: Value, form: fn(&Fields) -> String) -> R<Value> {
    let t = this_time(vm, this)?;
    let s = if t.is_nan() {
        "Invalid Date".to_string()
    } else {
        form(&fields(t))
    };
    vm.new_str(&s)
}

fn to_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    render(vm, this, |f| format!("{} {}", date_string(f), time_string(f)))
}
fn to_date_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    render(vm, this, date_string)
}
fn to_time_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    render(vm, this, time_string)
}
fn to_utc_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    render(vm, this, utc_string)
}
fn to_locale_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    render(vm, this, |f| format!("{}, {}", locale_date(f), locale_time(f)))
}
fn to_locale_date_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    render(vm, this, locale_date)
}
fn to_locale_time_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    render(vm, this, locale_time)
}

fn to_iso_string(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let t = this_time(vm, this)?;
    if t.is_nan() {
        return Err(vm.range_error("Date value is out of range"));
    }
    vm.new_str(&iso_string(&fields(t)))
}

/// `Date.prototype.toJSON`: generic, so it works on any object with a `toISOString`.
fn to_json(vm: &mut Vm, this: Value, _: Argv, _: bool) -> R<Value> {
    let o = vm.to_object(this)?;
    vm.with_root(Value::Object(o), |vm| {
        let tv = vm.to_primitive(Value::Object(o), Hint::Number)?;
        if let Value::Number(n) = tv {
            if !n.is_finite() {
                return Ok(Value::Null);
            }
        }
        let name = vm.heap.intern_permanent("toISOString")?;
        let f = vm.get_obj(o, Key::Atom(name), Value::Object(o))?;
        if !vm.is_callable(f) {
            return Err(vm.type_error("toISOString is not a function"));
        }
        vm.call_value(f, Value::Object(o), &[])
    })
}

/// `Date.prototype[@@toPrimitive](hint)`.
fn date_to_primitive(vm: &mut Vm, this: Value, args: Argv, _: bool) -> R<Value> {
    let Value::Object(o) = this else {
        return Err(vm.type_error("Date.prototype[Symbol.toPrimitive] called on non-object"));
    };
    let hint = vm.arg(args, 0);
    let string_first = match hint {
        Value::String(s) => match vm.short_text(s)?.as_str() {
            "string" | "default" => true,
            "number" => false,
            _ => return Err(vm.type_error("Invalid hint")),
        },
        _ => return Err(vm.type_error("Invalid hint")),
    };
    vm.ordinary_to_primitive(o, string_first)
}
