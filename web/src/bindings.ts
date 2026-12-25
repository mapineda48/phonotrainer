/** Generated from Rust by src-tauri/src/typescript.rs, which says how. Do not edit. */

/** The commands `invoke` can call. */
export type CommandName = "app_info" | "reference" | "watch_jobs" | "choose_media" | "choose_results" | "create_job" | "import_results" | "cancel_job" | "delete_job" | "rerun_job" | "analysis" | "library_info" | "choose_library" | "use_usual_library" | "reopen_library" | "components" | "install_components" | "cancel_component" | "update_yt_dlp" | "undo_yt_dlp_update" | "show_logs";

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
export type ErrorCode = "cancelled" | "unavailable" | "blocked" | "bad_input" | "internal" | "not_found" | "missing_components" | "source_missing" | "not_media" | "not_a_link" | "not_an_analysis" | "not_rerunnable" | "source_gone" | "storage" | "library_in_use" | "library_missing" | "not_a_library" | "busy";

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
export type FailureCode = "interrupted" | "source_missing" | "bad_media" | "unavailable" | "blocked" | "playlist" | "live_stream" | "download_failed" | "site_changed" | "storage" | "analysis_failed" | "internal" | "unknown";

/**
 * What became of a word-final /t/ before a vowel.
 */
export type FinalTOutcomes = { released: number, flap: number, glottal: number, unreleased: number, other: number, of: number, };

/**
 * Thresholds of the strong/weak form scoring (espeak engine only).
 */
export type FormScoring = { weak_margin: number, h_drop_margin: number, };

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
has_video: boolean, phone_engine: string | null,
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

export type Phenomenon = "contraction_lex" | "elision_syllable" | "flapping" | "function_elision" | "glottalization" | "h_dropping" | "linking" | "monophthongization" | "nt_reduction" | "palatalization" | "place_assimilation" | "t_deletion" | "t_unreleased" | "th_stopping" | "vowel_reduction" | "word_elision";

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
 * Rhythm from the spacing of syllable nuclei. Approximate by construction: the recognizer
 * gives phone peaks, not durations.
 */
export type Rhythm = { npvi: number, varco: number | null, n_intervals: number, n_pairs: number, mean_ms: number, sd_ms: number, approximate: boolean, method: string, };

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
