//! How reduced speech is: one analysis at a time, and pooled over many.
//!
//! One word that departs from its dictionary form teaches one phenomenon. The share of words that
//! do teaches the scale of it: in conversation, reduction is the norm. Every figure is a ratio with
//! its counts, so analyses can be added up word by word instead of averaging percentages.

mod citation;
mod corpus;
mod rhythm;

use std::borrow::Cow;

use indexmap::IndexMap;
use pt_domain::{
    Phenomenon,
    analysis::{
        AlignedPhone, Analysis, FinalTOutcomes, FormScoring, Meta, Metrics, Ratio, VariantRatio,
        WeakForms, Word, WordCounts, WordForm,
    },
    num::round_to,
};

pub use corpus::{CorpusMetrics, pool, pool_by_engine};
pub use rhythm::pool_rhythm;

use crate::{
    canonical::{clean_word, has_strong_citation},
    diff::{self, Op},
    lexicon::is_function_word,
    nuclei::{self, reduces_vowel},
    symbol::Symbol,
};
use citation::Citation;

/// Raise it when a definition changes: figures stored with a lower one are computed again.
pub const METRICS_VERSION: u32 = 4;

/// The engine of today's analyses.
const DEFAULT_ENGINE: &str = "timit61";
/// The engine of every analysis too old to name its own.
const ESPEAK: &str = "espeak";

/// Evidence, in nats, that a word was said in its weak form or without its h, for documents that
/// scored it but did not record their thresholds. The h needs more: losing a phone also makes the
/// sequence shorter, which the scoring favors.
const DEFAULT_THRESHOLDS: FormScoring = FormScoring {
    weak_margin: 2.0,
    h_drop_margin: 4.5,
};

/// The metrics of one analysis: the document's `summary.metrics`.
///
/// Words with nothing heard, or nothing to compare against, only count in the totals. Phones are
/// compared with the aligned canonical, which shares their alphabet; syllables with the dictionary
/// form, because the canonical of the espeak engine sometimes lacks one already (camera kæmɹə).
pub fn compute(analysis: &Analysis) -> Metrics {
    let thresholds = analysis.meta.form_scoring.unwrap_or(DEFAULT_THRESHOLDS);
    let mut tally = Tally::default();
    for segment in &analysis.segments {
        for (i, word) in segment.words.iter().enumerate() {
            tally.add(word, segment.words.get(i + 1), thresholds);
        }
    }
    let rhythms = analysis.segments.iter();
    tally.into_metrics(
        &analysis.meta,
        pool_rhythm(rhythms.filter_map(|segment| segment.rhythm.as_ref())),
    )
}

/// Those of the document, unless an earlier version computed them.
pub fn current(analysis: &Analysis) -> Cow<'_, Metrics> {
    match &analysis.summary.metrics {
        Some(metrics) if metrics.version == METRICS_VERSION => Cow::Borrowed(metrics),
        _ => Cow::Owned(compute(analysis)),
    }
}

/// `count` out of `of`, with its percentage to one decimal.
fn ratio(count: u32, of: u32) -> Ratio {
    let percent = || round_to(100.0 * f64::from(count) / f64::from(of), 1);
    Ratio {
        count,
        of,
        pct: (of > 0).then(percent),
    }
}

/// How many labels there are for every hundred words, most frequent first like `labels`.
fn per_100_words(labels: &IndexMap<Phenomenon, u32>, words: u32) -> IndexMap<Phenomenon, f64> {
    if words == 0 {
        return IndexMap::new();
    }
    let rate = |count: u32| round_to(100.0 * f64::from(count) / f64::from(words), 2);
    labels
        .iter()
        .map(|(&label, &count)| (label, rate(count)))
        .collect()
}

/// Most frequent first; labels just as frequent stay in the order they appeared.
fn sort_by_frequency(labels: &mut IndexMap<Phenomenon, u32>) {
    labels.sort_by(|_, a, _, b| b.cmp(a));
}

fn variant_ratio(weak: u32, strong: u32, uncertain: u32) -> VariantRatio {
    let Ratio { count, of, pct } = ratio(weak, weak + strong + uncertain);
    VariantRatio {
        weak,
        strong,
        uncertain,
        count,
        of,
        pct,
    }
}

