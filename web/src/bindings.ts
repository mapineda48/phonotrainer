/** Generated from Rust by src-tauri/src/typescript.rs, which says how. Do not edit. */

/** The commands `invoke` can call. */
export type CommandName = "app_info" | "reference" | "watch_jobs" | "choose_media" | "choose_results" | "create_job" | "import_results" | "cancel_job" | "delete_job" | "rerun_job" | "analysis" | "open_report" | "corpus_stats" | "corpus_analyses" | "corpus_reduction" | "corpus_occurrences" | "corpus_variants" | "review" | "review_sample" | "save_review" | "contour" | "compare_take" | "library_info" | "choose_library" | "use_usual_library" | "reopen_library" | "components" | "install_components" | "cancel_component" | "update_yt_dlp" | "undo_yt_dlp_update" | "show_logs";

/** The event that carries JobsMessage. */
export const JOBS_EVENT = "jobs";

/** The event that carries Component[]. */
export const COMPONENTS_EVENT = "components";

/** The event that carries LibraryInfo. */
export const LIBRARY_EVENT = "library";

/** The event that carries DropMessage. */
export const DROP_EVENT = "drop";

/** The scheme of `<job id>/<track>` URLs. */
export const MEDIA_SCHEME = "media";

/** The header with the TakeRequest of `compare_take`. */
export const TAKE_HEADER = "take";

/**
 * A phone in time, written as `[symbol, start, end]`.
 */
export type AlignedPhone = [string, number, number];

export type Analysis = { meta: Meta, segments: Array<Segment>, summary: Summary, };

export type AnalysisOptions = { whisper_model: WhisperModel, language: string,
/**
 * Isolate the dialogue from music and effects before analyzing.
 */
separate_dialogue: boolean, };

export type AppInfo = { version: string,
/**
 * Generation of the labeling rules new analyses are made with.
 */
rules_version: number, };

export type BeforeUpdate = { "is": "version", version: string, } | { "is": "own" };

/**
 * The one shape in which every command fails: `ApiError` in `web/src/api.ts`.
 */
export type CommandError = { code: ErrorCode, message: string,
/**
 * The ids of what has to be installed, with `missing_components`.
 */
components: Array<string>, };

export type Comparison = {
/**
 * Length of the take's speech over that of the clip's: how much the overlay stretches it.
 * `None` when either has no speech.
 */
time_scale: number | null, overlay: Array<OverlayPoint>, observations: Array<Observation>, };

/**
 * One component, for the interface to explain and offer.
 */
export type Component = { id: string, name: string,
/**
 * What it is for, in one sentence.
 */
purpose: string,
/**
 * Bytes to download.
 */
size: number, version: string, license: string,
/**
 * Where it comes from, for whoever wants to know more.
 */
source: string,
/**
 * An analysis with the usual options cannot be made without it. There are models that only
 * other options use.
 */
needed: boolean, state: ComponentState,
/**
 * Only of a component that can be brought up to date from here, once it is there.
 */
updates: Updates | null, };

export type ComponentState = { "is": "missing" } | { "is": "installed" } | { "is": "own" } | { "is": "waiting" } | { "is": "installing", percent: number, } | { "is": "failed", code: InstallFailure, message: string, };

export type Contour = "rising" | "falling" | "flat";

/**
 * One frame of a contour, written as `[time, hz, st, db]`. Pitch is `None` on unvoiced frames:
 * nothing is interpolated, so a chart draws the gaps.
 */
export type ContourPoint = [time: number, hz: number | null, st: number | null, db: number];

export type CorpusAnalyses = {
/**
 * The latest indexed first.
 */
items: Array<CorpusAnalysis>, };

export type CorpusAnalysis = {
/**
 * The same as `job_id`. They were apart when an analysis could be indexed without a job.
 */
id: JobId, job_id: JobId, source: string, duration: number, words: number, segments: number, attraction: boolean,
/**
 * The same recording is in the corpus more than once.
 */
duplicate_source: boolean,
/**
 * ISO 8601, UTC.
 */
indexed_at: string, phone_model: string,
/**
 * `None` until those of an earlier version are computed again: see [`super::Corpus::reduction`].
 */
metrics: Metrics | null, };

