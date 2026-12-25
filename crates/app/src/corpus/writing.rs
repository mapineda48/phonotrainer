use std::borrow::Cow;

use pt_domain::{
    Analysis,
    analysis::{Metrics, Word},
    job::JobId,
};
use pt_phonetics::metrics::{self, METRICS_VERSION};
use rusqlite::{Transaction, params};

use super::{
    Corpus,
    error::CorpusError,
    keys::{material, word_key},
};
use crate::store::AnalysisFolder;

/// Seconds. A shorter "word" is a stray peak of the recognizer: it stays in the corpus, at the end
/// of every list.
const MIN_AUDIBLE_S: f64 = 0.06;

impl Corpus {
    pub(super) fn store(
        &self,
        job: &JobId,
        folder: &AnalysisFolder,
        analysis: &Analysis,
    ) -> Result<(), CorpusError> {
        let metrics = current_metrics(analysis);
        let json = as_json(&metrics)?;
        let words: usize = analysis.segments.iter().map(|s| s.words.len()).sum();
        self.database.write(|transaction| {
            forget(transaction, job)?;
            transaction
                .prepare_cached(
                    "INSERT INTO analyses (job, indexed_at, document, source, material, duration,
                         segments, words, attraction, phone_model, engine, metrics_version, metrics)
                     VALUES (?, strftime('%Y-%m-%dT%H:%M:%S+00:00', 'now'),
                             ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                )?
                .execute(params![
                    job.as_str(),
                    folder.document().to_string_lossy(),
                    analysis.meta.source,
                    material(analysis),
                    analysis.meta.duration,
                    analysis.segments.len(),
                    words,
                    analysis.meta.attraction,
                    analysis.meta.models.phones,
                    metrics.engine,
                    metrics.version,
                    json,
                ])?;
            for (s, segment) in analysis.segments.iter().enumerate() {
                for (w, word) in segment.words.iter().enumerate() {
                    insert_word(transaction, job, (s, w), word)?;
                }
            }
            Ok(())
        })
    }

    pub(super) fn remove(&self, job: &JobId) -> Result<(), CorpusError> {
        self.database.write(|transaction| forget(transaction, job))
    }

    /// Metrics computed again, unless the analysis was indexed anew or another write is in
    /// progress: they are not worth waiting for.
    pub(super) fn refresh(&self, recomputed: &[(i64, Metrics)]) -> Result<(), CorpusError> {
        let rows: Vec<_> = recomputed
            .iter()
            .map(|(sequence, metrics)| Ok((sequence, metrics, as_json(metrics)?)))
            .collect::<Result<_, CorpusError>>()?;
        self.database.write_if_idle(|transaction| {
            let mut update = transaction.prepare_cached(
                "UPDATE analyses SET engine = ?, metrics_version = ?, metrics = ?
                 WHERE sequence = ?",
            )?;
            for (sequence, metrics, json) in &rows {
                update.execute(params![metrics.engine, metrics.version, json, sequence])?;
            }
            Ok(())
        })
    }
}

/// Those of the document, unless an earlier version computed them.
fn current_metrics(analysis: &Analysis) -> Cow<'_, Metrics> {
    match &analysis.summary.metrics {
        Some(metrics) if metrics.version == METRICS_VERSION => Cow::Borrowed(metrics),
        _ => Cow::Owned(metrics::compute(analysis)),
    }
}

fn as_json(metrics: &Metrics) -> Result<String, CorpusError> {
    serde_json::to_string(metrics).map_err(|error| CorpusError::Unavailable(error.into()))
}

/// Its words and labels go with it.
fn forget(transaction: &Transaction<'_>, job: &JobId) -> rusqlite::Result<()> {
    transaction
        .prepare_cached("DELETE FROM analyses WHERE job = ?")?
        .execute([job.as_str()])
        .map(drop)
}

fn insert_word(
    transaction: &Transaction<'_>,
    job: &JobId,
    (segment, word_idx): (usize, usize),
    word: &Word,
) -> rusqlite::Result<()> {
    let too_short = word.end - word.start < MIN_AUDIBLE_S;
    let mut labels = word.phenomena.clone();
    labels.sort_unstable();
    labels.dedup();
    transaction
        .prepare_cached(
            "INSERT INTO words (job, segment, word_idx, word, key, t_start, t_end, dict_ipa,
                 canonical_ipa, realized_ipa, realized_raw_ipa, diff_cost, attracted_count,
                 low_confidence, oov, lexical_form, too_short, label_count)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )?
        .execute(params![
            job.as_str(),
            segment,
            word_idx,
            word.word,
            word_key(&word.word),
            word.start,
            word.end,
            word.dict_ipa,
            word.canonical_ipa,
            word.realized_ipa,
            word.realized_raw_ipa,
            word.diff_cost,
            word.attracted_count,
            word.low_confidence,
            word.oov,
            word.lexical_form,
            too_short,
            labels.len(),
        ])?;
    let mut insert = transaction.prepare_cached(
        "INSERT INTO labels (job, segment, word_idx, label, too_short, diff_cost, has_canonical)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )?;
    for label in labels {
        insert.execute(params![
            job.as_str(),
            segment,
            word_idx,
            label.key(),
            too_short,
            word.diff_cost,
            !word.canonical_ipa.is_empty(),
        ])?;
    }
    Ok(())
}