/// The engine that made an analysis. Older documents do not name it.
pub fn engine_of(meta: &Meta) -> &str {
    match meta.phone_engine.as_deref() {
        // What the espeak engine was called when it was the only one.
        Some("wav2vec2") => ESPEAK,
        Some(engine) if !engine.is_empty() => engine,
        _ if meta.models.phones.contains("timit") => DEFAULT_ENGINE,
        _ => ESPEAK,
    }
}

/// How many of the words where something could happen did it happen in.
#[derive(Clone, Copy, Debug, Default)]
struct Count {
    count: u32,
    of: u32,
}

impl Count {
    fn add(&mut self, happened: bool) {
        self.count += u32::from(happened);
        self.of += 1;
    }

    fn ratio(self) -> Ratio {
        ratio(self.count, self.of)
    }
}

#[derive(Debug, Default)]
struct Tally {
    total: u32,
    low_confidence: u32,
    no_canonical: u32,
    function_words: Count,
    deviate: Count,
    segment_loss: Count,
    syllable_loss: Count,
    schwa_share: Count,
    weak_forms: Count,
    weak: u32,
    strong: u32,
    uncertain: u32,
    flapping: Count,
    glottal_before_syllabic_n: Count,
    final_t: FinalTOutcomes,
    labels: IndexMap<Phenomenon, u32>,
}

impl Tally {
    fn add(&mut self, word: &Word, next: Option<&Word>, thresholds: FormScoring) {
        self.total += 1;
        self.function_words.add(is_function_word(&word.word));
        // Documents older than `no_canonical` say it with an empty canonical.
        if word.no_canonical || word.canonical_aligned.is_empty() {
            self.no_canonical += 1;
            return;
        }
        for &label in &word.phenomena {
            *self.labels.entry(label).or_default() += 1;
        }
        if word.low_confidence {
            self.low_confidence += 1;
            return;
        }

        let expected = symbols(&word.canonical_aligned);
        let heard = symbols(&word.realized_aligned);
        let ops = diff::align_symbols(&expected, &heard);
        self.deviate
            .add(ops.iter().any(|op| !matches!(op, Op::Match { .. })));
        self.segment_loss
            .add(ops.iter().any(|op| matches!(op, Op::Delete { .. })));

        let nuclei = nuclei::count(heard.iter().copied());
        self.schwa_share.count += nuclei.reduced as u32;
        self.schwa_share.of += nuclei.total as u32;

        let citation = Citation::parse(&word.dict_ipa);
        // The dictionary form of a word out of the vocabulary is a guess: no reference.
        if citation.syllables() > 0 && !word.oov {
            self.syllable_loss.add(nuclei.total < citation.syllables());
        }
        self.add_weak_form(word, &expected, &heard, thresholds);

        let labeled = |label| word.phenomena.contains(&label);
        if citation.may_flap() {
            self.flapping.add(labeled(Phenomenon::Flapping));
        }
        if citation.may_glottalize_before_n() {
            self.glottal_before_syllabic_n
                .add(labeled(Phenomenon::Glottalization));
        }
        let before_vowel =
            next.is_some_and(|next| Citation::parse(&next.dict_ipa).starts_with_vowel());
        if before_vowel && citation.ends_in_t_after_vowel() {
            *final_t_outcome(word, &heard, &mut self.final_t) += 1;
            self.final_t.of += 1;
        }
    }

