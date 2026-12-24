//! IEEE 754 binary16, the element type of `Float16Array`. Both conversions are integer operations
//! on the bit patterns, so they give the same bits on every target and need no float16 hardware
//! or compiler support.

/// The one bit pattern a NaN is stored as.
pub const NAN: u16 = 0x7e00;
const INFINITY: u16 = 0x7c00;
const F64_INFINITY: u64 = 0x7ff0_0000_0000_0000;
/// 65520: halfway between the largest finite value (65504) and the next step. The tie goes to the
/// even neighbour, which is Infinity.
const OVERFLOW: u64 = 0x40ef_fe00_0000_0000;
/// 2^-14, the smallest normal value.
const MIN_NORMAL: u64 = 0x3f10_0000_0000_0000;
/// 2^-25: halfway between 0 and the smallest subnormal. The tie goes to 0.
const UNDERFLOW: u64 = 0x3e60_0000_0000_0000;
const FRACTION: u64 = (1 << 52) - 1;

/// The nearest binary16 value to `x`, ties to even, as its bits. It rounds once, straight from the
/// 53-bit significand: going through `f32` would round twice.
pub fn from_f64(x: f64) -> u16 {
    let bits = x.to_bits();
    let sign = (bits >> 48) as u16 & 0x8000;
    let abs = bits & (u64::MAX >> 1);
    if abs > F64_INFINITY {
        return NAN;
    }
    if abs >= OVERFLOW {
        return sign | INFINITY;
    }
    if abs <= UNDERFLOW {
        return sign;
    }
    // The magnitude is `m` with its low `shift` bits rounded away. For a normal result `m` still
    // holds the exponent (rebased from 1023 to 15), so a carry out of the fraction lands in it, and
    // for a subnormal one a carry out of the ten bits makes the smallest normal value.
    let (m, shift) = if abs >= MIN_NORMAL {
        (abs - ((1023 - 15) << 52), 42)
    } else {
        // `x` is `m * 2^(e - 1075)`, wanted in units of 2^-24.
        let e = abs >> 52;
        ((abs & FRACTION) | (1 << 52), 1051 - e)
    };
    let kept = m >> shift;
    let lost = m & ((1 << shift) - 1);
    let half = 1 << (shift - 1);
    let up = lost > half || (lost == half && kept & 1 == 1);
    sign | (kept + u64::from(up)) as u16
}

/// The value of the binary16 bits `h`, exactly. Every NaN reads as the one canonical NaN.
pub fn to_f64(h: u16) -> f64 {
    let sign = u64::from(h & 0x8000) << 48;
    let exponent = u64::from(h >> 10 & 0x1f);
    let fraction = u64::from(h & 0x3ff);
    let magnitude = match (exponent, fraction) {
        (0, 0) => 0,
        // Subnormal, `fraction * 2^-24`: its top bit becomes the implicit one of the result.
        (0, _) => {
            let top = u64::from(fraction.ilog2());
            (1023 - 24 + top) << 52 | (fraction << (52 - top) & FRACTION)
        }
        (0x1f, 0) => F64_INFINITY,
        (0x1f, _) => return f64::NAN,
        _ => (exponent + 1023 - 15) << 52 | fraction << 42,
    };
    f64::from_bits(sign | magnitude)
}
