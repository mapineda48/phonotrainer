/** Generated from Rust by src-tauri/src/typescript.rs, which says how. Do not edit. */

/** The commands `invoke` can call. */
export type CommandName = "app_info" | "watch_jobs";

/** The event that carries JobsMessage. */
export const JOBS_EVENT = "jobs";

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
rules_version: number, capabilities: Array<Capability>, };

/**
 * A part of the application this build has. The interface offers what is listed.
 */
export type Capability = "media" | "jobs";

/**
 * The one shape in which every command fails: `ApiError` in `web/src/api.ts`.
 */
export type CommandError = { code: ErrorCode, message: string, };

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
 * Why a command failed, for code to act on. The message is for people and may change.
 */
export type ErrorCode = "cancelled" | "unavailable" | "bad_input" | "internal";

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
 * What became of a word-final /t/ before a vowel.
 */
export type FinalTOutcomes = { released: number, flap: number, glottal: number, unreleased: number, other: number, of: number, };

/**
 * Thresholds of the strong/weak form scoring (espeak engine only).
 */
export type FormScoring = { weak_margin: number, h_drop_margin: number, };

/**
 * A sentence-sized stretch of a segment.
 */
export type IntonationUnit = { start: number, end: number,
/**
 * First and last word index within the segment, inclusive.
 */
words: [number, number], text: string, type: UnitType, final_contour: Contour, final_slope_st: number | null, expected_contour: Contour | null, matches_expected: boolean | null, uptalk: boolean, };

/**
 * `YYYYMMDD-HHMMSS-xxxx`. It names a directory, so nothing else is accepted.
 */
export type JobId = string;

export type JobStatus = "queued" | "running" | "done" | "error" | "cancelled";

/**
 * The job list, kept up to date. A job is always sent complete, so applying a message twice
 * changes nothing and a lost one is made good by the next.
 */
export type JobsMessage<J> = { "type": "snapshot", jobs: Array<J>, } | { "type": "job", job: J, } | { "type": "deleted", id: JobId, };

/**
 * How a word links onto the next one.
 */
export type LinkType = "consonant" | "r" | "glide_w" | "glide_j";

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
