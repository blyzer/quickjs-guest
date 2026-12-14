//! String and libm symbols the C engine still calls.
//!
//! `memcpy`, `memset`, `memmove`, and `strlen` come from the Rust compiler
//! builtins. This module supplies the rest that used to be pulled out of
//! `wasi-libc`. `snprintf` and the other stdio entry points live in `fmt.c`
//! because they take a C `va_list`.

use std::ffi::c_char;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn strcmp(left: *const c_char, right: *const c_char) -> i32 {
    let mut a = left;
    let mut b = right;
    loop {
        let x = *a as u8;
        let y = *b as u8;
        if x != y {
            return i32::from(x) - i32::from(y);
        }
        if x == 0 {
            return 0;
        }
        a = a.add(1);
        b = b.add(1);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn strchr(start: *const c_char, needle: i32) -> *mut c_char {
    let want = needle as u8;
    let mut cursor = start;
    loop {
        let byte = *cursor as u8;
        if byte == want {
            return cursor as *mut c_char;
        }
        if byte == 0 {
            return std::ptr::null_mut();
        }
        cursor = cursor.add(1);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn strrchr(start: *const c_char, needle: i32) -> *mut c_char {
    let want = needle as u8;
    let mut cursor = start;
    let mut found = std::ptr::null_mut();
    loop {
        let byte = *cursor as u8;
        if byte == want {
            found = cursor as *mut c_char;
        }
        if byte == 0 {
            return found;
        }
        cursor = cursor.add(1);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memchr(start: *const u8, needle: i32, len: usize) -> *mut u8 {
    let want = needle as u8;
    let mut index = 0;
    while index < len {
        if *start.add(index) == want {
            return start.add(index) as *mut u8;
        }
        index += 1;
    }
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn strtod(start: *const c_char, end: *mut *mut c_char) -> f64 {
    if start.is_null() {
        return 0.0;
    }
    let mut cursor = start;
    while (*cursor as u8).is_ascii_whitespace() {
        cursor = cursor.add(1);
    }
    let token = cursor;
    if *cursor == b'+' as c_char || *cursor == b'-' as c_char {
        cursor = cursor.add(1);
    }
    let mut saw_digit = false;
    while (*cursor as u8).is_ascii_digit() {
        saw_digit = true;
        cursor = cursor.add(1);
    }
    if *cursor == b'.' as c_char {
        cursor = cursor.add(1);
        while (*cursor as u8).is_ascii_digit() {
            saw_digit = true;
            cursor = cursor.add(1);
        }
    }
    if *cursor == b'e' as c_char || *cursor == b'E' as c_char {
        let mut exponent = cursor.add(1);
        if *exponent == b'+' as c_char || *exponent == b'-' as c_char {
            exponent = exponent.add(1);
        }
        let exponent_start = exponent;
        while (*exponent as u8).is_ascii_digit() {
            exponent = exponent.add(1);
        }
        if exponent != exponent_start {
            cursor = exponent;
        }
    }
    if !saw_digit {
        if !end.is_null() {
            *end = start as *mut c_char;
        }
        return 0.0;
    }
    let len = cursor.offset_from(token) as usize;
    let bytes = std::slice::from_raw_parts(token as *const u8, len);
    let value = std::str::from_utf8(bytes)
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(0.0);
    if !end.is_null() {
        *end = cursor as *mut c_char;
    }
    value
}

#[unsafe(no_mangle)]
pub extern "C" fn acosh(value: f64) -> f64 {
    // Spelled out. Newer std forwards `f64::acosh` to the C symbol of the same
    // name, which is this function.
    if value > 268435456.0 {
        // x + sqrt(x*x - 1) overflows long before the logarithm does.
        return value.ln() + core::f64::consts::LN_2;
    }
    (value + ((value - 1.0).sqrt() * (value + 1.0).sqrt())).ln()
}

#[unsafe(no_mangle)]
pub extern "C" fn asinh(value: f64) -> f64 {
    let magnitude = value.abs();
    if magnitude > 268435456.0 {
        return (magnitude.ln() + core::f64::consts::LN_2).copysign(value);
    }
    let inverse = 1.0 / magnitude;
    (magnitude + (magnitude / (1.0f64.hypot(inverse) + inverse)))
        .ln_1p()
        .copysign(value)
}

#[unsafe(no_mangle)]
pub extern "C" fn atanh(value: f64) -> f64 {
    // Work on the magnitude so `1 - x` never grows toward 2 and loses the
    // distance to 1 that matters near the ends.
    let magnitude = value.abs();
    let half = if magnitude < 0.5 {
        let twice = magnitude + magnitude;
        0.5 * (twice + twice * magnitude / (1.0 - magnitude)).ln_1p()
    } else {
        0.5 * ((magnitude + magnitude) / (1.0 - magnitude)).ln_1p()
    };
    half.copysign(value)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn frexp(value: f64, exponent: *mut i32) -> f64 {
    if !exponent.is_null() {
        *exponent = 0;
    }
    if value == 0.0 || !value.is_finite() {
        return value;
    }
    let bits = value.to_bits();
    let magnitude = ((bits >> 52) & 0x7ff) as i32;
    if magnitude == 0 {
        let scaled = frexp(value * 2f64.powi(54), exponent);
        if !exponent.is_null() {
            *exponent -= 54;
        }
        return scaled;
    }
    if !exponent.is_null() {
        *exponent = magnitude - 1022;
    }
    let mantissa = (bits & 0x8000_0000_0000_0000) | (0x3fe << 52) | (bits & 0x000f_ffff_ffff_ffff);
    f64::from_bits(mantissa)
}

#[unsafe(no_mangle)]
pub extern "C" fn scalbn(value: f64, power: i32) -> f64 {
    if value == 0.0 || !value.is_finite() {
        return value;
    }
    let bits = value.to_bits();
    let magnitude = ((bits >> 52) & 0x7ff) as i32;
    if magnitude == 0 {
        return scalbn(value * 2f64.powi(54), power.saturating_sub(54));
    }
    let next = magnitude + power;
    if next >= 0x7ff {
        return if value.is_sign_negative() {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    if next <= 0 {
        return value * 2f64.powi(power);
    }
    f64::from_bits((bits & !(0x7ff << 52)) | ((next as u64) << 52))
}

/// `long` is 32 bits on wasm32.
#[unsafe(no_mangle)]
pub extern "C" fn lrint(value: f64) -> i32 {
    value.round_ties_even() as i32
}

unsafe extern "C" {
    fn qg_fmt_probe() -> i32;
}

/// Runs the C formatter, `strtod`, and libm checks. Returns 1 when they agree.
#[unsafe(no_mangle)]
pub extern "C" fn qg_libc_probe() -> i32 {
    unsafe { qg_fmt_probe() }
}
