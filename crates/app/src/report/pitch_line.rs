//! The pitch of a phrase as a small line. The script of the page reads the figure under the
//! pointer from it.

use pt_domain::analysis::Segment;

use super::text;

/// In pixels, like everything else here.
const WIDTH: f64 = 260.0;
const HEIGHT: f64 = 44.0;
const PADDING: f64 = 4.0;
/// Where the line starts: the highest and the lowest figure are on its left.
const LEFT: f64 = 30.0;
/// Between the lowest point of the line and the bottom padding.
const ABOVE_AXIS: f64 = 8.0;
/// More would not be told apart.
const MAX_POINTS: usize = 80;

/// Nothing for a phrase without a pitch to draw.
pub(super) fn pitch_line(segment: &Segment) -> String {
    let track = &segment.f0_track;
    if track.len() < 2 {
        return String::new();
    }
    let step = track.len().div_ceil(MAX_POINTS);
    let shown = track.iter().step_by(step);
    let pitches = shown.clone().map(|&(_, hertz)| hertz);
    let low = pitches.clone().fold(f64::INFINITY, f64::min);
    let high = pitches.fold(f64::NEG_INFINITY, f64::max);

    let seconds = (segment.end - segment.start).max(1e-6);
    let range = (high - low).max(1.0);
    let width = WIDTH - LEFT - PADDING;
    let height = HEIGHT - 2.0 * PADDING - ABOVE_AXIS;
    let points: Vec<[f64; 4]> = shown
        .map(|&(time, hertz)| {
            let x = LEFT + (time - segment.start) / seconds * width;
            let y = PADDING + (1.0 - (hertz - low) / range) * height;
            [tenths(x), tenths(y), time, hertz]
        })
        .collect();
    let Some([last_x, last_y, ..]) = points.last() else {
        return String::new();
    };
    let line: Vec<_> = points
        .iter()
        .map(|[x, y, ..]| format!("{x:?},{y:?}"))
        .collect();
    format!(
        r#"<div class="sparkwrap">
<svg class="spark" width="{WIDTH}" height="{HEIGHT}" data-pts='{data}' role="img"
     aria-label="F0 contour of the segment, {low:.0} to {high:.0} Hz">
  <line class="axis" x1="{LEFT}" y1="{axis}" x2="{right}" y2="{axis}"/>
  <line class="cross" x1="0" x2="0" y1="{PADDING}" y2="{axis}"/>
  <text x="{figures}" y="{high_y}" text-anchor="end">{high:.0}</text>
  <text x="{figures}" y="{low_y}" text-anchor="end">{low:.0}</text>
  <polyline class="line" points="{line}"/>
  <circle class="pt" cx="{last_x:?}" cy="{last_y:?}" r="2.5"/>
</svg>
<div class="sparktip"></div>
</div>"#,
        // An array of numbers is written the same in JSON.
        data = text(&format!("{points:?}")),
        axis = HEIGHT - 6.0,
        right = WIDTH - PADDING,
        figures = LEFT - 4.0,
        high_y = PADDING + 8.0,
        low_y = HEIGHT - 8.0,
        line = line.join(" "),
    )
}

/// A tenth of a pixel is as fine as it needs to be.
fn tenths(pixels: f64) -> f64 {
    (pixels * 10.0).round_ties_even() / 10.0
}