/**
 * [`Metrics`] of several analyses, word by word.
 */
export type CorpusMetrics = { version: number,
/**
 * `None` when the analyses come from more than one engine.
 */
engine: string | null,
/**
 * The generations of the rules that labeled the analyses. `None` is the first, from before it
 * was recorded.
 */
rules: Array<number | null>,
/**
 * Figures that come from labels do not measure the same thing in different generations.
 */
mixed_rules: boolean, analyses: number, words: WordCounts, deviate: Ratio, segment_loss: Ratio, syllable_loss: Ratio, schwa_share: Ratio, function_words: Ratio, flapping: Ratio, glottal_before_syllabic_n: Ratio, glottal_prevocalic: Ratio, weak_forms: WeakForms, final_t_prevocalic: FinalTOutcomes, labels: Record<string, number>, labels_per_100_words: Record<string, number>, rhythm: Rhythm | null, };

/**
 * How reduced the speech of the corpus is, next to what the literature reports.
 */
export type CorpusReduction = { analyses: number,
/**
 * Distinct recordings.
 */
materials: number,
/**
 * Analyses the figures come from: the latest of each recording by each engine.
 */
measured: number,
/**
 * Those left out because their document is gone.
 */
missing: number,
/**
 * The default engine first. Engines are never added up.
 */
by_engine: { [key in string]: CorpusMetrics }, reference: { [key in Measure]?: Norm }, };

/**
 * How much the corpus has, and how much it lacks.
 */
export type CorpusSummary = {
/**
 * Analyses of the library that may not be in the corpus yet: it is being made, or made again.
 * Until there are none, everything the corpus answers may fall short.
 */
pending: number, analyses: number,
/**
 * Distinct file names.
 */
sources: number,
/**
 * Distinct recordings: fewer than `analyses` when one was analyzed more than once.
 */
materials: number, words: number, segments: number,
/**
 * Seconds.
 */
duration: number,
/**
 * Most frequent first.
 */
phenomena: Array<PhenomenonCount>,
/**
 * The words with the most labels.
 */
top_words: Array<LabeledWord>, };

export type DialogueSeparation = { applied: boolean, model?: string | null,
/**
 * File name of the dialogue track, next to the document.
 */
audio?: string | null, seconds?: number | null,
/**
 * Why the analysis fell back to the original mix.
 */
error?: string | null, };

/**
 * Files over the window. The page hears where they are dropped from here and not from the
 * browser, which would give it their content.
 */
export type DropMessage = { "type": "over" } | { "type": "left" } | { "type": "dropped", items: Array<Picked>, };

/**
 * Why a command failed, for code to act on. The message is for people and may change.
 */
export type ErrorCode = "cancelled" | "unavailable" | "blocked" | "bad_input" | "internal" | "not_found" | "missing_components" | "source_missing" | "not_media" | "not_a_link" | "not_an_analysis" | "not_rerunnable" | "source_gone" | "storage" | "library_in_use" | "library_missing" | "not_a_library" | "busy" | "corpus_unavailable" | "not_a_review" | "bad_span" | "no_voice" | "too_short" | "too_long" | "no_audio";

export type F0Stats = { mean: number | null, range: number | null, final_contour: Contour,
/**
 * Semitones, comparable between voices.
 */
range_st: number | null,
/**
 * Semitones per second.
 */
final_slope_st: number | null, f0_floor: number | null, f0_ceiling: number | null, };

/**
 * Why a job failed. The names are kept in the records: add, never rename.
 */
export type FailureCode = "interrupted" | "source_missing" | "bad_media" | "unavailable" | "blocked" | "playlist" | "live_stream" | "download_failed" | "site_changed" | "refused_address" | "too_long" | "no_space" | "unsupported_site" | "video_unavailable" | "network" | "storage" | "analysis_failed" | "internal" | "unknown";

/**
 * What became of a word-final /t/ before a vowel.
 */
export type FinalTOutcomes = { released: number, flap: number, glottal: number, unreleased: number, other: number, of: number, };

/**
 * Thresholds of the strong/weak form scoring (espeak engine only).
 */
export type FormScoring = { weak_margin: number, h_drop_margin: number, };

export type GivenVerdict = { segment: number, word_idx: number, verdict: Verdict, note?: string, };

