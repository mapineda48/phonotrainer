use std::{collections::HashSet, path::Path};

use pt_domain::{Phenomenon, analysis::Metrics, job::JobId};
use pt_phonetics::{
    metrics::{self, METRICS_VERSION},
    reference::taxonomy,
};
use rusqlite::{
    Connection, Row, params, params_from_iter,
    types::{FromSql, FromSqlError, FromSqlResult, Value, ValueRef},
};

use super::{
    Corpus, CorpusAnalyses, CorpusAnalysis, CorpusReduction, CorpusStats, LabeledWord, Occurrence,
    OccurrenceQuery, Occurrences, PhenomenonCount, WordVariant, WordVariants, error::CorpusError,
    keys::word_key,
};
use crate::store::AnalysisFolder;

const DEFAULT_LIMIT: u32 = 100;
const MAX_LIMIT: u32 = 1000;

// The labels of a word with nothing to compare against ("9" in documents that did not spell the
// numerals out yet) are not counted: every phone heard in it was an insertion against nothing.
pub(super) const TOTALS: &str = "
    SELECT count(*), count(DISTINCT source), count(DISTINCT coalesce(material, job)),
           coalesce(sum(words), 0), coalesce(sum(segments), 0), total(duration)
    FROM analyses";
pub(super) const PHENOMENA: &str = "
    SELECT label, count(*), count(DISTINCT job) FROM labels INDEXED BY words_by_label
    WHERE has_canonical = 1 GROUP BY label ORDER BY 2 DESC, 1";
pub(super) const TOP_WORDS: &str = "
    SELECT key, sum(label_count) FROM words INDEXED BY labeled_words
    WHERE label_count > 0 AND canonical_ipa <> '' GROUP BY key ORDER BY 2 DESC, 1 LIMIT 15";
pub(super) const ANALYSES: &str = "
    SELECT job, source, duration, words, segments, attraction,
           count(*) OVER (PARTITION BY coalesce(material, source)) > 1,
           indexed_at, phone_model, iif(metrics_version = ?, metrics, NULL)
    FROM analyses ORDER BY sequence DESC";
pub(super) const MEASURES: &str = "
    SELECT sequence, coalesce(material, job), engine, document,
           iif(metrics_version = ?, metrics, NULL)
    FROM analyses ORDER BY sequence DESC";
pub(super) const VARIANTS: &str = "
    SELECT realized_ipa, count(*), count(DISTINCT job), min(dict_ipa) FROM words
    WHERE key = ? GROUP BY realized_ipa ORDER BY 2 DESC, 1";

impl Corpus {
    /// How much there is, and which phenomena and words lead.
    pub fn stats(&self) -> Result<CorpusStats, CorpusError> {
        self.database.read(|corpus| {
            let phenomena = all(corpus, PHENOMENA, [], |row| {
                Ok(PhenomenonCount {
                    phenomenon: row.get::<_, Label>(0)?.0,
                    count: row.get(1)?,
                    analyses: row.get(2)?,
                })
            })?;
            let top_words = all(corpus, TOP_WORDS, [], |row| {
                Ok(LabeledWord {
                    word: row.get(0)?,
                    count: row.get(1)?,
                })
            })?;
            corpus.prepare_cached(TOTALS)?.query_row([], |row| {
                Ok(CorpusStats {
                    analyses: row.get(0)?,
                    sources: row.get(1)?,
                    materials: row.get(2)?,
                    words: row.get(3)?,
                    segments: row.get(4)?,
                    duration: row.get(5)?,
                    phenomena,
                    top_words,
                })
            })
        })
    }

    /// What the corpus is made of.
    pub fn analyses(&self) -> Result<CorpusAnalyses, CorpusError> {
        let items = self.database.read(|corpus| {
            all(corpus, ANALYSES, [METRICS_VERSION], |row| {
                let Job(job) = row.get(0)?;
                Ok(CorpusAnalysis {
                    id: job.clone(),
                    job_id: job,
                    source: row.get(1)?,
                    duration: row.get(2)?,
                    words: row.get(3)?,
                    segments: row.get(4)?,
                    attraction: row.get(5)?,
                    duplicate_source: row.get(6)?,
                    indexed_at: row.get(7)?,
                    phone_model: row.get(8)?,
                    metrics: parsed(row, 9)?,
                })
            })
        })?;
        Ok(CorpusAnalyses { items })
    }

