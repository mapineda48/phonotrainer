//! How much of the recording is reduced, next to the norm of conversation.

use pt_domain::{
    Analysis,
    analysis::{Metrics, Ratio, Rhythm, VariantRatio},
};
use pt_phonetics::{
    metrics::{self, engine_of},
    reference::{Measure, Norm},
};

use super::text;

pub(super) fn card(analysis: &Analysis) -> String {
    let metrics = metrics::current(analysis);
    let engine = metrics.engine.as_deref();
    let engine = engine.unwrap_or_else(|| engine_of(&analysis.meta));
    let head = format!(
        "{} of {} words compared · {:.1} % low confidence · engine {engine}",
        metrics.words.analyzed,
        metrics.words.total,
        // There is none without words.
        metrics.words.low_confidence_pct.unwrap_or_default(),
    );
    let rows = Measure::ALL.map(|measure| row(measure, &metrics)).concat();
    let notes: String = notes(engine, metrics.rhythm.as_ref())
        .map(|note| format!(r#"<p class="note">{}</p>"#, text(&note)))
        .collect();
    format!(
        r#"<div class="card"><strong>How much of this clip is reduced</strong>
  <div class="note" style="margin-top:2px">{head}</div>
  <table><tr><th>measure</th><th>this clip</th><th></th><th>reference</th></tr>
  {rows}</table>
  {notes}
</div>"#,
        head = text(&head),
    )
}

fn notes(engine: &str, rhythm: Option<&Rhythm>) -> impl Iterator<Item = String> {
    let references = "The references are rates over corpora of spontaneous American conversation; a \
                      scripted or animated clip is not expected to match them. The band is the \
                      reference, the tick is this clip.";
    let espeak = "The espeak engine tends to hear the dictionary form, so weak forms and glottal \
                  stops are under-reported.";
    let rhythm = rhythm.map(|rhythm| {
        let varco = rhythm.varco.map(|varco| format!(" · Varco {varco:.1}"));
        format!(
            "Rhythm (approximate): nPVI {:.1}{} over {} intervals between syllable nuclei. They \
             come from the recognizer's peak timings, not measured durations: compare clips with \
             each other, not with published values.",
            rhythm.npvi,
            varco.unwrap_or_default(),
            rhythm.n_intervals,
        )
    });
    let espeak = (engine == "espeak").then(|| espeak.to_owned());
    [Some(references.to_owned()), espeak, rhythm]
        .into_iter()
        .flatten()
}

fn row(measure: Measure, metrics: &Metrics) -> String {
    let Ratio { count, of, pct } = ratio(measure, metrics);
    let norm = measure.norm();
    let (clip, meter) = match pct {
        Some(percent) => (
            format!(r#"{percent:.1} % <span class="muted">({count} of {of})</span>"#),
            meter(percent, norm.as_ref()),
        ),
        None => (
            r#"<span class="muted">— (no context in this clip)</span>"#.to_owned(),
            String::new(),
        ),
    };
    let scored = match measure {
        Measure::WeakForms => metrics.weak_forms.variant.as_ref().map(scored_forms),
        _ => None,
    };
    let reference = match norm {
        Some(norm) => format!(
            r#"{} <span class="muted" title="{}">{}</span>"#,
            text(norm.display),
            text(norm.source),
            text(norm.cite)
        ),
        None => r#"<span class="muted">—</span>"#.to_owned(),
    };
    format!(
        "<tr><td>{label}{scored}</td><td class='num'>{clip}</td><td>{meter}</td>\
         <td>{reference}</td></tr>",
        label = text(measure.label()),
        scored = scored.unwrap_or_default(),
    )
}

const fn ratio(measure: Measure, metrics: &Metrics) -> Ratio {
    match measure {
        Measure::Deviate => metrics.deviate,
        Measure::SegmentLoss => metrics.segment_loss,
        Measure::SyllableLoss => metrics.syllable_loss,
        Measure::SchwaShare => metrics.schwa_share,
        Measure::FunctionWords => metrics.function_words,
        Measure::WeakForms => metrics.weak_forms.greedy,
        Measure::Flapping => metrics.flapping,
        Measure::GlottalBeforeSyllabicN => metrics.glottal_before_syllabic_n,
        Measure::GlottalPrevocalic => metrics.glottal_prevocalic,
    }
}

/// What the espeak engine found by scoring both forms of each function word.
fn scored_forms(forms: &VariantRatio) -> String {
    format!(
        r#"<div class="muted">form scoring: {:.1} % weak ({} weak · {} strong · {} uncertain)</div>"#,
        forms.pct.unwrap_or_default(),
        forms.weak,
        forms.strong,
        forms.uncertain,
    )
}

/// A scale of 0 to 100 % with a tick for this recording over a band for the norm.
fn meter(percent: f64, norm: Option<&Norm>) -> String {
    let title = match norm {
        Some(Norm { display, cite, .. }) => {
            format!("this clip {percent:.1} % · reference {display} ({cite})")
        }
        None => format!("this clip {percent:.1} %"),
    };
    format!(
        r#"<span class="meter" role="img" aria-label="{title}" title="{title}">{band}<span class="val" style="left:{left:?}%"></span></span>"#,
        title = text(&title),
        band = norm.map(band).unwrap_or_default(),
        left = percent.clamp(0.0, 100.0),
    )
}

fn band(norm: &Norm) -> String {
    let low = norm.low;
    let high = norm.high.unwrap_or(100.0);
    let width = if high == low {
        // A single figure, centered on its place.
        "3px;margin-left:-1.5px".to_owned()
    } else {
        format!("{:?}%", high - low)
    };
    format!(r#"<span class="band" style="left:{low:?}%;width:{width}"></span>"#)
}