export type InstallFailure = "connection" | "disk_full" | "damaged" | "file" | "not_signed" | "does_not_run";

/**
 * A sentence-sized stretch of a segment.
 */
export type IntonationUnit = { start: number, end: number,
/**
 * First and last word index within the segment, inclusive.
 */
words: [number, number], text: string, type: UnitType, final_contour: Contour, final_slope_st: number | null, expected_contour: Contour | null, matches_expected: boolean | null, uptalk: boolean, };

/**
 * An analysis of the library, or on its way there. Always complete.
 */
export type Job = { id: JobId,
/**
 * The name of the file, or the title of the video.
 */
source: string,
/**
 * The link it was downloaded from.
 */
source_url: string | null, status: JobStatus,
/**
 * 1 for the next to start.
 */
queue_position: number | null,
/**
 * It was told to stop and has not noticed yet.
 */
cancelling: boolean,
/**
 * Where it is, or where it was when it stopped.
 */
progress: Progress | null,
/**
 * Of the whole job, 0 to 100.
 */
percent: number, options: AnalysisOptions, created: string, started: string | null, finished: string | null, error: JobFailure | null,
/**
 * An analysis made elsewhere, in its own folder.
 */
imported: boolean, can_rerun: boolean, has_audio: boolean,
/**
 * The dialogue track the analysis listened to.
 */
has_dialogue_audio: boolean,
/**
 * The original has a picture to show.
 */
has_video: boolean,
/**
 * Someone has said how good the analysis is.
 */
has_review: boolean, phone_engine: string | null,
/**
 * Generation of the labeling rules. None is the first one.
 */
rules_version: number | null, summary: JobSummary | null, };

export type JobFailure = { code: FailureCode, message: string, };

/**
 * `YYYYMMDD-HHMMSS-xxxx`. It names a directory, so nothing else is accepted.
 */
export type JobId = string;

export type JobStatus = "queued" | "running" | "done" | "error" | "cancelled";

/**
 * What a list shows of an analysis without opening it.
 */
export type JobSummary = { segments: number, words: number, duration: number | null,
/**
 * By the key of the phenomenon, which may be one that only earlier versions had.
 */
phenomena_counts: Record<string, number>, };

/**
 * The job list, kept up to date. A job is always sent complete, so applying a message twice
 * changes nothing and a lost one is made good by the next.
 */
export type JobsMessage = { "type": "snapshot", jobs: Array<Job>, } | { "type": "job", job: Job, } | { "type": "deleted", id: JobId, };

export type LabeledWord = {
/**
 * Lowercase and without punctuation.
 */
word: string,
/**
 * Labels, not words: one word may have several.
 */
count: number, };

export type LibraryInfo = {
/**
 * Its folder, for the user to know. No command takes it.
 */
path: string,
/**
 * It is where PhonoTrainer puts it unless told otherwise.
 */
is_usual: boolean,
/**
 * Why it is not open.
 */
problem: CommandError | null, };

/**
 * How a word links onto the next one.
 */
export type LinkType = "consonant" | "r" | "glide_w" | "glide_j";

/**
 * The figures of [`pt_domain::analysis::Metrics`] a learner reads, under the same names.
 */
export type Measure = "deviate" | "segment_loss" | "syllable_loss" | "schwa_share" | "function_words" | "weak_forms" | "flapping" | "glottal_before_syllabic_n" | "glottal_prevocalic";

/**
 * What to analyze.
 */
export type MediaChoice = { "from": "file", handle: string, } | { "from": "link", url: string, audio_only: boolean, };

export type Meta = {
/**
 * File name of the media, never its path.
 */
source: string, duration: number, language: string, phonotrainer_version: string,
/**
 * `None` in the oldest documents, whose labels came from the first rules.
 */
rules_version: number | null,
/**
 * `None` in the oldest documents, all made with the espeak engine.
 */
phone_engine: string | null, models: Models,
/**
 * Documents older than the field were made with it.
 */
attraction: boolean, dialogue_separation: DialogueSeparation | null, form_scoring: FormScoring | null, phone_cleanup: PhoneCleanup, };

/**
 * How reduced the speech is.
 */
