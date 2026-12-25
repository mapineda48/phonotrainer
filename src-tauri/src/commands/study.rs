//! Studying the finished analyses: all of them together, the verdicts of who listens, and the
//! recordings of who practices.

use pt_app::{
    corpus::{
        CorpusAnalyses, CorpusReduction, CorpusStats, OccurrenceQuery, Occurrences, WordVariants,
    },
    library::LibraryError,
    practice::{self, NativeContour, TakeComparison},
    review::{self, Review, ReviewRequest, ReviewSample},
    store::AnalysisFolder,
};
use pt_domain::{Audio, job::JobId};
use pt_dsp::TimeSpan;
use serde::{Deserialize, Serialize};
use tauri::{
    http::HeaderMap,
    ipc::{InvokeBody, Request},
};

use super::App;
use crate::{
    error::{CommandError, ErrorCode},
    state::{AppState, OpenLibrary},
};

/// The header of `compare_take` with a [`TakeRequest`] in JSON.
pub(crate) const TAKE_HEADER: &str = "take";

/// How much the corpus has, and how much it lacks.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(crate) struct CorpusSummary {
    #[serde(flatten)]
    stats: CorpusStats,
    /// Analyses of the library that may not be in the corpus yet: it is being made, or made again.
    /// Until there are none, everything the corpus answers may fall short.
    pending: usize,
}

#[tauri::command(async)]
pub(crate) fn corpus_stats(app: App<'_>) -> Result<CorpusSummary, CommandError> {
    let OpenLibrary { library, corpus } = app.open_library()?;
    // Asked before too: what arrives while the corpus answers is not in the answer.
    let before = library.unindexed();
    let stats = corpus.stats()?;
    Ok(CorpusSummary {
        stats,
        pending: before.max(library.unindexed()),
    })
}

#[tauri::command(async)]
pub(crate) fn corpus_analyses(app: App<'_>) -> Result<CorpusAnalyses, CommandError> {
    Ok(app.open_library()?.corpus.analyses()?)
}

#[tauri::command(async)]
pub(crate) fn corpus_reduction(app: App<'_>) -> Result<CorpusReduction, CommandError> {
    Ok(app.open_library()?.corpus.reduction()?)
}

#[tauri::command(async)]
pub(crate) fn corpus_occurrences(
    app: App<'_>,
    query: OccurrenceQuery,
) -> Result<Occurrences, CommandError> {
    Ok(app.open_library()?.corpus.occurrences(&query)?)
}

#[tauri::command(async)]
pub(crate) fn corpus_variants(app: App<'_>, word: String) -> Result<WordVariants, CommandError> {
    Ok(app.open_library()?.corpus.variants(&word)?)
}

/// The review of an analysis, empty when there is none. It fails with `not_a_review` when there is
/// something there that this version cannot read.
#[tauri::command(async)]
pub(crate) fn review(app: App<'_>, id: JobId) -> Result<Review, CommandError> {
    Ok(review::read(&analysis(&app, &id)?)?)
}

#[tauri::command(async)]
pub(crate) fn review_sample(
    app: App<'_>,
    id: JobId,
    n: u32,
    seed: i64,
) -> Result<ReviewSample, CommandError> {
    let analysis = analysis(&app, &id)?.read()?;
    Ok(review::sample(&analysis, n, seed))
}

/// Adds verdicts to a review: those it had stay.
#[tauri::command(async)]
pub(crate) fn save_review(
    app: App<'_>,
    id: JobId,
    review: ReviewRequest,
) -> Result<Review, CommandError> {
    let saved = review::save(&analysis(&app, &id)?, &review)?;
    app.library()?.touch(&id);
    Ok(saved)
}

/// The pitch of a stretch of a clip.
#[tauri::command(async)]
pub(crate) fn contour(
    app: App<'_>,
    id: JobId,
    span: TimeSpan,
) -> Result<NativeContour, CommandError> {
    Ok(practice::contour(&analysis(&app, &id)?, span)?)
}

/// What a recording is of. The recording itself is the body of the call.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(crate) struct TakeRequest {
    id: JobId,
    /// The stretch of the clip it imitates.
    span: TimeSpan,
    sample_rate: u32,
}

/// Compares a recording of the learner with the stretch of the clip it imitates. The page has
/// already decoded it: the body is one channel of 32-bit floats, little-endian. As JSON, half a
/// minute would be some ten million characters. It never leaves the memory.
#[tauri::command(async)]
pub(crate) fn compare_take(
    app: App<'_>,
    request: Request<'_>,
) -> Result<TakeComparison, CommandError> {
    let (TakeRequest { id, span, .. }, take) = received(request.headers(), request.body())
        .ok_or_else(|| {
            CommandError::new(ErrorCode::BadInput, "The recording did not arrive whole.")
        })?;
    Ok(practice::compare(&analysis(&app, &id)?, span, &take)?)
}

fn received(headers: &HeaderMap, body: &InvokeBody) -> Option<(TakeRequest, Audio)> {
    let request: TakeRequest = serde_json::from_slice(headers.get(TAKE_HEADER)?.as_bytes()).ok()?;
    let InvokeBody::Raw(bytes) = body else {
        return None;
    };
    // What a microphone gives. The measurements count on it.
    let (samples, rest) = bytes.as_chunks();
    if !rest.is_empty() || !(8_000..=192_000).contains(&request.sample_rate) {
        return None;
    }
    let samples: Vec<f32> = samples.iter().copied().map(f32::from_le_bytes).collect();
    if !samples.iter().all(|sample| sample.is_finite()) {
        return None;
    }
    let sample_rate = request.sample_rate;
    Some((
        request,
        Audio {
            samples,
            sample_rate,
        },
    ))
}

fn analysis(app: &AppState, id: &JobId) -> Result<AnalysisFolder, CommandError> {
    let folder = app.library()?.analysis(id);
    Ok(folder.ok_or(LibraryError::NotFound)?)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn headers(sample_rate: u32) -> HeaderMap {
        let request = json!({
            "id": JobId::new(20_261_224, 0, 0),
            "span": {"start": 0.5, "end": 1.25},
            "sample_rate": sample_rate,
        });
        let mut headers = HeaderMap::new();
        headers.insert(TAKE_HEADER, request.to_string().parse().unwrap());
        headers
    }

    fn body(samples: &[f32]) -> Vec<u8> {
        samples.iter().flat_map(|s| s.to_le_bytes()).collect()
    }

    #[test]
    fn a_take_arrives_as_it_was_decoded() {
        let samples = [0.0, -0.25, 1.0, f32::MIN_POSITIVE];
        let raw = InvokeBody::Raw(body(&samples));
        let (request, take) = received(&headers(16_000), &raw).unwrap();
        assert_eq!(request.span, TimeSpan::new(0.5, 1.25));
        assert_eq!((take.samples, take.sample_rate), (samples.to_vec(), 16_000));
    }

    #[test]
    fn a_take_that_makes_no_sense_is_refused() {
        let whole = body(&[0.0, 0.5]);
        let raw = |bytes: &[u8]| InvokeBody::Raw(bytes.to_vec());
        for (headers, body) in [
            (HeaderMap::new(), raw(&whole)),
            (headers(0), raw(&whole)),
            (headers(4_000_000), raw(&whole)),
            (headers(16_000), raw(&whole[1..])),
            (headers(16_000), raw(&body(&[0.0, f32::NAN]))),
            (headers(16_000), InvokeBody::Json(json!([0, 0, 0, 0]))),
        ] {
            assert_eq!(received(&headers, &body), None);
        }
    }
}