    /// The metrics added up word by word, each engine apart. A recording counts once, with its
    /// latest analysis: one made twice would otherwise weigh double.
    ///
    /// Those an earlier version computed are computed again from the document, which takes a
    /// moment the first time.
    pub fn reduction(&self) -> Result<CorpusReduction, CorpusError> {
        let rows = self.database.read(|corpus| {
            all(corpus, MEASURES, [METRICS_VERSION], |row| {
                Ok(Measured {
                    sequence: row.get(0)?,
                    material: row.get(1)?,
                    engine: row.get(2)?,
                    document: row.get(3)?,
                    metrics: parsed(row, 4)?,
                })
            })
        })?;
        let analyses = rows.len();
        let mut seen = HashSet::new();
        let latest: Vec<Measured> = rows
            .into_iter()
            .filter(|row| seen.insert((row.material.clone(), row.engine.clone())))
            .collect();
        let materials: HashSet<_> = latest.iter().map(|row| row.material.clone()).collect();

        let chosen = latest.len();
        let mut recomputed = Vec::new();
        let mut measured = Vec::with_capacity(chosen);
        for row in latest {
            if let Some(metrics) = row.metrics {
                measured.push(metrics);
            } else if let Some(metrics) = from_document(&row.document) {
                recomputed.push((row.sequence, metrics.clone()));
                measured.push(metrics);
            }
        }
        if !recomputed.is_empty()
            && let Err(error) = self.refresh(&recomputed)
        {
            // The answer is right all the same, and the next one tries again.
            tracing::warn!(%error, "the metrics computed again were not kept");
        }
        Ok(CorpusReduction {
            analyses: count(analyses),
            materials: count(materials.len()),
            measured: count(measured.len()),
            missing: count(chosen - measured.len()),
            by_engine: metrics::pool_by_engine(&measured),
            reference: taxonomy().metrics_reference,
        })
    }

    /// Where a phenomenon, a word or both occur, or any labeled word without either.
    pub fn occurrences(&self, query: &OccurrenceQuery) -> Result<Occurrences, CorpusError> {
        let Selection { words, parameters } = Selection::of(query);
        let limit = query.limit.unwrap_or(DEFAULT_LIMIT).min(MAX_LIMIT);
        let (total, items) = self.database.read(|corpus| {
            let total = corpus
                .prepare_cached(&format!("SELECT count(*) FROM {words}"))?
                .query_row(params_from_iter(&parameters), |row| row.get(0))?;
            let limited = parameters.iter().cloned().chain([Value::from(limit)]);
            let items = all(
                corpus,
                &listing(words),
                params_from_iter(limited),
                occurrence,
            )?;
            Ok((total, items))
        })?;
        Ok(Occurrences {
            phenomenon: query.phenomenon,
            word: query.word.clone(),
            total,
            items,
        })
    }

    /// The forms in which a word was said, and how often each.
    pub fn variants(&self, word: &str) -> Result<WordVariants, CorpusError> {
        let variants = self.database.read(|corpus| {
            all(corpus, VARIANTS, [word_key(word)], |row| {
                Ok(WordVariant {
                    realized_ipa: row.get(0)?,
                    count: row.get(1)?,
                    analyses: row.get(2)?,
                    dict_ipa: row.get(3)?,
                })
            })
        })?;
        Ok(WordVariants {
            word: word.to_owned(),
            variants,
        })
    }

    /// The jobs whose metrics are of this version. The rest of what is stored is of this version
    /// by the schema's.
    pub(super) fn current_jobs<C: FromIterator<JobId>>(&self) -> Result<C, CorpusError> {
        let jobs = "SELECT job FROM analyses WHERE metrics_version = ?";
        let jobs = self.database.read(|corpus| {
            all(corpus, jobs, params![METRICS_VERSION], |row| {
                row.get::<_, Job>(0)
            })
        })?;
        Ok(jobs.into_iter().map(|Job(job)| job).collect())
    }
}

/// An analysis as [`Corpus::reduction`] reads it.
struct Measured {
    sequence: i64,
    material: String,
    engine: Option<String>,
    document: String,
    metrics: Option<Metrics>,
}

/// `None` when the document is gone or cannot be read.
fn from_document(document: &str) -> Option<Metrics> {
    let folder = AnalysisFolder::new(Path::new(document).parent()?);
    match folder.read() {
        Ok(analysis) => Some(metrics::compute(&analysis)),
        Err(error) => {
            tracing::warn!(%error, "an analysis of the corpus is not measured");
            None
        }
    }
}

/// The words a query is about: a table with its conditions, and what goes in their parameters.
pub(super) struct Selection {
    pub(super) words: &'static str,
    pub(super) parameters: Vec<Value>,
}