export type Metrics = { version: number, engine: string | null, rules: number | null, words: WordCounts, deviate: Ratio, segment_loss: Ratio, syllable_loss: Ratio, schwa_share: Ratio, function_words: Ratio, weak_forms: WeakForms, flapping: Ratio, glottal_before_syllabic_n: Ratio, glottal_prevocalic: Ratio, final_t_prevocalic: FinalTOutcomes, labels: Record<string, number>, labels_per_100_words: Record<string, number>, rhythm: Rhythm | null, };

export type Models = { asr: string, phones: string, alignment: string, };

/**
 * The pitch of a stretch of a clip.
 */
export type NativeContour = {
/**
 * What was measured: the dialogue alone if that is what was analyzed.
 */
audio: "mix" | "dialogue",
/**
 * The phrase the stretch belongs to, if any.
 */
segment: number | null, start: number, end: number,
/**
 * Without the silence before and after. `None` when nothing sounds.
 */
speech: TimeSpan | null, speech_s: number | null,
/**
 * Voiced time inside the speech.
 */
voiced_s: number, median_hz: number | null, f0_floor: number, f0_ceiling: number,
/**
 * From the 5th to the 95th percentile, in semitones. `None` with too little voicing.
 */
range_st: number | null,
/**
 * `None` when the end has too little voicing to tell, which is not the same as flat.
 */
final_contour: Contour | null, final_slope_st: number | null,
/**
 * `None` when the pitch is fairly level.
 */
peak: Peak | null, pauses: Array<TimeSpan>, track: Array<ContourPoint>, };

/**
 * A rate measured over spontaneous American English. A scripted or animated clip is not expected
 * to match it: the point is to put its number next to the norm of conversation.
 */
export type Norm = { low: number,
/**
 * `None`: anything above `low`. The same as `low`: a single value.
 */
high: number | null, display: string,
/**
 * Short form of the source, for tables.
 */
cite: string, source: string, note: string, };

/**
 * One likeness or difference. Never a verdict.
 */
export type Observation = { key: ObservationKey, kind: ObservationKind, native: Reading | null, take: Reading | null,
/**
 * Take over clip, for lengths and ranges.
 */
ratio?: number | null, text: string, };

export type ObservationKey = "ending" | "peak" | "range" | "length" | "pauses";

export type ObservationKind = "match" | "mismatch" | "same" | "different" | "similar" | "narrower" | "wider" | "longer" | "shorter" | "more" | "fewer" | "unmeasured";

/**
 * A word of the corpus and where it is.
 */
export type Occurrence = {
/**
 * The same as `job_id`: see [`CorpusAnalysis::id`].
 */
analysis_id: JobId, job_id: JobId, analysis_source: string, analysis_attraction: boolean,
/**
 * Linking and palatalization happen between a word and the next one.
 */
next_word: string | null, segment: number, word_idx: number, word: string, start: number, end: number, dict_ipa: string, canonical_ipa: string, realized_ipa: string, realized_raw_ipa: string, diff_cost: number, attracted_count: number, low_confidence: boolean, oov: boolean, lexical_form: string | null, phenomena: Array<Phenomenon>,
/**
 * Almost always a failure of the alignment, and shorter than anyone can hear.
 */
too_short: boolean, };

/**
 * Which occurrences to look for. Without a word, only words with a label are listed: most of the
 * others that diverge are failures of the alignment.
 */
export type OccurrenceQuery = { phenomenon?: Phenomenon | null,
/**
 * Case, punctuation and apostrophes do not count. Empty is the same as none.
 */
word?: string | null,
/**
 * How many to list: 100 unless told, 1000 at most.
 */
limit?: number | null, };

export type Occurrences = { phenomenon: Phenomenon | null, word: string | null,
/**
 * How many there are, listed or not.
 */
total: number,
/**
 * The most divergent first, and at the end those too short to be heard.
 */
items: Array<Occurrence>, };

/**
 * Both pitches at one moment, written as `[x, native, take]`: seconds from the start of the
 * clip's speech, and semitones from the median of each recording (`None` where unvoiced).
 */
export type OverlayPoint = [x: number, native: number | null, take: number | null];

/**
 * The highest point of the pitch.
 */
