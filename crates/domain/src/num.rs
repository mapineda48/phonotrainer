//! Rounding as the analysis document stores it.

/// Round to `digits` decimals from the exact binary value, ties to even: the decimal closest to
/// what is stored, so 2.675 (really 2.67499…) gives 2.67.
pub fn round_to(value: f64, digits: usize) -> f64 {
    if !value.is_finite() {
        return value;
    }
    format!("{value:.digits$}").parse().unwrap_or(value)
}

/// Milliseconds: the precision of every time in the document.
pub fn round_ms(seconds: f64) -> f64 {
    round_to(seconds, 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_from_the_exact_binary_value() {
        assert_eq!(round_to(2.675, 2), 2.67);
        assert_eq!(round_to(0.5, 0), 0.0);
        assert_eq!(round_to(1.5, 0), 2.0);
        assert_eq!(round_to(0.125, 2), 0.12);
        assert_eq!(round_ms(1.234_567), 1.235);
        assert!(round_to(f64::NAN, 1).is_nan());
    }
}
