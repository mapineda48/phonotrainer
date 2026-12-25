//! The report of an analysis: one page with everything it needs inside, to read, keep or send
//! without the application. It is made from the document whenever it is asked for, so there is no
//! old one to fall behind.
//!
//! Its parts are strings of HTML. Whatever comes from the document goes through [`text`] on the
//! way into one. Figures that are positions are written with `{:?}`, which keeps the decimals of
//! a whole number.

mod legend;
mod phrase;
mod pitch_line;
mod reduction;
mod word;

use std::cmp::Reverse;

use pt_domain::{
    Analysis, Family, Phenomenon,
    analysis::{DialogueSeparation, Meta, Summary},
};
use pt_phonetics::{metrics::engine_of, reference};

const STYLE: &str = include_str!("page.css");
const SCRIPT: &str = include_str!("page.js");

/// What the figures of each engine can and cannot be trusted for. The license of the first is
/// not decoration: what it was trained on is not free for every use.
const TIMIT61: &str = "narrow TIMIT-61 recognizer; the canonical is the CMUdict citation form, \
                       aligned on the same model. Trained on TIMIT (LDC93S1), which the LDC \
                       licenses for non-commercial research; the weights are Apache-2.0.";
const ESPEAK: &str = "recognizer trained on espeak-ng pronunciations: it tends to hear the \
                      dictionary form, so weak forms and glottal stops are under-reported.";

/// The page, in UTF-8.
pub fn render(analysis: &Analysis) -> String {
    let Analysis {
        meta,
        segments,
        summary,
    } = analysis;
    let mut words = segments.iter().flat_map(|segment| &segment.words);
    let has_scored_labels = words.any(|word| !word.variant_labels.is_empty());
    format!(
        r#"<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>PhonoTrainer — {source}</title>
<style>
{STYLE}</style>
<body class="viz-root">
<div class="wrap">
  <h1>PhonoTrainer</h1>
  <div class="meta">
    {source} · {duration:.1} s · language: {language}
    · {asr} + {phones}
    · v{version}
  </div>
  {provenance}
  {legend}
  {reduction}
  {counts}
  {phrases}
</div>
<script>
{SCRIPT}</script>
</body>
</html>"#,
        source = text(&meta.source),
        duration = meta.duration,
        language = text(&meta.language),
        asr = text(&meta.models.asr),
        phones = text(&meta.models.phones),
        version = text(&meta.phonotrainer_version),
        provenance = provenance(meta),
        legend = legend::card(has_scored_labels),
        reduction = reduction::card(analysis),
        counts = counts(summary),
        phrases = segments.iter().map(phrase::card).collect::<String>(),
    )
}

/// Text as the content of an element or the value of an attribute.
fn text(plain: &str) -> String {
    let mut html = String::with_capacity(plain.len());
    for character in plain.chars() {
        match character {
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            '"' => html.push_str("&quot;"),
            '\'' => html.push_str("&#x27;"),
            other => html.push(other),
        }
    }
    html
}

/// +8.7 or −8.0, with the sign for a minus and not a hyphen.
fn signed(figure: f64) -> String {
    format!("{figure:+.1}").replace('-', "−")
}

/// The name of a family in the variables of the style sheet.
const fn color(family: Family) -> &'static str {
    match family {
        Family::Reduction => "reduction",
        Family::Td => "td",
        Family::Assimilation => "assimilation",
        Family::Boundary => "boundary",
    }
}

/// Which recognizer heard the phones, and what audio it heard.
fn provenance(meta: &Meta) -> String {
    let lines = [
        Some(engine(meta)),
        meta.dialogue_separation.as_ref().map(dialogue),
        meta.attraction.then(|| {
            "Phonetic attraction on: acoustic confusions were pulled toward the canonical form \
             (the tooltips show the raw phones)."
                .to_owned()
        }),
    ];
    let lines = lines.into_iter().flatten();
    let lines: String = lines
        .map(|line| format!("<div>{}</div>", text(&line)))
        .collect();
    format!(r#"<div class="prov">{lines}</div>"#)
}

fn engine(meta: &Meta) -> String {
    match engine_of(meta) {
        "timit61" => format!("Phone engine timit61: {TIMIT61}"),
        "espeak" => format!("Phone engine espeak: {ESPEAK}"),
        other => format!("Phone engine {other}"),
    }
}

fn dialogue(separation: &DialogueSeparation) -> String {
    let DialogueSeparation {
        applied,
        model,
        seconds,
        error,
        ..
    } = separation;
    match error {
        _ if *applied => {
            let model = model.as_deref().unwrap_or("htdemucs");
            let took = seconds.map(|seconds| format!(", {seconds:.0} s"));
            format!(
                "Dialogue separated from music and effects before the analysis ({model}{}); \
                 playback keeps the original mix.",
                took.unwrap_or_default()
            )
        }
        Some(error) => {
            format!("Dialogue separation failed ({error}): the original mix was analyzed.")
        }
        None => "Dialogue separation off: the original mix was analyzed.".to_owned(),
    }
}

/// How often each phenomenon was found, the most frequent first.
fn counts(summary: &Summary) -> String {
    let mut counts: Vec<_> = summary.phenomena_counts.iter().collect();
    counts.sort_by_key(|(_, count)| Reverse(**count));
    let Some(&(_, &most)) = counts.first() else {
        return r#"<div class="card">No phenomena detected.</div>"#.to_owned();
    };
    let rows: String = counts
        .into_iter()
        .map(|(&phenomenon, &count)| count_row(phenomenon, count, most))
        .collect();
    format!(r#"<div class="card"><strong>Phenomena detected</strong>{rows}</div>"#)
}

fn count_row(phenomenon: Phenomenon, count: u32, most: u32) -> String {
    let color = match phenomenon.family() {
        Some(family) => format!("var(--fam-{})", color(family)),
        None => "var(--ink-muted)".to_owned(),
    };
    let advice = reference::advice(phenomenon);
    format!(
        r#"<div class="sumrow"><span>{label}</span><div><div class="sumbar" style="width:{width:.0}%;background:{color}"></div></div><span class="n">{count}</span><span><span class="tag" title="{why}">{practice}</span></span></div>"#,
        label = text(reference::label(phenomenon)),
        width = (f64::from(count) / f64::from(most) * 100.0).max(2.0),
        why = text(advice.why),
        practice = text(advice.practice.label()),
    )
}