export type Peak = { time: number,
/**
 * 0 at the start of the speech, 1 at its end.
 */
position: number, where: PeakPlace, st: number, };

/**
 * The third of the speech a peak falls in.
 */
export type PeakPlace = "early" | "middle" | "late";

export type PeakReading = "early" | "middle" | "late" | "level";

export type Phenomenon = "contraction_lex" | "elision_syllable" | "flapping" | "function_elision" | "glottalization" | "h_dropping" | "linking" | "monophthongization" | "nt_reduction" | "palatalization" | "place_assimilation" | "t_deletion" | "t_unreleased" | "th_stopping" | "vowel_reduction" | "word_elision";

export type PhenomenonCount = { phenomenon: Phenomenon, count: number,
/**
 * How many analyses it is in.
 */
analyses: number, };

export type PhoneCleanup = { normalized_phones: number, attracted_phones: number, };

/**
 * Something the user chose. The handle stands for it in later calls.
 */
export type Picked = { handle: string, name: string, kind: PickedKind, };

export type PickedKind = "media" | "folder" | "other";

export type Progress = { stage: Stage,
/**
 * 0 to 1 within the stage; `None` when the stage cannot tell.
 */
fraction: number | null, };

/**
 * `count` out of `of`; `pct` is `None` when there was nothing to count.
 */
export type Ratio = { count: number, of: number, pct: number | null, };

/**
 * What an observation read in one recording.
 */
export type Reading = Contour | PeakReading | number | number;

/**
 * The review of an analysis and the agreement it gives.
 */
export type Review = {
/**
 * Verdicts on what the analysis no longer says, because it was made again. They stay in the
 * file and are not counted.
 */
outdated: number,
/**
 * Those that are counted, in the order the words are said.
 */
items: Array<ReviewItem>,
/**
 * The last sample verdicts were given on: with these two it is drawn again.
 */
seed: number, n: number, ok: number, wrong: number, unsure: number,
/**
 * Words with a verdict.
 */
sampled: number,
/**
 * The share of `ok`, without those the person was unsure about.
 */
accuracy: number | null, };

/**
 * A verdict and what the analysis said of the word when it was given.
 */
export type ReviewItem = { segment: number, word_idx: number, word: string, t_start: number, t_end: number, phenomena: Array<Phenomenon>, attracted_count: number, low_confidence: boolean,
/**
 * Not in the reviews of the previous application.
 */
realized_ipa?: string, verdict: Verdict, note: string, };

/**
 * Verdicts to add to the review of an analysis, and the sample they were given on.
 */
export type ReviewRequest = { seed: number, n: number, verdicts: Array<GivenVerdict>, };

/**
 * Words to listen to, in the order they are said.
 */
export type ReviewSample = { seed: number, n: number, items: Array<SampleItem>, };

/**
 * Rhythm from the spacing of syllable nuclei. Approximate by construction: the recognizer
 * gives phone peaks, not durations.
 */
export type Rhythm = { npvi: number, varco: number | null, n_intervals: number, n_pairs: number, mean_ms: number, sd_ms: number, approximate: boolean, method: string, };

export type SampleItem = { segment: number, word_idx: number, word: Word, segment_text: string, segment_start: number, segment_end: number, };

/**
 * A phrase, as the transcriber cut it.
 */
export type Segment = { start: number, end: number, text: string, f0_stats: F0Stats,
/**
 * Time in seconds and F0 in hertz every 10 ms, unvoiced gaps interpolated.
 */
f0_track: Array<[number, number]>, emphasis_word_idx: number | null,
/**
 * Parallel to `words`, 0 to 1.
 */
prominence: Array<number>,
/**
 * Parallel to `words`.
 */
word_classes: Array<WordClass>, intonation_units: Array<IntonationUnit>, rhythm: Rhythm | null, words: Array<Word>, };

/**
 * The steps of a job, in the order they run.
 */
export type Stage = "download" | "extract_audio" | "separate_dialogue" | "transcribe" | "recognize_phones" | "measure_prosody" | "label_phenomena" | "save";

export type Summary = { phenomena_counts: Record<string, number>, metrics: Metrics | null, };

/**
 * A learner's recording, measured.
 */
