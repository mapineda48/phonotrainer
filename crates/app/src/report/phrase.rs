//! A phrase: how it sounds as a whole, its words, and the table with the detail of each.

use pt_domain::analysis::{Contour, F0Stats, IntonationUnit, Segment};
use pt_phonetics::reference::unit_label;

use super::{pitch_line::pitch_line, signed, text, word::Spoken};

pub(super) fn card(segment: &Segment) -> String {
    let words = Spoken::all(segment);
    format!(
        r#"<div class="card">
  <div class="seg-head">
    <span class="seg-time">{start:.2}–{end:.2} s</span>
    <span class="f0meta">{melody}</span>
  </div>
  <div class="text">{words}</div>
  {units}
  {pitch}
  {table}
</div>"#,
        start = segment.start,
        end = segment.end,
        melody = text(&melody(segment)),
        words = words.iter().map(Spoken::in_text).collect::<String>(),
        units = units(&segment.intonation_units),
        pitch = pitch_line(segment),
        table = table(&words, !segment.prominence.is_empty()),
    )
}

fn melody(segment: &Segment) -> String {
    let stats = &segment.f0_stats;
    let pitch = match stats.mean {
        Some(mean) => format!(
            "mean F0 {mean:.0} Hz · {} · {}",
            range(stats),
            ending(stats.final_contour, stats.final_slope_st)
        ),
        None => "F0 —".to_owned(),
    };
    match &segment.rhythm {
        Some(rhythm) => format!("{pitch} · rhythm nPVI {:.1} (approximate)", rhythm.npvi),
        None => pitch,
    }
}

/// In semitones, which older documents lack. Neither is there when too little of the phrase has
/// a voice.
fn range(stats: &F0Stats) -> String {
    match (stats.range_st, stats.range) {
        (Some(semitones), _) => format!("range {semitones:.1} st"),
        (None, Some(hertz)) => format!("range {hertz:.0} Hz"),
        (None, None) => "range —".to_owned(),
    }
}

const fn arrow(contour: Contour) -> &'static str {
    match contour {
        Contour::Rising => "↗ rising",
        Contour::Falling => "↘ falling",
        Contour::Flat => "→ flat",
    }
}

fn ending(contour: Contour, slope: Option<f64>) -> String {
    let arrow = arrow(contour);
    match slope {
        Some(slope) => format!("{arrow} ({} st/s)", signed(slope)),
        None => arrow.to_owned(),
    }
}

/// How each one ends next to how its type is expected to end. Words say it, not a color.
fn units(units: &[IntonationUnit]) -> String {
    if units.is_empty() {
        return String::new();
    }
    let items: String = units.iter().map(unit).collect();
    format!(r#"<ul class="units">{items}</ul>"#)
}

fn unit(unit: &IntonationUnit) -> String {
    let kind = unit_label(unit.kind);
    let verdict = match (unit.expected_contour, unit.matches_expected) {
        (None, _) => String::new(),
        (Some(_), Some(true)) => format!(" · ✓ as expected for a {kind}"),
        (Some(expected), _) => {
            format!(" · ✗ a {kind} is expected to end {}", arrow(expected))
        }
    };
    let uptalk = if unit.uptalk {
        r#" <span class="tag">uptalk</span>"#
    } else {
        ""
    };
    format!(
        r#"<li><span class="tag">{kind}</span> <span class="utext">“{said}”</span> {ending}{verdict}{uptalk}</li>"#,
        kind = text(kind),
        said = text(&unit.text),
        ending = text(&ending(unit.final_contour, unit.final_slope_st)),
        verdict = text(&verdict),
    )
}

/// Older documents have no prominence, and then there is no column for it.
fn table(words: &[Spoken<'_>], has_prominence: bool) -> String {
    let rows: String = words.iter().map(|word| word.row(has_prominence)).collect();
    let prominence = if has_prominence {
        "<th>prominence</th>"
    } else {
        ""
    };
    format!(
        "<details><summary>Word-by-word detail</summary><table><tr><th>t (s)</th><th>word</th>\
         <th>dictionary</th><th>aligned canonical</th><th>realized</th><th>phenomena</th>\
         {prominence}</tr>{rows}</table></details>"
    )
}
