//! Metrics added up over many analyses.

use indexmap::IndexMap;
use pt_domain::{
    Phenomenon,
    analysis::{FinalTOutcomes, Metrics, Ratio, Rhythm, VariantRatio, WeakForms, WordCounts},
};
use serde::Serialize;

use super::{
    DEFAULT_ENGINE, ESPEAK, METRICS_VERSION, per_100_words, pool_rhythm, ratio, sort_by_frequency,
    variant_ratio,
};

/// [`Metrics`] of several analyses, word by word.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct CorpusMetrics {
    pub version: u32,
    /// `None` when the analyses come from more than one engine.
    pub engine: Option<String>,
    /// The generations of the rules that labeled the analyses. `None` is the first, from before it
    /// was recorded.
    pub rules: Vec<Option<u32>>,
    /// Figures that come from labels do not measure the same thing in different generations.
    pub mixed_rules: bool,
    pub analyses: usize,
    pub words: WordCounts,
    pub deviate: Ratio,
    pub segment_loss: Ratio,
    pub syllable_loss: Ratio,
    pub schwa_share: Ratio,
    pub function_words: Ratio,
    pub flapping: Ratio,
    pub glottal_before_syllabic_n: Ratio,
    pub glottal_prevocalic: Ratio,
    pub weak_forms: WeakForms,
    pub final_t_prevocalic: FinalTOutcomes,
    #[cfg_attr(feature = "typescript", ts(type = "Record<string, number>"))]
    pub labels: IndexMap<Phenomenon, u32>,
    #[cfg_attr(feature = "typescript", ts(type = "Record<string, number>"))]
    pub labels_per_100_words: IndexMap<Phenomenon, f64>,
    pub rhythm: Option<Rhythm>,
}

/// [`pool`] for each engine, the default one first. Engines differ in what they hear and in what
/// they compare it with, so their figures are never added together.
pub fn pool_by_engine<'a>(
    analyses: impl IntoIterator<Item = &'a Metrics>,
) -> IndexMap<String, CorpusMetrics> {
    let mut by_engine: IndexMap<&str, Vec<&Metrics>> = IndexMap::new();
    for metrics in analyses {
        let engine = metrics.engine.as_deref().unwrap_or(ESPEAK);
        by_engine.entry(engine).or_default().push(metrics);
    }
    by_engine.sort_by_key(|&engine, _| (engine != DEFAULT_ENGINE, engine));
    by_engine
        .into_iter()
        .filter_map(|(engine, analyses)| Some((engine.to_owned(), pool(&analyses)?)))
        .collect()
}

/// Add up the counts of several analyses, which should be of one engine. `None` without any.
pub fn pool(analyses: &[&Metrics]) -> Option<CorpusMetrics> {
    let first = analyses.first()?;
    let total = |count: fn(&Metrics) -> u32| analyses.iter().map(|m| count(m)).sum::<u32>();
    let pooled = |figure: fn(&Metrics) -> Ratio| {
        let figures = || analyses.iter().map(|m| figure(m));
        ratio(
            figures().map(|figure| figure.count).sum(),
            figures().map(|figure| figure.of).sum(),
        )
    };

    let words = total(|m| m.words.total);
    let low_confidence = total(|m| m.words.low_confidence);
    let mut labels = IndexMap::new();
    for (&label, count) in analyses.iter().flat_map(|m| &m.labels) {
        *labels.entry(label).or_default() += count;
    }
    sort_by_frequency(&mut labels);
    let mut rules: Vec<_> = analyses.iter().map(|m| m.rules).collect();
    rules.sort_unstable();
    rules.dedup();
    let one_engine = analyses.iter().all(|m| m.engine == first.engine);

    Some(CorpusMetrics {
        version: METRICS_VERSION,
        engine: first.engine.clone().filter(|_| one_engine),
        mixed_rules: rules.len() > 1,
        rules,
        analyses: analyses.len(),
        words: WordCounts {
            total: words,
            analyzed: total(|m| m.words.analyzed),
            low_confidence,
            no_canonical: total(|m| m.words.no_canonical),
            low_confidence_pct: ratio(low_confidence, words).pct,
        },
        deviate: pooled(|m| m.deviate),
        segment_loss: pooled(|m| m.segment_loss),
        syllable_loss: pooled(|m| m.syllable_loss),
        schwa_share: pooled(|m| m.schwa_share),
        function_words: pooled(|m| m.function_words),
        flapping: pooled(|m| m.flapping),
        glottal_before_syllabic_n: pooled(|m| m.glottal_before_syllabic_n),
        glottal_prevocalic: pooled(|m| m.glottal_prevocalic),
        weak_forms: WeakForms {
            greedy: pooled(|m| m.weak_forms.greedy),
            variant: pooled_variants(analyses),
        },
        final_t_prevocalic: FinalTOutcomes {
            released: total(|m| m.final_t_prevocalic.released),
            flap: total(|m| m.final_t_prevocalic.flap),
            glottal: total(|m| m.final_t_prevocalic.glottal),
            unreleased: total(|m| m.final_t_prevocalic.unreleased),
            other: total(|m| m.final_t_prevocalic.other),
            of: total(|m| m.final_t_prevocalic.of),
        },
        labels_per_100_words: per_100_words(&labels, words),
        labels,
        rhythm: pool_rhythm(analyses.iter().filter_map(|m| m.rhythm.as_ref())),
    })
}

/// Only the analyses that scored strong against weak forms count.
fn pooled_variants(analyses: &[&Metrics]) -> Option<VariantRatio> {
    let scored = || analyses.iter().filter_map(|m| m.weak_forms.variant);
    scored().next()?;
    Some(variant_ratio(
        scored().map(|variant| variant.weak).sum(),
        scored().map(|variant| variant.strong).sum(),
        scored().map(|variant| variant.uncertain).sum(),
    ))
}