export type Take = {
/**
 * The whole recording, silence included.
 */
duration_s: number, start: number, end: number,
/**
 * Without the silence before and after. `None` when nothing sounds.
 */
speech: TimeSpan | null, speech_s: number | null,
/**
 * Voiced time inside the speech.
 */
voiced_s: number, median_hz: number | null, f0_floor: number, f0_ceiling: number,
/**
 * From the 5th to the 95th percentile, in semitones. `None` with too little voicing.
 */
range_st: number | null,
/**
 * `None` when the end has too little voicing to tell, which is not the same as flat.
 */
final_contour: Contour | null, final_slope_st: number | null,
/**
 * `None` when the pitch is fairly level.
 */
peak: Peak | null, pauses: Array<TimeSpan>, track: Array<ContourPoint>, };

/**
 * A recording of the learner next to the stretch it imitates.
 */
export type TakeComparison = { native: NativeContour, take: Take, comparison: Comparison, };

/**
 * What a recording is of. The recording itself is the body of the call.
 */
export type TakeRequest = { id: JobId,
/**
 * The stretch of the clip it imitates.
 */
span: TimeSpan, sample_rate: number, };

/**
 * A stretch of a recording, in seconds.
 */
export type TimeSpan = { start: number, end: number, };

/**
 * What can be played of a job.
 */
export type Track = "mix" | "dialogue" | "original";

export type UnitType = "statement" | "yes_no_question" | "wh_question" | "exclamation" | "incomplete";

/**
 * How the last search for a later version went. Whatever it says, the component can be used.
 */
export type UpdateState = { "is": "not_asked" } | { "is": "waiting" } | { "is": "updating", percent: number, } | { "is": "current" } | { "is": "updated" } | { "is": "failed", code: InstallFailure, message: string, };

/**
 * yt-dlp follows sites that change every few weeks, which the versions of PhonoTrainer cannot.
 */
export type Updates = {
/**
 * The one in use. Nothing is known of a copy of the user.
 */
version: string | null,
/**
 * What there was before the last update, to go back to.
 */
before: BeforeUpdate | null, last: UpdateState, };

export type VariantRatio = { weak: number, strong: number, uncertain: number, count: number, of: number, pct: number | null, };

/**
 * Whether the analysis of a word is what is heard.
 */
export type Verdict = "ok" | "wrong" | "unsure";

export type WeakForms = { greedy: Ratio, variant: VariantRatio | null, };

export type WhisperModel = "tiny" | "base" | "small" | "medium";

export type Word = { word: string, start: number, end: number, canonical_ipa: string, canonical_aligned: Array<AlignedPhone>, realized_ipa: string, realized_aligned: Array<AlignedPhone>,
/**
 * What the recognizer wrote before cleanup; empty when nothing changed.
 */
realized_raw_ipa: string, attracted_count: number, diff_cost: number, dict_ipa: string, oov: boolean,
/**
 * How a numeral was said (9.30 → nine thirty).
 */
canonical_text: string | null,
/**
 * Nothing to compare against: no labels, and out of every metric.
 */
no_canonical: boolean, phenomena: Array<Phenomenon>, low_confidence: boolean, boundary_link_next: boolean, boundary_link_type: LinkType | null,
/**
 * The reduced form that was spoken (wanna) and the full form behind it (want to).
 */
lexical_form: string | null, lexical_expansion: string | null, alignment_fallback: boolean,
/**
 * Strong/weak scoring, which only the espeak engine did.
 */
form: WordForm | null,
/**
 * Those of `phenomena` that come from the scoring and not from the phones heard.
 */
variant_labels: Array<Phenomenon>, };

export type WordClass = "content" | "function";

export type WordCounts = { total: number, analyzed: number, low_confidence: number, no_canonical: number, low_confidence_pct: number | null, };

export type WordForm = { ipa: string, strong_ipa: string, weak: boolean, weak_margin: number | null, scores: Record<string, number>, h_dropped?: boolean | null, h_drop_margin?: number | null, };

export type WordVariant = { realized_ipa: string, count: number,
/**
 * How many analyses it is in.
 */
analyses: number, dict_ipa: string, };

/**
 * How a word has been said, the most frequent first.
 */
export type WordVariants = { word: string, variants: Array<WordVariant>, };
