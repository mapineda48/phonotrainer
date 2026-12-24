//! The statistics of numpy, with its rounding: results are stored to one to three decimals, and
//! a different order of additions is enough to move a tie.

/// Sum in the order of numpy's `add.reduce`: eight running sums over blocks of up to 128 values,
/// and halves above that.
pub(crate) fn sum(values: &[f64]) -> f64 {
    let n = values.len();
    if n < 8 {
        return values.iter().fold(-0.0, |total, v| total + v);
    }
    if n <= 128 {
        let (blocks, rest) = values.as_chunks::<8>();
        let mut lanes = [0.0; 8];
        for (i, block) in blocks.iter().enumerate() {
            for (lane, v) in lanes.iter_mut().zip(block) {
                *lane = if i == 0 { *v } else { *lane + v };
            }
        }
        let [a, b, c, d, e, f, g, h] = lanes;
        let total = ((a + b) + (c + d)) + ((e + f) + (g + h));
        return rest.iter().fold(total, |total, v| total + v);
    }
    let half = n / 2 - (n / 2) % 8;
    sum(&values[..half]) + sum(&values[half..])
}

/// Sum that carries the rounding error along (Neumaier), as Python's own `sum` does.
pub(crate) fn compensated_sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut total = 0.0_f64;
    let mut lost = 0.0;
    for value in values {
        let next = total + value;
        lost += if total.abs() >= value.abs() {
            (total - next) + value
        } else {
            (value - next) + total
        };
        total = next;
    }
    total + lost
}

/// `None` for no values.
pub(crate) fn mean(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| sum(values) / values.len() as f64)
}

/// Standard deviation of the values themselves (divided by n, not n − 1).
pub(crate) fn population_std(values: &[f64]) -> Option<f64> {
    let mean = mean(values)?;
    let squares: Vec<f64> = values.iter().map(|v| (v - mean) * (v - mean)).collect();
    Some((sum(&squares) / values.len() as f64).sqrt())
}

/// Values in ascending order, ready to be asked for quantiles.
pub(crate) struct Sorted(Vec<f64>);

impl Sorted {
    pub(crate) fn new(mut values: Vec<f64>) -> Self {
        values.sort_unstable_by(f64::total_cmp);
        Self(values)
    }

    /// Percentile with linear interpolation between neighbors. `None` for no values.
    pub(crate) fn percentile(&self, percent: f64) -> Option<f64> {
        let last = self.0.len().checked_sub(1)?;
        let index = last as f64 * (percent / 100.0);
        let below = index.floor();
        let weight = index - below;
        let a = self.0[(below as usize).min(last)];
        let b = self.0[(below as usize + 1).min(last)];
        // Interpolated from the nearer end, as numpy does.
        Some(if weight < 0.5 {
            a + (b - a) * weight
        } else {
            b - (b - a) * (1.0 - weight)
        })
    }

    pub(crate) fn median(&self) -> Option<f64> {
        let n = self.0.len();
        match n {
            0 => None,
            _ if n % 2 == 1 => Some(self.0[n / 2]),
            _ => Some((self.0[n / 2 - 1] + self.0[n / 2]) / 2.0),
        }
    }
}

/// Slope of the least-squares line through the points. `None` when they share one abscissa.
pub(crate) fn fitted_slope(points: &[(f64, f64)]) -> Option<f64> {
    let (xs, ys): (Vec<f64>, Vec<f64>) = points.iter().copied().unzip();
    let (mean_x, mean_y) = (mean(&xs)?, mean(&ys)?);
    let products: Vec<f64> = points
        .iter()
        .map(|(x, y)| (x - mean_x) * (y - mean_y))
        .collect();
    let squares: Vec<f64> = xs.iter().map(|x| (x - mean_x) * (x - mean_x)).collect();
    let spread = sum(&squares);
    (spread > 0.0).then(|| sum(&products) / spread)
}

/// Piecewise-linear interpolation through points in ascending order of `x`; the end values hold
/// outside them. `None` without points.
pub(crate) fn interpolate(points: &[(f64, f64)], x: f64) -> Option<f64> {
    let after = points.partition_point(|p| p.0 <= x);
    let Some(before) = after.checked_sub(1) else {
        return points.first().map(|p| p.1);
    };
    let (x0, y0) = points[before];
    let Some(&(x1, y1)) = points.get(after) else {
        return Some(y0);
    };
    if x0 == x {
        return Some(y0);
    }
    Some((y1 - y0) / (x1 - x0) * (x - x0) + y0)
}

/// Distance from one frequency to another, in semitones.
pub(crate) fn semitones_between(from_hz: f64, to_hz: f64) -> f64 {
    12.0 * (to_hz / from_hz).log2()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_interpolate_between_neighbors() {
        let values = Sorted::new(vec![4.0, 1.0, 3.0, 2.0]);
        assert_eq!(values.percentile(0.0), Some(1.0));
        assert_eq!(values.percentile(25.0), Some(1.75));
        assert_eq!(values.percentile(75.0), Some(3.25));
        assert_eq!(values.percentile(100.0), Some(4.0));
        assert_eq!(values.median(), Some(2.5));
        assert_eq!(Sorted::new(vec![7.0]).percentile(5.0), Some(7.0));
        assert_eq!(Sorted::new(Vec::new()).percentile(5.0), None);
        assert_eq!(Sorted::new(Vec::new()).median(), None);
    }

    #[test]
    fn the_deviation_is_of_the_population() {
        assert_eq!(population_std(&[1.0, 3.0]), Some(1.0));
        assert_eq!(population_std(&[]), None);
    }

    #[test]
    fn sums_of_every_block_size() {
        for n in [0_usize, 1, 7, 8, 9, 128, 129, 1000] {
            let values: Vec<f64> = (0..n).map(|v| v as f64).collect();
            assert_eq!(sum(&values), (n * n.saturating_sub(1) / 2) as f64);
        }
    }

    #[test]
    fn a_line_has_its_own_slope() {
        let line: Vec<_> = (0..20)
            .map(|i| (f64::from(i), 3.0 - 2.0 * f64::from(i)))
            .collect();
        assert!((fitted_slope(&line).unwrap() + 2.0).abs() < 1e-12);
        assert_eq!(fitted_slope(&[(1.0, 1.0), (1.0, 2.0)]), None);
        assert_eq!(fitted_slope(&[]), None);
    }

    #[test]
    fn interpolation_holds_the_end_values() {
        let points = [(1.0, 10.0), (2.0, 20.0)];
        assert_eq!(interpolate(&points, 0.0), Some(10.0));
        assert_eq!(interpolate(&points, 1.5), Some(15.0));
        assert_eq!(interpolate(&points, 2.0), Some(20.0));
        assert_eq!(interpolate(&points, 9.0), Some(20.0));
        assert_eq!(interpolate(&[], 1.0), None);
    }
}
