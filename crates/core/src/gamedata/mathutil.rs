//! Number helpers shared by the data build, with JavaScript's rounding so that generated numbers
//! compare exactly with the level table's.

pub type Vector = [f64; 3];
pub type Quaternion = [f64; 4];

/// `Number(value.toFixed(places))`: the value rounded to `places` decimals, halves rounded up on the
/// exact binary value (what JavaScript does, which differs from a half-to-even rounding on ties).
pub fn round_to(value: f64, places: usize) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return value;
    }
    if value.abs() >= 1e21 {
        return value;
    }
    // the exact decimal expansion of the magnitude, long enough to decide any tie that can occur here
    let text = format!("{:.*}", 90, value.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut digits: Vec<u8> = whole.bytes().map(|b| b - b'0').collect();
    let point = digits.len();
    digits.extend(fraction.bytes().map(|b| b - b'0'));
    let keep = point + places;
    let round_up = digits.get(keep).map(|&d| d >= 5).unwrap_or(false);
    digits.truncate(keep);
    if round_up {
        let mut i = keep;
        loop {
            if i == 0 {
                digits.insert(0, 1);
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let point = digits.len() - places;
    let mut out = String::new();
    for (i, d) in digits.iter().enumerate() {
        if i == point {
            out.push('.');
        }
        out.push((b'0' + d) as char);
    }
    if point == 0 {
        out.insert(0, '0');
    }
    let rounded: f64 = out.parse().unwrap_or(value);
    if value < 0.0 {
        -rounded
    } else {
        rounded
    }
}

pub fn round_vector(vector: Vector, places: usize) -> Vector {
    [round_to(vector[0], places), round_to(vector[1], places), round_to(vector[2], places)]
}

pub fn round_vector4(vector: Quaternion, places: usize) -> Quaternion {
    [round_to(vector[0], places), round_to(vector[1], places), round_to(vector[2], places), round_to(vector[3], places)]
}

/// The remainder of a floored division: it takes the sign of the divisor.
pub fn modulo(dividend: f64, divisor: f64) -> f64 {
    let remainder = dividend % divisor;
    if remainder != 0.0 && (remainder < 0.0) != (divisor < 0.0) {
        remainder + divisor
    } else {
        remainder
    }
}

pub fn imodulo(dividend: i64, divisor: i64) -> i64 {
    dividend.rem_euclid(divisor)
}

/// `Math.round`: halves toward positive infinity.
pub fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// Lists of numbers by their first element, then their second, and so on.
pub fn compare_number_lists(first: &[f64], second: &[f64]) -> std::cmp::Ordering {
    for (a, b) in first.iter().zip(second.iter()) {
        if a != b {
            return a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal);
        }
    }
    std::cmp::Ordering::Equal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_like_to_fixed() {
        assert_eq!(round_to(0.25, 1), 0.3);
        assert_eq!(round_to(12.125, 2), 12.13);
        assert_eq!(round_to(-12.125, 2), -12.13);
        assert_eq!(round_to(1.005, 2), 1.0); // 1.005 is below 1.005 in binary
        assert_eq!(round_to(81.0, 3), 81.0);
        assert_eq!(round_to(0.0625, 3), 0.063);
        assert_eq!(round_to(99.9996, 3), 100.0);
        assert_eq!(round_to(0.0004, 3), 0.0);
    }

    #[test]
    fn modulo_takes_divisor_sign() {
        assert_eq!(modulo(-1.0, 190.0), 189.0);
        assert_eq!(modulo(190.0, 190.0), 0.0);
        assert_eq!(js_round(-0.5), 0.0);
        assert_eq!(js_round(2.5), 3.0);
    }
}

/// `Math.hypot(x, y)` as V8 computes it (scaled Kahan summation), so that distance ties sort the same way.
pub fn js_hypot(x: f64, y: f64) -> f64 {
    let (ax, ay) = (x.abs(), y.abs());
    let max = ax.max(ay);
    if max == 0.0 {
        return 0.0;
    }
    let mut sum = 0.0f64;
    let mut compensation = 0.0f64;
    for value in [ax, ay] {
        let n = value / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}
