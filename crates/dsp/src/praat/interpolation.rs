//! Values between samples, and the exact place of a maximum.
//!
//! Positions count from 1, as in Praat: the minimizer's tolerance grows with the position, so
//! another origin would stop it somewhere else.

use std::f64::consts::PI;

/// Samples on each side used to place a maximum.
pub(super) const SINC_70: usize = 70;
pub(super) const SINC_700: usize = 700;

/// Value of the samples at position `x`, by sin(x)/x interpolation under a Hanning-like window
/// that reaches `max_depth` samples to each side, or fewer near an end.
pub(super) fn interpolate_sinc(y: &[f64], x: f64, max_depth: usize) -> f64 {
    let size = y.len();
    let at = |position: usize| y[position - 1];
    if size == 0 {
        return f64::NAN;
    }
    if x.is_nan() || x < 1.0 {
        return at(1);
    }
    if x > size as f64 {
        return at(size);
    }
    let left = x.floor() as usize;
    if x == left as f64 {
        return at(left);
    }
    let right = left + 1;
    let phase = x - left as f64;
    let depth = max_depth.min(left).min(size - left);
    match depth {
        0 => at((x + 0.5).floor() as usize),
        1 => at(left) + phase * (at(right) - at(left)),
        2 => {
            let (yl, yr) = (at(left), at(right));
            let slope_left = 0.5 * (yr - at(left - 1));
            let slope_right = 0.5 * (at(right + 1) - yl);
            let rest = right as f64 - x;
            yl * rest + yr * phase
                - phase
                    * rest
                    * (0.5 * (slope_right - slope_left)
                        + (phase - 0.5) * (slope_left + slope_right - 2.0 * (yr - yl)))
        }
        _ => {
            half_sinc(y[left - depth..left].iter().rev(), phase, depth)
                + half_sinc(y[left..left + depth].iter(), right as f64 - x, depth)
        }
    }
}

/// The share of the samples on one side, nearest first; `distance` is to the nearest one.
fn half_sinc<'a>(samples: impl Iterator<Item = &'a f64>, distance: f64, depth: usize) -> f64 {
    let mut a = PI * distance;
    let mut half_sine = 0.5 * a.sin();
    let reach = distance + depth as f64;
    let (mut sin_window, mut cos_window) = (a / reach).sin_cos();
    let (sin_step, cos_step) = (PI / reach).sin_cos();
    let mut total = 0.0;
    for y in samples {
        total += y * (half_sine / a * (1.0 + cos_window));
        a += PI;
        let next = cos_window * cos_step - sin_window * sin_step;
        sin_window = cos_window * sin_step + sin_window * cos_step;
        cos_window = next;
        half_sine = -half_sine;
    }
    total
}

/// The maximum around the sample at position `middle`: where it is and how high.
pub(super) fn improve_maximum(y: &[f64], middle: usize, depth: usize) -> (f64, f64) {
    if middle <= 1 {
        return (1.0, y[0]);
    }
    if middle >= y.len() {
        return (y.len() as f64, y[y.len() - 1]);
    }
    let (x, negated) = minimize(
        |x| -interpolate_sinc(y, x, depth),
        middle as f64 - 1.0,
        middle as f64 + 1.0,
        1e-10,
    );
    (x, -negated)
}

/// Brent's minimizer between `a` and `b`: where the minimum is, and its value.
fn minimize(f: impl Fn(f64) -> f64, mut a: f64, mut b: f64, tolerance: f64) -> (f64, f64) {
    const GOLDEN: f64 = 1.0 - 0.618_033_988_749_894_9;
    const MAX_ITERATIONS: usize = 60;
    let sqrt_epsilon = f64::EPSILON.sqrt();

    // The best point so far, the second best, and the previous second best.
    let mut x = a + GOLDEN * (b - a);
    let mut fx = f(x);
    let (mut w, mut fw) = (x, fx);
    let (mut v, mut fv) = (x, fx);

    for _ in 0..MAX_ITERATIONS {
        let middle = (a + b) / 2.0;
        let accuracy = sqrt_epsilon * x.abs() + tolerance / 3.0;
        if (x - middle).abs() + (b - a) / 2.0 <= 2.0 * accuracy {
            break;
        }

        let mut step = GOLDEN * if x < middle { b - x } else { a - x };
        // A parabola through the three points, when it lands inside and well away from the ends.
        if (x - w).abs() >= accuracy {
            let t = (x - w) * (fx - fv);
            let mut q = (x - v) * (fx - fw);
            let mut p = (x - v) * q - (x - w) * t;
            q = 2.0 * (q - t);
            if q > 0.0 {
                p = -p;
            } else {
                q = -q;
            }
            if p.abs() < (step * q).abs()
                && p > q * (a - x + 2.0 * accuracy)
                && p < q * (b - x - 2.0 * accuracy)
            {
                step = p / q;
            }
        }
        if step.abs() < accuracy {
            step = if step > 0.0 { accuracy } else { -accuracy };
        }

        let t = x + step;
        let ft = f(t);
        if ft <= fx {
            if t < x {
                b = x;
            } else {
                a = x;
            }
            (v, w, x) = (w, x, t);
            (fv, fw, fx) = (fw, fx, ft);
        } else {
            if t < x {
                a = t;
            } else {
                b = t;
            }
            if ft <= fw || w == x {
                (v, w) = (w, t);
                (fv, fw) = (fw, ft);
            } else if ft <= fv || v == x || v == w {
                (v, fv) = (t, ft);
            }
        }
    }
    (x, fx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cosine(period: f64) -> Vec<f64> {
        (0..201)
            .map(|i| (2.0 * PI * f64::from(i) / period).cos())
            .collect()
    }

    #[test]
    fn the_curve_goes_through_the_samples() {
        let y = [3.0, 1.0, 4.0, 1.0, 5.0];
        for (i, v) in y.iter().enumerate() {
            assert_eq!(interpolate_sinc(&y, i as f64 + 1.0, 30), *v);
        }
        assert_eq!(interpolate_sinc(&y, 0.2, 30), 3.0);
        assert_eq!(interpolate_sinc(&y, 9.0, 30), 5.0);
        assert!(interpolate_sinc(&[], 1.0, 30).is_nan());
    }

    #[test]
    fn a_maximum_between_two_samples_is_found() {
        // Peaks at 40.4 samples and its multiples; positions count from 1.
        let y = cosine(40.4);
        let (x, height) = improve_maximum(&y, 1 + 81, SINC_70);
        assert!((x - 1.0 - 80.8).abs() < 1e-4, "{x}");
        assert!((height - 1.0).abs() < 1e-4, "{height}");
    }

    #[test]
    fn shallow_interpolation_near_an_end() {
        let y = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0];
        assert_eq!(interpolate_sinc(&y, 2.5, 1), 1.5);
        assert!((interpolate_sinc(&y, 2.5, 2) - 1.5).abs() < 1e-12);
        assert_eq!(interpolate_sinc(&y, 2.5, 0), 2.0);
    }
}