impl Selection {
    pub(super) fn of(query: &OccurrenceQuery) -> Self {
        let label = query.phenomenon.map(|p| Value::from(p.key().to_owned()));
        let word = query.word.as_deref().filter(|word| !word.is_empty());
        let key = word.map(|word| Value::from(word_key(word)));
        let words = match (&key, &label) {
            (None, None) => {
                "words INDEXED BY labeled_words WHERE label_count > 0 AND canonical_ipa <> ''"
            }
            (None, Some(_)) => {
                "labels INDEXED BY words_by_label WHERE has_canonical = 1 AND label = ?"
            }
            (Some(_), None) => "words INDEXED BY words_by_key WHERE key = ?",
            (Some(_), Some(_)) => {
                "words INDEXED BY words_by_key
                 WHERE key = ? AND EXISTS (
                     SELECT 1 FROM labels
                     WHERE labels.job = words.job AND labels.segment = words.segment
                       AND labels.word_idx = words.word_idx AND label = ?)"
            }
        };
        Self {
            words,
            parameters: key.into_iter().chain(label).collect(),
        }
    }
}

/// The first of the selected words, with their context.
pub(super) fn listing(words: &str) -> String {
    const ORDER: &str = "too_short, diff_cost DESC, job, segment, word_idx";
    format!(
        "WITH found AS (
             SELECT too_short, diff_cost, job, segment, word_idx FROM {words}
             ORDER BY {ORDER} LIMIT ?)
         SELECT w.job, a.source, a.attraction, n.word, w.segment, w.word_idx, w.word,
                w.t_start, w.t_end, w.dict_ipa, w.canonical_ipa, w.realized_ipa,
                w.realized_raw_ipa, w.diff_cost, w.attracted_count, w.low_confidence, w.oov,
                w.lexical_form, w.too_short,
                (SELECT group_concat(l.label) FROM labels AS l
                 WHERE l.job = w.job AND l.segment = w.segment AND l.word_idx = w.word_idx)
         FROM found
         CROSS JOIN words AS w USING (job, segment, word_idx)
         CROSS JOIN analyses AS a USING (job)
         LEFT JOIN words AS n
             ON n.job = w.job AND n.segment = w.segment AND n.word_idx = w.word_idx + 1
         ORDER BY found.too_short, found.diff_cost DESC, found.job, found.segment, found.word_idx"
    )
}

fn occurrence(row: &Row<'_>) -> rusqlite::Result<Occurrence> {
    let Job(job) = row.get(0)?;
    let Labels(phenomena) = row.get(19)?;
    Ok(Occurrence {
        analysis_id: job.clone(),
        job_id: job,
        analysis_source: row.get(1)?,
        analysis_attraction: row.get(2)?,
        next_word: row.get(3)?,
        segment: row.get(4)?,
        word_idx: row.get(5)?,
        word: row.get(6)?,
        start: row.get(7)?,
        end: row.get(8)?,
        dict_ipa: row.get(9)?,
        canonical_ipa: row.get(10)?,
        realized_ipa: row.get(11)?,
        realized_raw_ipa: row.get(12)?,
        diff_cost: row.get(13)?,
        attracted_count: row.get(14)?,
        low_confidence: row.get(15)?,
        oov: row.get(16)?,
        lexical_form: row.get(17)?,
        too_short: row.get(18)?,
        phenomena,
    })
}

fn all<T>(
    corpus: &Connection,
    query: &str,
    parameters: impl rusqlite::Params,
    read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> rusqlite::Result<Vec<T>> {
    corpus
        .prepare_cached(query)?
        .query_map(parameters, read)?
        .collect()
}

/// Metrics that cannot be read are as good as none: they are computed again.
fn parsed(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<Metrics>> {
    let json: Option<String> = row.get(column)?;
    Ok(json.and_then(|json| serde_json::from_str(&json).ok()))
}

fn count(items: usize) -> u32 {
    u32::try_from(items).unwrap_or(u32::MAX)
}

struct Job(JobId);

impl FromSql for Job {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let job = value.as_str()?.parse();
        job.map(Self).map_err(|e| FromSqlError::Other(Box::new(e)))
    }
}

struct Label(Phenomenon);

impl FromSql for Label {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let key = value.as_str()?;
        let known = Phenomenon::ALL.iter().find(|label| label.key() == key);
        known.copied().map(Self).ok_or(FromSqlError::InvalidType)
    }
}

/// Several, separated by commas. None is NULL.
struct Labels(Vec<Phenomenon>);

impl FromSql for Labels {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let keys = value.as_str_or_null()?.unwrap_or_default();
        keys.split_terminator(',')
            .map(|key| Label::column_result(ValueRef::from(key)).map(|Label(label)| label))
            .collect::<FromSqlResult<_>>()
            .map(Self)
    }
}