    fn add_weak_form(
        &mut self,
        word: &Word,
        expected: &[Symbol<'_>],
        heard: &[Symbol<'_>],
        thresholds: FormScoring,
    ) {
        let Some(is_weak) = heard_in_weak_form(&word.word, expected, heard) else {
            return;
        };
        self.weak_forms.add(is_weak);
        if let Some(form) = &word.form {
            *match scored_form(form, thresholds) {
                Scored::Weak => &mut self.weak,
                Scored::Strong => &mut self.strong,
                Scored::Uncertain => &mut self.uncertain,
            } += 1;
        }
    }

    fn into_metrics(mut self, meta: &Meta, rhythm: Option<pt_domain::analysis::Rhythm>) -> Metrics {
        sort_by_frequency(&mut self.labels);
        let scored = self.weak + self.strong + self.uncertain > 0;
        Metrics {
            version: METRICS_VERSION,
            engine: Some(engine_of(meta).to_owned()),
            rules: meta.rules_version,
            words: WordCounts {
                total: self.total,
                analyzed: self.deviate.of,
                low_confidence: self.low_confidence,
                no_canonical: self.no_canonical,
                low_confidence_pct: ratio(self.low_confidence, self.total).pct,
            },
            deviate: self.deviate.ratio(),
            segment_loss: self.segment_loss.ratio(),
            syllable_loss: self.syllable_loss.ratio(),
            schwa_share: self.schwa_share.ratio(),
            function_words: self.function_words.ratio(),
            weak_forms: WeakForms {
                greedy: self.weak_forms.ratio(),
                variant: scored.then(|| variant_ratio(self.weak, self.strong, self.uncertain)),
            },
            flapping: self.flapping.ratio(),
            glottal_before_syllabic_n: self.glottal_before_syllabic_n.ratio(),
            glottal_prevocalic: ratio(self.final_t.glottal, self.final_t.of),
            final_t_prevocalic: self.final_t,
            labels_per_100_words: per_100_words(&self.labels, self.total),
            labels: self.labels,
            rhythm,
        }
    }
}

fn symbols(phones: &[AlignedPhone]) -> Vec<Symbol<'_>> {
    phones
        .iter()
        .map(|AlignedPhone(symbol, ..)| Symbol::parse(symbol))
        .collect()
}

/// Was a function word heard in its weak form? `None` when it has no strong vowel to weaken: the
/// dictionary already writes "the" as ðə.
fn heard_in_weak_form(word: &str, expected: &[Symbol<'_>], heard: &[Symbol<'_>]) -> Option<bool> {
    let word = clean_word(word);
    // The words the espeak engine scored, so that both figures are over the same ones: "the" was
    // among them and "that" was not.
    let has_weak_form = word == "the" || (word != "that" && has_strong_citation(&word));
    let strong =
        nucleus(expected).filter(|strong| has_weak_form && !strong.is_reduced_nucleus())?;

    let h = Symbol::parse("h");
    let is_h_word = matches!(
        word.as_str(),
        "he" | "him" | "his" | "her" | "have" | "has" | "had"
    );
    let drops_h = is_h_word && expected.first() == Some(&h) && heard.first() != Some(&h);
    let is_reduced =
        nucleus(heard).is_none_or(|weak| weak.is_syllabic() || reduces_vowel(strong, weak, true));
    Some(is_reduced || drops_h)
}

fn nucleus<'a>(phones: &[Symbol<'a>]) -> Option<Symbol<'a>> {
    phones
        .iter()
        .copied()
        .find(|phone| phone.is_vowel() || phone.is_syllabic())
}

/// Verdict of the espeak engine's own scoring of strong against weak.
enum Scored {
    Weak,
    Strong,
    Uncertain,
}

fn scored_form(form: &WordForm, thresholds: FormScoring) -> Scored {
    let FormScoring {
        weak_margin,
        h_drop_margin,
    } = thresholds;
    let weak = form.weak_margin;
    let h_drop = form.h_drop_margin;
    if weak.is_some_and(|margin| margin >= weak_margin)
        || h_drop.is_some_and(|margin| margin >= h_drop_margin)
    {
        Scored::Weak
    } else if weak.is_some_and(|margin| margin <= -weak_margin)
        && h_drop.is_none_or(|margin| margin <= -h_drop_margin)
    {
        Scored::Strong
    } else {
        Scored::Uncertain
    }
}

/// The counter of what became of the word's final /t/.
fn final_t_outcome<'t>(
    word: &Word,
    heard: &[Symbol<'_>],
    outcomes: &'t mut FinalTOutcomes,
) -> &'t mut u32 {
    let labeled = |label| word.phenomena.contains(&label);
    if labeled(Phenomenon::Glottalization) {
        &mut outcomes.glottal
    } else if labeled(Phenomenon::Flapping) {
        &mut outcomes.flap
    } else if labeled(Phenomenon::TUnreleased) || labeled(Phenomenon::TDeletion) {
        &mut outcomes.unreleased
    } else {
        match heard.last() {
            Some(last) if *last == Symbol::parse("t") => &mut outcomes.released,
            // t̚, with no burst.
            Some(last) if last.is_t() => &mut outcomes.unreleased,
            _ => &mut outcomes.other,
        }
    }
}

#[cfg(test)]
mod tests;
